//! Native host discovery, independent of the desktop and VM library.
use serde::Serialize;
mod console;
mod devices;
mod emulation;
#[cfg(target_os = "windows")]
mod hyperv;
mod keys;
mod live;
pub mod pointer;
pub use console::{Console, Control, Frame, Notice};
pub use devices::{Device, Gpu, GpuReadiness, GroupMember, Passthrough, devices, gpu_readiness};
pub use emulation::{NO_QEMU, boot_emulated, emulates, find_qemu, find_qemu_for, hypervisor_qemu, live_compatibility};
pub use keys::{GuestKey, TYPE_LIMIT, typed_keys, typed_qcodes};
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
pub use live::boot_apple_disk;
pub use live::boot_desktop;
#[cfg(qemu_host)]
pub use live::boot_headless;
#[cfg(target_os = "windows")]
pub use live::boot_hyperv_disk;
pub use live::{boot_with_devices, compatibility};
#[cfg(any(target_os = "windows", target_os = "macos"))]
#[path = "native.rs"]
mod platform;
#[cfg(target_os = "windows")]
mod windows;
pub use live::LiveSession;
pub use pointer::{PointerButton, PointerStep};
/// The QEMU that runs guests with the Windows Hypervisor Platform, or why Hyper-V runs them instead.
#[cfg(target_os = "windows")]
pub use windows::{private_dir, ready as qemu_engine};
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
pub mod vz;
#[cfg(all(not(all(target_os = "macos", target_arch = "aarch64")), any(target_os = "macos", all(test, unix))))]
mod vz;
use std::env::consts::{ARCH, OS};

/// A point-in-time, path-free sample of a running managed guest. Disk
/// counters cover the system disk since this QEMU process started.
#[derive(Clone, Debug, Serialize)]
pub struct Activity {
    pub state: String,
    pub cpus: usize,
    pub memory_bytes: u64,
    /// What the balloon currently leaves the guest of `memory_bytes`. Absent in a session without a balloon.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub balloon_bytes: Option<u64>,
    /// Memory the guest's balloon driver reports as available to programs. Absent until the driver reports.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub guest_available_bytes: Option<u64>,
    pub nat: bool,
    pub optical_media: bool,
    pub read_bytes: u64,
    pub written_bytes: u64,
    /// The address and port where other VNC clients can reach this guest. Absent while the remote display is closed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remote_display: Option<String>,
}

/// What the QEMU guest agent or Hyper-V's key-value daemon in a running guest reports. The guest writes every field.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct GuestInfo {
    pub os: String,
    pub hostname: String,
    /// Without loopback and link-local addresses.
    pub addresses: Vec<String>,
}

/// One finished guest command. Each output stream holds at most 1 MiB.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct GuestExec {
    pub exit_code: Option<i64>,
    pub signal: Option<i64>,
    pub stdout: String,
    pub stderr: String,
    pub truncated: bool,
}

pub const NO_GUEST_AGENT: &str =
    "The guest agent did not answer. Install and start qemu-guest-agent in the running guest, then try again.";

#[derive(Debug, Serialize)]
pub struct Host {
    pub os: &'static str,
    pub arch: &'static str,
    pub backend: &'static str,
    pub parallelism: Option<usize>,
    pub status: Status,
    /// The QEMU system emulator for this host's architecture that BoxCraft would start. Absent when none is found.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub qemu: Option<Qemu>,
    /// Why guests use `backend` rather than QEMU, on a host where QEMU is the first choice.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fallback: Option<String>,
}

/// Which QEMU is in use and where it came from.
#[derive(Clone, Debug, Serialize)]
pub struct Qemu {
    pub path: std::path::PathBuf,
    /// The first line QEMU prints for `--version`, or why it printed none.
    pub version: String,
    pub origin: boxcraft_model::tools::Origin,
}

impl Qemu {
    pub fn probe() -> Option<Self> {
        #[cfg(target_os = "windows")]
        let found = windows::qemu().ok()?;
        #[cfg(not(target_os = "windows"))]
        let found = boxcraft_model::tools::find(boxcraft_model::tools::Tool::native_qemu())?;
        let mut command = std::process::Command::new(&found.path);
        #[cfg(target_os = "windows")]
        std::os::windows::process::CommandExt::creation_flags(&mut command, windows::CREATE_NO_WINDOW);
        let version = command
            .arg("--version")
            .stdin(std::process::Stdio::null())
            .output()
            .map(|out| version_line(&String::from_utf8_lossy(&out.stdout)))
            .unwrap_or_else(|e| format!("could not run ({e})"));
        Some(Self { path: found.path, version, origin: found.origin })
    }

