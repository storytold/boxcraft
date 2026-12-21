// Built and signed separately by scripts/build-apple.sh on macOS 13+.
import AppKit
import Darwin
import Virtualization

func fail(_ message: String) -> Never {
    FileHandle.standardError.write(Data((message + "\n").utf8))
    exit(1)
}

func consoleTitle(_ machineName: String?) -> String {
    guard let name = machineName?.trimmingCharacters(in: .whitespacesAndNewlines),
          !name.isEmpty, name.unicodeScalars.count <= 80,
          !name.unicodeScalars.contains(where: { $0.properties.generalCategory == .control })
    else { return "BoxCraft Live" }
    return "\(name) – BoxCraft"
}

final class Console: NSObject, NSApplicationDelegate, NSWindowDelegate, VZVirtualMachineDelegate {
    let machine: VZVirtualMachine
    let window: NSWindow
    let view = VZVirtualMachineView()
    private let manager: NSRunningApplication?
    private var observation: NSKeyValueObservation?
    private let stateLabel = NSTextField(labelWithString: "Starting…")
    private lazy var managerButton = button("Manager", #selector(showManager))
    private lazy var pauseButton = button("Pause", #selector(pauseOrResume))
    private lazy var focusButton = button("Focus Guest", #selector(focusGuest))
    private lazy var fullScreenButton = button("Full Screen", #selector(toggleFullScreen))
    private lazy var shutdownButton = button("Shut Down", #selector(shutDown))
    private lazy var powerButton = button("Power Off…", #selector(confirmPowerOff))
    private var starting = true
    private var shutdownRequested = false
    private var changingState = false
    private var ended = false
    var failed = false

    init(_ vm: VZVirtualMachine, title: String, persistent: Bool, hasISO: Bool, hasNetwork: Bool) {
        machine = vm
        let parent = NSRunningApplication(processIdentifier: getppid())
        manager = parent?.bundleIdentifier == "ai.storyteller.boxcraft"
            || parent?.executableURL?.lastPathComponent == "boxcraft" ? parent : nil
        window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 1024, height: 768),
                          styleMask: [.titled, .closable, .resizable, .miniaturizable],
                          backing: .buffered, defer: false)
        super.init()
        view.virtualMachine = vm
        if #available(macOS 14.0, *) {
            view.automaticallyReconfiguresDisplay = true
        }

        managerButton.isHidden = manager == nil
        managerButton.toolTip = "Switch to the virtual machine manager without closing this guest."
        focusButton.toolTip = "Send keyboard input to the guest while its display has focus."
        shutdownButton.toolTip = "Ask the guest operating system to shut down."
        powerButton.toolTip = "Force the machine off only if it cannot shut down normally."
        stateLabel.font = .systemFont(ofSize: NSFont.systemFontSize, weight: .semibold)
        stateLabel.setContentCompressionResistancePriority(.required, for: .horizontal)
        let spacer = NSView()
        spacer.setContentHuggingPriority(.defaultLow, for: .horizontal)
        let toolbar = NSStackView(views: [
            stateLabel, spacer, managerButton, pauseButton, focusButton, fullScreenButton, shutdownButton, powerButton
        ])
        toolbar.orientation = .horizontal
        toolbar.alignment = .centerY
        toolbar.spacing = 6
        toolbar.edgeInsets = NSEdgeInsets(top: 7, left: 12, bottom: 7, right: 12)

        let storage = persistent ? (hasISO ? "Writable disk · Read-only installer ISO" : "Writable disk")
                                 : "Live preview · Read-only ISO · No writable disk"
        let footer = NSTextField(labelWithString: storage + " · " + (hasNetwork ? "NAT" : "Network off"))
        footer.font = .systemFont(ofSize: NSFont.smallSystemFontSize)
        footer.textColor = .secondaryLabelColor
        let content = NSView()
        let topLine = NSBox()
        let bottomLine = NSBox()
        topLine.boxType = .separator
        bottomLine.boxType = .separator
        for child in [toolbar, topLine, view, bottomLine, footer] {
            child.translatesAutoresizingMaskIntoConstraints = false
            content.addSubview(child)
        }
        NSLayoutConstraint.activate([
            toolbar.topAnchor.constraint(equalTo: content.topAnchor),
            toolbar.leadingAnchor.constraint(equalTo: content.leadingAnchor),
            toolbar.trailingAnchor.constraint(equalTo: content.trailingAnchor),
            topLine.topAnchor.constraint(equalTo: toolbar.bottomAnchor),
            topLine.heightAnchor.constraint(equalToConstant: 1),
            topLine.leadingAnchor.constraint(equalTo: toolbar.leadingAnchor),
            topLine.trailingAnchor.constraint(equalTo: toolbar.trailingAnchor),
            view.topAnchor.constraint(equalTo: topLine.bottomAnchor),
            view.leadingAnchor.constraint(equalTo: content.leadingAnchor),
            view.trailingAnchor.constraint(equalTo: content.trailingAnchor),
            view.bottomAnchor.constraint(equalTo: bottomLine.topAnchor),
            bottomLine.leadingAnchor.constraint(equalTo: content.leadingAnchor),
            bottomLine.heightAnchor.constraint(equalToConstant: 1),
            bottomLine.trailingAnchor.constraint(equalTo: content.trailingAnchor),
            footer.topAnchor.constraint(equalTo: bottomLine.bottomAnchor, constant: 6),
            footer.leadingAnchor.constraint(equalTo: content.leadingAnchor, constant: 12),
            footer.trailingAnchor.constraint(lessThanOrEqualTo: content.trailingAnchor, constant: -12),
            footer.bottomAnchor.constraint(equalTo: content.bottomAnchor, constant: -6),
        ])
        window.title = title
        window.contentView = content
        window.contentMinSize = NSSize(width: max(790, toolbar.fittingSize.width + 60), height: 480)
        window.collectionBehavior.insert(.fullScreenPrimary)
        window.delegate = self
        window.isReleasedWhenClosed = false
        window.center()
        window.makeKeyAndOrderFront(nil)
        window.makeFirstResponder(view)
        vm.delegate = self
        observation = vm.observe(\.state, options: [.initial, .new]) { [weak self] _, _ in self?.refresh() }
    }

    private func button(_ title: String, _ action: Selector) -> NSButton {
        let result = NSButton(title: title, target: self, action: action)
        result.bezelStyle = .rounded
        result.controlSize = .small
        return result
    }

    private func refresh() {
        let state = machine.state
        let status: String
        switch state {
        case .running: status = shutdownRequested ? "Shutdown requested" : "Running"
        case .paused: status = "Paused"
        case .pausing: status = "Pausing…"
        case .resuming: status = "Resuming…"
        case .starting: status = "Starting…"
        case .stopping: status = "Stopping…"
        case .stopped: status = starting ? "Starting…" : "Powered off"
        case .error: status = "Error"
        default: status = "Busy…"
        }
        stateLabel.stringValue = status
        stateLabel.textColor = state == .running && !shutdownRequested ? .systemGreen : .labelColor
        pauseButton.title = state == .paused || state == .resuming ? "Resume" : "Pause"
        pauseButton.isEnabled = !changingState && !shutdownRequested && (machine.canPause || machine.canResume)
        focusButton.isEnabled = state == .running
        shutdownButton.isEnabled = !changingState && !shutdownRequested && machine.canRequestStop
        powerButton.isEnabled = !changingState && machine.canStop
    }

    func didStart(_ result: Result<Void, Error>) {
        starting = false
        refresh()
        if case .failure(let error) = result { end(error) }
    }

    @objc private func showManager() {
        guard let manager, !manager.isTerminated else { return }
        if #available(macOS 14.0, *) { NSApp.yieldActivation(to: manager) }
        manager.activate(options: [])
    }

    @objc private func focusGuest() {
        window.makeFirstResponder(view)
    }

    @objc private func toggleFullScreen() {
        window.toggleFullScreen(nil)
    }

    func windowDidEnterFullScreen(_ notification: Notification) { fullScreenButton.title = "Exit Full Screen" }
    func windowDidExitFullScreen(_ notification: Notification) { fullScreenButton.title = "Full Screen" }

    @objc private func pauseOrResume() {
        guard !changingState, !shutdownRequested, machine.canPause || machine.canResume else { return }
        let resume = machine.canResume
        changingState = true
        refresh()
        let done: (Result<Void, Error>) -> Void = { [weak self] result in
            guard let self else { return }
            self.changingState = false
            self.refresh()
            if case .failure(let error) = result { NSAlert(error: error).runModal() }
        }
        if resume { machine.resume(completionHandler: done) } else { machine.pause(completionHandler: done) }
    }

    @objc private func shutDown() {
        guard !changingState, !shutdownRequested, machine.canRequestStop else { return }
        do {
            try machine.requestStop()
            shutdownRequested = true
            refresh()
        } catch { NSAlert(error: error).runModal() }
    }

    @objc private func confirmPowerOff() { confirmShutdown(closing: false) }

    private func confirmShutdown(closing: Bool) {
        let graceful = closing && !shutdownRequested && machine.canRequestStop
        let canPowerOff = machine.canStop
        guard !changingState, window.attachedSheet == nil, graceful || canPowerOff else { return }
        let alert = NSAlert()
        alert.alertStyle = .warning
        alert.messageText = closing ? "Close this virtual machine?" : "Force this virtual machine off?"
        alert.informativeText = "Save your work and shut down from inside the guest when possible. Power Off can lose data."
        alert.addButton(withTitle: "Cancel").keyEquivalent = "\u{1b}"
        if graceful { alert.addButton(withTitle: "Shut Down") }
        if canPowerOff { alert.addButton(withTitle: "Power Off") }
        alert.beginSheetModal(for: window) { [weak self] choice in
            if choice == .alertSecondButtonReturn && graceful {
                self?.shutDown()
            } else if choice == (graceful ? .alertThirdButtonReturn : .alertSecondButtonReturn) && canPowerOff {
                self?.powerOff()
            }
        }
    }

    private func powerOff() {
        guard !changingState, machine.canStop else { return }
        changingState = true
        refresh()
        machine.stop { [weak self] error in
            guard let self else { return }
            self.changingState = false
            self.refresh()
            if let error { NSAlert(error: error).runModal() } else { self.end() }
        }
    }

    func end(_ error: Error? = nil) {
        guard !ended else { return }
        ended = true
        observation?.invalidate()
        failed = leaveLoop(error)
    }

    func guestDidStop(_ virtualMachine: VZVirtualMachine) { end() }
    func virtualMachine(_ virtualMachine: VZVirtualMachine, didStopWithError error: Error) { end(error) }
    func windowShouldClose(_ sender: NSWindow) -> Bool {
        if machine.state == .stopped && !starting { return true }
        confirmShutdown(closing: true)
        return false
    }
    func applicationShouldTerminate(_ sender: NSApplication) -> NSApplication.TerminateReply {
        windowShouldClose(window) ? .terminateNow : .terminateCancel
    }
    func applicationShouldHandleReopen(_ sender: NSApplication, hasVisibleWindows flag: Bool) -> Bool {
        window.makeKeyAndOrderFront(nil)
        return true
    }
    func windowWillClose(_ notification: Notification) { end() }
}

/// Stops the event loop, reports the error and says whether there was one.
private func leaveLoop(_ error: Error?) -> Bool {
    if let error { FileHandle.standardError.write(Data((error.localizedDescription + "\n").utf8)) }
    NSApp.stop(nil)
    // Wake the event loop even when the stop came from a VM callback.
    if let event = NSEvent.otherEvent(with: .applicationDefined, location: .zero,
        modifierFlags: [], timestamp: 0, windowNumber: 0, context: nil, subtype: 0, data1: 0, data2: 0) {
        NSApp.postEvent(event, atStart: true)
    }
    return error != nil
}

/// The console BoxCraft's desktop draws itself. The view sits in a window that is never shown,
/// which is enough for Virtualization to put the guest framebuffer on a layer as an IOSurface.
/// Frames leave on the socket inherited as standard output: "F width height bytes" plus BGRA
/// rows. Command lines arrive on the same socket, and its end of input powers the guest off.
/// Standard input stays free for the disk lease.
/// A guest the CLI started has no such socket and outlives its starter. It takes one client at a
/// time on a private socket in its machine folder instead: the same command lines, plus "frame"
/// and "state", which answer once. A client that leaves changes nothing.
final class Embedded: NSObject, VZVirtualMachineDelegate {
    private let machine: VZVirtualMachine
    private let view = VZVirtualMachineView(frame: NSRect(x: 0, y: 0, width: 1024, height: 768))
    private let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 1024, height: 768),
                                  styleMask: [.borderless], backing: .buffered, defer: false)
    private var observation: NSKeyValueObservation?
    private var last = Data()
    private var size = (0, 0)
    private var blind = 0
    private var modifiers: NSEvent.ModifierFlags = []
    private var buttons = 0
    private var ended = false
    private var client = STDOUT_FILENO
    private let listener: Int32?
    private var detached: Bool { listener != nil }
    var failed = false

    init(_ vm: VZVirtualMachine, listener: Int32? = nil) {
        machine = vm
        self.listener = listener
        if listener != nil { client = -1 }
        super.init()
        signal(SIGPIPE, SIG_IGN)
        view.virtualMachine = vm
        window.contentView = view
        window.makeFirstResponder(view)
        vm.delegate = self
        observation = vm.observe(\.state, options: [.new]) { [weak self] vm, _ in
            if vm.state == .running { self?.say("N running") }
            if vm.state == .paused { self?.say("N paused") }
        }
        Timer.scheduledTimer(withTimeInterval: 0.05, repeats: true) { [weak self] _ in self?.capture() }
        if !detached { serve() }
    }

    /// Read command lines: from the desktop's socket, or from one client after another of a detached guest.
    private func serve() {
        Thread.detachNewThread { [weak self, listener] in
            let lines = { (input: Int32) in
                var pending = [UInt8](), chunk = [UInt8](repeating: 0, count: 4096)
                while true {
                    let count = read(input, &chunk, chunk.count)
                    if count < 0 && errno == EINTR { continue }
                    if count <= 0 || pending.count > 4096 { break }
                    pending += chunk[..<count]
                    while let end = pending.firstIndex(of: 10) {
                        let line = String(decoding: pending[..<end], as: UTF8.self)
                        pending.removeSubrange(...end)
                        DispatchQueue.main.async { self?.command(line) }
                    }
                }
            }
            guard let listener else {
                lines(STDOUT_FILENO)
                DispatchQueue.main.async { self?.command("off") }
                return
            }
            while true {
                let fd = accept(listener, nil, nil)
                if fd < 0 {
                    usleep(100_000)
                    continue
                }
                // A client that stalls must not hold the guest's main thread or the next client.
                var limit = timeval(tv_sec: 5, tv_usec: 0)
                for option in [SO_RCVTIMEO, SO_SNDTIMEO] {
                    setsockopt(fd, SOL_SOCKET, option, &limit, socklen_t(MemoryLayout<timeval>.size))
                }
                DispatchQueue.main.async { self?.client = fd }
                lines(fd)
                // Queued after this client's commands, so their answers still reach it.
                DispatchQueue.main.async {
                    self?.client = -1
                    close(fd)
                }
            }
        }
    }

    private func send(_ data: Data) {
        data.withUnsafeBytes { raw in
            var sent = 0
            while sent < raw.count {
                let count = write(client, raw.baseAddress! + sent, raw.count - sent)
                if count < 0 && errno == EINTR { continue }
                // A closed socket also ends the reader, which powers the guest off.
                if count <= 0 { return }
                sent += count
            }
        }
    }

    private func say(_ text: String) {
        send(Data((text.split(whereSeparator: \.isNewline).joined(separator: " ") + "\n").utf8))
    }

    private func report(_ result: Result<Void, Error>) {
        if case .failure(let error) = result { say("E " + error.localizedDescription) }
    }

    private func surface(_ layer: CALayer?) -> IOSurface? {
        guard let layer else { return nil }
        if let contents = layer.contents, CFGetTypeID(contents as CFTypeRef) == IOSurfaceGetTypeID() {
            return (contents as! IOSurface)
        }
        for child in layer.sublayers ?? [] {
            if let found = surface(child) { return found }
        }
        return nil
    }

    private func capture() {
        guard machine.state == .running else { return }
        guard let surface = surface(view.layer), surface.pixelFormat == kCVPixelFormatType_32BGRA,
              surface.width > 0, surface.height > 0
        else {
            blind += 1
            // Ten seconds of a running guest with no readable framebuffer layer.
            if blind == 200 { say("E This macOS version does not give BoxCraft the guest display.") }
            return
        }
        let width = surface.width, height = surface.height, stride = surface.bytesPerRow
        guard stride >= width * 4, surface.allocationSize >= stride * (height - 1) + width * 4 else { return }
        surface.lock(options: .readOnly, seed: nil)
        let base = surface.baseAddress.assumingMemoryBound(to: UInt8.self)
        var frame = Data(capacity: width * height * 4)
        for row in 0..<height { frame.append(base + row * stride, count: width * 4) }
        surface.unlock(options: .readOnly, seed: nil)
        if frame == last && size == (width, height) { return }
        size = (width, height)
        last = frame
        if detached { return }
        say("F \(width) \(height) \(frame.count)")
        send(frame)
    }

    private func command(_ line: String) {
        let part = line.split(separator: " ")
        let number = { (index: Int) in part.count > index ? Int(part[index]) ?? 0 : 0 }
        switch part.first {
        case "key": key(UInt16(clamping: number(1)), number(2) == 1)
        case "cad":
            for (code, down) in [(59, true), (58, true), (117, true), (117, false), (58, false), (59, false)] {
                key(UInt16(code), down)
            }
        case "pointer": pointer(number(1), number(2), number(3))
        case "pause":
            if machine.canPause { machine.pause(completionHandler: report) } else if detached {
                say("E The guest cannot be paused right now.")
            }
        case "resume":
            if machine.canResume { machine.resume(completionHandler: report) } else if detached {
                say("E The guest is not paused.")
            }
        case "shutdown":
            do { try machine.requestStop() } catch { say("E " + error.localizedDescription) }
        case "reset":
            // Virtualization has no reset. Cutting power and starting again is the same to the guest.
            guard machine.canStop else { return }
            machine.stop { [weak self] error in
                guard let self else { return }
                if let error { self.say("E " + error.localizedDescription) } else {
                    self.machine.start(completionHandler: self.report)
                }
            }
        case "resize":
            // The guest's display driver decides whether to follow, as with any monitor change.
            guard #available(macOS 14.0, *) else { return say("M Resize guest to window needs macOS 14 or later.") }
            guard number(1) >= 320, number(2) >= 200 else { return }
            do {
                try machine.graphicsDevices.first?.displays.first?.reconfigure(
                    sizeInPixels: CGSize(width: number(1), height: number(2)))
            } catch { say("M " + error.localizedDescription) }
        case "frame":
            if last.isEmpty { say("E The guest has not drawn a picture yet.") } else {
                say("F \(size.0) \(size.1) \(last.count)")
                send(last)
            }
        case "state": say(machine.state == .paused || machine.state == .pausing ? "N paused" : "N running")
        case "off":
            if machine.canStop { machine.stop { [weak self] _ in self?.end() } } else { end() }
        default: break
        }
    }

    private func key(_ code: UInt16, _ down: Bool) {
        // The general flag plus the left or right device bit that IOKit's IOLLEvent.h documents.
        let flags: [UInt16: UInt] = [
            56: 0x20002, 60: 0x20004, 59: 0x40001, 62: 0x42000, 58: 0x80020, 61: 0x80040, 55: 0x100008, 54: 0x100010,
        ]
        let flag = flags[code].map { NSEvent.ModifierFlags(rawValue: $0) }
        if let flag {
            if down { modifiers.insert(flag) } else { modifiers.remove(flag) }
        }
        guard let event = NSEvent.keyEvent(
            with: flag != nil ? .flagsChanged : down ? .keyDown : .keyUp, location: .zero,
            modifierFlags: modifiers, timestamp: ProcessInfo.processInfo.systemUptime,
            windowNumber: window.windowNumber, context: nil, characters: "", charactersIgnoringModifiers: "",
            isARepeat: false, keyCode: code)
        else { return }
        if flag != nil { view.flagsChanged(with: event) } else if down { view.keyDown(with: event) } else {
            view.keyUp(with: event)
        }
    }

    /// Guest pixel coordinates from the top left, and a mask of left 1, middle 2, right 4,
    /// wheel up 8 and wheel down 16.
    private func pointer(_ x: Int, _ y: Int, _ mask: Int) {
        guard size.0 > 0, size.1 > 0 else { return }
        // Only a Quartz event carries a button number, and it is placed on the screen. The hidden
        // window sits at the screen origin, so screen and window coordinates are the same.
        let bounds = view.bounds, top = CGDisplayBounds(CGMainDisplayID()).height - bounds.height
        // The view fits the guest display inside its own shape and centers it.
        let scale = min(bounds.width / CGFloat(size.0), bounds.height / CGFloat(size.1))
        let spot = CGPoint(x: (bounds.width - CGFloat(size.0) * scale) / 2 + CGFloat(x) * scale,
                           y: top + (bounds.height - CGFloat(size.1) * scale) / 2 + CGFloat(y) * scale)
        let post = { (type: CGEventType, button: CGMouseButton, deliver: (NSEvent) -> Void) in
            if let quartz = CGEvent(mouseEventSource: nil, mouseType: type, mouseCursorPosition: spot, mouseButton: button),
               let event = NSEvent(cgEvent: quartz) { deliver(event) }
        }
        let held = buttons
        buttons = mask & 7
        if held & 1 != 0 { post(.leftMouseDragged, .left, view.mouseDragged) }
        else if held & 4 != 0 { post(.rightMouseDragged, .right, view.rightMouseDragged) }
        else if held & 2 != 0 { post(.otherMouseDragged, .center, view.otherMouseDragged) }
        else { post(.mouseMoved, .left, view.mouseMoved) }
        let changed = held ^ buttons
        if changed & 1 != 0 {
            buttons & 1 != 0 ? post(.leftMouseDown, .left, view.mouseDown) : post(.leftMouseUp, .left, view.mouseUp)
        }
        if changed & 4 != 0 {
            buttons & 4 != 0 ? post(.rightMouseDown, .right, view.rightMouseDown)
                             : post(.rightMouseUp, .right, view.rightMouseUp)
        }
        if changed & 2 != 0 {
            buttons & 2 != 0 ? post(.otherMouseDown, .center, view.otherMouseDown)
                             : post(.otherMouseUp, .center, view.otherMouseUp)
        }
        if mask & 24 != 0,
           let wheel = CGEvent(scrollWheelEvent2Source: nil, units: .line, wheelCount: 1,
                               wheel1: mask & 8 != 0 ? 12 : -12, wheel2: 0, wheel3: 0),
           let event = NSEvent(cgEvent: wheel) { view.scrollWheel(with: event) }
    }

    func didStart(_ result: Result<Void, Error>) {
        if case .failure(let error) = result { return end(error) }
        // A detached guest answers once it runs, so its starter learns that it started.
        if detached { serve() }
    }

    private func end(_ error: Error? = nil) {
        guard !ended else { return }
        ended = true
        observation?.invalidate()
        failed = leaveLoop(error)
    }

    func guestDidStop(_ virtualMachine: VZVirtualMachine) { end() }
    func virtualMachine(_ virtualMachine: VZVirtualMachine, didStopWithError error: Error) { end(error) }
}

private func storageError(_ message: String) -> NSError {
    NSError(domain: "BoxCraftStorage", code: 1, userInfo: [NSLocalizedDescriptionKey: message])
}

private func privateFile(_ url: URL) throws -> stat {
    var info = stat()
    guard lstat(url.path, &info) == 0, info.st_mode & S_IFMT == S_IFREG,
          info.st_mode & 0o077 == 0, info.st_uid == geteuid(), info.st_nlink == 1
    else { throw storageError("Expected a private BoxCraft disk file.") }
    return info
}

private func persistentStorage(_ efi: URL, loader: VZEFIBootLoader) throws -> VZVirtioBlockDeviceConfiguration {
    let dir = efi.deletingLastPathComponent()
    var inherited = stat()
    guard efi.lastPathComponent == "apple-efi",
          UUID(uuidString: dir.lastPathComponent) != nil,
          fstat(STDIN_FILENO, &inherited) == 0
    else { throw storageError("Missing BoxCraft disk lease.") }
    let spec = try privateFile(dir.appendingPathComponent("apple-disk.json"))
    guard inherited.st_dev == spec.st_dev, inherited.st_ino == spec.st_ino,
          flock(STDIN_FILENO, LOCK_EX | LOCK_NB) == 0
    else { throw storageError("BoxCraft disk lease does not match the machine.") }
    let image = dir.appendingPathComponent("disk.raw")
    _ = try privateFile(image)
    if !FileManager.default.fileExists(atPath: efi.path) {
        // No overwrite, even if a stale file or dangling link occupies the final name.
        let temp = dir.appendingPathComponent("efi-" + UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: temp) }
        _ = try VZEFIVariableStore(creatingVariableStoreAt: temp, options: [])
        guard chmod(temp.path, 0o600) == 0, link(temp.path, efi.path) == 0 else {
            throw storageError("Cannot publish the Apple EFI variable store.")
        }
    }
    _ = try privateFile(efi)
    loader.variableStore = VZEFIVariableStore(url: efi)
    let attachment = try VZDiskImageStorageDeviceAttachment(url: image, readOnly: false)
    return VZVirtioBlockDeviceConfiguration(attachment: attachment)
}

