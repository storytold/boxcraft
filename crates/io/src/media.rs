//! Optical media a user keeps attached, as host-local state beside the library.
//! The portable inventory never holds host media paths.
use super::{Error, Locked};
use boxcraft_model::MachineId;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};

const MAX: u64 = 1024 * 1024;

#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Saved {
    version: u32,
    optical: BTreeMap<MachineId, PathBuf>,
}

fn sibling(library: &Path, suffix: &str) -> PathBuf {
    let mut name = library.as_os_str().to_owned();
    name.push(suffix);
    name.into()
}

fn read(library: &Path) -> Result<Saved, Error> {
    let path = sibling(library, ".media.json");
    let invalid =
        || Error::Disk(format!("Invalid saved media file {}. Delete it to forget saved discs.", path.display()));
    let file = match File::open(&path) {
        Ok(file) => file,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(Saved { version: 1, ..Saved::default() }),
        Err(err) => return Err(err.into()),
    };
    let mut bytes = Vec::new();
    file.take(MAX + 1).read_to_end(&mut bytes)?;
    let saved: Saved = serde_json::from_slice(&bytes).map_err(|_| invalid())?;
    if bytes.len() as u64 > MAX || saved.version != 1 {
        return Err(invalid());
    }
    Ok(saved)
}

/// The disc saved for a machine on this computer, if any. The file is not opened.
pub fn optical(library: &Path, id: MachineId) -> Result<Option<PathBuf>, Error> {
    Ok(read(library)?.optical.remove(&id))
}

/// A saved disc must be an existing regular file named .iso. A link to one is accepted.
pub fn check_iso(path: &Path) -> Result<(), Error> {
    if !path.is_absolute()
        || path.to_str().is_none()
        || !path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("iso"))
        || !path.metadata().is_ok_and(|meta| meta.is_file())
    {
        return Err(Error::Disk(format!("{} is not an existing regular .iso file", path.display())));
    }
    Ok(())
}

/// Save or clear one machine's disc. Entries for machines `known` no longer reports are dropped.
pub fn set_optical(
    library: &Path,
    id: MachineId,
    iso: Option<&Path>,
    known: impl Fn(MachineId) -> bool,
) -> Result<(), Error> {
    let iso = iso.map(std::path::absolute).transpose()?;
    if let Some(iso) = &iso {
        check_iso(iso)?;
    }
    // The inventory's lock file also serializes writers of this file.
    let lock = File::options().create(true).truncate(false).write(true).open(sibling(library, ".lock"))?;
    let _guard = Locked::try_new(lock)?;
    let mut saved = read(library)?;
    saved.optical.retain(|machine, _| known(*machine));
    match iso {
        Some(iso) => saved.optical.insert(id, iso),
        None => saved.optical.remove(&id),
    };
    craft_atomic::atomic_write(&sibling(library, ".media.json"), &serde_json::to_vec_pretty(&saved)?)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_saved_disc_survives_reopening_and_stays_out_of_the_inventory() {
        let dir = tempfile::tempdir().unwrap();
        let library = dir.path().join("lab.json");
        let (id, other, gone) = (MachineId::new_v4(), MachineId::new_v4(), MachineId::new_v4());
        let iso = dir.path().join("Installer.ISO");
        std::fs::write(&iso, b"disc").unwrap();
        assert_eq!(optical(&library, id).unwrap(), None);
        for bad in [dir.path().join("missing.iso"), dir.path().to_owned(), dir.path().join("lab.json")] {
            assert!(set_optical(&library, id, Some(&bad), |_| true).is_err(), "{}", bad.display());
        }
        assert!(!sibling(&library, ".media.json").exists());
        set_optical(&library, gone, Some(&iso), |_| true).unwrap();
        set_optical(&library, id, Some(&iso), |machine| machine != gone).unwrap();
        assert_eq!(optical(&library, id).unwrap(), Some(iso.clone()));
        assert_eq!(optical(&library, gone).unwrap(), None, "a removed machine's entry is dropped");
        assert_eq!(optical(&library, other).unwrap(), None);
        assert!(!library.exists(), "the inventory is never written");
        // The saved path is not trusted later: the caller checks it again before use.
        std::fs::remove_file(&iso).unwrap();
        assert!(check_iso(&optical(&library, id).unwrap().unwrap()).is_err());
        set_optical(&library, id, None, |_| true).unwrap();
        assert_eq!(optical(&library, id).unwrap(), None);
        std::fs::write(sibling(&library, ".media.json"), b"{\"version\":2,\"optical\":{}}").unwrap();
        assert!(optical(&library, id).is_err());
        assert!(set_optical(&library, id, None, |_| true).is_err());
    }
}
