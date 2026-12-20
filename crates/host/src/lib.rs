//! Native host discovery, independent of the desktop and VM library.
use serde::Serialize;
mod console;
mod devices;
mod emulation;
#[cfg(target_os = "windows")]
mod hyperv;
mod keys;
mod live;
pub use console::{Console, Control, Frame, Notice};
pub use devices::{Device, Gpu, GpuReadiness, GroupMember, Passthrough, devices, gpu_readiness};
pub use emulation::boot_emulated;
pub use keys::GuestKey;
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
pub use live::boot_apple_disk;
pub use live::boot_desktop;
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub use live::boot_headless;
#[cfg(target_os = "windows")]
pub use live::boot_hyperv_disk;
pub use live::{boot_with_devices, compatibility};
#[cfg(any(target_os = "windows", target_os = "macos"))]
#[path = "native.rs"]
mod platform;
pub use live::LiveSession;
#[cfg(any(target_os = "macos", all(test, unix)))]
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

/// What the QEMU guest agent in a running guest reports. The guest writes every field.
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
        let (backend, status) = platform::probe();
        Self {
            os: OS,
            arch: ARCH,
            backend,
            parallelism: std::thread::available_parallelism().ok().map(usize::from),
            status,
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

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub mod managed;

/// A flash drive argument for a firmware file the host owner installed, in that file's own format.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn pflash(unit: u8, file: &std::path::Path, mode: &str) -> Result<String, String> {
    let (format, _) = boxcraft_model::firmware::image(file)
        .map_err(|e| format!("Cannot read UEFI firmware {} ({e})", file.display()))?;
    Ok(format!(
        "if=pflash,unit={unit},format={},{mode},file={}",
        format.name(),
        file.to_str().ok_or("Use UTF-8 paths")?.replace(',', ",,")
    ))
}

const NO_SWTPM: &str =
    "The TPM needs swtpm, which was not found on PATH. Install the swtpm package, or turn the TPM off in Settings.";

/// Whether this host can give a disk guest a TPM 2.0 device, with the reason when it cannot.
pub fn tpm_available() -> Result<(), String> {
    if !cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        return Err(
            "BoxCraft provides a TPM on Linux x86-64 hosts only. Turn the TPM off to start this machine here.".into()
        );
    }
    swtpm_on(std::env::var_os("PATH").as_deref())
}

fn swtpm_on(path: Option<&std::ffi::OsStr>) -> Result<(), String> {
    let found = path.is_some_and(|path| std::env::split_paths(path).any(|dir| dir.join("swtpm").is_file()));
    if found { Ok(()) } else { Err(NO_SWTPM.into()) }
}

#[test]
fn a_missing_swtpm_is_reported_with_what_to_install() {
    let dir = tempfile::tempdir().unwrap();
    let path = std::env::join_paths([dir.path()]).unwrap();
    assert!(swtpm_on(Some(&path)).unwrap_err().contains("Install the swtpm package"));
    assert!(swtpm_on(None).is_err());
    std::fs::write(dir.path().join("swtpm"), "").unwrap();
    assert_eq!(swtpm_on(Some(&path)), Ok(()));
}

/// Open the system tool that fixes the given unavailable reason. Nothing changes without the user.
pub fn open_hypervisor_setup(reason: &str) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    return platform::open_hypervisor_setup(reason);
    #[cfg(not(target_os = "windows"))]
    Err(format!("Only Windows has Hyper-V setup to open ({reason})"))
}
