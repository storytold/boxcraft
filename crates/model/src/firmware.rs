//! One UEFI firmware lookup for x86-64 QEMU guests, shared by live sessions and managed disks.
//!
//! Order: the user's override, QEMU firmware descriptors (BoxCraft's bundled ones first), then
//! well-known distribution paths.
//! A Secure Boot build is used only for a machine that asks for one, and is found only through a
//! descriptor, which is what says that the build needs SMM and whether its template has keys enrolled.
use crate::SecureBoot;
use std::ffi::OsString;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

/// Environment variables naming a code file and its variables template. Both or neither.
pub const CODE_ENV: &str = "BOXCRAFT_UEFI_CODE";
pub const VARS_ENV: &str = "BOXCRAFT_UEFI_VARS";

/// Descriptor directories in QEMU's priority order. A file name in an earlier directory masks
/// the same name in a later one. The first entry is relative to the user's configuration folder.
/// A Mac also has Homebrew's (Apple silicon, then Intel) and MacPorts' QEMU, which bring descriptors and edk2.
const DESCRIPTORS: &[&str] = if cfg!(target_os = "macos") {
    &[
        "qemu/firmware",
        "/etc/qemu/firmware",
        "/usr/share/qemu/firmware",
        "/run/current-system/sw/share/qemu/firmware",
        "/opt/homebrew/share/qemu/firmware",
        "/usr/local/share/qemu/firmware",
        "/opt/local/share/qemu/firmware",
    ]
} else {
    &["qemu/firmware", "/etc/qemu/firmware", "/usr/share/qemu/firmware", "/run/current-system/sw/share/qemu/firmware"]
};

/// Code and variables files that one package ships together, checked when no descriptor fits.
const KNOWN: [(&str, &str); 10] = [
    ("/usr/share/edk2/ovmf/OVMF_CODE.fd", "/usr/share/edk2/ovmf/OVMF_VARS.fd"),
    ("/usr/share/OVMF/OVMF_CODE_4M.fd", "/usr/share/OVMF/OVMF_VARS_4M.fd"),
    ("/usr/share/OVMF/OVMF_CODE.fd", "/usr/share/OVMF/OVMF_VARS.fd"),
    ("/usr/share/edk2/ovmf/OVMF_CODE_4M.qcow2", "/usr/share/edk2/ovmf/OVMF_VARS_4M.qcow2"),
    ("/usr/share/edk2/x64/OVMF_CODE.4m.fd", "/usr/share/edk2/x64/OVMF_VARS.4m.fd"),
    ("/usr/share/edk2-ovmf/x64/OVMF_CODE.fd", "/usr/share/edk2-ovmf/x64/OVMF_VARS.fd"),
    ("/usr/share/qemu/ovmf-x86_64-code.bin", "/usr/share/qemu/ovmf-x86_64-vars.bin"),
    // QEMU's own x86-64 build shares its variables template with the i386 build.
    ("/usr/share/qemu/edk2-x86_64-code.fd", "/usr/share/qemu/edk2-i386-vars.fd"),
    ("/usr/share/ovmf/OVMF_CODE.fd", "/usr/share/ovmf/OVMF_VARS.fd"),
    ("/run/libvirt/nix-ovmf/OVMF_CODE.fd", "/run/libvirt/nix-ovmf/OVMF_VARS.fd"),
];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Format {
    Raw,
    Qcow2,
}

