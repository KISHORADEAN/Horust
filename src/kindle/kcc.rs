//! KCC runs only on isolated page copies. Its intermediate EPUB is never published.
use super::{Options, Progress, Scaling, validate};
use anyhow::{Context, Result, ensure};
use roxmltree::Document;
use std::{
    fs::File,
    io::BufReader,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::Duration,
};
use zip::ZipArchive;

pub(super) fn process(
    cmd: &Path,
    folder: &Path,
    options: &Options,
    count: usize,
    progress: &Progress,
) -> Result<Vec<PathBuf>> {
    let output = folder.join("converted");
    let mut command = Command::new(cmd);
    command
        .args([
            "--format",
            "EPUB",
            "--nokepub",
            "--profile",
            &options.profile,
            "--batchsplit",
            "0",
            "--splitter",
            "1",
            "--cropping",
            "0",
            "--forcecolor",
            "--output",
        ])
        .arg(&output)
        .arg(folder.join("input"))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    if options.rtl {
        command.arg("--manga-style");
    }
    if options.scaling == Scaling::Fit {
        command.arg("--upscale");
    }
    if options.scaling == Scaling::Original {
        command.arg("--noprocessing");
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    let mut child = command.spawn().context(
        "Cannot start KCC. Install kcc-c2e, select its executable, or use the built-in converter.",
    )?;
    loop {
        if let Some(code) = child.try_wait()? {
            ensure!(
                code.success(),
                "KCC failed. Check the executable and its dependencies."
            );
            break;
        }
        if let Err(err) = progress.check() {
            #[cfg(unix)]
            unsafe {
                libc::kill(-(child.id() as i32), libc::SIGKILL);
            }
            let _ = child.kill();
            let _ = child.wait();
            return Err(err);
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    let mut zip = ZipArchive::new(BufReader::new(
        File::open(output.join("input.epub")).context("KCC did not produce the expected EPUB.")?,
    ))?;
    let opf = validate::text(&mut zip, "OEBPS/content.opf")?;
    let doc = Document::parse(&opf)?;
    let mut result = Vec::new();
    let mut refs = std::collections::HashSet::new();
    for item in doc.descendants().filter(|n| n.has_tag_name("itemref")) {
        progress.check()?;
        let id = item.attribute("idref").context("Invalid KCC spine.")?;
        let page = doc
            .descendants()
            .find(|n| n.has_tag_name("item") && n.attribute("id") == Some(id))
            .and_then(|n| n.attribute("href"))
            .context("Missing KCC page.")?;
        let path = format!("OEBPS/{page}");
        let xml = validate::text(&mut zip, &path)?;
        let doc = Document::parse(&xml)?;
        let img = doc
            .descendants()
            .find(|n| n.has_tag_name("img") || n.has_tag_name("image"))
            .context("Missing KCC image.")?;
        let src = img
            .attributes()
            .find(|a| matches!(a.name(), "href" | "src"))
            .context("Missing KCC image reference.")?
            .value();
        let base = url::Url::parse(&format!("https://localhost/{path}"))?;
        let image = base.join(src)?;
        ensure!(
            image.host_str() == Some("localhost") && refs.insert(image.path().to_string()),
            "Invalid or repeated KCC page."
        );
        let bytes = validate::read(&mut zip, image.path().trim_start_matches('/'))?;
        let path = folder.join(format!("processed-{:06}.jpg", result.len()));
        super::publish::jpeg(
            &path,
            &crate::library::scan::decode(&bytes)?,
            options.quality,
        )?;
        result.push(path);
    }
    ensure!(
        result.len() == count,
        "KCC changed the page count. Use the built-in converter to preserve all pages."
    );
    Ok(result)
}
