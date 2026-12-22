//! Debian 13.8 netinst: a preseed file appended to the text installer's initrd.
use super::{Recipe, Stage, Staged, initrd_with};
use zeroize::Zeroizing;

pub static RECIPE: Recipe = Recipe {
    os: "Debian",
    release: "13.8 amd64 netinst",
    image: "debian",
    sha256: "3770c7a54890f7574a68a8b402e553806a81d6bccfb379554caad3a9a857931e",
    cpus: 1,
    memory_mib: 1024,
    disk_gib: 8,
    kernel: "/install.amd/vmlinuz",
    initrd: "/install.amd/initrd.gz",
    append: "priority=critical console=tty0 ---",
    online: None,
    stage,
};

// The netinst disc carries the base system only. No mirror, no tasks and no
// upgrade keep the install offline; the late command adds the archive and DHCP
// on the first Ethernet adapter for later NAT boots. Keep backslash escapes out
// of answers: the installer expands them.
fn preseed(user: &str, hostname: &str, hash: &str) -> String {
    format!(
        "d-i debian-installer/locale string en_US.UTF-8
d-i keyboard-configuration/xkb-keymap select us
d-i netcfg/enable boolean false
d-i netcfg/get_hostname string {hostname}
d-i netcfg/hostname string {hostname}
d-i netcfg/get_domain string
d-i hw-detect/load_firmware boolean false
d-i passwd/root-login boolean false
d-i passwd/user-fullname string {user}
d-i passwd/username string {user}
d-i passwd/user-password-crypted password {hash}
d-i clock-setup/utc boolean true
d-i time/zone string UTC
d-i clock-setup/ntp boolean false
d-i partman-auto/disk string /dev/sda
d-i partman-auto/method string regular
d-i partman-auto/choose_recipe select atomic
d-i partman-partitioning/confirm_write_new_label boolean true
d-i partman/choose_partition select finish
d-i partman/confirm boolean true
d-i partman/confirm_nooverwrite boolean true
d-i apt-setup/cdrom/set-first boolean false
d-i apt-setup/use_mirror boolean false
d-i apt-setup/services-select multiselect
d-i apt-setup/disable-cdrom-entries boolean true
tasksel tasksel/first multiselect
d-i pkgsel/run_tasksel boolean false
d-i pkgsel/include string dbus
d-i pkgsel/upgrade select none
popularity-contest popularity-contest/participate boolean false
d-i grub-installer/only_debian boolean true
d-i grub-installer/bootdev string /dev/sda
d-i finish-install/reboot_in_progress note
d-i debian-installer/exit/poweroff boolean true
d-i preseed/late_command string \\
  {{ echo 'auto /en*=boxcraft'; echo 'iface boxcraft inet dhcp'; }} >/target/etc/network/interfaces.d/boxcraft; \\
  {{ echo 'deb http://deb.debian.org/debian trixie main'; \\
  echo 'deb http://deb.debian.org/debian trixie-updates main'; \\
  echo 'deb http://security.debian.org/debian-security trixie-security main'; }} >/target/etc/apt/sources.list; \\
  echo {marker} >/dev/ttyS0
",
        marker = super::MARKER
    )
}

fn stage(stage: &Stage) -> Result<Staged, String> {
    let account = stage.account;
    let answers = Zeroizing::new(preseed(account.user, account.hostname, stage.hash));
    // The installer reads /preseed.cfg from its initrd before asking anything.
    let initrd = initrd_with(stage, &[("preseed.cfg", answers.as_bytes())])?;
    Ok(Staged { initrd: Some(initrd), ..Default::default() })
}

#[cfg(test)]
#[test]
fn preseed_installs_offline_onto_the_whole_disk_and_reports_completion() {
    let text = preseed("tester", "boxcraft-test", "$6$salt$hash");
    for line in [
        "d-i passwd/username string tester",
        "d-i netcfg/get_hostname string boxcraft-test",
        "d-i passwd/user-password-crypted password $6$salt$hash",
        "d-i passwd/root-login boolean false",
        "d-i netcfg/enable boolean false",
        "d-i apt-setup/use_mirror boolean false",
        "tasksel tasksel/first multiselect",
        "d-i pkgsel/include string dbus",
        "d-i partman-auto/disk string /dev/sda",
        "d-i debian-installer/exit/poweroff boolean true",
    ] {
        assert!(text.lines().any(|found| found == line), "{line}");
    }
    assert!(text.trim_end().ends_with("echo BOXCRAFT_INSTALLED >/dev/ttyS0"));
    // The installer turns \\n inside a value into a line break, which cut an earlier late command short.
    assert!(!text.contains("\\n"));
    // Every answer is one line, apart from the continued late command at the end.
    let (answers, late) = text.split_once("d-i preseed/late_command string").unwrap();
    assert!(answers.lines().all(|line| line.split(' ').count() >= 3));
    assert!(late.trim_end().lines().rev().skip(1).all(|line| line.ends_with('\\')));
}