/// The control socket of a guest that runs detached. The caller holds the disk lease, so a socket
/// left by a helper that was killed belongs to nobody.
private func controlSocket(_ dir: URL) throws -> Int32 {
    let name = "apple-console"
    var address = sockaddr_un()
    address.sun_family = sa_family_t(AF_UNIX)
    withUnsafeMutableBytes(of: &address.sun_path) { $0.copyBytes(from: name.utf8) }
    // sockaddr_un holds 104 bytes, less than a library under ~/Library/Application Support needs,
    // so bind a relative name from inside the machine folder. Every other path here is absolute.
    let fd = socket(AF_UNIX, SOCK_STREAM, 0)
    guard fd >= 0, chdir(dir.path) == 0 else { throw storageError("Cannot open the guest control socket.") }
    unlink(name)
    umask(0o077)
    let bound = withUnsafePointer(to: &address) {
        $0.withMemoryRebound(to: sockaddr.self, capacity: 1) {
            bind(fd, $0, socklen_t(MemoryLayout<sockaddr_un>.size))
        }
    }
    guard bound == 0, listen(fd, 4) == 0 else { throw storageError("Cannot open the guest control socket.") }
    return fd
}

private func networkDevice(_ efi: URL) throws -> VZVirtioNetworkDeviceConfiguration {
    let text = efi.deletingLastPathComponent().lastPathComponent.replacingOccurrences(of: "-", with: "")
    let address = "02:" + stride(from: 0, to: 10, by: 2).map { offset in
        let start = text.index(text.startIndex, offsetBy: offset)
        return String(text[start..<text.index(start, offsetBy: 2)])
    }.joined(separator: ":")
    guard let mac = VZMACAddress(string: address) else { throw storageError("Invalid Apple VM network identity.") }
    let adapter = VZVirtioNetworkDeviceConfiguration()
    adapter.macAddress = mac
    adapter.attachment = VZNATNetworkDeviceAttachment()
    return adapter
}

