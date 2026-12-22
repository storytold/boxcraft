//! Ubuntu Server 24.04.5 LTS for Arm64. Answers are shared with `ubuntu.rs`. The installed guest's
//! sources name the ports archive, which carries the Arm64 packages of this release.
use super::{Agent, Recipe, ubuntu};

pub static RECIPE: Recipe = Recipe {
    agent: Agent::FirstBoot("ports.ubuntu.com"),
    ..ubuntu::server_arm(
        "24.04.5 arm64",
        "ubuntu-server-arm",
        "f12484464c7d4d73e2167e0a7dbda1e669f8fae9bcf778dc0944937034b320cb",
    )
};
