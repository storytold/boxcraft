//! QMP on child stdio and the raw framebuffer subset of RFB 3.8 on a private Unix socket.
use super::{Console, Control, Frame, Notice};
use crate::live::LiveSession;
use boxcraft_model::Clipboard;
use serde_json::{Value, json};
use std::{
    io::{self, BufRead, BufReader, Read, Write},
    os::unix::net::UnixStream,
    path::Path,
    process::{Command, Stdio},
    sync::{Arc, Mutex, mpsc},
    thread,
    time::Duration,
};

pub(crate) fn launch(mut cmd: Command) -> io::Result<LiveSession> {
    let dir = tempfile::Builder::new()
        .prefix("boxcraft-")
        .permissions(std::os::unix::fs::PermissionsExt::from_mode(0o700))
        .tempdir_in("/tmp")?;
    let socket = dir.path().join("screen");
    let mut child = cmd
        .args(["-S", "-qmp", "stdio", "-vnc"])
        .arg(format!("unix:{}", socket.display()))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    let input = child.stdin.take().expect("piped");
    let output = child.stdout.take().expect("piped");
    let console = attach(input, output, move || connect(&socket), dir, None, Clipboard::default());
    Ok(LiveSession::local(child, Some(console)))
}

/// Both ephemeral stdio and reconnectable QMP use the same display and control loop.
/// Keep the private directory or the exclusive console lease until the writer exits.
pub(crate) fn attach(
    mut input: impl Write + Send + 'static,
    output: impl Read + Send + 'static,
    open: impl FnOnce() -> io::Result<UnixStream> + Send + 'static,
    guard: impl Send + 'static,
    initial: Option<Notice>,
    clipboard: Clipboard,
) -> Console {
    let (tx, rx) = mpsc::sync_channel(1024);
    let (events, feed) = mpsc::channel();
    let frame = Arc::new(Mutex::new(None));
    let paste = Arc::new(Mutex::new(None));
    let console = Console { tx, events: feed, frame: frame.clone(), paste: paste.clone() };
    let notify = events.clone();
    thread::spawn(move || {
        for line in BufReader::new(output).lines().map_while(Result::ok) {
            let Ok(v) = serde_json::from_str::<Value>(&line) else { continue };
            let event = if let Some(err) = v["error"]["desc"].as_str() {
                Notice::Error(err.to_owned())
            } else if v.get("return").is_some() {
                match v["id"].as_str() {
                    Some("eject") => Notice::Message("Ejected installer media".into()),
                    Some("link-up") => Notice::Message("Network connected".into()),
                    Some("link-down") => Notice::Message("Network disconnected".into()),
                    _ => continue,
                }
            } else {
                match v["event"].as_str() {
                    Some("STOP") => Notice::Paused,
                    Some("RESUME") => Notice::Running,
                    Some("RESET") => Notice::Message("Guest reset".into()),
                    Some("POWERDOWN") => Notice::Message("Power button sent. Waiting for guest shutdown…".into()),
                    Some("SHUTDOWN") => Notice::Message("Guest shutting down…".into()),
                    _ => continue,
                }
            };
            if notify.send(event).is_err() {
                break;
            }
        }
    });
    thread::spawn(move || {
        let _guard = guard;
        let result = (|| -> io::Result<()> {
            if initial.is_none() {
                writeln!(input, "{}", json!({"execute":"qmp_capabilities"}))?;
            }
            let mut display = open()?;
            let (width, height) = handshake(&mut display, clipboard.to_host)?;
            let reader = display.try_clone()?;
            let feedback = events.clone();
            // Both threads write to the display. A long clipboard message must not interleave.
            let gate = Arc::new(Mutex::new(()));
            let turn = gate.clone();
            thread::spawn(move || {
                if let Err(e) = receive(reader, width, height, Some(frame), Some(&feedback), &turn, clipboard.to_host) {
                    let _ = feedback.send(Notice::Error(format!("Display closed ({e})")));
                }
            });
            if let Some(status) = initial {
                let _ = events.send(status);
            } else {
                writeln!(input, "{}", json!({"execute":"cont"}))?;
            }
            while let Ok(cmd) = rx.recv() {
                use Control::*;
                let request = match cmd {
                    Key(sym, down) => {
                        let mut msg = [4, down as u8, 0, 0, 0, 0, 0, 0];
                        msg[4..].copy_from_slice(&sym.to_be_bytes());
                        display.write_all(&msg)?;
                        continue;
                    }
                    Pointer(x, y, buttons) => {
                        let [a, b] = x.to_be_bytes();
                        let [c, d] = y.to_be_bytes();
                        display.write_all(&[5, buttons, a, b, c, d])?;
                        continue;
                    }
                    Resize(w, h) => {
                        match resize_request(w, h) {
                            Some(msg) => display.write_all(&msg)?,
                            None => {
                                let _ = events
                                    .send(Notice::Error("That console size is outside the display limits".into()));
                            }
                        }
                        continue;
                    }
                    CtrlAltDel => {
                        json!({"execute":"send-key","arguments":{"keys":[{"type":"qcode","data":"ctrl"},{"type":"qcode","data":"alt"},{"type":"qcode","data":"delete"}]}})
                    }
                    Pause => json!({"execute":"stop"}),
                    Resume => json!({"execute":"cont"}),
                    Shutdown => json!({"execute":"system_powerdown"}),
                    Reset => json!({"execute":"system_reset"}),
                    PowerOff => json!({"execute":"quit"}),
                    Paste => {
                        let text = paste.lock().ok().and_then(|mut slot| slot.take());
                        // The machine's choice is enforced here, not only by the client.
                        if let Some(text) = text.filter(|_| clipboard.to_guest) {
                            let mut msg = vec![6, 0, 0, 0];
                            msg.extend((text.len() as u32).to_be_bytes());
                            msg.extend(text.as_bytes());
                            let _turn = gate.lock();
                            display.write_all(&msg)?;
                        }
                        continue;
                    }
                    Eject => eject(),
                    Link(up) => link(up),
                };
                writeln!(input, "{request}")?;
            }
            let _ = display.shutdown(std::net::Shutdown::Both);
            Ok(())
        })();
        if let Err(e) = result {
            let _ = events.send(Notice::Error(format!("Console connection failed ({e})")));
        }
    });
    console
}

