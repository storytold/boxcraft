//! The Hyper-V WMI provider through the `wmi` crate's safe API. No script host is started.
use super::{Cim, Copied, GpuPartitioning, Object, Value};
use std::collections::BTreeMap;
use wmi::{IWbemClassWrapper, Variant, WMIConnection};

struct Wmi(WMIConnection);

fn text(error: wmi::WMIError) -> String {
    let error = error.to_string();
    // WBEM_E_ACCESS_DENIED and E_ACCESSDENIED.
    if error.contains("0x80041003") || error.contains("0x80070005") {
        return super::ACCESS.into();
    }
    format!("Hyper-V WMI: {error}")
}

fn connect(namespace: &str) -> Result<Wmi, String> {
    WMIConnection::with_namespace_path(namespace).map(Wmi).map_err(|error| {
        let error = text(error);
        if namespace.ends_with("v2") && !error.contains("Hyper-V Administrators") {
            format!("Hyper-V is not available ({error}). Turn on the Hyper-V Windows feature, then restart.")
        } else {
            error
        }
    })
}

fn value(variant: Variant) -> Value {
    match variant {
        Variant::String(s) => Value::Text(s),
        Variant::Bool(b) => Value::Bool(b),
        Variant::UI1(n) => Value::U8(n),
        Variant::UI2(n) => Value::U16(n),
        Variant::UI4(n) => Value::U32(n),
        Variant::UI8(n) => Value::U64(n),
        Variant::I1(n) => Value::I16(n.into()),
        Variant::I2(n) => Value::I16(n),
        Variant::I4(n) => Value::I32(n),
        Variant::I8(n) => Value::I64(n),
        Variant::R4(n) => Value::Real(n.into()),
        Variant::R8(n) => Value::Real(n),
        Variant::Array(items) => Value::List(items.into_iter().map(value).collect()),
        Variant::Empty | Variant::Null | Variant::Unknown(_) | Variant::Object(_) => Value::Null,
    }
}

fn variant(value: &Value) -> Variant {
    match value {
        Value::Null => Variant::Null,
        Value::Bool(b) => Variant::Bool(*b),
        Value::U8(n) => Variant::UI1(*n),
        Value::U16(n) => Variant::UI2(*n),
        Value::U32(n) => Variant::UI4(*n),
        Value::U64(n) => Variant::UI8(*n),
        Value::I16(n) => Variant::I2(*n),
        Value::I32(n) => Variant::I4(*n),
        Value::I64(n) => Variant::I8(*n),
        Value::Real(n) => Variant::R8(*n),
        Value::Text(s) => Variant::String(s.clone()),
        Value::List(items) => Variant::Array(items.iter().map(variant).collect()),
    }
}

fn object(found: IWbemClassWrapper) -> Result<Object, String> {
    let mut props = BTreeMap::new();
    for name in found.list_properties().map_err(text)? {
        let read = found.get_property(&name).map_err(text)?;
        props.insert(name, value(read));
    }
    // Out parameters have neither a path nor a class.
    Ok(Object { path: found.path().unwrap_or_default(), class: found.class().unwrap_or_default(), props })
}

impl Cim for Wmi {
    fn query(&self, wql: &str) -> Result<Vec<Object>, String> {
        self.0.exec_query(wql).map_err(text)?.map(|found| found.map_err(text).and_then(object)).collect()
    }

    fn get(&self, path: &str) -> Result<Object, String> {
        object(self.0.get_object(path).map_err(text)?)
    }

    fn call(&self, path: &str, method: &str, args: &[(&str, Value)]) -> Result<BTreeMap<String, Value>, String> {
        let class = self.0.get_object(path).and_then(|target| target.class()).map_err(text)?;
        let signature = self.0.get_object(&class).and_then(|class| class.get_method(method)).map_err(text)?;
        let input = signature.map(|s| s.spawn_instance()).transpose().map_err(text)?;
        if let Some(input) = &input {
            for (name, value) in args {
                input.put_property(name, variant(value)).map_err(text)?;
            }
        }
        match self.0.exec_method(path, method, input.as_ref()).map_err(text)? {
            Some(out) => Ok(object(out)?.props),
            None => Ok(BTreeMap::new()),
        }
    }

    fn pause(&self) {
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
}

/// COM is set up per thread, and the caller's thread may already use another model. Each use gets its own.
fn on_thread<T: Send + 'static>(work: impl FnOnce() -> Result<T, String> + Send + 'static) -> Result<T, String> {
    std::thread::spawn(work).join().map_err(|_| "The Hyper-V WMI request stopped unexpectedly".to_owned())?
}

/// What Hyper-V reports about GPU partitioning here. Read only.
pub fn host_report() -> GpuPartitioning {
    on_thread(|| {
        let v2 = connect(r"root\virtualization\v2");
        let cimv2 = connect(r"root\cimv2").ok();
        Ok(super::report(
            v2.as_ref().map(|w| w as &dyn Cim).map_err(Clone::clone),
            cimv2.as_ref().map(|w| w as &dyn Cim),
        ))
    })
    .unwrap_or_else(|reason| GpuPartitioning {
        blocked: Some(reason),
        support: super::SUPPORT,
        ..Default::default()
    })
}

/// The GPU a partition comes from, or why there is none.
fn first_gpu(report: GpuPartitioning) -> Result<super::PartitionableGpu, String> {
    match (report.blocked, report.gpus.into_iter().next()) {
        (_, Some(gpu)) => Ok(gpu),
        (Some(reason), None) => Err(reason),
        (None, None) => Err("Hyper-V lists no GPU it can partition on this computer.".into()),
    }
}

/// Give the VM Hyper-V just created, still off, its GPU partition.
pub fn assign_to(vm: String) -> Result<(), String> {
    let gpu = first_gpu(host_report())?;
    on_thread(move || super::assign(&connect(r"root\virtualization\v2")?, &vm, &gpu))
}

/// Copy the host driver of the partitioned GPU into the running guest that has `disk` attached.
pub fn copy_to_guest(disk: &std::path::Path) -> Result<Copied, String> {
    let gpu = first_gpu(host_report())?;
    let folder = gpu.driver_folder.ok_or("Windows did not name the GPU driver's folder, so nothing was copied.")?;
    let files = super::driver_files(std::path::Path::new(&folder))?
        .into_iter()
        .map(|(path, size)| Ok((path.to_str().ok_or("Expected Unicode driver file names")?.to_owned(), size)))
        .collect::<Result<Vec<_>, String>>()?;
    let disk = disk.to_str().ok_or("Expected a Unicode disk path")?.to_owned();
    on_thread(move || super::copy_drivers(&connect(r"root\virtualization\v2")?, &disk, &folder, &files))
}
