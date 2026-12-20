//! A console for one child process. No TCP listener or shared credentials. Clipboard text
//! moves only on request, in the directions the machine allows.
use std::sync::{
    Arc, Mutex,
    mpsc::{Receiver, SyncSender},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Control {
    Pause,
    Resume,
    Shutdown,
    Reset,
    PowerOff,
    CtrlAltDel,
    Eject,
    Link(bool),
    Key(u32, bool),
    Pointer(u16, u16, u8),
    /// Ask the guest for a display of this many pixels. The guest decides whether to follow.
    Resize(u16, u16),
    /// Offer the text queued by [`Console::send_clipboard`] to the guest.
    Paste,
    /// Show this guest monitor, counted from 0. Frames, pointer positions and size requests follow it.
    Monitor(usize),
}
#[derive(Debug)]
pub enum Notice {
    Running,
    Paused,
    Error(String),
    Message(String),
    /// Text the guest copied. The client decides whether it reaches the host clipboard.
    Clipboard(String),
    /// What the guest reports about itself, when it changed.
    Guest(crate::GuestInfo),
    /// The guest has more than one monitor and the console now shows this one, counted from 0.
    /// Frames taken after this notice belong to it.
    Monitor(usize),
}
#[derive(Default, Clone)]
pub struct Frame {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<u8>,
}
pub struct Console {
    pub(crate) tx: SyncSender<Control>,
    pub(crate) events: Receiver<Notice>,
    pub(crate) frame: Arc<Mutex<Option<Frame>>>,
    pub(crate) paste: Arc<Mutex<Option<String>>>,
}
impl Console {
    pub fn send(&self, cmd: Control) -> Result<(), String> {
        self.tx.try_send(cmd).map_err(|e| e.to_string())
    }
    /// Queue host text for the guest clipboard. The session drops it unless the machine
    /// allows host to guest sharing. Returns the number of characters queued.
    pub fn send_clipboard(&self, text: String) -> Result<usize, String> {
        if text.is_empty() {
            return Err("The host clipboard has no text".into());
        }
        if text.len() > boxcraft_model::Clipboard::MAX_BYTES {
            return Err("The host clipboard text is larger than 64 KiB and was not sent".into());
        }
        let count = text.chars().count();
        *self.paste.lock().map_err(|e| e.to_string())? = Some(text);
        self.send(Control::Paste)?;
        Ok(count)
    }
    pub fn next_event(&self) -> Option<Notice> {
        self.events.try_recv().ok()
    }
    pub fn frame(&self) -> Option<Frame> {
        self.frame.lock().ok()?.take()
    }
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
#[path = "qemu.rs"]
pub(crate) mod qemu;
