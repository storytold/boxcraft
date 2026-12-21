// One name for the hosts where QEMU runs guests headless and keeps QCOW2 disks, as in boxcraft-host.
fn main() {
    println!("cargo::rustc-check-cfg=cfg(qemu_host)");
    let os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let arch = std::env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_default();
    if matches!((os.as_str(), arch.as_str()), ("linux", "x86_64") | ("macos", "aarch64") | ("windows", "x86_64")) {
        println!("cargo::rustc-cfg=qemu_host");
    }
}
