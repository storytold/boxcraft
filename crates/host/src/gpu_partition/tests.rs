use super::*;
use std::cell::RefCell;

const VM: &str = "0A1B2C3D-0000-4000-8000-123456789ABC";
const GPU: &str =
    r"\\?\PCI#VEN_8086&DEV_191D&SUBSYS_86941043&REV_06#3&11583659&0&10#{064092b3-625e-43bf-9eb5-dc845897dd59}\GPUPARAV";
const STORE: &str = r"C:\WINDOWS\System32\DriverStore\FileRepository\iigd_dch.inf_amd64_0123abcd";

/// A recorded call: the object path, the method and its arguments.
type Call = (String, String, Vec<(String, Value)>);

/// Hyper-V as a table: each query answers by the class it names, each call by its method.
#[derive(Default)]
struct Fake {
    objects: Vec<Object>,
    returns: BTreeMap<&'static str, u64>,
    jobs: RefCell<Vec<u64>>,
    calls: RefCell<Vec<Call>>,
}

fn object(class: &str, path: &str, props: &[(&str, Value)]) -> Object {
    Object {
        path: path.into(),
        class: class.into(),
        props: props.iter().map(|(name, value)| ((*name).to_owned(), value.clone())).collect(),
    }
}

impl Cim for Fake {
    fn query(&self, wql: &str) -> Result<Vec<Object>, String> {
        let wanted = if let Some(rest) = wql.split("ResultClass = ").nth(1) {
            rest.trim()
        } else {
            wql.split(" FROM ").nth(1).and_then(|rest| rest.split_whitespace().next()).unwrap_or_default()
        };
        // An instance filter in the fake: the VM GUID must appear in the instance when the query names one.
        let vm = wql.contains(VM);
        Ok(self
            .objects
            .iter()
            .filter(|o| o.class == wanted)
            .filter(|o| !vm || o.props.values().any(|v| v.text().is_some_and(|t| t.contains(VM))))
            .cloned()
            .collect())
    }
    fn get(&self, path: &str) -> Result<Object, String> {
        if path.starts_with("job") {
            let state = self.jobs.borrow_mut().pop().unwrap_or(7);
            let mut job = object("Msvm_ConcreteJob", path, &[("JobState", Value::U16(state as u16))]);
            if state == 10 {
                job.props.insert("ErrorDescription".into(), Value::Text("The guest refused the file.".into()));
            }
            return Ok(job);
        }
        self.objects.iter().find(|o| o.path == path).cloned().ok_or(format!("no {path}"))
    }
    fn call(&self, path: &str, method: &str, args: &[(&str, Value)]) -> Result<BTreeMap<String, Value>, String> {
        let args = args.iter().map(|(name, value)| ((*name).to_owned(), value.clone())).collect();
        self.calls.borrow_mut().push((path.into(), method.into(), args));
        let code = self.returns.get(method).copied().unwrap_or(0);
        let mut out = BTreeMap::from([("ReturnValue".to_owned(), Value::U32(code as u32))]);
        if code == 4096 {
            out.insert("Job".into(), Value::Text(format!("job-{method}")));
        }
        Ok(out)
    }
}

fn gpu() -> Object {
    let props = [
        ("Name", Value::Text(GPU.into())),
        ("PartitionCount", Value::U16(32)),
        ("ValidPartitionCounts", Value::List(vec![Value::U16(32)])),
        ("TotalVRAM", Value::U64(1_000_000_000)),
        ("AvailableVRAM", Value::U64(1_000_000_000)),
    ];
    let mut gpu = object("Msvm_PartitionableGpu", "gpu-0", &props);
    for (name, [min, max, optimal]) in RESOURCES.iter().zip([[80, 100, 100], [0, 0, 0], [10, 20, 30], [5, 4, 4]]) {
        for (kind, value) in [("Min", min), ("Max", max), ("Optimal", optimal)] {
            gpu.props.insert(format!("{kind}Partition{name}"), Value::U64(value));
        }
    }
    gpu
}

