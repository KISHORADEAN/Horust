//! OPDS 1.2 navigation and acquisition. Callers supply credentials for the selected
//! catalog only. Each returned link stays on that origin. Redirects are disabled.
use anyhow::{Context, Result, bail, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use quick_xml::{
    Reader, XmlVersion,
    events::{BytesStart, Event},
};
use std::{
    collections::HashMap,
    fs, io,
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr},
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock},
    time::Duration,
};
use tempfile::Builder;
use ureq::unversioned::{
    resolver::{DefaultResolver, ResolvedSocketAddrs, Resolver},
    transport::{DefaultConnector, NextTimeout},
};
use url::{Host, Url};

#[derive(Clone, Debug)]
pub struct Entry {
    pub title: String,
    pub url: String,
    pub download: bool,
}

type Auth<'a> = Option<(&'a str, &'a str)>;
const UNTITLED: &str = "Untitled";

fn endpoint(raw: &str, authenticated: bool) -> Result<Url> {
    ensure!(raw.len() <= 8192, "URL is too long");
    let mut url = Url::parse(raw).context("Invalid catalog URL")?;
    ensure!(
        matches!(url.scheme(), "https" | "http")
            && url.username().is_empty()
            && url.password().is_none(),
        "Use an HTTP(S) URL without credentials"
    );
    let local = match url.host() {
        Some(Host::Ipv4(ip)) => ip.is_loopback(),
        Some(Host::Ipv6(ip)) => ip.is_loopback(),
        Some(Host::Domain("localhost")) => true,
        _ => false,
    };
    ensure!(
        !authenticated || local || url.scheme() == "https",
        "Login requires HTTPS or localhost"
    );
    url.set_fragment(None);
    Ok(url)
}

fn public_v4(ip: Ipv4Addr) -> bool {
    let o = ip.octets();
    !(ip.is_private()
        || ip.is_loopback()
        || ip.is_link_local()
        || ip.is_unspecified()
        || ip.is_broadcast()
        || ip.is_multicast()
        || ip.is_documentation()
        || o[0] == 0
        || (o[0] == 100 && (64..=127).contains(&o[1]))
        || (o[0] == 192 && o[1] == 0 && o[2] == 0)
        || (o[0] == 198 && (o[1] == 18 || o[1] == 19))
        || o[0] >= 240)
}

fn public_v6(ip: Ipv6Addr) -> bool {
    if let Some(v4) = ip.to_ipv4_mapped() {
        return public_v4(v4);
    }
    let s = ip.segments();
    !(ip.is_loopback()
        || ip.is_unspecified()
        || ip.is_multicast()
        || (s[0] & 0xffc0) == 0xfe80
        || (s[0] & 0xfe00) == 0xfc00
        || (s[0] == 0x2001 && s[1] == 0x0db8))
}

fn is_public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => public_v4(ip),
        IpAddr::V6(ip) => public_v6(ip),
    }
}

fn choose(resolved: &[SocketAddr]) -> Vec<SocketAddr> {
    let public: Vec<_> = resolved
        .iter()
        .copied()
        .filter(|addr| is_public(addr.ip()))
        .take(16)
        .collect();
    if public.is_empty() {
        resolved.iter().copied().take(16).collect()
    } else {
        public
    }
}

fn resolver_cache() -> &'static Mutex<HashMap<String, Vec<IpAddr>>> {
    static CACHE: OnceLock<Mutex<HashMap<String, Vec<IpAddr>>>> = OnceLock::new();
    CACHE.get_or_init(Default::default)
}

fn resolve_once(
    host: &str,
    lookup: impl FnOnce() -> Result<Vec<SocketAddr>, ureq::Error>,
) -> Result<Vec<IpAddr>, ureq::Error> {
    let mut cache = resolver_cache().lock().unwrap_or_else(|e| e.into_inner());
    if let Some(ips) = cache.get(host) {
        return Ok(ips.clone());
    }
    let chosen = choose(&lookup()?);
    if chosen.is_empty() {
        return Err(ureq::Error::HostNotFound);
    }
    let ips: Vec<IpAddr> = chosen.into_iter().map(|addr| addr.ip()).collect();
    cache.insert(host.to_owned(), ips.clone());
    Ok(ips)
}

#[derive(Debug, Default)]
struct PinnedResolver;

