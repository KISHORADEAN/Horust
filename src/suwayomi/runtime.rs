//! Optional local Suwayomi. Read only the JRE and server JAR from a pinned official release.
use super::{Client, Progress, hex, tls};
use anyhow::{Context, Result, bail, ensure};
use ring::{
    digest,
    rand::{SecureRandom, SystemRandom},
};
use std::{
    fs::{self, File},
    io::{self, Read, Seek, Write},
    net::TcpListener,
    path::{Component, Path, PathBuf},
    process::{Child, Command, Stdio},
    time::Duration,
};
use tempfile::{NamedTempFile, tempdir_in};

const RELEASE: &str = "v2.4.2373";
const JAR: &str = "bin/Suwayomi-Server.jar";
const MAX_ARCHIVE: u64 = 400 * 1024 * 1024;
fn asset() -> Result<(&'static str, &'static str)> {
    use std::env::consts::{ARCH, OS};
    Ok(match (OS, ARCH) {
        ("macos", "aarch64") => (
            "macOS-arm64.tar.gz",
            "5834598a6bba5e385b70a34ffb987ee2dda485ae20c28326ff9d38671e32d964",
        ),
        ("macos", "x86_64") => (
            "macOS-x64.tar.gz",
            "c83a4388bcb55a7ebd79d075803c1eba6dc8ebea70e52a3cf88d70b2780fdce4",
        ),
        ("linux", "x86_64") => (
            "linux-x64.tar.gz",
            "29de723470f2e89dc1f0730e7eeb69c6a048a83217b1b2fd8451441d267e2ec2",
        ),
        ("windows", "x86_64") => (
            "windows-x64.zip",
            "a8f1c7cf45ca3666afc2e8a06c7f4a968e07cee7d668e8be7cf194273a672a15",
        ),
        _ => bail!("Gunakan server Suwayomi terpisah pada platform ini"),
    })
}
fn root(home: &Path) -> PathBuf {
    home.join(format!("suwayomi-runtime-{RELEASE}"))
}
fn java(root: &Path) -> PathBuf {
    root.join(if cfg!(windows) {
        "jre/bin/java.exe"
    } else {
        "jre/bin/java"
    })
}
pub fn installed(home: &Path) -> bool {
    java(&root(home)).is_file() && root(home).join(JAR).is_file()
}

pub fn install(home: &Path, progress: &Progress) -> Result<()> {
    let (name, _) = asset()?;
    let url = format!(
        "https://github.com/Suwayomi/Suwayomi-Server/releases/download/{RELEASE}/Suwayomi-Server-{RELEASE}-{name}"
    );
    tls();
    progress.status("Menghubungi GitHub…".into())?;
    let agent = ureq::Agent::config_builder()
        .https_only(true)
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_global(Some(Duration::from_secs(1800)))
        .build()
        .new_agent();
    let response = agent
        .get(&url)
        .call()
        .context("Gagal mengunduh Suwayomi dari GitHub")?;
    let stream = response
        .into_body()
        .into_with_config()
        .limit(MAX_ARCHIVE)
        .reader();
    stage(home, stream, progress)
}

pub fn install_archive(home: &Path, file: &Path, progress: &Progress) -> Result<()> {
    stage(home, File::open(file)?, progress)
}
fn stage(home: &Path, mut stream: impl Read, progress: &Progress) -> Result<()> {
    let (name, hash) = asset()?;
    let mut file = tempfile::tempfile_in(home)?;
    let mut digest = digest::Context::new(&digest::SHA256);
    let mut buf = vec![0; 128 * 1024];
    let mut size = 0u64;
    loop {
        let n = stream.read(&mut buf)?;
        if n == 0 {
            break;
        }
        size += n as u64;
        ensure!(size <= MAX_ARCHIVE, "Paket terlalu besar");
        progress.status(format!("Menyiapkan Suwayomi… {} MiB", size / 1024 / 1024))?;
        digest.update(&buf[..n]);
        file.write_all(&buf[..n])?;
    }
    ensure!(
        hex(digest.finish().as_ref()) == hash,
        "SHA-256 salah. Pilih paket Suwayomi {RELEASE} untuk {name}"
    );
    progress.status("Mengekstrak Java dan server…".into())?;
    file.rewind()?;
    let dir = tempdir_in(home)?;
    if name.ends_with(".zip") {
        let mut zip = zip::ZipArchive::new(file)?;
        for i in 0..zip.len() {
            let mut entry = zip.by_index(i)?;
            if entry.is_file() {
                let path = entry.enclosed_name().context("Jalur ZIP tidak aman")?;
                copy_entry(dir.path(), &path, &mut entry, progress)?;
            }
        }
    } else {
        let mut tar = tar::Archive::new(flate2::read::GzDecoder::new(file));
        for entry in tar.entries()? {
            let mut entry = entry?;
            if entry.header().entry_type().is_file() {
                let path = entry.path()?.into_owned();
                copy_entry(dir.path(), &path, &mut entry, progress)?;
            }
        }
    }
    ensure!(
        java(dir.path()).is_file() && dir.path().join(JAR).is_file(),
        "Paket Suwayomi tidak lengkap"
    );
    progress.check()?;
    fs::rename(dir.path(), root(home))
        .context("Folder Suwayomi sudah ada atau tidak dapat ditulis")?;
    Ok(())
}

