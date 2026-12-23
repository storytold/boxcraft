//! Curated, versioned sources. Only a catalog ID can initiate a transfer.
use boxcraft_model::Architecture;
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    time::Duration,
};

#[path = "images.rs"]
mod images;
pub use images::IMAGES;

mod direct_iso;
pub use direct_iso::{download_iso, iso_filename};
mod rate;
mod refusal;
pub use rate::TransferRate;
mod restore;
pub use restore::{download_restore, restore_filename, restore_size};

/// Publisher URLs for rolling images without an immutable checksum pin.
pub const ROLLING_INSTALLERS: &[(&str, Architecture, &str)] = &[
    ("GNOME OS Nightly", Architecture::X86_64, "https://os.gnome.org/download/latest/gnome_os_x86_64.iso"),
    ("GNOME OS Nightly", Architecture::Aarch64, "https://os.gnome.org/download/latest/gnome_os_aarch64.iso"),
];

#[derive(Serialize, Debug)]
pub struct Image {
    pub id: &'static str,
    pub name: &'static str,
    pub arch: Architecture,
    pub url: &'static str,
    pub download_size: u64,
    pub sha256: &'static str,
    pub filename: &'static str,
    pub iso_size: u64,
    pub iso_sha256: &'static str,
}

/// The VirtIO driver disc for Windows guests, as the Fedora Project's virtio-win packaging publishes
/// it under "stable". It is fetched and checked like an installer and is never listed as one.
/// BoxCraft neither bundles nor redistributes it. See docs/CATALOG.md for how the pin was made.
pub static DRIVER_DISCS: &[Image] = &[Image {
    id: VIRTIO_WIN,
    name: "VirtIO drivers for Windows 0.1.302",
    // One disc carries the x86, x86-64 and Arm64 drivers. This is the architecture that needs it here.
    arch: Architecture::Aarch64,
    url: "https://fedorapeople.org/groups/virt/virtio-win/direct-downloads/archive-virtio/virtio-win-0.1.302-1/virtio-win-0.1.302.iso",
    download_size: 877373440,
    sha256: "303f7ae40dad495d6ae474fdc571df58958a4dbc5c37a522d80f9a203867949d",
    filename: "virtio-win-0.1.302.iso",
    iso_size: 877373440,
    iso_sha256: "303f7ae40dad495d6ae474fdc571df58958a4dbc5c37a522d80f9a203867949d",
}];
/// The catalog ID of the driver disc.
pub const VIRTIO_WIN: &str = "virtio-win";

/// The pinned driver disc.
pub fn virtio_win() -> &'static Image {
    &DRIVER_DISCS[0]
}

type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
type Progress<'a> = dyn FnMut(&'static str, u64, u64) -> bool + 'a;

pub(crate) fn transfer(
    mut source: impl Read,
    mut target: impl Write,
    size: u64,
    digest: &str,
    phase: &'static str,
    progress: &mut Progress<'_>,
) -> Result<()> {
    let mut hash = Sha256::new();
    let mut buf = vec![0; 256 * 1024];
    let mut n = 0;
    loop {
        if !progress(phase, n, size) {
            return Err("Cancelled".into());
        }
        let count = source.read(&mut buf)?;
        if count == 0 {
            break;
        }
        n += count as u64;
        if n > size {
            return Err("Image exceeds catalog size".into());
        }
        hash.update(&buf[..count]);
        target.write_all(&buf[..count])?;
    }
    if n != size || hex(&hash.finalize()) != digest {
        return Err("Size or SHA-256 mismatch. Check the catalog version or choose a different directory.".into());
    }
    target.flush()?;
    Ok(())
}

/// Lowercase hex, the form the catalog pins and checksum files use.
pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// The system Downloads folder, or the library's media directory on hosts with no such folder.
pub fn download_directory(fallback: &Path) -> PathBuf {
    directories::UserDirs::new()
        .and_then(|dirs| dirs.download_dir().map(Path::to_path_buf))
        .unwrap_or_else(|| fallback.to_path_buf())
}

fn image_for(id: &str) -> Result<&'static Image> {
    IMAGES.iter().chain(DRIVER_DISCS).find(|i| i.id == id).ok_or_else(|| "Unknown catalog ID".into())
}

/// Whether the file at `path` is the pinned image `id`, byte for byte. Nothing is fetched or changed.
pub fn verify_pinned(id: &str, path: &Path, progress: &mut Progress<'_>) -> Result<bool> {
    verify_file(image_for(id)?, path, progress)
}

/// Check a previously downloaded catalog ISO without contacting the network or changing any files.
/// A missing ISO is not an error. A nonregular or mismatched destination is left untouched.
pub fn verify_cached(id: &str, dir: &Path, progress: &mut Progress<'_>) -> Result<Option<PathBuf>> {
    let image = image_for(id)?;
    let path = dir.join(image.filename);
    if verify_file(image, &path, progress)? { Ok(Some(path)) } else { Ok(None) }
}

fn verify_file(image: &Image, path: &Path, progress: &mut Progress<'_>) -> Result<bool> {
    match path.symlink_metadata() {
        Ok(metadata) if metadata.is_file() => {}
        Ok(_) => return Err("Destination must be a regular file".into()),
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(err) => return Err(err.into()),
    }
    let file = File::open(path)?;
    let metadata = file.metadata()?;
    if !metadata.is_file() {
        return Err("Destination must be a regular file".into());
    }
    if metadata.len() != image.iso_size {
        return Err("Size or SHA-256 mismatch. Check the catalog version or choose a different directory.".into());
    }
    transfer(
        file.take(image.iso_size.saturating_add(1)),
        io::sink(),
        image.iso_size,
        image.iso_sha256,
        "Checking existing image",
        progress,
    )?;
    Ok(true)
}

