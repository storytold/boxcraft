//! The sampler belongs to a single attached console. Discard its inbox when the view changes.
use super::*;
use boxcraft_engine::Activity;
use std::{sync::mpsc, time::Instant};

const INTERVAL: Duration = Duration::from_secs(3);

#[derive(Default)]
pub(super) struct Meter {
    pending: Option<mpsc::Receiver<Option<Activity>>>,
    next: Option<Instant>,
    last: Option<Activity>,
}

impl Meter {
    pub fn sample(&mut self, ctx: &Context, manager: &Manager, id: MachineId) -> Option<&Activity> {
        self.receive();
        let now = Instant::now();
        if self.pending.is_none() && self.next.is_none_or(|t| t <= now) {
            let path = manager.path().to_owned();
            let wake = ctx.clone();
            let (tx, rx) = mpsc::channel();
            self.pending = Some(rx);
            self.next = Some(now + INTERVAL);
            std::thread::spawn(move || {
                let result = Manager::open(Some(path)).ok().and_then(|m| m.activity(id).ok());
                if tx.send(result).is_ok() {
                    wake.request_repaint();
                }
            });
        }
        ctx.request_repaint_after(INTERVAL);
        self.last.as_ref()
    }

    pub fn paused(&self) -> bool {
        self.last.as_ref().is_some_and(|sample| sample.state == "paused")
    }

    fn receive(&mut self) {
        if let Some(rx) = &self.pending {
            self.last = match rx.try_recv() {
                Err(mpsc::TryRecvError::Empty) => return,
                Err(mpsc::TryRecvError::Disconnected) => None,
                Ok(sample) => sample,
            };
            self.pending = None;
        }
    }
}

pub(super) fn bytes(value: u64) -> String {
    if value < 1024 {
        return format!("{value} B");
    }
    let mut amount = value as f64;
    for unit in ["KiB", "MiB", "GiB"] {
        amount /= 1024.;
        if amount < 1024. {
            return format!("{amount:.1} {unit}");
        }
    }
    format!("{:.1} TiB", amount / 1024.)
}

pub(super) fn show(ui: &mut Ui, sample: &Activity) {
    section(ui, "Disk activity");
    Text::new(format!("{} read   ·   {} written", bytes(sample.read_bytes), bytes(sample.written_bytes))).show(ui);
    if let Some(memory) = memory(sample) {
        section(ui, "Guest memory");
        Text::new(memory).show(ui);
    }
}

/// Configured against balloon-adjusted memory, for a session that has a balloon.
fn memory(sample: &Activity) -> Option<String> {
    let mut line = format!("{} of {} MiB in the guest", sample.balloon_bytes? >> 20, sample.memory_bytes >> 20);
    if let Some(available) = sample.guest_available_bytes {
        line += &format!("   ·   {} MiB available inside", available >> 20);
    }
    Some(line)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn byte_units_follow_binary_thresholds() {
        assert_eq!(bytes(0), "0 B");
        assert_eq!(bytes(1536), "1.5 KiB");
        assert_eq!(bytes(1048576), "1.0 MiB");
        assert_eq!(bytes(1 << 30), "1.0 GiB");
        assert_eq!(bytes(1 << 40), "1.0 TiB");
    }

    #[test]
    fn old_inbox_cannot_populate_reopened_details() {
        let (tx, rx) = mpsc::channel();
        let mut meter = Meter { pending: Some(rx), ..Default::default() };
        meter.receive();
        assert!(meter.pending.is_some());
        meter = Meter::default();
        assert!(tx.send(None).is_err());
        assert!(meter.last.is_none());
    }
}
