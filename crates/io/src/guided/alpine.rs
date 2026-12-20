//! Alpine Linux Extended 3.25.1: tiny-cloud reads an `#alpine-config` document from a NoCloud seed disc.
//! The Standard image has no kernel or boot loader packages, so it cannot install offline.
use super::{Recipe, Stage, Staged, seed_iso};
use zeroize::Zeroizing;

pub static RECIPE: Recipe = Recipe {
    os: "Alpine Linux",
    release: "3.25.1 Extended x86-64",
    image: "alpine-extended",
    sha256: "13aafcc944ad8d6a57c1ebc1b1c732f898cf7a32a093109e06c58b665d110a08",
    cpus: 1,
    memory_mib: 1024,
    disk_gib: 2,
    kernel: "/boot/vmlinuz-lts",
    initrd: "/boot/initramfs-lts",
    append: "modules=loop,squashfs,sd-mod,usb-storage quiet ---",
    online: None,
    stage,
};

fn answers(user: &str, hostname: &str, hash: &str) -> String {
    // The first user becomes tiny-cloud's default user: it joins wheel and wheel gets doas
    // without a password, so runcmd replaces that rule. It also turns off the SSH server
    // tiny-cloud enabled, gives a later NAT adapter DHCP and enables the services setup-alpine
    // would. The document's own autoinstall key runs after runcmd and can only reboot, so
    // runcmd calls setup-disk itself.
    format!(
        "#alpine-config
hostname: '{hostname}'
users:
  - name: '{user}'
    hashed_passwd: '{hash}'
    lock_passwd: false
runcmd:
  - passwd -l root
  - echo 'permit persist :wheel' >/etc/doas.d/wheel.conf
  - printf 'auto lo\\niface lo inet loopback\\nauto eth0\\niface eth0 inet dhcp\\n' >/etc/network/interfaces
  - rc-update del sshd default
  - rc-update add networking boot && rc-update add seedrng boot && rc-update add acpid && rc-update add crond
  - tiny-cloud --disable
  - lbu include /home
  - ERASE_DISKS=/dev/sda setup-disk -m sys /dev/sda && echo {marker} >/dev/ttyS0
  - poweroff
",
        marker = super::MARKER
    )
}

fn stage(stage: &Stage) -> Result<Staged, String> {
    let account = stage.account;
    let user_data = Zeroizing::new(answers(account.user, account.hostname, stage.hash));
    let meta_data = format!("instance-id: boxcraft-{}\n", boxcraft_model::MachineId::new_v4());
    let seed =
        seed_iso(stage.dir, "cidata", &[("user-data", user_data.as_bytes()), ("meta-data", meta_data.as_bytes())])?;
    Ok(Staged { seed: Some(seed), ..Default::default() })
}

#[cfg(test)]
#[test]
fn answers_install_offline_onto_the_whole_disk_and_report_completion() {
    let config = answers("tester", "boxcraft-test", "$6$salt$hash");
    assert!(config.starts_with("#alpine-config\nhostname: 'boxcraft-test'\n"));
    assert!(config.contains("  - name: 'tester'\n    hashed_passwd: '$6$salt$hash'\n    lock_passwd: false\n"));
    assert!(config.contains("  - passwd -l root\n") && config.contains("permit persist :wheel"));
    assert!(config.contains("  - rc-update del sshd default\n") && config.contains("iface eth0 inet dhcp\\n'"));
    // No mirror, package or autoinstall keys: packages come from the disc and setup-disk gets one disk.
    assert!(!config.contains("apk") && !config.contains("autoinstall") && !config.contains("http"));
    let install = "  - ERASE_DISKS=/dev/sda setup-disk -m sys /dev/sda && echo BOXCRAFT_INSTALLED >/dev/ttyS0\n";
    assert!(config.ends_with(&format!("{install}  - poweroff\n")));
}
