//! The opt-in remote display: a second VNC display that QEMU creates closed and that always asks
//! for a password. BoxCraft opens and closes its listener over QMP and sends the password the same
//! way, so the password is never in the process arguments, the library, a file or the log.
use super::{Instance, Monitor, execute, lock, log, request, text};
use boxcraft_model::{MachineId, RemoteDisplay};
use serde_json::{Value, json};
use std::{
    io::{self, Read, Write},
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, TcpStream},
    time::Duration,
};

const ID: &str = "remote";
/// These must come before BoxCraft's own display on the command line. See `guarded`.
pub(super) const ARGS: [&str; 2] = ["-vnc", "none,id=remote,password=on"];
const RESTART: &str =
    "This session was started without a remote display. Power the machine off and start it from disk again.";
const STILL_ATTACHED: &str = "The remote display is closed to new clients, but a client that was already connected could not be disconnected. Power the guest off to be sure.";

fn display(servers: &Value) -> Option<&Value> {
    servers.as_array()?.iter().find(|display| display["id"] == ID)
}

/// Where the remote display listens, from `query-vnc-servers`. None while it is closed.
pub(super) fn listening(servers: &Value) -> Option<SocketAddr> {
    let server = &display(servers)?["server"][0];
    Some(SocketAddr::new(server["host"].as_str()?.parse().ok()?, server["service"].as_str()?.parse().ok()?))
}

/// QEMU's `display-update` names no display. It acts on the one created first, which
/// `query-vnc-servers` lists last. Unless that is the password-protected display, the request
/// would put BoxCraft's own unauthenticated console display on the network instead.
fn guarded(servers: &Value) -> Result<(), String> {
    match servers.as_array().and_then(|all| all.last()) {
        Some(last) if last["id"] == ID && last["auth"] == "vnc" => Ok(()),
        _ => Err(RESTART.into()),
    }
}

/// After a change: the remote display listens only where asked and with a password, and every
/// other display still listens on nothing but a Unix socket.
fn confirmed(servers: &Value, expected: Option<SocketAddr>) -> bool {
    let Some(all) = servers.as_array() else { return false };
    listening(servers) == expected
        && all.iter().all(|display| {
            let listeners = display["server"].as_array().map_or(&[][..], Vec::as_slice);
            if display["id"] == ID {
                listeners.len() == usize::from(expected.is_some())
                    && listeners.iter().all(|server| server["auth"] == "vnc")
                    && display["auth"] == "vnc"
            } else {
                listeners.iter().all(|server| server["family"] == "unix")
            }
        })
}

/// Classic VNC authentication uses 8 characters at most. Ask for all 8 and refuse more, so
/// nobody believes a longer password helps.
pub fn check_password(password: &str) -> Result<(), String> {
    if password.len() == 8 && password.bytes().all(|b| b.is_ascii_graphic()) {
        Ok(())
    } else {
        Err("Enter exactly 8 letters, digits or symbols without spaces. VNC ignores everything after the eighth character.".into())
    }
}

fn set_password(stream: &mut Monitor, password: &str) -> Result<(), String> {
    let body = json!({"execute":"set_password","arguments":{"protocol":"vnc","password":password,"display":ID}});
    execute(stream, body).map(drop).map_err(text)
}

fn listen(stream: &mut Monitor, address: Option<SocketAddr>) -> io::Result<Value> {
    let addresses: Vec<_> =
        address.iter().map(|a| json!({"type":"inet","host":a.ip().to_string(),"port":a.port().to_string()})).collect();
    execute(stream, json!({"execute":"display-update","arguments":{"type":"vnc","addresses":addresses}}))
}

/// Close the listener and disconnect its clients. Returns whether it was open.
/// QEMU has no command that drops a VNC client, but it drops the others when a client asks for
/// exclusive access. So replace the password with a throwaway one and sign in once that way.
fn shut(stream: &mut Monitor) -> Result<bool, String> {
    let servers = request(stream, "query-vnc-servers").map_err(text)?;
    let Some(address) = listening(&servers) else { return Ok(false) };
    guarded(&servers)?;
    let throwaway: String =
        MachineId::new_v4().as_bytes()[..8].iter().map(|byte| char::from(b'!' + byte % 94)).collect();
    set_password(stream, &throwaway)?;
    let exclusive = take_exclusive(address, &throwaway);
    listen(stream, None).map_err(text)?;
    if !confirmed(&request(stream, "query-vnc-servers").map_err(text)?, None) {
        return Err("QEMU did not close the remote display. Power the guest off to close it.".into());
    }
    exclusive.map(|_| true).map_err(|_| STILL_ATTACHED.into())
}