pub(crate) fn eject() -> Value {
    json!({"execute":"eject","arguments":{"device":"optical2"},"id":"eject"})
}
pub(crate) fn eject_floppy() -> Value {
    json!({"execute":"eject","arguments":{"device":"floppy0","force":true},"id":"floppy"})
}
pub(crate) fn insert_floppy(file: &str, writable: bool) -> Value {
    let mode = if writable { "read-write" } else { "read-only" };
    json!({"execute":"blockdev-change-medium","id":"floppy",
        "arguments":{"device":"floppy0","filename":file,"format":"raw","read-only-mode":mode}})
}
pub(crate) fn link(up: bool) -> Value {
    json!({"execute":"set_link","arguments":{"name":"nic0","up":up},"id":if up{"link-up"}else{"link-down"}})
}

fn connect(path: &Path) -> io::Result<UnixStream> {
    for _ in 0..250 {
        if let Ok(s) = UnixStream::connect(path) {
            s.set_read_timeout(Some(Duration::from_secs(8)))?;
            s.set_write_timeout(Some(Duration::from_secs(2)))?;
            return Ok(s);
        }
        thread::sleep(Duration::from_millis(20));
    }
    Err(io::Error::new(io::ErrorKind::TimedOut, "QEMU display unavailable"))
}

