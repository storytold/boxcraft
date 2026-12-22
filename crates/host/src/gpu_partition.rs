//! Hyper-V GPU partitioning: a share of a host GPU for a Windows guest on a Windows host.
//!
//! Everything goes through the Hyper-V WMI provider (`root\virtualization\v2`), never a script host.
//! The provider is reached through the small [`Cim`] trait, so all of the logic here runs in tests
//! on every host against a fake. The Windows implementation is in `gpu_partition/wmi.rs`.
//!
//! Public sources: Microsoft's pages on `Msvm_PartitionableGpu`, `Msvm_GpuPartitionSettingData`,
//! `Msvm_VirtualSystemSettingData`, `Msvm_GuestFileService.CopyFilesToGuest`, GPU paravirtualization
//! (the guest's `HostDriverStore`) and Discrete Device Assignment (the cache and MMIO settings).
use boxcraft_model::Firmware;
use serde::Serialize;
use std::collections::BTreeMap;

/// What Microsoft supports, said wherever the setting is offered.
pub const SUPPORT: &str = "Microsoft supports GPU partitioning only on Windows Server 2025 hosts with the GPUs it lists. On Windows 10 and 11 Pro, Enterprise and Education it is not supported by Microsoft, though it often works with current Intel, NVIDIA and AMD drivers.";
/// Why a Linux guest is refused.
pub const LINUX_GUEST: &str = "A Linux guest needs Microsoft's dxgkrnl kernel driver, which is not part of the upstream Linux kernel, to use a GPU partition. BoxCraft offers GPU partitioning for Windows 10 and 11 guests only.";
/// Below 4 GiB, in MiB: Microsoft's Discrete Device Assignment example uses 3 GB. The documented range is 128 to 3584.
pub const LOW_MMIO_MIB: u64 = 3072;
/// Above 4 GiB, in MiB: Microsoft's Discrete Device Assignment example value for one GPU.
pub const HIGH_MMIO_MIB: u64 = 33280;
/// Where the guest's user-mode driver loader looks for the host's driver files (GPU paravirtualization docs).
pub const GUEST_STORE: &str = r"C:\Windows\System32\HostDriverStore\FileRepository";

/// A WMI property value. Only what the Hyper-V classes used here carry.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Null,
    Bool(bool),
    U8(u8),
    U16(u16),
    U32(u32),
    U64(u64),
    I16(i16),
    I32(i32),
    I64(i64),
    Real(f64),
    Text(String),
    List(Vec<Value>),
}

impl Value {
    fn text(&self) -> Option<&str> {
        if let Self::Text(text) = self { Some(text) } else { None }
    }
    fn number(&self) -> Option<u64> {
        match *self {
            Self::U8(n) => Some(n.into()),
            Self::U16(n) => Some(n.into()),
            Self::U32(n) => Some(n.into()),
            Self::U64(n) => Some(n),
            Self::I16(n) => u64::try_from(n).ok(),
            Self::I32(n) => u64::try_from(n).ok(),
            Self::I64(n) => u64::try_from(n).ok(),
            _ => None,
        }
    }
}

/// One WMI object: its path, for method calls and associations, and its non-system properties.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Object {
    pub path: String,
    pub class: String,
    pub props: BTreeMap<String, Value>,
}

impl Object {
    fn text(&self, name: &str) -> Option<&str> {
        self.props.get(name).and_then(Value::text)
    }
    fn number(&self, name: &str) -> Option<u64> {
        self.props.get(name).and_then(Value::number)
    }
    fn texts(&self, name: &str) -> Vec<&str> {
        match self.props.get(name) {
            Some(Value::List(items)) => items.iter().filter_map(Value::text).collect(),
            Some(Value::Text(one)) => vec![one],
            _ => Vec::new(),
        }
    }
}

/// The few WMI operations this module needs, on one namespace.
pub trait Cim {
    fn query(&self, wql: &str) -> Result<Vec<Object>, String>;
    fn get(&self, path: &str) -> Result<Object, String>;
    /// Run `method` on the object or class at `path`. Returns the out parameters, `ReturnValue` included.
    fn call(&self, path: &str, method: &str, args: &[(&str, Value)]) -> Result<BTreeMap<String, Value>, String>;
    /// Wait between polls of a job. Tests do not wait.
    fn pause(&self) {}
}

