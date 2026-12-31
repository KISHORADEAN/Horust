//! Validate the closed archive, including the reading order and the resources it references.
use crate::library::scan;
use anyhow::{Context, Result, ensure};
use roxmltree::{Document, Node};
use std::{
    collections::{HashMap, HashSet},
    fs::File,
    io::{BufReader, Read},
    path::Path,
};
use zip::{CompressionMethod, ZipArchive};

pub(super) type Archive = ZipArchive<BufReader<File>>;
pub(super) fn read(zip: &mut Archive, path: &str) -> Result<Vec<u8>> {
    let mut file = zip
        .by_name(path)
        .with_context(|| format!("Missing EPUB resource {path}"))?;
    ensure!(file.size() <= scan::MAX_IMAGE, "EPUB entry is too large.");
    let mut data = Vec::new();
    file.read_to_end(&mut data)?;
    Ok(data)
}
pub(super) fn text(zip: &mut Archive, path: &str) -> Result<String> {
    Ok(String::from_utf8(read(zip, path)?)?)
}
fn attr<'a>(node: Node<'a, '_>, key: &str) -> Result<&'a str> {
    node.attribute(key).context("Missing XML attribute.")
}
fn child<'a, 'b>(node: Node<'a, 'b>, name: &str) -> Result<Node<'a, 'b>> {
    node.children()
        .find(|n| n.has_tag_name(name))
        .with_context(|| format!("Missing {name}."))
}

#[derive(Debug, PartialEq, Eq)]
pub struct Report {
    pub pages: usize,
    pub chapters: usize,
    pub cover: bool,
    pub rtl: bool,
}

