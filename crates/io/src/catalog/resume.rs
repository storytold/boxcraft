//! Pinned downloads through craft-update's downloader, which resumes an interrupted transfer with HTTP range
//! requests, in this run or the next, and checks the size and SHA-256 before the file takes its name. This
//! translates its progress into the catalog's phases and its errors into the catalog's words.
use super::{MISMATCH, Progress, Result, refusal};
use craft_update::{
    Http, Stop,
    http::Transfer,
    protocol::{CANCELLED, PAUSED},
};
use std::{
    path::Path,
    sync::mpsc::{self, RecvTimeoutError},
    time::Duration,
};

/// How often the caller is asked whether to go on while no bytes arrive, so Cancel also works while the
/// downloader waits to reconnect.
const POLL: Duration = Duration::from_millis(100);

/// What craft-update says when the server answered 404 or 410.
const GONE: &str = "the file is no longer on the release page";
/// What craft-update says when the file failed its checksum twice, once fetched again from the start.
const CHECKSUM: &str = "the download doesn't match its published checksum, so it wasn't installed";
/// What craft-update says when the checksum it was given is not one.
const NO_CHECKSUM: &str = "the release publishes no valid checksum for this file, so it wasn't downloaded";

/// Download `url` to `dest`, which is `size` bytes with the SHA-256 `sha256`. A `NAME.SIZE.part` file beside
/// `dest` holds what has arrived; it is kept when the connection stays down, so the next call resumes it, and
/// removed on cancel. `progress` returning false cancels.
pub(super) fn download(url: &str, dest: &Path, size: u64, sha256: &str, progress: &mut Progress<'_>) -> Result<()> {
    if !progress("Connecting", 0, size) {
        return Err("Cancelled".into());
    }
    let http = Http::new(concat!("BoxCraft/", env!("CARGO_PKG_VERSION")))?;
    let stop = Stop::default();
    let (http, stop_ref) = (&http, &stop);
    let (tx, rx) = mpsc::channel();
    let outcome = std::thread::scope(|scope| {
        let worker = scope.spawn(move || {
            http.download(url, dest, size, sha256, stop_ref, &mut |event| {
                let _ = tx.send(event);
            })
        });
        let mut state = ("Connecting", 0, size);
        loop {
            match rx.recv_timeout(POLL) {
                Ok(Transfer::Bytes { done, total }) => state = ("Downloading", done, total),
                Ok(Transfer::Reconnecting { done, total }) => state = ("Reconnecting", done, total),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break,
            }
            if !progress(state.0, state.1, state.2) {
                stop.cancel();
            }
        }
        worker.join()
    });
    match outcome {
        Ok(Ok(())) => Ok(()),
        Ok(Err(err)) => Err(explain(url, &err)),
        Err(_) => Err("The download stopped unexpectedly. Try again.".into()),
    }
}

/// The catalog's words for a download that craft-update gave up on.
fn explain(url: &str, err: &str) -> Box<dyn std::error::Error + Send + Sync> {
    if err == CANCELLED {
        return "Cancelled".into();
    }
    // The downloader retries a refusal until it gives up, and names a vanished file in release words: ask the
    // server once more for the status, so the reason reads as it did for every refusal before.
    if (err == PAUSED || err == GONE)
        && let Some(refused) = refusal::probe(url)
    {
        return refused;
    }
    let host = refusal::host(url);
    match err {
        PAUSED => format!(
            "{host} stopped answering, so the download is paused. What arrived is kept beside the image: download \
             it again to continue where it stopped."
        )
        .into(),
        GONE => refusal::gone(&host, None).into(),
        CHECKSUM => MISMATCH.into(),
        NO_CHECKSUM => "The catalog pins no valid SHA-256 for this image, so it was not downloaded.".into(),
        _ if err.starts_with("the server offered ") => MISMATCH.into(),
        _ => {
            let mut chars = err.chars();
            chars.next().map(|first| first.to_uppercase().chain(chars).collect::<String>()).unwrap_or_default().into()
        }
    }
}