/// One GPU Hyper-V can partition, as `gpu-readiness` reports it.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct PartitionableGpu {
    /// Hyper-V's name for the device: its device interface path.
    pub instance_path: String,
    /// The adapter's name from Windows, when it could be matched.
    pub name: Option<String>,
    pub driver_version: Option<String>,
    /// The host driver store folder whose files the guest needs. None when Windows did not name one.
    pub driver_folder: Option<String>,
    pub partition_count: u64,
    pub valid_partition_counts: Vec<u64>,
    pub total_vram: u64,
    pub available_vram: u64,
    /// Per partition, as the GPU reports them: minimum, maximum and optimal.
    #[serde(skip)]
    pub resources: [[u64; 3]; 4],
}

/// The four partitioned resources, in the order of [`PartitionableGpu::resources`].
const RESOURCES: [&str; 4] = ["VRAM", "Encode", "Decode", "Compute"];

/// What `gpu-readiness` says about Hyper-V GPU partitioning on this host.
#[derive(Clone, Debug, Default, Serialize)]
pub struct GpuPartitioning {
    /// True only on a Windows host where Hyper-V answered.
    pub available: bool,
    pub gpus: Vec<PartitionableGpu>,
    /// Why no partition can be given, when none can.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub blocked: Option<String>,
    pub support: &'static str,
    /// What the owner still does by hand. BoxCraft never runs these.
    pub steps: Vec<String>,
}

/// The read-only report. Nothing is changed on the host.
pub fn report(v2: Result<&dyn Cim, String>, cimv2: Option<&dyn Cim>) -> GpuPartitioning {
    let mut report = GpuPartitioning { support: SUPPORT, ..Default::default() };
    let gpus = v2.and_then(partitionable_gpus);
    match gpus {
        Err(reason) => report.blocked = Some(reason),
        Ok(mut gpus) => {
            report.available = true;
            if let Some(cimv2) = cimv2 {
                name_adapters(cimv2, &mut gpus);
            }
            if gpus.is_empty() {
                report.blocked = Some("Hyper-V lists no GPU it can partition on this computer. The GPU and its driver must support GPU paravirtualization (WDDM 2.4 or later); integrated Intel graphics from the 6th generation and most current NVIDIA and AMD GPUs do.".into());
            }
            if gpus.len() > 1 {
                report
                    .steps
                    .push("Hyper-V picks which GPU a partition comes from. BoxCraft does not choose one yet.".into());
            }
            report.gpus = gpus;
        }
    }
    report.steps.extend(manual_steps().iter().map(|&step| step.to_owned()));
    report
}

/// The guest-side steps that stay manual. BoxCraft never runs them.
pub fn manual_steps() -> [&'static str; 4] {
    [
        "Turn on GPU partition for the machine (Settings → Devices, or boxcraft-cli edit <id> --gpu-partition true) and start it from disk.",
        "In the running guest, copy the host's display driver: Copy GPU driver on the machine overview, or boxcraft-cli gpu-drivers <id>. Without it the guest shows the GPU with a warning and no 3D.",
        "Restart the guest. Device Manager then lists the host's GPU under Display adapters, and dxdiag shows it on the Display tab.",
        "After a host driver update, copy the driver again: the guest needs the same files as the host.",
    ]
}

fn partitionable_gpus(v2: &dyn Cim) -> Result<Vec<PartitionableGpu>, String> {
    let found = v2.query("SELECT * FROM Msvm_PartitionableGpu")?;
    Ok(found
        .into_iter()
        .map(|gpu| {
            let mut resources = [[0; 3]; 4];
            for (row, name) in resources.iter_mut().zip(RESOURCES) {
                *row = ["Min", "Max", "Optimal"].map(|kind| gpu.number(&format!("{kind}Partition{name}")).unwrap_or(0));
            }
            PartitionableGpu {
                instance_path: gpu.text("Name").unwrap_or_default().to_owned(),
                partition_count: gpu.number("PartitionCount").unwrap_or(0),
                valid_partition_counts: match gpu.props.get("ValidPartitionCounts") {
                    Some(Value::List(counts)) => counts.iter().filter_map(Value::number).collect(),
                    _ => Vec::new(),
                },
                total_vram: gpu.number("TotalVRAM").unwrap_or(0),
                available_vram: gpu.number("AvailableVRAM").unwrap_or(0),
                resources,
                ..Default::default()
            }
        })
        .collect())
}

