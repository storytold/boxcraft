//! Unprivileged Linux QEMU seccomp process confinement (`-sandbox`), probed from the emulator.
//!
//! Never assumes seccomp support from the OS alone: each QEMU executable is probed once via
//! `--help` and cached by path. Non-Linux hosts and QEMU builds compiled without libseccomp
//! omit `-sandbox` instead of failing to launch.

use std::ffi::OsStr;
use std::path::Path;

/// Whether QEMU's `--help` output advertises `-sandbox` (compiled with libseccomp support).
pub fn parse_help(text: &str) -> bool {
    text.lines().any(|line| line.trim_start().starts_with("-sandbox "))
}

/// Seccomp `-sandbox` option string for a Linux QEMU invocation.
///
/// QEMU applies `-sandbox` before `os_daemonize()` forks and calls `setsid()`, so daemonized
/// persistent sessions keep `elevateprivileges`/`spawn` at default while still activating
/// `PR_SET_NO_NEW_PRIVS`, seccomp mode 2 filtering, `obsolete=deny`, and (unless VFIO GPU
/// passthrough requires memory locking) `resourcecontrol=deny`. Non-daemonized live and
/// emulated sessions also deny privilege elevation and child process spawning.
pub const fn policy(daemonized: bool, allow_resource_control: bool) -> &'static str {
    match (daemonized, allow_resource_control) {
        (false, false) => "on,obsolete=deny,elevateprivileges=deny,spawn=deny,resourcecontrol=deny",
        (false, true) => "on,obsolete=deny,elevateprivileges=deny,spawn=deny",
        (true, false) => "on,obsolete=deny,resourcecontrol=deny",
        (true, true) => "on,obsolete=deny",
    }
}

/// Probe whether `qemu` supports `-sandbox` on Linux, caching the result per path.
#[cfg(target_os = "linux")]
pub fn probe(qemu: &Path) -> bool {
    use std::collections::HashMap;
    use std::path::PathBuf;
    use std::process::{Command, Stdio};
    use std::sync::{Mutex, OnceLock};

    static CACHE: OnceLock<Mutex<HashMap<PathBuf, bool>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    let key = qemu.canonicalize().unwrap_or_else(|_| qemu.to_path_buf());
    if let Some(&supported) = cache.lock().unwrap_or_else(|e| e.into_inner()).get(&key) {
        return supported;
    }
    let supported = Command::new(qemu).arg("--help").stdin(Stdio::null()).output().is_ok_and(|out| {
        parse_help(&String::from_utf8_lossy(&out.stdout)) || parse_help(&String::from_utf8_lossy(&out.stderr))
    });
    cache.lock().unwrap_or_else(|e| e.into_inner()).insert(key, supported);
    supported
}

#[cfg(not(target_os = "linux"))]
pub fn probe(_qemu: &Path) -> bool {
    false
}

/// Return `["-sandbox", <policy>]` when running on Linux with a QEMU binary that supports it.
pub fn args(qemu: &OsStr, daemonized: bool, allow_resource_control: bool) -> Option<[&'static str; 2]> {
    if !cfg!(target_os = "linux") || !probe(Path::new(qemu)) {
        return None;
    }
    Some(["-sandbox", policy(daemonized, allow_resource_control)])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn help_parser_detects_sandbox_flag_only_as_a_cli_option() {
        assert!(parse_help("  -sandbox on[,obsolete=allow|deny]\n"));
        assert!(parse_help("-sandbox on\n"));
        assert!(!parse_help("use sandbox for something\n"));
        assert!(!parse_help(""));
    }

    #[test]
    fn policies_match_daemonized_and_vfio_constraints() {
        assert_eq!(policy(false, false), "on,obsolete=deny,elevateprivileges=deny,spawn=deny,resourcecontrol=deny");
        assert_eq!(policy(false, true), "on,obsolete=deny,elevateprivileges=deny,spawn=deny");
        assert_eq!(policy(true, false), "on,obsolete=deny,resourcecontrol=deny");
        assert_eq!(policy(true, true), "on,obsolete=deny");
    }

    #[test]
    fn missing_binary_probes_false_and_emits_no_args() {
        let missing = Path::new("/nonexistent/boxcraft-no-such-qemu");
        assert!(!probe(missing));
        assert!(args(missing.as_os_str(), true, false).is_none());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn probes_synthetic_qemu_binaries_with_and_without_sandbox_support() {
        use std::os::unix::fs::PermissionsExt;

        let dir = tempfile::tempdir().unwrap();
        let with_sandbox = dir.path().join("qemu-with-sandbox");
        let without_sandbox = dir.path().join("qemu-without-sandbox");
        std::fs::write(&with_sandbox, "#!/bin/sh\necho '-sandbox on[,obsolete=allow|deny]'\n").unwrap();
        std::fs::write(&without_sandbox, "#!/bin/sh\necho '-machine type=q35'\n").unwrap();
        for path in [&with_sandbox, &without_sandbox] {
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700)).unwrap();
        }
        assert!(probe(&with_sandbox));
        assert_eq!(
            args(with_sandbox.as_os_str(), false, false),
            Some(["-sandbox", "on,obsolete=deny,elevateprivileges=deny,spawn=deny,resourcecontrol=deny"])
        );
        assert_eq!(
            args(with_sandbox.as_os_str(), true, false),
            Some(["-sandbox", "on,obsolete=deny,resourcecontrol=deny"])
        );
        assert!(!probe(&without_sandbox));
        assert!(args(without_sandbox.as_os_str(), false, false).is_none());
    }
}
