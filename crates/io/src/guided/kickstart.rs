//! Anaconda kickstart shared by the Fedora and RHEL-family recipes: `/ks.cfg` appended to the installer initrd.
use super::{Agent, Devices, Stage, Staged, agent, initrd_with};
use zeroize::Zeroizing;

pub const KERNEL: &str = "/images/pxeboot/vmlinuz";
pub const INITRD: &str = "/images/pxeboot/initrd.img";
/// Anaconda loads its runtime image and packages from the disc in the optical drive.
pub const APPEND: &str = "inst.ks=file:/ks.cfg inst.repo=cdrom console=tty0 ---";
/// The same on the Arm board, where `acpi=nospcr` keeps the installer on the screen.
pub const APPEND_ARM: &str = "inst.ks=file:/ks.cfg inst.repo=cdrom console=tty0 acpi=nospcr ---";

// `cdrom` is the only package source, so nothing is fetched. `packages` is the
// environment or group to install from the disc. Root stays locked and the
// account gets sudo through wheel. NetworkManager brings up DHCP on later NAT boots.
// The guest agent comes from the disc when it carries the package, or else at first
// boot from the distribution's repositories, which the release package configures.
// %post runs inside the installed system; restorecon gives the new files their SELinux labels.
// On UEFI automatic partitioning adds the EFI system partition itself.
fn kickstart(user: &str, hostname: &str, hash: &str, packages: &str, guest_agent: Agent, devices: Devices) -> String {
    let Devices { disk, serial, .. } = devices;
    let (package, post) = match guest_agent {
        Agent::Setup => ("\nqemu-guest-agent", String::new()),
        Agent::FirstBoot(_) => {
            let mut post = agent::systemd("", "dnf -y install qemu-guest-agent");
            post.push("restorecon -R /usr/local/sbin /etc/systemd/system || true".into());
            ("", post.join("\n") + "\n")
        }
    };
    format!(
        "text
cdrom
lang en_US.UTF-8
keyboard us
timezone UTC --utc
network --hostname={hostname}
rootpw --lock
user --name={user} --groups=wheel --password={hash} --iscrypted
ignoredisk --only-use={disk}
zerombr
clearpart --all --initlabel --drives={disk}
autopart
bootloader --boot-drive={disk}
firstboot --disable
poweroff
%packages
{packages}{package}
%end
%post
{post}echo {marker} >/dev/{serial}
%end
",
        marker = super::MARKER
    )
}

pub fn stage(stage: &Stage, packages: &str, agent: Agent) -> Result<Staged, String> {
    let account = stage.account;
    let answers = Zeroizing::new(kickstart(account.user, account.hostname, stage.hash, packages, agent, stage.devices));
    let initrd = initrd_with(stage, &[("ks.cfg", answers.as_bytes())])?;
    Ok(Staged { initrd: Some(initrd), ..Default::default() })
}

#[cfg(test)]
#[test]
fn kickstart_installs_offline_onto_the_whole_disk_and_reports_completion() {
    let text = kickstart(
        "tester",
        "boxcraft-test",
        "$6$salt$hash",
        "@^minimal-environment",
        Agent::FirstBoot("x"),
        Devices::PC,
    );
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

#[cfg(test)]
#[test]
fn the_guest_agent_comes_from_the_disc_or_from_a_first_boot_job() {
    let section = |text: &str, name: &str| {
        text.split_once(&format!("\n%{name}\n")).unwrap().1.split_once("\n%end\n").unwrap().0.to_owned()
    };
    let disc = kickstart("tester", "lab", "$6$salt$hash", "@^server-product-environment", Agent::Setup, Devices::PC);
    assert!(section(&disc, "packages").lines().any(|line| line == "qemu-guest-agent"));
    assert!(!section(&disc, "post").contains("dnf"));
    let later = kickstart("tester", "lab", "$6$salt$hash", "@^minimal-environment", Agent::FirstBoot("x"), Devices::PC);
    assert!(!section(&later, "packages").contains("qemu-guest-agent"));
    let post = section(&later, "post");
    // The job is written into the installed system, enabled, labelled and before the completion line.
    assert!(post.contains("dnf -y install qemu-guest-agent") && post.contains("multi-user.target.wants"));
    assert!(post.find("restorecon").unwrap() < post.find(super::MARKER).unwrap());
    assert!(post.trim_end().ends_with("echo BOXCRAFT_INSTALLED >/dev/ttyS0"));
}

#[cfg(test)]
#[test]
fn on_the_arm_board_the_kickstart_takes_only_its_virtio_disk_and_reports_on_its_serial_port() {
    let arm = kickstart("tester", "lab", "$6$salt$hash", "@^server-product-environment", Agent::Setup, Devices::ARM);
    for line in [
        "ignoredisk --only-use=vda",
        "clearpart --all --initlabel --drives=vda",
        "bootloader --boot-drive=vda",
        "echo BOXCRAFT_INSTALLED >/dev/ttyAMA0",
    ] {
        assert!(arm.lines().any(|found| found == line), "{line}");
    }
    assert!(!arm.contains("sda") && !arm.contains("ttyS0"));
}
