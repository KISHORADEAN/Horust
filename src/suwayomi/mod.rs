//! Suwayomi REST v1 and GraphQL. Only the selected server receives credentials and APKs.
//! Links inside API responses never become outbound requests.
mod download;
pub mod repository;
pub mod runtime;
pub use runtime::Local;

use crate::{ExtensionStatus, SourceReport};
use anyhow::{Context, Result, bail, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde::{Deserialize, de::DeserializeOwned};
use std::{
    fs::File,
    io::{Cursor, Read},
    path::Path,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use url::{Host, Url};
use zip::ZipArchive;

#[derive(Default, Clone)]
pub struct Progress {
    text: Arc<Mutex<String>>,
    cancelled: Arc<AtomicBool>,
}
impl Progress {
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }
    pub fn message(&self) -> String {
        self.text.lock().unwrap().clone()
    }
    fn check(&self) -> Result<()> {
        ensure!(!self.cancelled.load(Ordering::Relaxed), "Proses dibatalkan");
        Ok(())
    }
    fn status(&self, message: String) -> Result<()> {
        self.check()?;
        *self.text.lock().unwrap() = message;
        Ok(())
    }
}

#[derive(Clone, Deserialize)]
pub struct Source {
    pub id: String,
    pub name: String,
    pub lang: String,
}
#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Manga {
    pub id: u64,
    pub source_id: String,
    pub title: String,
    pub author: Option<String>,
    url: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Results {
    pub manga_list: Vec<Manga>,
    pub has_next_page: bool,
}
#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteChapter {
    id: u64,
    manga_id: u64,
    pub name: String,
    pub index: u32,
    page_count: i32,
    url: String,
}

fn tls() {
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();
}
fn sha256(bytes: &[u8]) -> String {
    hex(ring::digest::digest(&ring::digest::SHA256, bytes).as_ref())
}
fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        write!(&mut out, "{byte:02x}").unwrap();
    }
    out
}
#[derive(Clone)]
pub struct Client {
    agent: ureq::Agent,
    base: String,
    auth: Option<String>,
    namespace: String,
}
fn valid_address(url: &Url) -> bool {
    let local = match url.host() {
        Some(Host::Ipv4(ip)) => ip.is_loopback(),
        Some(Host::Ipv6(ip)) => ip.is_loopback(),
        Some(Host::Domain("localhost")) => true,
        _ => false,
    };
    (url.scheme() == "https" || (local && url.scheme() == "http"))
        && url.username().is_empty()
        && url.password().is_none()
        && url.query().is_none()
        && url.fragment().is_none()
}
impl Client {
    pub fn new(address: &str, user: &str, password: &str) -> Result<Self> {
        let url = Url::parse(address.trim()).context("Alamat Suwayomi tidak valid")?;
        ensure!(
            valid_address(&url),
            "Gunakan alamat HTTPS atau HTTP lokal tanpa login atau parameter di URL"
        );
        ensure!(
            !user.contains(':') && (!user.is_empty() || password.is_empty()),
            "Periksa nama pengguna"
        );
        let base = format!("{}/api/v1/", url.as_str().trim_end_matches('/'));
        let auth = (!user.is_empty())
            .then(|| format!("Basic {}", STANDARD.encode(format!("{user}:{password}"))));
        let namespace = format!("{base}{user}");
        tls();
        let agent = ureq::Agent::config_builder()
            .proxy(None)
            .max_redirects(0)
            .http_status_as_error(false)
            .timeout_connect(Some(Duration::from_secs(5)))
            .timeout_global(Some(Duration::from_secs(90)))
            .build()
            .new_agent();
        Ok(Self {
            agent,
            base,
            auth,
            namespace,
        })
    }

