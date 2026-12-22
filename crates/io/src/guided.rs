//! Unattended install recipes, one file each, offline unless a recipe is marked online. Labels and filenames are never proof of eligibility.
mod boot;
mod kickstart;
pub use boot::{BootModes, boot_modes};

use crate::catalog;
use std::{
    fmt::Write as _,
    fs::{self, File},
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};
use tempfile::TempDir;
use zeroize::Zeroizing;

mod alma;
mod alpine;
mod arch;
mod debian;
mod fedora;
mod freebsd;
mod freebsd151;
mod leap;
mod leap160;
mod rocky;
mod ubuntu;
mod ubuntu_2604;
mod ubuntu_2610;
mod ubuntu_desktop;
mod ubuntu_desktop_2604;
mod ubuntu_desktop_2610;

macro_rules! recipes {
    ($($file:ident),*) => {
        pub static RECIPES: &[&Recipe] = &[$(&$file::RECIPE),*];
    };
}
// Register a recipe by adding its `mod` line above and its name here. See docs/GUIDED-SETUP.md.
recipes!(
    ubuntu,
    ubuntu_2604,
    ubuntu_2610,
    ubuntu_desktop,
    ubuntu_desktop_2604,
    ubuntu_desktop_2610,
    debian,
    alpine,
    leap,
    leap160,
    rocky,
    alma,
    fedora,
    arch,
    freebsd,
    freebsd151
);
// Not a recipe: its media has no pinned digest. See docs/GUIDED-SETUP.md.
pub mod windows;

/// Every answer file writes this line to the first serial port and then powers
/// the guest off. The host reads it back from the install log.
pub const MARKER: &str = "BOXCRAFT_INSTALLED";

pub struct Recipe {
    pub os: &'static str,
    pub release: &'static str,
    /// Catalog image ID, with the digest pinned again here so refreshing the
    /// download catalog alone cannot enable unattended partitioning for an
    /// installer nobody tested.
    pub image: &'static str,
    pub sha256: &'static str,
    /// Minimum hardware. Every recipe so far needs x86-64 with BIOS.
    pub cpus: u16,
    pub memory_mib: u32,
    pub disk_gib: u32,
    /// Installer kernel and initrd inside the ISO, booted directly with `append`.
    /// An empty `kernel` boots the disc with its own loader instead.
    pub kernel: &'static str,
    pub initrd: &'static str,
    pub append: &'static str,
    /// `None` installs from the disc alone with no network adapter. `Some(server)` gives the
    /// installer outbound NAT and downloads packages from that server, so the installed
    /// system is not pinned by any checksum here. The user must agree before it starts.
    pub online: Option<&'static str>,
    /// Writes the answer file into private memory-backed storage.
    stage: fn(&Stage) -> Result<Staged, String>,
}

pub struct Account<'a> {
    pub user: &'a str,
    pub hostname: &'a str,
    pub password: &'a str,
}

/// What a recipe gets to stage its answers. `hash` is a salted SHA-512 crypt of the password.
struct Stage<'a> {
    dir: &'a Path,
    /// The private, writable copy of the installer disc under `/var/tmp`.
    iso: &'a Path,
    initrd: &'a Path,
    account: &'a Account<'a>,
    hash: &'a str,
}

/// Files the recipe wrote under `Stage::dir`: a second disc, a replacement initrd, or both.
#[derive(Default)]
struct Staged {
    seed: Option<PathBuf>,
    initrd: Option<PathBuf>,
}