fn hyper_v() -> Fake {
    let settings = object(
        "Msvm_VirtualSystemSettingData",
        "vssd",
        &[
            ("InstanceID", Value::Text(format!("Microsoft:{VM}"))),
            ("VirtualSystemIdentifier", Value::Text(VM.into())),
            ("CreationTime", Value::Text("20261222101500.000000-000".into())),
            ("Notes", Value::List(vec![])),
            ("GuestControlledCacheTypes", Value::Bool(false)),
        ],
    );
    let memory = object(
        "Msvm_MemorySettingData",
        "memory",
        &[
            ("InstanceID", Value::Text(format!(r"Microsoft:{VM}\4764334d"))),
            ("DynamicMemoryEnabled", Value::Bool(true)),
        ],
    );
    let channel = object(
        "Msvm_GuestServiceInterfaceComponentSettingData",
        "gsi",
        &[("InstanceID", Value::Text(format!(r"Microsoft:{VM}\6C09BB55"))), ("EnabledState", Value::U16(3))],
    );
    let default = object(
        "Msvm_GpuPartitionSettingData",
        "default-gpu",
        &[
            ("InstanceID", Value::Text(r"Microsoft:Definition\GPU\Default".into())),
            ("ResourceSubType", Value::Text("Microsoft:Hyper-V:GPU Partition".into())),
        ],
    );
    let link = |role: u16, part: &str| {
        object(
            "Msvm_SettingsDefineCapabilities",
            "link",
            &[("ValueRole", Value::U16(role)), ("PartComponent", Value::Text(part.into()))],
        )
    };
    Fake {
        objects: vec![
            gpu(),
            settings,
            memory,
            channel,
            default,
            object("Msvm_VirtualSystemManagementService", "service", &[]),
            object("Msvm_ResourcePool", "pool", &[]),
            object("Msvm_AllocationCapabilities", "caps", &[]),
            link(3, "max-gpu"),
            link(0, "default-gpu"),
            object(
                "Msvm_StorageAllocationSettingData",
                "disk",
                &[
                    ("InstanceID", Value::Text(format!(r"Microsoft:{VM}\83F8638B\0\0\L"))),
                    ("HostResource", Value::List(vec![Value::Text(r"D:\VMs\.machines\abc\disk.vhdx".into())])),
                ],
            ),
            object("Msvm_ComputerSystem", "vm", &[("Name", Value::Text(VM.into())), ("EnabledState", Value::U16(2))]),
            object("Msvm_GuestFileService", "copier", &[("SystemName", Value::Text(VM.into()))]),
        ],
        ..Default::default()
    }
}

fn adapters() -> Fake {
    Fake {
        objects: vec![object(
            "Win32_VideoController",
            "adapter",
            &[
                ("Name", Value::Text("Intel(R) HD Graphics P530".into())),
                ("PNPDeviceID", Value::Text(r"PCI\VEN_8086&DEV_191D&SUBSYS_86941043&REV_06\3&11583659&0&10".into())),
                ("DriverVersion", Value::Text("31.0.101.2135".into())),
                ("InstalledDisplayDrivers", Value::Text(format!(r"{STORE}\igdumdim64.dll,{STORE}\igd10iumd64.dll"))),
            ],
        )],
        ..Default::default()
    }
}

#[test]
fn the_report_matches_each_gpu_to_its_windows_adapter_and_driver_folder() {
    let (v2, cimv2) = (hyper_v(), adapters());
    let report = report(Ok(&v2), Some(&cimv2));
    assert!(report.available && report.blocked.is_none());
    let gpu = &report.gpus[0];
    assert_eq!(gpu.name.as_deref(), Some("Intel(R) HD Graphics P530"));
    assert_eq!(gpu.driver_folder.as_deref(), Some(STORE));
    assert_eq!(gpu.valid_partition_counts, [32]);
    // Without Hyper-V, or with no GPU, the report says why and still lists the manual steps.
    let off = super::report(Err("Hyper-V is not available".into()), None);
    assert!(!off.available && off.blocked.as_deref() == Some("Hyper-V is not available") && !off.steps.is_empty());
    let none = super::report(Ok(&Fake::default()), None);
    assert!(none.available && none.blocked.is_some() && none.gpus.is_empty());
}

