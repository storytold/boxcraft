# Keeping screenshots current

Refresh the affected images in the same change as a visible update to the manager, installer flow, guest controls or guest media. Review the README at normal GitHub width. Keep the existing filenames when the workflow still makes sense. Update the alt text, dimensions, captions and [guest attribution](../ATTRIBUTION.md) when their content changes.

## Capture a candidate set

On a Linux x86-64 development host, use KVM, QEMU with SeaBIOS and VNC, Xvfb, xvfb-run, xauth and Python 3 with python-xlib and Pillow built with XCB support. Run from the repository root.

```sh
# First run downloads the catalog versions of Debian and FreeDOS, about 1 GiB.
scripts/capture-screenshots.sh --download
# Reuse the cached media on subsequent runs.
scripts/capture-screenshots.sh
# Also capture the Ubuntu Server account and disk review. Adds about 3.8 GiB.
scripts/capture-screenshots.sh --download --ubuntu
# Use the cached media for all three.
scripts/capture-screenshots.sh --ubuntu
```

The command boots both live images. It uses a private X display, temporary machine definitions, read-only media, no virtual network and no physical device assignments. Catalog files live in the ignored target/screenshot-media directory. The desktop verifies them when opening setup. The application windows run sequentially. With `--ubuntu`, a third window verifies the approved installer and opens the account and disk review. It leaves the fields empty, never submits the install and checks that no disk was allocated. Both live guests end before the script exits.

The driver waits for visible states at 1000 × 700 and 1× scale. It navigates the catalog, creates machines, enters the guests, pauses, resumes, takes guest screenshots and returns through the manager. It publishes a new candidate directory under target only after all requested captures succeed. The tracked images stay untouched.

## Installed Ubuntu guest

The live driver does not create an installed OS. For `guest-ubuntu.png`, use a disposable test library and [Guided setup](GUIDED-SETUP.md) with the approved Ubuntu Server image. Use synthetic credentials, and choose a short neutral name such as Server. Boot from disk, create a marker with `touch ~/persistent`, power down, then boot from disk again. For the network example use NAT with no port forwards. Avoid any machine with private files, credentials or personal account details on screen.

Sign in, clear the terminal, and show the OS, login, virtualization type, root disk and saved file. Useful commands include `head -n 4 /etc/os-release`, `whoami`, `systemd-detect-virt`, `lsblk /dev/sda`, `df -h /`, `free -h`, `ip -4 -color -brief address` and `ls -l ~`. Release guest input, open the Console menu and capture the complete 1000 × 700 application window on the isolated display. Verify the actions and shortcuts do not obscure the guest results. Review the saved image and shut down before removing the disposable library.

## Review before copying

| File in docs | Review |
| --- | --- |
| catalog.png | Image sources, architecture filter, file sizes and buttons fit. |
| guided-setup.png | The verified Debian label, hardware and creation actions are readable. |
| ubuntu-setup.png | With `--ubuntu`, the account fields, offline mode, destination and final confirmation are visible. |
| guest-debian.png, guest-freedos.png | Real boot menus, captured input hint and entire power toolbar are visible. |
| paused.png | The installer stays visible under a dim overlay. Resume remains reachable. |
| manager.png | The active row, hardware, live preview and Show console agree. |
| debian-installer.png, freedos-shell.png | The app's Screenshot action captured only guest pixels. Check the installer language picker and the output of ver and dir. |

Check all images for personal information, paths, host notifications and stray dialogs. Copy only reviewed images from the printed directory to docs. Skip churn from timers, cursor position and other incidental changes. For example, after a manager change use `cp "$candidate/manager.png" docs/manager.png` with `candidate` set to the path printed by the command. Review the Markdown and staged diff together.

If a layout or media revision changes the interaction, update [the driver](../scripts/capture_screenshots.py) and rerun. A timed-out visual check saves target/capture-failure.png for local diagnosis. Keep that file, installers and reference product captures out of Git. When hardware is unavailable, document which screenshots still need recapture.

## Look at the desktop without a screen

An opt-in test draws the real desktop offscreen and saves PNGs, on Linux, Windows and macOS. It needs no display, window or session: wgpu picks a software adapter, so it also runs over SSH. Use it to check a page, a host state or a theme where no window can be shown. It is not a replacement for the captures above, which show real windows.

```sh
BOXCRAFT_SHOTS=/tmp/shots BOXCRAFT_SHOTS_LIBRARY=/tmp/scratch/library.json BOXCRAFT_SHOTS_SCRIPT=/tmp/steps.txt \
  cargo test -p boxcraft-ui-egui walk_the_desktop -- --ignored
```

Always name a scratch library. The steps file has one step per line:

| Step | Effect |
| --- | --- |
| `shot NAME` | Save NAME.png at 1000 × 700, and NAME.txt with the accessible role and name of every widget. |
| `click LABEL` | Click the widget with that accessible name, such as `click New` or `click Alpine, Linux   ·   Powered off`. A name that is not on screen is listed in log.txt. |
| `double LABEL` | Double-click that widget. On a machine row this starts the machine or opens its console, so it starts a real guest where `click Start VM` would. |
| `at X Y`, `type TEXT`, `key NAME` | Click a point, type into the focused field, press a key such as `Escape`. |
| `size W H`, `wait MS` | Resize the window, or let a running guest draw. |
| `iso PATH` | Attach an ISO to the selected machine, as **Choose ISO…** would. |
| `pick PATH` | Answer every file dialog asked from here on with PATH, as choosing that file would. Put it before the click that opens the dialog, such as `click Add existing` or `click Choose file…` on the Export page. |
| `menu ID` | macOS only, where the main menu is the system menu bar and cannot be clicked: run a menu item by its ID, such as `menu boxcraft.support`, `menu boxcraft.help` or `menu boxcraft.raw-config`. An item that is disabled is listed in log.txt. |
| `host disabled`, `host denied`, `host no-whpx`, `host ready` | Show the Hyper-V setup steps for a feature that is off or an account without permission, the Windows Hypervisor Platform steps shown while Hyper-V runs the guests, or probe the host again. |

`click Start VM` starts a real guest on a host that can run one, and the console is drawn with its frames. The guest is powered off when the test ends. File dialogs and the window frame are not drawn. On macOS the test cannot install the system menu bar, so an empty row is drawn where Linux and Windows show File, Machine and Help. The real app has no such row.
