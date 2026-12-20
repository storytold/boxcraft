//! Ubuntu Server and Desktop: Subiquity autoinstall from a separate NoCloud seed disc.
//! Each further image is its own file with one `server(...)` or `desktop(...)` call, so the pin stays per image.
use super::{Recipe, Stage, Staged, seed_iso};
use zeroize::Zeroizing;

pub static RECIPE: Recipe =
    server("24.04.5 amd64", "ubuntu-server", "97f3d7ffb032c3eb3b23d2c8be9cc76e60c2c1f2c0146ba5ba9fe01cafae0fd8");

pub(super) const fn server(release: &'static str, image: &'static str, sha256: &'static str) -> Recipe {
    Recipe {
        os: "Ubuntu Server",
        release,
        image,
        sha256,
        cpus: 2,
        memory_mib: 2048,
        disk_gib: 12,
        kernel: "/casper/vmlinuz",
        initrd: "/casper/initrd",
        append: "autoinstall console=tty0 ---",
        online: None,
        stage,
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

// Subiquity sees no NIC during offline setup. Give the emulated e1000
// DHCP on later NAT boots and skip wait-online when only loopback exists.
// Server only: the desktop's NetworkManager already does both.
const NETPLAN: &str = "    - |
      set -eu
      umask 077
      mkdir -p /target/etc/netplan
      cat > /target/etc/netplan/60-boxcraft.yaml <<'NETPLAN'
      network:
        version: 2
        ethernets:
          boxcraft:
            match:
              driver: e1000
            dhcp4: true
            optional: true
      NETPLAN
      unit=/target/etc/systemd/system/systemd-networkd-wait-online.service.d
      mkdir -p \"$unit\"
      cat > \"$unit/boxcraft.conf\" <<'UNIT'
      [Unit]
      ConditionPathExistsGlob=/sys/class/net/*/device
      UNIT
";

fn answers(user: &str, hostname: &str, hash: &str, server: bool) -> String {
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
{late}    - echo {marker} >/dev/ttyS0
",
        late = if server { NETPLAN } else { "" },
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
    let user_data = Zeroizing::new(answers(account.user, account.hostname, stage.hash, server));
    let meta_data = format!("instance-id: boxcraft-{}\n", boxcraft_model::MachineId::new_v4());
    let seed =
        seed_iso(stage.dir, "cidata", &[("user-data", user_data.as_bytes()), ("meta-data", meta_data.as_bytes())])?;
    Ok(Staged { seed: Some(seed), ..Default::default() })
}

#[cfg(test)]
#[test]
fn answers_install_offline_onto_the_whole_disk_and_report_completion() {
    let config = answers("tester", "boxcraft-test", "$6$salt$hash", true);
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
    let server = answers("tester", "boxcraft-test", "$6$salt$hash", true);
    let desktop = answers("tester", "boxcraft-test", "$6$salt$hash", false);
    assert_eq!(desktop, server.replace(NETPLAN, ""));
    assert!(!desktop.contains("netplan") && desktop.contains("password: '$6$salt$hash'"));
    assert!(desktop.contains("name: direct") && desktop.contains("fallback: offline-install"));
    assert!(desktop.ends_with("  late-commands:\n    - echo BOXCRAFT_INSTALLED >/dev/ttyS0\n"));
}
