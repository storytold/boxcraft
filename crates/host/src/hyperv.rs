//! Hyper-V frames and keys through the management script, drawn by BoxCraft's own console.
use super::{Console, Control, Frame, Notice};
use std::io::{BufRead, BufReader, Read, Write};
use std::process::{Child, ChildStdout};
use std::sync::{Arc, Mutex, mpsc};

pub(crate) fn attach(child: &mut Child) -> Result<Console, String> {
    let stdout = child.stdout.take().ok_or("The Hyper-V console has no output")?;
    let mut stdin = child.stdin.take().ok_or("The Hyper-V console has no input")?;
    let (tx, rx) = mpsc::sync_channel::<Control>(256);
    let (notices, events) = mpsc::channel();
    let frame = Arc::new(Mutex::new(None));
    let slot = Arc::clone(&frame);
    std::thread::spawn(move || read(stdout, &slot, &notices));
    std::thread::spawn(move || {
        // Dropping the console ends this loop and closes stdin. The script then powers off
        // and removes the VM it created.
        for control in rx {
            let line = match control {
                Control::Key(sym, down) => match crate::keys::virtual_key(sym) {
                    Some(key) => format!("key {key} {}", u8::from(down)),
                    None => continue,
                },
                Control::CtrlAltDel => "cad".into(),
                Control::Pause => "pause".into(),
                Control::Resume => "resume".into(),
                Control::Shutdown => "shutdown".into(),
                Control::Reset => "reset".into(),
                Control::PowerOff => "off".into(),
                // shortcut: no pointer yet. Hyper-V only moves a guest pointer through its
                // synthetic mouse, which needs guest drivers. Add it with absolute positions.
                Control::Eject | Control::Link(_) | Control::Pointer(..) | Control::Resize(..) => continue,
            };
            if writeln!(stdin, "{line}").and_then(|()| stdin.flush()).is_err() {
                break;
            }
        }
    });
    Ok(Console { tx, events, frame })
}

fn read(stdout: ChildStdout, slot: &Mutex<Option<Frame>>, notices: &mpsc::Sender<Notice>) {
    let mut input = BufReader::with_capacity(1 << 20, stdout);
    let mut line = String::new();
    loop {
        line.clear();
        if input.read_line(&mut line).map_or(true, |read| read == 0) {
            return;
        }
        let mut parts = line.split_whitespace();
        match parts.next() {
            Some("F") => {
                let mut number = || parts.next().and_then(|n| n.parse::<usize>().ok());
                let (Some(width), Some(height), Some(length)) = (number(), number(), number()) else { return };
                // The viewer's own canvas limit bounds what the helper can make us allocate.
                if width == 0 || height == 0 || width > 8192 || height > 8192 || length > width * height * 2 + 4 {
                    return;
                }
                let mut raw = vec![0; length];
                if input.read_exact(&mut raw).is_err() {
                    return;
                }
                if let Some(frame) = decode(width, height, &raw)
                    && let Ok(mut slot) = slot.lock()
                {
                    *slot = Some(frame);
                }
            }
            Some("N") => {
                let notice = if parts.next() == Some("paused") { Notice::Paused } else { Notice::Running };
                let _ = notices.send(notice);
            }
            Some("E") => {
                let _ = notices.send(Notice::Error(line[1..].trim().to_owned()));
            }
            _ => {}
        }
    }
}

/// RGB565 rows, after the four-byte length WMI puts before the image.
fn decode(width: usize, height: usize, raw: &[u8]) -> Option<Frame> {
    let data = raw.get(raw.len().checked_sub(width * height * 2)?..)?;
    let mut pixels = Vec::with_capacity(width * height * 4);
    for pixel in data.as_chunks::<2>().0 {
        let value = u16::from_le_bytes(*pixel);
        let (red, green, blue) = ((value >> 11) & 31, (value >> 5) & 63, value & 31);
        pixels.extend([(red * 255 / 31) as u8, (green * 255 / 63) as u8, (blue * 255 / 31) as u8, 255]);
    }
    Some(Frame { width, height, pixels })
}

#[test]
fn decodes_rgb565_after_the_wmi_length_prefix() {
    let raw = [0, 0, 0, 8, 0x00, 0xf8, 0xe0, 0x07, 0x1f, 0x00, 0xff, 0xff];
    let frame = decode(2, 2, &raw).unwrap();
    assert_eq!(frame.pixels, [255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 255, 255]);
    assert!(decode(2, 2, &raw[..6]).is_none());
}
