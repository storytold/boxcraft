//! Native settings and data paths, including isolated nightly profiles and portable installs.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// A file with this name next to the executable makes the install portable: settings and data
/// are kept in [`PORTABLE_DATA_DIR`] beside it.
pub(crate) const PORTABLE_MARKER: &str = "portable.txt";
pub(crate) const PORTABLE_DATA_DIR: &str = "BoxCraftData";

/// The isolated machine library file inside a validated nightly profile root.
pub fn default_library(profile_root: &Path) -> PathBuf {
    profile_root.join("library.boxcraft.json")
}

/// The settings folder. A Launcher nightly profile replaces every data root at once: settings,
/// persistence, library and runtime folders all live under it, so the fence in `profile_root`
/// covers the whole of Nightly's user state.
#[allow(dead_code)]
pub fn config_dir() -> Option<PathBuf> {
    if let Some(root) = crate::launch_profile::current().root() {
        return Some(root.to_path_buf());
    }
    config_dir_with(std::env::consts::OS, |key| std::env::var_os(key), executable_dir().as_deref())
}

/// The data folder for the machine library. Under a nightly profile, this stays inside the
/// validated nightly profile root; `BOXCRAFT_CONFIG_DIR` and a portable install keep it with
/// the settings.
#[allow(dead_code)]
pub fn data_dir() -> Option<PathBuf> {
    if let Some(root) = crate::launch_profile::current().root() {
        return Some(root.to_path_buf());
    }
    data_dir_with(
        |key| std::env::var_os(key),
        executable_dir().as_deref(),
        || boxcraft_engine::default_library().and_then(|p| p.parent().map(Path::to_path_buf)),
    )
}

#[allow(dead_code)]
fn data_dir_with(
    env: impl Fn(&str) -> Option<OsString>,
    exe_dir: Option<&Path>,
    platform: impl FnOnce() -> Option<PathBuf>,
) -> Option<PathBuf> {
    match root_with(env, exe_dir) {
        Some(root) => (!root.is_empty()).then(|| PathBuf::from(root)),
        None => platform(),
    }
}

pub(crate) fn ensure_writable(dir: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let probe = dir.join(format!(".write-test-{}", std::process::id()));
    let result = std::fs::OpenOptions::new().write(true).create_new(true).open(&probe).map(drop);
    let _ = std::fs::remove_file(&probe);
    result
}

#[allow(dead_code)]
fn config_dir_with(os: &str, env: impl Fn(&str) -> Option<OsString>, exe_dir: Option<&Path>) -> Option<PathBuf> {
    if let Some(root) = root_with(&env, exe_dir) {
        return (!root.is_empty()).then(|| PathBuf::from(root));
    }
    match os {
        "macos" => env("HOME").map(|p| PathBuf::from(p).join("Library/Application Support/ai.storyteller.BoxCraft")),
        "windows" => env("APPDATA").map(|p| PathBuf::from(p).join("BoxCraft")),
        _ => env("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| env("HOME").map(|p| PathBuf::from(p).join(".config")))
            .map(|p| p.join("boxcraft")),
    }
}

#[allow(dead_code)]
fn root_with(env: impl Fn(&str) -> Option<OsString>, exe_dir: Option<&Path>) -> Option<OsString> {
    env("BOXCRAFT_CONFIG_DIR").or_else(|| exe_dir.and_then(portable_dir).map(PathBuf::into_os_string))
}

#[allow(dead_code)]
fn portable_dir(exe_dir: &Path) -> Option<PathBuf> {
    marked_data_dir(exe_dir).filter(|data| ensure_writable(data).is_ok())
}

#[allow(dead_code)]
fn marked_data_dir(exe_dir: &Path) -> Option<PathBuf> {
    let dir = app_bundle_parent(exe_dir).unwrap_or(exe_dir);
    dir.join(PORTABLE_MARKER).is_file().then(|| dir.join(PORTABLE_DATA_DIR))
}

#[allow(dead_code)]
fn app_bundle_parent(exe_dir: &Path) -> Option<&Path> {
    let contents = exe_dir.parent().filter(|_| exe_dir.file_name() == Some("MacOS".as_ref()))?;
    let bundle = contents.parent().filter(|_| contents.file_name() == Some("Contents".as_ref()))?;
    bundle.extension().filter(|ext| *ext == "app").and(bundle.parent())
}

#[allow(dead_code)]
fn executable_dir() -> Option<PathBuf> {
    std::env::current_exe().ok()?.parent().map(Path::to_path_buf)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn environment(key: &str) -> Option<OsString> {
        match key {
            "HOME" => Some("/user".into()),
            "APPDATA" => Some("/roaming".into()),
            "XDG_CONFIG_HOME" => Some("/xdg-config".into()),
            _ => None,
        }
    }

    #[test]
    fn isolated_profile_overrides_every_platform() {
        for os in ["macos", "windows", "linux"] {
            let dir = config_dir_with(
                os,
                |key| {
                    if key == "BOXCRAFT_CONFIG_DIR" { Some("/isolated".into()) } else { environment(key) }
                },
                None,
            );
            assert_eq!(dir, Some(PathBuf::from("/isolated")));
        }
    }

    #[test]
    fn empty_override_never_reads_or_writes_the_default_profile() {
        assert_eq!(
            config_dir_with(
                "macos",
                |key| { if key == "BOXCRAFT_CONFIG_DIR" { Some(OsString::new()) } else { environment(key) } },
                None,
            ),
            None
        );
    }

    #[test]
    fn nightly_default_library_stays_inside_the_profile_root() {
        let root = Path::new("/tmp/boxcraft-nightly-root");
        assert_eq!(default_library(root), root.join("library.boxcraft.json"));
    }
}
