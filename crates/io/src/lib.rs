//! The on-disk inventory and read-only appliance previews.
mod appliance;
pub mod catalog;
pub mod guided;
pub mod media;
pub mod osinfo;
pub mod storage;

use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};

pub use appliance::{Appliance, inspect};
use boxcraft_model::{Invalid, Library};
use directories::ProjectDirs;
use serde::{Deserialize, Serialize};
use thiserror::Error;

const VERSION: u32 = 2;
const MAX_LIBRARY: usize = 2 * 1024 * 1024;

#[derive(Debug, Error)]
pub enum Error {
    #[error("Cannot locate the application data directory. Supply --library PATH.")]
    NoDirectory,
    #[error("File operation failed ({0})")]
    File(#[from] io::Error),
    #[error("Invalid library JSON ({0})")]
    Json(#[from] serde_json::Error),
    #[error("Unsupported library version {0}")]
    Version(u32),
    #[error("Library exceeds 2 MiB")]
    Size,
    #[error("Library changed on disk. Reload before editing.")]
    Conflict,
    #[error(transparent)]
    Invalid(#[from] Invalid),
    #[error("Invalid OVF XML ({0})")]
    Xml(#[from] craft_xml::Error),
    #[error("{0}")]
    Appliance(&'static str),
    #[error("{0}")]
    Disk(String),
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Document {
    version: u32,
    library: Library,
}

pub fn library_path(path: Option<PathBuf>) -> Result<PathBuf, Error> {
    if let Some(path) = path {
        return Ok(path);
    }
    let dirs = ProjectDirs::from("ai", "storyteller", "BoxCraft").ok_or(Error::NoDirectory)?;
    Ok(dirs.data_local_dir().join("library.boxcraft.json"))
}

pub fn load(path: &Path) -> Result<Library, Error> {
    let file = match File::open(path) {
        Ok(file) => file,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(Library::default()),
        Err(err) => return Err(err.into()),
    };
    let mut bytes = Vec::new();
    file.take(MAX_LIBRARY as u64 + 1).read_to_end(&mut bytes)?;
    if bytes.len() > MAX_LIBRARY {
        return Err(Error::Size);
    }
    let doc: Document = serde_json::from_slice(&bytes)?;
    // Version 1 has no disk metadata. Upgrade only on a successful save.
    if doc.version != VERSION && !(doc.version == 1 && doc.library.machines.iter().all(|m| m.disk.is_none())) {
        return Err(Error::Version(doc.version));
    }
    doc.library.validate()?;
    Ok(doc.library)
}

/// Release the advisory lock explicitly. A concurrent child process can briefly
/// inherit the descriptor between fork and exec even when close-on-exec is set.
#[derive(Debug)]
struct Locked(File);

impl Locked {
    fn try_new(file: File) -> io::Result<Self> {
        file.try_lock().map_err(io::Error::from)?;
        Ok(Self(file))
    }
}

impl Drop for Locked {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}

/// Serialize writers on a stable sibling file, since atomic replacement changes
/// the inventory's inode. Compare inside the lock so a stale window cannot
/// overwrite a newer CLI edit.
pub fn save(path: &Path, previous: &Library, next: &Library) -> Result<(), Error> {
    save_prepared(path, previous, next, || Ok(()))
}

fn save_prepared(
    path: &Path,
    previous: &Library,
    next: &Library,
    prepare: impl FnOnce() -> Result<(), Error>,
) -> Result<(), Error> {
    next.validate()?;
    let bytes = serde_json::to_vec_pretty(&Document { version: VERSION, library: next.clone() })?;
    if bytes.len() > MAX_LIBRARY {
        return Err(Error::Size);
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut lock_name = path.as_os_str().to_owned();
    lock_name.push(".lock");
    let lock = File::options().create(true).truncate(false).write(true).open(lock_name)?;
    let _guard = Locked::try_new(lock)?;
    if load(path)? != *previous {
        return Err(Error::Conflict);
    }
    prepare()?;
    craft_atomic::atomic_write(path, &bytes)?;
    Ok(())
}

/// A bounded ISO 9660 label hint (ECMA-119 section 8). No mounting, traversal
/// or execution. UDF-only and unrecognized images can still be set up manually.
pub fn volume_id(path: &Path) -> Result<Option<String>, Error> {
    use std::io::{Seek, SeekFrom};
    if !path.is_file() || !path.extension().is_some_and(|s| s.eq_ignore_ascii_case("iso")) {
        return Err(Error::Appliance("Choose a regular .iso file"));
    }
    let mut file = File::open(path)?;
    file.seek(SeekFrom::Start(ISO_DESCRIPTOR_OFFSET))?;
    let Some(block) = iso_primary_descriptor(file)? else { return Ok(None) };
    let label = String::from_utf8_lossy(&block[40..72]);
    let label = label.trim_matches([' ', '\0']);
    Ok((!label.is_empty() && label.bytes().all(|b| b.is_ascii_graphic() || b == b' ')).then(|| label.to_owned()))
}

const ISO_BLOCK_BYTES: usize = 2048;
const ISO_DESCRIPTOR_OFFSET: u64 = 16 * ISO_BLOCK_BYTES as u64;
const ISO_DESCRIPTOR_COUNT: usize = 16;

/// Scan no more than the existing descriptor limit; the reader starts at sector 16.
fn iso_primary_descriptor(mut source: impl Read) -> io::Result<Option<[u8; ISO_BLOCK_BYTES]>> {
    let mut block = [0; ISO_BLOCK_BYTES];
    for _ in 0..ISO_DESCRIPTOR_COUNT {
        match source.read_exact(&mut block) {
            Err(err) if err.kind() == io::ErrorKind::UnexpectedEof => return Ok(None),
            result => result?,
        }
        if &block[1..7] != b"CD001\x01" || block[0] == 255 {
            return Ok(None);
        }
        if block[0] == 1 {
            return Ok(Some(block));
        }
    }
    Ok(None)
}
