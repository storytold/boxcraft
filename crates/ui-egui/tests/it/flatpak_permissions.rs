//! The release and source Flatpaks ask for the same permissions, and neither escapes the sandbox.
fn finish_args(manifest: &str) -> Vec<&str> {
    manifest
        .split("finish-args:")
        .nth(1)
        .unwrap_or_default()
        .lines()
        .take_while(|line| line.is_empty() || line.starts_with(' ') || line.starts_with('#'))
        .filter_map(|line| line.trim().strip_prefix("- "))
        .map(|arg| arg.trim_matches(['\'', '"']))
        .collect()
}

#[test]
fn flatpak_permissions_agree_and_stay_in_the_sandbox() {
    let manifests = [
        include_str!("../../../../packaging/linux/flatpak/ai.storyteller.boxcraft.bundle.yml"),
        include_str!("../../../../packaging/linux/flatpak/ai.storyteller.boxcraft.yml"),
    ];
    let args = manifests.map(finish_args);
    assert_eq!(args[0], args[1], "source and release permissions must agree");
    for required in ["--share=network", "--device=kvm", "--socket=pulseaudio"] {
        assert!(args[0].contains(&required), "missing permission: {required}");
    }
    // No host commands (flatpak-spawn --host) and no broad host files without a decision recorded in the manifests.
    for arg in &args[0] {
        assert!(
            *arg != "--talk-name=org.freedesktop.Flatpak"
                && !arg.starts_with("--filesystem=host")
                && !arg.starts_with("--filesystem=home"),
            "sandbox escape: {arg}"
        );
    }
}