func run(_ action: String, machineName: String?) throws -> Bool {
    guard VZVirtualMachine.isSupported else { fail("Virtualization is unavailable on this Mac.") }
    let persistent = action.hasPrefix("disk")
    let embedded = action.hasSuffix("console")
    let env = ProcessInfo.processInfo.environment
    let dir = FileManager.default.temporaryDirectory.appendingPathComponent("BoxCraft-" + UUID().uuidString)
    if !persistent { try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: false) }
    defer { if !persistent { try? FileManager.default.removeItem(at: dir) } }
    let config = VZVirtualMachineConfiguration()
    config.cpuCount = 1
    config.memorySize = 1024 * 1024 * 1024
    let loader = VZEFIBootLoader()
    var listener: Int32?
    if !persistent {
        loader.variableStore = try VZEFIVariableStore(creatingVariableStoreAt: dir.appendingPathComponent("efi"), options: [])
    }
    config.bootLoader = loader
    config.platform = VZGenericPlatformConfiguration()
    // The probe makes the same empty machine as the check: a helper that lacks the virtualization
    // entitlement, or a Mac that refuses the configuration, is not ready whatever the OS says.
    if action == "probe" || action == "check" {
        try config.validate()
        _ = VZVirtualMachine(configuration: config)
        return true
    }
    let media = env["BOXCRAFT_ISO"]
    guard persistent || media != nil,
          let cpus = Int(env["BOXCRAFT_CPUS"] ?? ""), let mib = UInt64(env["BOXCRAFT_MIB"] ?? ""),
          mib <= 16777216, env["BOXCRAFT_FIRMWARE"] == "UEFI" else { fail("Invalid VM configuration.") }
    config.cpuCount = cpus
    config.memorySize = mib * 1024 * 1024
    if let media {
        let iso = try VZDiskImageStorageDeviceAttachment(url: URL(fileURLWithPath: media), readOnly: true)
        config.storageDevices.append(VZUSBMassStorageDeviceConfiguration(attachment: iso))
    }
    if persistent {
        guard let path = env["BOXCRAFT_EFI"] else { fail("Missing Apple EFI storage.") }
        let efi = URL(fileURLWithPath: path)
        config.storageDevices.append(try persistentStorage(efi, loader: loader))
        if embedded, env["BOXCRAFT_DETACHED"] == "1" {
            listener = try controlSocket(efi.deletingLastPathComponent())
        }
        if env["BOXCRAFT_NAT"] == "1" { config.networkDevices = [try networkDevice(efi)] }
    }
    // Rust passes folders for a disk boot only. "tag=/folder" is read-only, "tag:rw=/folder" is writable.
    for index in 0..<8 where persistent {
        guard let text = env["BOXCRAFT_SHARE_\(index)"] else { break }
        guard let cut = text.firstIndex(of: "=") else { fail("Invalid shared folder.") }
        let name = text[..<cut].split(separator: ":", omittingEmptySubsequences: false)
        let tag = String(name[0]), path = String(text[text.index(after: cut)...])
        var folder: ObjCBool = false
        guard name.count == 1 || (name.count == 2 && name[1] == "rw"),
              (try? VZVirtioFileSystemDeviceConfiguration.validateTag(tag)) != nil,
              FileManager.default.fileExists(atPath: path, isDirectory: &folder), folder.boolValue
        else { fail("Invalid shared folder.") }
        let device = VZVirtioFileSystemDeviceConfiguration(tag: tag)
        device.share = VZSingleDirectoryShare(
            directory: VZSharedDirectory(url: URL(fileURLWithPath: path), readOnly: name.count == 1))
        config.directorySharingDevices.append(device)
    }
    if persistent, embedded, env["BOXCRAFT_CLIPBOARD"] == "1" {
        // The framework keeps the Mac pasteboard and a guest running spice-vdagent in step by itself,
        // in both directions. Rust asks for it only when the machine allows both.
        let agent = VZSpiceAgentPortAttachment()
        agent.sharesClipboard = true
        let port = VZVirtioConsolePortConfiguration()
        port.name = VZSpiceAgentPortAttachment.spiceAgentPortName
        port.attachment = agent
        let serial = VZVirtioConsoleDeviceConfiguration()
        serial.ports[0] = port
        config.consoleDevices = [serial]
    }
    let gpu = VZVirtioGraphicsDeviceConfiguration()
    gpu.scanouts = [VZVirtioGraphicsScanoutConfiguration(widthInPixels: 1024, heightInPixels: 768)]
    config.graphicsDevices = [gpu]
    config.keyboards = [VZUSBKeyboardConfiguration()]
    config.pointingDevices = [VZUSBScreenCoordinatePointingDeviceConfiguration()]
    config.entropyDevices = [VZVirtioEntropyDeviceConfiguration()]
    try config.validate()
    let app = NSApplication.shared
    let vm = VZVirtualMachine(configuration: config)
    if embedded {
        // No Dock icon, menu bar or window: the desktop that started this helper shows the guest.
        app.setActivationPolicy(.prohibited)
        let console = Embedded(vm, listener: listener)
        DispatchQueue.main.async { vm.start(completionHandler: console.didStart) }
        app.run()
        if listener != nil { unlink("apple-console") }
        return !console.failed
    }
    app.setActivationPolicy(.regular)
    let console = Console(vm, title: consoleTitle(machineName), persistent: persistent,
                          hasISO: media != nil, hasNetwork: !config.networkDevices.isEmpty)
    app.delegate = console
    DispatchQueue.main.async {
        app.activate(ignoringOtherApps: true)
        vm.start(completionHandler: console.didStart)
    }
    app.run()
    return !console.failed
}

do {
    let arguments = CommandLine.arguments.dropFirst()
    guard let action = arguments.first,
          ["probe", "check", "live", "console", "disk-console"].contains(action),
          arguments.count == 1 || (!["probe", "check"].contains(action) && arguments.count == 2)
    else { fail("Expected probe, check, live, console or disk-console [machine name].") }
    exit(try run(action, machineName: arguments.dropFirst().first) ? 0 : 1)
} catch { fail(error.localizedDescription) }
