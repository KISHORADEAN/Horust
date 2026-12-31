//! EPUB 3 fixed-layout packaging. Each XHTML page references exactly one local image.
use super::{Options, Progress, volume::Volume};
use crate::Series;
use anyhow::{Result, ensure};
use quick_xml::escape::escape;
use std::{
    fs,
    io::{Seek, Write},
    path::PathBuf,
};
use zip::{CompressionMethod, ZipWriter, write::SimpleFileOptions};

pub(super) struct Section {
    pub name: String,
    pub pages: Vec<PathBuf>,
}
pub(super) struct Book<'a> {
    pub series: &'a Series,
    pub volume: &'a Volume,
    pub options: &'a Options,
    pub cover: Option<PathBuf>,
    pub back: Option<PathBuf>,
    pub language: &'a str,
    pub identifier: String,
    pub chapters: Vec<Section>,
}
pub fn xml(value: &str) -> String {
    escape(value.chars().filter(|c|matches!(*c,'\t'|'\n'|'\r'|' '..='\u{d7ff}'|'\u{e000}'..='\u{fffd}'|'\u{10000}'..='\u{10ffff}')).collect::<String>()).into_owned()
}
pub fn title(series: &Series, volume: &Volume, part: Option<usize>) -> String {
    let mut title = series.title.trim().to_string();
    if !volume.label().is_empty() {
        title.push_str(" — ");
        title.push_str(&volume.label());
    }
    if let Some(n) = part {
        title.push_str(&format!(" — Part {n:02}"));
    }
    title
}
impl Book<'_> {
    fn metadata(&self, title: &str) -> String {
        let creator = if self.series.author.trim().is_empty() {
            String::new()
        } else {
            format!("<dc:creator>{}</dc:creator>", xml(&self.series.author))
        };
        let description = if self.series.description.trim().is_empty() {
            String::new()
        } else {
            format!(
                "<dc:description>{}</dc:description>",
                xml(&self.series.description)
            )
        };
        let collection = if self.volume.number > 0 {
            format!(
                r##"<meta property="belongs-to-collection" id="series">{}</meta>
<meta refines="#series" property="collection-type">series</meta>
<meta refines="#series" property="group-position">{}</meta>"##,
                xml(&self.series.title),
                self.volume.number
            )
        } else {
            String::new()
        };
        // Kindle converters still look for the EPUB 2 cover meta alongside EPUB 3 cover-image.
        let cover = if self.cover.is_some() {
            r#"<meta name="cover" content="image-cover"/>"#
        } else {
            ""
        };
        let time = chrono::Utc::now().format("%Y-%m-%dT%H:%M:%SZ");
        format!(
            r#"<metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
<dc:identifier id="uid">urn:uuid:{}</dc:identifier>
<dc:title>{}</dc:title><dc:language>{}</dc:language>
{creator}{description}{collection}{cover}
<meta property="dcterms:modified">{time}</meta>
<meta property="rendition:layout">pre-paginated</meta>
<meta property="rendition:spread">none</meta>
</metadata>"#,
            self.identifier,
            xml(title),
            xml(self.language)
        )
    }
}

const CONTAINER: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container">
<rootfiles><rootfile full-path="EPUB/package.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#;
const XHTML: &str = "application/xhtml+xml";
const CSS: &str = "html,body{margin:0;padding:0;width:100%;height:100%;color:#171717;background:#fff}img{display:block;width:100%;height:100%;object-fit:contain}section{padding:12%;text-align:center;overflow-wrap:break-word}h1{font-size:3em}nav{padding:4%;font-size:1.45em}li{margin:0.3em 0}a{color:inherit}";