impl Format {
    /// The name QEMU and qemu-img use.
    pub fn name(self) -> &'static str {
        match self {
            Self::Raw => "raw",
            Self::Qcow2 => "qcow2",
        }
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Pair {
    pub code: PathBuf,
    pub vars: PathBuf,
    /// Off: a build without Secure Boot. Otherwise a Secure Boot build that needs SMM, and whether
    /// its variables template has keys enrolled.
    pub secure: SecureBoot,
}

/// The format and guest-visible size of a firmware file. Only for files the host owner
/// installed: never call this on a file a guest can write, or the guest picks the format.
pub fn image(path: &Path) -> std::io::Result<(Format, u64)> {
    let mut file = File::open(path)?;
    let len = file.metadata()?.len();
    let mut header = [0; 32];
    if file.read_exact(&mut header).is_ok() && &header[..4] == b"QFI\xfb" {
        return Ok((Format::Qcow2, u64::from_be_bytes(header[24..32].try_into().expect("qcow2 size"))));
    }
    Ok((Format::Raw, len))
}

/// An x86 code file and its variables file are two parts of one 1, 2 or 4 MiB flash image,
/// so files from different builds, or the two swapped, do not add up.
fn check(pair: &Pair) -> Result<(), String> {
    let size = |path: &Path| match fs::metadata(path) {
        Ok(md) if md.is_file() => image(path).map(|(_, size)| size).map_err(|e| format!("{} ({e})", path.display())),
        _ => Err(format!("{} is not a file", path.display())),
    };
    let (code, vars) = (size(&pair.code)?, size(&pair.vars)?);
    if vars == 0 || vars >= code || !code.saturating_add(vars).is_power_of_two() {
        return Err(format!(
            "{} and {} are not a code file and its variables file",
            pair.code.display(),
            pair.vars.display()
        ));
    }
    Ok(())
}

/// The variables flash of a 4 MiB edk2 build for x86-64: 528 KiB, of which the first 256 KiB hold the variables.
const BLANK_VARS: usize = 0x84000;
const BLANK_STORE: u32 = 0x40000;
const BLANK_NAME: &str = "edk2-x86_64-vars-blank-4m.fd";

/// An empty variables flash for a 4 MiB edk2 build: erased flash that starts with the firmware volume header
/// and the header of an empty variable store, as the UEFI Platform Initialization specification and edk2's
/// public variable format lay them out. The firmware prepares the rest of the flash itself at first boot.
/// Erased flash alone is not enough: the build QEMU 11.2 ships stops at an assertion on it.
pub fn blank_vars() -> Vec<u8> {
    const HEADER: usize = 0x48;
    const BLOCK: u32 = 0x1000;
    let mut image = vec![0xff; BLANK_VARS];
    let header = &mut image[..HEADER];
    header.fill(0);
    // EFI_SYSTEM_NV_DATA_FV_GUID, the volume length, "_FVH", the attributes every OVMF template states,
    // the header length, its checksum (below), revision 2 and one run of 4 KiB blocks.
    header[16..32].copy_from_slice(&[
        0x8d, 0x2b, 0xf1, 0xff, 0x96, 0x76, 0x8b, 0x4c, 0xa9, 0x85, 0x27, 0x47, 0x07, 0x5b, 0x4f, 0x50,
    ]);
    header[32..40].copy_from_slice(&(BLANK_VARS as u64).to_le_bytes());
    header[40..44].copy_from_slice(b"_FVH");
    header[44..48].copy_from_slice(&0x0004_feff_u32.to_le_bytes());
    header[48..50].copy_from_slice(&(HEADER as u16).to_le_bytes());
    header[55] = 2;
    header[56..60].copy_from_slice(&(BLANK_VARS as u32 / BLOCK).to_le_bytes());
    header[60..64].copy_from_slice(&BLOCK.to_le_bytes());
    // The 16-bit words of a valid header add up to zero.
    let sum = header.chunks(2).fold(0u16, |sum, word| sum.wrapping_add(u16::from_le_bytes([word[0], word[1]])));
    header[50..52].copy_from_slice(&sum.wrapping_neg().to_le_bytes());
    // The authenticated variable store: its GUID, its size, then "formatted" and "healthy".
    let store = &mut image[HEADER..HEADER + 28];
    store.fill(0);
    store[..16].copy_from_slice(&[
        0x78, 0x2c, 0xf3, 0xaa, 0x7b, 0x94, 0x9a, 0x43, 0xa1, 0x80, 0x2e, 0x14, 0x4e, 0xc3, 0x77, 0x92,
    ]);
    store[16..20].copy_from_slice(&(BLANK_STORE - HEADER as u32).to_le_bytes());
    store[20] = 0x5a;
    store[21] = 0xfe;
    image
}

/// A blank variables template in `made` for a raw 4 MiB build's `code`, written when it is not there already or
/// does not hold exactly [`blank_vars`]. `None` for any other build: its layout is not known here.
fn blank_template(code: &Path, made: &Path) -> Option<PathBuf> {
    let fits = |(format, size): (Format, u64)| format == Format::Raw && size + BLANK_VARS as u64 == 4 << 20;
    if !image(code).is_ok_and(fits) {
        return None;
    }
    let (path, blank) = (made.join(BLANK_NAME), blank_vars());
    if fs::read(&path).is_ok_and(|found| found == blank) {
        return Some(path);
    }
    fs::create_dir_all(made).ok()?;
    // Another BoxCraft may be writing the same file: each writes its own and renames it into place.
    let stage = made.join(format!("{BLANK_NAME}.{}", std::process::id()));
    let done = fs::write(&stage, &blank).and_then(|()| fs::rename(&stage, &path));
    if done.is_err() {
        let _ = fs::remove_file(&stage);
    }
    done.ok().map(|()| path)
}

/// `share` is set for a descriptor from BoxCraft's bundled QEMU: its files sit beside the
/// descriptor folder whatever install prefix the descriptor names. `made` is where a blank variables
/// template goes when the descriptor names one its package did not install.
fn descriptor(root: &Path, share: Option<&Path>, made: Option<&Path>, file: &Path) -> Option<Pair> {
    if fs::metadata(file).ok()?.len() > 1 << 20 {
        return None;
    }
    let json: serde_json::Value = serde_json::from_slice(&fs::read(file).ok()?).ok()?;
    let has = |key: &str, value: &str| json[key].as_array().is_some_and(|all| all.iter().any(|v| v == value));
    let q35 = json["targets"].as_array()?.iter().any(|target| {
        target["architecture"] == "x86_64"
            && target["machines"]
                .as_array()
                .is_some_and(|all| all.iter().any(|m| m.as_str().is_some_and(|m| m.starts_with("pc-q35"))))
    });
    let mapping = &json["mapping"];
    let split = mapping["nvram-template"]["mode"].as_str().is_none_or(|mode| mode == "split");
    if !has("interface-types", "uefi") || !q35 || mapping["device"] != "flash" || !split {
        return None;
    }
    // Every Secure Boot build distributions ship for x86-64 needs SMM, and BoxCraft turns SMM on with
    // Secure Boot. Other combinations are skipped instead of guessing what the build expects.
    let secure = match ["secure-boot", "requires-smm", "enrolled-keys"].map(|feature| has("features", feature)) {
        [false, false, false] => SecureBoot::Off,
        [true, true, false] => SecureBoot::Capable,
        [true, true, true] => SecureBoot::Enforcing,
        _ => return None,
    };
    let named = |key: &str| {
        let named = mapping[key]["filename"].as_str()?;
        Some(match share {
            Some(share) => share.join(Path::new(named).file_name()?),
            None => {
                let stated = under(root, named);
                // A package manager's linked folder outlives the versioned one its descriptor names
                // (Homebrew's Cellar), and a disk remembers this path. Take the same file from beside the descriptors.
                let beside = file.parent()?.parent()?.join(Path::new(named).file_name()?);
                let same = beside.canonicalize().is_ok_and(|real| stated.canonicalize().is_ok_and(|s| s == real));
                if same { beside } else { stated }
            }
        })
    };
    let part = |key: &str| {
        let path = named(key)?;
        // A descriptor that misstates the format is not trusted for anything else.
        (image(&path).ok()?.0.name() == mapping[key]["format"].as_str()?).then_some(path)
    };
    let code = part("executable")?;
    // QEMU 11.2 installs its x86-64 code files and descriptors that name `edk2-i386-vars.fd`, but not that
    // file, as Homebrew packages it. The template of a build without enrolled keys holds no
    // variables, so an empty store of the same layout stands in for it. A template that is there is never replaced.
    let absent = |key: &str| {
        let raw = mapping[key]["format"] == "raw";
        (raw && secure != SecureBoot::Enforcing && !named(key)?.exists()).then_some(())
    };
    let vars =
        part("nvram-template").or_else(|| absent("nvram-template").and_then(|()| blank_template(&code, made?)))?;
    Some(Pair { code, vars, secure })
}

fn under(root: &Path, path: &str) -> PathBuf {
    root.join(path.trim_start_matches('/'))
}

/// Every usable pair, best first. `root` stands for `/`, `config` for the user's
/// configuration folder, `bundled` for the bundled QEMU's data folder and `made` for the folder that takes
/// a blank variables template, so tests can use a synthetic tree.
pub fn pairs_in(
    root: &Path,
    config: Option<&Path>,
    bundled: Option<&Path>,
    made: Option<&Path>,
    code: Option<OsString>,
    vars: Option<OsString>,
) -> Result<Vec<Pair>, String> {
    let mut found = Vec::new();
    match (code, vars) {
        (None, None) => {}
        (Some(code), Some(vars)) => {
            let pair = Pair { code: code.into(), vars: vars.into(), secure: SecureBoot::Off };
            if !pair.code.is_absolute() || !pair.vars.is_absolute() {
                return Err(format!("{CODE_ENV} and {VARS_ENV} need absolute paths"));
            }
            check(&pair).map_err(|e| format!("{CODE_ENV} and {VARS_ENV} are set, but {e}"))?;
            found.push(pair);
        }
        _ => return Err(format!("Set both {CODE_ENV} and {VARS_ENV}, or neither")),
    }
    let mut files: Vec<(PathBuf, Option<&Path>)> = Vec::new();
    let bundled_dir = bundled.map(|share| (share.join("firmware"), bundled));
    let system = DESCRIPTORS.iter().filter_map(|dir| match (dir.starts_with('/'), config) {
        (true, _) => Some((under(root, dir), None)),
        (false, Some(config)) => Some((config.join(dir), None)),
        (false, None) => None,
    });
    for (dir, share) in bundled_dir.into_iter().chain(system) {
        for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.extension().is_some_and(|e| e == "json")
                && !files.iter().any(|(f, _)| f.file_name() == path.file_name())
            {
                files.push((path, share));
            }
        }
    }
    files.sort_by(|(a, _), (b, _)| a.file_name().cmp(&b.file_name()));
    let described = files.iter().filter_map(|(file, share)| descriptor(root, *share, made, file));
    let known =
        KNOWN.iter().map(|(code, vars)| Pair { code: under(root, code), vars: under(root, vars), ..Pair::default() });
    for pair in described.chain(known) {
        if check(&pair).is_ok() && !found.contains(&pair) {
            found.push(pair);
        }
    }
    Ok(found)
}

