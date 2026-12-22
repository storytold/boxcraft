//! One guest serial port for a disk boot. The target is either a capped log file or a Unix
//! socket, both inside the private machine directory. Nothing here listens on the network.
//! Guided setup keeps its own `install.log` and never reaches this module.
use super::checked_path;
use boxcraft_model::Serial;
use std::{
    fs::{self, File},
    io::{self, Read},
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

pub(super) const NAME: &str = "serial.log";
const OLD: &str = "serial.log.1";
const FIFO: &str = "serial.fifo";
pub const SOCKET: &str = "serial";
/// Each of the two log files stops at this size. Keep it equal to the number in `DRAIN`.
const CAP: u64 = 1024 * 1024;
const TAIL: usize = 64 * 1024;

// QEMU's file backend has no size limit, so QEMU writes to a FIFO and this detached helper copies
// it into a file it replaces at 1 MiB. It ends when QEMU closes the FIFO. Copying one `dd` block
// at a time flushes each write to `serial.log` while QEMU holds the FIFO open (unlike `head -c`,
// whose stdio buffer hides output until the FIFO closes or fills), and writing via open descriptor
// 4 isolates each helper from a later boot rotating `serial.log`. A background job of a
// non-interactive shell reads /dev/null, hence the spare descriptor.
const DRAIN: &str = "umask 077; exec 3<&0; (exec 4>serial.log; s=0; while :; do b=$((1048576 - s)); if [ \"$b\" -le 0 ]; then mv -f serial.log serial.log.1; exec 4>serial.log; s=0; b=1048576; fi; [ \"$b\" -gt 65536 ] && b=65536; n=$(($(dd bs=\"$b\" count=1 2>/dev/null | tee -a /dev/fd/4 | wc -c) + 0)); [ \"$n\" -le 0 ] && break; s=$((s + n)); done) <&3 3<&- >/dev/null 2>&1 &";

pub(super) fn args(port: Serial) -> &'static [&'static str] {
    match port {
        Serial::Off => &[],
        // Write-only, so the guest's output never comes back as its input.
        Serial::Log => &["-chardev", "file,id=serial0,path=serial.fifo", "-serial", "chardev:serial0"],
        // QEMU serves one client at a time. A second one waits until the first disconnects.
        Serial::Socket => {
            &["-chardev", "socket,id=serial0,path=serial,server=on,wait=off", "-serial", "chardev:serial0"]
        }
    }
}

/// Remove endpoints left by an earlier start and, for a log, create the FIFO QEMU will write to.
/// Returns its read end. Call with the startup lease held, before QEMU starts.
pub(super) fn prepare(dir: &Path, port: Serial) -> Result<Option<File>, String> {
    let text = |e: io::Error| e.to_string();
    let fifo = dir.join(FIFO);
    match fifo.symlink_metadata() {
        #[cfg(unix)]
        Ok(md) if std::os::unix::fs::FileTypeExt::is_fifo(&md.file_type()) => fs::remove_file(&fifo).map_err(text)?,
        Ok(_) => return Err(format!("Unexpected session entry {FIFO}. Check the machine directory.")),
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(text(e)),
    }
    let socket = checked_path(dir, SOCKET, true).map_err(text)?;
    if socket.symlink_metadata().is_ok() {
        fs::remove_file(socket).map_err(text)?;
    }
    if port != Serial::Log {
        return Ok(None);
    }
    let (log, old) = (checked_path(dir, NAME, false).map_err(text)?, checked_path(dir, OLD, false).map_err(text)?);
    // Keep the end of the previous boot as the older file.
    if log.metadata().is_ok_and(|md| md.len() > 0) {
        fs::rename(&log, old).map_err(text)?;
    }
    if cfg!(windows) {
        return Err("A serial log needs a Linux or macOS host. Choose a socket or turn the serial port off.".into());
    }
    let made = Command::new("mkfifo").args(["-m", "600", FIFO]).current_dir(dir).output().map_err(text)?;
    if !made.status.success() {
        return Err(format!("Cannot create the serial log pipe. {}", String::from_utf8_lossy(&made.stderr).trim()));
    }
    // Opening only the read end would wait for a writer, so hold one for a moment.
    let writer = File::options().read(true).write(true).open(&fifo).map_err(text)?;
    let reader = File::open(&fifo).map_err(text)?;
    drop(writer);
    Ok(Some(reader))
}

/// Start the helper that copies the FIFO into the capped log. It outlives this process.
pub(super) fn drain(dir: &Path, pipe: File) -> io::Result<()> {
    let mut sh = Command::new("sh");
    // Ctrl+C in the terminal that started the guest must not stop its log.
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut sh, 0);
    let status = sh
        .args(["-c", DRAIN])
        .current_dir(dir)
        .stdin(Stdio::from(pipe))
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()?;
    if status.success() { Ok(()) } else { Err(io::Error::other(format!("The serial log helper stopped ({status})"))) }
}