impl Recipe {
    pub fn name(&self) -> String {
        format!("{} {}", self.os, self.release)
    }
    fn media(&self) -> Option<&'static catalog::Image> {
        catalog::IMAGES.iter().find(|i| i.id == self.image && i.iso_sha256 == self.sha256)
    }
    /// What the user must read and accept before an online recipe starts.
    pub fn online_notice(&self) -> Option<String> {
        self.online.map(|server| {
            format!(
                "{} setup downloads packages from {server} during installation. The installer image is verified, but the downloaded packages are whatever that server offers today and are not pinned by a BoxCraft checksum. The guest gets outbound NAT with no port forwards until setup powers off.",
                self.os
            )
        })
    }
    pub fn requirements(&self) -> String {
        format!(
            "{} guided setup needs x86-64, BIOS, {} CPU{}, {} MiB memory and a {} GiB disk or larger.",
            self.os,
            self.cpus,
            if self.cpus == 1 { "" } else { "s" },
            self.memory_mib,
            self.disk_gib
        )
    }
}

/// A cheap candidate by exact size. Only the digest check in `prepare` authorizes an install.
pub fn recipe_for(iso: &Path) -> Option<&'static Recipe> {
    let size = iso.metadata().ok().filter(|m| m.is_file())?.len();
    RECIPES.iter().copied().find(|r| r.media().is_some_and(|i| i.iso_size == size))
}

pub fn media_error() -> String {
    let names: Vec<_> = RECIPES.iter().map(|r| r.name()).collect();
    format!(
        "Guided install requires one of these exact images from Download ISO: {}. Choose manual install for other media.",
        names.join(", ")
    )
}

/// Owns the staged files. Drop after QEMU opens its read-only drives, or on abort.
/// There is intentionally no Debug or Serialize implementation.
pub struct Prepared {
    pub iso: PathBuf,
    /// `None` boots the disc itself; `initrd` and `append` are then unused.
    pub kernel: Option<PathBuf>,
    pub initrd: PathBuf,
    pub append: &'static str,
    pub seed: Option<PathBuf>,
    _media: TempDir,
    _answers: TempDir,
}

pub fn validate(user: &str, hostname: &str, password: &str) -> Result<(), String> {
    let lower_or_digit = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit();
    if !(1..=32).contains(&user.len())
        || !user.as_bytes()[0].is_ascii_lowercase()
        || !user.bytes().all(|b| lower_or_digit(b) || matches!(b, b'-' | b'_'))
    {
        return Err("Use 1–32 lowercase letters, digits, hyphens or underscores. Start with a letter.".into());
    }
    // System user and group names on the approved Server image plus names
    // reserved by its installer (usr/lib/user-setup/reserved-usernames).
    const RESERVED: &str =
        "adm admin alias asterisk audio backup bin bind cdrom ceph crontab cupsys daemon dcc dhcp dhcpcd dialout dictd
dip disk dnsmasq dovecot fax fetchmail firebird floppy ftn ftp fuse fwupd-refresh games gdm gnats grsec-proc
grsec-sock-all grsec-sock-clt grsec-sock-srv grsec-tpe haclient hacluster haldaemon hplilp identd input irc
jwhois klog kmem kvm landscape libvirt-qemu list lp lpadmin lxd maas mail man messagebus mysql mythtv netdev
netplan news nobody nogroup opensrf operator plugdev polkitd pollinate powerdev proxy qmail qmaild qmaill
qmailp qmailq qmailr qmails radvd rdma render root saned sasl sbuild scanner sgx shadow slocate slurm src ssh
sshd ssl-cert sslwrap staff statd sudo sync sys syslog systemd-journal systemd-network systemd-resolve
systemd-timesync tac-plus tape tcpdump telnetd tftpd tss tty users utmp uucp uuidd vchkpw video voice vpopmail
www-data chrony dbus halt lock mem polkitd shutdown sssd systemd-coredump systemd-oom utempter wheel";
    if RESERVED.split_ascii_whitespace().any(|name| name == user) {
        return Err("Choose a username that is not reserved for a system account.".into());
    }
    if !(1..=63).contains(&hostname.len())
        || hostname.starts_with('-')
        || hostname.ends_with('-')
        || !hostname.bytes().all(|b| lower_or_digit(b) || b == b'-')
        || hostname == "localhost"
    {
        return Err("Use 1–63 lowercase letters or digits with optional internal hyphens. Avoid localhost.".into());
    }
    if !(1..=128).contains(&password.len())
        || password.trim().is_empty()
        || !password.bytes().all(|b| b == b' ' || b.is_ascii_graphic())
    {
        return Err("Choose a password with 1–128 printable ASCII characters and at least one non-space.".into());
    }
    Ok(())
}

