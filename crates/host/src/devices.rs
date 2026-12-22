//! Explicit one-session assignments. Never bind a PCI device or change permissions.
use serde::Serialize;
#[derive(Debug, Clone, Eq, PartialEq, Serialize)]
pub struct Device {
    pub id: String,
    pub label: String,
    pub gpu: bool,
    pub blocked: Option<String>,
    /// What the owner still has to do by hand, in order. BoxCraft never runs these.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub steps: Vec<String>,
}

#[derive(Default, Debug, Clone)]
pub struct Passthrough {
    pub usb: Option<String>,
    pub gpu: Option<String>,
}

impl Passthrough {
    pub fn is_empty(&self) -> bool {
        self.usb.is_none() && self.gpu.is_none()
    }
    pub(crate) fn validate(&self, inventory: &[Device]) -> Result<(), String> {
        for (id, gpu) in [(&self.usb, false), (&self.gpu, true)] {
            let Some(id) = id else { continue };
            let d = inventory
                .iter()
                .find(|d| d.gpu == gpu && d.id == *id)
                .ok_or("Device unavailable. Refresh the hardware list.")?;
            if let Some(reason) = &d.blocked {
                return Err(reason.clone());
            }
        }
        Ok(())
    }
}

#[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
pub fn devices() -> Vec<Device> {
    Vec::new()
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub fn devices() -> Vec<Device> {
    use std::fs;
    use std::path::Path;
    fn value(path: &Path, key: &str) -> String {
        fs::read_to_string(path.join(key)).unwrap_or_default().trim().to_owned()
    }
    let mut list = Vec::new();
    let usb = Path::new("/sys/bus/usb/devices");
    for item in fs::read_dir(usb).into_iter().flatten().flatten() {
        let path = item.path();
        let Ok(bus) = value(&path, "busnum").parse::<u16>() else { continue };
        let Ok(addr) = value(&path, "devnum").parse::<u16>() else { continue };
        let vid = value(&path, "idVendor");
        let pid = value(&path, "idProduct");
        if ![&vid, &pid].iter().all(|id| id.len() == 4 && id.bytes().all(|c| c.is_ascii_hexdigit()))
            || value(&path, "bDeviceClass") == "09"
        {
            continue;
        }
        let interfaces: Vec<_> = fs::read_dir(&path)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().contains(':'))
            .map(|e| value(&e.path(), "bInterfaceClass"))
            .collect();
        let expected = value(&path, "bNumInterfaces").parse::<usize>().ok();
        let blocked = if interfaces.is_empty()
            || Some(interfaces.len()) != expected
            || interfaces.iter().any(|c| c.len() != 2)
        {
            Some("Unable to verify USB interfaces".into())
        } else if interfaces.iter().any(|c| matches!(c.as_str(), "03" | "08" | "09")) {
            Some("Input, storage and hub interfaces are protected".into())
        } else if !Path::new(&format!("/dev/bus/usb/{bus:03}/{addr:03}")).exists() {
            Some(if boxcraft_model::tools::sandboxed() {
                "The Flatpak sandbox hides USB devices (/dev/bus/usb). Use BoxCraft outside Flatpak for USB passthrough"
                    .into()
            } else {
                "USB node unavailable".into()
            })
        } else {
            None
        };
        list.push(Device {
            id: format!("{bus}:{addr}:{vid}:{pid}"),
            label: value(&path, "product"),
            gpu: false,
            blocked,
            steps: Vec::new(),
        });
    }
    for gpu in gpu_readiness_at(Path::new("/")).gpus {
        let mut label = gpu.name.clone().unwrap_or_else(|| format!("GPU {} {}", gpu.vendor, gpu.device));
        // The whole group leaves the host with the GPU, so name the other functions before the choice.
        for other in gpu.group.iter().filter(|m| gpu.blocked.is_none() && m.address != gpu.address) {
            label += &format!(" + {}", other.address);
        }
        list.push(Device { id: gpu.address, label, gpu: true, blocked: gpu.blocked, steps: gpu.steps });
    }
    list.sort_by(|a, b| a.id.cmp(&b.id));
    list
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct GroupMember {
    pub address: String,
    pub class: String,
    pub name: Option<String>,
    pub driver: Option<String>,
    pub boot_display: bool,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Gpu {
    pub address: String,
    pub vendor: String,
    pub device: String,
    pub name: Option<String>,
    pub boot_display: bool,
    pub driver: Option<String>,
    pub iommu_group: Option<String>,
    /// Every device in the IOMMU group, this GPU included. Empty when the IOMMU is off.
    pub group: Vec<GroupMember>,
    /// None when the group can be passed to a guest as it is.
    pub blocked: Option<String>,
    /// Ordered instructions for the owner. BoxCraft never runs them.
    pub steps: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct GpuReadiness {
    /// False on hosts where BoxCraft has no GPU passthrough path. Nothing else is reported then.
    pub supported: bool,
    pub iommu_enabled: bool,
    /// IOMMU switches found on the kernel command line. Recent kernels enable the IOMMU without one.
    pub iommu_parameters: Vec<String>,
    /// "loaded", "available" (installed, not loaded) or "missing".
    pub vfio_pci: &'static str,
    pub gpus: Vec<Gpu>,
    /// Hyper-V GPU partitioning, reported on a Windows host only.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub partitioning: Option<crate::gpu_partition::GpuPartitioning>,
}

/// Read-only report of what GPU passthrough still needs on this host.
pub fn gpu_readiness() -> GpuReadiness {
    if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        gpu_readiness_at(std::path::Path::new("/"))
    } else if cfg!(target_os = "windows") {
        GpuReadiness { partitioning: Some(crate::gpu_partition::host_report()), ..Default::default() }
    } else {
        GpuReadiness::default()
    }
}

/// The functions QEMU must receive for one GPU, or why the group is refused.
#[cfg(qemu_host)]
pub(crate) fn gpu_functions(root: &std::path::Path, address: &str) -> Result<Vec<String>, String> {
    let gpu = gpu_readiness_at(root)
        .gpus
        .into_iter()
        .find(|g| g.address == address)
        .ok_or("Device unavailable. Refresh the hardware list.")?;
    match gpu.blocked {
        Some(reason) => Err(reason),
        None => Ok(gpu.group.into_iter().map(|m| m.address).collect()),
    }
}

/// `root` stands in for `/` so tests can supply a synthetic sysfs tree. Only reads.
fn gpu_readiness_at(root: &std::path::Path) -> GpuReadiness {
    use std::fs;
    use std::path::Path;
    const VFIO: &str = "vfio-pci";
    let value = |path: &Path, key: &str| fs::read_to_string(path.join(key)).unwrap_or_default().trim().to_owned();
    let link =
        |path: &Path, key: &str| Some(fs::read_link(path.join(key)).ok()?.file_name()?.to_string_lossy().into_owned());
    let names = ["usr/share/hwdata/pci.ids", "usr/share/misc/pci.ids"]
        .iter()
        .find_map(|p| fs::read_to_string(root.join(p)).ok())
        .unwrap_or_default();
    let name = |vendor: &str, device: &str| {
        let hex = |id: &str| id.trim_start_matches("0x").to_owned();
        let (vendor, device) = (hex(vendor), hex(device));
        if vendor.len() != 4 || device.len() != 4 {
            return None;
        }
        let mut lines = names.lines().skip_while(|l| !l.starts_with(&vendor));
        let maker = lines.next()?.get(4..)?.trim();
        let model = lines
            .take_while(|l| l.starts_with(['\t', '#']))
            .find_map(|l| l.strip_prefix('\t')?.strip_prefix(device.as_str()))?;
        Some(format!("{maker} {}", model.trim()))
    };
    let pci = root.join("sys/bus/pci/devices");
    let member = |address: String| {
        let path = pci.join(&address);
        let class = value(&path, "class");
        let boot_vga = value(&path, "boot_vga");
        // Only VGA-class devices carry boot_vga. One without a readable answer stays protected.
        let boot_display =
            boot_vga == "1" || value(&path, "boot_display") == "1" || (class.starts_with("0x0300") && boot_vga != "0");
        GroupMember {
            name: name(&value(&path, "vendor"), &value(&path, "device")),
            driver: link(&path, "driver"),
            address,
            class,
            boot_display,
        }
    };
    let entries = |dir: &Path| {
        let mut list: Vec<_> = fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        list.sort();
        list
    };
    let iommu_enabled = !entries(&root.join("sys/kernel/iommu_groups")).is_empty();
    // A Flatpak sandbox shows the PCI devices but neither their IOMMU groups nor /dev/vfio.
    let sandboxed = root.join(".flatpak-info").exists();
    let iommu_parameters = fs::read_to_string(root.join("proc/cmdline"))
        .unwrap_or_default()
        .split_whitespace()
        .filter(|p| ["intel_iommu=", "amd_iommu=", "iommu="].iter().any(|key| p.starts_with(key)))
        .map(str::to_owned)
        .collect();
    let release = value(&root.join("proc/sys/kernel"), "osrelease");
    let vfio_pci = if root.join("sys/bus/pci/drivers").join(VFIO).exists() {
        "loaded"
    } else if entries(&root.join("lib/modules").join(release).join("kernel/drivers/vfio/pci"))
        .iter()
        .any(|f| f.starts_with("vfio-pci.ko"))
    {
        "available"
    } else {
        "missing"
    };
    let slot = |address: &str| address.rsplit_once('.').map(|(slot, _)| slot.to_owned());
    let mut gpus = Vec::new();
    for address in entries(&pci) {
        let path = pci.join(&address);
        if !value(&path, "class").starts_with("0x03") {
            continue;
        }
        let iommu_group = link(&path, "iommu_group");
        let group: Vec<_> = entries(&path.join("iommu_group/devices")).into_iter().map(member).collect();
        let this = member(address.clone());
        let foreign: Vec<_> = group.iter().filter(|m| slot(&m.address) != slot(&address)).collect();
        let unbound: Vec<_> = group.iter().filter(|m| m.driver.as_deref() != Some(VFIO)).collect();
        let mut steps = Vec::new();
        let blocked = if sandboxed {
            steps.push(
                "GPU passthrough cannot work from the Flatpak: its sandbox hides the host's IOMMU groups and \
                 /dev/vfio, so BoxCraft cannot check or pass a card. Use BoxCraft outside Flatpak for it."
                    .to_owned(),
            );
            Some("Not available in the Flatpak sandbox".to_owned())
        } else if this.boot_display || group.iter().any(|m| m.boot_display) {
            steps.push(
                "The host shows its own screen on this adapter, or that could not be ruled out. Use a second GPU \
                 for guests. BoxCraft will not take the host display."
                    .to_owned(),
            );
            Some("Boot display, or not verified as spare".to_owned())
        } else if !iommu_enabled || !group.iter().any(|m| m.address == address) {
            steps.push(
                "Enable VT-d (Intel) or the AMD IOMMU in firmware setup. Remove intel_iommu=off, amd_iommu=off and \
                 iommu=off from the kernel command line, on Intel add intel_iommu=on if the kernel does not enable \
                 it by default, then reboot."
                    .to_owned(),
            );
            steps.push("Run this report again after the reboot to see the IOMMU group.".to_owned());
            Some("The IOMMU is off or gives this device no group".to_owned())
        } else if !foreign.is_empty() {
            let list: Vec<_> =
                foreign.iter().map(|m| format!("{} ({})", m.address, m.name.as_deref().unwrap_or(&m.class))).collect();
            steps.push(format!(
                "IOMMU group {} also holds {}. Move the card to a slot with its own group or use another GPU. \
                 BoxCraft does not split a group.",
                iommu_group.as_deref().unwrap_or("?"),
                list.join(", ")
            ));
            Some("Shares its IOMMU group with other devices".to_owned())
        } else if !unbound.is_empty() {
            match vfio_pci {
                "loaded" => {}
                "available" => steps.push("Load the driver: sudo modprobe vfio-pci".to_owned()),
                _ => steps.push("Install a kernel that provides the vfio-pci driver (CONFIG_VFIO_PCI).".to_owned()),
            }
            for m in &unbound {
                let (a, sys) = (&m.address, format!("/sys/bus/pci/devices/{}", m.address));
                let (using, unbind) = match &m.driver {
                    Some(d) => (
                        format!("Stop everything that uses {a} (host driver {d}), then give"),
                        format!(" && echo {a} | sudo tee {sys}/driver/unbind"),
                    ),
                    None => (format!("Give {a}"), String::new()),
                };
                steps.push(format!(
                    "{using} it to vfio-pci: sudo driverctl set-override {a} vfio-pci (kept across reboots). \
                     Without driverctl, until the next reboot: echo vfio-pci | sudo tee {sys}/driver_override{unbind} \
                     && echo {a} | sudo tee /sys/bus/pci/drivers_probe"
                ));
            }
            let list: Vec<_> = unbound
                .iter()
                .map(|m| format!("{} ({})", m.address, m.driver.as_deref().unwrap_or("no driver")))
                .collect();
            Some(format!("Not bound to vfio-pci: {}", list.join(", ")))
        } else if !iommu_group.as_ref().is_some_and(|g| root.join("dev/vfio").join(g).exists()) {
            steps.push(format!(
                "/dev/vfio/{} is missing although every function is on vfio-pci. Check that the vfio modules are \
                 loaded and read the kernel log.",
                iommu_group.as_deref().unwrap_or("?")
            ));
            Some("Missing VFIO device".to_owned())
        } else {
            None
        };
        gpus.push(Gpu {
            vendor: value(&path, "vendor"),
            device: value(&path, "device"),
            name: this.name,
            boot_display: this.boot_display,
            driver: this.driver,
            address,
            iommu_group,
            group,
            blocked,
            steps,
        });
    }
    GpuReadiness { supported: true, iommu_enabled, iommu_parameters, vfio_pci, gpus, partitioning: None }
}

#[test]
fn unknown_or_protected_devices_are_refused() {
    let usb = Passthrough { usb: Some("3:7:aaaa:0001".into()), gpu: None };
    assert!(usb.validate(&[]).is_err());
    let item = Device {
        id: usb.usb.clone().unwrap(),
        label: "keyboard".into(),
        gpu: false,
        blocked: Some("protected".into()),
        steps: Vec::new(),
    };
    assert!(usb.validate(&[item]).is_err());
}

#[cfg(all(test, target_os = "linux", target_arch = "x86_64"))]
mod sysfs_tests {
    use super::*;
    use std::fs;
    use std::os::unix::fs::symlink;
    use std::path::Path;

    const GPU: &str = "0000:01:00.0";
    const AUDIO: &str = "0000:01:00.1";

    /// One PCI function in a synthetic tree. `group` None leaves the IOMMU off for it.
    fn function(
        root: &Path,
        address: &str,
        class: &str,
        boot_vga: Option<&str>,
        driver: Option<&str>,
        group: Option<&str>,
    ) {
        let dir = root.join("sys/bus/pci/devices").join(address);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("class"), format!("{class}\n")).unwrap();
        fs::write(dir.join("vendor"), "0x10de\n").unwrap();
        fs::write(dir.join("device"), "0x25b9\n").unwrap();
        if let Some(boot) = boot_vga {
            fs::write(dir.join("boot_vga"), boot).unwrap();
        }
        if let Some(driver) = driver {
            let target = root.join("sys/bus/pci/drivers").join(driver);
            fs::create_dir_all(&target).unwrap();
            symlink(target, dir.join("driver")).unwrap();
        }
        if let Some(group) = group {
            let target = root.join("sys/kernel/iommu_groups").join(group);
            fs::create_dir_all(target.join("devices").join(address)).unwrap();
            symlink(target, dir.join("iommu_group")).unwrap();
            fs::create_dir_all(root.join("dev/vfio")).unwrap();
            fs::write(root.join("dev/vfio").join(group), "").unwrap();
        }
    }

    fn only(root: &Path) -> Gpu {
        let mut gpus = gpu_readiness_at(root).gpus;
        assert_eq!(gpus.len(), 1);
        gpus.remove(0)
    }

    #[test]
    fn iommu_off_asks_for_the_kernel_parameter_first() {
        let root = tempfile::tempdir().unwrap();
        function(root.path(), GPU, "0x030000", Some("0"), Some("nvidia"), None);
        fs::create_dir_all(root.path().join("proc")).unwrap();
        fs::write(root.path().join("proc/cmdline"), "quiet intel_iommu=off rw\n").unwrap();
        let report = gpu_readiness_at(root.path());
        assert!(!report.iommu_enabled);
        assert_eq!(report.iommu_parameters, ["intel_iommu=off"]);
        assert_eq!(report.vfio_pci, "missing");
        let gpu = &report.gpus[0];
        assert!(gpu.group.is_empty() && gpu.steps[0].contains("intel_iommu=on"));
        assert!(gpu_functions(root.path(), GPU).is_err());
    }

    #[test]
    fn host_driver_gets_bind_commands_and_stays_refused() {
        let root = tempfile::tempdir().unwrap();
        function(root.path(), GPU, "0x030200", None, Some("nvidia"), Some("17"));
        function(root.path(), AUDIO, "0x040300", None, None, Some("17"));
        let modules = root.path().join("lib/modules/1.2.3/kernel/drivers/vfio/pci");
        fs::create_dir_all(&modules).unwrap();
        fs::write(modules.join("vfio-pci.ko.zst"), "").unwrap();
        fs::create_dir_all(root.path().join("proc/sys/kernel")).unwrap();
        fs::write(root.path().join("proc/sys/kernel/osrelease"), "1.2.3\n").unwrap();
        fs::create_dir_all(root.path().join("usr/share/hwdata")).unwrap();
        fs::write(
            root.path().join("usr/share/hwdata/pci.ids"),
            "# comment\n10dd  Other\n\t25b9  Wrong\n10de  Maker\n\t0001  Old\n\t\t10de 25b9  Sub\n\t25b9  Card\n10df  Next\n",
        )
        .unwrap();
        let report = gpu_readiness_at(root.path());
        assert!(report.iommu_enabled);
        assert_eq!(report.vfio_pci, "available");
        let gpu = &report.gpus[0];
        assert_eq!(gpu.name.as_deref(), Some("Maker Card"));
        assert!(!gpu.boot_display, "a 3D controller has no boot_vga and is not the boot display");
        assert_eq!(gpu.driver.as_deref(), Some("nvidia"));
        assert_eq!(
            gpu.blocked.as_deref(),
            Some("Not bound to vfio-pci: 0000:01:00.0 (nvidia), 0000:01:00.1 (no driver)")
        );
        assert_eq!(gpu.steps.len(), 3);
        assert!(gpu.steps[0].contains("modprobe vfio-pci"));
        assert!(gpu.steps[1].contains("driverctl set-override 0000:01:00.0 vfio-pci"));
        assert!(gpu.steps[1].contains("0000:01:00.0/driver/unbind"));
        assert!(gpu.steps[2].contains("0000:01:00.1") && !gpu.steps[2].contains("unbind"));
        assert!(gpu_functions(root.path(), GPU).is_err());
    }

    #[test]
    fn a_flatpak_sandbox_is_named_as_the_reason() {
        let root = tempfile::tempdir().unwrap();
        function(root.path(), GPU, "0x030000", Some("0"), Some("vfio-pci"), Some("17"));
        fs::write(root.path().join(".flatpak-info"), "").unwrap();
        let gpu = only(root.path());
        assert_eq!(gpu.blocked.as_deref(), Some("Not available in the Flatpak sandbox"));
        assert!(gpu.steps[0].contains("outside Flatpak"), "{:?}", gpu.steps);
        assert!(gpu_functions(root.path(), GPU).is_err());
    }

    #[test]
    fn gpu_and_audio_on_vfio_pass_together() {
        let root = tempfile::tempdir().unwrap();
        function(root.path(), GPU, "0x030000", Some("0"), Some("vfio-pci"), Some("17"));
        function(root.path(), AUDIO, "0x040300", None, Some("vfio-pci"), Some("17"));
        let gpu = only(root.path());
        assert_eq!((gpu.blocked, gpu.steps.len(), gpu.group.len()), (None, 0, 2));
        assert_eq!(gpu_functions(root.path(), GPU).unwrap(), [GPU, AUDIO]);
        assert!(gpu_functions(root.path(), AUDIO).is_err(), "only a display function can be chosen");

        // One function still on a host driver refuses the whole group.
        let audio = root.path().join("sys/bus/pci/devices").join(AUDIO).join("driver");
        fs::remove_file(&audio).unwrap();
        symlink(root.path().join("sys/bus/pci/drivers/snd_hda_intel"), &audio).unwrap();
        assert!(gpu_functions(root.path(), GPU).unwrap_err().contains("0000:01:00.1 (snd_hda_intel)"));

        // All bound, but no group node to hand to QEMU.
        fs::remove_file(&audio).unwrap();
        symlink(root.path().join("sys/bus/pci/drivers/vfio-pci"), &audio).unwrap();
        fs::remove_file(root.path().join("dev/vfio/17")).unwrap();
        assert_eq!(gpu_functions(root.path(), GPU).unwrap_err(), "Missing VFIO device");
    }

    #[test]
    fn unrelated_device_in_the_group_is_refused_even_on_vfio() {
        let root = tempfile::tempdir().unwrap();
        function(root.path(), GPU, "0x030000", Some("0"), Some("vfio-pci"), Some("17"));
        function(root.path(), "0000:01:01.0", "0x0c0330", None, Some("vfio-pci"), Some("17"));
        let gpu = only(root.path());
        assert_eq!(gpu.blocked.as_deref(), Some("Shares its IOMMU group with other devices"));
        assert!(gpu.steps[0].contains("0000:01:01.0") && gpu.steps.len() == 1);
        assert!(gpu_functions(root.path(), GPU).is_err());
    }

    #[test]
    fn boot_display_is_refused_even_when_isolated_on_vfio() {
        let root = tempfile::tempdir().unwrap();
        function(root.path(), GPU, "0x030000", Some("1"), Some("vfio-pci"), Some("17"));
        // A VGA adapter whose boot_vga cannot be read is not assumed spare.
        function(root.path(), "0000:02:00.0", "0x030000", None, Some("vfio-pci"), Some("18"));
        for gpu in gpu_readiness_at(root.path()).gpus {
            assert!(gpu.boot_display && gpu.steps.len() == 1);
            assert!(gpu_functions(root.path(), &gpu.address).unwrap_err().starts_with("Boot display"));
        }
    }

    #[test]
    fn qemu_receives_every_function_of_the_group() {
        let root = tempfile::tempdir().unwrap();
        function(root.path(), GPU, "0x030000", Some("0"), Some("vfio-pci"), Some("17"));
        function(root.path(), AUDIO, "0x040300", None, Some("vfio-pci"), Some("17"));
        let mut cmd = std::process::Command::new("qemu");
        let devices = Passthrough { usb: None, gpu: Some(GPU.into()) };
        crate::live::add_devices_at(root.path(), &mut cmd, &devices).unwrap();
        let args: Vec<_> = cmd.get_args().map(|a| a.to_string_lossy().into_owned()).collect();
        assert_eq!(args, ["-device", "vfio-pci,host=0000:01:00.0", "-device", "vfio-pci,host=0000:01:00.1"]);
    }
}
