# GPUs and 3D in guests

What each host can give a guest for graphics, what BoxCraft does about it, and what it does not. Each path is its own piece of work; the [host notes](HOSTS.md) and the [feature matrix](FEATURES.md) (rows DEV10, DEV11, VIEW03 and HOST20) carry the details and what was checked.

| Host | 3D without a dedicated GPU | A whole GPU for the guest | Status in BoxCraft |
| --- | --- | --- | --- |
| Linux x86-64, QEMU and KVM | VirtIO graphics with OpenGL (virgl) or Vulkan (Venus), rendered on the host's GPU | VFIO passthrough of a second GPU | Both offered and not yet run on GPU hardware. Passthrough: `gpu-readiness --steps` and the **USB & GPU** panel give this machine's exact host steps to run yourself ([preparation](HOSTS.md#gpu-passthrough-preparation)). 3D: **Settings → Display** or `--display virgl` / `venus`, checked with `3d-readiness` ([3D displays](HOSTS.md#3d-displays)) |
| Windows, Hyper-V | GPU partitioning (GPU-P) for Windows guests | Discrete Device Assignment, Windows Server only | GPU partitioning: offered, not yet run on hardware ([steps](HOSTS.md#hyper-v-gpu-partitioning)). Device assignment: not offered |
| Windows, QEMU with WHPX | None: QEMU on Windows has no OpenGL display | None | Not offered |
| Apple silicon Mac, Apple Virtualization | Paravirtualized Metal, for macOS guests only | None | Offered: **macOS from Apple** on the New page, or `create --macos` and `install-macos`, installs Apple's restore image and gives the guest Apple's paravirtualized GPU ([macOS guests](HOSTS.md#macos-guests-on-a-mac-with-apple-silicon)). In a macOS 27.3.1 guest on an M5 Max, Metal's default device was Apple Paravirtual device (Apple1, Mac2 and Common3 families, not Metal 3) and `ioreg` listed AppleParavirtGPU |
| Apple silicon Mac, QEMU | None with Homebrew's QEMU (see below) | None: macOS has no device passthrough | Not offered |

## Rules that shape every path

- BoxCraft never elevates itself and never starts a script host ([AGENTS.md](../AGENTS.md) rule 20). Anything that changes the host, such as kernel parameters, driver binding, udev rules, memory limits, Hyper-V features or group membership, is shown as exact steps for you to run, and BoxCraft reads the result again afterwards.
- A path that has not been run on real hardware says so in the app and the CLI, as GPU passthrough does today.

## 3D in Linux guests on a Mac: evaluation (2026-12-22)

There is no practical way today to give a Linux or Windows guest on an Apple silicon Mac accelerated 3D through BoxCraft. What was looked at:

- **Homebrew's QEMU 11.2** on the test Mac has no GL-capable display device (`virtio-gpu-gl` or `virtio-vga-gl`), no GL display backend (`-display help` lists none, curses, cocoa and dbus) and does not link virglrenderer or libepoxy.
- **A QEMU built with virglrenderer and ANGLE**, the approach UTM uses, renders guest OpenGL through Metal ([UTM 4.1 notes](https://docs.getutm.app/updates/v4.1/)). Upstream QEMU on macOS has no headless GL display: the GL paths need QEMU's own window or Linux-only DMA buffers, so BoxCraft's console could not show the guest without new upstream work. The libraries involved (virglrenderer and libepoxy, MIT; ANGLE, BSD-3-Clause; MoltenVK, Apache-2.0) are all on the licence list. Next step, if pursued: configure upstream QEMU on macOS with OpenGL and virglrenderer and record which displays accept GL.
- **libkrun and krunkit** (Apache-2.0) pass Vulkan through to Metal by way of MoltenVK, but for compute only, with no display device yet ([Podman's GPU notes](https://podman-desktop.io/docs/podman/gpu), [krunkit usage](https://github.com/containers/krunkit/blob/main/docs/usage.md)). That could later serve headless GPU compute, such as local language models, not a 3D desktop.
- **Apple's Virtualization framework** gives Linux guests a 2D display only. macOS guests get Metal forwarded to the host's GPU ([WWDC22, Create macOS or Linux virtual machines](https://developer.apple.com/videos/play/wwdc2022/10002/)), which makes a macOS guest the one 3D-accelerated guest a Mac can run.
- **Windows on Arm guests** on a Mac have no 3D path: the Virtualization framework does not run Windows, and QEMU with the VirtIO drivers for Windows has no 3D driver.