impl Resolver for PinnedResolver {
    fn resolve(
        &self,
        uri: &ureq::http::Uri,
        config: &ureq::config::Config,
        timeout: NextTimeout,
    ) -> Result<ResolvedSocketAddrs, ureq::Error> {
        let authority = uri.authority().ok_or(ureq::Error::HostNotFound)?;
        let port = match (authority.port_u16(), uri.scheme_str()) {
            (Some(port), Some("http" | "https")) => port,
            (None, Some("https")) => 443,
            (None, Some("http")) => 80,
            _ => return Err(ureq::Error::HostNotFound),
        };
        let host = authority.host().to_ascii_lowercase();
        let ips = resolve_once(&host, || {
            DefaultResolver::default()
                .resolve(uri, config, timeout)
                .map(|addrs| addrs.to_vec())
        })?;
        let mut result = self.empty();
        for ip in ips {
            let _ = result.try_push(SocketAddr::new(ip, port));
        }
        Ok(result)
    }
}

fn request(url: &Url, auth: Auth<'_>, seconds: u64) -> Result<ureq::Body> {
    #[allow(
        deprecated,
        reason = "ring supports our desktop cross-compilation targets"
    )]
    let _ = rustls::crypto::ring::default_provider().install_default();
    let config = ureq::Agent::config_builder()
        .proxy(None)
        .max_redirects(0)
        .http_status_as_error(false)
        .timeout_global(Some(Duration::from_secs(seconds)))
        .build();
    let agent = ureq::Agent::with_parts(config, DefaultConnector::default(), PinnedResolver);
    let mut request = agent.get(url.as_str());
    if let Some((user, password)) = auth {
        ensure!(!user.contains(':'), "Username must not contain a colon");
        let token = STANDARD.encode(format!("{user}:{password}"));
        request = request.header("Authorization", format!("Basic {token}"));
    }
    let response = request
        .call()
        .map_err(|_| anyhow::anyhow!("Catalog connection failed"))?;
    let status = response.status();
    ensure!(status == 200, "Catalog returned HTTP {status}");
    Ok(response.into_body())
}

pub fn fetch(url: &str, auth: Auth<'_>) -> Result<Vec<Entry>> {
    let base = endpoint(url, auth.is_some())?;
    let bytes = request(&base, auth, 30)?
        .into_with_config()
        .limit(4 * 1024 * 1024)
        .read_to_vec()
        .context("Failed to read catalog (max 4 MiB)")?;
    parse(&base, std::str::from_utf8(&bytes)?)
}

fn parse(base: &Url, xml: &str) -> Result<Vec<Entry>> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().expand_empty_elements = true;
    let mut entries = Vec::new();
    let mut depth = 0;
    let mut seen_feed = false;
    let mut in_entry = false;
    let mut in_title = false;
    let mut title = String::new();
    let mut chosen: Option<Entry> = None;
    loop {
        match reader.read_event()? {
            Event::Start(tag) => {
                depth += 1;
                ensure!(depth <= 64, "XML is too deep");
                match (depth, tag.local_name().as_ref()) {
                    (1, "feed") if !seen_feed => seen_feed = true,
                    (1, _) => bail!("Catalog format is not OPDS"),
                    (2, "entry") => {
                        in_entry = true;
                        title.clear();
                    }
                    (2, "link") => {
                        if let Some(item) = link(base, &tag, true)? {
                            entries.push(item)
                        }
                    }
                    (3, "title") if in_entry => in_title = true,
                    (3, "link") if in_entry => {
                        if let Some(item) = link(base, &tag, false)?
                            && (chosen.is_none() || item.download)
                        {
                            chosen = Some(item);
                        }
                    }
                    _ => (),
                }
            }
            Event::Text(t) if depth == 0 => {
                ensure!(t.xml10_content().trim().is_empty(), "Invalid XML")
            }
            Event::Text(t) if in_title => title.push_str(&t.xml10_content()),
            Event::CData(t) if in_title => title.push_str(&t.xml10_content()),
            Event::GeneralRef(r) if in_title => {
                if let Some(ch) = r.resolve_char_ref()? {
                    title.push(ch)
                } else {
                    title.push_str(
                        quick_xml::escape::resolve_xml_entity(&r.xml10_content())
                            .context("Unknown XML entity")?,
                    )
                }
            }
            Event::End(_) => {
                if depth == 3 {
                    in_title = false;
                }
                if depth == 2 && in_entry {
                    in_entry = false;
                    if let Some(mut item) = chosen.take() {
                        if !title.trim().is_empty() {
                            item.title = title.trim().to_owned();
                        }
                        entries.push(item);
                    }
                }
                depth -= 1;
            }
            Event::DocType(_) => bail!("DTD is not supported"),
            Event::Eof => break,
            _ => (),
        }
        ensure!(entries.len() <= 5000, "Catalog is too large");
    }
    ensure!(seen_feed && depth == 0, "Incomplete XML");
    Ok(entries)
}

