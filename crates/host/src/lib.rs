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
    pub nat: bool,
    pub optical_media: bool,
    pub read_bytes: u64,
    pub written_bytes: u64,
}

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

/// Open the system tool that fixes the given unavailable reason. Nothing changes without the user.
pub fn open_hypervisor_setup(reason: &str) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    return platform::open_hypervisor_setup(reason);
    #[cfg(not(target_os = "windows"))]
    Err(format!("Only Windows has Hyper-V setup to open ({reason})"))
}