#[test]
fn the_driver_folder_is_the_driver_stores_own_child() {
    assert_eq!(driver_folder(&format!(r"{STORE}\igdumdim64.dll")).as_deref(), Some(STORE));
    assert_eq!(driver_folder(&format!(r" {STORE}\x64\a.dll ,b.dll")).as_deref(), Some(STORE));
    // A system DLL first, then the store: the store's folder is still found.
    assert_eq!(driver_folder(&format!(r"C:\Windows\System32\a.dll,{STORE}\b.dll")).as_deref(), Some(STORE));
    for odd in ["", "igdumdim64.dll", r"C:\x\FileRepository\a.dll", r"C:\x\FileRepository\..\a.dll"] {
        assert_eq!(driver_folder(odd), None, "{odd}");
    }
}

#[test]
fn a_device_interface_path_gives_the_plug_and_play_id() {
    assert_eq!(pnp_id(GPU).as_deref(), Some(r"PCI\VEN_8086&DEV_191D&SUBSYS_86941043&REV_06\3&11583659&0&10"));
    assert_eq!(pnp_id("no device here"), None);
    assert_eq!(pnp_id(r"\\?\#{guid}"), None);
}

#[test]
fn only_uefi_windows_10_and_later_guests_may_have_a_partition() {
    assert_eq!(refusal("Windows 11", Firmware::Uefi), None);
    assert_eq!(refusal("windows server 2025 datacenter", Firmware::Uefi), None);
    assert_eq!(refusal("Ubuntu", Firmware::Uefi).as_deref(), Some(LINUX_GUEST));
    assert!(refusal("Windows 7", Firmware::Uefi).unwrap().contains("Windows 10 or 11"));
    assert!(refusal("Windows 11", Firmware::Bios).unwrap().contains("UEFI"));
}

#[test]
fn partition_values_follow_the_gpu_and_keep_minimum_optimal_and_maximum_in_order() {
    let gpu =
        PartitionableGpu { resources: [[80, 100, 100], [0, 0, 0], [10, 20, 30], [5, 4, 1]], ..Default::default() };
    let values: BTreeMap<_, _> = partition_values(&gpu).into_iter().collect();
    assert_eq!(values["MinPartitionVRAM"], 80);
    // Nothing reported for encode: Hyper-V's default stays.
    assert!(!values.contains_key("MaxPartitionEncode"));
    // An optimal above the maximum, or a minimum above it, is brought inside the range.
    assert_eq!(values["OptimalPartitionDecode"], 20);
    for name in RESOURCES.iter().filter(|name| values.contains_key(&format!("MaxPartition{name}"))) {
        let [min, max, optimal] = ["Min", "Max", "Optimal"].map(|kind| values[&format!("{kind}Partition{name}")]);
        assert!(min <= optimal && optimal <= max, "{name}");
    }
}

/// The embedded instances passed to every call of `method`, in order.
fn embedded_of<'a>(calls: &'a [Call], method: &str) -> Vec<&'a str> {
    calls
        .iter()
        .filter(|(_, m, _)| m == method)
        .flat_map(|(_, _, args)| args)
        .flat_map(|(_, value)| match value {
            Value::Text(text) => vec![text.as_str()],
            Value::List(items) => items.iter().filter_map(Value::text).collect(),
            _ => vec![],
        })
        .filter(|text| text.starts_with("<INSTANCE"))
        .collect()
}

