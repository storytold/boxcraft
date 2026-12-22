//! Fedora Server 45 aarch64 DVD: the kickstart of `fedora.rs` on the Arm board's VirtIO disk, with UEFI.
use super::{Agent, Recipe, Stage, Staged, kickstart};
use boxcraft_model::Architecture;

pub static RECIPE: Recipe = Recipe {
    os: "Fedora Server",
    release: "45 aarch64 DVD",
    image: "fedora-server-arm",
    sha256: "e7ed8f24921a3dd3a7ec9fbff9d3316bef0d568d29468e5a7c5e275a1de9a589",
    arch: Architecture::Aarch64,
    cpus: 1,
    memory_mib: 2048,
    disk_gib: 8,
    kernel: kickstart::KERNEL,
    initrd: kickstart::INITRD,
    append: kickstart::APPEND_ARM,
    online: None,
    agent: Agent::Setup,
    stage,
};

fn stage(stage: &Stage) -> Result<Staged, String> {
    kickstart::stage(stage, "@^server-product-environment", RECIPE.agent)
}
