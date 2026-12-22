//! openSUSE Leap 16.0 offline installer: the same Agama profile as Leap 16.1 on the older disc.
use super::{Agent, Recipe, leap};
use boxcraft_model::Architecture;

pub static RECIPE: Recipe = Recipe {
    os: "openSUSE Leap",
    release: "16.0 x86-64 offline installer",
    image: "leap-160-offline",
    sha256: "3c0ace903c0a78b13a09d5649ffc4409370f6d8dab2a79fea310b20ac20a2ac2",
    arch: Architecture::X86_64,
    cpus: 2,
    memory_mib: 2048,
    disk_gib: 20,
    kernel: "/boot/x86_64/loader/linux",
    initrd: "/boot/x86_64/loader/initrd",
    append: "inst.finish=poweroff console=tty0 ---",
    online: None,
    agent: Agent::Setup,
    stage: leap::stage,
};
