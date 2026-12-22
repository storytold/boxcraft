// One name for the hosts where BoxCraft runs QEMU headless and draws it in its own console, and on a
// Mac the virtualization helper, so a plain `cargo build` gives a copy that can start a guest.
use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    println!("cargo::rustc-check-cfg=cfg(qemu_host)");
    let os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let arch = std::env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_default();
    // Linux x86-64 uses KVM and Windows x64 the Windows Hypervisor Platform. An Apple silicon Mac runs
    // x86 guests under software emulation only.
    if matches!((os.as_str(), arch.as_str()), ("linux", "x86_64") | ("macos", "aarch64") | ("windows", "x86_64")) {
        println!("cargo::rustc-cfg=qemu_host");
    }
    if os == "macos" && cfg!(target_os = "macos") {
        let native = Path::new(env!("CARGO_MANIFEST_DIR")).join("native");
        let (source, entitlements) = (native.join("main.swift"), native.join("apple.entitlements"));
        println!("cargo::rerun-if-changed={}", source.display());
        println!("cargo::rerun-if-changed={}", entitlements.display());
        println!("cargo::rerun-if-env-changed=BOXCRAFT_SKIP_APPLE_HELPER");
        if std::env::var_os("BOXCRAFT_SKIP_APPLE_HELPER").is_some() {
            return;
        }
        // The app still builds without the helper and says at run time that it is missing.
        if let Err(error) = apple_helper(&source, &entitlements, &arch) {
            println!(
                "cargo::warning=The Apple virtualization helper was not built, so this copy cannot start a guest: {error}"
            );
        }
    }
}

/// Compile `boxcraft-vz`, sign it locally with the virtualization entitlement and put it where the
/// adapter looks: beside the executables. A test binary finds it there too, from its own folder.
fn apple_helper(source: &Path, entitlements: &Path, arch: &str) -> Result<(), String> {
    let out = PathBuf::from(std::env::var_os("OUT_DIR").ok_or("OUT_DIR is not set")?);
    // OUT_DIR is <target>/<profile>/build/<package>-<hash>/out, or with a newer Cargo
    // <target>/<profile>/build/<package>/<hash>/out, so the profile folder is the one holding `build`.
    let profile = out
        .ancestors()
        .skip(1)
        .find(|folder| folder.file_name().is_some_and(|name| name == "build"))
        .and_then(Path::parent)
        .ok_or("the target folder has an unexpected layout")?;
    let built = out.join("boxcraft-vz");
    let swift_arch = if arch == "aarch64" { "arm64" } else { arch };
    let optimize = if std::env::var("PROFILE").is_ok_and(|profile| profile == "release") { "-O" } else { "-Onone" };
    // Keep the deployment target in sync with scripts/build-apple.sh and packaging/macos/package.sh.
    let mut swiftc = Command::new("xcrun");
    swiftc.args(["swiftc", "-swift-version", "5", optimize, "-target"]);
    swiftc.arg(format!("{swift_arch}-apple-macos13.0"));
    swiftc.args(["-framework", "Virtualization", "-framework", "AppKit"]).arg(source).arg("-o").arg(&built);
    run(swiftc, "xcrun swiftc (install the Xcode command line tools)")?;
    let mut sign = Command::new("codesign");
    sign.args(["--force", "--sign", "-", "--entitlements"]).arg(entitlements).arg(&built);
    run(sign, "codesign")?;
    // Copy to a private name and rename, so a helper that is running is never half written.
    let (staged, dest) = (profile.join(".boxcraft-vz.new"), profile.join("boxcraft-vz"));
    std::fs::copy(&built, &staged)
        .and_then(|_| std::fs::rename(&staged, &dest))
        .map_err(|e| format!("{}: {e}", dest.display()))?;
    Ok(())
}

fn run(mut command: Command, name: &str) -> Result<(), String> {
    let output = command.output().map_err(|e| format!("{name}: {e}"))?;
    if output.status.success() {
        return Ok(());
    }
    let detail = String::from_utf8_lossy(&output.stderr);
    Err(format!("{name}: {}", detail.lines().find(|line| !line.trim().is_empty()).unwrap_or("failed")))
}
