//! macOS guests, which only a Mac with Apple silicon runs: Apple's Virtualization framework installs
//! macOS from Apple's restore image and gives the guest Apple's paravirtualized GPU, with Metal.
use crate::{Architecture, Definition, LiveSession, MachineId, Manager, Network};
pub use boxcraft_host::{MacAccount, RestoreImage};
use std::path::{Path, PathBuf};

/// The guest label that makes a machine a macOS guest. Labels that start with it count too.
pub const MACOS: &str = "macOS";
/// Why every other computer refuses a macOS guest.
pub const MACOS_HOST: &str =
    "macOS guests need a Mac with Apple silicon. Apple's framework runs them on no other computer.";
/// The disk a new macOS guest is given. The disk grows as it is used.
pub const MACOS_DISK_GIB: u32 = 80;
/// The smallest disk BoxCraft installs macOS on. Apple's framework names no minimum, and an install
/// with its updates does not fit in less.
pub const MACOS_MIN_DISK_GIB: u32 = 40;
/// The free space an install asks for on the library's volume. Apple's installer unpacks part of the
/// restore image in the temporary folder and writes macOS to the new disk: 40% into an install of macOS
/// 27.3.1, those had taken 7.4 GB and 5.6 GB.
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
const MACOS_INSTALL_FREE_GIB: u64 = 30;
/// The memory a new macOS guest is given, unless the restore image needs more.
const MACOS_MEMORY_MIB: u32 = 8192;
const MACOS_CPUS: u16 = 4;
/// What Setup Assistant would otherwise show, which unattended setup answers for the user.
pub const MACOS_LICENSE: &str = "Setup Assistant shows Apple's software licence agreement for macOS on the guest's first boot. Unattended setup answers Setup Assistant for you, so it starts only when you accept that licence yourself.";
/// What unattended setup needs from the guest.
pub const MACOS_SETUP_NOTE: &str = "Unattended setup needs macOS 27 or later in the guest and on this Mac. An earlier guest ignores it and shows Setup Assistant.";

/// Whether a machine is a macOS guest, as its label says.
pub fn is_macos(config: &Definition) -> bool {
    config.guest.starts_with(MACOS)
}

/// Ask Apple's framework for the latest macOS restore image this Mac supports, or about the local `.ipsw`
/// at `ipsw`. Only a description is fetched, never the image.
pub fn macos_image(ipsw: Option<&Path>) -> Result<RestoreImage, String> {
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    return boxcraft_host::restore_image(ipsw);
    #[cfg(not(all(target_os = "macos", target_arch = "aarch64")))]
    {
        let _ = ipsw;
        Err(MACOS_HOST.into())
    }
}

/// The download size of a restore image Apple serves, as its server says. None for a local file.
pub fn macos_download_size(image: &RestoreImage) -> Result<Option<u64>, String> {
    if image.url.starts_with("file:") {
        return Ok(None);
    }
    boxcraft_io::catalog::restore_size(&image.url).map(Some).map_err(|e| e.to_string())
}

/// Download the restore image Apple serves into `dir`, as the user asked after seeing its size.
pub fn download_macos(
    image: &RestoreImage,
    dir: &Path,
    progress: &mut dyn FnMut(&'static str, u64, u64) -> bool,
) -> Result<PathBuf, String> {
    if image.url.starts_with("file:") {
        return Err("This restore image is already on this computer.".into());
    }
    // A download that cannot fit is refused before it starts, with the size Apple's server gave.
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    if let Some(size) = macos_download_size(image)? {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        boxcraft_io::storage::free_space(dir, size.saturating_add(1 << 30)).map_err(|e| e.to_string())?;
    }
    boxcraft_io::catalog::download_restore(&image.url, dir, progress).map_err(|e| e.to_string())
}

/// What a new macOS guest of this image is given: at least what the image needs, on Arm64 with NAT.
pub fn suggest_macos(image: &RestoreImage, base: Definition) -> Definition {
    let needs_mib = u32::try_from(image.memory.div_ceil(1024 * 1024)).unwrap_or(u32::MAX);
    Definition {
        name: format!("macOS {}", image.version),
        guest: MACOS.into(),
        cpus: MACOS_CPUS.max(image.cpus),
        memory_mib: MACOS_MEMORY_MIB.max(needs_mib),
        disk_gib: MACOS_DISK_GIB,
        architecture: Architecture::Aarch64,
        firmware: crate::Firmware::Uefi,
        network: Network::Nat,
        ..base
    }
}

/// Why a macOS guest cannot be installed with these settings, or None.
pub fn macos_refusal(config: &Definition, image: Option<&RestoreImage>) -> Option<String> {
    if !cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        return Some(MACOS_HOST.into());
    }
    if !is_macos(config) {
        return Some(format!("Set this machine's guest OS to {MACOS} first."));
    }
    if config.architecture.resolved() != Architecture::Aarch64 {
        return Some("A macOS guest is an Arm64 machine. Set the architecture to Arm64.".into());
    }
    if config.disk_gib < MACOS_MIN_DISK_GIB {
        return Some(format!("macOS needs a disk of at least {MACOS_MIN_DISK_GIB} GiB here."));
    }
    if !matches!(config.network, Network::Nat | Network::Disconnected) {
        return Some("A macOS guest has NAT or no network. Choose NAT in Settings.".into());
    }
    if config.tpm {
        return Some("Apple's framework gives a macOS guest no TPM. Turn the TPM off in Settings.".into());
    }
    let image = image?;
    if !image.supported {
        return Some(format!("This Mac cannot run macOS {} ({}).", image.version, image.build));
    }
    let needs_mib = image.memory.div_ceil(1024 * 1024);
    if config.cpus < image.cpus || u64::from(config.memory_mib) < needs_mib {
        return Some(format!(
            "macOS {} needs at least {} virtual CPUs and {needs_mib} MiB of memory.",
            image.version, image.cpus
        ));
    }
    None
}