impl Instance {
    /// Where other VNC clients can reach this guest right now, read from QEMU.
    pub fn remote_display(&self) -> Result<Option<SocketAddr>, String> {
        let _lock = lock(&self.dir, "command.lock")?;
        let mut stream = self.monitor("commands").map_err(text)?;
        Ok(listening(&request(&mut stream, "query-vnc-servers").map_err(text)?))
    }

    /// Listen for other VNC clients with this password. An earlier listener is closed and its
    /// clients are dropped first, so a new password or port never leaves an old client attached.
    pub fn open_remote_display(&self, setting: &RemoteDisplay, password: &str) -> Result<SocketAddr, String> {
        if self.guided || self.live {
            return Err("Guided setup and live sessions never open a remote display.".into());
        }
        setting.validate().map_err(text)?;
        check_password(password)?;
        let address = SocketAddr::new(setting.address(), setting.port);
        let _lock = lock(&self.dir, "command.lock")?;
        let mut stream = self.monitor("commands").map_err(text)?;
        guarded(&request(&mut stream, "query-vnc-servers").map_err(text)?)?;
        shut(&mut stream)?;
        // The password is in place before anything listens.
        set_password(&mut stream, password)?;
        if let Err(error) = listen(&mut stream, Some(address)) {
            log::record(&self.dir, &[], &format!("Remote display could not listen on {address} and is closed."));
            return Err(format!(
                "Cannot listen on {address}. Another program may be using the port. Choose a different one. ({error})"
            ));
        }
        if !confirmed(&request(&mut stream, "query-vnc-servers").map_err(text)?, Some(address)) {
            let _ = listen(&mut stream, None);
            return Err("QEMU did not open the remote display as asked, so it was closed again.".into());
        }
        log::record(&self.dir, &[], &format!("Remote display opened on {address}."));
        Ok(address)
    }

    /// Stop listening and disconnect the clients. Fine to call when nothing listens.
    pub fn close_remote_display(&self) -> Result<(), String> {
        let _lock = lock(&self.dir, "command.lock")?;
        let mut stream = self.monitor("commands").map_err(text)?;
        let result = shut(&mut stream);
        if !matches!(result, Ok(false)) {
            log::record(&self.dir, &[], "Remote display closed.");
        }
        result.map(drop)
    }
}

/// Sign in to the listener as an exclusive RFB 3.8 client, which makes QEMU drop every other one.
fn take_exclusive(address: SocketAddr, password: &str) -> io::Result<TcpStream> {
    let refused = || io::Error::other("VNC sign-in refused");
    // A wildcard address is not a destination.
    let ip = match address.ip() {
        IpAddr::V4(ip) if ip.is_unspecified() => Ipv4Addr::LOCALHOST.into(),
        IpAddr::V6(ip) if ip.is_unspecified() => Ipv6Addr::LOCALHOST.into(),
        ip => ip,
    };
    let wait = Duration::from_secs(2);
    let mut stream = TcpStream::connect_timeout(&SocketAddr::new(ip, address.port()), wait)?;
    stream.set_read_timeout(Some(wait))?;
    stream.set_write_timeout(Some(wait))?;
    let mut version = [0; 12];
    stream.read_exact(&mut version)?;
    stream.write_all(b"RFB 003.008\n")?;
    let mut count = [0];
    stream.read_exact(&mut count)?;
    let mut types = vec![0; count[0].into()];
    stream.read_exact(&mut types)?;
    if !types.contains(&2) {
        return Err(refused());
    }
    stream.write_all(&[2])?;
    let mut challenge = [0; 16];
    stream.read_exact(&mut challenge)?;
    stream.write_all(&vnc_response(password, challenge))?;
    let mut result = [0; 4];
    stream.read_exact(&mut result)?;
    if result != [0; 4] {
        return Err(refused());
    }
    // ClientInit with the shared flag clear. ServerInit follows once the other clients are gone.
    stream.write_all(&[0])?;
    let mut init = [0; 24];
    stream.read_exact(&mut init)?;
    Ok(stream)
}

