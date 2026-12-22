//! Arch Linux 2026.12.01: the live ISO runs a setup script from a NoCloud seed disc.
//! Arch has no offline installer, so this recipe is online: packages come from the network.
use super::{Agent, Recipe, Stage, Staged, seed_iso};
use boxcraft_model::Architecture;
use zeroize::Zeroizing;

pub static RECIPE: Recipe = Recipe {
    os: "Arch Linux",
    release: "2026.12.01 x86-64",
    image: "arch",
    sha256: "f8afaefe7db7f33017f6b510526f565867b4482977c68e8b2d3b6471f274f468",
    arch: Architecture::X86_64,
    cpus: 1,
    memory_mib: 2048,
    disk_gib: 8,
    kernel: "/arch/boot/x86_64/vmlinuz-linux",
    initrd: "/arch/boot/x86_64/initramfs-linux.img",
    append: "archisobasedir=arch archisosearchuuid=2026-12-01-16-10-24-00 console=tty0 ---",
    online: Some("geo.mirror.pkgbuild.com"),
    agent: Agent::Setup,
    stage,
};

// The steps of the Arch installation guide. pacman checks every package signature against
// the keyring on the verified ISO, but the versions are whatever the mirror has today.
// The live ISO's cloud-init runs a user-data script as root once the network is up.
// The guest agent's udev rule starts it whenever its port appears, so it needs no enabling.
fn script(user: &str, hostname: &str, hash: &str) -> String {
    format!(
        "#!/bin/bash
set -euo pipefail
exec >/dev/tty1 2>&1
trap 'echo; echo BoxCraft setup failed. Read the messages above, then power off.' ERR
echo 'BoxCraft is installing Arch Linux. Packages come from {server}.'
systemctl stop reflector.service || true
echo 'Server = https://{server}/$repo/os/$arch' >/etc/pacman.d/mirrorlist
systemctl start pacman-init.service
for attempt in $(seq 30); do
  pacman -Sy --noconfirm archlinux-keyring && break
  [ \"$attempt\" -lt 30 ]
  sleep 10
done
echo ',,L,*' | sfdisk --label dos /dev/sda
mkfs.ext4 -q -F /dev/sda1
mount /dev/sda1 /mnt
pacstrap -K /mnt base linux grub sudo qemu-guest-agent
genfstab -U /mnt >>/mnt/etc/fstab
echo '{hostname}' >/mnt/etc/hostname
ln -sf /usr/share/zoneinfo/UTC /mnt/etc/localtime
echo 'en_US.UTF-8 UTF-8' >/mnt/etc/locale.gen
echo 'LANG=en_US.UTF-8' >/mnt/etc/locale.conf
printf '[Match]\\nName=en*\\n\\n[Network]\\nDHCP=yes\\n' >/mnt/etc/systemd/network/20-boxcraft.network
echo '%wheel ALL=(ALL:ALL) ALL' >/mnt/etc/sudoers.d/wheel
chmod 440 /mnt/etc/sudoers.d/wheel
arch-chroot /mnt /bin/bash -euo pipefail <<'CHROOT'
locale-gen
useradd -m -G wheel -p '{hash}' '{user}'
passwd -l root
systemctl enable systemd-networkd.service systemd-resolved.service
grub-install --target=i386-pc /dev/sda
grub-mkconfig -o /boot/grub/grub.cfg
rm -f /var/cache/pacman/pkg/*
CHROOT
ln -sf ../run/systemd/resolve/stub-resolv.conf /mnt/etc/resolv.conf
umount -R /mnt
echo {marker} >/dev/ttyS0
poweroff
",
        server = RECIPE.online.expect("online recipe"),
        marker = super::MARKER
    )
}

fn stage(stage: &Stage) -> Result<Staged, String> {
    let account = stage.account;
    let user_data = Zeroizing::new(script(account.user, account.hostname, stage.hash));
    let meta_data = format!("instance-id: boxcraft-{}\n", boxcraft_model::MachineId::new_v4());
    let seed =
        seed_iso(stage.dir, "cidata", &[("user-data", user_data.as_bytes()), ("meta-data", meta_data.as_bytes())])?;
    Ok(Staged { seed: Some(seed), ..Default::default() })
}

#[cfg(test)]
#[test]
fn script_installs_from_the_named_mirror_onto_the_whole_disk_and_reports_completion() {
    let text = script("tester", "boxcraft-test", "$6$salt$hash");
    assert!(text.starts_with("#!/bin/bash\nset -euo pipefail\n"));
    for line in [
        "echo 'Server = https://geo.mirror.pkgbuild.com/$repo/os/$arch' >/etc/pacman.d/mirrorlist",
        "echo ',,L,*' | sfdisk --label dos /dev/sda",
        "pacstrap -K /mnt base linux grub sudo qemu-guest-agent",
        "echo 'boxcraft-test' >/mnt/etc/hostname",
        "useradd -m -G wheel -p '$6$salt$hash' 'tester'",
        "passwd -l root",
        "grub-install --target=i386-pc /dev/sda",
        "echo BOXCRAFT_INSTALLED >/dev/ttyS0",
    ] {
        assert!(text.lines().any(|found| found == line), "{line}");
    }
    assert!(text.ends_with("echo BOXCRAFT_INSTALLED >/dev/ttyS0\npoweroff\n"));
    // The account lines sit in a quoted here-document, so the shell never expands the hash.
    let (_, chroot) = text.split_once("<<'CHROOT'\n").unwrap();
    assert!(chroot.split_once("\nCHROOT\n").unwrap().0.contains("$6$salt$hash"));
    // No other mirror, no plain download and nothing else on the disk is named.
    assert_eq!(text.matches("https://").count(), 1);
    assert!(!text.contains("http://") && !text.contains("/dev/sdb"));
}