/// Check an account for unattended setup before anything starts. Apple's framework checks it again.
pub fn validate_mac_account(account: &MacAccount<'_>) -> Result<(), String> {
    let user = account.user;
    if user.is_empty()
        || user.len() > 31
        || !user.starts_with(|c: char| c.is_ascii_lowercase())
        || !user.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"._-".contains(&b))
    {
        return Err("Enter an account name of up to 31 lowercase letters, digits, dots, dashes or underscores, starting with a letter.".into());
    }
    let name = account.full_name;
    if name.trim().is_empty() || name.trim() != name || name.chars().count() > 80 || name.chars().any(char::is_control)
    {
        return Err("Enter a full name of up to 80 characters.".into());
    }
    let password = account.password;
    if password.is_empty() || password.chars().count() > 128 || password.chars().any(char::is_control) {
        return Err("Enter a password of up to 128 characters, with no line breaks.".into());
    }
    Ok(())
}

impl Manager {
    /// Install macOS from the restore image at `ipsw` on machine `id`, making its Apple disk first when it
    /// has none. `progress` gets each whole percent and stops the install by returning false. A stopped or
    /// failed install leaves a disk with no macOS, which another install may use.
    pub fn install_macos(
        &mut self,
        id: MachineId,
        ipsw: &Path,
        progress: &mut dyn FnMut(u8) -> bool,
    ) -> Result<(), String> {
        let machine = self.get(id).map_err(|e| e.to_string())?;
        if let Some(refusal) = macos_refusal(&machine.config, None) {
            return Err(refusal);
        }
        if self.is_running(id) {
            return Err("This machine is running. Power it off first.".into());
        }
        #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
        {
            let root = self.path().parent().unwrap_or(Path::new("."));
            boxcraft_io::storage::free_space(root, MACOS_INSTALL_FREE_GIB << 30).map_err(|_| {
                format!(
                    "Free at least {MACOS_INSTALL_FREE_GIB} GB on the library's disk first. Apple's installer unpacks the restore image and writes macOS to the new disk."
                )
            })?;
            if machine.disk.is_none() {
                self.allocate_disk_on(id, crate::EngineChoice::Native)?;
            } else if self.disk_engine(id) != Some(crate::DiskEngine::Apple) {
                return Err("This machine's disk is not an Apple Virtualization disk, which macOS needs. Make a new machine for macOS.".into());
            }
            let lease = self.lease(id)?;
            if lease.apple_macos().map_err(|e| e.to_string())? {
                return Err("macOS is already installed on this machine's disk.".into());
            }
            let _ = lease.apple_install_leftovers();
            let (efi, lock) = lease.apple_boot_files().map_err(|e| e.to_string())?;
            let config = self.get(id).map_err(|e| e.to_string())?.config.clone();
            let installed = boxcraft_host::install_macos(&config, &efi, lock, ipsw, progress);
            if installed.is_err() {
                let _ = lease.apple_install_leftovers();
            }
            installed
        }
        // `macos_refusal` already refused every other host.
        #[cfg(not(all(target_os = "macos", target_arch = "aarch64")))]
        {
            let _ = (ipsw, progress);
            Err(MACOS_HOST.into())
        }
    }

