//! Transport-independent BoxCraft remote provider wire types and bounded URL validation.
//!
//! Used by native OpenSSH/HTTP providers (`boxcraft-provider`, `boxcraft-server`) and the
//! browser-only WebAssembly client (`boxcraft-web`). Performs no network, process, or filesystem
//! I/O so it compiles cleanly for `wasm32-unknown-unknown`.

use boxcraft_model::{Disk, MachineId};
use craft_http_url::Url;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fmt;
use std::str::FromStr;

pub const PROTOCOL_VERSION: u16 = 1;
pub const MAX_REQUEST: usize = 4096;
pub const MAX_REPLY: usize = 1024 * 1024;
pub const RPC_PATH: &str = "/api/v1/rpc";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "clap", derive(clap::ValueEnum))]
#[serde(rename_all = "snake_case")]
pub enum Power {
    Pause,
    Resume,
    Shutdown,
    Reset,
    Off,
}

impl Power {
    /// Whether this power action can lose unsaved guest state and requires explicit confirmation.
    pub const fn requires_confirm(self) -> bool {
        matches!(self, Self::Off | Self::Reset)
    }

    /// Validate that destructive actions carry explicit confirmation.
    pub const fn validate(self, confirm: bool) -> Result<(), &'static str> {
        if self.requires_confirm() && !confirm {
            Err("Unsaved changes may be lost. Add --confirm to continue.")
        } else {
            Ok(())
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "clap", derive(clap::Subcommand))]
#[serde(tag = "operation", rename_all = "snake_case", deny_unknown_fields)]
pub enum Operation {
    /// Inspect the server OS, backend and supported remote operations.
    Host {},
    /// List definitions stored on the server.
    List {},
    /// Read persistent state for a saved machine.
    Status { id: MachineId },
    /// Start from an existing server-side disk. Requires server approval.
    Start { id: MachineId },
    /// Send power control. Off and reset require confirmation.
    Power {
        id: MachineId,
        action: Power,
        #[cfg_attr(feature = "clap", arg(long))]
        confirm: bool,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub version: u16,
    pub command: Operation,
}

impl Request {
    pub fn new(command: Operation) -> Self {
        Self { version: PROTOCOL_VERSION, command }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Reply {
    pub version: u16,
    pub result: Result<Value, String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MachineStatus {
    pub id: MachineId,
    pub state: Option<String>,
    pub disk: Option<Disk>,
}

/// Bounded control surface for interactive clients. Force-off and reset remain CLI-only unless
/// explicitly confirmed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RemoteControl {
    Start,
    Pause,
    Resume,
    Shutdown,
}

impl RemoteControl {
    pub fn operation(self, id: MachineId) -> Operation {
        let action = match self {
            Self::Start => return Operation::Start { id },
            Self::Pause => Power::Pause,
            Self::Resume => Power::Resume,
            Self::Shutdown => Power::Shutdown,
        };
        Operation::Power { id, action, confirm: false }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Start => "Start from disk",
            Self::Pause => "Pause",
            Self::Resume => "Resume",
            Self::Shutdown => "Shut down",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostReport {
    pub host: ServerHost,
    pub operations: Capabilities,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerHost {
    pub os: String,
    pub arch: String,
    pub backend: String,
    pub status: BackendStatus,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum BackendStatus {
    Available,
    NativeReady,
    Unavailable { reason: String },
    Planned,
    Unsupported,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Capabilities {
    pub managed_state: bool,
    pub start_from_disk: bool,
    pub power: bool,
}

/// Validated `http://` or `https://` base URL for a `boxcraft-server web` endpoint or browser origin.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServerUrl {
    tls: bool,
    host: String,
    port: u16,
    /// Optional base path prefix without a trailing slash (empty when served at `/`).
    prefix: String,
}

impl ServerUrl {
    /// Parse an HTTP/HTTPS base URL for a remote BoxCraft web server.
    ///
    /// Rejects userinfo, query strings, fragments, non-HTTP(S) schemes, and oversized input.
    pub fn parse(input: &str) -> Result<Self, String> {
        let trimmed = input.trim();
        if trimmed.is_empty() {
            return Err("Enter a BoxCraft server URL (for example http://127.0.0.1:8698).".into());
        }
        if trimmed.contains('#') {
            return Err("Server URL must not include a #fragment.".into());
        }
        if trimmed.contains('?') {
            return Err("Server URL must not include a query string.".into());
        }
        let parsed = Url::parse(trimmed).map_err(|error| format!("Invalid server URL: {error}"))?;
        let prefix = parsed.path.trim_end_matches('/').to_owned();
        let prefix = if prefix == RPC_PATH {
            String::new()
        } else if let Some(base) = prefix.strip_suffix(RPC_PATH) {
            base.to_owned()
        } else {
            prefix
        };
        let raw_host = parsed.host.trim_matches(|c| c == '[' || c == ']');
        let host =
            raw_host.parse::<std::net::IpAddr>().map_or_else(|_| parsed.host.to_ascii_lowercase(), |ip| ip.to_string());
        Ok(Self { tls: parsed.tls, host, port: parsed.port, prefix })
    }

    /// Parse a strict browser `Origin` (`scheme://host[:port]` with no path, query, or fragment).
    pub fn parse_origin(input: &str) -> Result<String, String> {
        let url = Self::parse(input)?;
        if !url.prefix.is_empty() {
            return Err("Origin must contain only scheme, host and optional port (no path).".into());
        }
        Ok(url.origin())
    }

    /// Canonical `scheme://host[:port]` origin (omits default port 80/443).
    pub fn origin(&self) -> String {
        let scheme = if self.tls { "https" } else { "http" };
        let default_port = if self.tls { 443 } else { 80 };
        let host = if self.host.contains(':') && !self.host.starts_with('[') {
            format!("[{}]", self.host)
        } else {
            self.host.clone()
        };
        if self.port == default_port {
            format!("{scheme}://{host}")
        } else {
            format!("{scheme}://{host}:{}", self.port)
        }
    }

    /// Canonical base URL without trailing slash.
    pub fn base_url(&self) -> String {
        format!("{}{}", self.origin(), self.prefix)
    }

    /// Canonical RPC endpoint URL (`<base>/api/v1/rpc`).
    pub fn rpc_url(&self) -> String {
        format!("{}{RPC_PATH}", self.base_url())
    }

    /// Whether the URL uses TLS (`https://`).
    pub const fn is_tls(&self) -> bool {
        self.tls
    }

    /// Whether the host refers to local loopback (`127.0.0.1`, `::1`, or `localhost`).
    pub fn is_loopback(&self) -> bool {
        let host = self.host.trim_matches(|c| c == '[' || c == ']');
        host.eq_ignore_ascii_case("localhost") || host == "127.0.0.1" || host == "::1"
    }
}

impl FromStr for ServerUrl {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::parse(s)
    }
}

impl fmt::Display for ServerUrl {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.base_url())
    }
}

/// Allowed controls for a machine given server capabilities and its last reported managed state.
pub fn available_controls(
    capabilities: &Capabilities,
    state: Option<&str>,
    has_disk: bool,
) -> &'static [RemoteControl] {
    use RemoteControl::{Pause, Resume, Shutdown, Start};
    if !capabilities.power {
        return &[];
    }
    match state {
        Some("off") | Some("suspended") if capabilities.start_from_disk && has_disk => &[Start],
        Some("running") => &[Pause, Shutdown],
        Some("paused") => &[Resume],
        _ => &[],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn request_and_reply_round_trip() {
        let id = MachineId::new_v4();
        let req = Request::new(Operation::Power { id, action: Power::Shutdown, confirm: false });
        let bytes = serde_json::to_vec(&req).unwrap();
        let parsed: Request = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(parsed, req);
        assert_eq!(parsed.version, PROTOCOL_VERSION);
    }

    #[test]
    fn destructive_power_requires_confirmation() {
        assert!(Power::Pause.validate(false).is_ok());
        assert!(Power::Resume.validate(false).is_ok());
        assert!(Power::Shutdown.validate(false).is_ok());
        assert!(Power::Reset.validate(false).is_err());
        assert!(Power::Off.validate(false).is_err());
        assert!(Power::Reset.validate(true).is_ok());
        assert!(Power::Off.validate(true).is_ok());
    }

    #[test]
    fn server_url_normalizes_origins_and_rpc_paths() {
        let local = ServerUrl::parse("http://127.0.0.1:8698/").unwrap();
        assert_eq!(local.origin(), "http://127.0.0.1:8698");
        assert_eq!(local.rpc_url(), "http://127.0.0.1:8698/api/v1/rpc");
        assert_eq!(local.to_string(), "http://127.0.0.1:8698");
        assert!(local.is_loopback());
        assert!(!local.is_tls());

        let root_rpc: ServerUrl = "http://[::1]:8698/api/v1/rpc".parse().unwrap();
        assert_eq!(root_rpc.base_url(), "http://[::1]:8698");
        assert!(root_rpc.is_loopback());

        let expanded_v6 = ServerUrl::parse("http://[0:0:0:0:0:0:0:1]:8698").unwrap();
        assert_eq!(expanded_v6.origin(), "http://[::1]:8698");
        assert!(expanded_v6.is_loopback());
        assert_eq!(ServerUrl::parse_origin("http://[0:0:0:0:0:0:0:1]:8698").unwrap(), "http://[::1]:8698");

        let default_http = ServerUrl::parse("http://localhost:80").unwrap();
        assert_eq!(default_http.origin(), "http://localhost");
        assert!(default_http.is_loopback());

        let proxied = ServerUrl::parse("https://vm.example.com:443/boxcraft/api/v1/rpc").unwrap();
        assert_eq!(proxied.origin(), "https://vm.example.com");
        assert_eq!(proxied.base_url(), "https://vm.example.com/boxcraft");
        assert_eq!(proxied.rpc_url(), "https://vm.example.com/boxcraft/api/v1/rpc");
        assert!(proxied.is_tls());
        assert!(!proxied.is_loopback());

        assert_eq!(ServerUrl::parse_origin("https://app.example.com:443/").unwrap(), "https://app.example.com");
        assert!(ServerUrl::parse_origin("https://app.example.com/subpath").is_err());
    }

    #[test]
    fn server_url_rejects_invalid_or_ambiguous_inputs() {
        for bad in [
            "",
            "ssh://boxcraft-lab",
            "javascript:alert(1)",
            "http://127.0.0.1:8698/?token=abc",
            "http://127.0.0.1:8698/#frag",
            "http://user:pass@127.0.0.1:8698",
        ] {
            assert!(ServerUrl::parse(bad).is_err(), "expected failure for {bad:?}");
        }
    }

    #[test]
    fn controls_respect_capabilities_and_state() {
        let ro = Capabilities { managed_state: true, start_from_disk: false, power: false };
        assert!(available_controls(&ro, Some("running"), true).is_empty());

        let rw = Capabilities { managed_state: true, start_from_disk: true, power: true };
        assert_eq!(available_controls(&rw, Some("off"), true), &[RemoteControl::Start]);
        assert_eq!(available_controls(&rw, Some("suspended"), true), &[RemoteControl::Start]);
        assert!(available_controls(&rw, Some("off"), false).is_empty());
        assert_eq!(available_controls(&rw, Some("running"), true), &[RemoteControl::Pause, RemoteControl::Shutdown]);
        assert_eq!(available_controls(&rw, Some("paused"), true), &[RemoteControl::Resume]);
        assert!(available_controls(&rw, None, true).is_empty());

        assert_eq!(RemoteControl::Start.label(), "Start from disk");
        assert_eq!(RemoteControl::Pause.label(), "Pause");
        assert_eq!(RemoteControl::Resume.label(), "Resume");
        assert_eq!(RemoteControl::Shutdown.label(), "Shut down");
    }
}