/// Give each GPU the adapter name, driver version and driver folder Windows reports for the same device.
fn name_adapters(cimv2: &dyn Cim, gpus: &mut [PartitionableGpu]) {
    let Ok(adapters) =
        cimv2.query("SELECT Name, PNPDeviceID, DriverVersion, InstalledDisplayDrivers FROM Win32_VideoController")
    else {
        return;
    };
    for gpu in gpus {
        let Some(device) = pnp_id(&gpu.instance_path) else { continue };
        if let Some(adapter) =
            adapters.iter().find(|a| a.text("PNPDeviceID").is_some_and(|id| id.eq_ignore_ascii_case(&device)))
        {
            gpu.name = adapter.text("Name").map(str::to_owned);
            gpu.driver_version = adapter.text("DriverVersion").map(str::to_owned);
            gpu.driver_folder = adapter.text("InstalledDisplayDrivers").and_then(driver_folder);
        }
    }
}

/// The Plug and Play device ID inside a device interface path:
/// `\\?\PCI#VEN_8086&DEV_191D&...#3&11583659&0&10#{guid}\...` is `PCI\VEN_8086&DEV_191D&...\3&11583659&0&10`.
fn pnp_id(interface: &str) -> Option<String> {
    let rest = interface.strip_prefix(r"\\?\").unwrap_or(interface);
    let device = &rest[..rest.find("#{")?];
    (!device.is_empty()).then(|| device.replace('#', r"\"))
}

/// The driver store folder of the first user-mode driver Windows lists, such as
/// `C:\Windows\System32\DriverStore\FileRepository\iigd_dch.inf_amd64_0123`.
fn driver_folder(installed: &str) -> Option<String> {
    installed.split(',').find_map(|file| {
        let parts: Vec<_> = file.trim().split('\\').collect();
        let at = parts.iter().position(|part| part.eq_ignore_ascii_case("FileRepository"))?;
        let folder = parts.get(at + 1).filter(|folder| valid_folder(folder))?;
        // The folder is the store's own child, never the file itself.
        (parts.len() > at + 2).then(|| format!(r"{}\{folder}", parts[..=at].join(r"\")))
    })
}

fn valid_folder(name: &str) -> bool {
    !name.is_empty() && name != "." && name != ".." && !name.contains([':', '/', '*', '?', '"', '<', '>', '|'])
}

/// Why this machine cannot get a GPU partition, whatever the host. `firmware` is the resolved one.
pub fn refusal(guest: &str, firmware: Firmware) -> Option<String> {
    let label = guest.trim().to_ascii_lowercase();
    let windows = ["windows 10", "windows 11", "windows server 2019", "windows server 2022", "windows server 2025"];
    if !label.starts_with("windows") {
        return Some(LINUX_GUEST.into());
    }
    if !windows.iter().any(|w| label.starts_with(w)) {
        return Some(
            "GPU partitioning needs a Windows 10 or 11 guest, or Windows Server 2019 or later. Set the guest OS label to match the installed system.".into(),
        );
    }
    if firmware != Firmware::Uefi {
        return Some("GPU partitioning needs a UEFI (Generation 2) machine. Set the firmware to UEFI.".into());
    }
    None
}

/// The partition's resources: what the GPU itself reports per partition, with minimum ≤ optimal ≤ maximum.
/// A resource the GPU reports nothing for keeps Hyper-V's default.
pub fn partition_values(gpu: &PartitionableGpu) -> Vec<(String, u64)> {
    let mut values = Vec::new();
    for ([min, max, optimal], name) in gpu.resources.iter().zip(RESOURCES) {
        if *max == 0 {
            continue;
        }
        let min = (*min).min(*max);
        let optimal = (*optimal).clamp(min, *max);
        for (kind, value) in [("Min", min), ("Max", *max), ("Optimal", optimal)] {
            values.push((format!("{kind}Partition{name}"), value));
        }
    }
    values
}

/// The VM the Hyper-V script announces once it has defined the VM, still off: `V <GUID>`. A line starting
/// `E ` is the script's own error, and anything else means it ended first.
pub fn announced(line: &str) -> Result<String, String> {
    let line = line.trim();
    if let Some(error) = line.strip_prefix("E ") {
        return Err(error.trim().to_owned());
    }
    let id = line.strip_prefix("V ").map(str::trim).unwrap_or_default();
    if id.len() == 36 && id.chars().all(|c| c.is_ascii_hexdigit() || c == '-') {
        return Ok(id.to_ascii_uppercase());
    }
    Err("Hyper-V ended before the VM was defined, so no GPU partition was added.".into())
}

/// What a Hyper-V method's return code means, from Microsoft's method pages.
fn returned(code: u64) -> &'static str {
    match code {
        32768 => "failed",
        32769 => "access denied",
        32770 => "not supported",
        32771 => "status unknown",
        32772 => "timed out",
        32773 => "invalid parameter",
        32774 => "system in use",
        32775 => "invalid state for this operation",
        32776 => "incorrect data type",
        32777 => "system not available",
        32778 => "out of memory",
        _ => "error",
    }
}

const ACCESS: &str = "Hyper-V denied this account access. Add it to the Hyper-V Administrators group, then sign out and back in. If it is already a member, Windows may want an administrator for this: sign in as one and start BoxCraft normally. BoxCraft never elevates itself.";

/// Call a method and wait for its job, if it started one. Returns the out parameters.
fn run(cim: &dyn Cim, path: &str, method: &str, args: &[(&str, Value)]) -> Result<BTreeMap<String, Value>, String> {
    let out = cim.call(path, method, args)?;
    let code = out.get("ReturnValue").and_then(Value::number).unwrap_or(u64::MAX);
    match code {
        0 => return Ok(out),
        4096 => {}
        32769 => return Err(ACCESS.into()),
        code => return Err(format!("Hyper-V refused {method}: {} ({code}).", returned(code))),
    }
    let job = out.get("Job").and_then(Value::text).ok_or(format!("Hyper-V started {method} without a job"))?.to_owned();
    // A copy of a large driver folder takes minutes.
    for _ in 0..6000 {
        let state = cim.get(&job)?;
        match state.number("JobState") {
            // New, starting, running.
            Some(2..=4) | None => cim.pause(),
            Some(7) => return Ok(out),
            Some(code) => {
                let detail = state.text("ErrorDescription").filter(|d| !d.trim().is_empty());
                let detail = detail.map_or_else(|| format!("job state {code}"), |d| d.trim().to_owned());
                if state.number("ErrorCode") == Some(32769) {
                    return Err(ACCESS.into());
                }
                return Err(format!("Hyper-V could not finish {method}: {detail}"));
            }
        }
    }
    Err(format!("Hyper-V did not finish {method} in time"))
}

fn service(v2: &dyn Cim) -> Result<Object, String> {
    v2.query("SELECT * FROM Msvm_VirtualSystemManagementService")?
        .into_iter()
        .next()
        .ok_or_else(|| "Hyper-V's management service is not available".into())
}

/// A WQL string literal for a value BoxCraft got from Hyper-V or made itself.
fn literal(value: &str) -> Result<String, String> {
    if value.contains(['\'', '\\', '\n', '\r']) {
        return Err("Unexpected characters in a Hyper-V identifier".into());
    }
    Ok(format!("'{value}'"))
}

/// Prepare the VM Hyper-V just created, still off, and give it a GPU partition: write-combining under guest
/// control, the MMIO space a GPU needs, static memory, the Guest Service Interface for the driver copy, then
/// the partition itself. The VM is BoxCraft's own temporary one; nothing else is touched.
pub fn assign(v2: &dyn Cim, vm: &str, gpu: &PartitionableGpu) -> Result<(), String> {
    let id = literal(vm)?;
    let settings = v2
        .query(&format!(
            "SELECT * FROM Msvm_VirtualSystemSettingData WHERE VirtualSystemIdentifier = {id} AND VirtualSystemType = 'Microsoft:Hyper-V:System:Realized'"
        ))?
        .into_iter()
        .next()
        .ok_or("Hyper-V did not list the new VM")?;
    let manager = service(v2)?;
    let mut system = settings.clone();
    system.props.insert("GuestControlledCacheTypes".into(), Value::Bool(true));
    system.props.insert("LowMmioGapSize".into(), Value::U64(LOW_MMIO_MIB));
    system.props.insert("HighMmioGapSize".into(), Value::U64(HIGH_MMIO_MIB));
    run(v2, &manager.path, "ModifySystemSettings", &[("SystemSettings", Value::Text(embedded(&system)))])?;
    let prefix = literal(&format!("Microsoft:{vm}%"))?;
    let mut changes = Vec::new();
    for mut memory in v2.query(&format!("SELECT * FROM Msvm_MemorySettingData WHERE InstanceID LIKE {prefix}"))? {
        if memory.props.get("DynamicMemoryEnabled") == Some(&Value::Bool(true)) {
            memory.props.insert("DynamicMemoryEnabled".into(), Value::Bool(false));
            changes.push(Value::Text(embedded(&memory)));
        }
    }
    let services =
        format!("SELECT * FROM Msvm_GuestServiceInterfaceComponentSettingData WHERE InstanceID LIKE {prefix}");
    for mut channel in v2.query(&services)? {
        if channel.number("EnabledState") != Some(2) {
            channel.props.insert("EnabledState".into(), Value::U16(2));
            changes.push(Value::Text(embedded(&channel)));
        }
    }
    if !changes.is_empty() {
        run(v2, &manager.path, "ModifyResourceSettings", &[("ResourceSettings", Value::List(changes))])?;
    }
    let mut partition = default_partition(v2)?;
    for (name, value) in partition_values(gpu) {
        partition.props.insert(name, Value::U64(value));
    }
    let added = run(
        v2,
        &manager.path,
        "AddResourceSettings",
        &[
            ("AffectedConfiguration", Value::Text(settings.path.clone())),
            ("ResourceSettings", Value::List(vec![Value::Text(embedded(&partition))])),
        ],
    );
    added.map(|_| ()).map_err(|error| format!("{error} The GPU partition was not added."))
}

/// Hyper-V's default GPU partition settings: the primordial pool's capabilities, default role (0).
fn default_partition(v2: &dyn Cim) -> Result<Object, String> {
    let missing = || "Hyper-V has no GPU partition pool on this computer".to_owned();
    let pool = v2
        .query("SELECT * FROM Msvm_ResourcePool WHERE ResourceSubType = 'Microsoft:Hyper-V:GPU Partition' AND Primordial = TRUE")?
        .into_iter()
        .next()
        .ok_or_else(missing)?;
    let capabilities = v2
        .query(&format!("ASSOCIATORS OF {{{}}} WHERE ResultClass = Msvm_AllocationCapabilities", pool.path))?
        .into_iter()
        .next()
        .ok_or_else(missing)?;
    let defining = v2.query(&format!(
        "REFERENCES OF {{{}}} WHERE ResultClass = Msvm_SettingsDefineCapabilities",
        capabilities.path
    ))?;
    let default = defining
        .iter()
        .find(|link| link.number("ValueRole") == Some(0))
        .and_then(|link| link.text("PartComponent"))
        .ok_or_else(missing)?;
    v2.get(default)
}

/// The Hyper-V VM that has `disk` attached, from its storage settings: `Microsoft:<VM GUID>\...`.
fn vm_with_disk(v2: &dyn Cim, disk: &str) -> Result<String, String> {
    let disk = disk.strip_prefix(r"\\?\").unwrap_or(disk);
    let attached = v2.query("SELECT InstanceID, HostResource FROM Msvm_StorageAllocationSettingData")?;
    attached
        .iter()
        .filter(|item| item.texts("HostResource").iter().any(|path| path.eq_ignore_ascii_case(disk)))
        .find_map(|item| vm_of(item.text("InstanceID")?))
        .ok_or_else(|| "This machine is not running in Hyper-V. Start it from disk first.".into())
}

fn vm_of(instance: &str) -> Option<String> {
    let rest = instance.strip_prefix("Microsoft:")?;
    let id = &rest[..rest.find('\\')?];
    (id.len() == 36 && id.chars().all(|c| c.is_ascii_hexdigit() || c == '-')).then(|| id.to_owned())
}

/// Where a host driver file goes in the guest: the same path below the folder, under `HostDriverStore`.
pub fn guest_path(folder: &str, file: &str) -> Option<String> {
    let name = folder.rsplit('\\').next().filter(|name| valid_folder(name))?;
    if !file.get(..folder.len())?.eq_ignore_ascii_case(folder) {
        return None;
    }
    let below = file[folder.len()..].strip_prefix('\\')?;
    if below.split('\\').any(|part| !valid_folder(part)) {
        return None;
    }
    Some(format!(r"{GUEST_STORE}\{name}\{below}"))
}

/// What a driver copy sent.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Copied {
    pub files: usize,
    pub bytes: u64,
    pub guest_folder: String,
}

/// Copy the host driver folder into the running guest that has `disk`, through the Guest Service Interface.
/// `files` are the folder's regular files with their sizes. Existing files in the guest are replaced, so a
/// copy after a host driver update brings the guest up to date.
pub fn copy_drivers(v2: &dyn Cim, disk: &str, folder: &str, files: &[(String, u64)]) -> Result<Copied, String> {
    let vm = vm_with_disk(v2, disk)?;
    let id = literal(&vm)?;
    let system = v2.query(&format!("SELECT * FROM Msvm_ComputerSystem WHERE Name = {id}"))?;
    if system.first().and_then(|vm| vm.number("EnabledState")) != Some(2) {
        return Err("The guest is not running. Start it from disk first.".into());
    }
    let prefix = literal(&format!("Microsoft:{vm}%"))?;
    let services =
        format!("SELECT * FROM Msvm_GuestServiceInterfaceComponentSettingData WHERE InstanceID LIKE {prefix}");
    let changes: Vec<_> = v2
        .query(&services)?
        .into_iter()
        .filter(|channel| channel.number("EnabledState") != Some(2))
        .map(|mut channel| {
            channel.props.insert("EnabledState".into(), Value::U16(2));
            Value::Text(embedded(&channel))
        })
        .collect();
    if !changes.is_empty() {
        run(v2, &service(v2)?.path, "ModifyResourceSettings", &[("ResourceSettings", Value::List(changes))])?;
    }
    let mut copier = None;
    for _ in 0..40 {
        copier = v2.query(&format!("SELECT * FROM Msvm_GuestFileService WHERE SystemName = {id}"))?.into_iter().next();
        if copier.is_some() {
            break;
        }
        v2.pause();
    }
    let copier = copier.ok_or(
        "The guest's Hyper-V Guest Service Interface did not start. Windows 10 and 11 include it: check that the guest has finished starting.",
    )?;
    if files.is_empty() {
        return Err(format!("The driver folder {folder} has no files"));
    }
    let mut items = Vec::new();
    for (file, _) in files {
        let destination = guest_path(folder, file).ok_or_else(|| format!("{file} is not inside {folder}"))?;
        let mut setting = Object { class: "Msvm_CopyFileToGuestSettingData".into(), ..Default::default() };
        setting.props.insert("SourcePath".into(), Value::Text(file.clone()));
        setting.props.insert("DestinationPath".into(), Value::Text(destination));
        setting.props.insert("CreateFullPath".into(), Value::Bool(true));
        setting.props.insert("OverwriteExisting".into(), Value::Bool(true));
        items.push(Value::Text(embedded(&setting)));
    }
    for batch in items.chunks(64) {
        run(v2, &copier.path, "CopyFilesToGuest", &[("CopyFileToGuestSettings", Value::List(batch.to_vec()))])?;
    }
    let name = folder.rsplit('\\').next().unwrap_or_default();
    Ok(Copied {
        files: files.len(),
        bytes: files.iter().map(|(_, size)| size).sum(),
        guest_folder: format!(r"{GUEST_STORE}\{name}"),
    })
}

/// An instance as the text Hyper-V's methods take for an embedded instance: CIM-XML (DMTF DSP0201).
/// Null and empty-list properties are left out.
pub fn embedded(object: &Object) -> String {
    let mut xml = format!(r#"<INSTANCE CLASSNAME="{}">"#, escape(&object.class));
    for (name, value) in &object.props {
        match value {
            Value::Null => {}
            Value::List(items) => {
                let Some(kind) = items.iter().find_map(cim_type) else { continue };
                xml += &format!(r#"<PROPERTY.ARRAY NAME="{}" TYPE="{kind}"><VALUE.ARRAY>"#, escape(name));
                for item in items.iter().filter(|item| cim_type(item) == Some(kind)) {
                    xml += &format!("<VALUE>{}</VALUE>", escape(&scalar(item)));
                }
                xml += "</VALUE.ARRAY></PROPERTY.ARRAY>";
            }
            value => {
                let Some(kind) = cim_type(value) else { continue };
                let (name, text) = (escape(name), escape(&scalar(value)));
                xml += &format!(r#"<PROPERTY NAME="{name}" TYPE="{kind}"><VALUE>{text}</VALUE></PROPERTY>"#);
            }
        }
    }
    xml + "</INSTANCE>"
}

fn cim_type(value: &Value) -> Option<&'static str> {
    Some(match value {
        Value::Null | Value::List(_) => return None,
        Value::Bool(_) => "boolean",
        Value::U8(_) => "uint8",
        Value::U16(_) => "uint16",
        Value::U32(_) => "uint32",
        Value::U64(_) => "uint64",
        Value::I16(_) => "sint16",
        Value::I32(_) => "sint32",
        Value::I64(_) => "sint64",
        Value::Real(_) => "real64",
        Value::Text(text) if datetime(text) => "datetime",
        Value::Text(_) => "string",
    })
}

/// WMI hands a datetime or interval over as text: `yyyymmddHHMMSS.mmmmmmsUUU`, sign `+`, `-` or `:`.
fn datetime(text: &str) -> bool {
    let bytes = text.as_bytes();
    bytes.len() == 25
        && bytes[14] == b'.'
        && matches!(bytes[21], b'+' | b'-' | b':')
        && bytes.iter().enumerate().all(|(at, byte)| matches!(at, 14 | 21) || byte.is_ascii_digit() || *byte == b'*')
}

fn scalar(value: &Value) -> String {
    match value {
        Value::Bool(b) => if *b { "TRUE" } else { "FALSE" }.into(),
        Value::U8(n) => n.to_string(),
        Value::U16(n) => n.to_string(),
        Value::U32(n) => n.to_string(),
        Value::U64(n) => n.to_string(),
        Value::I16(n) => n.to_string(),
        Value::I32(n) => n.to_string(),
        Value::I64(n) => n.to_string(),
        Value::Real(n) => n.to_string(),
        Value::Text(text) => text.clone(),
        Value::Null | Value::List(_) => String::new(),
    }
}

fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out += "&amp;",
            '<' => out += "&lt;",
            '>' => out += "&gt;",
            '"' => out += "&quot;",
            '\'' => out += "&apos;",
            // XML 1.0 has no form for other control characters.
            c if c.is_control() && !matches!(c, '\t' | '\n' | '\r') => {}
            c => out.push(c),
        }
    }
    out
}

/// The regular files below a host driver folder with their sizes. Links are refused, never followed.
pub fn driver_files(folder: &std::path::Path) -> Result<Vec<(std::path::PathBuf, u64)>, String> {
    let mut found = Vec::new();
    let mut pending = vec![folder.to_owned()];
    while let Some(dir) = pending.pop() {
        let entries = std::fs::read_dir(&dir).map_err(|e| format!("Cannot read {} ({e})", dir.display()))?;
        for entry in entries {
            let entry = entry.map_err(|e| e.to_string())?;
            let kind = entry.file_type().map_err(|e| e.to_string())?;
            if kind.is_symlink() {
                return Err(format!("{} is a link. BoxCraft copies only regular files.", entry.path().display()));
            } else if kind.is_dir() {
                pending.push(entry.path());
            } else if kind.is_file() {
                found.push((entry.path(), entry.metadata().map_err(|e| e.to_string())?.len()));
            }
            if found.len() > 20_000 {
                return Err("The driver folder has too many files".into());
            }
        }
    }
    found.sort();
    Ok(found)
}

#[cfg(target_os = "windows")]
#[path = "gpu_partition/wmi.rs"]
mod wmi;
#[cfg(target_os = "windows")]
pub use wmi::{assign_to, copy_to_guest, host_report};

/// The report on a host without Hyper-V GPU partitioning.
#[cfg(not(target_os = "windows"))]
pub fn host_report() -> GpuPartitioning {
    GpuPartitioning {
        blocked: Some("GPU partitioning is a Hyper-V feature: it needs a Windows host.".into()),
        support: SUPPORT,
        ..Default::default()
    }
}

#[cfg(test)]
#[path = "gpu_partition/tests.rs"]
mod tests;
