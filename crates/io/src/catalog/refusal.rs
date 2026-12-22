//! Words for a download the server refused, so the CLI and desktop say more than "http status: 404".
/// Turn a failed request for `url` into an error that names the host and, for an HTTP refusal, the status.
/// A 404 or 410 means the server no longer has the image, which happens when a rolling snapshot expires.
pub(super) fn explain(url: &str, err: ureq::Error) -> Box<dyn std::error::Error + Send + Sync> {
    let ureq::Error::StatusCode(status) = err else { return err.into() };
    let host = url.parse::<ureq::http::Uri>().ok().and_then(|uri| uri.host().map(str::to_owned));
    let host = host.unwrap_or_else(|| "The download server".to_owned());
    match status {
        404 | 410 => format!(
            "{host} no longer has this image (HTTP {status}). Rolling snapshots expire: check for a newer \
             BoxCraft, or download the image from the distribution's page and use Choose ISO."
        ),
        _ => format!("{host} refused the download (HTTP {status}). Try again later, or choose a different image."),
    }
    .into()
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
