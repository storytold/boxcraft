//! Exercise the public import, snapshot and recovery commands with tiny synthetic VDI layers.
//! The coverage runner installs qemu-utils and OVMF. No guest or VBox installation is needed.
use super::boxcraft;
use serde_json::Value;
use std::{fs, path::Path, process::Output};

const BASE: &str = "00000000-0000-0000-0000-000000000001";
const CHILD: &str = "00000000-0000-0000-0000-000000000002";
const CURRENT: &str = "00000000-0000-0000-0000-000000000003";
const REV_BASE: &str = "00000000-0000-0000-0000-000000000004";
const REV_CHILD: &str = "00000000-0000-0000-0000-000000000005";
const REV_CURRENT: &str = "00000000-0000-0000-0000-000000000006";
const SNAP_BASE: &str = "00000000-0000-0000-0000-000000000007";
const SNAP_CHILD: &str = "00000000-0000-0000-0000-000000000008";

fn uuid_bytes(id: &str) -> [u8; 16] {
    let hex: String = id.chars().filter(|c| *c != '-').collect();
    let mut bytes = [0; 16];
    for (i, byte) in bytes.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).unwrap();
    }
    bytes[..4].reverse();
    bytes[4..6].reverse();
    bytes[6..8].reverse();
    bytes
}

fn vdi(id: &str, revision: &str, parent: Option<(&str, &str)>, map: [u32; 3], blocks: &[u8]) -> Vec<u8> {
    let mut bytes = vec![0; 1024 + blocks.len() * 512];
    for (offset, value) in [
        (64, 0xbeda_107f_u32),
        (68, 0x10001),
        (72, 384),
        (76, if parent.is_some() { 4 } else { 1 }),
        (340, 512),
        (344, 1024),
        (360, 512),
        (368, 1536),
        (376, 512),
        (384, 3),
        (388, blocks.len() as u32),
        (512, map[0]),
        (516, map[1]),
        (520, map[2]),
    ] {
        bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }
    bytes[392..408].copy_from_slice(&uuid_bytes(id));
    bytes[408..424].copy_from_slice(&uuid_bytes(revision));
    if let Some((parent, revision)) = parent {
        bytes[424..440].copy_from_slice(&uuid_bytes(parent));
        bytes[440..456].copy_from_slice(&uuid_bytes(revision));
    }
    for (data, byte) in bytes[1024..].chunks_mut(512).zip(blocks) {
        data.fill(*byte);
    }
    bytes
}

fn check(output: Output) -> Value {
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    serde_json::from_slice(&output.stdout).unwrap()
}