/// Every usable pair on this host, best first.
pub fn pairs() -> Result<Vec<Pair>, String> {
    let var = std::env::var_os;
    let config = var("XDG_CONFIG_HOME")
        .filter(|dir| Path::new(dir).is_absolute())
        .map(PathBuf::from)
        .or_else(|| var("HOME").map(|home| Path::new(&home).join(".config")));
    let bundled = crate::tools::bundle_share();
    // The user's cache folder: a blank template is small and is written again when it is gone.
    let home =
        |under: &str| var("HOME").filter(|home| Path::new(home).is_absolute()).map(|home| Path::new(&home).join(under));
    let made = if cfg!(target_os = "macos") {
        home("Library/Caches/ai.storyteller.BoxCraft/firmware")
    } else if cfg!(target_os = "windows") {
        None
    } else {
        var("XDG_CACHE_HOME")
            .filter(|dir| Path::new(dir).is_absolute())
            .map(|dir| Path::new(&dir).join("boxcraft/firmware"))
            .or_else(|| home(".cache/boxcraft/firmware"))
    };
    pairs_in(Path::new("/"), config.as_deref(), bundled.as_deref(), made.as_deref(), var(CODE_ENV), var(VARS_ENV))
}

/// The pair a new UEFI guest uses, or where BoxCraft looked and how to point it elsewhere.
pub fn pick(secure: SecureBoot) -> Result<Pair, String> {
    pairs()?.into_iter().find(|pair| pair.secure == secure).ok_or_else(|| missing(secure))
}

