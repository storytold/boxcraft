//! A console for one child process. No TCP listener, shared credentials or host clipboard.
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
}
#[derive(Debug)]
pub enum Notice {
    Running,
    Paused,
    Error(String),
    Message(String),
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
}
impl Console {
    pub fn send(&self, cmd: Control) -> Result<(), String> {
        self.tx.try_send(cmd).map_err(|e| e.to_string())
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