pub fn download(id: &str, dir: &Path, progress: &mut Progress<'_>) -> Result<PathBuf> {
    let image = image_for(id)?;
    let path = dir.join(image.filename);
    fs::create_dir_all(dir)?;
    if verify_file(image, &path, progress)? {
        return Ok(path);
    }
    let config = ureq::Agent::config_builder()
        .https_only(true)
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_recv_response(Some(Duration::from_secs(30)))
        .timeout_global(Some(Duration::from_secs(4 * 3600)))
        .build();
    let response =
        ureq::Agent::new_with_config(config).get(image.url).call().map_err(|err| refusal::explain(image.url, err))?;
    if response.status() != 200 {
        return Err("The server did not return a complete image".into());
    }
    let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
    transfer(response.into_body().into_reader(), &mut tmp, image.download_size, image.sha256, "Downloading", progress)?;
    if image.url.ends_with(".zip") {
        let mut zip = craft_zip::SeekableArchive::open(
            tmp.reopen()?,
            craft_zip::SeekableLimits { max_entries: 8, max_metadata_bytes: 65536, max_total_bytes: image.iso_size },
        )?;
        let entry = zip.open_entry(image.filename, image.iso_size)?.ok_or("Missing installation ISO")?;
        let mut iso = tempfile::NamedTempFile::new_in(dir)?;
        transfer(entry, &mut iso, image.iso_size, image.iso_sha256, "Extracting verified ISO", progress)?;
        tmp = iso;
    }
    if !progress("Saving", image.iso_size, image.iso_size) {
        return Err("Cancelled".into());
    }
    tmp.as_file().sync_all()?;
    tmp.persist_noclobber(&path)?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The packaging scripts fetch and check the same disc this catalog pins.
    #[test]
    fn the_packaging_scripts_pin_the_catalog_driver_disc() {
        let disc = super::virtio_win();
        for (name, script) in [
            ("extract.sh", include_str!("../../../packaging/virtio-win/extract.sh")),
            ("package.ps1", include_str!("../../../packaging/windows/package.ps1")),
        ] {
            for pin in [disc.url, disc.sha256, disc.filename] {
                assert!(script.contains(pin), "{name} does not pin {pin}");
            }
        }
    }
    #[test]
    fn pinned_stream_rejects_wrong_content_truncation_excess_and_cancellation() {
        let digest = hex(&Sha256::digest(b"abc"));
        assert_eq!(digest, "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        for bytes in [&b"ab"[..], b"abcd", b"xyz", b"abc"] {
            assert_eq!(transfer(bytes, Vec::new(), 3, &digest, "test", &mut |_, _, _| true).is_ok(), bytes == b"abc");
        }
        assert!(transfer(&b"abc"[..], Vec::new(), 3, &digest, "test", &mut |_, _, _| false).is_err());
    }
    #[test]
    fn local_verification_distinguishes_missing_matched_mismatched_and_unreadable() {
        let dir = tempfile::tempdir().unwrap();
        let absent = dir.path().join("untouched");
        assert_eq!(verify_cached(IMAGES[0].id, &absent, &mut |_, _, _| true).unwrap(), None);
        assert!(!absent.exists());

        const DIGEST: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        let image = Image { iso_size: 3, iso_sha256: DIGEST, ..IMAGES[0] };
        let path = dir.path().join("iso");
        let mut progress = |phase, read, total| {
            assert_eq!(phase, "Checking existing image");
            assert!(read <= total);
            true
        };
        fs::write(&path, b"abc").unwrap();
        assert!(verify_file(&image, &path, &mut progress).unwrap());
        assert!(verify_file(&image, &path, &mut |_, _, _| false).is_err());
        for wrong in [&b"ab"[..], b"abcd", b"xyz"] {
            fs::write(&path, wrong).unwrap();
            assert!(verify_file(&image, &path, &mut progress).is_err());
            assert_eq!(fs::read(&path).unwrap(), wrong);
        }
        assert!(verify_file(&image, dir.path(), &mut progress).is_err());
        assert!(verify_cached("not-in-the-catalog", dir.path(), &mut progress).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn local_verification_refuses_all_symlinks() {
        let image = &IMAGES[0];
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(image.filename);
        let target = dir.path().join("target");
        std::os::unix::fs::symlink(&target, &path).unwrap();
        assert!(verify_cached(image.id, dir.path(), &mut |_, _, _| true).is_err());
        fs::write(&target, b"elsewhere").unwrap();
        assert!(verify_cached(image.id, dir.path(), &mut |_, _, _| true).is_err());
        assert_eq!(fs::read(&target).unwrap(), b"elsewhere");
    }

    #[test]
    fn no_clobber_or_unlisted_sources() {
        let dir = tempfile::tempdir().unwrap();
        let mut ids = std::collections::HashSet::new();
        // A driver disc is fetched under the same rules as an installer.
        for i in IMAGES.iter().chain(DRIVER_DISCS) {
            assert!(ids.insert(i.id) && i.url.starts_with("https://"));
            assert_eq!(i.iso_sha256.len(), 64);
            assert_eq!(i.sha256.len(), 64);
            assert_eq!(Path::new(i.filename).components().count(), 1);
            let path = dir.path().join(i.filename);
            std::fs::write(&path, b"existing").unwrap();
            assert!(download(i.id, dir.path(), &mut |_, _, _| true).is_err());
            assert_eq!(std::fs::read(path).unwrap(), b"existing");
        }
        assert!(download("https://example.org", dir.path(), &mut |_, _, _| true).is_err());
    }
}
