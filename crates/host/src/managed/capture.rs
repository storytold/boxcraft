//! Record a running guest's network traffic as classic pcap for tcpdump and Wireshark. QEMU's
//! filter-dump has no file size limit, so it writes to a FIFO and a detached helper copies at most
//! CAPTURE_LIMIT bytes of it into captures/NAME.pcap in the private machine directory. The FIFO
//! beside the file exists exactly while the helper copies. No caller chooses a path.
use super::{Instance, execute, lock, log, text};
use crate::{CAPTURE_LIMIT, TrafficCapture};
use serde_json::json;
use std::{
    fs::{self, DirBuilder, File},
    io,
    os::unix::{
        fs::{DirBuilderExt, FileTypeExt, MetadataExt, PermissionsExt},
        process::CommandExt,
    },
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::Duration,
};

pub const DIR: &str = "captures";
/// With the per-file limit this bounds what one machine's captures can occupy.
pub const MAX_FILES: usize = 16;
const OBJECT: &str = "capture0";
// set -C refuses to replace a file. The spare descriptor is there because a background job of a
// non-interactive shell reads /dev/null. The helper ends with QEMU's dump, or at the limit.
const COPY: &str =
    "umask 077; set -C; exec 3<&0; (head -c \"$2\" >\"$1\"; rm -f \"$1.fifo\") <&3 3<&- >/dev/null 2>&1 &";

fn fifo(file: &Path) -> PathBuf {
    let mut name = file.as_os_str().to_owned();
    name.push(".fifo");
    name.into()
}

fn piped(file: &Path) -> bool {
    fifo(file).symlink_metadata().is_ok_and(|md| md.file_type().is_fifo())
}

/// The captures in a machine directory, oldest first. Only regular .pcap files are listed.
pub fn list(dir: &Path, running: bool) -> Result<Vec<TrafficCapture>, String> {
    let entries = match fs::read_dir(dir.join(DIR)) {
        Ok(entries) => entries,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(text(e)),
    };
    let mut found = Vec::new();
    for entry in entries {
        let entry = entry.map_err(text)?;
        // DirEntry metadata does not follow links.
        if let (Some(name), Ok(md)) = (entry.file_name().to_str(), entry.metadata())
            && md.is_file()
            && name.ends_with(".pcap")
        {
            let recording = running && piped(&entry.path());
            found.push(TrafficCapture { name: name.to_owned(), bytes: md.len(), recording });
        }
    }
    found.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(found)
}

/// Delete one finished capture. The name must be one that list returns, so it cannot leave the folder.
pub fn delete(dir: &Path, name: &str, running: bool) -> Result<(), String> {
    let capture = list(dir, running)?.into_iter().find(|c| c.name == name).ok_or("No capture with this name")?;
    if capture.recording {
        return Err("Stop the capture before deleting its file".into());
    }
    fs::remove_file(dir.join(DIR).join(capture.name)).map_err(text)
}

/// Start the helper that copies up to limit bytes from the pipe into a new private file.
fn copy(pipe: File, file: &Path, limit: u64) -> io::Result<()> {
    let status = Command::new("sh")
        .args(["-c", COPY, "sh"])
        .arg(file)
        .arg(limit.to_string())
        .stdin(Stdio::from(pipe))
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        // Ctrl+C in the terminal that started the capture must not end it.
        .process_group(0)
        .status()?;
    if status.success() { Ok(()) } else { Err(io::Error::other(format!("The capture helper stopped ({status})"))) }
}

fn file_name(stamp: &str) -> String {
    format!("{}.pcap", stamp.replace(' ', "T").replace(':', ""))
}

