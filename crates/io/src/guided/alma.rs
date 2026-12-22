//! AlmaLinux 10.3 minimal: Anaconda kickstart, the minimal environment from the disc.
use super::{Agent, Recipe, Stage, Staged, kickstart};
use boxcraft_model::Architecture;

pub static RECIPE: Recipe = Recipe {
    os: "AlmaLinux",
    release: "10.3 amd64 minimal",
    image: "alma-minimal",
    sha256: "3fa350594c8b3d8200b5bb4c7bda23a8e05607ea482a06f9cc862f6f477c4965",
    arch: Architecture::X86_64,
    cpus: 1,
    memory_mib: 2048,
    disk_gib: 8,
    kernel: kickstart::KERNEL,
    initrd: kickstart::INITRD,
    append: kickstart::APPEND,
    online: None,
    agent: Agent::FirstBoot("the AlmaLinux mirrors"),
    stage,
};

fn stage(stage: &Stage) -> Result<Staged, String> {
    kickstart::stage(stage, "@^minimal-environment", RECIPE.agent)
}
