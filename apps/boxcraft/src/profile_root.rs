//! BoxCraft-specific nightly profile specification for `craft-nightly`.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use craft_nightly::AppProfileSpec;

use crate::build_flavor::{APP_ID as STABLE_PACKAGE_ID, NIGHTLY_PACKAGE_ID};
use crate::profile::PORTABLE_MARKER;

/// Canonical lowercase app identifier shared with ArtCraft Launcher.
pub const APP_ID: &str = "boxcraft";

const PROFILE_FOLDERS: &[&str] = &["library.boxcraft.json.machines", "logs"];
const STABLE_DIR_NAMES: &[&str] = &["boxcraft", "BoxCraft", "ai.storyteller.boxcraft", "ai.storyteller.BoxCraft"];

/// Returns BoxCraft's [`AppProfileSpec`] populated from the current process environment.
pub fn spec() -> AppProfileSpec {
    spec_with_env(&|key| std::env::var_os(key))
}

fn spec_with_env(env: &impl Fn(&str) -> Option<OsString>) -> AppProfileSpec {
    AppProfileSpec {
        app_id: APP_ID,
        display_name: "BoxCraft",
        stable_dir_names: STABLE_DIR_NAMES,
        stable_package_id: STABLE_PACKAGE_ID,
        nightly_package_id: NIGHTLY_PACKAGE_ID,
        profile_root_env: None,
        forbidden_env_vars: &["BOXCRAFT_CONFIG_DIR"],
        portable_markers: &[PORTABLE_MARKER, "portable"],
        folder_only_entries: PROFILE_FOLDERS,
        extra_forbidden_roots: extra_forbidden_roots(env),
    }
}

/// Returns all stable BoxCraft roots that a nightly profile must never open, read, or write.
pub fn forbidden_stable_roots() -> Vec<PathBuf> {
    let mut roots = forbidden_stable_roots_with_env(&|key| std::env::var_os(key));
    if let Some(stable_lib) = boxcraft_engine::default_library()
        && let Some(parent) = stable_lib.parent()
    {
        roots.push(parent.to_path_buf());
    }
    roots
}

fn forbidden_stable_roots_with_env(env: &impl Fn(&str) -> Option<OsString>) -> Vec<PathBuf> {
    let mut roots = extra_forbidden_roots(env);
    let mut bases = Vec::new();
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        for key in ["XDG_CONFIG_HOME", "XDG_DATA_HOME", "XDG_CACHE_HOME", "XDG_STATE_HOME"] {
            if let Some(dir) = non_empty_abs(env, key) {
                bases.push(dir);
            }
        }
        if let Some(home) = non_empty_abs(env, "HOME") {
            bases.push(home.join(".config"));
            bases.push(home.join(".local/share"));
            bases.push(home.join(".cache"));
            bases.push(home.join(".local/state"));
        }
    }
    #[cfg(target_os = "macos")]
    {
        if let Some(home) = non_empty_abs(env, "HOME") {
            let library = home.join("Library");
            bases.push(library.join("Application Support"));
            bases.push(library.join("Caches"));
            bases.push(library.join("Preferences"));
        }
    }
    #[cfg(target_os = "windows")]
    {
        for key in ["APPDATA", "LOCALAPPDATA"] {
            if let Some(dir) = non_empty_abs(env, key) {
                bases.push(dir);
            }
        }
        if let Some(profile) = non_empty_abs(env, "USERPROFILE") {
            let app_data = profile.join("AppData");
            bases.push(app_data.join("Roaming"));
            bases.push(app_data.join("Local"));
        }
    }
    for base in bases {
        for &name in STABLE_DIR_NAMES {
            roots.push(base.join(name));
        }
    }
    roots
}

/// Refuses a `--library` path that points into any stable BoxCraft directory.
pub fn check_library_path(path: &Path, forbidden_roots: &[PathBuf]) -> Result<(), String> {
    let abs = std::path::absolute(path).map_err(|error| error.to_string())?;
    if boxcraft_ui_egui::path_overlaps_any(&abs, forbidden_roots) {
        return Err(format!("BoxCraft Nightly refused to open a stable library path: {}", path.display()));
    }
    Ok(())
}

fn non_empty_abs(env: &impl Fn(&str) -> Option<OsString>, key: &str) -> Option<PathBuf> {
    let value = env(key)?;
    if value.is_empty() {
        return None;
    }
    let path = PathBuf::from(value);
    if path.is_absolute() { Some(path) } else { None }
}

