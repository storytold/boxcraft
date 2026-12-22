//! Bounded, one-request protocol behind OS-owned SSH authentication.
use boxcraft_engine::{Control, Disk, Host, Machine, MachineId, Manager, Passthrough, Status};
use clap::{Subcommand, ValueEnum};
use craft_jsonrpc::{LineError, read_line};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    io::{self, BufRead, BufReader, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    str::FromStr,
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

pub mod pve;

#[derive(Clone, Copy, ValueEnum, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Power {
    Pause,
    Resume,
    Shutdown,
    Reset,
    Off,
}

impl Power {
    pub fn control(self, confirm: bool) -> Result<Control, &'static str> {
        Ok(match self {
            Self::Pause => Control::Pause,
            Self::Resume => Control::Resume,
            Self::Shutdown => Control::Shutdown,
            Self::Off if confirm => Control::PowerOff,
            Self::Reset if confirm => Control::Reset,
            _ => return Err("Unsaved changes may be lost. Add --confirm to continue."),
        })
    }
}

const VERSION: u16 = 1;
const SUBSYSTEM: &str = "boxcraft-provider";
const MAX_REQUEST: usize = 4096;
const MAX_REPLY: usize = 1024 * 1024;
const TIMEOUT: Duration = Duration::from_secs(45);
type Error = Box<dyn std::error::Error>;

#[derive(Clone)]
pub struct Destination(String);

impl Destination {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl FromStr for Destination {
    type Err = &'static str;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        // A host name/IP or trusted local SSH alias, never an option or a URI.
        let (user, host) = value.rsplit_once('@').map_or((None, value), |(u, h)| (Some(u), h));
        let valid_user = |s: &str| {
            !s.is_empty() && !s.starts_with('-') && s.bytes().all(|c| c.is_ascii_alphanumeric() || b"_.-".contains(&c))
        };
        let valid_host = !host.is_empty()
            && !host.starts_with('-')
            && host.bytes().all(|c| c.is_ascii_alphanumeric() || b"_.:-[]".contains(&c));
        if value.len() <= 255 && user.is_none_or(valid_user) && valid_host {
            Ok(Self(value.to_owned()))
        } else {
            Err("Supply an SSH hostname, IP, or config alias, optionally preceded by user@.")
        }
    }
}

#[derive(Serialize, Deserialize, Subcommand)]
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
    /// Send power control. Off and reset require --confirm.
    Power {
        id: MachineId,
        action: Power,
        #[arg(long)]
        confirm: bool,
    },
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    version: u16,
    command: Operation,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Reply {
    version: u16,
    result: Result<Value, String>,
}

fn frame(input: &mut impl BufRead, max: usize) -> Result<Vec<u8>, Error> {
    match read_line(input, max) {
        Ok(Some(line)) => Ok(line),
        Ok(None) => Err("Missing provider protocol message".into()),
        Err(LineError::TooLong) => Err("Provider protocol message exceeds the size limit".into()),
        Err(LineError::Io(err)) => Err(err.into()),
    }
}

fn write_frame(output: &mut impl Write, value: &impl Serialize, max: usize) -> Result<(), Error> {
    let mut bytes = serde_json::to_vec(value)?;
    if bytes.len() >= max {
        return Err("Provider protocol message exceeds the size limit".into());
    }
    bytes.push(b'\n');
    output.write_all(&bytes)?;
    output.flush()?;
    Ok(())
}

pub fn request(destination: &Destination, ssh_config: Option<&Path>, operation: Operation) -> Result<Value, Error> {
    if let Operation::Power { action, confirm, .. } = &operation {
        action.control(*confirm)?;
    }
    let mut command = Command::new("ssh");
    if let Some(config) = ssh_config {
        command.arg("-F").arg(config);
    }
    command.args([
        "-T",
        "-oBatchMode=yes",
        "-oStrictHostKeyChecking=yes",
        "-oClearAllForwardings=yes",
        "-oForwardAgent=no",
        "-oForwardX11=no",
        "-oControlMaster=no",
        "-oControlPath=none",
        "-oPermitLocalCommand=no",
        "-oRemoteCommand=none",
        "-oConnectTimeout=10",
        "-oServerAliveInterval=10",
        "-oServerAliveCountMax=2",
        "-s",
        "--",
        &destination.0,
        SUBSYSTEM,
    ]);
    transact_client(&mut command, operation, TIMEOUT)
}