fn bytes<const N: usize>(s: &mut impl Read) -> io::Result<[u8; N]> {
    let mut buf = [0; N];
    s.read_exact(&mut buf)?;
    Ok(buf)
}
fn word(s: &mut impl Read) -> io::Result<usize> {
    Ok(u16::from_be_bytes(bytes(s)?) as usize)
}
fn check(valid: bool) -> io::Result<()> {
    if valid { Ok(()) } else { Err(io::Error::new(io::ErrorKind::InvalidData, "Unsupported QEMU display response")) }
}
fn skip_string(s: &mut impl Read) -> io::Result<()> {
    let len = u32::from_be_bytes(bytes(s)?) as usize;
    check(len <= 1024 * 1024)?;
    s.read_exact(&mut vec![0; len])
}
fn handshake(s: &mut UnixStream, clipboard: bool) -> io::Result<(usize, usize)> {
    let version = b"RFB 003.008\n";
    check(bytes::<12>(s)? == *version)?;
    s.write_all(version)?;
    // This endpoint is created by this child only and must offer exactly None.
    check(bytes::<2>(s)? == [1, 1])?;
    s.write_all(&[1])?;
    check(bytes::<4>(s)? == [0; 4])?;
    // All viewers are shared. A separate lease controls who can send input.
    s.write_all(&[1])?;
    let w = word(s)?;
    let h = word(s)?;
    bytes::<16>(s)?;
    skip_string(s)?;
    s.write_all(&[0, 0, 0, 0, 32, 24, 0, 1, 0, 255, 0, 255, 0, 255, 0, 8, 16, 0, 0, 0])?;
    // Raw, DesktopSize (-223) and ExtendedDesktopSize (-308). No compressed or cursor extensions. QEMU only
    // reports guest clipboard text to a viewer that asks for its extended clipboard (0xC0A1E5CE).
    let mut encodings = vec![2, 0, 0, 3, 0, 0, 0, 0, 255, 255, 255, 33, 255, 255, 254, 204];
    if clipboard {
        encodings[3] = 4;
        encodings.extend([0xc0, 0xa1, 0xe5, 0xce]);
    }
    s.write_all(&encodings)?;
    s.set_read_timeout(None)?;
    Ok((w, h))
}
fn fits(width: usize, height: usize) -> bool {
    width > 0 && height > 0 && width <= 8192 && height <= 8192 && width * height <= 16_777_216
}
fn canvas(width: usize, height: usize) -> io::Result<Frame> {
    check(fits(width, height))?;
    Ok(Frame { width, height, pixels: vec![0; width * height * 4] })
}
/// RFB SetDesktopSize for one screen, or nothing for a size the reader would refuse to draw.
fn resize_request(w: u16, h: u16) -> Option<[u8; 24]> {
    let mut msg = [0; 24];
    msg[0] = 251;
    msg[6] = 1;
    for at in [2, 16] {
        msg[at..at + 2].copy_from_slice(&w.to_be_bytes());
        msg[at + 2..at + 4].copy_from_slice(&h.to_be_bytes());
    }
    fits(w as usize, h as usize).then_some(msg)
}

/// Read a full non-incremental frame without opening an input or control channel.
pub(crate) fn capture(mut display: UnixStream) -> io::Result<Frame> {
    let (w, h) = handshake(&mut display, false)?;
    display.set_read_timeout(Some(Duration::from_secs(8)))?;
    receive(display, w, h, None, None, &Mutex::new(()), false)
}

enum Cut {
    Ignore,
    Request,
    Tell(Notice),
}