    /// "11.1.4, bundled" for display.
    pub fn summary(&self) -> String {
        let origin = match self.origin {
            boxcraft_model::tools::Origin::Bundled => "bundled with BoxCraft",
            boxcraft_model::tools::Origin::System => "installed on this computer",
        };
        format!("QEMU {}, {origin}", self.version)
    }

    /// The short line for the host panel: "QEMU 11.2.0 installed", or "bundled" for BoxCraft's own copy.
    pub fn status_line(&self) -> String {
        let origin = match self.origin {
            boxcraft_model::tools::Origin::Bundled => "bundled",
            boxcraft_model::tools::Origin::System => "installed",
        };
        format!("QEMU {} {origin}", self.version)
    }
}

fn version_line(text: &str) -> String {
    let line = text.lines().next().unwrap_or("").trim();
    let line = line.strip_prefix("QEMU emulator version ").unwrap_or(line);
    if line.is_empty() { "no version printed".into() } else { line.chars().take(120).collect() }
}

#[test]
fn the_qemu_version_is_read_from_its_first_line() {
    assert_eq!(
        version_line("QEMU emulator version 11.1.4 (BoxCraft bundle r1)\nCopyright"),
        "11.1.4 (BoxCraft bundle r1)"
    );
    assert_eq!(version_line(""), "no version printed");
}

#[derive(Debug, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum Status {
    Available { api_version: i32, max_vcpus: usize },
    Unavailable { reason: String },
    NativeReady,
    Planned,
    Unsupported,
}

impl Host {
    pub fn probe() -> Self {
        #[cfg(target_os = "windows")]
        let fallback = match windows::ready() {
            Ok(_) => return Self::with("QEMU with Windows Hypervisor Platform", Status::NativeReady, None),
            Err(reason) => Some(format!("Guests run in Hyper-V. {reason}")),
        };
        #[cfg(not(target_os = "windows"))]
        let fallback = None;
        let (backend, status) = platform::probe();
        Self::with(backend, status, fallback)
    }
    fn with(backend: &'static str, status: Status, fallback: Option<String>) -> Self {
        Self {
            os: OS,
            arch: ARCH,
            backend,
            parallelism: std::thread::available_parallelism().ok().map(usize::from),
            status,
            qemu: Qemu::probe(),
            fallback,
        }
    }
}

/// One pcap file in a machine's captures folder. Its contents are whatever the guest sent and received.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct TrafficCapture {
    pub name: String,
    pub bytes: u64,
    pub recording: bool,
}
/// A traffic capture stops by itself at this size.
pub const CAPTURE_LIMIT: u64 = 256 * 1024 * 1024;

/// The CPU flag of the host's virtualization extension when the kernel lets KVM guests use it, or why they cannot.
pub fn nested_virtualization() -> Result<&'static str, String> {
    let read = |module: &str| std::fs::read_to_string(format!("/sys/module/{module}/parameters/nested")).ok();
    nested_flag(read("kvm_intel").as_deref(), read("kvm_amd").as_deref())
}

fn nested_flag(intel: Option<&str>, amd: Option<&str>) -> Result<&'static str, String> {
    let (module, flag, value) = match (intel, amd) {
        (Some(value), _) => ("kvm_intel", "vmx", value),
        (None, Some(value)) => ("kvm_amd", "svm", value),
        _ => {
            return Err(
                "Nested virtualization needs the kvm_intel or kvm_amd kernel module, and neither is loaded.".into()
            );
        }
    };
    if matches!(value.trim(), "Y" | "1") {
        Ok(flag)
    } else {
        Err(format!("The host kernel has nested virtualization turned off. Reload {module} with nested=1 to allow it."))
    }
}

#[test]
fn nested_virtualization_follows_the_kernel_module_parameter() {
    assert_eq!(nested_flag(Some("Y\n"), None), Ok("vmx"));
    assert_eq!(nested_flag(None, Some("1\n")), Ok("svm"));
    assert!(nested_flag(Some("N\n"), None).unwrap_err().contains("kvm_intel"));
    assert!(nested_flag(None, Some("0\n")).unwrap_err().contains("kvm_amd"));
    assert!(nested_flag(None, None).unwrap_err().contains("neither"));
}

/// Explicit diagnostic only. Never maps RAM, attaches media or starts a vCPU.
pub fn check_vm_creation() -> Result<(), String> {
    platform::check_vm_creation()
}

#[cfg(all(target_os = "linux", any(target_arch = "x86_64", target_arch = "aarch64")))]
mod platform {
    use super::Status;
    use kvm_ioctls::Kvm;

    fn open() -> Result<Kvm, String> {
        let kvm = Kvm::new().map_err(|error| {
            format!("Cannot open /dev/kvm ({error}). Check KVM availability and device permissions.")
        })?;
        let version = kvm.get_api_version();
        if version != 12 {
            return Err(format!("KVM API 12 required, got {version}"));
        }
        Ok(kvm)
    }

