use super::{Output, Progress, Route};
use anyhow::{Context, Result, ensure};
use lettre::{
    Message, SmtpTransport, Transport,
    message::{Attachment, MultiPart, SinglePart, header::ContentType},
    transport::smtp::authentication::Credentials,
};
use std::{fs, path::Path, time::Duration};
use zeroize::Zeroizing;

pub const WEB_LIMIT: u64 = 200_000_000;
pub const GMAIL_LIMIT: u64 = 25_000_000;
pub const AMAZON_EMAIL_LIMIT: u64 = 50_000_000;
pub const WEB_URL: &str = "https://www.amazon.com/sendtokindle";
const SERVICE: &str = "community.horust.desktop.gmail";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Status {
    Ready,
    Accepted,
    Failed(String),
    Unconfirmed,
}
impl Status {
    pub fn label(&self) -> &str {
        match self {
            Self::Ready => "Ready",
            Self::Accepted => "Accepted by Gmail. Kindle delivery is unconfirmed.",
            Self::Failed(reason) => reason,
            Self::Unconfirmed => "Submission uncertain. Check Gmail before resending.",
        }
    }
}

#[derive(Clone, Default)]
pub struct Addresses {
    pub gmail: String,
    pub kindle: String,
}
impl Addresses {
    pub fn validate(&self) -> Result<()> {
        let sender = self
            .gmail
            .parse::<lettre::Address>()
            .context("Enter a valid Gmail address.")?;
        let recipient = self
            .kindle
            .parse::<lettre::Address>()
            .context("Enter your Send to Kindle email address.")?;
        ensure!(
            sender.domain().eq_ignore_ascii_case("gmail.com")
                || sender.domain().eq_ignore_ascii_case("googlemail.com"),
            "Use a personal Gmail account."
        );
        ensure!(
            recipient.domain().eq_ignore_ascii_case("kindle.com"),
            "Use your @kindle.com address."
        );
        Ok(())
    }
}
fn entry(gmail: &str) -> Result<keyring::Entry> {
    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
    anyhow::bail!("No supported OS keychain.");
    #[cfg(any(target_os = "windows", target_os = "macos", target_os = "linux"))]
    keyring::Entry::new(SERVICE, gmail).map_err(|_| anyhow::anyhow!("OS keychain unavailable."))
}
pub fn save_password(gmail: &str, password: Zeroizing<String>) -> Result<()> {
    let clean = Zeroizing::new(
        password
            .chars()
            .filter(|c| !c.is_whitespace())
            .collect::<String>(),
    );
    ensure!(
        clean.len() == 16 && clean.is_ascii(),
        "Enter the 16-character Google app password."
    );
    entry(gmail)?
        .set_password(&clean)
        .map_err(|_| anyhow::anyhow!("Could not save the app password in the OS keychain."))
}
pub fn forget_password(gmail: &str) -> Result<()> {
    entry(gmail)?
        .delete_credential()
        .map_err(|_| anyhow::anyhow!("Could not remove the app password from the OS keychain."))
}

pub fn message(addresses: &Addresses, filename: &str, bytes: Vec<u8>) -> Result<Message> {
    addresses.validate()?;
    ensure!(
        bytes.len() as u64 <= GMAIL_LIMIT && (bytes.len() as u64) < AMAZON_EMAIL_LIMIT,
        "Attachment exceeds the email size limit."
    );
    let attachment = Attachment::new(filename.to_owned())
        .body(bytes, ContentType::parse("application/epub+zip")?);
    Ok(Message::builder()
        .from(addresses.gmail.parse()?)
        .to(addresses.kindle.parse()?)
        .subject("Send to Kindle")
        .message_id(None)
        .date_now()
        .multipart(
            MultiPart::mixed()
                .singlepart(SinglePart::plain("EPUB attached.".to_owned()))
                .singlepart(attachment),
        )?)
}

pub fn fits(path: &Path, name: &str, route: Route, addresses: &Addresses) -> Result<bool> {
    let size = fs::metadata(path)?.len();
    if route == Route::Web {
        return Ok(size <= WEB_LIMIT);
    }
    if size > GMAIL_LIMIT || size >= AMAZON_EMAIL_LIMIT {
        return Ok(false);
    }
    let mail = message(addresses, name, fs::read(path)?)?;
    Ok(mail.formatted().len() as u64 <= GMAIL_LIMIT)
}

pub fn send(
    files: &mut [Output],
    addresses: &Addresses,
    retry: bool,
    progress: &Progress,
) -> Result<()> {
    addresses.validate()?;
    let password =
        Zeroizing::new(entry(&addresses.gmail)?.get_password().map_err(|_| {
            anyhow::anyhow!("Save a Google app password in the OS keychain first.")
        })?);
    #[allow(deprecated, reason = "Use the same ring TLS provider as OPDS.")]
    let _ = rustls::crypto::ring::default_provider().install_default();
    let smtp = SmtpTransport::relay("smtp.gmail.com")
        .map_err(|_| anyhow::anyhow!("Cannot configure Gmail TLS."))?
        .credentials(Credentials::new(
            addresses.gmail.clone(),
            password.to_string(),
        ))
        .timeout(Some(Duration::from_secs(45)))
        .build();
    send_with(files, retry, progress, |file| {
        let bytes = fs::read(&file.path).map_err(|_| "Cannot read the exported EPUB.")?;
        if ring::digest::digest(&ring::digest::SHA256, &bytes).as_ref() != file.digest {
            return Err("File changed. Export it again.");
        }
        let name = file
            .path
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or("Invalid filename.")?;
        let mail = message(addresses, name, bytes).map_err(|_| "Cannot prepare this email.")?;
        let data = mail.formatted();
        if data.len() as u64 > GMAIL_LIMIT {
            return Err("Email is too large. Export for Gmail to split the volume.");
        }
        Ok(match smtp.send_raw(mail.envelope(), &data) {
            Ok(_) => Status::Accepted,
            Err(e) if e.is_transient() || e.is_permanent() => Status::Failed(
                "Gmail rejected the message. Check your account and app password.".into(),
            ),
            Err(_) => Status::Unconfirmed,
        })
    });
    Ok(())
}

fn send_with(
    files: &mut [Output],
    retry: bool,
    progress: &Progress,
    mut deliver: impl FnMut(&Output) -> Result<Status, &'static str>,
) {
    let total = files.len();
    for (i, file) in files.iter_mut().enumerate() {
        if !(if retry {
            matches!(file.status, Status::Failed(_))
        } else {
            file.status == Status::Ready
        }) {
            continue;
        }
        if progress
            .update(format!("Submitting file {} of {total} to Gmail…", i + 1))
            .is_err()
        {
            break;
        }
        file.status = deliver(file).unwrap_or_else(|message| Status::Failed(message.into()));
    }
}