#[test]
fn cold_uefi_import_requires_explicit_choice_and_recovers_every_checkpoint() {
    let arm = cfg!(all(target_os = "macos", target_arch = "aarch64"));
    let architecture = if arm { "aarch64" } else { "x86_64" };
    let platform = if arm { "ARM" } else { "x86" };
    // Linux Sonar installs both packages; a developer Mac may not have QEMU. Report
    // missing prerequisites instead of silently simulating a firmware or QEMU install.
    let required = cfg!(target_os = "linux") && std::env::var_os("CI").is_some();
    if !std::process::Command::new("qemu-img").arg("--version").output().is_ok_and(|o| o.status.success()) {
        assert!(!required, "Linux CI must install qemu-utils");
        eprintln!("qemu-img is not installed; UEFI checkpoint fixture unavailable");
        return;
    }
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let path = dir.join("guest.vbox");
    let library = dir.join("lab.json");
    fs::create_dir(dir.join("Snapshots")).unwrap();
    let free = u32::MAX;
    let zero = u32::MAX - 1;
    let files = [
        ("base.vdi", vdi(BASE, REV_BASE, None, [0, 1, zero], &[1, 2])),
        ("Snapshots/child.vdi", vdi(CHILD, REV_CHILD, Some((BASE, REV_BASE)), [free, zero, 0], &[3])),
        ("Snapshots/work.vdi", vdi(CURRENT, REV_CURRENT, Some((CHILD, REV_CHILD)), [free, 0, free], &[4])),
    ];
    for (name, bytes) in &files {
        fs::write(dir.join(name), bytes).unwrap();
    }
    let attach = |id| {
        format!(
            r#"<StorageControllers><StorageController name="SATA"><AttachedDevice type="HardDisk"><Image uuid="{{{id}}}"/></AttachedDevice></StorageController></StorageControllers>"#
        )
    };
    let hardware = format!(
        r#"<Platform architecture="{platform}"><CPU count="2"/></Platform><Hardware><Firmware type="EFI"/><Memory RAMSize="1024"/></Hardware>"#
    );
    let xml = format!(
        r#"<VirtualBox xmlns="http://www.virtualbox.org/" version="1.20-linux"><Machine name="Cold checkpoints" currentSnapshot="{{{SNAP_CHILD}}}"><MediaRegistry><HardDisks><HardDisk uuid="{{{BASE}}}" location="base.vdi" format="VDI"><HardDisk uuid="{{{CHILD}}}" location="Snapshots/child.vdi" format="VDI"><HardDisk uuid="{{{CURRENT}}}" location="Snapshots/work.vdi" format="VDI"/></HardDisk></HardDisk></HardDisks></MediaRegistry>{hardware}{}<Snapshot name="Root" uuid="{{{SNAP_BASE}}}">{hardware}{}<Snapshots><Snapshot name="Child" uuid="{{{SNAP_CHILD}}}">{hardware}{}</Snapshot></Snapshots></Snapshot></Machine></VirtualBox>"#,
        attach(CURRENT),
        attach(BASE),
        attach(CHILD),
    );
    fs::write(&path, &xml).unwrap();
    let cli = |args: &[&str]| boxcraft().arg("--library").arg(&library).args(args).output().unwrap();
    let metadata = check(cli(&["inspect", path.to_str().unwrap()]));
    assert_eq!(metadata["fresh_snapshot_firmware_required"], true);
    assert_eq!(metadata["snapshot_names"], serde_json::json!(["Root", "Child"]));
    let args = ["import-virtualbox", path.to_str().unwrap(), "--architecture", architecture, "--trust-source"];
    let denied = cli(&args);
    assert!(!denied.status.success());
    assert!(String::from_utf8_lossy(&denied.stderr).contains("--fresh-snapshot-firmware"));
    assert!(!library.exists());
    let other = if arm { "x86_64" } else { "aarch64" };
    let mismatch = cli(&[
        "import-virtualbox",
        path.to_str().unwrap(),
        "--architecture",
        other,
        "--trust-source",
        "--fresh-snapshot-firmware",
    ]);
    assert!(!mismatch.status.success());
    assert!(String::from_utf8_lossy(&mismatch.stderr).contains("architecture recorded"));
    assert!(!library.exists());
    let mut args = args.to_vec();
    args.push("--fresh-snapshot-firmware");
    let outcome = cli(&args);
    if !outcome.status.success() {
        let stderr = String::from_utf8_lossy(&outcome.stderr);
        // On non-CI developer systems, firmware may be absent. Do not swallow
        // arbitrary importer failures. CI provides the package and must pass.
        if !required
            && (stderr.contains("firmware was not found")
                || stderr.contains("firmware pair")
                || stderr.contains("Install your distribution")
                || stderr.contains("Install or reinstall QEMU"))
        {
            eprintln!("UEFI firmware fixture unavailable: {stderr}");
            return;
        }
    }
    let imported = check(outcome);
    let id = imported["id"].as_str().unwrap();
    let folder = dir.join("lab.json.machines").join(id);
    let image = folder.join("disk.qcow2");
    let vars = folder.join("vars.fd");
    let saved = folder.join("snapshot-vars");
    let fresh = fs::read(&vars).unwrap();
    let root_vars = saved.join("526f6f74.fd");
    let child_vars = saved.join("4368696c64.fd");
    assert_eq!(fs::read(&root_vars).unwrap(), fresh);
    assert_eq!(fs::read(&child_vars).unwrap(), fresh);
    let verify = |state: [u8; 3]| {
        let expected = dir.join("expected.raw");
        fs::write(&expected, state.into_iter().flat_map(|n| [n; 512]).collect::<Vec<_>>()).unwrap();
        let output = std::process::Command::new("qemu-img")
            .args(["compare", "-q", "-f", "raw", "-F", "qcow2"])
            .arg(&expected)
            .arg(&image)
            .output()
            .unwrap();
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    };
    verify([1, 4, 3]);
    let snapshot = |action, name| cli(&["snapshot", id, action, name, "--confirm"]);
    let mut changed = fresh.clone();
    changed[0] ^= 0xff;
    fs::write(&vars, &changed).unwrap();
    check(snapshot("restore", "Root"));
    verify([1, 2, 0]);
    assert_eq!(fs::read(&vars).unwrap(), fresh);
    check(snapshot("restore", "Child"));
    verify([1, 0, 3]);
    assert_eq!(fs::read(&vars).unwrap(), fresh);
    check(cli(&["snapshot", id, "rename", "Child", "--to", "Renamed"]));
    let renamed = saved.join("52656e616d6564.fd");
    assert!(!child_vars.exists());
    assert_eq!(fs::read(&renamed).unwrap(), fresh);

    // Simulate a crash after the staged folder was published but before inventory
    // commit, with one missing checkpoint store. Recovery must refuse until every
    // state is available; then the same normal command registers the whole tree.
    let original_library: Value = serde_json::from_slice(&fs::read(&library).unwrap()).unwrap();
    let mut empty = original_library.clone();
    empty["library"]["machines"] = serde_json::json!([]);
    fs::write(&library, serde_json::to_vec(&empty).unwrap()).unwrap();
    let pending = folder.join("clone.pending.json");
    fs::write(&pending, serde_json::to_vec(&imported["machine"]).unwrap()).unwrap();
    restrict(&pending);
    fs::rename(&renamed, saved.join("missing.fd")).unwrap();
    let refused = cli(&["disk", id, "--recover"]);
    assert!(!refused.status.success());
    assert!(
        String::from_utf8_lossy(&refused.stderr).contains("no saved UEFI variables"),
        "{}",
        String::from_utf8_lossy(&refused.stderr)
    );
    assert_eq!(fs::read(&library).unwrap(), serde_json::to_vec(&empty).unwrap());
    fs::rename(saved.join("missing.fd"), &renamed).unwrap();
    check(cli(&["disk", id, "--recover"]));
    assert!(!pending.exists());
    check(snapshot("restore", "Renamed"));
    verify([1, 0, 3]);
    check(snapshot("delete", "Root"));
    assert!(!root_vars.exists());
    assert!(fs::read(&renamed).is_ok());
    for (name, bytes) in files {
        assert_eq!(fs::read(dir.join(name)).unwrap(), bytes);
    }
    assert_eq!(fs::read_to_string(path).unwrap(), xml);
}

fn restrict(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(0o600)).unwrap();
}