impl Instance {
    /// Record every frame the guest's adapter sends and receives from now on. Returns the file name.
    pub fn capture_start(&self) -> Result<String, String> {
        if !self.network || self.live {
            return Err("This session has no network adapter to capture".into());
        }
        let _lock = lock(&self.dir, "command.lock")?;
        let mut stream = self.monitor("commands").map_err(text)?;
        let folder = self.dir.join(DIR);
        match DirBuilder::new().mode(0o700).create(&folder) {
            Err(e) if e.kind() != io::ErrorKind::AlreadyExists => return Err(text(e)),
            _ => {}
        }
        let md = folder.symlink_metadata().map_err(text)?;
        if !md.is_dir() || md.uid() != self.dir.metadata().map_err(text)?.uid() {
            return Err(format!("Unexpected session entry {DIR}. Check the machine directory."));
        }
        fs::set_permissions(&folder, fs::Permissions::from_mode(0o700)).map_err(text)?;
        let existing = list(&self.dir, true)?;
        if existing.iter().any(|c| c.recording) {
            return Err("A capture is already running. Stop it first.".into());
        }
        if existing.len() >= MAX_FILES {
            return Err(format!("This machine already has {MAX_FILES} captures. Delete one first."));
        }
        let name = file_name(&log::stamp());
        let file = folder.join(&name);
        if file.symlink_metadata().is_ok() {
            return Err("A capture from this second exists. Try again.".into());
        }
        let pipe = fifo(&file);
        let path = pipe.to_str().ok_or("Use UTF-8 paths")?;
        let made = Command::new("mkfifo").args(["-m", "600"]).arg(&pipe).output().map_err(text)?;
        if !made.status.success() {
            return Err(format!("Cannot create the capture pipe. {}", String::from_utf8_lossy(&made.stderr).trim()));
        }
        // QEMU's open would wait for a reader, and opening only the read end would wait for a writer.
        let started = File::options().read(true).write(true).open(&pipe).and_then(|holder| {
            let reader = File::open(&pipe)?;
            // A capture that ended at its limit leaves QEMU's filter behind.
            let _ = execute(&mut stream, json!({"execute":"object-del","arguments":{"id":OBJECT}}));
            // QEMU has left the machine directory, so the path is absolute.
            execute(
                &mut stream,
                json!({"execute":"object-add","arguments":{"qom-type":"filter-dump","id":OBJECT,"netdev":"nat0","file":path}}),
            )?;
            drop(holder);
            copy(reader, &file, CAPTURE_LIMIT)
        });
        if let Err(error) = started {
            let _ = execute(&mut stream, json!({"execute":"object-del","arguments":{"id":OBJECT}}));
            let _ = fs::remove_file(&pipe);
            return Err(format!("The capture did not start. {error}"));
        }
        // The helper creates the file a moment after it is started.
        for _ in 0..50 {
            if file.exists() {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        log::record(&self.dir, &[], &format!("Traffic capture {name} started."));
        Ok(name)
    }

    /// Stop recording and wait until the helper has written the last packet.
    pub fn capture_stop(&self) -> Result<(), String> {
        let _lock = lock(&self.dir, "command.lock")?;
        let mut stream = self.monitor("commands").map_err(text)?;
        let active: Vec<_> = list(&self.dir, true)?
            .into_iter()
            .filter(|c| c.recording)
            .map(|c| self.dir.join(DIR).join(c.name))
            .collect();
        let removed = execute(&mut stream, json!({"execute":"object-del","arguments":{"id":OBJECT}}));
        if active.is_empty() {
            return removed.map(drop).map_err(|_| "No capture is running".into());
        }
        // The helper removes the pipe once it has copied everything QEMU wrote.
        for _ in 0..100 {
            if !active.iter().any(|file| piped(file)) {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        for file in &active {
            // Left only when the helper was killed.
            let _ = fs::remove_file(fifo(file));
        }
        log::record(&self.dir, &[], "Traffic capture stopped.");
        Ok(())
    }
}

#[test]
fn names_carry_the_utc_time_and_only_finished_listed_captures_can_be_deleted() {
    assert_eq!(file_name("2026-12-20 08:31:07Z"), "2026-12-20T083107Z.pcap");
    let home = tempfile::tempdir().unwrap();
    let dir = home.path();
    assert!(list(dir, true).unwrap().is_empty());
    let folder = dir.join(DIR);
    fs::create_dir(&folder).unwrap();
    fs::write(folder.join("b.pcap"), "12345").unwrap();
    fs::write(folder.join("a.pcap"), "1").unwrap();
    fs::write(folder.join("notes.txt"), "1").unwrap();
    fs::write(dir.join("outside.pcap"), "1").unwrap();
    std::os::unix::fs::symlink(dir.join("outside.pcap"), folder.join("link.pcap")).unwrap();
    assert!(Command::new("mkfifo").arg(folder.join("b.pcap.fifo")).status().unwrap().success());
    let names =
        |running| list(dir, running).unwrap().into_iter().map(|c| (c.name, c.bytes, c.recording)).collect::<Vec<_>>();
    assert_eq!(names(true), [("a.pcap".into(), 1, false), ("b.pcap".into(), 5, true)]);
    // A pipe left behind by a guest that is no longer running does not mean recording.
    assert_eq!(names(false)[1], ("b.pcap".into(), 5, false));
    for bad in ["../outside.pcap", "link.pcap", "notes.txt", "", "b.pcap.fifo"] {
        assert!(delete(dir, bad, true).is_err(), "{bad}");
    }
    assert!(delete(dir, "b.pcap", true).unwrap_err().contains("Stop the capture"));
    delete(dir, "a.pcap", true).unwrap();
    delete(dir, "b.pcap", false).unwrap();
    assert!(dir.join("outside.pcap").exists() && list(dir, true).unwrap().is_empty());
}

#[test]
// Opening a FIFO for reading and writing at once is Linux behavior. Capture is a Linux disk-guest feature.
#[cfg(target_os = "linux")]
fn the_helper_stops_at_the_limit_keeps_the_file_private_and_removes_its_pipe() {
    use std::io::Write;
    let home = tempfile::tempdir().unwrap();
    let file = home.path().join("x.pcap");
    let run = |bytes: usize, limit: u64| {
        let pipe = fifo(&file);
        assert!(Command::new("mkfifo").arg(&pipe).status().unwrap().success());
        let mut writer = File::options().read(true).write(true).open(&pipe).unwrap();
        copy(File::open(&pipe).unwrap(), &file, limit).unwrap();
        // Stands in for QEMU, which sees a write error once the helper has gone.
        let _ = writer.write_all(&vec![7; bytes]);
        drop(writer);
        for _ in 0..500 {
            if !piped(&file) {
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        panic!("the helper never finished");
    };
    run(100, 4096);
    let md = file.metadata().unwrap();
    assert_eq!((md.len(), md.mode() & 0o777), (100, 0o600));
    // An existing capture is never replaced.
    run(50, 4096);
    assert_eq!(file.metadata().unwrap().len(), 100);
    fs::remove_file(&file).unwrap();
    run(20_000, 4096);
    assert_eq!(file.metadata().unwrap().len(), 4096);
}
