//! Ubuntu Server 26.04.1 LTS for Arm64. Answers are shared with `ubuntu.rs`.
pub static RECIPE: super::Recipe = super::ubuntu::server_arm(
    "26.04.1 arm64",
    "ubuntu-server-2604-arm",
    "af78753c94b924c85c4964c670692a853f7c80299a4064e317edad95462e3168",
);