struct Package<W: Write + Seek> {
    zip: ZipWriter<W>,
    manifest: String,
    spine: String,
    viewport: (u32, u32),
    language: String,
}
impl<W: Write + Seek> Package<W> {
    fn file(&mut self, path: &str, bytes: &[u8], compression: CompressionMethod) -> Result<()> {
        self.zip.start_file(
            path,
            SimpleFileOptions::default().compression_method(compression),
        )?;
        self.zip.write_all(bytes)?;
        Ok(())
    }
    fn item(&mut self, id: &str, href: &str, mime: &str, prop: &str, bytes: &[u8]) -> Result<()> {
        let attrs = if prop.is_empty() {
            String::new()
        } else {
            format!(" properties=\"{prop}\"")
        };
        self.manifest.push_str(&format!(
            "<item id=\"{id}\" href=\"{href}\" media-type=\"{mime}\"{attrs}/>\n"
        ));
        self.file(
            &format!("EPUB/{href}"),
            bytes,
            if mime == "image/jpeg" {
                CompressionMethod::Stored
            } else {
                CompressionMethod::Deflated
            },
        )
    }
    fn page(
        &mut self,
        id: &str,
        title: &str,
        body: &str,
        properties: &str,
        linear: bool,
    ) -> Result<()> {
        let (w, h) = self.viewport;
        let lang = &self.language;
        let doc = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops" xml:lang="{lang}" lang="{lang}">
<head><title>{}</title><meta name="viewport" content="width={w},height={h}"/><link rel="stylesheet" href="style.css" type="text/css"/></head>
<body>{body}</body></html>"#,
            xml(title)
        );
        self.item(
            id,
            &format!("{id}.xhtml"),
            XHTML,
            properties,
            doc.as_bytes(),
        )?;
        if linear {
            self.spine.push_str(&format!("<itemref idref=\"{id}\"/>\n"));
        }
        Ok(())
    }
    fn picture(&mut self, id: &str, caption: &str, path: &PathBuf, front: bool) -> Result<()> {
        let src = format!("{id}.jpg");
        self.item(
            &format!("image-{id}"),
            &src,
            "image/jpeg",
            if front { "cover-image" } else { "" },
            &fs::read(path)?,
        )?;
        self.page(
            id,
            caption,
            &format!("<img src=\"{src}\" alt=\"{}\"/>", xml(caption)),
            "",
            true,
        )
    }
}

pub(super) fn write(
    book: &Book<'_>,
    path: &std::path::Path,
    part: Option<usize>,
    progress: &Progress,
) -> Result<()> {
    ensure!(!book.chapters.is_empty(), "No chapters to package.");
    let mut bundle = Package {
        zip: ZipWriter::new(fs::File::create(path)?),
        manifest: String::new(),
        spine: String::new(),
        viewport: book.options.dimensions()?,
        language: xml(book.language),
    };
    bundle.file(
        "mimetype",
        b"application/epub+zip",
        CompressionMethod::Stored,
    )?;
    bundle.file(
        "META-INF/container.xml",
        CONTAINER.as_bytes(),
        CompressionMethod::Deflated,
    )?;
    bundle.item("style", "style.css", "text/css", "", CSS.as_bytes())?;
    let title = title(book.series, book.volume, part);
    if let Some(cover) = &book.cover {
        bundle.picture("cover", "Front cover", cover, true)?;
    }
    if book.options.title_page {
        let mut body = format!("<section><h1>{}</h1>", xml(&book.series.title));
        if !book.volume.label().is_empty() {
            body.push_str(&format!("<p>{}</p>", xml(&book.volume.label())));
        }
        if !book.series.author.trim().is_empty() {
            body.push_str(&format!("<p>{}</p>", xml(&book.series.author)));
        }
        body.push_str("</section>");
        bundle.page("title", &title, &body, "", true)?;
    }
    let mut links = String::new();
    let mut pages = 0;
    for (i, chapter) in book.chapters.iter().enumerate() {
        ensure!(!chapter.pages.is_empty(), "Empty chapter.");
        let target = if book.options.chapter_pages {
            format!("chapter-{i}")
        } else {
            format!("page-{}", pages + 1)
        };
        links.push_str(&format!(
            "<li><a href=\"{target}.xhtml\">{}</a></li>",
            xml(&chapter.name)
        ));
        pages += chapter.pages.len();
    }
    let nav = format!("<nav epub:type=\"toc\" id=\"toc\"><h1>Contents</h1><ol>{links}</ol></nav>");
    bundle.page("nav", "Contents", &nav, "nav", book.options.contents_page)?;
    let mut n = 0;
    for (i, chapter) in book.chapters.iter().enumerate() {
        if book.options.chapter_pages {
            bundle.page(
                &format!("chapter-{i}"),
                &chapter.name,
                &format!("<section><h1>{}</h1></section>", xml(&chapter.name)),
                "",
                true,
            )?;
        }
        for path in &chapter.pages {
            progress.check()?;
            n += 1;
            bundle.picture(
                &format!("page-{n}"),
                &format!("{} · Page {n}", chapter.name),
                path,
                false,
            )?;
        }
    }
    if let Some(back) = &book.back {
        bundle.picture("back", "Back cover", back, false)?;
    }
    let direction = if book.options.rtl { "rtl" } else { "ltr" };
    let opf = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<package xmlns="http://www.idpf.org/2007/opf" unique-identifier="uid" version="3.0" xml:lang="{}">
{}
<manifest>{}</manifest>
<spine page-progression-direction="{direction}">{}</spine>
</package>"#,
        bundle.language,
        book.metadata(&title),
        bundle.manifest,
        bundle.spine
    );
    bundle.file(
        "EPUB/package.opf",
        opf.as_bytes(),
        CompressionMethod::Deflated,
    )?;
    bundle.zip.finish()?.sync_all()?;
    Ok(())
}
