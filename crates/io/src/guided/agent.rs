//! The QEMU guest agent in a guided guest. A recipe whose installer carries the package installs it
//! during setup. The others leave a job in the guest that installs it from the distribution's archive
//! at the first boot with a default route, starts it and removes itself. A boot without a network
//! leaves the job for the next boot, so an offline guest never fails a boot over it.

/// Where the installed guest gets `qemu-guest-agent`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Agent {
    /// From the installer's own packages, or the online recipe's server, during setup.
    Setup,
    /// From this server, at the first boot with a network, by a job the recipe leaves in the guest.
    FirstBoot(&'static str),
}

const NAME: &str = "boxcraft-guest-agent";
const SCRIPT: &str = "/usr/local/sbin/boxcraft-guest-agent";
const UNIT: &str = "/etc/systemd/system/boxcraft-guest-agent.service";
const OFFLINE: &str = "No network yet. BoxCraft installs the QEMU guest agent at a later boot.";

/// Shell commands that write `lines` to `path`, one `echo` each. A line holds no single quote or
/// backslash: a preseed answer would expand the backslash.
pub(super) fn write_file(path: &str, lines: &[&str]) -> Vec<String> {
    lines
        .iter()
        .enumerate()
        .map(|(n, line)| {
            debug_assert!(!line.contains(['\'', '\\']), "{line}");
            format!("echo '{line}' {} {path}", if n == 0 { ">" } else { ">>" })
        })
        .collect()
}

/// Shell commands that leave the one-shot systemd job in the system at `root`: "" inside the
/// installed system, "/target" from an installer that mounts it there. `install` installs
/// `qemu-guest-agent` with the distribution's package manager and fails when it cannot. The
/// agent's own udev rule starts it whenever its port appears; the job restarts it once for this boot.
pub(super) fn systemd(root: &str, install: &str) -> Vec<String> {
    let script = [
        "#!/bin/sh",
        // DHCP can lag network-online.target, so wait up to a minute for a default route.
        "for attempt in 1 2 3 4 5 6 7 8 9 10 11 12; do",
        "  ip route | grep -q ^default && break",
        "  sleep 5",
        "done",
        &format!("ip route | grep -q ^default || {{ echo \"{OFFLINE}\"; exit 0; }}"),
        &format!("{install} || exit 1"),
        // Restarted, not started: some agents check for hwclock only as they start.
        "systemctl restart qemu-guest-agent.service || true",
        &format!("systemctl disable {NAME}.service"),
        &format!("rm -f {UNIT} {SCRIPT}"),
    ];
    let unit = [
        "[Unit]",
        "Description=Install the QEMU guest agent once the guest is online (BoxCraft guided setup)",
        "Wants=network-online.target",
        "After=network-online.target",
        "[Service]",
        "Type=oneshot",
        &format!("ExecStart={SCRIPT}"),
        "[Install]",
        "WantedBy=multi-user.target",
    ];
    let wants = format!("{root}/etc/systemd/system/multi-user.target.wants");
    let mut commands = vec![format!("mkdir -p {root}/usr/local/sbin {wants}")];
    commands.extend(write_file(&format!("{root}{SCRIPT}"), &script));
    commands.push(format!("chmod 755 {root}{SCRIPT}"));
    commands.extend(write_file(&format!("{root}{UNIT}"), &unit));
    commands.push(format!("ln -sf {UNIT} {wants}/{NAME}.service"));
    commands
}

/// The same job as an OpenRC service for Alpine Linux, written into the running installer's
/// `/etc` and included in what `setup-disk` copies to the new system with its runlevels. `repositories` are added
/// to `/etc/apk/repositories` unless a network repository is already there. Each command is also
/// a YAML plain scalar, so no line holds `: ` or ` #`.
pub(super) fn openrc(repositories: &[&str]) -> Vec<String> {
    let path = format!("/etc/init.d/{NAME}");
    let script = [
        "#!/sbin/openrc-run",
        "description=\"Install the QEMU guest agent once the guest is online (BoxCraft guided setup)\"",
        "depend() {",
        "  need net",
        "}",
        "start() {",
        &format!("  ip route | grep -q ^default || {{ einfo \"{OFFLINE}\"; return 0; }}"),
        "  ebegin \"Installing the QEMU guest agent from the Alpine mirror\"",
        &format!(
            "  grep -q ^http /etc/apk/repositories || for url in {}; do echo $url >>/etc/apk/repositories; done",
            repositories.join(" ")
        ),
        "  apk add qemu-guest-agent || { eend 1; return 1; }",
        "  modprobe virtio_console 2>/dev/null",
        "  grep -qx virtio_console /etc/modules || echo virtio_console >>/etc/modules",
        "  rc-update add qemu-guest-agent default",
        "  rc-service qemu-guest-agent start",
        &format!("  rc-update del {NAME} default"),
        &format!("  rm -f {path}"),
        "  eend 0",
        "}",
    ];
    let mut commands = write_file(&path, &script);
    commands.push(format!("chmod 755 {path}"));
    // setup-disk copies the runlevel link but not a new file in /etc/init.d unless lbu is told.
    commands.push(format!("lbu include {path}"));
    commands.push(format!("rc-update add {NAME} default"));
    commands
}

