//! Opt-in, disposable software emulation using an explicitly chosen QEMU executable.

use crate::LiveSession;
use boxcraft_model::tools::{self, Tool};
use boxcraft_model::{Architecture, Definition, Firmware};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Boot a trusted local x86 BIOS ISO using QEMU TCG and, on Windows, its own console window.
/// This never enables networking, passthrough, writable guest storage or an exposed monitor.
/// Linux and macOS have no QEMU window: `boot_headless` runs the same guest for BoxCraft's own console.
pub fn boot_emulated(config: &Definition, iso: &Path, qemu: &Path) -> Result<LiveSession, String> {
    prepare(config, iso, qemu, false)?
        .spawn()
        .map(|child| LiveSession::local(child, None))
        .map_err(|error| format!("Cannot open the QEMU console ({error})"))
}

/// Whether this host runs the machine only under software emulation: an x86 machine on an Apple silicon Mac.
pub fn emulates(config: &Definition) -> bool {
    cfg!(all(target_os = "macos", target_arch = "aarch64")) && config.architecture.resolved() != Architecture::Aarch64
}

/// The firmware a live boot of this machine gets here, with QEMU's absence as the reason when it is emulated.
pub fn live_compatibility(config: &Definition) -> Result<Firmware, String> {
    if !emulates(config) {
        return crate::compatibility(config);
    }
    find_qemu()?;
    match (config.architecture.resolved(), config.firmware) {
        (_, Firmware::Auto | Firmware::Bios) => Ok(Firmware::Bios),
        (Architecture::X86_64, Firmware::Uefi) => boxcraft_model::firmware::pick().map(|_| Firmware::Uefi),
        _ => Err("32-bit guests currently need BIOS".into()),
    }
}

pub const NO_QEMU: &str = if cfg!(target_os = "macos") {
    "Software emulation needs QEMU, which BoxCraft did not find. Install it with `brew install qemu` and try again."
} else {
    "Software emulation needs qemu-system-x86_64, which BoxCraft did not find on PATH. Install QEMU's x86 system emulator."
};

/// The QEMU BoxCraft runs, bundled copy first, then PATH and the Homebrew and MacPorts folders,
/// which an app started from the Finder does not have on its PATH.
pub fn find_qemu() -> Result<PathBuf, String> {
    tools::find(Tool::QemuX86_64).map(|found| found.path).ok_or_else(|| NO_QEMU.into())
}

/// A live ISO under software emulation in BoxCraft's own console, for the desktop.
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
pub(crate) fn console(config: &Definition, iso: &Path) -> Result<LiveSession, String> {
    let mut session = crate::console::qemu::launch(prepare(config, iso, &find_qemu()?, true)?)
        .map_err(|error| format!("Cannot start QEMU ({error})"))?;
    session.emulated = true;
    Ok(session)
}

/// The checked command. `headless` leaves the display to the caller's private sockets.
pub(crate) fn prepare(config: &Definition, iso: &Path, qemu: &Path, headless: bool) -> Result<Command, String> {
    config.validate().map_err(|error| error.to_string())?;
    let (machine, cpu) = match (config.architecture.resolved(), config.firmware) {
        (Architecture::X86, Firmware::Auto | Firmware::Bios) => ("pc", "qemu32"),
        (Architecture::X86_64, Firmware::Auto | Firmware::Bios) => ("q35", "max"),
        // The firmware files come from the same lookup as KVM guests. Windows has no such lookup yet.
        (Architecture::X86_64, Firmware::Uefi) if cfg!(qemu_host) => ("q35", "max"),
        _ => return Err("Software emulation supports x86 BIOS media and x86-64 BIOS or UEFI media".into()),
    };
    if config.cpus > 16 || config.memory_mib > 16 * 1024 {
        return Err("Software emulation supports up to 16 vCPUs and 16 GiB of RAM for live previews".into());
    }
    // Never accept QEMU's default display here: a headless build may fall back to a VNC listener.
    let display = match std::env::consts::OS {
        _ if headless => "none",
        "windows" => "sdl",
        "linux" | "macos" => {
            return Err(
                "An emulated preview runs in BoxCraft's console, on Linux x86-64 and Apple silicon Macs only".into()
            );
        }
        _ => {
            return Err(
                "QEMU live previews currently support Linux x86-64, Apple silicon Macs and Windows hosts".into()
            );
        }
    };

    let iso = iso.canonicalize().map_err(|error| format!("Cannot locate ISO ({error})"))?;
    if !iso.is_file() || !iso.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("iso")) {
        return Err("Choose a regular .iso file".into());
    }
    let iso = iso.to_str().ok_or("Expected a Unicode image path")?;
    #[cfg(target_os = "windows")]
    let iso = {
        let path = iso.strip_prefix(r"\\?\").unwrap_or(iso);
        if !matches!(path.as_bytes(), [b'a'..=b'z' | b'A'..=b'Z', b':', b'\\', ..]) {
            return Err("Choose an ISO on a local Windows drive".into());
        }
        path
    };
    let qemu = qemu.canonicalize().map_err(|error| format!("Cannot locate the selected QEMU executable ({error})"))?;
    if !qemu.is_file() {
        return Err("Choose a trusted qemu-system-x86_64 executable".into());
    }

    let mut cmd = command(&qemu, config, machine, cpu, display, iso);
    // Read-only code and a temporary overlay over the variables template, as for a KVM live session.
    #[cfg(qemu_host)]
    if config.firmware == Firmware::Uefi {
        let pair = boxcraft_model::firmware::pick()?;
        for (unit, file, mode) in [(0, &pair.code, "readonly=on"), (1, &pair.vars, "snapshot=on")] {
            cmd.arg("-drive").arg(crate::pflash(unit, file, mode)?);
        }
    }
    if headless && machine == "q35" {
        cmd.args(["-device", "qemu-xhci,id=pointer", "-device", "usb-tablet,bus=pointer.0"]);
    }
    Ok(cmd)
}