/// The UEFI build for Arm64 guests that ships with the QEMU that runs them: in the data folder of a bundled
/// QEMU, or in `share/qemu` beside the `bin` folder of the system's. Each file is a whole flash image.
pub fn arm_pair() -> Result<Pair, String> {
    let beside =
        || Some(crate::tools::find(crate::tools::Tool::QemuAarch64)?.path.parent()?.parent()?.join("share/qemu"));
    let share = crate::tools::bundle_share().or_else(beside).ok_or("QEMU's Arm system emulator was not found")?;
    arm_pair_in(&share)
}

/// QEMU up to 11.1 names the variables template after the 32-bit Arm build it shares it with. QEMU 11.2
/// ships one named for Arm64 instead. The newer name wins where both exist.
const ARM_VARS: [&str; 2] = ["edk2-aarch64-vars.fd", "edk2-arm-vars.fd"];

/// The Arm UEFI code and variables template in one QEMU `share/qemu` folder.
pub fn arm_pair_in(share: &Path) -> Result<Pair, String> {
    let code = share.join("edk2-aarch64-code.fd");
    if !code.is_file() {
        return Err(format!("QEMU's Arm UEFI firmware {} is missing. Reinstall QEMU.", code.display()));
    }
    let vars = ARM_VARS.iter().map(|name| share.join(name)).find(|file| file.is_file()).ok_or_else(|| {
        format!(
            "QEMU's Arm UEFI variables template is missing: neither {} nor {} is in {}. Reinstall QEMU.",
            ARM_VARS[0],
            ARM_VARS[1],
            share.display()
        )
    })?;
    Ok(Pair { code, vars, ..Pair::default() })
}

