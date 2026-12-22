//! Fedora Server 45 DVD: Anaconda kickstart, the Fedora Server environment from the disc.
use super::{Agent, Recipe, Stage, Staged, kickstart};
use boxcraft_model::Architecture;

pub static RECIPE: Recipe = Recipe {
    os: "Fedora Server",
    release: "45 amd64 DVD",
    image: "fedora-server",
    sha256: "fcc0f623708ddbd7656df152510ba018bad618bfc99879e73809255fb11a48ff",
    arch: Architecture::X86_64,
    cpus: 1,
    memory_mib: 2048,
    disk_gib: 8,
    kernel: kickstart::KERNEL,
    initrd: kickstart::INITRD,
    append: kickstart::APPEND,
    online: None,
    agent: Agent::Setup,
    stage,
};

fn stage(stage: &Stage) -> Result<Staged, String> {
    kickstart::stage(stage, "@^server-product-environment", RECIPE.agent)
}