/// The last 64 KiB the guest wrote, previous boot first. The guest chooses these bytes, so every
/// control character except newline and tab is dropped before they reach a terminal or the desktop.
pub fn read(dir: &Path) -> Result<String, String> {
    let mut data = Vec::new();
    for name in [OLD, NAME] {
        match checked_path(dir, name, false).and_then(File::open) {
            Ok(file) => drop(file.take(CAP).read_to_end(&mut data).map_err(|e| e.to_string())?),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.to_string()),
        }
    }
    let tail = &data[data.len().saturating_sub(TAIL)..];
    Ok(String::from_utf8_lossy(tail).chars().filter(|c| !c.is_control() || matches!(c, '\n' | '\t')).collect())
}

/// Where a local tool connects while the guest runs. The path can exceed what a socket address
/// holds, in which case the tool has to connect from inside the folder.
pub fn socket(dir: &Path) -> PathBuf {
    dir.join(SOCKET)
}

#[test]
fn each_target_stays_in_the_machine_folder_and_none_listens_on_the_network() {
    assert!(args(Serial::Off).is_empty());
    for port in [Serial::Log, Serial::Socket] {
        let line = args(port).join(" ");
        assert!(line.contains("-serial chardev:serial0") && line.contains("path=serial"), "{line}");
        assert!(!line.contains('/') && !["tcp", "telnet", "udp", "host=", "port="].iter().any(|n| line.contains(n)));
    }
}

#[cfg(unix)]
#[test]
fn the_log_is_capped_keeps_the_previous_boot_and_strips_terminal_control() {
    use std::io::Write;
    let home = tempfile::tempdir().unwrap();
    let dir = home.path();
    assert_eq!(read(dir).unwrap(), "");
    assert!(prepare(dir, Serial::Off).unwrap().is_none() && prepare(dir, Serial::Socket).unwrap().is_none());

    let boot = |bytes: &[u8], end: &str| {
        let pipe = prepare(dir, Serial::Log).unwrap().unwrap();
        // Stands in for QEMU, which holds the FIFO open until it exits.
        let mut guest = File::options().write(true).open(dir.join(FIFO)).unwrap();
        drain(dir, pipe).unwrap();
        guest.write_all(bytes).unwrap();
        drop(guest);
        // The helper ends at end of input. Wait for it to let go of the folder.
        for _ in 0..500 {
            if read(dir).unwrap().ends_with(end) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        panic!("the helper never wrote the end of the output");
    };
    boot(b"first \x1b[31mboot\r\n\x07one\n", "one\n");
    assert_eq!(read(dir).unwrap(), "first [31mboot\none\n");
    let mut flood = vec![b'x'; 2 * CAP as usize + 4096];
    flood.extend_from_slice(b"\ntwo\n");
    boot(&flood, "two\n");
    let sizes = [NAME, OLD].map(|name| dir.join(name).metadata().unwrap().len());
    assert!(sizes.iter().all(|size| *size <= CAP), "{sizes:?}");
    let text = read(dir).unwrap();
    assert!(text.len() <= TAIL && !text.contains("first"), "{}", text.len());
    boot(b"three\n", "three\n");
    assert!(read(dir).unwrap().ends_with("xxxx\ntwo\nthree\n"));

    // A stale endpoint of the wrong kind, or a linked log, stops the start instead of being followed.
    fs::remove_file(dir.join(NAME)).unwrap();
    std::os::unix::fs::symlink("/etc/hostname", dir.join(NAME)).unwrap();
    assert!(read(dir).is_err() && prepare(dir, Serial::Log).is_err());
    fs::write(dir.join(FIFO), b"").unwrap();
    assert!(prepare(dir, Serial::Off).is_err());
}

#[cfg(unix)]
#[test]
fn the_log_is_readable_while_the_guest_holds_the_pipe_open() {
    use std::io::Write;
    let home = tempfile::tempdir().unwrap();
    let dir = home.path();
    let pipe = prepare(dir, Serial::Log).unwrap().unwrap();
    // Keep the writer open, as a running QEMU process does until power-off.
    let mut guest = File::options().write(true).open(dir.join(FIFO)).unwrap();
    drain(dir, pipe).unwrap();
    guest.write_all(b"live line\n").unwrap();
    let mut seen = false;
    for _ in 0..250 {
        if read(dir).unwrap().contains("live line\n") {
            seen = true;
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert!(seen, "serial log stayed empty while the FIFO writer remained open");
    drop(guest);
}
