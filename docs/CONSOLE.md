# Controlling a guest

The test for a good console is whether someone can get into a guest, operate it and get back to the host on the first try. Power controls must remain reachable even if the guest is hung. See the [lab conditions](REFERENCE-AUDIT.md).

## What we learned at the keyboard

| Moment | VirtualBox 7.2.24 | Workstation 26H2 on Linux | BoxCraft decision |
| --- | --- | --- | --- |
| Find the guest | Inventory leads to a preview, settings and a separate machine window. | A library, tabs and thumbnail toggle coexist. A powered-off tab has an editable device summary. The console replaces the summary during the run. | Retain a selectable library. Put the preview next to the hardware. Open the live display with controls in the same window. |
| Enter | The running console showed an automatic capture notice and host key at lower right. | The status line offered click or Ctrl+G. Clicking switched the message to a Ctrl+Alt release hint. | Never capture merely because boot finished. Show instructions in a fixed strip outside the framebuffer. Click to enter. |
| Leave | The Linux default was Right Ctrl. A guest menu included the host key combination. | Held Ctrl and Alt together. The status line reverted to the entry hint and menu clicks went to the host again. | Use Ctrl+Alt to leave. Release held keys and pointer buttons on focus loss, pause or navigation. Keep a clickable toolbar escape route. |
| Send special keys | The Input menu exposed a soft keyboard and special sequences. Several became unavailable while paused. | The VM menu exposed Ctrl+Alt+Del and Linux virtual terminal combinations. | Send Ctrl+Alt+Del directly from the toolbar. Put other host-reserved combinations in **Keys**. Disable them while paused. |
| Pause | The frame dimmed, the title changed and actions dependent on a running guest became unavailable. Closing a paused guest exposed an ACPI state error. | Pause is separate from suspend. The VM log confirmed pause and unpause events when invoked via vmrun. | Indicate pause over the frozen frame. Offer Resume in place. Disable guest input and software shutdown while paused. Never infer pause from an unchanging picture. |
| Reboot or stop | Shutdown signal, forced stop and saved state have different effects. | The power submenu separated guest-aware shutdown/restart from hard reset/power-off. | Label the ACPI request **Shut down** and wait for actual exit. Explain a delayed or ignored request. Require confirmation for **Reset** and **Power off**. |
| Close | Save state was selected when the paused console closed. Cancelling left the guest paused. | Closing the tab offered background execution, power-off, suspend and cancel. We chose background and confirmed continued execution with vmrun. On reopening, the summary reported powered off even though vmrun listed the guest. | **Manager** hides the display, and **Show console** returns. For a persistent guest, offer **Keep running** on close and **Reconnect** when the manager reopens. Warn before discarding a live session. |
| Resize | A View menu offered full screen, scaled, seamless and per-screen resolution controls. | View separated fitting the guest from fitting the window, with autosizing and toolbar options. | Offer an aspect-preserving fit and a native-pixel view with panning. Translate pointer positions through the same rectangle. Keep a full-screen exit button visible. |
| Failure | A notification drawer covered some guest text. | A missing 3D backend produced a warning and software display continued. | Put diagnostics outside the guest image. Distinguish guest state, host input focus and display availability. |

## Operating the embedded console