fn extra_forbidden_roots(env: &impl Fn(&str) -> Option<OsString>) -> Vec<PathBuf> {
    let mut roots = Vec::new();
    #[cfg(target_os = "windows")]
    {
        if let Some(local) = non_empty_abs(env, "LOCALAPPDATA") {
            roots.push(local.join("Programs").join("ArtCraft").join("BoxCraft"));
            roots.push(local.join("storyteller").join("BoxCraft"));
        }
        if let Some(roaming) = non_empty_abs(env, "APPDATA") {
            roots.push(roaming.join("storyteller").join("BoxCraft"));
        }
        for key in ["ProgramW6432", "ProgramFiles", "ProgramFiles(x86)"] {
            if let Some(base) = non_empty_abs(env, key) {
                roots.push(base.join("BoxCraft"));
                roots.push(base.join("ArtCraft").join("BoxCraft"));
            }
        }
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        roots.extend(["/usr/bin/boxcraft", "/usr/local/bin/boxcraft", "/opt/boxcraft"].map(PathBuf::from));
        if let Some(home) = non_empty_abs(env, "HOME") {
            roots.push(home.join(".var/app/ai.storyteller.boxcraft"));
        }
    }
    #[cfg(target_os = "macos")]
    {
        if let Some(home) = non_empty_abs(env, "HOME") {
            let library = home.join("Library");
            roots.push(library.join("Preferences/BoxCraft.plist"));
            roots.push(library.join("Preferences/ai.storyteller.boxcraft.plist"));
            roots.push(library.join("Saved Application State/ai.storyteller.boxcraft.savedState"));
            roots.push(home.join("Applications/BoxCraft.app"));
        }
        roots.push(PathBuf::from("/Applications/BoxCraft.app"));
    }
    #[cfg(not(any(unix, target_os = "windows")))]
    let _ = env;
    roots
}

