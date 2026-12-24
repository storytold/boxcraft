//! Words for a download the server refused, so the CLI and desktop say more than "http status: 404".
use std::time::Duration;

/// Turn a failed request for `url` into an error that names the host and, for an HTTP refusal, the status.
/// A 404 or 410 means the server no longer has the image, which happens when a rolling snapshot expires.
pub(super) fn explain(url: &str, err: ureq::Error) -> Box<dyn std::error::Error + Send + Sync> {
    let ureq::Error::StatusCode(status) = err else { return err.into() };
    let host = host(url);
    match status {
        404 | 410 => gone(&host, Some(status)),
        _ => format!("{host} refused the download (HTTP {status}). Try again later, or choose a different image."),
    }
    .into()
}

/// The host of `url`, or words for it when it has none.
pub(super) fn host(url: &str) -> String {
    let host = url.parse::<ureq::http::Uri>().ok().and_then(|uri| uri.host().map(str::to_owned));
    host.unwrap_or_else(|| "The download server".to_owned())
}

/// The server at `host` no longer has the image: it answered `status`, 404 or 410, when that is known.
pub(super) fn gone(host: &str, status: Option<u16>) -> String {
    let status = status.map(|status| format!(" (HTTP {status})")).unwrap_or_default();
    format!(
        "{host} no longer has this image{status}. Rolling snapshots expire: check for a newer BoxCraft, or download \
         the image from the distribution's page and use Choose ISO."
    )
}

/// Ask `url` for its first byte once, and explain the refusal when the server answers with an HTTP error.
/// None when it answers, or cannot be reached.
pub(super) fn probe(url: &str) -> Option<Box<dyn std::error::Error + Send + Sync>> {
    let config = ureq::Agent::config_builder()
        // Plain HTTP only to this computer: the tests' server.
        .https_only(!craft_update::http::is_loopback(url))
        .timeout_global(Some(Duration::from_secs(20)))
        .build();
    match ureq::Agent::new_with_config(config).get(url).header("Range", "bytes=0-0").call() {
        Err(err @ ureq::Error::StatusCode(_)) => Some(explain(url, err)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::explain;

    #[test]
    fn refusals_name_the_host_and_say_when_the_image_is_gone() {
        let url = "https://download.example.org/iso/image.iso";
        for status in [404, 410] {
            let text = explain(url, ureq::Error::StatusCode(status)).to_string();
            assert!(text.contains("download.example.org") && text.contains(&status.to_string()), "{text}");
            assert!(text.contains("no longer has this image") && text.contains("Choose ISO"), "{text}");
        }
        let other = explain(url, ureq::Error::StatusCode(503)).to_string();
        assert!(other.contains("download.example.org") && other.contains("503"), "{other}");
        assert!(!other.contains("no longer has"), "{other}");
        let unrelated = explain(url, ureq::Error::ConnectionFailed).to_string();
        assert!(!unrelated.contains("HTTP"), "{unrelated}");
    }
}
