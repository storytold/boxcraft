//! The file system calls that differ between the hosts QCOW2 storage runs on.
use super::Error;
use std::fs::{self, File, Metadata};
use std::io;
use std::path::Path;

/// Identity, size and times of a file, to notice that it was edited or replaced.
#[derive(Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(super) struct FileStamp {
    pub length: u64,
    identity: [u64; 2],
    times: [i64; 4],
}

/// Replace `target` with the finished staging file. The file under `target` may be open here.
pub(super) fn replace(stage: tempfile::TempPath, target: &Path) -> io::Result<()> {
    // std's rename replaces a file that is still open on Windows too, which MoveFileEx refuses.
    fs::rename(&stage, target)?;
    // The name is gone, so there is nothing left to delete.
    let _ = stage.keep();
    Ok(())
}

#[cfg(all(unix, test))]
pub(super) use unix::sparse_copy;
#[cfg(unix)]
pub(super) use unix::{
    Folder, copy_image, create_dir, create_new, flush, free_bytes, is_fifo, is_socket, open_source, owned, plain,
    private, rename_new, restrict, stage_dir, stamp, sync_dir, unlinked,
};
#[cfg(windows)]
pub(super) use windows::{
    Folder, copy_image, create_dir, create_new, flush, free_bytes, is_fifo, is_socket, open_source, owned, plain,
    private, rename_new, restrict, stage_dir, stamp, sync_dir, unlinked,
};

#[cfg(unix)]
mod unix {
    use super::{Error, File, FileStamp, Metadata, Path, fs, io};
    use rustix::fs::{Mode, OFlags, SeekFrom, open, openat, seek, statat, statvfs};
    use rustix::io::Errno;
    use std::os::unix::fs::{DirBuilderExt, FileExt, FileTypeExt, MetadataExt, OpenOptionsExt, PermissionsExt};

    const GIB: u64 = 1024 * 1024 * 1024;