/// One extended clipboard message from QEMU: flags, then for a provide the deflated
/// length-prefixed text. Text is the only format read and oversized text is refused whole.
fn guest_cut(data: &[u8]) -> Cut {
    const TEXT: u32 = 1;
    const CAPS: u32 = 1 << 24;
    const NOTIFY: u32 = 1 << 27;
    const PROVIDE: u32 = 1 << 28;
    let Some((flags, packed)) = data.split_first_chunk::<4>() else { return Cut::Ignore };
    let flags = u32::from_be_bytes(*flags);
    if flags & CAPS != 0 || flags & TEXT == 0 {
        return Cut::Ignore;
    }
    if flags & NOTIFY != 0 {
        return Cut::Request;
    }
    if flags & PROVIDE == 0 {
        return Cut::Ignore;
    }
    let mut plain = Vec::new();
    let limit = Clipboard::MAX_BYTES + 4;
    if flate2::read::ZlibDecoder::new(packed).take(limit as u64 + 1).read_to_end(&mut plain).is_err() {
        return Cut::Ignore;
    }
    if plain.len() > limit {
        return Cut::Tell(Notice::Message("The guest clipboard text is larger than 64 KiB and was not copied".into()));
    }
    let Some((len, text)) = plain.split_first_chunk::<4>() else { return Cut::Ignore };
    let Some(text) = text.get(..u32::from_be_bytes(*len) as usize) else { return Cut::Ignore };
    let text = String::from_utf8_lossy(text);
    let text = text.trim_end_matches('\0');
    if text.is_empty() { Cut::Ignore } else { Cut::Tell(Notice::Clipboard(text.to_owned())) }
}

fn receive(
    mut s: UnixStream,
    w: usize,
    h: usize,
    latest: Option<Arc<Mutex<Option<Frame>>>>,
    notes: Option<&mpsc::Sender<Notice>>,
    gate: &Mutex<()>,
    guest_text: bool,
) -> io::Result<Frame> {
    let mut frame = canvas(w, h)?;
    let mut incremental = false;
    loop {
        let [a, b] = (frame.width as u16).to_be_bytes();
        let [c, d] = (frame.height as u16).to_be_bytes();
        {
            let _turn = gate.lock();
            s.write_all(&[3, incremental as u8, 0, 0, 0, 0, a, b, c, d])?;
        }
        incremental = true;
        loop {
            match bytes::<1>(&mut s)?[0] {
                0 => break,
                2 => continue,
                3 => {
                    bytes::<3>(&mut s)?;
                    // A negative length marks an extended clipboard message.
                    let len = i32::from_be_bytes(bytes(&mut s)?);
                    check(len.unsigned_abs() <= 1024 * 1024)?;
                    let mut data = vec![0; len.unsigned_abs() as usize];
                    s.read_exact(&mut data)?;
                    let reply = if len < 0 { guest_cut(&data) } else { Cut::Ignore };
                    match (reply, notes.filter(|_| guest_text)) {
                        (Cut::Request, Some(_)) => {
                            let _turn = gate.lock();
                            s.write_all(&[6, 0, 0, 0, 255, 255, 255, 252, 2, 0, 0, 1])?;
                        }
                        (Cut::Tell(notice), Some(events)) => {
                            let _ = events.send(notice);
                        }
                        _ => {}
                    }
                }
                _ => return Err(io::Error::new(io::ErrorKind::InvalidData, "Unexpected RFB message")),
            }
        }
        bytes::<1>(&mut s)?;
        let count = word(&mut s)?;
        for _ in 0..count {
            let x = word(&mut s)?;
            let y = word(&mut s)?;
            let w = word(&mut s)?;
            let h = word(&mut s)?;
            match i32::from_be_bytes(bytes(&mut s)?) {
                -223 => {
                    frame = canvas(w, h)?;
                    incremental = false;
                }
                -308 => {
                    let screens = bytes::<4>(&mut s)?[0] as usize;
                    s.read_exact(&mut vec![0; screens * 16])?;
                    // x is 1 for an answer to our request, and y is then its status. QEMU answers 4 after
                    // passing the size to the guest; a new size arrives later as a change with y 0.
                    if y == 0 {
                        frame = canvas(w, h)?;
                        incremental = false;
                    } else if x == 1
                        && y != 4
                        && let Some(notes) = notes
                    {
                        let _ = notes.send(Notice::Error(
                            "Standard VGA cannot follow the console size. Power the guest off and choose VirtIO under Settings → Display."
                                .into(),
                        ));
                    }
                }
                0 => {
                    check(x + w <= frame.width && y + h <= frame.height)?;
                    for line in y..y + h {
                        let offset = (line * frame.width + x) * 4;
                        let dst = &mut frame.pixels[offset..offset + w * 4];
                        s.read_exact(dst)?;
                        for alpha in dst.iter_mut().skip(3).step_by(4) {
                            *alpha = 255;
                        }
                    }
                }
                _ => return Err(io::Error::new(io::ErrorKind::InvalidData, "Unexpected RFB message")),
            }
        }
        if count > 0 && incremental {
            let Some(ref latest) = latest else { return Ok(frame) };
            if let Ok(mut slot) = latest.lock() {
                *slot = Some(frame.clone());
            }
        }
        thread::sleep(Duration::from_millis(16));
    }
}

