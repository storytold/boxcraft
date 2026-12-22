//! Rocky Linux 10.3 minimal: Anaconda kickstart, the minimal environment from the disc.
use super::{Agent, Recipe, Stage, Staged, kickstart};
use boxcraft_model::Architecture;

pub static RECIPE: Recipe = Recipe {
    os: "Rocky Linux",
    release: "10.3 amd64 minimal",
    image: "rocky-minimal",
    sha256: "878a3f92281d3eb91ca9d1a195794d47b5bce4e02a85f351c606709e98481cc4",
    arch: Architecture::X86_64,
    cpus: 1,
    memory_mib: 2048,
    disk_gib: 8,
    kernel: kickstart::KERNEL,
    initrd: kickstart::INITRD,
    append: kickstart::APPEND,
    online: None,
    agent: Agent::FirstBoot("the Rocky Linux mirrors"),
    stage,
};

fn stage(stage: &Stage) -> Result<Staged, String> {
    kickstart::stage(stage, "@^minimal-environment", RECIPE.agent)
}
