//! openSUSE Leap 16.1 offline installer: an Agama profile on a separate OEMDRV disc.
use super::{Agent, Recipe, Stage, Staged, seed_iso};
use boxcraft_model::Architecture;
use zeroize::Zeroizing;

pub static RECIPE: Recipe = Recipe {
    os: "openSUSE Leap",
    release: "16.1 x86-64 offline installer",
    image: "leap-161-offline",
    sha256: "91970c13c3e1dd825c6d6166a97e4576e66eae0731465db08b6910b2e4d33da1",
    arch: Architecture::X86_64,
    cpus: 2,
    memory_mib: 4096,
    disk_gib: 20,
    kernel: "/boot/x86_64/loader/linux",
    initrd: "/boot/x86_64/loader/initrd",
    append: "inst.finish=poweroff console=tty0 ---",
    online: None,
    agent: Agent::Setup,
    stage,
};

// Runs in the installed system at the end of setup. The installer saw no NIC,
// so nothing was copied for the network: give any later Ethernet adapter DHCP.
const POST: &str = "#!/bin/sh
umask 077
cat >/etc/NetworkManager/system-connections/boxcraft.nmconnection <<'NM'
[connection]
id=boxcraft
type=ethernet
[ipv4]
method=auto
NM
echo BOXCRAFT_INSTALLED >/dev/ttyS0
";

// The offline disc carries the package repository, so the default product
// selection and the guest agent install with no network. Questions take their
// default answer. The agent's udev rule starts it whenever its port appears.
pub(super) fn profile(user: &str, hostname: &str, hash: &str) -> String {
    serde_json::json!({
        "product": {"id": "openSUSE_Leap"},
        "hostname": {"static": hostname},
        "user": {"fullName": user, "userName": user, "password": hash, "hashedPassword": true},
        "storage": {"drives": [{"search": "/dev/sda", "partitions": [{"generate": "default"}]}]},
        "software": {"packages": ["qemu-guest-agent"]},
        "questions": {"policy": "auto"},
        "scripts": {"post": [{"name": "boxcraft.sh", "chroot": true, "content": POST}]},
    })
    .to_string()
}

pub(super) fn stage(stage: &Stage) -> Result<Staged, String> {
    let account = stage.account;
    let answers = Zeroizing::new(profile(account.user, account.hostname, stage.hash));
    // Agama looks for autoinst.json on a volume labelled OEMDRV before asking anything.
    let seed = seed_iso(stage.dir, "OEMDRV", &[("autoinst.json", answers.as_bytes())])?;
    Ok(Staged { seed: Some(seed), ..Default::default() })
}

#[cfg(test)]
#[test]
fn profile_installs_offline_onto_the_whole_disk_and_reports_completion() {
    let text = profile("tester", "boxcraft-test", "$6$salt$hash");
    let json: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(json["user"]["userName"], "tester");
    assert_eq!(json["hostname"]["static"], "boxcraft-test");
    assert_eq!((&json["user"]["password"], &json["user"]["hashedPassword"]), (&"$6$salt$hash".into(), &true.into()));
    assert_eq!(json["storage"]["drives"].as_array().unwrap().len(), 1);
    assert_eq!(json["storage"]["drives"][0]["search"], "/dev/sda");
    // No extra repository, registration or network section: the disc is the only source.
    assert!(json.get("network").is_none() && json["software"].get("extraRepositories").is_none());
    // Packages are added to the default selection, which stays as the product defines it.
    assert!(json["software"].get("patterns").is_none());
    assert!(json["software"]["packages"].as_array().unwrap().contains(&"qemu-guest-agent".into()));
    let post = json["scripts"]["post"][0]["content"].as_str().unwrap();
    assert!(post.trim_end().ends_with("echo BOXCRAFT_INSTALLED >/dev/ttyS0"));
    assert!(RECIPE.append.contains("inst.finish=poweroff"));
}
