// One name for the hosts where BoxCraft keeps QCOW2 disks for QEMU: Linux x86-64, and beside the
// native disk format an Apple silicon Mac and Windows.
fn main() {
    println!("cargo::rustc-check-cfg=cfg(qcow_store)");
    let os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let arch = std::env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_default();
    if matches!((os.as_str(), arch.as_str()), ("linux", "x86_64") | ("macos", "aarch64") | ("windows", _)) {
        println!("cargo::rustc-cfg=qcow_store");
    }
}