/// The answer to a VNC authentication challenge: both halves encrypted with DES under the
/// password, each key byte bit-reversed.
fn vnc_response(password: &str, mut challenge: [u8; 16]) -> [u8; 16] {
    let mut key = [0; 8];
    for (slot, byte) in key.iter_mut().zip(password.bytes()) {
        *slot = byte.reverse_bits();
    }
    for half in challenge.as_chunks_mut::<8>().0 {
        *half = des(u64::from_be_bytes(key), u64::from_be_bytes(*half)).to_be_bytes();
    }
    challenge
}

// DES is what VNC authentication is made of. It is used here only to sign in to this user's own
// QEMU with a throwaway password, never to protect anything.
fn permute(input: u64, width: u32, table: &[u8]) -> u64 {
    table.iter().fold(0, |out, &bit| out << 1 | input >> (width - u32::from(bit)) & 1)
}

fn des(key: u64, block: u64) -> u64 {
    const IP: [u8; 64] = [
        58, 50, 42, 34, 26, 18, 10, 2, 60, 52, 44, 36, 28, 20, 12, 4, 62, 54, 46, 38, 30, 22, 14, 6, 64, 56, 48, 40,
        32, 24, 16, 8, 57, 49, 41, 33, 25, 17, 9, 1, 59, 51, 43, 35, 27, 19, 11, 3, 61, 53, 45, 37, 29, 21, 13, 5, 63,
        55, 47, 39, 31, 23, 15, 7,
    ];
    const FP: [u8; 64] = [
        40, 8, 48, 16, 56, 24, 64, 32, 39, 7, 47, 15, 55, 23, 63, 31, 38, 6, 46, 14, 54, 22, 62, 30, 37, 5, 45, 13, 53,
        21, 61, 29, 36, 4, 44, 12, 52, 20, 60, 28, 35, 3, 43, 11, 51, 19, 59, 27, 34, 2, 42, 10, 50, 18, 58, 26, 33, 1,
        41, 9, 49, 17, 57, 25,
    ];
    const E: [u8; 48] = [
        32, 1, 2, 3, 4, 5, 4, 5, 6, 7, 8, 9, 8, 9, 10, 11, 12, 13, 12, 13, 14, 15, 16, 17, 16, 17, 18, 19, 20, 21, 20,
        21, 22, 23, 24, 25, 24, 25, 26, 27, 28, 29, 28, 29, 30, 31, 32, 1,
    ];
    const P: [u8; 32] = [
        16, 7, 20, 21, 29, 12, 28, 17, 1, 15, 23, 26, 5, 18, 31, 10, 2, 8, 24, 14, 32, 27, 3, 9, 19, 13, 30, 6, 22, 11,
        4, 25,
    ];
    const PC1: [u8; 56] = [
        57, 49, 41, 33, 25, 17, 9, 1, 58, 50, 42, 34, 26, 18, 10, 2, 59, 51, 43, 35, 27, 19, 11, 3, 60, 52, 44, 36, 63,
        55, 47, 39, 31, 23, 15, 7, 62, 54, 46, 38, 30, 22, 14, 6, 61, 53, 45, 37, 29, 21, 13, 5, 28, 20, 12, 4,
    ];
    const PC2: [u8; 48] = [
        14, 17, 11, 24, 1, 5, 3, 28, 15, 6, 21, 10, 23, 19, 12, 4, 26, 8, 16, 7, 27, 20, 13, 2, 41, 52, 31, 37, 47, 55,
        30, 40, 51, 45, 33, 48, 44, 49, 39, 56, 34, 53, 46, 42, 50, 36, 29, 32,
    ];
    const SHIFTS: [u32; 16] = [1, 1, 2, 2, 2, 2, 2, 2, 1, 2, 2, 2, 2, 2, 2, 1];
    const S: [[u8; 64]; 8] = [
        [
            14, 4, 13, 1, 2, 15, 11, 8, 3, 10, 6, 12, 5, 9, 0, 7, 0, 15, 7, 4, 14, 2, 13, 1, 10, 6, 12, 11, 9, 5, 3, 8,
            4, 1, 14, 8, 13, 6, 2, 11, 15, 12, 9, 7, 3, 10, 5, 0, 15, 12, 8, 2, 4, 9, 1, 7, 5, 11, 3, 14, 10, 0, 6, 13,
        ],
        [
            15, 1, 8, 14, 6, 11, 3, 4, 9, 7, 2, 13, 12, 0, 5, 10, 3, 13, 4, 7, 15, 2, 8, 14, 12, 0, 1, 10, 6, 9, 11, 5,
            0, 14, 7, 11, 10, 4, 13, 1, 5, 8, 12, 6, 9, 3, 2, 15, 13, 8, 10, 1, 3, 15, 4, 2, 11, 6, 7, 12, 0, 5, 14, 9,
        ],
        [
            10, 0, 9, 14, 6, 3, 15, 5, 1, 13, 12, 7, 11, 4, 2, 8, 13, 7, 0, 9, 3, 4, 6, 10, 2, 8, 5, 14, 12, 11, 15, 1,
            13, 6, 4, 9, 8, 15, 3, 0, 11, 1, 2, 12, 5, 10, 14, 7, 1, 10, 13, 0, 6, 9, 8, 7, 4, 15, 14, 3, 11, 5, 2, 12,
        ],
        [
            7, 13, 14, 3, 0, 6, 9, 10, 1, 2, 8, 5, 11, 12, 4, 15, 13, 8, 11, 5, 6, 15, 0, 3, 4, 7, 2, 12, 1, 10, 14, 9,
            10, 6, 9, 0, 12, 11, 7, 13, 15, 1, 3, 14, 5, 2, 8, 4, 3, 15, 0, 6, 10, 1, 13, 8, 9, 4, 5, 11, 12, 7, 2, 14,
        ],
        [
            2, 12, 4, 1, 7, 10, 11, 6, 8, 5, 3, 15, 13, 0, 14, 9, 14, 11, 2, 12, 4, 7, 13, 1, 5, 0, 15, 10, 3, 9, 8, 6,
            4, 2, 1, 11, 10, 13, 7, 8, 15, 9, 12, 5, 6, 3, 0, 14, 11, 8, 12, 7, 1, 14, 2, 13, 6, 15, 0, 9, 10, 4, 5, 3,
        ],
        [
            12, 1, 10, 15, 9, 2, 6, 8, 0, 13, 3, 4, 14, 7, 5, 11, 10, 15, 4, 2, 7, 12, 9, 5, 6, 1, 13, 14, 0, 11, 3, 8,
            9, 14, 15, 5, 2, 8, 12, 3, 7, 0, 4, 10, 1, 13, 11, 6, 4, 3, 2, 12, 9, 5, 15, 10, 11, 14, 1, 7, 6, 0, 8, 13,
        ],
        [
            4, 11, 2, 14, 15, 0, 8, 13, 3, 12, 9, 7, 5, 10, 6, 1, 13, 0, 11, 7, 4, 9, 1, 10, 14, 3, 5, 12, 2, 15, 8, 6,
            1, 4, 11, 13, 12, 3, 7, 14, 10, 15, 6, 8, 0, 5, 9, 2, 6, 11, 13, 8, 1, 4, 10, 7, 9, 5, 0, 15, 14, 2, 3, 12,
        ],
        [
            13, 2, 8, 4, 6, 15, 11, 1, 10, 9, 3, 14, 5, 0, 12, 7, 1, 15, 13, 8, 10, 3, 7, 4, 12, 5, 6, 11, 0, 14, 9, 2,
            7, 11, 4, 1, 9, 12, 14, 2, 0, 6, 10, 13, 15, 3, 5, 8, 2, 1, 14, 7, 4, 10, 8, 13, 15, 12, 9, 0, 3, 5, 6, 11,
        ],
    ];
    let rotate = |half: u64, by: u32| (half << by | half >> (28 - by)) & 0x0fff_ffff;
    let schedule = permute(key, 64, &PC1);
    let (mut c, mut d) = (schedule >> 28, schedule & 0x0fff_ffff);
    let state = permute(block, 64, &IP);
    let (mut left, mut right) = (state >> 32, state & 0xffff_ffff);
    for shift in SHIFTS {
        (c, d) = (rotate(c, shift), rotate(d, shift));
        let mixed = permute(right, 32, &E) ^ permute(c << 28 | d, 56, &PC2);
        let boxed = S.iter().enumerate().fold(0, |out, (index, sbox)| {
            let six = (mixed >> (42 - 6 * index) & 63) as usize;
            out << 4 | u64::from(sbox[(six >> 4 & 2 | six & 1) << 4 | six >> 1 & 15])
        });
        (left, right) = (right, left ^ permute(boxed, 32, &P));
    }
    permute(right << 32 | left, 64, &FP)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn servers(remote: Value, own: Value) -> Value {
        // QEMU lists displays newest first, so the one created first comes last.
        json!([{"id":"default","auth":"none","clients":[],"server":own},
               {"id":"remote","auth":"vnc","clients":[],"server":remote}])
    }
    fn unix() -> Value {
        json!([{"auth":"none","family":"unix","service":"display","host":"","websocket":false}])
    }
    fn tcp(auth: &str, host: &str) -> Value {
        json!([{"auth":auth,"family":"ipv4","service":"5901","host":host,"websocket":false}])
    }

    #[test]
    fn only_the_password_protected_display_may_listen_on_a_network() {
        let address: SocketAddr = "127.0.0.1:5901".parse().unwrap();
        let closed = servers(json!([]), unix());
        assert_eq!(listening(&closed), None);
        assert!(guarded(&closed).is_ok() && confirmed(&closed, None) && !confirmed(&closed, Some(address)));
        let open = servers(tcp("vnc", "127.0.0.1"), unix());
        assert_eq!(listening(&open), Some(address));
        assert!(confirmed(&open, Some(address)) && !confirmed(&open, None));
        assert!(!confirmed(&open, Some("0.0.0.0:5901".parse().unwrap())));
        // A session from before this feature has only the private display. Updating it would expose that one.
        let old = json!([{"id":"default","auth":"none","clients":[],"server":unix()}]);
        assert_eq!(guarded(&old).unwrap_err(), RESTART);
        // The same when the private display was created first, or the remote one asks for no password.
        let swapped = json!([closed[1], closed[0]]);
        assert!(guarded(&swapped).is_err());
        let mut open_auth = closed.clone();
        open_auth[1]["auth"] = json!("none");
        assert!(guarded(&open_auth).is_err());
        // What that mistake would look like afterwards is never accepted.
        assert!(!confirmed(&servers(json!([]), tcp("none", "127.0.0.1")), None));
        assert!(!confirmed(&servers(tcp("none", "127.0.0.1"), unix()), Some(address)));
        assert!(!confirmed(&json!({}), None) && guarded(&json!([])).is_err());
    }

    #[test]
    fn a_password_is_exactly_what_vnc_uses() {
        assert!(check_password("synth-01").is_ok());
        for bad in ["", "short", "ninechars", "seven 8!", "pässwor", "tab\tpass"] {
            assert!(check_password(bad).unwrap_err().contains("exactly 8"), "{bad}");
        }
    }

    #[test]
    fn des_matches_published_vectors() {
        assert_eq!(des(0x0123_4567_89ab_cdef, 0x4e6f_7720_6973_2074), 0x3fa4_0e8a_984d_4815);
        assert_eq!(des(0x1334_5779_9bbc_dff1, 0x0123_4567_89ab_cdef), 0x85e8_1354_0f0a_b405);
    }

    #[test]
    fn an_exclusive_sign_in_answers_the_challenge_and_a_wrong_password_is_refused() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let challenge = *b"0123456789abcdef";
        let server = std::thread::spawn(move || {
            let mut shared = Vec::new();
            for _ in 0..2 {
                let (mut client, _) = listener.accept().unwrap();
                client.write_all(b"RFB 003.008\n\x01\x02").unwrap();
                let mut hello = [0; 13];
                client.read_exact(&mut hello).unwrap();
                assert_eq!(&hello, b"RFB 003.008\n\x02");
                client.write_all(&challenge).unwrap();
                let mut answer = [0; 16];
                client.read_exact(&mut answer).unwrap();
                if answer != vnc_response("synth-01", challenge) {
                    client.write_all(&[0, 0, 0, 1]).unwrap();
                    continue;
                }
                client.write_all(&[0; 4]).unwrap();
                let mut flag = [9];
                client.read_exact(&mut flag).unwrap();
                shared.push(flag[0]);
                client.write_all(&[0; 24]).unwrap();
            }
            shared
        });
        assert!(take_exclusive(address, "synth-01").is_ok());
        assert!(take_exclusive(address, "synth-02").is_err());
        // Exactly one sign-in got through, and it asked for exclusive access.
        assert_eq!(server.join().unwrap(), [0]);
    }
}