/// What a host turned out to be when asked. Never inferred from its name.
pub enum Remote {
    /// BoxCraft's own provider answered.
    Provider(HostReport, Vec<Machine>),
    /// No BoxCraft provider, but the host answered `pvesh get /version`.
    Node(pve::Node, Vec<pve::NodeMachine>),
}

/// Ask for BoxCraft's provider first, as before. Only when that fails, ask whether the host is a
/// `pvesh` node. Both probes are read-only.
pub fn detect(destination: &Destination, ssh_config: Option<&Path>) -> Result<Remote, Error> {
    let provider = (|| -> Result<Remote, Error> {
        let host = serde_json::from_value(request(destination, ssh_config, Operation::Host {})?)?;
        let machines = serde_json::from_value(request(destination, ssh_config, Operation::List {})?)?;
        Ok(Remote::Provider(host, machines))
    })();
    let first = match provider {
        Ok(remote) => return Ok(remote),
        Err(error) => error,
    };
    let node = pve::Node::probe(destination, ssh_config).and_then(|node| {
        let machines = node.list()?;
        Ok(Remote::Node(node, machines))
    });
    node.map_err(|second| {
        format!("No BoxCraft provider answered ({first}), and the host did not answer as a pvesh node ({second})")
            .into()
    })
}

#[derive(Deserialize)]
pub struct MachineStatus {
    pub id: MachineId,
    pub state: Option<String>,
    pub disk: Option<Disk>,
}

pub fn machine_status(destination: &Destination, id: MachineId) -> Result<MachineStatus, Error> {
    let reply: MachineStatus = serde_json::from_value(request(destination, None, Operation::Status { id })?)?;
    if reply.id != id {
        return Err("Provider returned state for another machine".into());
    }
    Ok(reply)
}

/// Bounded control surface for the desktop. Force-off and reset remain CLI-only.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RemoteControl {
    Start,
    Pause,
    Resume,
    Shutdown,
}

impl RemoteControl {
    fn operation(self, id: MachineId) -> Operation {
        let action = match self {
            Self::Start => return Operation::Start { id },
            Self::Pause => Power::Pause,
            Self::Resume => Power::Resume,
            Self::Shutdown => Power::Shutdown,
        };
        Operation::Power { id, action, confirm: false }
    }

    /// Make exactly one request. A lost reply does not imply that the command failed.
    pub fn send(self, destination: &Destination, id: MachineId) -> Result<(), Error> {
        let reply = request(destination, None, self.operation(id))?;
        if reply.get("id") != Some(&json!(id)) {
            return Err("Provider acknowledged a different machine".into());
        }
        Ok(())
    }
}

#[derive(Deserialize)]
pub struct HostReport {
    pub host: ServerHost,
    pub operations: Capabilities,
}

#[derive(Deserialize)]
pub struct ServerHost {
    pub os: String,
    pub arch: String,
    pub backend: String,
    pub status: BackendStatus,
}

#[derive(Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum BackendStatus {
    Available,
    NativeReady,
    Unavailable { reason: String },
    Planned,
    Unsupported,
}

#[derive(Deserialize)]
pub struct Capabilities {
    pub managed_state: bool,
    pub start_from_disk: bool,
    pub power: bool,
}

fn transact_client(command: &mut Command, operation: Operation, timeout: Duration) -> Result<Value, Error> {
    let deadline = Instant::now() + timeout;
    let mut ssh = command.stdin(Stdio::piped()).stdout(Stdio::piped()).spawn()?;
    let mut input = ssh.stdin.take().expect("piped SSH input");
    let stdout = ssh.stdout.take().expect("piped SSH output");
    let (sender, receiver) = mpsc::sync_channel(1);
    let timeout_message = "SSH provider request timed out. Check guest status before retrying a control.";
    let worker = thread::Builder::new().spawn(move || {
        let result = (|| -> Result<Reply, Error> {
            write_frame(&mut input, &Request { version: VERSION, command: operation }, MAX_REQUEST)?;
            drop(input);
            let mut output = BufReader::new(stdout);
            let reply = serde_json::from_slice(&frame(&mut output, MAX_REPLY)?)?;
            if !output.fill_buf()?.is_empty() {
                return Err("Unexpected extra output from the provider".into());
            }
            Ok(reply)
        })();
        let _ = sender.send(result.map_err(|error| error.to_string()));
    });
    let response = (|| -> Result<(Reply, std::process::ExitStatus), Error> {
        worker?;
        let reply =
            receiver.recv_timeout(deadline.saturating_duration_since(Instant::now())).map_err(
                |error| match error {
                    mpsc::RecvTimeoutError::Timeout => timeout_message,
                    mpsc::RecvTimeoutError::Disconnected => "SSH provider response reader failed",
                },
            )??;
        // EOF alone does not guarantee that the SSH child exited.
        loop {
            if let Some(status) = ssh.try_wait()? {
                break Ok((reply, status));
            }
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(timeout_message.into());
            }
            thread::sleep(left.min(Duration::from_millis(10)));
        }
    })();
    if response.is_err() {
        // Do not retry. Closing this SSH connection cannot undo a remote mutation.
        let _ = ssh.kill();
        let _ = ssh.wait();
    }
    let (reply, status) = response?;
    if !status.success() {
        return Err(format!("SSH provider connection failed ({status})").into());
    }
    if reply.version != VERSION {
        return Err("Unsupported provider protocol version".into());
    }
    reply.result.map_err(Into::into)
}

