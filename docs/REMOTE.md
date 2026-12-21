# Use another computer as a BoxCraft provider

The CLI can inspect a BoxCraft library on another computer. The host runs the
engine and owns the VM definitions, disks and state. No passwords, private keys,
guest files or console traffic pass through a BoxCraft service.

## Set up the host

Install `boxcraft-server` built from this revision and the OS's OpenSSH Server.
Use a dedicated unprivileged host account and library. Register the fixed
subsystem in the host's `sshd_config`:

```text
Subsystem boxcraft-provider /opt/boxcraft/boxcraft-server --library /var/lib/boxcraft/library.json
```

On Windows use [Windows OpenSSH Server](https://learn.microsoft.com/windows-server/administration/openssh/openssh_server_configuration),
whose configuration defaults to `%ProgramData%\ssh\sshd_config`. Put the
executable in an administrator-controlled location whose path has no spaces
([Windows OpenSSH subsystem caveat](https://learn.microsoft.com/powershell/scripting/learn/remoting/ssh-remoting-in-powershell)):

```text
Subsystem boxcraft-provider C:/BoxCraft/boxcraft-server.exe
```

With no `--library`, the provider uses the SSH account's default BoxCraft
library. Validate the OpenSSH configuration and restart or reload OpenSSH
through your normal host administration procedure. BoxCraft does not open a
second listener. As an alternative to the standalone binary, the desktop
executable can be the subsystem with `--serve-provider`; it runs the same
protocol without opening a window. Prefer `boxcraft-server.exe` on Windows.

Authenticate with public keys: create a client key locally using OpenSSH
(`ssh-keygen -t ed25519 -f ~/.ssh/boxcraft_provider`), and install **only its
public key** in the dedicated server account's authorized keys. Verify the
server's host-key fingerprint through a trusted independent channel before
adding it to the client's OpenSSH known hosts. Never distribute the private key
or disable host-key checking. Limit the SSH service to the intended listeners,
accounts and network. Subsystem registration alone **does not** revoke shell
access for an SSH account. If an account must be provider-only, enforce that
restriction in the SSH server policy (forced provider command, no shell,
PTY, forwarding, SFTP or other subsystems), and test that alternative SSH
requests are refused before sharing that account.

## View a provider in the desktop

Under **This computer**, choose **Remote Host…**. Enter the host name or alias
from your normal OpenSSH configuration and select **Connect**. The separate
view shows the provider’s platform, virtualization availability and its
machine inventory. Select **Check status** for a machine when the provider supports managed
state. An opted-in Linux x86-64 provider can offer **Start from disk**,
**Pause**, **Resume**, or **Shut down**, based on its capabilities and the
selected machine’s last status. Status expires for controls after 15 seconds.
Check again after a command or connection error: the desktop never assumes a
new state or retries automatically. **Back to This Computer** restores the
local view without waiting, but does not cancel a command already sent.
The app does not save the host name or any SSH credentials. Remote force-off,
reset, and console controls are not part of this view.

## Use the provider

Configure the account, identity and non-default port as needed in a normal
OpenSSH client host entry, e.g. `boxcraft-lab`. The CLI uses the regular
known-hosts checks and accepts `--ssh-config FILE` for an alternate client
configuration:

```sh
boxcraft-cli remote boxcraft-lab host
boxcraft-cli remote boxcraft-lab list
boxcraft-cli remote boxcraft-lab status 00000000-0000-0000-0000-000000000000
```

Host, inventory and definition status use the same protocol on supported builds
regardless of operating system. When the engine has no managed-session backend,
the status response reports `state: null`, not a guess that the guest is off. Disk-start availability also checks the
server account’s KVM probe; per-machine and QEMU preflight still apply.
Apple silicon can report its engine’s disk-lease-based running state, but it
does not start its guests from SSH. Windows currently reports
definitions only, without Hyper-V managed start or power control. On Linux x86-64, the administrator can opt in with server
`--allow-power` (desktop counterpart: `--allow-provider-power`); normal guest,
disk and device checks still apply. Use `remote boxcraft-lab start ID` for
an existing server-side disk or `remote boxcraft-lab power ID shutdown` for a
graceful shutdown request. Off and reset require explicit confirmation. A
connection loss or 45-second client deadline during a power request has an uncertain outcome; check status
before trying again.

The current CLI has no remote console, file transfer, installation, guest
input, device forwarding or discovery. The provider uses a bounded, versioned JSON message, one request
per authenticated SSH subsystem session. It does not accept executable names,
arbitrary commands, or client-supplied file paths.

## Verify independent provider sessions

On a Linux x86-64 system with KVM, QEMU and SeaBIOS, use the disposable,
offline boot-sector fixture. It creates a separate private library and
sparse disk, never connects to an existing VM, and tests only the provider
process lifetime (not SSH authentication):

```sh
cargo build --locked -p boxcraft-cli -p boxcraft-server
python3 scripts/smoke-provider.py target/debug/boxcraft-cli target/debug/boxcraft-server
```

The fixture checks that a disk guest survives the start process exiting, that
independent requests see the same guest and disk, and that power-off requires
confirmation. CI always runs the read-only provider checks and explicitly
reports when no KVM device is exposed. An exposed but unusable KVM device,
or a failure starting or stopping the guest, fails the check.
