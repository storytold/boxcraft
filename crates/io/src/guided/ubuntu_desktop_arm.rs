//! Ubuntu Desktop 24.04.5 LTS for Arm64. Answers are shared with `ubuntu.rs`. As on the server
//! image of this release, the installed guest's sources name the ports archive.
//!
//! This recipe is online. The disc's installed layers carry no kernel: only its live layer has one,
//! and its package pool has none, so an offline install stops at "Unable to locate package
//! linux-generic-hwe-24.04". With NAT the installer takes that package from the ports archive.
use super::{Agent, Recipe, ubuntu};

const SERVER: &str = "ports.ubuntu.com";

pub static RECIPE: Recipe = Recipe {
    online: Some(SERVER),
    agent: Agent::FirstBoot(SERVER),
    ..ubuntu::desktop_arm(
        "24.04.5 arm64",
        "ubuntu-arm",
        "2be09ca883921bff6d8e6b0bfbafd13e32436553b7086f33bce3a4c5bad8bd14",
    )
};