pub fn serve(library: Option<PathBuf>, allow_power: bool) -> Result<(), Error> {
    exchange(library, allow_power, &mut io::stdin().lock(), &mut io::stdout().lock())
}

fn exchange(
    library: Option<PathBuf>,
    allow_power: bool,
    input: &mut impl BufRead,
    output: &mut impl Write,
) -> Result<(), Error> {
    let result = (|| -> Result<Value, Error> {
        let req: Request = serde_json::from_slice(&frame(input, MAX_REQUEST)?)?;
        if req.version != VERSION {
            return Err("Unsupported provider protocol version".into());
        }
        execute(req.command, library, allow_power)
    })();
    let mut reply = Reply { version: VERSION, result: result.map_err(|err| err.to_string()) };
    if serde_json::to_vec(&reply)?.len() >= MAX_REPLY {
        reply.result = Err("Provider reply is too large; use a smaller server inventory.".into());
    }
    write_frame(output, &reply, MAX_REPLY)
}

fn execute(operation: Operation, library: Option<PathBuf>, allow_power: bool) -> Result<Value, Error> {
    let headless_power = cfg!(all(target_os = "linux", target_arch = "x86_64"));
    let managed_state = headless_power || cfg!(all(target_os = "macos", target_arch = "aarch64"));
    let power_enabled = headless_power && allow_power;
    match operation {
        Operation::Host {} => {
            let host = Host::probe();
            let start_from_disk = power_enabled && matches!(host.status, Status::Available { .. });
            Ok(json!({
                "host": host,
                "operations": {
                    "list": true, "status": true, "managed_state": managed_state,
                    "start_from_disk": start_from_disk, "power": power_enabled, "interactive_console": false
                },
            }))
        }
        Operation::List {} => Ok(json!(Manager::open(library)?.machines())),
        Operation::Status { id } => {
            let manager = Manager::open(library)?;
            let machine = manager.get(id)?;
            let state = if managed_state { Some(manager.machine_state(id)?) } else { None };
            Ok(json!({"id": id, "state": state, "install": manager.install_state(id), "disk": machine.disk }))
        }
        Operation::Start { .. } | Operation::Power { .. } if !power_enabled => {
            Err("Remote power is not enabled on this server or supported by its host backend.".into())
        }
        Operation::Start { id } => {
            let manager = Manager::open(library)?;
            let _session = manager.start(id, None, &Passthrough::default())?;
            Ok(json!({"id": id, "state": manager.machine_state(id)?}))
        }
        Operation::Power { id, action, confirm } => {
            let control = action.control(confirm)?;
            Manager::open(library)?.control(id, control)?;
            Ok(json!({"id": id, "requested": format!("{control:?}")}))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn transact(library: Option<PathBuf>, allow_power: bool, bytes: &[u8]) -> Reply {
        let mut input = bytes;
        let mut output = Vec::new();
        exchange(library, allow_power, &mut input, &mut output).unwrap();
        serde_json::from_slice(&output).unwrap()
    }

    fn operation(library: Option<PathBuf>, allow_power: bool, operation: Operation) -> Result<Value, String> {
        let bytes = serde_json::to_vec(&Request { version: VERSION, command: operation }).unwrap();
        let reply = transact(library, allow_power, &bytes);
        assert_eq!(reply.version, VERSION);
        reply.result
    }

    #[test]
    fn ssh_destinations_cannot_be_options_or_shell_arguments() {
        for name in ["boxcraft-lab", "builder@192.0.2.4", "builder@[2001:db8::4]"] {
            assert!(name.parse::<Destination>().is_ok(), "{name}");
        }
        for name in ["-oProxyCommand=x", "user@-p22", "a b", "a;ls", "a@b@c", "ssh://host", "a%h", "user\n@host"] {
            assert!(name.parse::<Destination>().is_err(), "{name}");
        }
    }

    #[test]
    fn server_reports_its_platform_and_reads_only_its_selected_inventory() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("library.json");
        let mut manager = Manager::open(Some(path.clone())).unwrap();
        let id =
            manager.create(boxcraft_engine::Definition { name: "Test guest".into(), ..Default::default() }).unwrap();
        let use_library = || Some(path.clone());
        let host = operation(use_library(), false, Operation::Host {}).unwrap();
        assert_eq!(host["host"]["os"], std::env::consts::OS);
        assert_eq!(host["operations"]["power"], false);
        assert_eq!(host["operations"]["interactive_console"], false);
        let list = operation(use_library(), false, Operation::List {}).unwrap();
        assert_eq!(list[0]["id"], json!(id));
        let status = operation(use_library(), false, Operation::Status { id }).unwrap();
        assert_eq!(status["id"], json!(id));
        assert_eq!(status["disk"], Value::Null);
        if host["operations"]["managed_state"] == true {
            assert_eq!(status["state"], "off");
        } else {
            assert_eq!(status["state"], Value::Null);
        }
        if !cfg!(all(target_os = "linux", target_arch = "x86_64")) {
            let host = operation(use_library(), true, Operation::Host {}).unwrap();
            assert_eq!(host["operations"]["start_from_disk"], false);
        }
        assert!(operation(use_library(), false, Operation::Status { id: MachineId::new_v4() }).is_err());
        assert!(operation(use_library(), false, Operation::Start { id }).unwrap_err().contains("not enabled"));
        assert!(
            operation(use_library(), false, Operation::Power { id, action: Power::Off, confirm: true })
                .unwrap_err()
                .contains("not enabled")
        );
    }

    #[cfg(unix)]
    #[test]
    fn stalls_before_eof_or_process_exit_are_bounded() {
        for script in [
            "cat >/dev/null; exec sleep 10",
            "cat >/dev/null; printf '{\"version\":1,\"result\":{\"Ok\":null}}\n'; exec sleep 10",
            "cat >/dev/null; printf '{\"version\":1,\"result\":{\"Ok\":null}}\n'; exec 1>&-; exec sleep 10",
        ] {
            let mut command = Command::new("sh");
            command.args(["-c", script]);
            let start = Instant::now();
            let error = transact_client(&mut command, Operation::Host {}, Duration::from_millis(100)).unwrap_err();
            assert!(error.to_string().contains("timed out"), "{error}");
            assert!(start.elapsed() < Duration::from_secs(2));
        }
    }

    #[test]
    fn desktop_control_maps_only_typed_safe_operations_to_the_same_id() {
        let id = MachineId::new_v4();
        for (control, action) in
            [(RemoteControl::Pause, "pause"), (RemoteControl::Resume, "resume"), (RemoteControl::Shutdown, "shutdown")]
        {
            assert_eq!(
                serde_json::to_value(control.operation(id)).unwrap(),
                json!({
                    "operation": "power", "id": id, "action": action, "confirm": false,
                })
            );
        }
        assert_eq!(
            serde_json::to_value(RemoteControl::Start.operation(id)).unwrap(),
            json!({"operation":"start", "id":id})
        );
    }

    #[test]
    fn rejects_wrong_version_extra_fields_unknown_actions_and_oversize_requests() {
        let input = [
            br#"{"version":2,"command":{"operation":"host"}}"#.as_slice(),
            br#"{"version":1,"command":{"operation":"list","path":"foreign.json"}}"#.as_slice(),
            br#"{"version":1,"command":{"operation":"console"}}"#.as_slice(),
            &vec![b'x'; MAX_REQUEST + 1],
        ];
        for request in input {
            assert!(transact(None, false, request).result.is_err());
        }
        assert!(Power::Off.control(false).is_err());
        assert!(Power::Reset.control(false).is_err());
    }
}
