//! Thin adapters to system-supplied management and console APIs.
use super::Status;
use std::process::{Command, Stdio};

#[cfg(target_os = "windows")]
const BACKEND: &str = "Hyper-V";
#[cfg(target_os = "macos")]
const BACKEND: &str = "Virtualization.framework";

#[cfg(target_os = "windows")]
pub(crate) fn powershell(script: &str) -> Result<Command, String> {
    use std::os::windows::process::CommandExt;
    use std::path::PathBuf;
    let root = std::env::var_os("SystemRoot").ok_or("SystemRoot is unavailable")?;
    let mut command = Command::new(PathBuf::from(root).join(r"System32\WindowsPowerShell\v1.0\powershell.exe"));
    command.creation_flags(0x08000000); // CREATE_NO_WINDOW for the management process
    command.args(["-NoLogo", "-NoProfile", "-NonInteractive", "-Command", script]);
    Ok(command)
}

#[cfg(target_os = "windows")]
pub fn command(action: &str) -> Result<Command, String> {
    let mut command = powershell(include_str!("../native/hyper-v.ps1"))?;
    command.env("BOXCRAFT_ACTION", action);
    Ok(command)
}

/// Both system tools need elevation. Start them through the shell so Windows asks for consent.
#[cfg(target_os = "windows")]
pub fn open_hypervisor_setup(reason: &str) -> Result<(), String> {
    let script = if reason.contains("Hyper-V Administrators") {
        "Start-Process lusrmgr.msc -Verb RunAs"
    } else {
        "Start-Process optionalfeatures"
    };
    let status = powershell(script)?.status().map_err(|e| e.to_string())?;
    if status.success() {
        Ok(())
    } else {
        Err("The Windows tool did not open. Open it from the Start menu instead.".into())
    }
}

#[cfg(target_os = "macos")]
pub fn command(action: &str) -> Result<Command, String> {
    let path = std::env::current_exe().map_err(|e| e.to_string())?.with_file_name("boxcraft-vz");
    if !path.is_file() {
        return Err("Apple VM helper missing beside BoxCraft. Reinstall BoxCraft, or rebuild it with the Xcode command line tools installed.".into());
    }
    let mut command = Command::new(path);
    command.arg(action);
    Ok(command)
}

fn run(action: &str) -> Result<(), String> {
    let output = command(action)?.stdin(Stdio::null()).output().map_err(|e| format!("Cannot run {BACKEND} ({e})"))?;
    if output.status.success() {
        return Ok(());
    }
    Err(reason(&output.stderr))
}

/// What the helper said on its first line, such as a missing virtualization entitlement.
fn reason(stderr: &[u8]) -> String {
    let detail = String::from_utf8_lossy(stderr);
    let reason = detail.lines().find(|s| !s.trim().is_empty()).unwrap_or("Host check failed");
    format!("{BACKEND} · {}", reason.chars().take(220).collect::<String>())
}

#[test]
fn a_failed_probe_reports_the_helpers_first_line_and_is_never_ready() {
    let entitlement = "\nInvalid virtual machine configuration. The process doesn’t have the entitlement.\nmore";
    assert_eq!(
        reason(entitlement.as_bytes()),
        format!("{BACKEND} · Invalid virtual machine configuration. The process doesn’t have the entitlement.")
    );
    assert_eq!(reason(b""), format!("{BACKEND} · Host check failed"));
    assert_eq!(reason("é".repeat(300).as_bytes()).chars().count(), BACKEND.len() + 3 + 220);
    // Without the helper beside this test binary the probe must say so, not report a ready engine.
    #[cfg(target_os = "macos")]
    if command("probe").is_err() {
        assert!(matches!(probe().1, Status::Unavailable { .. }));
    }
}

pub fn probe() -> (&'static str, Status) {
    let status = match run("probe") {
        Ok(()) => Status::NativeReady,
        Err(reason) => Status::Unavailable { reason },
    };
    (BACKEND, status)
}

pub fn check_vm_creation() -> Result<(), String> {
    run("check")
}