fn command(qemu: &Path, config: &Definition, machine: &str, cpu: &str, display: &str, iso: &str) -> Command {
    let mut cmd = Command::new(qemu);
    // One argument is necessary but not sufficient: QEMU splits this option on unescaped commas.
    let media = format!("media=cdrom,readonly=on,format=raw,file={}", iso.replace(',', ",,"));
    cmd.args([
        "-no-user-config",
        "-nodefaults",
        "-name",
        "BoxCraft Emulated Live",
        "-machine",
        machine,
        "-accel",
        "tcg",
        "-cpu",
        cpu,
        "-display",
        display,
        "-device",
        "VGA",
        "-monitor",
        "none",
        "-serial",
        "none",
        "-nic",
        "none",
        "-boot",
        "order=d",
        "-drive",
        &media,
    ])
    .arg("-smp")
    .arg(config.cpus.to_string())
    .arg("-m")
    .arg(format!("{}M", config.memory_mib))
    .stdin(Stdio::null())
    .stdout(Stdio::null());
    cmd
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn foreign_x86_preview_is_raw_read_only_and_has_no_nic_or_monitor() {
        let qemu = Path::new("/trusted/path with spaces/qemu-system-x86_64");
        let cmd = command(qemu, &Definition::default(), "pc", "qemu32", "sdl", "/media/image,readonly=off.iso");
        assert_eq!(cmd.get_program(), qemu);
        let args: Vec<_> = cmd.get_args().collect();
        let value = |flag: &str| args.windows(2).find(|pair| pair[0] == flag).map(|pair| pair[1]);
        assert_eq!(value("-accel").unwrap(), "tcg");
        assert_eq!(value("-machine").unwrap(), "pc");
        assert_eq!(value("-cpu").unwrap(), "qemu32");
        assert_eq!(value("-display").unwrap(), "sdl");
        assert_eq!(value("-nic").unwrap(), "none");
        assert_eq!(value("-monitor").unwrap(), "none");
        assert_eq!(args.iter().filter(|arg| **arg == "-drive").count(), 1);
        assert_eq!(value("-drive").unwrap(), "media=cdrom,readonly=on,format=raw,file=/media/image,,readonly=off.iso");
    }

    #[test]
    fn a_headless_preview_asks_qemu_for_no_window_and_linux_and_macos_have_no_other_kind() {
        let home = tempfile::tempdir().unwrap();
        let (iso, qemu) = (home.path().join("a.iso"), home.path().join("qemu"));
        std::fs::write(&iso, "").unwrap();
        std::fs::write(&qemu, "").unwrap();
        let config = Definition { name: "Test".into(), architecture: Architecture::X86, ..Default::default() };
        let cmd = prepare(&config, &iso, &qemu, true).unwrap();
        let args: Vec<_> = cmd.get_args().collect();
        let displays: Vec<_> = args.windows(2).filter(|pair| pair[0] == "-display").map(|pair| pair[1]).collect();
        assert_eq!(displays, ["none"]);
        assert!(args.windows(2).any(|pair| pair[0] == "-accel" && pair[1] == "tcg"));
        if cfg!(any(target_os = "linux", target_os = "macos")) {
            assert!(boot_emulated(&config, &iso, &qemu).is_err_and(|e| e.contains("BoxCraft's console")));
        }
    }

    #[test]
    fn only_an_arm_mac_emulates_x86_machines() {
        let x86 = Definition { architecture: Architecture::X86, ..Default::default() };
        let arm = Definition { architecture: Architecture::Aarch64, ..Default::default() };
        assert_eq!(emulates(&x86), cfg!(all(target_os = "macos", target_arch = "aarch64")));
        assert!(!emulates(&arm));
    }

    #[test]
    fn arm_and_uefi_are_rejected_before_touching_media_or_running_qemu() {
        let missing = Path::new("missing");
        let mut config = Definition { name: "Test".into(), architecture: Architecture::Aarch64, ..Default::default() };
        assert!(matches!(boot_emulated(&config, missing, missing), Err(error) if error.contains("BIOS media")));
        config.architecture = Architecture::X86;
        config.firmware = Firmware::Uefi;
        assert!(matches!(boot_emulated(&config, missing, missing), Err(error) if error.contains("BIOS media")));
    }
}
