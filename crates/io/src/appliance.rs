use super::Error;
use craft_xml::{Canonical, Doctype, Limits, Options};
use serde::Serialize;
use std::fs::File;
use std::io::Read;
use std::path::Path;

#[cfg(any(test, all(target_os = "linux", target_arch = "x86_64")))]
pub(crate) mod raw;
#[cfg(any(test, all(target_os = "linux", target_arch = "x86_64")))]
pub(crate) mod vbox;
#[cfg(any(test, all(target_os = "linux", target_arch = "x86_64")))]
pub(crate) mod vdi;
#[cfg(any(test, all(target_os = "linux", target_arch = "x86_64")))]
pub(crate) mod vhd;
#[cfg(any(test, all(target_os = "linux", target_arch = "x86_64")))]
pub(crate) mod vmdk;
#[cfg(any(test, all(target_os = "linux", target_arch = "x86_64")))]
pub(crate) mod vmx;

#[cfg(any(test, all(target_os = "linux", target_arch = "x86_64")))]
pub(crate) mod export;

const MAX_DESCRIPTOR: usize = 4 * 1024 * 1024;
const OVF: Canonical<'static> = Canonical::new(&[
    ("ovf", "http://schemas.dmtf.org/ovf/envelope/1"),
    ("ovf", "http://schemas.dmtf.org/ovf/envelope/2"),
]);

#[derive(Debug, Serialize)]
pub struct Appliance {
    pub systems: Vec<String>,
    pub disks: usize,
    pub networks: usize,
}

/// Read only the prefix needed for an OVF-first OVA. A preview makes no
/// assertion about later members, signatures or whether the guest can boot.
pub fn inspect(path: &Path) -> Result<Appliance, Error> {
    if !path.is_file() {
        return Err(Error::Appliance("Choose a regular OVF or OVA file"));
    }
    let mut bytes = Vec::new();
    File::open(path)?.take((MAX_DESCRIPTOR + 512) as u64).read_to_end(&mut bytes)?;
    let xml = if path.extension().is_some_and(|s| s.eq_ignore_ascii_case("ova")) {
        first_descriptor(&bytes)?
    } else {
        &bytes
    };
    descriptor(xml)
}

fn first_descriptor(bytes: &[u8]) -> Result<&[u8], Error> {
    let invalid = Error::Appliance("Expected a regular .ovf file first in the OVA, within the 4 MiB preview limit");
    let Some(listing) = craft_tar::tar(bytes, 1) else { return Err(invalid) };
    let Some(member) = listing.members.first() else { return Err(invalid) };
    if member.kind != craft_tar::MemberKind::File
        || !member.name.to_ascii_lowercase().ends_with(".ovf")
        || member.size > MAX_DESCRIPTOR as u64
    {
        return Err(invalid);
    }
    let Ok(start) = usize::try_from(member.data_offset) else { return Err(invalid) };
    bytes.get(start..).and_then(|body| body.get(..member.size as usize)).ok_or(invalid)
}

fn envelope(bytes: &[u8]) -> Result<craft_xml::El, Error> {
    let mut options = Options::canonical(&OVF).strict().with_limits(Limits {
        max_input: MAX_DESCRIPTOR,
        max_depth: 64,
        max_nodes: 100_000,
        max_elements: 50_000,
        max_attrs: 128,
        max_attrs_total: 100_000,
    });
    options.doctype = Doctype::Reject;
    let root = options.parse(bytes)?;
    if !root.is("ovf:Envelope") {
        return Err(Error::Appliance("Expected an OVF envelope"));
    }
    Ok(root)
}

fn descriptor(bytes: &[u8]) -> Result<Appliance, Error> {
    let root = envelope(bytes)?;
    let systems: Vec<_> = root
        .find_all("ovf:VirtualSystem")
        .map(|system| {
            system
                .child_text("ovf:Name")
                .map(|text| text.trim().to_owned())
                .filter(|name| !name.is_empty())
                .unwrap_or_else(|| system.attr("ovf:id").unwrap_or("Unnamed").to_owned())
        })
        .collect();
    if systems.is_empty() {
        return Err(Error::Appliance("No virtual systems in the OVF envelope"));
    }
    // Device metadata in an extension can inherit the OVF namespace.
    // Only declarations inside their respective sections describe resources.
    let disks = root.children("ovf:DiskSection").map(|section| section.children("ovf:Disk").count()).sum();
    let networks = root.children("ovf:NetworkSection").map(|section| section.children("ovf:Network").count()).sum();
    Ok(Appliance { systems, disks, networks })
}