#[test]
fn the_arm_variables_template_is_found_under_either_name_qemu_gives_it() {
    let dir = tempfile::tempdir().unwrap();
    let file = |name: &str| std::fs::write(dir.path().join(name), b"x").unwrap();
    file("edk2-aarch64-code.fd");
    assert!(arm_pair_in(dir.path()).unwrap_err().contains("variables template is missing"));
    file("edk2-arm-vars.fd");
    assert!(arm_pair_in(dir.path()).unwrap().vars.ends_with("edk2-arm-vars.fd"));
    file("edk2-aarch64-vars.fd");
    assert!(arm_pair_in(dir.path()).unwrap().vars.ends_with("edk2-aarch64-vars.fd"));
}

/// Every pair a UEFI disk of this architecture can use here, best first.
pub fn pairs_for(architecture: crate::Architecture) -> Result<Vec<Pair>, String> {
    if architecture.resolved() == crate::Architecture::Aarch64 { Ok(vec![arm_pair()?]) } else { pairs() }
}

/// What to install for UEFI firmware. A Mac has no distribution package: its firmware comes with QEMU.
fn install(mac: bool) -> &'static str {
    if mac {
        "Install or reinstall QEMU with Homebrew (brew install qemu), which brings the x86-64 UEFI build"
    } else {
        "Install your distribution's OVMF or edk2-ovmf package"
    }
}

pub fn missing(secure: SecureBoot) -> String {
    if secure != SecureBoot::Off {
        if crate::tools::sandboxed() {
            return "This Flatpak includes no Secure Boot firmware, and its sandbox cannot use the system's. Set Secure \
                    Boot to off, or use BoxCraft outside Flatpak."
                .into();
        }
        return format!(
            "No Secure Boot firmware {} was found. Looked in {} for a QEMU firmware descriptor for x86-64 on Q35 that \
             lists secure-boot and requires-smm{}. {}{}, or choose \
             another Secure Boot setting.",
            if secure == SecureBoot::Enforcing { "with enrolled keys" } else { "without enrolled keys" },
            DESCRIPTORS[1..].join(", "),
            if secure == SecureBoot::Enforcing { " and enrolled-keys" } else { " but not enrolled-keys" },
            install(cfg!(target_os = "macos")),
            if secure == SecureBoot::Enforcing && !cfg!(target_os = "macos") {
                ", which ships such a variables file on Fedora and Debian"
            } else {
                ""
            },
        );
    }
    let mut dirs: Vec<&str> = Vec::new();
    for (code, _) in KNOWN {
        let dir = code.rsplit_once('/').map_or(code, |(dir, _)| dir);
        if !dirs.contains(&dir) {
            dirs.push(dir);
        }
    }
    format!(
        "No UEFI firmware without Secure Boot was found. Looked for QEMU firmware descriptors in {} and for a code \
         and variables pair in {}. {}, or set {CODE_ENV} and {VARS_ENV} to a matching code and variables file.",
        DESCRIPTORS[1..].join(", "),
        dirs.join(", "),
        install(cfg!(target_os = "macos"))
    )
}

#[cfg(test)]
mod tests {
    use super::{CODE_ENV, Format, Pair, SecureBoot, blank_vars, image, install, missing, pairs_in};
    use std::fs;
    use std::path::{Path, PathBuf};

