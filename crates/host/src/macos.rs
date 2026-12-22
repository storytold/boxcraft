//! macOS guests on a Mac with Apple silicon: Apple's restore image, its install and the first boot's
//! unattended setup, all through the Swift helper and Apple's Virtualization framework.
use serde::{Deserialize, Serialize};

/// A macOS restore image as Apple's framework reads it. Nothing in it was downloaded to learn this.
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
pub struct RestoreImage {
    /// Where Apple serves the image, or the local file's address.
    pub url: String,
    /// The macOS version, such as 27.3.1.
    pub version: String,
    pub build: String,
    /// This Mac can run the macOS in the image.
    pub supported: bool,
    /// The fewest virtual CPUs the image's most capable configuration on this Mac needs. 0 when unsupported.
    #[serde(default)]
    pub cpus: u16,
    /// The least memory, in bytes, that configuration needs. 0 when unsupported.
    #[serde(default)]
    pub memory: u64,
}

impl RestoreImage {
    /// The image as the helper describes it in one line of JSON.
    #[cfg(any(test, all(target_os = "macos", target_arch = "aarch64")))]
    fn parse(line: &str) -> Result<Self, String> {
        let image: Self =
            serde_json::from_str(line.trim()).map_err(|_| "Apple's framework did not describe the restore image")?;
        if image.supported && (image.cpus == 0 || image.memory == 0) {
            return Err("Apple's framework did not say what the restore image needs".into());
        }
        Ok(image)
    }
}

/// The account unattended setup makes on a macOS guest's first boot after its install. The guest
/// must be macOS 27 or later; an earlier one ignores it and shows Setup Assistant.
#[derive(Serialize)]
pub struct MacAccount<'a> {
    pub user: &'a str,
    pub full_name: &'a str,
    pub password: &'a str,
    pub autologin: bool,
    /// Turn on Remote Login (SSH) in the guest.
    pub remote_login: bool,
}

/// What kind of guest an Apple disk holds, and for a macOS guest whether this is its first boot with
/// unattended setup.
pub enum AppleGuest<'a> {
    /// A guest with UEFI firmware, such as Linux.
    Generic,
    /// macOS, on the Mac platform its install saved.
    Mac,
    Setup(&'a MacAccount<'a>),
}

/// Ask Apple's framework about the latest restore image for this Mac, or about the file at `ipsw`.
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
pub fn restore_image(ipsw: Option<&std::path::Path>) -> Result<RestoreImage, String> {
    let mut command = super::platform::command("mac-image")?;
    command.env_remove("BOXCRAFT_IPSW");
    if let Some(ipsw) = ipsw {
        let ipsw = ipsw.canonicalize().map_err(|e| format!("Cannot locate the restore image ({e})"))?;
        if !ipsw.is_file() || !ipsw.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("ipsw")) {
            return Err("Choose a regular .ipsw restore image".into());
        }
        command.env("BOXCRAFT_IPSW", ipsw);
    }
    let output = command
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(|e| format!("Cannot start the Apple VM helper ({e})"))?;
    if !output.status.success() {
        return Err(helper_error(&output.stderr, "Apple's framework could not read the restore image."));
    }
    RestoreImage::parse(&String::from_utf8_lossy(&output.stdout))
}

#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
fn helper_error(stderr: &[u8], fallback: &str) -> String {
    let text = String::from_utf8_lossy(stderr);
    text.lines().find(|line| !line.trim().is_empty()).map_or_else(|| fallback.to_owned(), |line| line.trim().to_owned())
}

/// Install macOS from the restore image at `ipsw` onto the leased Apple disk whose EFI path is `efi`.
/// `progress` gets each whole percent and stops the install by returning false. The disk then holds
/// no macOS, and a new install may start over.
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
pub fn install_macos(
    config: &boxcraft_model::Definition,
    efi: &std::path::Path,
    lock: std::fs::File,
    ipsw: &std::path::Path,
    progress: &mut dyn FnMut(u8) -> bool,
) -> Result<(), String> {
    use std::io::{BufRead, BufReader, Read};
    use std::process::Stdio;
    let ipsw = ipsw.canonicalize().map_err(|e| format!("Cannot locate the restore image ({e})"))?;
    if !ipsw.is_file() || !ipsw.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("ipsw")) {
        return Err("Choose a regular .ipsw restore image".into());
    }
    let mut child = super::platform::command("mac-install")?
        .env("BOXCRAFT_EFI", efi)
        .env("BOXCRAFT_IPSW", &ipsw)
        .env("BOXCRAFT_CPUS", config.cpus.to_string())
        .env("BOXCRAFT_MIB", config.memory_mib.to_string())
        .stdin(Stdio::from(lock))
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Cannot start the Apple VM helper ({e})"))?;
    let mut stderr = child.stderr.take().ok_or("The Apple VM helper has no error output")?;
    let errors = std::thread::spawn(move || {
        let mut text = Vec::new();
        let _ = (&mut stderr).take(64 * 1024).read_to_end(&mut text);
        text
    });
    let stdout = child.stdout.take().ok_or("The Apple VM helper has no output")?;
    let mut cancelled = false;
    for line in BufReader::new(stdout).lines() {
        let Ok(line) = line else { break };
        if let Some(percent) = line.strip_prefix("P ").and_then(|n| n.trim().parse::<u8>().ok())
            && !progress(percent.min(100))
        {
            cancelled = true;
            let _ = child.kill();
            break;
        }
    }
    let status = child.wait().map_err(|e| e.to_string())?;
    let errors = errors.join().unwrap_or_default();
    if cancelled {
        return Err("Cancelled. This machine's disk holds no macOS. Install again to start over.".into());
    }
    if !status.success() {
        return Err(helper_error(&errors, "The macOS install did not finish."));
    }
    Ok(())
}

#[test]
fn the_helper_description_of_a_restore_image_is_read_and_a_supported_one_needs_its_minimums() {
    let line = r#"{"build":"26C91","cpus":2,"memory":4294967296,"supported":true,"url":"https:\/\/updates.cdn-apple.com\/a.ipsw","version":"27.3.1"}"#;
    let image = RestoreImage::parse(line).unwrap();
    assert!(image.supported && image.url.ends_with("/a.ipsw") && image.cpus > 0 && image.memory > 0);
    let unsupported = RestoreImage::parse(r#"{"build":"1","supported":false,"url":"file:///a.ipsw","version":"12.0"}"#);
    assert!(!unsupported.unwrap().supported);
    for bad in ["", "not json", r#"{"build":"1","supported":true,"url":"u","version":"27.0"}"#] {
        assert!(RestoreImage::parse(bad).is_err(), "{bad}");
    }
}