    pub fn stamp(md: &Metadata) -> FileStamp {
        FileStamp {
            length: md.len(),
            identity: [md.dev(), md.ino()],
            times: [md.ctime(), md.ctime_nsec(), md.mtime(), md.mtime_nsec()],
        }
    }
    pub fn owned(md: &Metadata) -> bool {
        md.uid() == rustix::process::geteuid().as_raw()
    }
    /// Owned by this user with no access for anyone else.
    pub fn private(md: &Metadata) -> bool {
        owned(md) && md.mode() & 0o077 == 0
    }
    pub fn unlinked(md: &Metadata) -> bool {
        md.nlink() == 1
    }
    pub fn is_socket(md: &Metadata) -> bool {
        md.file_type().is_socket()
    }
    pub fn is_fifo(md: &Metadata) -> bool {
        md.file_type().is_fifo()
    }
    pub fn create_dir(path: &Path) -> io::Result<()> {
        fs::DirBuilder::new().mode(0o700).create(path)
    }
    pub fn stage_dir(parent: &Path, prefix: &str) -> io::Result<tempfile::TempDir> {
        tempfile::Builder::new().prefix(prefix).permissions(fs::Permissions::from_mode(0o700)).tempdir_in(parent)
    }
    pub fn create_new(path: &Path) -> io::Result<File> {
        File::options().create_new(true).write(true).mode(0o600).open(path)
    }
    /// Take a file another program wrote away from group and others, and flush it.
    pub fn restrict(path: &Path) -> io::Result<()> {
        let file = File::open(path)?;
        file.set_permissions(fs::Permissions::from_mode(0o600))?;
        file.sync_all()
    }
    pub fn flush(path: &Path) -> io::Result<()> {
        File::open(path)?.sync_all()
    }
    pub fn sync_dir(path: &Path) -> io::Result<()> {
        File::open(path)?.sync_all()
    }
    /// A canonical path in the form other programs take.
    pub fn plain(path: std::path::PathBuf) -> std::path::PathBuf {
        path
    }
    pub fn free_bytes(path: &Path) -> io::Result<u64> {
        let stat = statvfs(path)?;
        Ok(stat.f_bavail.saturating_mul(stat.f_frsize))
    }
    /// Rename without replacing anything.
    pub fn rename_new(from: &Path, to: &Path) -> io::Result<()> {
        #[cfg(target_os = "linux")]
        return Ok(rustix::fs::renameat_with(
            rustix::fs::CWD,
            from,
            rustix::fs::CWD,
            to,
            rustix::fs::RenameFlags::NOREPLACE,
        )?);
        // shortcut: checked, then renamed, so another writer could take the name in between. Only
        // BoxCraft writes these private folders. Use renamex_np if that ever changes.
        #[cfg(not(target_os = "linux"))]
        match fs::symlink_metadata(to) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => fs::rename(from, to),
            Err(e) => Err(e),
            Ok(_) => Err(io::ErrorKind::AlreadyExists.into()),
        }
    }
    const SOURCE: OFlags = OFlags::RDONLY.union(OFlags::CLOEXEC).union(OFlags::NOFOLLOW).union(OFlags::NONBLOCK);
    /// Open a file the user chose, never through a link and never waiting on a pipe.
    pub fn open_source(path: &Path) -> io::Result<File> {
        Ok(File::from(open(path, SOURCE, Mode::empty())?))
    }
    /// A folder held open, so the files of one machine are all looked up in the same place.
    pub struct Folder(rustix::fd::OwnedFd);
    impl Folder {
        pub fn open(path: &Path) -> io::Result<Self> {
            let flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
            Ok(Self(open(path, flags, Mode::empty())?))
        }
        pub fn file(&self, name: &std::ffi::OsStr) -> io::Result<File> {
            Ok(File::from(openat(&self.0, name, SOURCE, Mode::empty())?))
        }
        pub fn has(&self, name: &std::ffi::OsStr) -> bool {
            statat(&self.0, name, rustix::fs::AtFlags::SYMLINK_NOFOLLOW).is_ok()
        }
    }

    /// Visit allocated data ranges without retaining an unbounded extent list.
    fn extents(src: &File, length: u64, mut visit: impl FnMut(u64, u64) -> Result<(), Error>) -> Result<u64, Error> {
        let mut offset = 0;
        let mut total = 0;
        while offset < length {
            let start = match seek(src, SeekFrom::Data(offset)) {
                Ok(data) => data,
                Err(Errno::NXIO) => break, // trailing hole
                Err(e) => return Err(Error::Disk(format!("Cannot locate sparse image data ({e})"))),
            };
            let end = seek(src, SeekFrom::Hole(start))
                .map_err(|e| Error::Disk(format!("Cannot locate sparse image holes ({e})")))?;
            if start < offset || end <= start || end > length {
                return Err(Error::Disk("Invalid or changing disk extent".into()));
            }
            visit(start, end)?;
            total += end - start;
            offset = end;
        }
        Ok(total)
    }

    pub(in super::super) fn sparse_copy(dir: &Path, src: &File, dst: &File) -> Result<(), Error> {
        let length = src.metadata()?.len();
        let size = extents(src, length, |_, _| Ok(()))?;
        super::super::free_space(dir, size.saturating_add(GIB))?;
        dst.set_len(0)?;
        dst.set_len(length)?;
        let mut buf = vec![0; 256 * 1024];
        let mut remaining = size;
        extents(src, length, |mut start, end| {
            remaining = remaining
                .checked_sub(end - start)
                .ok_or_else(|| Error::Disk("Disk changed during snapshot preparation".into()))?;
            while start < end {
                let count = (end - start).min(buf.len() as u64) as usize;
                let block = &mut buf[..count];
                src.read_exact_at(block, start)?;
                // Some filesystems report holes as data. Retain zero ranges
                // as holes even when the extent map is conservative.
                if block.iter().any(|&b| b != 0) {
                    dst.write_all_at(block, start)?;
                }
                start += count as u64;
            }
            Ok(())
        })?;
        if remaining != 0 {
            return Err(Error::Disk("Disk changed during snapshot preparation".into()));
        }
        Ok(())
    }

    /// A private working copy of an image in `dir`: a reflink where the file system has one, else its data ranges.
    pub fn copy_image(dir: &Path, src: &File, dst: &File) -> Result<(), Error> {
        #[cfg(target_os = "linux")]
        match rustix::fs::ioctl_ficlone(dst, src) {
            Ok(()) => return Ok(()),
            Err(Errno::NOTSUP | Errno::NOTTY | Errno::INVAL | Errno::XDEV | Errno::NOSYS) => {}
            Err(e) => return Err(io::Error::from(e).into()),
        }
        sparse_copy(dir, src, dst)
    }
}

#[cfg(windows)]
mod windows {
    use super::{Error, File, FileStamp, Metadata, Path, fs, io};
    use std::os::windows::fs::MetadataExt;
    use std::path::PathBuf;

    const GIB: u64 = 1024 * 1024 * 1024;