fn password_hash(password: &str) -> Result<Zeroizing<Vec<u8>>, String> {
    let mut child = Command::new("openssl")
        .args(["passwd", "-6", "-stdin"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| "Install OpenSSL to prepare the guest password.")?;
    let mut input = child.stdin.take().expect("piped");
    let sent = input.write_all(password.as_bytes()).and_then(|_| input.write_all(b"\n"));
    drop(input);
    let error = "Unable to prepare the guest password with OpenSSL.";
    let result = child.wait_with_output().map_err(|_| error)?;
    let mut encoded = Zeroizing::new(result.stdout);
    if sent.is_err()
        || !result.status.success()
        || encoded.pop() != Some(b'\n')
        || !encoded.starts_with(b"$6$")
        || !(90..=106).contains(&encoded.len())
        || !encoded.iter().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'$' | b'.' | b'/'))
    {
        return Err(error.into());
    }
    Ok(encoded)
}

pub(crate) fn run_xorriso(dir: &Path, args: &[&str]) -> Result<(), String> {
    let status = boxcraft_model::tools::command(boxcraft_model::tools::Tool::Xorriso)
        .current_dir(dir)
        .arg("-no_rc")
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|_| {
            if boxcraft_model::tools::sandboxed() {
                "Guided setup needs xorriso, which this Flatpak does not include and the sandbox cannot take from the system. Install from the ISO by hand, or use BoxCraft outside Flatpak."
            } else {
                "Install xorriso for guided setup."
            }
        })?;
    if !status.success() {
        return Err("Cannot prepare installation media. Check temporary storage and xorriso.".into());
    }
    Ok(())
}

fn private_dir(parent: &Path) -> Result<TempDir, String> {
    let mut builder = tempfile::Builder::new();
    builder.prefix("boxcraft-setup-");
    #[cfg(unix)]
    builder.permissions(std::os::unix::fs::PermissionsExt::from_mode(0o700));
    builder.tempdir_in(parent).map_err(|err| format!("Cannot prepare private storage in {} ({err})", parent.display()))
}

/// Builds an ISO 9660 disc with this volume label from in-memory files.
fn seed_iso(dir: &Path, label: &str, files: &[(&str, &[u8])]) -> Result<PathBuf, String> {
    let mut args = vec!["-as", "mkisofs", "-quiet", "-V", label, "-J", "-r", "-o", "seed.iso"];
    for (name, data) in files {
        fs::write(dir.join(name), data).map_err(|_| "Cannot write a private answer file to temporary storage.")?;
        args.push(name);
    }
    run_xorriso(dir, &args)?;
    for (name, _) in files {
        fs::remove_file(dir.join(name)).map_err(|_| "Cannot remove temporary answer files.")?;
    }
    Ok(dir.join("seed.iso"))
}

/// Copies the installer initrd and appends these files at its root as a second
/// `newc` cpio archive. The kernel unpacks concatenated archives in order.
fn initrd_with(stage: &Stage, files: &[(&str, &[u8])]) -> Result<PathBuf, String> {
    let mut data = fs::read(stage.initrd).map_err(|_| "Cannot read the installer initial RAM disk.")?;
    data.resize(data.len().next_multiple_of(4), 0);
    for (inode, (name, content)) in files.iter().chain(&[("TRAILER!!!", &[][..])]).enumerate() {
        let mut header = format!("070701{:08X}{:08X}", inode + 1, 0o100600);
        for field in [0, 0, 1, 0, content.len(), 0, 0, 0, 0, name.len() + 1, 0] {
            write!(header, "{field:08X}").expect("string");
        }
        for part in [[header.as_bytes(), name.as_bytes(), &[0]].concat().as_slice(), content] {
            data.extend_from_slice(part);
            data.resize(data.len().next_multiple_of(4), 0);
        }
    }
    let path = stage.dir.join("initrd");
    fs::write(&path, data).map_err(|_| "Cannot write a private initial RAM disk in /dev/shm.")?;
    Ok(path)
}

