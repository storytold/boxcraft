//! Ubuntu Server and Desktop: Subiquity autoinstall from a separate NoCloud seed disc.
//! Each further image is its own file with one `server(...)` or `desktop(...)` call, so the pin stays per image.
use super::{Agent, Devices, Recipe, Stage, Staged, agent, seed_iso};
use boxcraft_model::Architecture;
use zeroize::Zeroizing;

pub static RECIPE: Recipe =
    server("24.04.5 amd64", "ubuntu-server", "97f3d7ffb032c3eb3b23d2c8be9cc76e60c2c1f2c0146ba5ba9fe01cafae0fd8");

pub(super) const fn server(release: &'static str, image: &'static str, sha256: &'static str) -> Recipe {
    Recipe {
        os: "Ubuntu Server",
        release,
        image,
        sha256,
        arch: Architecture::X86_64,
        cpus: 2,
        memory_mib: 2048,
        disk_gib: 12,
        kernel: "/casper/vmlinuz",
        initrd: "/casper/initrd",
        append: "autoinstall console=tty0 ---",
        online: None,
        agent: Agent::FirstBoot("archive.ubuntu.com"),
        stage,
    }
}

/// The Arm64 server image. `acpi=nospcr` keeps the installer on the screen, as in `debian_arm.rs`.
/// The installed 26.04 guest's sources name `archive.ubuntu.com`, as on a PC; an older release
/// names the ports archive instead, and its file says so.
pub(super) const fn server_arm(release: &'static str, image: &'static str, sha256: &'static str) -> Recipe {
    Recipe {
        arch: Architecture::Aarch64,
        append: "autoinstall console=tty0 acpi=nospcr ---",
        ..server(release, image, sha256)
    }
}

pub(super) const fn desktop(release: &'static str, image: &'static str, sha256: &'static str) -> Recipe {
    Recipe {
        os: "Ubuntu Desktop",
        memory_mib: 4096,
        disk_gib: 20,
        stage: stage_desktop,
        ..server(release, image, sha256)
    }
}

/// The Arm64 desktop image: the desktop's answers on the Arm board, with `acpi=nospcr` as for the server.
pub(super) const fn desktop_arm(release: &'static str, image: &'static str, sha256: &'static str) -> Recipe {
    Recipe {
        arch: Architecture::Aarch64,
        append: "autoinstall console=tty0 acpi=nospcr ---",
        ..desktop(release, image, sha256)
    }
}