#[test]
fn reject_excessive_or_empty_displays() {
    assert!(canvas(0, 480).is_err());
    assert!(canvas(8192, 8192).is_err());
    assert!(canvas(1920, 1080).is_ok());
}

#[test]
fn guest_resize_requests_a_full_frame_at_the_new_size() {
    let (viewer, mut peer) = UnixStream::pair().unwrap();
    let timeout = Some(Duration::from_secs(2));
    viewer.set_read_timeout(timeout).unwrap();
    peer.set_read_timeout(timeout).unwrap();
    let latest = Arc::new(Mutex::new(None));
    let screen = latest.clone();
    let reader = thread::spawn(move || receive(viewer, 2, 1, Some(screen), None, &Mutex::new(()), false));

    assert_eq!(bytes::<10>(&mut peer).unwrap(), [3, 0, 0, 0, 0, 0, 0, 2, 0, 1]);
    // One DesktopSize pseudo-rectangle of 3 × 2, with no pixel payload.
    peer.write_all(&[0, 0, 0, 1, 0, 0, 0, 0, 0, 3, 0, 2, 255, 255, 255, 33]).unwrap();
    assert_eq!(bytes::<10>(&mut peer).unwrap(), [3, 0, 0, 0, 0, 0, 0, 3, 0, 2]);
    assert!(latest.lock().unwrap().is_none());

    // Only publish after the full 3 × 2 Raw rectangle is received.
    peer.write_all(&[0, 0, 0, 1, 0, 0, 0, 0, 0, 3, 0, 2, 0, 0, 0, 0]).unwrap();
    peer.write_all(&[17, 34, 51, 0].repeat(6)).unwrap();
    assert_eq!(bytes::<10>(&mut peer).unwrap(), [3, 1, 0, 0, 0, 0, 0, 3, 0, 2]);
    {
        let frame = latest.lock().unwrap();
        let frame = frame.as_ref().unwrap();
        assert_eq!((frame.width, frame.height), (3, 2));
        assert_eq!(frame.pixels, [17, 34, 51, 255].repeat(6));
    }
    drop(peer);
    assert!(reader.join().unwrap().is_err());
}