/// Adds these files to the private copy of the installer disc, keeping its boot
/// records. The copy sits on disk in `/var/tmp`, so keep secrets on a seed disc.
fn disc_with(stage: &Stage, files: &[(&str, &[u8])]) -> Result<(), String> {
    let iso = stage.iso.to_str().ok_or("Use UTF-8 paths")?;
    let mut args = vec!["-dev", iso, "-boot_image", "any", "keep"];
    for (name, data) in files {
        fs::write(stage.dir.join("disc"), data).map_err(|_| "Cannot write a private answer file in /dev/shm.")?;
        args.extend(["-map", "disc", name]);
    }
    run_xorriso(stage.dir, &args)?;
    fs::remove_file(stage.dir.join("disc")).map_err(|_| "Cannot remove temporary answer files.".into())
}

pub fn prepare(
    recipe: &Recipe,
    iso: &Path,
    account: &Account,
    progress: &mut dyn FnMut(&str) -> bool,
) -> Result<Prepared, String> {
    validate(account.user, account.hostname, account.password)?;
    if !cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        return Err("Guided install currently requires Linux x86-64.".into());
    }
    let image = recipe.media().filter(|_| iso.is_file()).ok_or_else(media_error)?;
    let source = File::open(iso).map_err(|e| format!("Cannot open installer ({e})"))?;
    if !source.metadata().is_ok_and(|m| m.is_file() && m.len() == image.iso_size) {
        return Err(media_error());
    }
    let media = private_dir(Path::new("/var/tmp"))?;
    let iso = media.path().join("source.iso");
    let target = File::create_new(&iso).map_err(|e| format!("Cannot stage installer ({e})"))?;
    let mut last = None;
    catalog::transfer(source, target, image.iso_size, image.iso_sha256, "Verifying", &mut |_, done, total| {
        let percent = done * 100 / total;
        if last == Some(percent) {
            return true;
        }
        last = Some(percent);
        progress(&format!("Verifying {} · {percent}%", recipe.name()))
    })
    .map_err(|e| {
        if e.is::<std::io::Error>() {
            format!("Cannot stage installer in /var/tmp ({e})")
        } else if e.to_string() == "Cancelled" {
            "Cancelled".into()
        } else {
            media_error()
        }
    })?;
    let direct = !recipe.kernel.is_empty();
    if direct && !progress("Extracting installer kernel and initial RAM disk") {
        return Err("Cancelled".into());
    }
    if direct {
        run_xorriso(
            media.path(),
            &[
                "-osirrox",
                "on",
                "-indev",
                "source.iso",
                "-extract",
                recipe.kernel,
                "vmlinuz",
                "-extract",
                recipe.initrd,
                "initrd",
            ],
        )?;
    }
    let kernel = media.path().join("vmlinuz");
    let initrd = media.path().join("initrd");
    for artifact in [&kernel, &initrd] {
        if direct && !artifact.symlink_metadata().is_ok_and(|m| m.is_file() && m.len() > 0) {
            return Err(media_error());
        }
    }
    if !progress("Preparing private installation media") {
        return Err("Cancelled".into());
    }
    let answers = private_dir(Path::new("/dev/shm"))?;
    let encoded = password_hash(account.password)?;
    let hash = std::str::from_utf8(&encoded).map_err(|_| "Invalid OpenSSL output.")?;
    let staged = (recipe.stage)(&Stage { dir: answers.path(), iso: &iso, initrd: &initrd, account, hash })?;
    if !progress("Installation media ready") {
        return Err("Cancelled".into());
    }
    Ok(Prepared {
        iso,
        kernel: direct.then_some(kernel),
        initrd: staged.initrd.unwrap_or(initrd),
        append: recipe.append,
        seed: staged.seed,
        _media: media,
        _answers: answers,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reject_ambiguous_identity_and_unusable_passwords() {
        let password = "memory-only test!";
        for name in [
            "",
            "root",
            "sys",
            "www-data",
            "qmail",
            "dhcpcd",
            "tss",
            "kvm",
            "1name",
            "Ab",
            "a:b",
            "a\nfoo",
            "o'reilly",
            &"x".repeat(33),
        ] {
            assert!(validate(name, "guest", password).is_err());
        }
        for host in ["", "localhost", "guest.name", "a:b", "a\nfoo", "-guest", "guest-", "lab_1", &"a".repeat(64)] {
            assert!(validate("tester", host, password).is_err());
        }
        for bad in ["", "        ", "line\nfeed", "non-ascii-λ", &"a".repeat(129)] {
            assert!(validate("tester", "guest", bad).is_err());
        }
        // Length is the user's choice: a lab guest may have a short password.
        for short in ["a", "testing"] {
            assert!(validate("tester", "guest", short).is_ok(), "{short}");
        }
        assert!(validate("user_a-7", "lab-5", password).is_ok());
    }

    #[test]
    fn changing_the_catalog_requires_a_reviewed_recipe() {
        let mut sizes = std::collections::HashSet::new();
        for recipe in RECIPES {
            let image = catalog::IMAGES.iter().find(|image| image.id == recipe.image).unwrap();
            assert_eq!(image.iso_sha256, recipe.sha256, "{}", recipe.name());
            assert_eq!(image.arch, boxcraft_model::Architecture::X86_64);
            // Size picks the candidate recipe, so no two recipes may share one.
            assert!(sizes.insert(image.iso_size));
            assert!(
                (recipe.kernel.is_empty() || recipe.append.ends_with("---")) && recipe.cpus > 0 && recipe.disk_gib > 0
            );
            assert!(media_error().contains(&recipe.name()));
            // Only a recipe that names its server may reach the network, and it must say so.
            assert_eq!(recipe.online_notice().is_some(), recipe.online.is_some());
            if let Some(server) = recipe.online {
                let notice = recipe.online_notice().unwrap();
                assert!(notice.contains(server) && notice.contains("not pinned") && notice.contains("NAT"));
            }
        }
    }

    #[test]
    fn size_selects_a_candidate_recipe_and_nothing_else_does() {
        let root = tempfile::tempdir().unwrap();
        for recipe in RECIPES {
            // The name of a different installer must not matter.
            let path = root.path().join("FD14LIVE.iso");
            let file = File::create(&path).unwrap();
            file.set_len(recipe.media().unwrap().iso_size).unwrap();
            assert!(std::ptr::eq(recipe_for(&path).unwrap(), *recipe));
            file.set_len(recipe.media().unwrap().iso_size - 1).unwrap();
            assert!(recipe_for(&path).is_none());
        }
        assert!(recipe_for(root.path()).is_none());
        assert!(recipe_for(&root.path().join("ubuntu-24.04.5-live-server-amd64.iso")).is_none());
    }

    #[test]
    fn appended_initrd_is_an_aligned_newc_archive() {
        let dir = tempfile::tempdir().unwrap();
        let initrd = dir.path().join("source");
        fs::write(&initrd, b"12345").unwrap();
        let account = Account { user: "tester", hostname: "lab", password: "" };
        let stage = Stage { dir: dir.path(), iso: &initrd, initrd: &initrd, account: &account, hash: "" };
        let data = fs::read(initrd_with(&stage, &[("preseed.cfg", b"abc")]).unwrap()).unwrap();
        assert!(data.starts_with(b"12345\0\0\x00070701") && data.len().is_multiple_of(4));
        let header = std::str::from_utf8(&data[8..118]).unwrap();
        assert_eq!(&header[14..22], "00008180");
        assert_eq!((&header[54..62], &header[94..102]), ("00000003", "0000000C"));
        assert_eq!(&data[118..136], b"preseed.cfg\0\0\0abc\0");
        assert_eq!(&data[136..142], b"070701");
        assert!(data[136..].windows(11).any(|name| name == b"TRAILER!!!\0"));
    }

    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    #[test]
    fn misleading_name_and_cancellation_never_authorize_extraction() {
        let recipe = RECIPES[0];
        let image = recipe.media().unwrap();
        let root = tempfile::tempdir().unwrap();
        let source = root.path().join(image.filename);
        fs::write(&source, b"fake image").unwrap();
        let password = "memory-only test!";
        let account = Account { user: "tester", hostname: "lab", password };
        let result = prepare(recipe, &source, &account, &mut |_| panic!("must not start"));
        assert!(matches!(result, Err(e) if e == media_error()));
        // A sparse fixture lets us reach the first cancellation point without reading any media.
        File::options().write(true).open(&source).unwrap().set_len(image.iso_size).unwrap();
        let result = prepare(recipe, &source, &account, &mut |message| {
            assert!(message.contains("Verifying") && !message.contains(password));
            false
        });
        assert!(matches!(result, Err(e) if e == "Cancelled"));
        assert_eq!(source.metadata().unwrap().len(), image.iso_size);
        assert_eq!(fs::read_dir(root.path()).unwrap().count(), 1);
    }

    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    #[test]
    #[ignore = "requires Ubuntu Server 24.04.5 amd64 media, OpenSSL, xorriso and 4 GiB temporary space"]
    fn verified_preparation_roundtrip() {
        use std::os::unix::fs::PermissionsExt;
        let path = PathBuf::from(std::env::var_os("BOXCRAFT_UBUNTU_ISO").expect("set BOXCRAFT_UBUNTU_ISO"));
        let password = "memory-only test!";
        let account = Account { user: "tester", hostname: "boxcraft-test", password };
        let prepared = prepare(recipe_for(&path).unwrap(), &path, &account, &mut |status| {
            assert!(!status.contains(password));
            true
        })
        .unwrap();
        let parent = prepared.iso.parent().unwrap().to_owned();
        let answers = prepared.seed.as_ref().unwrap().parent().unwrap().to_owned();
        for dir in [&parent, &answers] {
            assert_eq!(dir.metadata().unwrap().permissions().mode() & 0o777, 0o700);
        }
        assert_ne!(path, prepared.iso);
        assert_eq!(boot_modes(&prepared.iso), Some(BootModes { bios: true, uefi: true }));
        assert_eq!(prepared.iso.metadata().unwrap().len(), path.metadata().unwrap().len());
        assert_eq!(fs::read_dir(&answers).unwrap().count(), 1);
        run_xorriso(&answers, &["-osirrox", "on", "-indev", "seed.iso", "-extract", "/user-data", "check"]).unwrap();
        let config = fs::read_to_string(answers.join("check")).unwrap();
        assert!(config.starts_with("#cloud-config\nautoinstall:\n"));
        assert!(config.contains("username: 'tester'") && config.contains("hostname: 'boxcraft-test'"));
        assert!(config.contains("password: '$6$") && !config.contains(password));
        assert!(config.contains("name: direct") && config.contains("fallback: offline-install"));
        assert!(config.contains("shutdown: poweroff") && config.contains("BOXCRAFT_INSTALLED"));
        assert!(
            config.contains("driver: e1000") && config.contains("dhcp4: true") && config.contains("optional: true")
        );
        assert!(config.contains("ConditionPathExistsGlob=/sys/class/net/*/device"));
        drop(prepared);
        assert!(!parent.exists() && !answers.exists() && path.is_file());
    }
}