    pub fn stamp(md: &Metadata) -> FileStamp {
        FileStamp {
            length: md.len(),
            identity: [0; 2],
            times: [md.creation_time() as i64, md.last_write_time() as i64, 0, 0],
        }
    }
    // shortcut: no owner or ACL check, as for Hyper-V disks. The machine folders inherit the permissions
    // of the library's folder, so keep the library in a private folder. Add an ACL check for shared computers.
    pub fn owned(_: &Metadata) -> bool {
        true
    }
    pub fn private(_: &Metadata) -> bool {
        true
    }
    pub fn unlinked(_: &Metadata) -> bool {
        true
    }
    /// A Windows socket is a file with a reparse point that is not a link.
    pub fn is_socket(md: &Metadata) -> bool {
        md.is_file() && md.file_attributes() & 0x400 != 0
    }
    pub fn is_fifo(_: &Metadata) -> bool {
        false
    }
    pub fn create_dir(path: &Path) -> io::Result<()> {
        fs::create_dir(path)
    }
    pub fn stage_dir(parent: &Path, prefix: &str) -> io::Result<tempfile::TempDir> {
        tempfile::Builder::new().prefix(prefix).tempdir_in(parent)
    }
    pub fn create_new(path: &Path) -> io::Result<File> {
        File::options().create_new(true).write(true).open(path)
    }
    pub fn restrict(path: &Path) -> io::Result<()> {
        flush(path)
    }
    /// Windows flushes only through a handle that may write.
    pub fn flush(path: &Path) -> io::Result<()> {
        File::options().write(true).open(path)?.sync_all()
    }
    /// Windows has no handle to flush a folder through. NTFS journals the rename itself.
    pub fn sync_dir(_: &Path) -> io::Result<()> {
        Ok(())
    }
    /// A canonical path without the `\\?\` prefix, which qemu-img and .NET do not take.
    pub fn plain(path: PathBuf) -> PathBuf {
        match path.to_str().and_then(|text| text.strip_prefix(r"\\?\")) {
            Some(rest) if rest.as_bytes().get(1) == Some(&b':') => rest.into(),
            _ => path,
        }
    }
    /// Free bytes on the volume of `path`, asked of PowerShell because this crate forbids unsafe code.
    pub fn free_bytes(path: &Path) -> io::Result<u64> {
        use std::os::windows::process::CommandExt;
        let root = std::env::var_os("SystemRoot").ok_or_else(|| io::Error::other("SystemRoot is unavailable"))?;
        let output = std::process::Command::new(PathBuf::from(root).join(r"System32\WindowsPowerShell\v1.0\powershell.exe"))
            .creation_flags(0x08000000) // CREATE_NO_WINDOW
            // The path travels as data, never as PowerShell code.
            .args(["-NoLogo", "-NoProfile", "-NonInteractive", "-Command"])
            .arg("$ErrorActionPreference = 'Stop'; [System.IO.DriveInfo]::new([System.IO.Path]::GetPathRoot($env:BOXCRAFT_FOLDER)).AvailableFreeSpace")
            .env("BOXCRAFT_FOLDER", plain(std::path::absolute(path)?))
            .stdin(std::process::Stdio::null())
            .output()?;
        String::from_utf8_lossy(&output.stdout)
            .trim()
            .parse()
            .map_err(|_| io::Error::other("Cannot read the free space of the library's drive"))
    }
    // shortcut: checked, then renamed, so another writer could take the name in between. Only
    // BoxCraft writes these folders.
    pub fn rename_new(from: &Path, to: &Path) -> io::Result<()> {
        match fs::symlink_metadata(to) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => fs::rename(from, to),
            Err(e) => Err(e),
            Ok(_) => Err(io::ErrorKind::AlreadyExists.into()),
        }
    }
    /// Open a file the user chose, never through a link.
    pub fn open_source(path: &Path) -> io::Result<File> {
        if !fs::symlink_metadata(path)?.is_file() {
            return Err(io::Error::other("Expected a regular file, not a link"));
        }
        File::open(path)
    }
    pub struct Folder(PathBuf);
    impl Folder {
        pub fn open(path: &Path) -> io::Result<Self> {
            if !fs::symlink_metadata(path)?.is_dir() {
                return Err(io::Error::other("Expected a real folder, not a link"));
            }
            Ok(Self(path.to_path_buf()))
        }
        pub fn file(&self, name: &std::ffi::OsStr) -> io::Result<File> {
            open_source(&self.0.join(name))
        }
        pub fn has(&self, name: &std::ffi::OsStr) -> bool {
            fs::symlink_metadata(self.0.join(name)).is_ok()
        }
    }
    /// A private working copy of an image in `dir`.
    pub fn copy_image(dir: &Path, mut src: &File, mut dst: &File) -> Result<(), Error> {
        super::super::free_space(dir, src.metadata()?.len().saturating_add(GIB))?;
        dst.set_len(0)?;
        io::copy(&mut src, &mut dst)?;
        Ok(())
    }
}