    fn put(root: &Path, path: &str, bytes: &[u8]) -> PathBuf {
        let path = root.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, bytes).unwrap();
        path
    }

    fn raw(root: &Path, path: &str, kib: usize) -> PathBuf {
        put(root, path, &vec![0; kib * 1024])
    }

    fn qcow2(root: &Path, path: &str, kib: u64) -> PathBuf {
        let mut header = b"QFI\xfb\0\0\0\x03".to_vec();
        header.resize(24, 0);
        header.extend((kib * 1024).to_be_bytes());
        put(root, path, &header)
    }

    fn describe(root: &Path, name: &str, code: &str, vars: &str, format: &str, features: &str) {
        let text = format!(
            r#"{{"interface-types":["uefi"],"mapping":{{"device":"flash",
            "executable":{{"filename":"/{code}","format":"{format}"}},
            "nvram-template":{{"filename":"/{vars}","format":"{format}"}}}},
            "targets":[{{"architecture":"x86_64","machines":["pc-i440fx-*","pc-q35-*"]}}],
            "features":[{features}]}}"#
        );
        put(root, &format!("usr/share/qemu/firmware/{name}"), text.as_bytes());
    }

    // Folder names here differ by more than case: macOS and Windows would merge OVMF and ovmf.
    fn find(root: &Path) -> Vec<Pair> {
        pairs_in(root, None, None, None, None, None).unwrap()
    }

    #[test]
    fn nothing_is_found_in_an_empty_tree_and_the_message_names_the_places_and_the_override() {
        let tmp = tempfile::tempdir().unwrap();
        assert!(find(tmp.path()).is_empty());
        let message = missing(SecureBoot::Off);
        assert_eq!(message.matches("/usr/share/edk2/ovmf").count(), 1, "{message}");
        for part in ["/usr/share/qemu/firmware", "/usr/share/OVMF", "/usr/share/edk2/ovmf", CODE_ENV] {
            assert!(message.contains(part), "{message}");
        }
    }

    #[test]
    fn homebrew_descriptors_are_read_on_a_mac_only() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        raw(root, "opt/homebrew/share/qemu/edk2-x86_64-code.fd", 3584);
        raw(root, "opt/homebrew/share/qemu/edk2-i386-vars.fd", 512);
        let text = r#"{"interface-types":["uefi"],"mapping":{"device":"flash",
            "executable":{"filename":"/opt/homebrew/share/qemu/edk2-x86_64-code.fd","format":"raw"},
            "nvram-template":{"filename":"/opt/homebrew/share/qemu/edk2-i386-vars.fd","format":"raw"}},
            "targets":[{"architecture":"x86_64","machines":["pc-i440fx-*","pc-q35-*"]}],"features":[]}"#;
        put(root, "opt/homebrew/share/qemu/firmware/60-edk2-x86_64.json", text.as_bytes());
        assert_eq!(find(root).len(), usize::from(cfg!(target_os = "macos")));
    }

    #[test]
    fn a_template_the_package_left_out_is_replaced_by_a_blank_one_for_a_four_mebibyte_build_only() {
        let tmp = tempfile::tempdir().unwrap();
        let (root, made) = (tmp.path().join("root"), tmp.path().join("made"));
        let find = |made: Option<&Path>| pairs_in(&root, None, None, made, None, None).unwrap();
        let code = raw(&root, "fw/code.fd", 3568);
        raw(&root, "fw/secure-code.fd", 3568);
        raw(&root, "fw/small-code.fd", 1920);
        describe(&root, "50-secure.json", "fw/secure-code.fd", "fw/gone.fd", "raw", r#""requires-smm","secure-boot""#);
        describe(&root, "60-plain.json", "fw/code.fd", "fw/gone.fd", "raw", "");
        // Not made up: a template with enrolled keys, and one for a build of another size.
        describe(
            &root,
            "40-enrolled.json",
            "fw/secure-code.fd",
            "fw/gone.fd",
            "raw",
            r#""enrolled-keys","requires-smm","secure-boot""#,
        );
        describe(&root, "61-small.json", "fw/small-code.fd", "fw/gone.fd", "raw", "");
        // Nowhere to put one: the descriptor stays unusable, as before.
        assert!(find(None).is_empty());
        let found = find(Some(&made));
        assert_eq!(found.iter().map(|pair| pair.secure).collect::<Vec<_>>(), [SecureBoot::Capable, SecureBoot::Off]);
        assert_eq!(found[1].code, code);
        assert!(found[1].vars.starts_with(&made));
        // The pair is one whole flash image, and the blank file is put back when something else is in its place.
        let whole = |pair: &Pair| image(&pair.code).unwrap().1 + image(&pair.vars).unwrap().1;
        assert!(whole(&found[1]).is_power_of_two());
        fs::write(&found[1].vars, b"changed").unwrap();
        assert_eq!(find(Some(&made)), found);
        assert_eq!(fs::read(&found[1].vars).unwrap(), blank_vars());
        // The firmware checks that the 16-bit words of the volume header add up to zero.
        let words =
            blank_vars()[..0x48].chunks(2).fold(0u16, |sum, w| sum.wrapping_add(u16::from_le_bytes([w[0], w[1]])));
        assert_eq!(words, 0);
        // A template the package did install is used as it is.
        let vars = raw(&root, "fw/gone.fd", 528);
        assert_eq!(find(Some(&made))[2].vars, vars);
    }

    #[test]
    fn the_message_names_what_a_mac_can_install_instead_of_a_distribution_package() {
        assert!(install(true).contains("Homebrew") && !install(true).contains("distribution"));
        assert!(install(false).contains("distribution"));
        let message = missing(SecureBoot::Off);
        assert_eq!(message.contains("Homebrew"), cfg!(target_os = "macos"), "{message}");
        assert_eq!(message.contains("OVMF or edk2-ovmf package"), !cfg!(target_os = "macos"), "{message}");
    }

    #[test]
    fn a_descriptor_without_secure_boot_wins_over_known_paths() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let secure = raw(root, "fw/secure-code.fd", 3568);
        let code = raw(root, "fw/code.fd", 3568);
        let vars = raw(root, "fw/vars.fd", 528);
        describe(root, "50-secure.json", "fw/secure-code.fd", "fw/vars.fd", "raw", r#""requires-smm","secure-boot""#);
        describe(root, "60-plain.json", "fw/code.fd", "fw/vars.fd", "raw", r#""acpi-s3""#);
        describe(root, "40-absent.json", "fw/none.fd", "fw/vars.fd", "raw", "");
        describe(root, "41-wrong-format.json", "fw/code.fd", "fw/vars.fd", "qcow2", "");
        put(root, "usr/share/qemu/firmware/42-broken.json", b"{");
        let known = Pair {
            code: raw(root, "usr/share/edk2/ovmf/OVMF_CODE.fd", 1920),
            vars: raw(root, "usr/share/edk2/ovmf/OVMF_VARS.fd", 128),
            ..Pair::default()
        };
        // The Secure Boot build is listed for machines that ask for it, and never as a plain pair.
        let secure = Pair { code: secure, vars: vars.clone(), secure: SecureBoot::Capable };
        assert_eq!(find(root), [secure, Pair { code, vars, ..Pair::default() }, known]);
    }

    #[test]
    fn secure_boot_builds_come_from_descriptors_only_and_say_whether_keys_are_enrolled() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let code = raw(root, "fw/secure-code.fd", 3568);
        let vars = raw(root, "fw/vars.fd", 528);
        let enrolled = raw(root, "fw/vars.ms.fd", 528);
        describe(
            root,
            "40-enrolled.json",
            "fw/secure-code.fd",
            "fw/vars.ms.fd",
            "raw",
            r#""enrolled-keys","requires-smm","secure-boot""#,
        );
        describe(root, "50-secure.json", "fw/secure-code.fd", "fw/vars.fd", "raw", r#""requires-smm","secure-boot""#);
        // Not offered: Secure Boot without SMM, SMM alone and enrolled keys alone are not what BoxCraft configures.
        for (name, features) in
            [("51.json", r#""secure-boot""#), ("52.json", r#""requires-smm""#), ("53.json", r#""enrolled-keys""#)]
        {
            describe(root, name, "fw/secure-code.fd", "fw/vars.fd", "raw", features);
        }
        // A well-known path alone never counts as a Secure Boot build.
        raw(root, "usr/share/edk2/ovmf/OVMF_CODE.fd", 1920);
        raw(root, "usr/share/edk2/ovmf/OVMF_VARS.fd", 128);
        let found = find(root);
        assert_eq!(found.len(), 3);
        assert_eq!(found[0], Pair { code: code.clone(), vars: enrolled, secure: SecureBoot::Enforcing });
        assert_eq!(found[1], Pair { code, vars, secure: SecureBoot::Capable });
        assert_eq!(found[2].secure, SecureBoot::Off);
        for (mode, with, without) in [
            (SecureBoot::Capable, "but not enrolled-keys", "Fedora"),
            (SecureBoot::Enforcing, "and enrolled-keys", "but not"),
        ] {
            let message = missing(mode);
            assert!(
                message.contains("/usr/share/qemu/firmware") && message.contains(with) && !message.contains(without),
                "{message}"
            );
        }
    }

    #[test]
    fn a_descriptor_in_an_earlier_directory_masks_the_same_name() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        raw(root, "fw/code.fd", 3568);
        raw(root, "fw/vars.fd", 528);
        describe(root, "60-plain.json", "fw/code.fd", "fw/vars.fd", "raw", "");
        put(root, "etc/qemu/firmware/60-plain.json", b"{}");
        assert!(find(root).is_empty());
    }

    #[test]
    fn known_paths_need_both_files_from_one_build() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        raw(root, "usr/share/OVMF/OVMF_CODE_4M.fd", 3568);
        assert!(find(root).is_empty());
        // A 2 MiB build's variables do not belong to a 4 MiB build's code.
        let vars = raw(root, "usr/share/OVMF/OVMF_VARS_4M.fd", 128);
        assert!(find(root).is_empty());
        raw(root, "usr/share/OVMF/OVMF_VARS_4M.fd", 528);
        assert_eq!(find(root).len(), 1);
        assert_eq!(find(root)[0].vars, vars);
    }

    #[test]
    fn qcow2_firmware_reports_its_format_and_guest_visible_size() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let code = qcow2(root, "usr/share/edk2/ovmf/OVMF_CODE_4M.qcow2", 3568);
        let vars = qcow2(root, "usr/share/edk2/ovmf/OVMF_VARS_4M.qcow2", 528);
        assert_eq!(find(root), [Pair { code, vars: vars.clone(), ..Pair::default() }]);
        assert_eq!(image(&vars).unwrap(), (Format::Qcow2, 528 * 1024));
        assert_eq!(image(&raw(root, "plain", 4)).unwrap(), (Format::Raw, 4096));
    }

    #[test]
    fn the_override_comes_first_and_is_refused_when_incomplete_missing_or_mismatched() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        raw(root, "usr/share/edk2/ovmf/OVMF_CODE.fd", 1920);
        raw(root, "usr/share/edk2/ovmf/OVMF_VARS.fd", 128);
        let code = raw(root, "mine/code.fd", 3568);
        let vars = raw(root, "mine/vars.fd", 528);
        let find = |code: Option<&Path>, vars: Option<&Path>| {
            pairs_in(root, None, None, None, code.map(Into::into), vars.map(Into::into))
        };
        let found = find(Some(&code), Some(&vars)).unwrap();
        assert_eq!(found.len(), 2);
        assert_eq!(found[0], Pair { code: code.clone(), vars: vars.clone(), ..Pair::default() });
        assert!(find(Some(&code), None).unwrap_err().contains("both"));
        assert!(find(Some(&code), Some(&root.join("mine/none.fd"))).unwrap_err().contains("not a file"));
        assert!(find(Some(&vars), Some(&code)).unwrap_err().contains("not a code file"));
        assert!(
            find(Some(&code), Some(&root.join("usr/share/edk2/ovmf/OVMF_VARS.fd"))).unwrap_err().contains("not a code")
        );
        assert!(find(Some(Path::new("code.fd")), Some(&vars)).unwrap_err().contains("absolute"));
    }

    #[test]
    fn a_descriptor_in_the_user_configuration_folder_is_read() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("root");
        let code = raw(&root, "fw/code.fd", 3568);
        let vars = raw(&root, "fw/vars.fd", 528);
        describe(&root, "60-plain.json", "fw/code.fd", "fw/vars.fd", "raw", "");
        let config = tmp.path().join("config");
        fs::create_dir_all(config.join("qemu")).unwrap();
        fs::rename(root.join("usr/share/qemu/firmware"), config.join("qemu/firmware")).unwrap();
        assert!(find(&root).is_empty());
        assert_eq!(
            pairs_in(&root, Some(&config), None, None, None, None).unwrap(),
            [Pair { code, vars, ..Pair::default() }]
        );
    }

    #[test]
    fn the_bundled_descriptors_come_first_and_name_files_beside_them() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("root");
        raw(&root, "fw/code.fd", 3568);
        raw(&root, "fw/vars.fd", 528);
        describe(&root, "60-edk2-x86_64.json", "fw/code.fd", "fw/vars.fd", "raw", "");
        describe(&root, "70-other.json", "fw/code.fd", "fw/vars.fd", "raw", "");
        // QEMU installs descriptors that name its configured prefix, not where the bundle landed.
        let share = tmp.path().join("bundle/share/qemu");
        let code = raw(&share, "edk2-x86_64-code.fd", 3568);
        let vars = raw(&share, "edk2-i386-vars.fd", 528);
        fs::rename(root.join("usr/share/qemu/firmware/60-edk2-x86_64.json"), share.join("60-edk2-x86_64.json"))
            .unwrap();
        let text = fs::read_to_string(share.join("60-edk2-x86_64.json")).unwrap();
        let text = text.replace("/fw/code.fd", "/usr/local/share/qemu/edk2-x86_64-code.fd");
        put(
            &share,
            "firmware/60-edk2-x86_64.json",
            text.replace("/fw/vars.fd", "/usr/local/share/qemu/edk2-i386-vars.fd").as_bytes(),
        );
        let found = pairs_in(&root, None, Some(&share), None, None, None).unwrap();
        assert_eq!(found[0], Pair { code, vars, ..Pair::default() });
        assert_eq!(found[1].code, root.join("fw/code.fd"));
        assert_eq!(found.len(), 2);
    }
}