- Press **F10** or **Alt+C** with input released to explore the **Console** menu. The same commands appear in the toolbar. On narrow windows, point at an icon to see its label and shortcut.
- Click inside the display to send keyboard and pointer input to the guest. Hold **Ctrl+Alt** to release it, then press **F11** for full screen. You can always click **Manager** to leave the display. **Show console** returns to the same guest.
- Use **Keys** for Escape, Print Screen, Super, Ctrl+Esc, Alt+Tab, Alt+F4 or Ctrl+Alt+F1 through F12. BoxCraft releases held input before sending a sequence, presses the keys in order and releases them in reverse. The toolbar sends **Ctrl+Alt+Del** directly.
- **View → Fit to window** scales the image without stretching it. **Actual size** maps one guest pixel to one physical display pixel. With input released, middle-drag or scroll to pan. **Center display** recenters the image. BoxCraft remembers the view per machine until the app closes. Fit and Actual size leave the guest resolution unchanged.
- **View → Resize guest to window** asks the guest for a display the size of the console area, in physical pixels. BoxCraft waits until the area has held still for 0.4 seconds, asks once per size, and keeps requests between 320 × 200 and the viewer's 8192 × 8192, 16-megapixel canvas limit. The image stays fitted while the guest decides. The guest's display driver makes the change: a Linux guest on its virtio display follows, while firmware, boot menus and guests without a virtio display driver keep their size. After four seconds at a different size, the line below the display names the size the guest is using. A guest on Standard VGA keeps a fixed size, and the line names **Settings → Display** as the place to change it. The choice is offered on Linux only.
- **Settings → Display** picks the virtual display adapter of a QEMU guest on Linux: **Automatic**, **Standard VGA** or **VirtIO**. Automatic gives a 64-bit guest VirtIO and a 32-bit guest Standard VGA. Standard VGA is the compatible choice for a guest without a VirtIO display driver. Resize guest to window needs VirtIO. The setting applies at the next start of a disk guest or live ISO, and the machine overview shows the adapter in use. The CLI takes `--display auto|vga|virtio` on `create` and `edit`. Software emulation with `--emulate-with` always uses Standard VGA. Hyper-V and Apple guests ignore the setting, and it is not shown there.
- **Screenshot** writes an original-resolution, guest-only PNG with craft-png in the **Screenshots** folder beside the library. The file includes the entire guest display even when only part of it is visible.
- **Send a file.** On Linux, drop one file from the host onto the console of a running disk guest. BoxCraft suggests a path under `/tmp`. Edit it, then choose **Send file**. The CLI equivalent is `boxcraft-cli send-file UUID FILE GUEST-PATH`. This works only when the guest runs [qemu-guest-agent](https://www.qemu.org/docs/master/interop/qemu-ga.html) and the machine was started by a BoxCraft version that adds the agent channel. BoxCraft cannot install the agent for you. Files are limited to 64 MiB and held in host memory during the copy. An existing guest path is never overwritten. The agent writes with its own guest privileges, and guest policy such as SELinux can refuse a folder. There is no transfer from guest to host, no folder copy and no cancel. Live ISO and guided installation sessions do not offer it.
- **Devices** appears for eligible persistent guests. **Eject installer ISO** requests removal of the manual installer. NAT guests offer **Connect network** and **Disconnect network** for the virtual cable. These commands leave the saved settings alone. **Machine → Port forwarding** edits TCP and UDP rules while the machine is off. A NAT boot listens on the host’s IPv4 loopback address for configured ports. Live ISO and guided installation sessions run offline with no port forwarding. **Machine → Shared folders** offers host folders to the next disk boot on Linux and shows the command a Linux guest runs to mount each one.
- **Shut down** sends an ACPI request. A guest without ACPI support may keep running. **Power off** cuts power after confirmation and can corrupt a writable disk. **Pause** freezes the guest in memory and keeps it open.
- **Detach console** in the manager leaves a persistent VM running in the background. The same choice appears as **Keep running** when closing BoxCraft. Use **Reconnect** after reopening the app. A live ISO session ends when you confirm closing the app and loses all guest changes. Detaching does not save RAM across a host reboot. On Linux, a selected background guest also offers **Pause** or **Resume**, **Shut down**, **Reset…** and **Power off…** in the manager, its row menu and the Machine menu, so you can stop it without reconnecting. Reset and power-off ask for confirmation. Shut down is unavailable while the guest is paused.
- The manager samples disk reads and writes for the attached persistent guest while its details are visible. Totals come from QEMU, update about every three seconds and cover the current run. An unavailable reading is hidden.

### Host shortcuts

Hold **Ctrl+Alt** to release guest input first. The guest has priority while captured, including for Alt, F10 and F11. Close an open menu before using a host shortcut.

| Keys | Action |
| --- | --- |
| Ctrl+G | Give the guest keyboard and pointer input. |
| Ctrl+M | Switch between the attached console and the manager. |
| Ctrl+P | Pause or resume the guest. |
| Ctrl+Del | Send Ctrl+Alt+Del to the running guest. |
| Ctrl+Shift+S | Save the current guest framebuffer as a PNG. |
| Ctrl+R | Ask to reset the running guest. Confirmation is required. |
| Esc | Cancel a pending reset, power-off or close request. |
| F10 | Focus the console menu bar. Use arrows and Enter to select a command. |
| F11 | Toggle full screen. |

## The Mac console

On macOS the desktop shows the guest in the embedded console above, for a live ISO and for a disk guest. Keyboard, pointer buttons, wheel, **Keys**, **Ctrl+Alt+Del**, **Pause**, **Screenshot**, **Shut down** and **Power off** work as on Linux. Hold **Control+Option** to release input. **Reset** cuts power and starts the same machine again, because Apple's framework has no reset. **Shut down** presses the virtual power button, so a guest without a power-button handler keeps running. The session ends with the console: there is no **Detach console**, **Keep running** or **Devices** menu, and closing BoxCraft powers the guest off after confirmation. The guest display starts at 1024 × 768 and follows resolution changes the guest makes. How a graphical guest's pointer is drawn has not been checked yet. See [how the frames are obtained](HOSTS.md#macos-handoff-test).

The CLI opens the guest in a separate native window titled after the machine. Its toolbar reports the actual VM state. Click the display or choose **Focus Guest** to send input to it, and use **Full Screen** to expand the native console. **Manager** switches to the launching BoxCraft window without stopping or hiding the guest. It is not shown when the console was launched from the CLI.

**Pause** freezes the machine in memory and **Resume** continues it. **Shut Down** asks the guest to shut down and leaves the window open until the guest stops. If it does not respond, **Power Off…** requires a separate confirmation and can lose guest data. Closing the native console or quitting its process through its app menu offers the available shutdown choices; cancel leaves the guest running. The footer reports whether the VM has a writable disk, read-only ISO and NAT, or is an offline live preview.

These controls are available with the Apple backend on macOS 13 and later. The embedded console's key sequences, screenshots and reset are not available in the native window.

## Transport and scope

On Linux the desktop displays one embedded guest at a time. For a disposable live boot, QEMU starts stopped. BoxCraft negotiates [QMP](https://www.qemu.org/docs/master/interop/qmp-spec.html) over child stdio and a private [RFB 3.8](https://www.rfc-editor.org/rfc/rfc6143.html) display connection, then resumes the CPUs. The display socket is inside a mode-0700 temporary directory. Persistent guests use private Unix sockets for the display and QMP, with separate monitor and command connections. The control and display protocols open no TCP listeners. The raw display reader bounds dimensions, validates rectangles and replaces the previous frame.

The live CLI keeps a separate GTK console on Linux, VMConnect on Windows and a native window on macOS. The macOS desktop reads frames from the Apple helper over a private socket pair. Embedded input targets a US keyboard. USB tablet input is enabled for modern guests. Legacy pointer behavior depends on guest drivers. Additional keyboard layouts, relative pointer games, guest clipboard sharing and saving running memory to disk remain future work.

On Windows the desktop console sends the pointer to Hyper-V's synthetic mouse: absolute position, left, middle and right buttons pressed and released separately so drags work, and one wheel step per notch. Frames and input share one loop, so only the latest position before a click, key or frame is sent. A guest that has not loaded a Hyper-V mouse driver has no pointer. That covers boot menus, FreeDOS and older systems in a Generation 1 VM. The first click there says "No pointer" in the status line, and the keyboard still works.

## Guest resolution

- **Linux/QEMU:** The embedded console follows guest-initiated framebuffer size changes. Resizing the BoxCraft window scales the existing image. With **View → Resize guest to window** it also sends an RFB SetDesktopSize request, which QEMU passes to a guest whose [display adapter](#operating-the-embedded-console) is VirtIO. The guest driver still has to accept it.
- **macOS/Apple Virtualization:** The embedded console follows guest-initiated size changes and scales the image like Linux. In the CLI's native window on macOS 14 and later, resizing requests a new resolution from the guest. The guest display driver still has to accept it. On macOS 13, there is no resize request.
- **Windows/Hyper-V:** VMConnect owns display sizing. Resizing depends on the guest and session mode; BoxCraft does not force Enhanced Session Mode or change host settings.

## What we verified in BoxCraft

On 2026-12-19 we drove a 1000 × 700 Linux desktop on an isolated X display with KVM. The library entries were test data. [The guest displays](../README.md) came from live VMs.

- **Debian 13.8** started with a 640 × 480 boot menu, then switched to the graphical installer at 1280 × 800. Arrow keys and Enter worked. In the scaled installer, clicking two language rows changed the selection to the expected languages. We stopped before installation.
- **Pause and return.** The display dimmed and stopped accepting input. The central Resume button resumed the same installer. We used Manager, checked the live preview, then returned with Show console. Cancelling Reset kept the installer open. Confirming it brought back the boot menu.
- **Persistent guest.** We booted an empty BIOS disk, opened the Keys menu and switched the 720 × 400 firmware display to Actual size. Detaching and reconnecting retained the view and pause state. Choosing Keep running closed the manager. Reopening the library found the background guest and reconnected to the same paused frame. Resuming and confirming Power off returned it to Powered off.
- **Network controls.** We staged TCP and UDP rules with the same host port on a disconnected guest and checked both entries in the test library. On a separate NAT guest, the Devices menu disconnected and reconnected the virtual cable. Both requests received confirmation from QEMU.
- **Guest resize.** On 2026-12-20 we started Ubuntu Server 24.04.5 from its live ISO as a 64-bit disk guest and reconnected. After **View → Resize guest to window**, the 1280 × 800 console changed to the 1000 × 570 console area. Shrinking the window to 800 × 600 gave 800 × 470. Growing it to 1400 × 900 gave 1280 × 768, because the Linux text console cannot exceed its boot size, and the note below the display named that size. A guest left running on the earlier VGA adapter stayed at 1280 × 800 with a note. A 32-bit FreeDOS live boot reported the adapter refusal. No graphical desktop guest was tested.
- **Display adapter.** On 2026-12-20 we started disk guests from the CLI with each setting and read the QEMU arguments: an untouched 64-bit machine and `virtio` had virtio-vga, `vga` had VGA, an untouched 32-bit machine had VGA and a 32-bit machine set to `virtio` had virtio-vga. The Debian 13.8 boot menu drew on a 64-bit guest with Standard VGA and with VirtIO, and the FreeDOS 1.4 menu drew on a 32-bit guest with each. The CLI live boot gave the same devices and FreeDOS menu. A library whose setting was never changed, or was set back to Automatic, had no `display` key. In the desktop we saved Standard VGA from Settings, saw it in the overview, started the guest and chose **Resize guest to window**, and the line below the display pointed to Settings → Display. Windows guests, UEFI boot, an installed desktop guest and a guest driver switching adapters between boots were not tested.
- **UEFI on the virtio display.** The same day we ran UEFI guests with OVMF from Fedora's edk2-ovmf 20260812 package. Debian 13.8 booted as a live ISO in the embedded console and in the CLI's GTK console, as an installer beside a new disk, and from an imported disk without the ISO. Each showed the firmware logo, the 800 × 600 GRUB menu and the 1280 × 800 graphical installer. Ubuntu Server 24.04.5 under UEFI followed **Resize guest to window** from 1280 × 800 to 1000 × 570. A request made at the Debian boot menu produced the note, the installer then came up at the console's size and the note went away. No Windows guest has been tested on this adapter.
- **Small windows.** We opened a persistent guest with a long name at 1000 × 700, then resized to 790 × 520 and 640 × 430. The title shortened and toolbar labels collapsed to icons. We opened the Console menu with Alt+C and with F10 followed by Down. We panned the paused Debian display at actual size with a middle drag.
- **Keyboard control.** Ctrl+G gave input to Debian. Down selected a different installer entry, Tab opened its boot options and Escape returned to the boot menu. After releasing input, we paused and resumed with Ctrl+P, cancelled a Ctrl+R request with Escape, saved a PNG with Ctrl+Shift+S, sent Ctrl+Alt+Del with Ctrl+Del and switched to the manager with Ctrl+M.
- **Attached devices.** The test disk reported 512 bytes read and zero written at the Debian menu. After **Devices → Eject installer ISO**, the manager reported the optical drive as empty. The guest stayed running.
- **FreeDOS 1.4** accepted arrow keys, Enter, `ver`, `dir` and `mem`. The legacy BIOS guest reached a working shell with [a LiveCD package warning](HOSTS.md#linux). Ctrl+Alt returned control to the host. The toolbar’s Ctrl+Alt+Del rebooted FreeDOS. The boot menu ignored the ACPI request, and the console correctly continued to report Running. Cancelling close preserved the session. Confirmed power-off returned to the library, while confirming close ended both processes.
- **Capture.** The Screenshot command produced guest-only PNGs at the original pixel dimensions. We used separate application captures to show the toolbar, hints, preview and pause state. Full-screen window management, physical keyboards with other layouts and multi-monitor behavior still need desktop tests.

![The frozen Debian display during pause. A central Resume guest action stays available while reset, special keys and guest shutdown are disabled.](paused.png)

## Repeatable control checks

1. Start a trusted live image. Watch a firmware or installer menu appear before clicking. Confirm the host still has input.
2. Click a safe blank area, move the installer selection with an arrow key and check the image. Hold Ctrl+Alt to return to the host. Try losing focus while holding Shift.
3. Pause. Inspect the status, resume, then hide the console. Verify the preview updates and opening the console returns to the same boot.
4. Save a screenshot and inspect dimensions. Change window size, toggle full screen and check pointer targets at all four corners.
5. Cancel a reset and a window close. Verify the guest is still up. Confirm a reset, then request a guest shutdown. On unresponsive media confirm power-off. The original ISO must remain unchanged.
6. Switch to **Actual size** on a guest larger than the window. Release input and pan to an edge. Click a known control, check the target, then return to **Fit to window**. Compare the screenshot dimensions in both modes.
7. On a disposable disk-backed test machine, choose **Keep running** on close. Relaunch with the same library and reconnect. Check that the guest has not rebooted. Test **Devices** with a nonessential manual installer and NAT. Verify the effect in the guest and inspect the command response below the display.
8. Run the opt-in automated transport test on Linux with a trusted x86 BIOS image.

```sh
BOXCRAFT_TEST_ISO=/path/to/installer.iso cargo test --locked -p boxcraft-host embedded_console_roundtrip -- --ignored
```
