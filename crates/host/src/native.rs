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
        return Err("Apple VM helper missing. Build it with scripts/build-apple.sh.".into());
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
    let detail = String::from_utf8_lossy(&output.stderr);
    let reason = detail.lines().find(|s| !s.trim().is_empty()).unwrap_or("Host check failed");
    Err(format!("{BACKEND} · {}", reason.chars().take(220).collect::<String>()))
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
