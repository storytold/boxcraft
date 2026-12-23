//! Apple's macOS restore images. Apple's Virtualization framework names the image for this Mac; only
//! an HTTPS address on Apple's own servers is fetched. Nothing pins its digest: the framework's
//! installer is what reads and checks it.
use super::{Progress, Result};
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    time::Duration,
};

/// More than any restore image Apple has published, so a runaway response stops.
const MAX_RESTORE_BYTES: u64 = 64 * 1024 * 1024 * 1024;
/// The local file header every ZIP archive, and so every restore image, starts with.
const ZIP: &[u8; 4] = b"PK\x03\x04";
const NOT_A_RESTORE_IMAGE: &str = "The server did not return a macOS restore image";

/// The file name of a restore image at `url`: HTTPS on an Apple host, with no credentials or port, and a
/// plain `.ipsw` name.
pub fn restore_filename(url: &str) -> Result<String> {
    let uri: ureq::http::Uri = url.parse()?;
    // The whole authority must be the host: no credentials and no port.
    let authority = uri.authority().map(|authority| authority.as_str()).unwrap_or_default();
    let host = uri.host().filter(|host| *host == authority).unwrap_or_default().to_ascii_lowercase();
    let apple =
        ["apple.com", "cdn-apple.com"].iter().any(|domain| host == *domain || host.ends_with(&format!(".{domain}")));
    if uri.scheme_str() != Some("https") || !apple || uri.query().is_some() {
        return Err("A macOS restore image is downloaded only over HTTPS from Apple's servers".into());
    }
    let name = uri.path().rsplit('/').next().unwrap_or_default();
    let (stem, ext) = name.rsplit_once('.').ok_or("The address does not name a restore image (.ipsw)")?;
    if !ext.eq_ignore_ascii_case("ipsw")
        || name.len() > 200
        || !stem.starts_with(|c: char| c.is_ascii_alphanumeric())
        || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b"._+-".contains(&b))
        || super::direct_iso::is_reserved(stem.split('.').next().unwrap_or_default())
    {
        return Err("The address does not name a restore image (.ipsw) with a safe file name".into());
    }
    Ok(name.to_owned())
}

fn agent() -> ureq::Agent {
    let config = ureq::Agent::config_builder()
        .https_only(true)
        .max_redirects(0)
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_recv_response(Some(Duration::from_secs(30)))
        .timeout_per_read(Some(Duration::from_secs(60)))
        .timeout_global(Some(Duration::from_secs(8 * 3600)))
        .build();
    ureq::Agent::new_with_config(config)
}

/// How many bytes the image at `url` is, as Apple's server says, without fetching it.
pub fn restore_size(url: &str) -> Result<u64> {
    restore_filename(url)?;
    let response = agent().head(url).header("Accept-Encoding", "identity").call()?;
    if response.status() != 200 {
        return Err("Apple's server did not describe the restore image".into());
    }
    length(response.headers())?.ok_or_else(|| "Apple's server did not say how large the restore image is".into())
}

fn length(headers: &ureq::http::HeaderMap) -> Result<Option<u64>> {
    headers.get("content-length").map(|value| -> Result<u64> { Ok(value.to_str()?.parse()?) }).transpose()
}