pub fn validate(path: &Path) -> Result<Report> {
    let mut zip = ZipArchive::new(BufReader::new(File::open(path)?))?;
    let mut files = HashSet::new();
    for i in 0..zip.len() {
        let file = zip.by_index(i)?;
        ensure!(
            file.is_file()
                && file.enclosed_name().is_some()
                && files.insert(file.name()?.into_owned()),
            "Invalid or duplicate archive path."
        );
        if i == 0 {
            ensure!(
                file.name()? == "mimetype"
                    && file.compression() == CompressionMethod::Stored
                    && file.extra_data().is_none(),
                "Invalid EPUB mimetype entry."
            );
        }
    }
    ensure!(
        read(&mut zip, "mimetype")? == b"application/epub+zip",
        "Invalid EPUB media type."
    );
    let container = text(&mut zip, "META-INF/container.xml")?;
    let xml = Document::parse(&container)?;
    let root = xml.root_element();
    ensure!(
        root.has_tag_name((
            "urn:oasis:names:tc:opendocument:xmlns:container",
            "container"
        )),
        "Invalid container."
    );
    let package = child(child(root, "rootfiles")?, "rootfile")?;
    ensure!(
        attr(package, "media-type")? == "application/oebps-package+xml"
            && attr(package, "full-path")? == "EPUB/package.opf",
        "Invalid package reference."
    );
    let opf = text(&mut zip, "EPUB/package.opf")?;
    let doc = Document::parse(&opf)?;
    let root = doc.root_element();
    ensure!(
        root.has_tag_name(("http://www.idpf.org/2007/opf", "package"))
            && attr(root, "version")? == "3.0",
        "Expected EPUB 3."
    );
    let metadata = child(root, "metadata")?;
    for tag in ["identifier", "title", "language"] {
        let item = child(metadata, tag)?;
        ensure!(
            item.tag_name().namespace() == Some("http://purl.org/dc/elements/1.1/")
                && !item.text().unwrap_or_default().trim().is_empty(),
            "Invalid EPUB {tag}."
        );
        if tag == "identifier" {
            ensure!(
                attr(item, "id")? == attr(root, "unique-identifier")?,
                "Broken identifier reference."
            );
        }
    }
    for key in ["dcterms:modified", "rendition:layout"] {
        ensure!(
            metadata
                .children()
                .any(|n| n.attribute("property") == Some(key) && n.text().is_some()),
            "Missing {key}."
        );
    }
    let cover_meta = metadata.children().any(|node| {
        node.has_tag_name("meta")
            && node.attribute("name") == Some("cover")
            && node.attribute("content") == Some("image-cover")
    });
    let mut manifest = HashMap::new();
    let mut paths = HashMap::new();
    let mut cover = None;
    let mut nav = None;
    for item in child(root, "manifest")?.children().filter(Node::is_element) {
        let id = attr(item, "id")?;
        let href = attr(item, "href")?;
        let mime = attr(item, "media-type")?;
        ensure!(
            item.has_tag_name("item")
                && !href.contains(['/', '\\', '#', '?'])
                && files.contains(&format!("EPUB/{href}")),
            "Invalid manifest resource {href}."
        );
        ensure!(
            manifest.insert(id, href).is_none() && paths.insert(href, mime).is_none(),
            "Duplicate manifest item."
        );
        match item.attribute("properties") {
            Some("nav") => ensure!(
                mime == "application/xhtml+xml" && nav.replace(href).is_none(),
                "Invalid navigation declaration."
            ),
            Some("cover-image") => ensure!(
                mime == "image/jpeg" && cover.replace(href).is_none(),
                "Invalid cover declaration."
            ),
            _ => {}
        }
        ensure!(
            matches!(mime, "image/jpeg" | "application/xhtml+xml" | "text/css"),
            "Unsupported EPUB media type."
        );
    }
    ensure!(
        files.len() == manifest.len() + 3,
        "Unexpected file in EPUB."
    );
    let nav = nav.context("Missing navigation document.")?;
    let spine = child(root, "spine")?;
    let direction = attr(spine, "page-progression-direction")?;
    ensure!(
        matches!(direction, "rtl" | "ltr"),
        "Invalid reading direction."
    );
    let mut order = HashMap::new();
    let mut pages = 0;
    for (pos, item) in spine.children().filter(Node::is_element).enumerate() {
        let id = attr(item, "idref")?;
        let href = *manifest.get(id).context("Broken spine reference.")?;
        ensure!(
            item.has_tag_name("itemref")
                && paths[href] == "application/xhtml+xml"
                && order.insert(href, pos).is_none(),
            "Invalid spine entry."
        );
        if id.starts_with("page-") {
            pages += 1;
            ensure!(id == format!("page-{pages}"), "Incorrect page order.");
        }
    }
    ensure!(pages > 0, "No manga pages.");
    ensure!(
        cover_meta == cover.is_some() && cover.is_some() == paths.contains_key("cover.jpg"),
        "Incorrect cover metadata."
    );
    ensure!(
        cover.is_none_or(|c| c == "cover.jpg" && order.get("cover.xhtml") == Some(&0)),
        "Incorrect cover declaration."
    );
    let mut images = HashSet::new();
    let mut links = Vec::new();
    for (&href, &mime) in &paths {
        let data = read(&mut zip, &format!("EPUB/{href}"))?;
        if mime == "image/jpeg" {
            ensure!(
                image::guess_format(&data)? == image::ImageFormat::Jpeg,
                "Wrong image MIME type."
            );
            scan::decode(&data)?;
        } else if mime == "application/xhtml+xml" {
            let xml = Document::parse(std::str::from_utf8(&data)?)?;
            let root = xml.root_element();
            ensure!(
                root.has_tag_name(("http://www.w3.org/1999/xhtml", "html"))
                    && child(child(root, "head")?, "title")?.text().is_some(),
                "Invalid XHTML."
            );
            ensure!(
                href == nav || order.contains_key(href),
                "Page missing from spine."
            );
            let body = child(root, "body")?;
            let mut count = 0;
            for node in root.descendants().filter(Node::is_element) {
                if node.has_tag_name("img") {
                    let src = attr(node, "src")?;
                    ensure!(
                        paths.get(src) == Some(&"image/jpeg")
                            && images.insert(src.to_string())
                            && href.strip_suffix(".xhtml") == src.strip_suffix(".jpg"),
                        "Invalid image reference."
                    );
                    count += 1;
                }
                if node.has_tag_name("link") {
                    ensure!(
                        paths.get(attr(node, "href")?) == Some(&"text/css"),
                        "Broken stylesheet reference."
                    );
                }
                if node.has_tag_name("a") {
                    let target = attr(node, "href")?;
                    let pos = *order.get(target).context("Broken navigation link.")?;
                    ensure!(
                        links.last().is_none_or(|last| *last < pos),
                        "Navigation order is incorrect."
                    );
                    links.push(pos);
                }
            }
            if href == nav {
                let toc = child(body, "nav")?;
                ensure!(
                    toc.attribute(("http://www.idpf.org/2007/ops", "type")) == Some("toc")
                        && !links.is_empty(),
                    "Missing table of contents."
                );
            }
            if href.starts_with("page-") || matches!(href, "cover.xhtml" | "back.xhtml") {
                ensure!(count == 1, "Missing page image.");
            }
        }
    }
    ensure!(
        images.len() == paths.values().filter(|m| **m == "image/jpeg").count(),
        "Unreferenced image."
    );
    Ok(Report {
        pages,
        chapters: links.len(),
        cover: cover.is_some(),
        rtl: direction == "rtl",
    })
}