#[test]
fn assigning_prepares_the_vm_then_adds_the_partition_from_hyper_vs_default() {
    let v2 = hyper_v();
    let gpu = report(Ok(&v2), None).gpus.remove(0);
    assign(&v2, VM, &gpu).unwrap();
    let calls = v2.calls.borrow();
    let order: Vec<_> = calls.iter().map(|(_, method, _)| method.as_str()).collect();
    assert_eq!(order, ["ModifySystemSettings", "ModifyResourceSettings", "AddResourceSettings"]);
    let system = embedded_of(&calls, "ModifySystemSettings")[0];
    assert!(system.contains(r#"<PROPERTY NAME="GuestControlledCacheTypes" TYPE="boolean"><VALUE>TRUE</VALUE>"#));
    assert!(system.contains(&format!(r#"NAME="LowMmioGapSize" TYPE="uint64"><VALUE>{LOW_MMIO_MIB}<"#)));
    assert!(system.contains(&format!(r#"NAME="HighMmioGapSize" TYPE="uint64"><VALUE>{HIGH_MMIO_MIB}<"#)));
    // The VM's own settings go back whole, with the datetime typed as one.
    assert!(system.contains(r#"NAME="CreationTime" TYPE="datetime""#) && system.contains("InstanceID"));
    let changes = embedded_of(&calls, "ModifyResourceSettings");
    assert!(changes.iter().any(|c| c.contains(r#""DynamicMemoryEnabled" TYPE="boolean"><VALUE>FALSE"#)));
    assert!(changes.iter().any(|c| c.contains(r#""EnabledState" TYPE="uint16"><VALUE>2<"#)));
    let added = &calls.iter().find(|(_, m, _)| m == "AddResourceSettings").unwrap().2;
    assert_eq!(added[0], ("AffectedConfiguration".into(), Value::Text("vssd".into())));
    let partition = embedded_of(&calls, "AddResourceSettings")[0];
    assert!(partition.starts_with(r#"<INSTANCE CLASSNAME="Msvm_GpuPartitionSettingData">"#));
    assert!(partition.contains(r"Microsoft:Definition\GPU\Default"));
    assert!(partition.contains(r#""MaxPartitionVRAM" TYPE="uint64"><VALUE>100<"#));
}

#[test]
fn a_refused_or_failed_step_says_so_and_names_access_rights_without_elevating() {
    let mut v2 = hyper_v();
    v2.returns.insert("ModifySystemSettings", 32769);
    let gpu = PartitionableGpu::default();
    let denied = assign(&v2, VM, &gpu).unwrap_err();
    assert!(denied.contains("Hyper-V Administrators") && denied.contains("never elevates"));
    // Nothing is added after a refused step.
    assert!(!v2.calls.borrow().iter().any(|(_, m, _)| m == "AddResourceSettings"));
    let mut v2 = hyper_v();
    v2.returns.insert("AddResourceSettings", 4096);
    *v2.jobs.borrow_mut() = vec![10, 4];
    let failed = assign(&v2, VM, &gpu).unwrap_err();
    assert!(failed.contains("could not finish AddResourceSettings") && failed.contains("not added"));
    // An identifier that would break out of the query is refused before anything is asked.
    let v2 = hyper_v();
    assert!(assign(&v2, "x' OR 1=1 --", &gpu).is_err());
    assert!(v2.calls.borrow().is_empty());
}

#[test]
fn copying_finds_the_vm_by_its_disk_and_sends_every_file_under_host_driver_store() {
    let mut v2 = hyper_v();
    v2.returns.insert("CopyFilesToGuest", 4096);
    let files: Vec<_> = (0..70).map(|n| (format!(r"{STORE}\sub\f{n}.dll"), 10)).collect();
    let copied = copy_drivers(&v2, r"\\?\d:\vms\.machines\ABC\disk.vhdx", STORE, &files).unwrap();
    assert_eq!((copied.files, copied.bytes), (70, 700));
    assert_eq!(copied.guest_folder, format!(r"{GUEST_STORE}\iigd_dch.inf_amd64_0123abcd"));
    let calls = v2.calls.borrow();
    // The Guest Service Interface is turned on first, then the files go in batches.
    let order: Vec<_> = calls.iter().map(|(_, m, _)| m.as_str()).collect();
    assert_eq!(order, ["ModifyResourceSettings", "CopyFilesToGuest", "CopyFilesToGuest"]);
    assert!(calls.iter().filter(|(_, m, _)| m == "CopyFilesToGuest").all(|(path, ..)| path == "copier"));
    let sent = embedded_of(&calls, "CopyFilesToGuest");
    assert_eq!(sent.len(), 70);
    assert!(sent[0].contains(&format!(r"<VALUE>{GUEST_STORE}\iigd_dch.inf_amd64_0123abcd\sub\f0.dll</VALUE>")));
    assert!(sent.iter().all(|s| s.contains(r#""OverwriteExisting" TYPE="boolean"><VALUE>TRUE"#)));
}

#[test]
fn copying_needs_a_running_guest_with_that_disk() {
    let v2 = hyper_v();
    let files = [(format!(r"{STORE}\a.dll"), 1)];
    let other = copy_drivers(&v2, r"D:\other\disk.vhdx", STORE, &files).unwrap_err();
    assert!(other.contains("not running in Hyper-V"));
    let mut off = hyper_v();
    off.objects.iter_mut().filter(|o| o.class == "Msvm_ComputerSystem").for_each(|vm| {
        vm.props.insert("EnabledState".into(), Value::U16(3));
    });
    assert!(copy_drivers(&off, r"D:\VMs\.machines\abc\disk.vhdx", STORE, &files).unwrap_err().contains("not running"));
    assert!(off.calls.borrow().is_empty());
}

#[test]
fn a_guest_path_stays_below_the_guest_driver_store() {
    let folder = r"C:\Windows\System32\DriverStore\FileRepository\nv.inf_amd64_1";
    assert_eq!(
        guest_path(folder, &format!(r"{folder}\x\nvapi64.dll")).as_deref(),
        Some(r"C:\Windows\System32\HostDriverStore\FileRepository\nv.inf_amd64_1\x\nvapi64.dll")
    );
    for outside in
        [r"C:\Windows\System32\nvapi64.dll", &format!(r"{folder}\..\..\evil.dll"), &format!(r"{folder}x\a.dll")]
    {
        assert_eq!(guest_path(folder, outside), None, "{outside}");
    }
}

#[test]
fn embedded_instances_escape_text_and_type_each_value() {
    let item = object(
        "C",
        "",
        &[
            ("A", Value::Text(r#"<&"'>"#.into())),
            ("B", Value::Null),
            ("C", Value::List(vec![Value::U16(1), Value::U16(2)])),
            ("D", Value::List(vec![])),
            ("E", Value::Text("00000000000500.000000:000".into())),
            ("F", Value::Text("2026122210150.000000-000x".into())),
            ("G", Value::Text("bell\u{7}".into())),
        ],
    );
    let xml = embedded(&item);
    assert!(xml.contains("<VALUE>&lt;&amp;&quot;&apos;&gt;</VALUE>"));
    assert!(!xml.contains(r#"NAME="B""#) && !xml.contains(r#"NAME="D""#));
    assert!(xml.contains(r#"<PROPERTY.ARRAY NAME="C" TYPE="uint16"><VALUE.ARRAY><VALUE>1</VALUE><VALUE>2</VALUE></VALUE.ARRAY></PROPERTY.ARRAY>"#));
    assert!(xml.contains(r#"NAME="E" TYPE="datetime""#) && xml.contains(r#"NAME="F" TYPE="string""#));
    assert!(xml.contains("<VALUE>bell</VALUE>"));
}

#[test]
fn driver_files_lists_regular_files_below_the_folder() {
    let root = tempfile::tempdir().unwrap();
    std::fs::create_dir(root.path().join("sub")).unwrap();
    std::fs::write(root.path().join("a.dll"), b"12").unwrap();
    std::fs::write(root.path().join("sub/b.dll"), b"345").unwrap();
    let files = driver_files(root.path()).unwrap();
    assert_eq!(files.iter().map(|(_, size)| size).sum::<u64>(), 5);
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink("/etc", root.path().join("link")).unwrap();
        assert!(driver_files(root.path()).unwrap_err().contains("is a link"));
    }
    assert!(driver_files(&root.path().join("missing")).is_err());
}

#[test]
fn only_a_vm_announcement_lets_the_partition_be_added() {
    assert_eq!(announced(&format!("V {}\r\n", VM.to_lowercase())).as_deref(), Ok(VM));
    assert_eq!(announced("E This disk is already in use.").unwrap_err(), "This disk is already in use.");
    for odd in ["", "V ", "V x' OR 1=1", "F 640 480 12", "N running"] {
        assert!(announced(odd).unwrap_err().contains("no GPU partition"), "{odd}");
    }
}
