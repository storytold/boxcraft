//! FreeBSD 15.2 disc1: bsdinstall runs /etc/installerconfig, added to the private
//! copy of the disc, which boots with its own loader.
use super::{Agent, Recipe, Stage, Staged, agent, disc_with, seed_iso};
use boxcraft_model::Architecture;
use zeroize::Zeroizing;

pub static RECIPE: Recipe =
    recipe("15.2 amd64 disc1", "freebsd", "ca434b4ab155ac8d68938ef19bcbbda18041dd7b67e3c9ce2ffa5ac2d5185b7a");

/// Each release that takes these answers unchanged is pinned and tested on its own.
pub(super) const fn recipe(release: &'static str, image: &'static str, sha256: &'static str) -> Recipe {
    Recipe {
        os: "FreeBSD",
        release,
        image,
        sha256,
        arch: Architecture::X86_64,
        cpus: 1,
        memory_mib: 1024,
        disk_gib: 8,
        kernel: "",
        initrd: "",
        append: "",
        online: None,
        agent: Agent::FirstBoot("pkg.FreeBSD.org"),
        stage,
    }
}

const LABEL: &str = "BOXCRAFT";

// Holds no secrets because the disc copy is on disk. With no DISTRIBUTIONS,
// bsdinstall installs base system packages. The part after the
// interpreter line runs inside the installed system, which reads the account
// from the seed disc in memory; tar reads the disc without a mount, which
// cannot be undone from inside that system. The disc carries no guest agent, so the
// script leaves an rc.d job that installs it from pkg.FreeBSD.org at the first boot online.
// cuau0 is the first serial port without a carrier wait. bsdinstall restarts afterwards,
// which stops the guest.
fn installerconfig() -> String {
    format!(
        "PARTITIONS=ada0
export BSDINSTALL_PKG_REPOS_DIR=/usr/freebsd-packages/repos/
export COMPONENTS=base

#!/bin/sh
set -e
tar -xf /dev/iso9660/{LABEL} -C /tmp account
sh -e /tmp/account
rm /tmp/account
{job}
echo {marker} >/dev/cuau0
",
        job = agent::rc_d().join("\n"),
        marker = super::MARKER
    )
}

// The base system has no sudo, so root takes the same password for su from the
// wheel group. DHCP applies to an adapter attached on a later NAT boot.
fn account(user: &str, hostname: &str, hash: &str) -> String {
    format!(
        "echo '{hash}' | pw useradd -n {user} -c {user} -m -G wheel -s /bin/sh -H 0
echo '{hash}' | pw usermod -n root -H 0
sysrc hostname={hostname} ifconfig_DEFAULT=DHCP
"
    )
}

fn stage(stage: &Stage) -> Result<Staged, String> {
    disc_with(stage, &[("/etc/installerconfig", installerconfig().as_bytes())])?;
    let answers = Zeroizing::new(account(stage.account.user, stage.account.hostname, stage.hash));
    let seed = seed_iso(stage.dir, LABEL, &[("account", answers.as_bytes())])?;
    Ok(Staged { seed: Some(seed), ..Default::default() })
}

#[cfg(test)]
#[test]
fn answers_install_the_whole_disk_offline_and_report_completion() {
    let config = installerconfig();
    let (preamble, script) = config.split_once("\n#!/bin/sh\n").unwrap();
    // The package repository on the disc keeps bsdinstall off the network.
    assert_eq!(
        preamble,
        "PARTITIONS=ada0\nexport BSDINSTALL_PKG_REPOS_DIR=/usr/freebsd-packages/repos/\nexport COMPONENTS=base\n"
    );
    assert!(script.starts_with("set -e\n") && script.ends_with("echo BOXCRAFT_INSTALLED >/dev/cuau0\n"));
    assert!(script.contains("tar -xf /dev/iso9660/BOXCRAFT -C /tmp account\nsh -e /tmp/account\nrm /tmp/account\n"));
    // The guest agent job is left in the installed system before completion is reported.
    assert!(script.find("sysrc boxcraft_guest_agent_enable=YES").unwrap() < script.find("BOXCRAFT_INSTALLED").unwrap());
    let text = account("tester", "boxcraft-test", "$6$salt$hash");
    for line in [
        "echo '$6$salt$hash' | pw useradd -n tester -c tester -m -G wheel -s /bin/sh -H 0",
        "echo '$6$salt$hash' | pw usermod -n root -H 0",
        "sysrc hostname=boxcraft-test ifconfig_DEFAULT=DHCP",
    ] {
        assert!(text.lines().any(|found| found == line), "{line}");
    }
    // The disc copy is written to disk; the hash must stay on the seed.
    assert!(!config.contains("$6$") && !config.contains("tester"));
}