fn link(base: &Url, tag: &BytesStart<'_>, feed: bool) -> Result<Option<Entry>> {
    let (mut href, mut rel, mut mime, mut title) =
        (String::new(), String::new(), String::new(), String::new());
    for attr in tag.attributes() {
        let attr = attr?;
        let field = match attr.key.as_ref() {
            "href" => &mut href,
            "rel" => &mut rel,
            "type" => &mut mime,
            "title" => &mut title,
            _ => continue,
        };
        *field = attr.normalized_value(XmlVersion::Implicit1_0)?.into_owned();
    }
    if href.trim().is_empty() || href.len() > 8192 {
        return Ok(None);
    }
    let Ok(url) = base.join(&href) else {
        return Ok(None);
    };
    if url.origin() != base.origin() || endpoint(url.as_str(), false).is_err() {
        return Ok(None);
    }
    let mime = mime
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    let download = if feed {
        match rel.as_str() {
            "next" => title = "Next page".into(),
            "previous" | "prev" => title = "Previous page".into(),
            _ => return Ok(None),
        }
        false
    } else if matches!(
        rel.as_str(),
        "http://opds-spec.org/acquisition" | "http://opds-spec.org/acquisition/open-access"
    ) {
        let path = url.path().to_ascii_lowercase();
        if !(matches!(
            mime.as_str(),
            "application/zip"
                | "application/x-cbz"
                | "application/cbz"
                | "application/vnd.comicbook+zip"
                | "application/x-zip-compressed"
        ) || path.ends_with(".cbz")
            || path.ends_with(".zip"))
        {
            return Ok(None);
        }
        true
    } else if mime == "application/atom+xml" && !matches!(rel.as_str(), "self" | "search") {
        false
    } else {
        return Ok(None);
    };
    if title.is_empty() {
        title = UNTITLED.into()
    }
    Ok(Some(Entry {
        title,
        url: url.into(),
        download,
    }))
}

pub fn download(entry: &Entry, auth: Auth<'_>, dir: &Path) -> Result<PathBuf> {
    ensure!(entry.download, "Select a comic archive");
    let url = endpoint(&entry.url, auth.is_some())?;
    let name: String = entry
        .title
        .chars()
        .take(56) // Up to 224 UTF-8 bytes plus 30 for prefix, URL key and extension.
        .map(|c| {
            if c.is_alphanumeric() || " -_".contains(c) {
                c
            } else {
                '_'
            }
        })
        .collect();
    fs::create_dir_all(dir)?;
    // FNV-1a gives the normalized acquisition URL a stable, compact filename key.
    let key = url.as_str().bytes().fold(0xcbf29ce484222325_u64, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x100000001b3)
    });
    let path = dir.join(format!("OPDS - {} [{key:016x}].cbz", name.trim()));
    // Older releases used the Indonesian fallback title in downloaded filenames.
    let legacy_exists = entry.title == UNTITLED
        && dir
            .join(format!("OPDS - Tanpa judul [{key:016x}].cbz"))
            .try_exists()?;
    ensure!(
        !legacy_exists && !path.try_exists()?,
        "Comic is already downloaded"
    );
    let mut file = Builder::new().suffix(".cbz").tempfile_in(dir)?;
    let mut reader = request(&url, auth, 300)?
        .into_with_config()
        .limit(512 * 1024 * 1024)
        .reader();
    io::copy(&mut reader, &mut file).context("Failed to read download (max 512 MiB)")?;
    // Check the first page with the reader's archive and image limits before publishing.
    crate::Chapter {
        path: Some(file.path().to_owned()),
        pages: 1,
        ..Default::default()
    }
    .image(1)
    .context("Cannot read the first page of the archive")?;
    file.as_file().sync_all()?;
    file.persist_noclobber(&path)?;
    Ok(path)
}

#[cfg(test)]
mod tests;
