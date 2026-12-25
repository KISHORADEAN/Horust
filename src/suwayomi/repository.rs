//! Repository operations run on the connected Suwayomi server. The desktop never
//! sends server credentials to a repository or dereferences a package URL.
use super::Client;
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::{Value, json};
use url::Url;

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Catalog {
    pub extension_stores: Vec<Repository>,
    pub extensions: Vec<Package>,
}
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Repository {
    pub name: String,
    pub index_url: String,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Package {
    pub name: String,
    pub pkg_name: String,
    pub version_name: String,
    pub lang: String,
    pub store_index_url: Option<String>,
    pub apk_url: Option<String>,
    pub jar_url: Option<String>,
    pub is_installed: bool,
    pub has_update: bool,
    pub is_obsolete: bool,
}
impl Package {
    pub fn artifact(&self) -> Option<&str> {
        // Suwayomi prefers a JAR when a repository also advertises one.
        self.jar_url.as_deref().or(self.apk_url.as_deref())
    }
    pub fn can_apply(&self) -> bool {
        !self.is_obsolete
            && (!self.is_installed || self.has_update)
            && self
                .store_index_url
                .as_deref()
                .is_some_and(|s| validate_url(s).is_ok())
            && self.artifact().is_some_and(|s| validate_url(s).is_ok())
    }
}

pub fn validate_url(address: &str) -> Result<()> {
    parse_address(address).map(|_| ())
}

fn parse_address(address: &str) -> Result<Url> {
    let url = Url::parse(address).context("Alamat repositori tidak valid")?;
    ensure!(
        super::valid_address(&url) && !address.contains(['\r', '\n', '\t']),
        "Gunakan HTTPS atau HTTP lokal tanpa login, parameter atau fragmen"
    );
    Ok(url)
}

/// Resolve only known landing pages. Never infer a branch or fetch arbitrary HTML.
pub fn repository_index(input: &str) -> Result<&str> {
    const KEIYOUSHI: &str = "https://github.com/keiyoushi/extensions/raw/repo/index.pb";
    let address = input.trim();
    let url = parse_address(address)?;
    if matches!(url.host_str(), Some("github.com" | "www.github.com")) && url.port().is_none() {
        let path = url.path().trim_end_matches('/').to_ascii_lowercase();
        if matches!(
            path.as_str(),
            "/keiyoushi/extensions"
                | "/keiyoushi/extensions.git"
                | "/keiyoushi/extensions/tree/repo"
                | "/keiyoushi/extensions/blob/repo/index.pb"
        ) {
            return Ok(KEIYOUSHI);
        }
        let kind = path.split('/').nth(3);
        ensure!(
            !matches!(kind, None | Some("tree" | "blob")),
            "Tautan ini membuka halaman GitHub. Tempel URL indeks resmi dari README repositori."
        );
    }
    Ok(address)
}

const FIELDS: &str =
    "name pkgName versionName lang storeIndexUrl apkUrl jarUrl isInstalled hasUpdate isObsolete";
#[derive(Deserialize)]
struct Payload<T> {
    data: Option<Root<T>>,
    errors: Option<Vec<GraphError>>,
}
#[derive(Deserialize)]
struct Root<T> {
    result: Option<T>,
}
#[derive(Deserialize)]
struct GraphError {
    message: String,
}

impl Client {
    fn graph<T: DeserializeOwned>(&self, query: &str, variables: Value) -> Result<T> {
        let endpoint = self
            .base
            .strip_suffix("v1/")
            .context("Alamat API Suwayomi tidak sesuai")?;
        let mut request = self
            .agent
            .post(format!("{endpoint}graphql"))
            .header("Content-Type", "application/json");
        if let Some(auth) = &self.auth {
            request = request.header("Authorization", auth);
        }
        let payload = json!({"query":query,"variables":variables}).to_string();
        let res = Self::check(
            request
                .send(&payload)
                .context("Gagal menghubungi API repositori Suwayomi")?,
        )?;
        let body = res
            .into_with_config()
            .limit(16 * 1024 * 1024)
            .read_to_vec()?;
        let reply: Payload<T> =
            serde_json::from_slice(&body).context("Respons repositori Suwayomi tidak sesuai")?;
        if let Some(first) = reply.errors.and_then(|e| e.into_iter().next()) {
            bail!("Suwayomi menolak operasi. {}", first.message);
        }
        reply
            .data
            .and_then(|d| d.result)
            .context("Suwayomi tidak mengembalikan hasil")
    }

    pub fn repositories(&self) -> Result<Catalog> {
        let query = format!(
            "mutation {{ result: fetchExtensions(input: {{}}) {{
            extensionStores {{ name indexUrl }}
            extensions {{ {FIELDS} }}
        }} }}"
        );
        let mut catalog: Catalog = self.graph(&query, json!({}))?;
        catalog.extensions.retain(|p| {
            p.store_index_url.as_ref().is_some_and(|source| {
                catalog
                    .extension_stores
                    .iter()
                    .any(|s| s.index_url == *source)
            })
        });
        catalog
            .extensions
            .sort_by_cached_key(|p| (!p.has_update, p.name.to_lowercase(), p.lang.clone()));
        Ok(catalog)
    }

    pub fn add_repository(&self, address: &str) -> Result<()> {
        let address = repository_index(address)?;
        let reply: Value = self.graph(
            "mutation($url: String!) {
            result: addExtensionStore(input: {indexUrl: $url}) { extensionStore { indexUrl } }
        }",
            json!({"url":address}),
        )?;
        ensure!(
            reply["extensionStore"]["indexUrl"].is_string(),
            "Repositori tidak ditambahkan"
        );
        Ok(())
    }
    pub fn remove_repository(&self, address: &str) -> Result<()> {
        let reply: Value = self.graph(
            "mutation($url: String!) {
            result: removeExtensionStore(input: {indexUrl: $url}) { extensionStore { indexUrl } }
        }",
            json!({"url":address}),
        )?;
        ensure!(
            reply["extensionStore"]["indexUrl"] == address,
            "Repositori sudah berubah. Muat ulang daftar"
        );
        Ok(())
    }

    pub fn apply_package(&self, requested: &Package) -> Result<()> {
        ensure!(
            requested.can_apply(),
            "Paket tidak tersedia atau URL paket tidak didukung"
        );
        // The server may have switched repositories while the prompt was open.
        let check =
            format!("query($pkg: String!) {{ result: extension(pkgName: $pkg) {{ {FIELDS} }} }}");
        let current: Package = self.graph(&check, json!({"pkg":requested.pkg_name}))?;
        ensure!(
            current == *requested,
            "Paket berubah. Muat ulang dan periksa kembali sumbernya"
        );
        let patch = if current.is_installed {
            json!({"update":true})
        } else {
            json!({"install":true})
        };
        let result: Value = self.graph(
            "mutation($input: UpdateExtensionInput!) {
            result: updateExtension(input: $input) { extension { pkgName versionName isInstalled } }
        }",
            json!({"input":{"id":current.pkg_name,"patch":patch}}),
        )?;
        let installed = &result["extension"];
        ensure!(
            installed["pkgName"] == current.pkg_name
                && installed["isInstalled"] == true
                && (!current.is_installed || installed["versionName"] != current.version_name),
            "Perubahan paket belum terkonfirmasi. Periksa menu Terpasang"
        );
        Ok(())
    }
}