    pub fn probe() -> (&'static str, Status) {
        let status = match open() {
            Ok(kvm) => Status::Available { api_version: kvm.get_api_version(), max_vcpus: kvm.get_max_vcpus() },
            Err(reason) => Status::Unavailable { reason },
        };
        ("KVM", status)
    }

    pub fn check_vm_creation() -> Result<(), String> {
        open()?.create_vm().map(drop).map_err(|error| format!("KVM_CREATE_VM failed ({error})"))
    }
}

#[cfg(not(any(
    target_os = "windows",
    target_os = "macos",
    all(target_os = "linux", any(target_arch = "x86_64", target_arch = "aarch64"))
)))]
mod platform {
    use super::{OS, Status};

    pub fn probe() -> (&'static str, Status) {
        match OS {
            "windows" => ("Windows Hypervisor Platform", Status::Planned),
            "macos" => ("Virtualization.framework", Status::Planned),
            "freebsd" => ("bhyve", Status::Planned),
            _ => ("None", Status::Unsupported),
        }
    }

    pub fn check_vm_creation() -> Result<(), String> {
        Err(format!("VM creation check is unavailable on {OS}"))
    }
}

#[cfg(qemu_host)]
pub mod managed;

/// Whether QEMU can run this machine from a disk on this host, with the firmware the disk gets. Linux
/// always can. A Mac needs QEMU's system emulator for the machine's architecture, and Windows QEMU
/// with the Windows Hypervisor Platform. Every host needs qemu-img, and UEFI its firmware pair.
#[cfg(qemu_host)]
pub fn qemu_disk(config: &boxcraft_model::Definition) -> Result<boxcraft_model::Firmware, String> {
    use boxcraft_model::{Architecture, Firmware, firmware, tools};
    if cfg!(target_os = "linux") {
        return compatibility(config);
    }
    #[cfg(target_os = "windows")]
    windows::ready()?;
    #[cfg(target_os = "macos")]
    find_qemu_for(config)?;
    tools::find(tools::Tool::QemuImg).ok_or("QEMU's qemu-img was not found beside its system emulator")?;
    let uefi = || {
        // A Secure Boot build is not what a machine without the setting starts.
        let plain = boxcraft_model::SecureBoot::Off;
        let pairs = firmware::pairs_for(config.architecture)?;
        let found = pairs.iter().find(|pair| pair.secure == plain).map(|_| Firmware::Uefi);
        // The paths in the usual message are Linux's.
        found.ok_or_else(|| match cfg!(target_os = "windows") {
            true => format!(
                "QEMU for Windows installs UEFI code without the variables template a disk needs. Set {} and {} to a matching code and variables file, or use BIOS.",
                firmware::CODE_ENV,
                firmware::VARS_ENV
            ),
            false => firmware::missing(plain),
        })
    };
    match (config.architecture.resolved(), config.firmware) {
        (Architecture::Aarch64, Firmware::Auto | Firmware::Uefi) if cfg!(target_os = "macos") => uefi(),
        (Architecture::Aarch64, _) => Err("Arm64 guests start with UEFI firmware, on an Apple silicon Mac".into()),
        (Architecture::X86, Firmware::Uefi) => Err("32-bit guests currently need BIOS".into()),
        // QEMU for Windows installs UEFI code without its variables template, so Automatic is UEFI only where a pair exists.
        (Architecture::X86_64, Firmware::Auto) if cfg!(target_os = "windows") => Ok(uefi().unwrap_or(Firmware::Bios)),
        (_, Firmware::Auto | Firmware::Bios) => Ok(Firmware::Bios),
        (_, Firmware::Uefi) => uefi(),
    }
}

/// A flash drive argument for a firmware file the host owner installed, in that file's own format.
#[cfg(qemu_host)]
fn pflash(unit: u8, file: &std::path::Path, mode: &str) -> Result<String, String> {
    let (format, _) = boxcraft_model::firmware::image(file)
        .map_err(|e| format!("Cannot read UEFI firmware {} ({e})", file.display()))?;
    Ok(format!(
        "if=pflash,unit={unit},format={},{mode},file={}",
        format.name(),
        file.to_str().ok_or("Use UTF-8 paths")?.replace(',', ",,")
    ))
}

/// The pointer the console places exactly: a USB tablet. A legacy PC carries it on a UHCI controller, which
/// systems from before xHCI can drive. A guest with no USB driver keeps using the PS/2 mouse.
pub(crate) fn tablet(legacy: bool) -> [&'static str; 4] {
    [
        "-device",
        if legacy { "piix3-usb-uhci,id=pointer" } else { "qemu-xhci,id=pointer" },
        "-device",
        "usb-tablet,bus=pointer.0",
    ]
}