fn copy_entry(dir: &Path, path: &Path, reader: &mut impl Read, progress: &Progress) -> Result<()> {
    progress.check()?;
    ensure!(
        path.components().all(|c| matches!(c, Component::Normal(_))),
        "Jalur arsip tidak valid"
    );
    let mut components = path.components();
    components.next();
    let relative = components.as_path();
    if !relative.starts_with("jre") && relative != Path::new(JAR) {
        return Ok(());
    }
    let out = dir.join(relative);
    fs::create_dir_all(out.parent().context("Lokasi tidak sesuai")?)?;
    let mut file = File::create_new(&out)?;
    io::copy(reader, &mut file)?;
    #[cfg(unix)]
    if relative.starts_with("jre/bin") || relative == Path::new("jre/lib/jspawnhelper") {
        use std::os::unix::fs::PermissionsExt;
        file.set_permissions(fs::Permissions::from_mode(0o755))?;
    }
    Ok(())
}

fn password(data: &Path) -> Result<String> {
    let conf = data.join("server.conf");
    if !conf.exists() {
        let mut random = [0; 32];
        SystemRandom::new()
            .fill(&mut random)
            .map_err(|_| anyhow::anyhow!("Gagal membuat sandi lokal"))?;
        let secret = hex(&random);
        let mut config = NamedTempFile::new_in(data)?;
        writeln!(
            config,
            r#"server.ip="127.0.0.1"
server.initialOpenInBrowserEnabled=false
server.systemTrayEnabled=false
server.webUIEnabled=false
server.kcefEnabled=false
server.authMode="BASIC_AUTH"
server.authUsername="horust"
server.authPassword="{secret}""#
        )?;
        config.persist_noclobber(&conf)?;
        return Ok(secret);
    }
    fs::read_to_string(conf)?
        .lines()
        .find_map(|line| {
            let (k, v) = line.split_once('=')?;
            let value = v.split('"').nth(1)?;
            (k.trim() == "server.authPassword"
                && value.len() == 64
                && value.bytes().all(|c| c.is_ascii_hexdigit()))
            .then(|| value.to_owned())
        })
        .context("Sandi lokal tidak ditemukan di suwayomi-data/server.conf")
}

pub struct Local {
    pub client: Client,
    child: Child,
    _lock: File,
}
impl Local {
    pub fn start(home: &Path) -> Result<Self> {
        let data = home.join("suwayomi-data");
        fs::create_dir_all(&data)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&data, fs::Permissions::from_mode(0o700))?;
        }
        let lock = File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(data.join("desktop.lock"))?;
        lock.try_lock()
            .context("Server lokal sedang digunakan jendela lain")?;
        let secret = password(&data)?;
        let log = File::create(data.join("server.log"))?;
        let socket = TcpListener::bind("127.0.0.1:0")?;
        let port = socket.local_addr()?.port();
        let mut client = Client::new(&format!("http://127.0.0.1:{port}"), "horust", &secret)?;
        client.namespace = "managed".into();
        let mut command = Command::new(java(&root(home)));
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x08000000);
        }
        command.current_dir(&data).arg("-Djava.awt.headless=true");
        for property in [
            format!("rootDir={}", data.display()),
            "ip=127.0.0.1".into(),
            format!("port={port}"),
            "authMode=BASIC_AUTH".into(),
            "authUsername=horust".into(),
            "webUIEnabled=false".into(),
            "kcefEnabled=false".into(),
            "initialOpenInBrowserEnabled=false".into(),
            "systemTrayEnabled=false".into(),
        ] {
            command.arg(format!("-Dsuwayomi.tachidesk.config.server.{property}"));
        }
        command
            .arg("-jar")
            .arg(root(home).join(JAR))
            .stdin(Stdio::null())
            .stderr(log.try_clone()?)
            .stdout(log);
        drop(socket);
        let child = command
            .spawn()
            .context("Java Suwayomi tidak dapat dijalankan")?;
        Ok(Self {
            client,
            child,
            _lock: lock,
        })
    }
    pub fn stopped(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(Some(_)))
    }
}
impl Drop for Local {
    fn drop(&mut self) {
        if self.stopped() {
            return;
        }
        #[cfg(unix)]
        {
            // This unreaped child still owns its PID. Let the JVM flush the database first.
            unsafe {
                libc::kill(self.child.id() as libc::pid_t, libc::SIGTERM);
            }
            for _ in 0..40 {
                if self.stopped() {
                    return;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
