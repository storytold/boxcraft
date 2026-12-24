//! What a finished traffic capture holds, read with craft-pcap: the frame count, the first and last
//! frame times, the bytes on the wire and the most common protocols. Nothing here returns a frame,
//! an address, a name or any other part of what the guest sent, so the summary can be shown where
//! the capture itself may not be.
use serde::Serialize;
use std::fs::File;
use std::io::Read;
use std::path::Path;

/// The most protocols a summary names, most frames first.
pub const MAX_PROTOCOLS: usize = 6;

/// One protocol and the number of frames that carried it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ProtocolCount {
    pub protocol: String,
    pub frames: u64,
}

/// The shape of one capture, with no frame contents.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct CaptureSummary {
    pub frames: u64,
    /// The frames' lengths on the wire, added up. Smaller than the file, which also holds headers.
    pub bytes: u64,
    /// UTC, RFC 3339. Absent when no frame carries a usable time.
    pub first_frame: Option<String>,
    pub last_frame: Option<String>,
    /// The most common protocols, most frames first. A frame counts once for each layer it carries.
    pub protocols: Vec<ProtocolCount>,
    /// Why the counts stop before the end of the file, when they do.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub incomplete: Option<String>,
}

/// Summarize the capture file at `path`, which may be at most `limit` bytes. A file that is not a
/// capture, or is damaged before its end, gives the reason instead of counts.
pub fn summarize(path: &Path, limit: u64) -> Result<CaptureSummary, String> {
    let mut options = File::options();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        // The capture folder is private, but a link is still never followed out of it.
        options.custom_flags(rustix::fs::OFlags::NOFOLLOW.bits() as i32);
    }
    let file = options.open(path).map_err(|e| format!("Cannot open the capture: {e}"))?;
    let size = file.metadata().map_err(|e| format!("Cannot read the capture: {e}"))?;
    if !size.is_file() {
        return Err("This capture is not a regular file".into());
    }
    if size.len() > limit {
        return Err("This capture is larger than a capture can be, so it was not read".into());
    }
    let mut data = Vec::new();
    file.take(limit.saturating_add(1)).read_to_end(&mut data).map_err(|e| format!("Cannot read the capture: {e}"))?;
    if data.len() as u64 > limit {
        return Err("This capture grew while it was read. Stop the capture first".into());
    }
    let at_limit = data.len() as u64 == limit;
    summarize_bytes(&data, at_limit)
}