fn no_swtpm() -> String {
    if boxcraft_model::tools::sandboxed() {
        return "The TPM needs swtpm, which this Flatpak does not include and the sandbox cannot take from the system. Turn the TPM off in Settings, or use BoxCraft outside Flatpak.".into();
    }
    "The TPM needs swtpm, which was not found with BoxCraft or on PATH. Install the swtpm package, or turn the TPM off in Settings.".into()
}

/// QEMU cannot lock a file on the Flatpak document portal and refuses to open it, so a picked ISO
/// or floppy image is opened without locks: nothing then stops a second guest writing to the same image.
fn portal_lock(path: &str) -> &'static str {
    if boxcraft_model::tools::on_document_portal(path) { ",file.locking=off" } else { "" }
}

/// Whether this host can give a disk guest a TPM 2.0 device, with the reason when it cannot.
/// The resolver this computer's names go through when every one it lists is a loopback address,
/// such as a local DNS proxy. Apple's NAT hands its guests a DNS server that forwards to the host's
/// resolvers, and it cannot reach one on the host's loopback, so such a guest is online without
/// name lookups. None when a resolver is on the network, or none is listed.
pub fn loopback_resolver() -> Option<std::net::IpAddr> {
    loopback_only(&std::fs::read_to_string("/etc/resolv.conf").ok()?)
}

fn loopback_only(resolv_conf: &str) -> Option<std::net::IpAddr> {
    let servers: Vec<std::net::IpAddr> = resolv_conf
        .lines()
        .filter_map(|line| line.trim().strip_prefix("nameserver"))
        .filter_map(|rest| rest.trim().split('%').next()?.parse().ok())
        .collect();
    servers.iter().all(std::net::IpAddr::is_loopback).then(|| servers.first().copied()).flatten()
}

pub fn tpm_available() -> Result<(), String> {
    if !cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        return Err(
            "BoxCraft provides a TPM on Linux x86-64 hosts only. Turn the TPM off to start this machine here.".into()
        );
    }
    boxcraft_model::tools::find(boxcraft_model::tools::Tool::Swtpm).map(drop).ok_or_else(no_swtpm)
}

/// Whether QEMU can give this machine a TPM 2.0 device here: any disk guest on Linux x86-64, and an
/// Arm64 guest on an Apple silicon Mac, where swtpm comes from Homebrew.
pub fn tpm_for(config: &boxcraft_model::Definition) -> Result<(), String> {
    use boxcraft_model::tools::{Tool, find};
    if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        if config.architecture.resolved() != boxcraft_model::Architecture::Aarch64 {
            return Err(
                "On a Mac, BoxCraft provides a TPM to Arm64 guests only. Turn the TPM off to start this machine here."
                    .into(),
            );
        }
        return find(Tool::Swtpm).map(drop).ok_or_else(|| {
            "The TPM needs swtpm, which was not found with BoxCraft or in Homebrew. Install it with `brew install swtpm`, or turn the TPM off (edit --tpm false).".into()
        });
    }
    tpm_available()
}

/// Whether this host can start a disk guest with this Secure Boot setting, with the reason when it cannot.
pub fn secure_boot_available(mode: boxcraft_model::SecureBoot) -> Result<(), String> {
    if mode.is_off() {
        return Ok(());
    }
    if !cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        return Err(NO_SECURE_BOOT.into());
    }
    boxcraft_model::firmware::pick(mode).map(drop)
}

const NO_SECURE_BOOT: &str = "BoxCraft provides Secure Boot for a start from disk on a Linux x86-64 host only. Turn Secure Boot off in Settings to start this machine this way.";

/// Only a QEMU disk boot on Linux configures Secure Boot. Every other start refuses a machine that asks for it.
fn no_secure_boot(config: &boxcraft_model::Definition) -> Result<(), String> {
    if config.secure_boot.is_off() { Ok(()) } else { Err(NO_SECURE_BOOT.into()) }
}

/// Open the system tool that fixes the given unavailable reason. Nothing changes without the user.
pub fn open_hypervisor_setup(reason: &str) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    return platform::open_hypervisor_setup(reason);
    #[cfg(not(target_os = "windows"))]
    Err(format!("Only Windows has Hyper-V setup to open ({reason})"))
}

#[cfg(test)]
#[test]
fn only_a_resolver_list_of_loopback_addresses_counts_as_one_apples_nat_cannot_reach() {
    let proxy = "# local proxy\nnameserver 127.0.2.2\nnameserver ::1\n";
    assert!(loopback_only(proxy).is_some_and(|ip| ip.is_loopback()));
    // One resolver on the network is enough for the guest's lookups.
    assert_eq!(loopback_only("nameserver 127.0.0.1\nnameserver 192.168.1.1\n"), None);
    assert_eq!(loopback_only("search example.test\nnameserver 100.100.100.100\nnameserver fe80::1%en0\n"), None);
    assert_eq!(loopback_only("# no resolvers\n"), None);
}