    /// Whether macOS is installed on this machine's disk.
    pub fn macos_installed(&self, id: MachineId) -> Result<bool, String> {
        if self.get(id).map_err(|e| e.to_string())?.disk.is_none()
            || self.disk_engine(id) != Some(crate::DiskEngine::Apple)
        {
            return Ok(false);
        }
        #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
        return self.lease(id)?.apple_macos().map_err(|e| e.to_string());
        #[cfg(not(all(target_os = "macos", target_arch = "aarch64")))]
        Ok(false)
    }

    /// The first boot of a macOS guest after its install, with unattended setup making `account`. `embedded`
    /// gives the desktop's console, else the guest runs detached as after `start`. Refused unless the user
    /// accepted Apple's licence, which Setup Assistant would otherwise show.
    pub fn start_macos_setup(
        &self,
        id: MachineId,
        account: &MacAccount<'_>,
        accept_license: bool,
        embedded: bool,
    ) -> Result<LiveSession, String> {
        if !accept_license {
            return Err(MACOS_LICENSE.into());
        }
        validate_mac_account(account)?;
        #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
        return self.apple_start_as(id, None, &Default::default(), embedded, Some(account));
        #[cfg(not(all(target_os = "macos", target_arch = "aarch64")))]
        {
            let _ = (id, embedded);
            Err(MACOS_HOST.into())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn image(cpus: u16, gib: u64) -> RestoreImage {
        RestoreImage {
            url: "https://updates.cdn-apple.com/a/b.ipsw".into(),
            version: "27.3.1".into(),
            build: "26C91".into(),
            supported: true,
            cpus,
            memory: gib << 30,
        }
    }

    #[test]
    fn a_suggested_guest_has_at_least_what_the_image_needs_and_no_less_than_the_usual() {
        let small = suggest_macos(&image(2, 4), Definition::default());
        let large = suggest_macos(&image(16, 64), Definition::default());
        assert!(is_macos(&small) && small.validate().is_ok());
        assert!(small.cpus >= 2 && u64::from(small.memory_mib) >= 4 << 10);
        assert!(large.cpus >= 16 && u64::from(large.memory_mib) >= 64 << 10);
        assert!(large.cpus > small.cpus && large.memory_mib > small.memory_mib);
        assert!(small.disk_gib >= MACOS_MIN_DISK_GIB && small.architecture == Architecture::Aarch64);
    }

    #[test]
    fn settings_below_the_image_or_off_the_mac_platform_are_refused() {
        let ok = suggest_macos(&image(2, 4), Definition::default());
        let refused = |config: &Definition, image: Option<&RestoreImage>| macos_refusal(config, image);
        if !cfg!(all(target_os = "macos", target_arch = "aarch64")) {
            assert_eq!(refused(&ok, None).as_deref(), Some(MACOS_HOST));
            return;
        }
        assert_eq!(refused(&ok, Some(&image(2, 4))), None);
        assert!(refused(&ok, Some(&image(8, 4))).is_some_and(|why| why.contains("at least")));
        assert!(refused(&ok, Some(&image(2, 64))).is_some_and(|why| why.contains("at least")));
        assert!(refused(&ok, Some(&RestoreImage { supported: false, ..image(2, 4) })).is_some());
        for changed in [
            Definition { guest: "Ubuntu".into(), ..ok.clone() },
            Definition { architecture: Architecture::X86_64, ..ok.clone() },
            Definition { disk_gib: MACOS_MIN_DISK_GIB - 1, ..ok.clone() },
            Definition { network: Network::Bridged, ..ok.clone() },
            Definition { tpm: true, ..ok.clone() },
        ] {
            assert!(refused(&changed, None).is_some(), "{changed:?}");
        }
    }

    #[test]
    fn an_unattended_account_needs_a_plain_name_and_a_one_line_password() {
        let account =
            |user, full_name, password| MacAccount { user, full_name, password, autologin: false, remote_login: false };
        assert!(validate_mac_account(&account("ada", "Ada Lovelace", "correct horse")).is_ok());
        for bad in [
            account("", "Ada", "pw"),
            account("Ada", "Ada", "pw"),
            account("1ada", "Ada", "pw"),
            account("ada lovelace", "Ada", "pw"),
            account("ada", " ", "pw"),
            account("ada", "Ada", ""),
            account("ada", "Ada", "two\nlines"),
        ] {
            assert!(validate_mac_account(&bad).is_err());
        }
    }
}