#[test]
fn size_requests_stay_within_the_canvas_and_refusals_are_reported() {
    let msg = resize_request(1024, 768).unwrap();
    assert_eq!(msg, [251, 0, 4, 0, 3, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 4, 0, 3, 0, 0, 0, 0, 0]);
    assert!(resize_request(0, 768).is_none());
    assert!(resize_request(8192, 8192).is_none());

    let (viewer, mut peer) = UnixStream::pair().unwrap();
    let timeout = Some(Duration::from_secs(2));
    viewer.set_read_timeout(timeout).unwrap();
    peer.set_read_timeout(timeout).unwrap();
    let (notes, heard) = mpsc::channel();
    let reader =
        thread::spawn(move || receive(viewer, 2, 1, Some(Default::default()), Some(&notes), &Mutex::new(()), false));
    assert_eq!(bytes::<10>(&mut peer).unwrap(), [3, 0, 0, 0, 0, 0, 0, 2, 0, 1]);
    let reply =
        |x, y, w| [vec![0, 0, 0, 1, 0, x, 0, y, 0, w, 0, 1, 255, 255, 254, 204, 1, 0, 0, 0], vec![0; 16]].concat();
    // Forwarded to the guest: no note and no size change. Then a refusal, which keeps the old size.
    peer.write_all(&reply(1, 4, 2)).unwrap();
    assert_eq!(bytes::<10>(&mut peer).unwrap(), [3, 1, 0, 0, 0, 0, 0, 2, 0, 1]);
    assert!(heard.try_recv().is_err());
    peer.write_all(&reply(1, 3, 2)).unwrap();
    assert_eq!(bytes::<10>(&mut peer).unwrap(), [3, 1, 0, 0, 0, 0, 0, 2, 0, 1]);
    assert!(matches!(heard.recv_timeout(Duration::from_secs(2)), Ok(Notice::Error(_))));
    // The guest followed: a full frame is requested at the new size.
    peer.write_all(&reply(0, 0, 5)).unwrap();
    assert_eq!(bytes::<10>(&mut peer).unwrap(), [3, 0, 0, 0, 0, 0, 0, 5, 0, 1]);
    drop(peer);
    assert!(reader.join().unwrap().is_err());
}

#[test]
fn guest_clipboard_messages_are_text_only_and_bounded() {
    let provide = |text: &[u8]| {
        let mut packed = flate2::write::ZlibEncoder::new(vec![0x10, 0, 0, 1], flate2::Compression::fast());
        packed.write_all(&(text.len() as u32).to_be_bytes()).unwrap();
        packed.write_all(text).unwrap();
        packed.finish().unwrap()
    };
    // QEMU's capability list names every action. It is not a notification.
    assert!(matches!(guest_cut(&[0x1b, 0, 0, 1, 0, 0, 0, 0]), Cut::Ignore));
    assert!(matches!(guest_cut(&[8, 0, 0, 1]), Cut::Request));
    // Rich text, a truncated header and a corrupt stream are never requested or delivered.
    for ignored in [&[8, 0, 0, 2][..], &[8, 0, 0], &[0x10, 0, 0, 1, 1, 2, 3], &provide(b"")] {
        assert!(matches!(guest_cut(ignored), Cut::Ignore));
    }
    let text = "caf\u{e9}\0";
    assert!(matches!(guest_cut(&provide(text.as_bytes())), Cut::Tell(Notice::Clipboard(t)) if t == "caf\u{e9}"));
    let most = vec![b'a'; Clipboard::MAX_BYTES];
    assert!(matches!(guest_cut(&provide(&most)), Cut::Tell(Notice::Clipboard(t)) if t.len() == most.len()));
    let over = vec![b'a'; Clipboard::MAX_BYTES + 1];
    assert!(matches!(guest_cut(&provide(&over)), Cut::Tell(Notice::Message(_))));
    // A declared length beyond the payload is dropped, not read out of bounds.
    let mut lying = flate2::write::ZlibEncoder::new(vec![0x10, 0, 0, 1], flate2::Compression::fast());
    lying.write_all(&[0, 0, 1, 0, b'a']).unwrap();
    assert!(matches!(guest_cut(&lying.finish().unwrap()), Cut::Ignore));
}

#[test]
fn only_a_viewer_allowed_guest_text_asks_for_it() {
    let exchange = |allowed: bool| {
        let (viewer, mut peer) = UnixStream::pair().unwrap();
        peer.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        let (events, feed) = mpsc::channel();
        let reader = thread::spawn(move || receive(viewer, 2, 1, None, Some(&events), &Mutex::new(()), allowed));
        bytes::<10>(&mut peer).unwrap();
        // Text is available in the guest, then one bell so the next read is observable.
        peer.write_all(&[3, 0, 0, 0, 255, 255, 255, 252, 8, 0, 0, 1, 2]).unwrap();
        let asked = allowed && bytes::<12>(&mut peer).unwrap() == [6, 0, 0, 0, 255, 255, 255, 252, 2, 0, 0, 1];
        drop(peer);
        assert!(reader.join().unwrap().is_err());
        (asked, feed.try_recv().is_ok())
    };
    assert_eq!(exchange(true), (true, false));
    assert_eq!(exchange(false), (false, false));
}

