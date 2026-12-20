// One name for the hosts where BoxCraft runs QEMU headless and draws it in its own console.
fn main() {
    println!("cargo::rustc-check-cfg=cfg(qemu_host)");
    let os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let arch = std::env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_default();
    // Linux x86-64 uses KVM and Windows x64 the Windows Hypervisor Platform. An Apple silicon Mac runs
    // x86 guests under software emulation only.
    if matches!((os.as_str(), arch.as_str()), ("linux", "x86_64") | ("macos", "aarch64") | ("windows", "x86_64")) {
        println!("cargo::rustc-cfg=qemu_host");
    }
}
