//! Anaconda kickstart shared by the Fedora and RHEL-family recipes: `/ks.cfg` appended to the installer initrd.
use super::{Stage, Staged, initrd_with};
use zeroize::Zeroizing;

pub const KERNEL: &str = "/images/pxeboot/vmlinuz";
pub const INITRD: &str = "/images/pxeboot/initrd.img";
/// Anaconda loads its runtime image and packages from the disc in the optical drive.
pub const APPEND: &str = "inst.ks=file:/ks.cfg inst.repo=cdrom console=tty0 ---";

// `cdrom` is the only package source, so nothing is fetched. `packages` is the
// environment or group to install from the disc. Root stays locked and the
// account gets sudo through wheel. NetworkManager brings up DHCP on later NAT boots.
fn kickstart(user: &str, hostname: &str, hash: &str, packages: &str) -> String {
    format!(
        "text
cdrom
lang en_US.UTF-8
keyboard us
timezone UTC --utc
network --hostname={hostname}
rootpw --lock
user --name={user} --groups=wheel --password={hash} --iscrypted
ignoredisk --only-use=sda
zerombr
clearpart --all --initlabel --drives=sda
autopart
bootloader --boot-drive=sda
firstboot --disable
poweroff
%packages
{packages}
%end
%post
echo {marker} >/dev/ttyS0
%end
",
        marker = super::MARKER
    )
}

pub fn stage(stage: &Stage, packages: &str) -> Result<Staged, String> {
    let account = stage.account;
    let answers = Zeroizing::new(kickstart(account.user, account.hostname, stage.hash, packages));
    let initrd = initrd_with(stage, &[("ks.cfg", answers.as_bytes())])?;
    Ok(Staged { initrd: Some(initrd), ..Default::default() })
}

#[cfg(test)]
#[test]
fn kickstart_installs_offline_onto_the_whole_disk_and_reports_completion() {
    let text = kickstart("tester", "boxcraft-test", "$6$salt$hash", "@^minimal-environment");
    for line in [
        "cdrom",
        "network --hostname=boxcraft-test",
        "rootpw --lock",
        "user --name=tester --groups=wheel --password=$6$salt$hash --iscrypted",
        "ignoredisk --only-use=sda",
        "clearpart --all --initlabel --drives=sda",
        "bootloader --boot-drive=sda",
        "poweroff",
        "@^minimal-environment",
        "echo BOXCRAFT_INSTALLED >/dev/ttyS0",
    ] {
        assert!(text.lines().any(|found| found == line), "{line}");
    }
    // No network source, no reboot, and every section is closed.
    assert!(!["url ", "repo ", "reboot", "http"].iter().any(|word| text.contains(word)));
    assert_eq!(text.matches("\n%end\n").count(), 2);
}