#[test]
#[ignore = "requires QEMU"]
fn clipboard_text_crosses_qemu_only_in_the_allowed_direction() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("screen");
    let mut qemu = boxcraft_model::tools::command(boxcraft_model::tools::Tool::QemuX86_64)
        .args(["-nodefaults", "-display", "none", "-vnc"])
        .arg(format!("unix:{}", socket.display()))
        .spawn()
        .unwrap();
    let viewer = |to_guest| {
        let path = socket.clone();
        let allow = Clipboard { to_guest, to_host: !to_guest };
        attach(io::sink(), io::empty(), move || connect(&path), (), Some(Notice::Running), allow)
    };
    let (sender, receiver) = (viewer(true), viewer(false));
    let copied = |console: &Console| loop {
        match console.events.recv_timeout(Duration::from_secs(2)) {
            Ok(Notice::Clipboard(text)) => return Some(text),
            Ok(Notice::Error(e)) => panic!("{e}"),
            Ok(_) => {}
            Err(_) => return None,
        }
    };
    // Both viewers must be registered with QEMU before the first offer.
    thread::sleep(Duration::from_millis(500));
    let text = "caf\u{e9} \u{4e16}\u{754c}\nline 2";
    sender.send_clipboard(text.into()).unwrap();
    let got = copied(&receiver);
    receiver.send_clipboard("must not pass".into()).unwrap();
    let leaked = copied(&sender);
    qemu.kill().unwrap();
    qemu.wait().unwrap();
    assert_eq!(got.as_deref(), Some(text));
    assert_eq!(leaked, None);
}

#[test]
#[ignore = "requires KVM, QEMU and a trusted BIOS ISO in BOXCRAFT_TEST_ISO"]
fn embedded_console_roundtrip() {
    let iso = std::env::var_os("BOXCRAFT_TEST_ISO").expect("set BOXCRAFT_TEST_ISO");
    let config = boxcraft_model::Definition { name: "Smoke".into(), ..Default::default() };
    let mut session = crate::boot_desktop(&config, Path::new(&iso), &Default::default()).unwrap();
    let console = session.console().unwrap();
    let until = std::time::Instant::now() + Duration::from_secs(15);
    let mut got_display = false;
    let mut running = false;
    while std::time::Instant::now() < until {
        if let Some(e) = console.next_event() {
            match e {
                Notice::Running => running = true,
                Notice::Error(e) => panic!("{e}"),
                _ => {}
            }
        }
        if let Some(frame) = console.frame() {
            got_display |= frame.pixels.as_chunks::<4>().0.iter().any(|p| p[0] != 0 || p[1] != 0 || p[2] != 0)
        }
        if got_display && running {
            break;
        }

        thread::sleep(Duration::from_millis(40));
    }
    assert!(got_display && running, "running {running} display {got_display}");
    for action in [Control::Pause, Control::Resume, Control::Reset] {
        console.send(action).unwrap();
        loop {
            let notice = console.events.recv_timeout(Duration::from_secs(3)).unwrap();
            if matches!((action, &notice), (Control::Pause, Notice::Paused) | (Control::Resume, Notice::Running))
                || matches!((action,&notice),(Control::Reset,Notice::Message(m)) if m=="Guest reset")
            {
                break;
            }
            assert!(!matches!(notice, Notice::Error(_)), "{notice:?}");
        }
    }
    console.send(Control::PowerOff).unwrap();
    for _ in 0..120 {
        if let Some(status) = session.try_wait().unwrap() {
            assert!(status.success());
            return;
        }
        thread::sleep(Duration::from_millis(25));
    }
    panic!("QEMU did not exit");
}
