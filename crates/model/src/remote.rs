//! An opt-in VNC listener that lets another client view and control a running disk guest.
//! The password is asked for each session and is never part of the saved setting.
use super::Invalid;
use serde::{Deserialize, Serialize};
use std::net::{IpAddr, Ipv4Addr};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RemoteDisplay {
    pub port: u16,
    /// Left out for 127.0.0.1, which only this computer can reach.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub address: Option<IpAddr>,
}

impl RemoteDisplay {
    pub const LOOPBACK: IpAddr = IpAddr::V4(Ipv4Addr::LOCALHOST);

    pub fn address(&self) -> IpAddr {
        self.address.unwrap_or(Self::LOOPBACK)
    }

    /// Any address but 127.0.0.1 needs a separate confirmation every time the listener is opened.
    pub fn exposed(&self) -> bool {
        self.address() != Self::LOOPBACK
    }

    pub fn validate(&self) -> Result<(), Invalid> {
        if self.port < 1024 {
            return Err(Invalid::RemotePort);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::RemoteDisplay;
    use crate::Definition;

    #[test]
    fn the_remote_display_is_absent_until_chosen_and_never_holds_a_password() {
        let mut config = Definition { name: "Lab".into(), ..Default::default() };
        let untouched = serde_json::to_string(&config).unwrap();
        assert!(config.remote_display.is_none() && !untouched.contains("remote_display"), "{untouched}");
        assert_eq!(serde_json::from_str::<Definition>(&untouched).unwrap(), config);
        let local = RemoteDisplay { port: 5901, address: None };
        assert!(!local.exposed() && local.address().is_loopback());
        config.remote_display = Some(local);
        let saved = serde_json::to_string(&config).unwrap();
        assert!(saved.contains(r#""remote_display":{"port":5901}"#), "{saved}");
        assert_eq!(serde_json::from_str::<Definition>(&saved).unwrap(), config);
        config.validate().unwrap();
        // Every other address counts as exposed, including the rest of the loopback range.
        for address in ["0.0.0.0", "192.0.2.7", "127.0.0.2", "::1", "::"] {
            let open = RemoteDisplay { port: 5901, address: Some(address.parse().unwrap()) };
            assert!(open.exposed(), "{address}");
            config.remote_display = Some(open);
            let saved = serde_json::to_string(&config).unwrap();
            assert_eq!(serde_json::from_str::<Definition>(&saved).unwrap(), config);
        }
        config.remote_display = Some(RemoteDisplay { port: 1023, address: None });
        assert!(config.validate().is_err());
        // A password, a host name or any other key in a hand-written file fails closed.
        let with_secret_field = format!(r#"{{"port":5901,"{}":"synthetic"}}"#, ["pass", "word"].concat());
        for bad in [
            with_secret_field.as_str(),
            r#"{"port":5901,"address":"localhost"}"#,
            r#"{"port":70000}"#,
            r#"{"address":"127.0.0.1"}"#,
            "true",
        ] {
            let text = untouched.replacen('{', &format!("{{\"remote_display\":{bad},"), 1);
            assert!(serde_json::from_str::<Definition>(&text).is_err(), "{bad}");
        }
    }
}