/// The same job as an rc.d script for FreeBSD, written by a shell inside the installed system.
/// It also loads the VirtIO console driver at every boot, which the agent's port needs.
pub(super) fn rc_d() -> Vec<String> {
    let path = format!("/usr/local/etc/rc.d/{NAME}");
    let rcvar = NAME.replace('-', "_");
    let script = [
        "#!/bin/sh",
        &format!("# PROVIDE: {rcvar}"),
        "# REQUIRE: NETWORKING",
        ". /etc/rc.subr",
        &format!("name={rcvar}"),
        &format!("rcvar={rcvar}_enable"),
        &format!("start_cmd={rcvar}_start"),
        "stop_cmd=:",
        &format!("{rcvar}_start() {{"),
        "  for attempt in 1 2 3 4 5 6 7 8 9 10 11 12; do",
        "    route -n get default >/dev/null 2>&1 && break",
        "    sleep 5",
        "  done",
        &format!("  route -n get default >/dev/null 2>&1 || {{ echo \"{OFFLINE}\"; return 0; }}"),
        "  echo \"Installing the QEMU guest agent from pkg.FreeBSD.org.\"",
        "  env ASSUME_ALWAYS_YES=yes pkg install -y qemu-guest-agent || return 1",
        "  kldload -n virtio_console",
        "  sysrc qemu_guest_agent_enable=YES",
        "  service qemu-guest-agent start",
        &format!("  sysrc -x {rcvar}_enable"),
        &format!("  rm -f {path}"),
        "}",
        "load_rc_config $name",
        "run_rc_command \"$1\"",
    ];
    let mut commands = vec!["mkdir -p /usr/local/etc/rc.d".to_owned()];
    commands.extend(write_file(&path, &script));
    commands.push(format!("chmod 755 {path}"));
    commands.push(format!("sysrc {rcvar}_enable=YES"));
    commands.push("sysrc -f /boot/loader.conf virtio_console_load=YES".to_owned());
    commands
}

#[cfg(test)]
mod tests {
    use super::*;

    // One command per line, none of which a preseed answer would expand.
    fn one_line_each(commands: &[String]) {
        assert!(commands.iter().all(|command| !command.contains(['\\', '\n'])), "{commands:?}");
    }

    #[test]
    fn the_systemd_job_installs_the_agent_when_online_and_then_removes_itself() {
        let commands = systemd("/target", "apt-get install -y qemu-guest-agent");
        one_line_each(&commands);
        let text = commands.join("\n");
        // Everything lands in the installed system, and the job is enabled without systemctl.
        assert!(commands.iter().all(|command| command.contains("/target/")), "{text}");
        assert!(text.contains("multi-user.target.wants/boxcraft-guest-agent.service"));
        let install = text.find("apt-get install").unwrap();
        let offline = text.find("exit 0").unwrap();
        let disable = text.find("systemctl disable").unwrap();
        // The offline check comes first, the clean-up only after a successful install.
        assert!(offline < install && install < disable && text[install..disable].contains("|| exit 1"));
        assert!(text.contains("After=network-online.target") && text.contains("Type=oneshot"));
        // Inside the installed system the same files go to the root.
        let chroot = systemd("", "dnf -y install qemu-guest-agent");
        assert!(chroot.iter().any(|command| command.ends_with("> /usr/local/sbin/boxcraft-guest-agent")));
        assert!(!chroot.join("\n").contains("/target"));
    }

    #[test]
    fn the_alpine_and_freebsd_jobs_enable_the_agent_and_remove_themselves() {
        let alpine = openrc(&["https://mirror.example/main"]);
        one_line_each(&alpine);
        // Each command is a runcmd item of the #alpine-config document.
        assert!(alpine.iter().all(|command| !command.contains(": ") && !command.contains(" #")), "{alpine:?}");
        let text = alpine.join("\n");
        assert!(text.contains("need net") && text.contains("https://mirror.example/main"));
        assert!(text.contains("rc-update add qemu-guest-agent default"));
        assert!(text.contains("lbu include /etc/init.d/boxcraft-guest-agent"));
        assert!(text.ends_with("rc-update add boxcraft-guest-agent default"));
        assert!(text.find("rc-update del boxcraft-guest-agent").unwrap() > text.find("apk add").unwrap());
        let freebsd = rc_d();
        one_line_each(&freebsd);
        let text = freebsd.join("\n");
        // rcorder reads these two lines to place the script after the network.
        assert!(text.contains("# PROVIDE: boxcraft_guest_agent") && text.contains("# REQUIRE: NETWORKING"));
        assert!(text.contains("qemu_guest_agent_enable=YES") && text.contains("virtio_console_load=YES"));
        assert!(text.contains("sysrc boxcraft_guest_agent_enable=YES"));
        assert!(text.find("sysrc -x").unwrap() > text.find("pkg install").unwrap());
    }
}