    fn check(response: ureq::http::Response<ureq::Body>) -> Result<ureq::Body> {
        let code = response.status();
        if matches!(code.as_u16(), 401 | 403) {
            bail!("Akses ditolak. Periksa login dan izin Suwayomi (HTTP {code})");
        }
        ensure!(code.is_success(), "Suwayomi mengembalikan HTTP {code}");
        Ok(response.into_body())
    }
    fn get(&self, route: &str, limit: u64) -> Result<Vec<u8>> {
        let mut req = self.agent.get(format!("{}{route}", self.base));
        if let Some(token) = &self.auth {
            req = req.header("Authorization", token);
        }
        let body = Self::check(req.call().context("Tidak dapat menghubungi Suwayomi")?)?;
        Ok(body.into_with_config().limit(limit).read_to_vec()?)
    }
    fn post_json(&self, route: &str, body: &serde_json::Value, limit: u64) -> Result<Vec<u8>> {
        // Suwayomi serves GraphQL at /api/graphql, outside the REST /api/v1/ prefix.
        let url = if route == "graphql" {
            let endpoint = self
                .base
                .strip_suffix("v1/")
                .context("Alamat API Suwayomi tidak sesuai")?;
            format!("{endpoint}graphql")
        } else {
            format!("{}{route}", self.base)
        };
        let mut req = self
            .agent
            .post(url)
            .header("Content-Type", "application/json");
        if let Some(token) = &self.auth {
            req = req.header("Authorization", token);
        }
        let payload = serde_json::to_vec(body)?;
        let body = Self::check(
            req.send(payload.as_slice())
                .context("Tidak dapat menghubungi Suwayomi")?,
        )?;
        Ok(body.into_with_config().limit(limit).read_to_vec()?)
    }
    fn json<T: DeserializeOwned>(&self, route: &str) -> Result<T> {
        serde_json::from_slice(&self.get(route, 16 * 1024 * 1024)?)
            .context("Respons API Suwayomi tidak sesuai")
    }
    pub fn wait_ready(&self, progress: &Progress) -> Result<Vec<Source>> {
        let start = Instant::now();
        loop {
            progress.status(format!(
                "Memulai Suwayomi… {} dtk",
                start.elapsed().as_secs()
            ))?;
            match self.sources() {
                Ok(list) => return Ok(list),
                Err(e) if start.elapsed() > Duration::from_secs(60) => {
                    return Err(
                        e.context("Suwayomi gagal dimulai. Periksa suwayomi-data/server.log")
                    );
                }
                _ => std::thread::sleep(Duration::from_millis(300)),
            }
        }
    }
    pub fn sources(&self) -> Result<Vec<Source>> {
        let mut sources: Vec<Source> = self.json("source/list")?;
        sources.sort_by_cached_key(|s| (s.id == "0", s.name.to_lowercase(), s.lang.clone()));
        Ok(sources)
    }
    pub fn install_apk(&self, path: &Path) -> Result<()> {
        const LIMIT: u64 = 64 * 1024 * 1024;
        ensure!(
            path.extension()
                .is_some_and(|s| s.eq_ignore_ascii_case("apk")),
            "Pilih ekstensi .apk"
        );
        let file = File::open(path)?;
        ensure!(file.metadata()?.is_file(), "Pilih berkas APK");
        let mut apk = Vec::new();
        file.take(LIMIT + 1).read_to_end(&mut apk)?;
        ensure!(apk.len() as u64 <= LIMIT, "APK melebihi 64 MiB");
        let zip = ZipArchive::new(Cursor::new(&apk)).context("APK tidak valid")?;
        ensure!(
            zip.index_for_name("AndroidManifest.xml").is_some()
                && zip.index_for_name("classes.dex").is_some(),
            "Manifest atau kode Android tidak ditemukan"
        );
        let hash = sha256(&apk);
        let boundary = format!("horust-{}", &hash[..32]);
        let mut body=format!("--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"ext-{}.apk\"\r\nContent-Type: application/vnd.android.package-archive\r\n\r\n",&hash[..24]).into_bytes();
        body.extend_from_slice(&apk);
        body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
        let mut req = self
            .agent
            .post(format!("{}extension/install", self.base))
            .header(
                "Content-Type",
                format!("multipart/form-data; boundary={boundary}"),
            );
        if let Some(token) = &self.auth {
            req = req.header("Authorization", token);
        }
        Self::check(req.send(body.as_slice())?)
            .context("Pemasangan gagal. Periksa versi ekstensi dan log server")?;
        Ok(())
    }
    pub fn search(&self, source: &str, term: &str, page: u32) -> Result<Results> {
        let id = source.parse::<i64>().context("ID sumber tidak valid")?;
        ensure!(page > 0, "Halaman harus dimulai dari 1");
        if term.trim().is_empty() {
            self.json(&format!("source/{id}/popular/{page}"))
        } else {
            let query = url::form_urlencoded::Serializer::new(String::new())
                .append_pair("searchTerm", term.trim())
                .append_pair("pageNum", &page.to_string())
                .finish();
            self.json(&format!("source/{id}/search?{query}"))
        }
    }
    pub fn chapters(&self, id: u64) -> Result<Vec<RemoteChapter>> {
        self.json(&format!("manga/{id}/chapters?onlineFetch=true"))
    }