#[cfg(test)]
mod tests {
    use super::{
        APP_ID, PROFILE_FOLDERS, check_library_path, forbidden_stable_roots_with_env, non_empty_abs, spec,
        spec_with_env,
    };
    use craft_nightly::{BuildFlavor, ProfileError, validate_and_prepare_root};
    use std::collections::BTreeMap;
    use std::ffi::OsString;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicU64, Ordering};

    struct Fixture {
        root: PathBuf,
    }

    impl Fixture {
        fn new() -> Self {
            static NEXT: AtomicU64 = AtomicU64::new(0);
            let root = loop {
                let candidate = std::env::temp_dir().join(format!(
                    "boxcraft-profile-policy-{}-{}",
                    std::process::id(),
                    NEXT.fetch_add(1, Ordering::Relaxed)
                ));
                match std::fs::create_dir(&candidate) {
                    Ok(()) => break std::fs::canonicalize(candidate).unwrap(),
                    Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                    Err(error) => panic!("cannot create owned fixture: {error}"),
                }
            };
            Self { root }
        }

        fn path(&self) -> &Path {
            &self.root
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }

    fn test_spec() -> crate::profile_root::AppProfileSpec {
        // scripts/ci.sh exports BOXCRAFT_CONFIG_DIR= (empty) to isolate test runs from user config;
        // filesystem validation tests use a spec without forbidden_env_vars so they exercise the
        // path checks directly.
        crate::profile_root::AppProfileSpec { forbidden_env_vars: &[], ..spec() }
    }

    #[test]
    fn failed_profile_preparation_does_not_start_with_stable() {
        let tmp = Fixture::new();
        let root = tmp.path().join("not-a-directory");
        std::fs::write(&root, b"an ordinary file").unwrap();
        let argv = craft_nightly::launch_arguments(&root, &[]);
        let result = craft_nightly::prepare_launch(
            BuildFlavor::NightlyV1,
            &test_spec(),
            argv,
            &craft_nightly::StartupOptions::default(),
        );
        assert!(matches!(result, Err(ProfileError::NotADirectory(_))));
        assert_eq!(std::fs::read(&root).unwrap(), b"an ordinary file");
    }

    #[test]
    fn boxcraft_profile_spec_preserves_fencing_configuration() {
        let spec = spec();
        assert_eq!(spec.app_id, APP_ID);
        assert_eq!(spec.display_name, "BoxCraft");
        assert_eq!(
            spec.stable_dir_names,
            &["boxcraft", "BoxCraft", "ai.storyteller.boxcraft", "ai.storyteller.BoxCraft"]
        );
        assert_eq!(spec.stable_package_id, "ai.storyteller.boxcraft");
        assert_eq!(spec.nightly_package_id, "ai.storyteller.boxcraft.nightly");
        assert_eq!(spec.profile_root_env, None);
        assert_eq!(spec.forbidden_env_vars, &["BOXCRAFT_CONFIG_DIR"]);
        assert_eq!(spec.portable_markers, &["portable.txt", "portable"]);
        assert_eq!(spec.folder_only_entries, PROFILE_FOLDERS);
    }

    #[test]
    fn extra_forbidden_roots_include_platform_boundaries() {
        let fixture = Fixture::new();
        let home = fixture.path().join("home");
        let mut env = BTreeMap::<String, OsString>::new();
        env.insert("HOME".into(), home.clone().into_os_string());
        #[cfg(target_os = "windows")]
        {
            env.insert("LOCALAPPDATA".into(), fixture.path().join("local").into_os_string());
            env.insert("ProgramFiles".into(), fixture.path().join("ProgramFiles").into_os_string());
        }
        let spec = spec_with_env(&|key| env.get(key).cloned());
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            assert!(spec.extra_forbidden_roots.contains(&PathBuf::from("/usr/bin/boxcraft")));
            assert!(spec.extra_forbidden_roots.contains(&PathBuf::from("/usr/local/bin/boxcraft")));
            assert!(spec.extra_forbidden_roots.contains(&PathBuf::from("/opt/boxcraft")));
            assert!(spec.extra_forbidden_roots.contains(&home.join(".var/app/ai.storyteller.boxcraft")));
        }
        #[cfg(target_os = "macos")]
        {
            assert!(spec.extra_forbidden_roots.contains(&home.join("Library/Preferences/BoxCraft.plist")));
            assert!(
                spec.extra_forbidden_roots.contains(&home.join("Library/Preferences/ai.storyteller.boxcraft.plist"))
            );
            assert!(
                spec.extra_forbidden_roots
                    .contains(&home.join("Library/Saved Application State/ai.storyteller.boxcraft.savedState"))
            );
            assert!(spec.extra_forbidden_roots.contains(&home.join("Applications/BoxCraft.app")));
            assert!(spec.extra_forbidden_roots.contains(&PathBuf::from("/Applications/BoxCraft.app")));
        }
        #[cfg(target_os = "windows")]
        {
            assert!(
                spec.extra_forbidden_roots
                    .contains(&fixture.path().join("local").join("Programs").join("ArtCraft").join("BoxCraft"))
            );
            assert!(
                spec.extra_forbidden_roots
                    .contains(&fixture.path().join("ProgramFiles").join("ArtCraft").join("BoxCraft"))
            );
        }
    }

    #[test]
    fn nightly_profile_creates_reopens_and_enforces_folder_only_entries() {
        let fixture = Fixture::new();
        let spec = test_spec();
        let private = fixture.path().join("nightly-reopen");

        assert_eq!(validate_and_prepare_root(&private, &spec).unwrap(), private);
        for name in ["config.toml", "library.boxcraft.json", "nightly-session.lock", "nightly-session.json"] {
            std::fs::write(private.join(name), b"saved profile data").unwrap();
        }
        for name in PROFILE_FOLDERS {
            std::fs::create_dir(private.join(name)).unwrap();
        }
        assert_eq!(validate_and_prepare_root(&private, &spec).unwrap(), private);
        assert_eq!(std::fs::read(private.join("library.boxcraft.json")).unwrap(), b"saved profile data");

        for name in PROFILE_FOLDERS {
            let path = private.join(name);
            std::fs::remove_dir(&path).unwrap();
            std::fs::write(&path, b"not a directory").unwrap();
            assert!(
                matches!(validate_and_prepare_root(&private, &spec), Err(ProfileError::ExpectedDirectoryEntry(_))),
                "{name} must stay a directory"
            );
            std::fs::remove_file(&path).unwrap();
            std::fs::create_dir(&path).unwrap();
        }
    }

    #[test]
    fn stable_library_paths_and_symlinks_into_stable_roots_are_refused() {
        let fixture = Fixture::new();
        let home = fixture.path().join("home");
        let stable = if cfg!(target_os = "macos") {
            home.join("Library/Application Support/boxcraft")
        } else if cfg!(target_os = "windows") {
            home.join("AppData/Local/boxcraft")
        } else {
            home.join(".local/share/boxcraft")
        };
        std::fs::create_dir_all(&stable).unwrap();
        let stable_lib = stable.join("library.boxcraft.json");
        std::fs::write(&stable_lib, b"stable library").unwrap();

        let mut env = BTreeMap::<String, OsString>::new();
        env.insert("HOME".into(), home.clone().into_os_string());
        #[cfg(target_os = "windows")]
        {
            env.insert("APPDATA".into(), home.join("AppData/Roaming").into_os_string());
            env.insert("LOCALAPPDATA".into(), home.join("AppData/Local").into_os_string());
        }
        let forbidden = forbidden_stable_roots_with_env(&|key| env.get(key).cloned());
        assert!(check_library_path(&stable_lib, &forbidden).is_err());

        // Direct explicit forbidden root check across all OSes.
        let explicit = vec![stable.clone()];
        assert!(check_library_path(&stable_lib, &explicit).is_err());
        assert!(check_library_path(&fixture.path().join("nightly/library.boxcraft.json"), &explicit).is_ok());

        #[cfg(unix)]
        {
            let alias = fixture.path().join("alias-to-stable");
            std::os::unix::fs::symlink(&stable, &alias).unwrap();
            assert!(check_library_path(&alias.join("library.boxcraft.json"), &explicit).is_err());
        }
    }

    #[test]
    fn non_empty_abs_accepts_only_non_empty_absolute_paths() {
        let mut env = BTreeMap::<String, OsString>::new();
        let abs = if cfg!(windows) { r"C:\Program Files" } else { "/opt/boxcraft" };
        env.insert("EMPTY".into(), OsString::new());
        env.insert("REL".into(), OsString::from("relative/path"));
        env.insert("ABS".into(), OsString::from(abs));
        let lookup = |key: &str| env.get(key).cloned();

        assert_eq!(non_empty_abs(&lookup, "MISSING"), None);
        assert_eq!(non_empty_abs(&lookup, "EMPTY"), None);
        assert_eq!(non_empty_abs(&lookup, "REL"), None);
        assert_eq!(non_empty_abs(&lookup, "ABS"), Some(PathBuf::from(abs)));
    }

    #[test]
    fn relative_and_parent_traversal_roots_are_refused() {
        let spec = spec();
        assert!(matches!(
            validate_and_prepare_root(Path::new("relative/nightly"), &spec),
            Err(ProfileError::RelativeProfileRoot(_))
        ));
        let traversal =
            if cfg!(windows) { Path::new(r"C:\nightly\..\escape") } else { Path::new("/nightly/../escape") };
        assert!(matches!(
            validate_and_prepare_root(traversal, &spec),
            Err(ProfileError::ParentTraversalInProfileRoot(_))
        ));
    }

    #[cfg(unix)]
    #[test]
    fn symlink_and_hardlink_entries_inside_profile_are_refused() {
        use std::os::unix::fs::symlink;

        let fixture = Fixture::new();
        let spec = test_spec();
        let outside = fixture.path().join("outside");
        std::fs::create_dir_all(&outside).unwrap();
        let outside_file = outside.join("stable.json");
        std::fs::write(&outside_file, b"stable bytes").unwrap();

        let with_symlink = fixture.path().join("nightly-symlink");
        std::fs::create_dir(&with_symlink).unwrap();
        symlink(&outside_file, with_symlink.join("library.boxcraft.json")).unwrap();
        assert!(matches!(validate_and_prepare_root(&with_symlink, &spec), Err(ProfileError::SymlinkEntry(_))));

        let with_hardlink = fixture.path().join("nightly-hardlink");
        std::fs::create_dir(&with_hardlink).unwrap();
        std::fs::hard_link(&outside_file, with_hardlink.join("library.boxcraft.json")).unwrap();
        assert!(matches!(
            validate_and_prepare_root(&with_hardlink, &spec),
            Err(ProfileError::HardlinkedEntry { nlink: 2, .. })
        ));
        assert_eq!(std::fs::read(&outside_file).unwrap(), b"stable bytes");
    }
}