/// `at_limit` says the file was cut at the capture size limit, where a cut last frame is expected.
fn summarize_bytes(data: &[u8], at_limit: bool) -> Result<CaptureSummary, String> {
    if data.is_empty() {
        return Err("This capture is empty: no packet was recorded".into());
    }
    let summary = craft_pcap::summarize(data, &|| false).map_err(|e| format!("This is not a readable capture: {e}"))?;
    let incomplete = match summary.warnings.as_slice() {
        [] if summary.truncated => Some(format!("Only the first {} frames were read", craft_pcap::MAX_PACKETS)),
        [] => None,
        // The size limit cuts the copy mid-frame, so only the last frame is missing.
        [_] if at_limit && !summary.truncated => {
            Some("The capture stopped at its size limit, and its cut last frame is not counted".into())
        }
        warnings => return Err(format!("This capture is damaged: {}", warnings.join("; "))),
    };
    let protocols = summary
        .protocols
        .into_iter()
        .take(MAX_PROTOCOLS)
        .map(|count| ProtocolCount { protocol: count.value, frames: count.count })
        .collect();
    Ok(CaptureSummary {
        frames: summary.packets,
        bytes: summary.bytes,
        first_frame: summary.first_ts_ns.map(craft_pcap::iso8601),
        last_frame: summary.last_ts_ns.map(craft_pcap::iso8601),
        protocols,
        incomplete,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    /// A classic little-endian microsecond pcap of Ethernet frames, each with its second.
    fn pcap(frames: &[(u32, Vec<u8>)]) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(&0xa1b2_c3d4u32.to_le_bytes());
        out.extend_from_slice(&2u16.to_le_bytes());
        out.extend_from_slice(&4u16.to_le_bytes());
        out.extend_from_slice(&[0; 8]);
        out.extend_from_slice(&65_535u32.to_le_bytes());
        out.extend_from_slice(&1u32.to_le_bytes());
        for (second, frame) in frames {
            out.extend_from_slice(&second.to_le_bytes());
            out.extend_from_slice(&0u32.to_le_bytes());
            let len = frame.len() as u32;
            out.extend_from_slice(&len.to_le_bytes());
            out.extend_from_slice(&len.to_le_bytes());
            out.extend_from_slice(frame);
        }
        out
    }

    /// Ethernet, IPv4 and a TCP (6) or UDP (17) header with eight bytes of payload.
    fn frame(protocol: u8) -> Vec<u8> {
        let mut f = vec![0x52, 0x54, 0, 0x12, 0x34, 0x56, 0x52, 0x54, 0, 0x12, 0x34, 0x57, 0x08, 0x00];
        let transport = if protocol == 6 { 20 } else { 8 };
        let total = (20 + transport + 8) as u16;
        f.extend_from_slice(&[0x45, 0]);
        f.extend_from_slice(&total.to_be_bytes());
        f.extend_from_slice(&[0, 0, 0x40, 0, 64, protocol, 0, 0, 10, 0, 2, 15, 10, 0, 2, 2]);
        f.extend_from_slice(&40_000u16.to_be_bytes());
        f.extend_from_slice(&9_999u16.to_be_bytes());
        if protocol == 6 {
            f.extend_from_slice(&[0, 0, 0, 1, 0, 0, 0, 0, 0x50, 0x18, 0xff, 0xff, 0, 0, 0, 0]);
        } else {
            f.extend_from_slice(&(8u16 + 8).to_be_bytes());
            f.extend_from_slice(&[0, 0]);
        }
        f.extend_from_slice(b"payload!");
        f
    }

    fn sample() -> Vec<u8> {
        pcap(&[(1_800_000_000, frame(6)), (1_800_000_001, frame(17)), (1_800_000_005, frame(6))])
    }

    #[test]
    fn a_finished_capture_is_counted_with_its_times_bytes_and_protocols() {
        let data = sample();
        let summary = summarize_bytes(&data, false).unwrap();
        assert_eq!(summary.frames, 3);
        assert!(summary.bytes > 0 && summary.bytes < data.len() as u64);
        assert!(summary.first_frame.as_deref().unwrap() < summary.last_frame.as_deref().unwrap());
        let frames = |name: &str| summary.protocols.iter().find(|p| p.protocol == name).map(|p| p.frames);
        assert!(frames("tcp") > frames("udp") && frames("udp") > Some(0));
        assert!(summary.protocols.windows(2).all(|pair| pair[0].frames >= pair[1].frames));
        assert_eq!(summary.incomplete, None);
        // Nothing the guest sent reaches the summary.
        let text = serde_json::to_string(&summary).unwrap();
        assert!(!text.contains("10.0.2") && !text.contains("payload") && !text.contains("40000"), "{text}");
    }

    #[test]
    fn a_cut_capture_is_damaged_unless_the_size_limit_cut_it() {
        let data = sample();
        let cut = &data[..data.len() - 5];
        assert!(summarize_bytes(cut, false).unwrap_err().contains("damaged"));
        let stopped = summarize_bytes(cut, true).unwrap();
        assert!(stopped.frames < summarize_bytes(&data, false).unwrap().frames);
        assert!(stopped.incomplete.is_some());
        for bad in [&b""[..], &data[..10], b"not a capture at all, just text"] {
            assert!(summarize_bytes(bad, false).is_err());
        }
    }

    #[test]
    fn the_file_is_read_only_within_the_limit_and_never_through_a_link() {
        let home = tempfile::tempdir().unwrap();
        let file = home.path().join("a.pcap");
        std::fs::write(&file, sample()).unwrap();
        assert_eq!(summarize(&file, 1 << 20).unwrap().frames, 3);
        assert!(summarize(&file, 64).unwrap_err().contains("larger"));
        // At the limit exactly, a whole file is still whole.
        let len = std::fs::metadata(&file).unwrap().len();
        assert_eq!(summarize(&file, len).unwrap().incomplete, None);
        #[cfg(unix)]
        {
            let link = home.path().join("b.pcap");
            std::os::unix::fs::symlink(&file, &link).unwrap();
            assert!(summarize(&link, 1 << 20).is_err());
        }
        assert!(summarize(&home.path().join("missing.pcap"), 1 << 20).is_err());
    }

    proptest! {
        #![proptest_config(craft_testkit::prop::config(256))]
        #[test]
        fn hostile_bytes_give_counts_or_a_reason(cut in 0usize..200, junk in proptest::collection::vec(any::<u8>(), 0..64), at_limit: bool) {
            let mut data = sample();
            data.truncate(cut.min(data.len()));
            data.extend_from_slice(&junk);
            let _ = summarize_bytes(&data, at_limit);
        }
    }
}