    /// `Ok(Some)` when Suwayomi returned an extension object; `Ok(None)` for a
    /// non-numeric id, a null source, or an extension that is null.
    pub fn source_extension(&self, source_id: &str) -> Result<Option<SourceExtension>> {
        let Ok(id) = source_id.parse::<i64>() else {
            return Ok(None);
        };
        let payload = serde_json::json!({
            "query": "query ($id: Long!) { source(id: $id) { extension { pkgName name isInstalled } } }",
            "variables": { "id": id }
        });
        let bytes = self.post_json("graphql", &payload, 1024 * 1024)?;
        let reply: serde_json::Value =
            serde_json::from_slice(&bytes).context("Respons API Suwayomi tidak sesuai")?;
        if let Some(errors) = reply.get("errors").and_then(|value| value.as_array())
            && !errors.is_empty()
        {
            let message = errors
                .first()
                .and_then(|error| error.get("message"))
                .and_then(|message| message.as_str())
                .unwrap_or("kesalahan GraphQL");
            bail!("GraphQL Suwayomi: {message}");
        }
        let data = reply
            .get("data")
            .and_then(|value| value.as_object())
            .context("Respons API Suwayomi tidak sesuai")?;
        let Some(source) = data.get("source") else {
            bail!("Respons API Suwayomi tidak sesuai");
        };
        if source.is_null() {
            return Ok(None);
        }
        let Some(extension) = source.get("extension") else {
            bail!("Respons API Suwayomi tidak sesuai");
        };
        if extension.is_null() {
            return Ok(None);
        }
        let extension: GraphqlExtension = serde_json::from_value(extension.clone())
            .context("Respons API Suwayomi tidak sesuai")?;
        Ok(Some(SourceExtension {
            name: extension.name,
            package: extension.pkg_name,
            installed: extension.is_installed,
        }))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceExtension {
    pub name: Option<String>,
    pub package: Option<String>,
    pub installed: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GraphqlExtension {
    name: Option<String>,
    pkg_name: Option<String>,
    is_installed: bool,
}

/// Fill `sources` extension statuses from an optional connected Suwayomi client.
/// Any request error marks that source and the rest unchecked, never missing.
pub fn check_extensions(client: Option<&Client>, sources: &mut [SourceReport]) {
    let Some(client) = client else {
        for source in sources {
            source.extension = ExtensionStatus::Unchecked("Suwayomi belum terhubung".into());
        }
        return;
    };
    for index in 0..sources.len() {
        match client.source_extension(&sources[index].id) {
            Ok(Some(extension)) if extension.installed => {
                sources[index].extension = ExtensionStatus::Installed;
            }
            Ok(Some(extension)) => {
                sources[index].extension = ExtensionStatus::Missing {
                    name: extension.name,
                    package: extension.package,
                };
            }
            Ok(None) => {
                sources[index].extension = ExtensionStatus::Missing {
                    name: None,
                    package: None,
                };
            }
            Err(error) => {
                let reason = format!("{error:#}");
                for remaining in &mut sources[index..] {
                    remaining.extension = ExtensionStatus::Unchecked(reason.clone());
                }
                return;
            }
        }
    }
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Extension {
    pub name: String,
    pub version_name: String,
    pub pkg_name: String,
    installed: bool,
}
impl Client {
    pub fn installed_extensions(&self) -> Result<Vec<Extension>> {
        let mut items: Vec<Extension> = self.json("extension/list")?;
        items.retain(|e| e.installed);
        Ok(items)
    }
    pub fn uninstall(&self, package: &str) -> Result<()> {
        ensure!(
            package.split('.').all(|part| !part.is_empty()
                && part.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')),
            "Nama paket tidak valid"
        );
        self.get(&format!("extension/uninstall/{package}"), 1024 * 1024)?;
        Ok(())
    }
}