// Subiquity sees no NIC during offline setup. Give the machine's adapter, the e1000 on a PC or
// VirtIO on the Arm board, DHCP on later NAT boots and skip wait-online when only loopback exists.
// Server only: the desktop's NetworkManager already does both.
fn netplan(nic: &str) -> String {
    format!(
        "    - |
      set -eu
      umask 077
      mkdir -p /target/etc/netplan
      cat > /target/etc/netplan/60-boxcraft.yaml <<'NETPLAN'
      network:
        version: 2
        ethernets:
          boxcraft:
            match:
              driver: {nic}
            dhcp4: true
            optional: true
      NETPLAN
      unit=/target/etc/systemd/system/systemd-networkd-wait-online.service.d
      mkdir -p \"$unit\"
      cat > \"$unit/boxcraft.conf\" <<'UNIT'
      [Unit]
      ConditionPathExistsGlob=/sys/class/net/*/device
      UNIT
"
    )
}

// Neither disc carries the guest agent, so both leave the job that installs it from the
// Ubuntu archive at the first boot online. The desktop already has spice-vdagent.
// util-linux-extra holds hwclock, which the agent runs when it sets the clock.
fn guest_agent() -> String {
    let apt = "apt-get -o DPkg::Lock::Timeout=300";
    let job = agent::systemd(
        "/target",
        &format!("{apt} update && DEBIAN_FRONTEND=noninteractive {apt} install -y qemu-guest-agent util-linux-extra"),
    );
    job.iter().fold("    - |\n      set -eu\n".to_owned(), |text, command| format!("{text}      {command}\n"))
}

fn answers(user: &str, hostname: &str, hash: &str, server: bool, devices: Devices) -> String {
    format!(
        "#cloud-config
autoinstall:
  version: 1
  refresh-installer:
    update: false
  apt:
    fallback: offline-install
    geoip: false
  identity:
    hostname: '{hostname}'
    username: '{user}'
    password: '{hash}'
  storage:
    layout:
      name: direct
  shutdown: poweroff
  user-data:
    runcmd:
      - [rm, -f, /var/log/installer/autoinstall-user-data, /var/lib/cloud/instance/user-data.txt, /var/lib/cloud/instance/user-data.txt.i]
  late-commands:
{late}{agent}    - echo {marker} >/dev/{serial}
",
        late = if server { netplan(devices.nic) } else { String::new() },
        serial = devices.serial,
        agent = guest_agent(),
        marker = super::MARKER
    )
}

fn stage(stage: &Stage) -> Result<Staged, String> {
    seed(stage, true)
}

fn stage_desktop(stage: &Stage) -> Result<Staged, String> {
    seed(stage, false)
}

fn seed(stage: &Stage, server: bool) -> Result<Staged, String> {
    let account = stage.account;
    let user_data = Zeroizing::new(answers(account.user, account.hostname, stage.hash, server, stage.devices));
    let meta_data = format!("instance-id: boxcraft-{}\n", boxcraft_model::MachineId::new_v4());
    let seed =
        seed_iso(stage.dir, "cidata", &[("user-data", user_data.as_bytes()), ("meta-data", meta_data.as_bytes())])?;
    Ok(Staged { seed: Some(seed), ..Default::default() })
}

#[cfg(test)]
#[test]
fn answers_install_offline_onto_the_whole_disk_and_report_completion() {
    let config = answers("tester", "boxcraft-test", "$6$salt$hash", true, Devices::PC);
    assert!(config.starts_with("#cloud-config\nautoinstall:\n"));
    assert!(config.contains("username: 'tester'") && config.contains("hostname: 'boxcraft-test'"));
    assert!(config.contains("password: '$6$salt$hash'"));
    assert!(config.contains("name: direct") && config.contains("fallback: offline-install"));
    assert!(config.contains("shutdown: poweroff") && config.ends_with("    - echo BOXCRAFT_INSTALLED >/dev/ttyS0\n"));
    assert!(config.contains("driver: e1000") && config.contains("ConditionPathExistsGlob=/sys/class/net/*/device"));
}

#[cfg(test)]
#[test]
fn desktop_answers_are_the_server_answers_without_the_netplan_file() {
    let server = answers("tester", "boxcraft-test", "$6$salt$hash", true, Devices::PC);
    let desktop = answers("tester", "boxcraft-test", "$6$salt$hash", false, Devices::PC);
    assert_eq!(desktop, server.replace(&netplan("e1000"), ""));
    assert!(!desktop.contains("netplan") && desktop.contains("password: '$6$salt$hash'"));
    assert!(desktop.contains("name: direct") && desktop.contains("fallback: offline-install"));
    assert!(
        desktop.ends_with(&format!("  late-commands:\n{}    - echo BOXCRAFT_INSTALLED >/dev/ttyS0\n", guest_agent()))
    );
}

#[cfg(test)]
#[test]
fn both_leave_the_guest_agent_job_in_the_new_system_before_reporting_completion() {
    for server in [true, false] {
        let config = answers("tester", "boxcraft-test", "$6$salt$hash", server, Devices::PC);
        let (_, late) = config.split_once("  late-commands:\n").unwrap();
        let job = late.find("install -y qemu-guest-agent").unwrap();
        assert!(job < late.find("BOXCRAFT_INSTALLED").unwrap());
        assert!(late.contains("/target/etc/systemd/system/multi-user.target.wants/boxcraft-guest-agent.service"));
        // Every line of the job sits inside its YAML block, indented under the list item.
        let block = late.split("    - |\n").last().unwrap().split_once("    - echo").unwrap().0;
        assert!(block.lines().all(|line| line.starts_with("      ")), "{block}");
    }
}

#[cfg(test)]
#[test]
fn on_the_arm_board_the_server_gives_its_virtio_adapter_dhcp_and_reports_on_its_serial_port() {
    let pc = answers("tester", "boxcraft-test", "$6$salt$hash", true, Devices::PC);
    let arm = answers("tester", "boxcraft-test", "$6$salt$hash", true, Devices::ARM);
    assert!(arm.contains("driver: virtio_net") && !arm.contains("e1000"));
    assert!(arm.ends_with("    - echo BOXCRAFT_INSTALLED >/dev/ttyAMA0\n") && !arm.contains("ttyS0"));
    // Only the adapter and the port differ.
    assert_eq!(arm.replace("virtio_net", "e1000").replace("ttyAMA0", "ttyS0"), pc);
}
