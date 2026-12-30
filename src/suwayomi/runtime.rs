//! Optional local Suwayomi. Read only the JRE and server JAR from a pinned official release.
use super::{Client, Progress, hex, tls};
use anyhow::{Context, Result, bail, ensure};
use ring::{
    digest,
    rand::{SecureRandom, SystemRandom},
};
use std::{
    fs::{self, File},
    io::{Read, Seek, Write},
    net::TcpListener,
    path::{Component, Path, PathBuf},
    process::{Child, Command, Stdio},
    time::Duration,
};
use tempfile::{NamedTempFile, tempdir_in};

const RELEASE: &str = "v2.4.2373";
const JAR: &str = "bin/Suwayomi-Server.jar";
const MAX_ARCHIVE: u64 = 400 * 1024 * 1024;

#[derive(Clone, Copy)]
struct Limits {
    entries: usize,
    entry: u64,
    total: u64,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            entries: 50_000,
            entry: 512 * 1024 * 1024,
            total: 1024 * 1024 * 1024,
        }
    }
}

struct Budget {
    limits: Limits,
    entries: usize,
    total: u64,
}

impl Budget {
    fn new(limits: Limits) -> Self {
        Self {
            limits,
            entries: 0,
            total: 0,
        }
    }

    fn entry(&mut self) -> Result<()> {
        self.entries = self
            .entries
            .checked_add(1)
            .context("Too many archive entries")?;
        ensure!(
            self.entries <= self.limits.entries,
            "Too many archive entries"
        );
        Ok(())
    }

    fn copy(
        &mut self,
        reader: &mut impl Read,
        writer: &mut impl Write,
        progress: &Progress,
    ) -> Result<()> {
        let mut buf = [0u8; 64 * 1024];
        let mut entry = 0u64;
        loop {
            progress.check()?;
            let n = reader.read(&mut buf)?;
            if n == 0 {
                break;
            }
            let n = n as u64;
            entry = entry.checked_add(n).context("Archive entry is too large")?;
            ensure!(entry <= self.limits.entry, "Archive entry is too large");
            let total = self.total.checked_add(n).context("Archive is too large")?;
            ensure!(total <= self.limits.total, "Archive is too large");
            self.total = total;
            writer.write_all(&buf[..n as usize])?;
        }
        Ok(())
    }
}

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
        _ => bail!("Use a separate Suwayomi server on this platform"),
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
    progress.status("Contacting GitHub…".into())?;
    let agent = ureq::Agent::config_builder()
        .https_only(true)
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_global(Some(Duration::from_secs(1800)))
        .build()
        .new_agent();
    let response = agent
        .get(&url)
        .call()
        .context("Failed to download Suwayomi from GitHub")?;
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
    stage_with_limits(home, &mut stream, progress, Limits::default())
}

fn stage_with_limits(
    home: &Path,
    mut stream: impl Read,
    progress: &Progress,
    limits: Limits,
) -> Result<()> {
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
        ensure!(size <= MAX_ARCHIVE, "Package is too large");
        progress.status(format!("Preparing Suwayomi… {} MiB", size / 1024 / 1024))?;
        digest.update(&buf[..n]);
        file.write_all(&buf[..n])?;
    }
    ensure!(
        hex(digest.finish().as_ref()) == hash,
        "Wrong SHA-256. Choose the Suwayomi {RELEASE} package for {name}"
    );
    progress.status("Extracting Java and server…".into())?;
    file.rewind()?;
    let dir = tempdir_in(home)?;
    let mut budget = Budget::new(limits);
    if name.ends_with(".zip") {
        let mut zip = zip::ZipArchive::new(file)?;
        for i in 0..zip.len() {
            let mut entry = zip.by_index(i)?;
            budget.entry()?;
            if entry.is_file() {
                let path = entry.enclosed_name().context("Unsafe ZIP path")?;
                copy_entry(dir.path(), &path, &mut entry, progress, &mut budget)?;
            }
        }
    } else {
        let mut tar = tar::Archive::new(flate2::read::GzDecoder::new(file));
        for entry in tar.entries()? {
            let mut entry = entry?;
            budget.entry()?;
            if entry.header().entry_type().is_file() {
                let path = entry.path()?.into_owned();
                copy_entry(dir.path(), &path, &mut entry, progress, &mut budget)?;
            }
        }
    }
    ensure!(
        java(dir.path()).is_file() && dir.path().join(JAR).is_file(),
        "Incomplete Suwayomi package"
    );
    progress.check()?;
    fs::rename(dir.path(), root(home))
        .context("Suwayomi folder already exists or is not writable")?;
    Ok(())
}

fn copy_entry(
    dir: &Path,
    path: &Path,
    reader: &mut impl Read,
    progress: &Progress,
    budget: &mut Budget,
) -> Result<()> {
    progress.check()?;
    ensure!(
        path.components().all(|c| matches!(c, Component::Normal(_))),
        "Invalid archive path"
    );
    let mut components = path.components();
    components.next();
    let relative = components.as_path();
    if !relative.starts_with("jre") && relative != Path::new(JAR) {
        return Ok(());
    }
    let out = dir.join(relative);
    fs::create_dir_all(out.parent().context("Invalid location")?)?;
    let mut file = File::create_new(&out)?;
    budget.copy(reader, &mut file, progress)?;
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
            .map_err(|_| anyhow::anyhow!("Failed to generate local password"))?;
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
        .context("Local password not found in suwayomi-data/server.conf")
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
            .context("Local server is in use by another window")?;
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
        let child = command.spawn().context("Cannot run Suwayomi Java")?;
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_archive_entry_above_limit() {
        let dir = tempfile::tempdir().unwrap();
        let progress = Progress::default();
        let limits = Limits {
            entries: 10,
            entry: 16,
            total: 1024,
        };
        let mut budget = Budget::new(limits);
        let mut reader = std::io::Cursor::new(vec![0u8; 17]);
        let err = copy_entry(
            dir.path(),
            Path::new("pkg/jre/lib/example.jar"),
            &mut reader,
            &progress,
            &mut budget,
        )
        .unwrap_err();
        assert_eq!(err.to_string(), "Archive entry is too large");
        assert_eq!(budget.total, 0);
    }

    #[test]
    fn rejects_archive_above_total_limit() {
        let dir = tempfile::tempdir().unwrap();
        let progress = Progress::default();
        let limits = Limits {
            entries: 10,
            entry: 16,
            total: 10,
        };
        let mut budget = Budget::new(limits);
        let mut first = std::io::Cursor::new(vec![1u8; 8]);
        copy_entry(
            dir.path(),
            Path::new("pkg/jre/a"),
            &mut first,
            &progress,
            &mut budget,
        )
        .unwrap();
        let mut second = std::io::Cursor::new(vec![2u8; 8]);
        let err = copy_entry(
            dir.path(),
            Path::new("pkg/jre/b"),
            &mut second,
            &progress,
            &mut budget,
        )
        .unwrap_err();
        assert_eq!(err.to_string(), "Archive is too large");
        assert_eq!(budget.total, 8);
    }

    #[test]
    fn rejects_archives_with_too_many_entries() {
        let mut budget = Budget::new(Limits {
            entries: 1,
            entry: 16,
            total: 16,
        });
        budget.entry().unwrap();
        assert_eq!(
            budget.entry().unwrap_err().to_string(),
            "Too many archive entries"
        );
    }
}