/// Download the restore image at `url` into `dir`. A finished file of the same name and size is kept and
/// not fetched again, and any other file of that name is left alone and refused.
pub fn download_restore(url: &str, dir: &Path, progress: &mut Progress<'_>) -> Result<PathBuf> {
    let path = dir.join(restore_filename(url)?);
    if !progress("Connecting", 0, 0) {
        return Err("Cancelled".into());
    }
    let response = agent().get(url).header("Accept-Encoding", "identity").call()?;
    if response.status() != 200 {
        return Err("Apple's server did not return the restore image".into());
    }
    let expected = length(response.headers())?.ok_or("Apple's server did not say how large the restore image is")?;
    match path.symlink_metadata() {
        Ok(meta) if meta.is_file() && meta.len() == expected => return Ok(path),
        Ok(_) => {
            return Err(format!(
                "Another file named {} is already in that folder. Move it, or choose it as the restore image.",
                path.file_name().unwrap_or_default().to_string_lossy()
            )
            .into());
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
        Err(err) => return Err(err.into()),
    }
    if response
        .headers()
        .get("content-encoding")
        .is_some_and(|v| !v.to_str().is_ok_and(|s| s.eq_ignore_ascii_case("identity")))
    {
        return Err("Apple's server returned an unsupported content encoding".into());
    }
    fs::create_dir_all(dir)?;
    let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
    stream(response.into_body().into_reader(), &mut tmp, expected, progress)?;
    if !progress("Saving", expected, expected) {
        return Err("Cancelled".into());
    }
    tmp.as_file().sync_all()?;
    tmp.persist_noclobber(&path)?;
    Ok(path)
}

/// Copy exactly `expected` bytes that start as a ZIP archive does.
fn stream(mut source: impl Read, mut target: impl Write, expected: u64, progress: &mut Progress<'_>) -> Result<()> {
    if expected > MAX_RESTORE_BYTES || expected < ZIP.len() as u64 {
        return Err(NOT_A_RESTORE_IMAGE.into());
    }
    let mut buf = vec![0; 1024 * 1024];
    let mut size = 0;
    loop {
        if !progress("Downloading", size, expected) {
            return Err("Cancelled".into());
        }
        let allowance = (expected - size).saturating_add(1).min(buf.len() as u64) as usize;
        let n = source.read(&mut buf[..allowance])?;
        if n == 0 {
            break;
        }
        if size == 0 && !buf[..n].starts_with(&ZIP[..n.min(ZIP.len())]) {
            return Err(NOT_A_RESTORE_IMAGE.into());
        }
        size += n as u64;
        if size > expected {
            return Err("The restore image is larger than Apple's server said".into());
        }
        target.write_all(&buf[..n])?;
    }
    if size != expected {
        return Err("The restore image download is incomplete".into());
    }
    target.flush()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_plain_ipsw_name_over_https_on_apples_servers_is_fetched() {
        let good = "https://updates.cdn-apple.com/2026FallFCS/ab-12/UniversalMac_27.3.1_26C91_Restore.ipsw";
        assert_eq!(restore_filename(good).unwrap(), "UniversalMac_27.3.1_26C91_Restore.ipsw");
        assert!(restore_filename("https://download.developer.apple.com/a/b.ipsw").is_ok());
        for bad in [
            "http://updates.cdn-apple.com/a/b.ipsw",
            "https://updates.cdn-apple.com.example.net/a/b.ipsw",
            "https://notapple.com/a/b.ipsw",
            "https://user@updates.cdn-apple.com/a/b.ipsw",
            "https://updates.cdn-apple.com:8443/a/b.ipsw",
            "https://updates.cdn-apple.com/a/b.ipsw?x=1",
            "https://updates.cdn-apple.com/a/b.iso",
            "https://updates.cdn-apple.com/a/.ipsw",
            "https://updates.cdn-apple.com/a/con.ipsw",
            "https://updates.cdn-apple.com/a/b%2f.ipsw",
        ] {
            assert!(restore_filename(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_download_must_be_a_zip_of_exactly_the_announced_length_and_can_be_cancelled() {
        let image = [&ZIP[..], b"rest of the archive"].concat();
        let len = image.len() as u64;
        let mut out = Vec::new();
        stream(&image[..], &mut out, len, &mut |_, done, total| done <= total).unwrap();
        assert_eq!(out, image);
        for (bytes, expected) in [(&image[..], len + 1), (&image[..], len - 1), (&b"<html>not it</html>"[..], 19)] {
            assert!(stream(bytes, Vec::new(), expected, &mut |_, _, _| true).is_err());
        }
        assert!(stream(&image[..], Vec::new(), len, &mut |_, _, _| false).is_err());
    }
}
