// Built and signed separately by scripts/build-apple.sh on macOS 13+.
import AppKit
import Darwin
import Metal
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
    private let view: VZVirtualMachineView
    private let window: NSWindow
    private var observation: NSKeyValueObservation?
    private var offscreen: (renderer: CARenderer, texture: MTLTexture)?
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

    /// `size` is the view's, in points: a macOS guest's display is drawn at it, one pixel to a point.
    init(_ vm: VZVirtualMachine, listener: Int32? = nil, size: NSSize = NSSize(width: 1024, height: 768)) {
        machine = vm
        view = VZVirtualMachineView(frame: NSRect(origin: .zero, size: size))
        window = NSWindow(contentRect: NSRect(origin: .zero, size: size),
                          styleMask: [.borderless], backing: .buffered, defer: false)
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

    /// The guest display of a Linux guest: Virtualization puts it on a layer as an IOSurface.
    private func framebuffer() -> (Int, Int, Data)? {
        guard let surface = surface(view.layer), surface.pixelFormat == kCVPixelFormatType_32BGRA,
              surface.width > 0, surface.height > 0
        else { return nil }
        let width = surface.width, height = surface.height, stride = surface.bytesPerRow
        guard stride >= width * 4, surface.allocationSize >= stride * (height - 1) + width * 4 else { return nil }
        surface.lock(options: .readOnly, seed: nil)
        let base = surface.baseAddress.assumingMemoryBound(to: UInt8.self)
        var frame = Data(capacity: width * height * 4)
        for row in 0..<height { frame.append(base + row * stride, count: width * 4) }
        surface.unlock(options: .readOnly, seed: nil)
        return (width, height, frame)
    }

    /// The guest display of a macOS guest, which Apple's GPU draws on a Metal layer with no IOSurface
    /// to read: Core Animation's offscreen renderer draws the view's layers into a texture of their size.
    private func rendered() -> (Int, Int, Data)? {
        guard let layer = view.layer, layer.sublayers?.contains(where: { $0 is CAMetalLayer }) == true else { return nil }
        let width = Int(view.bounds.width), height = Int(view.bounds.height)
        guard width > 0, height > 0 else { return nil }
        if offscreen?.texture.width != width || offscreen?.texture.height != height {
            let descriptor = MTLTextureDescriptor.texture2DDescriptor(
                pixelFormat: .bgra8Unorm, width: width, height: height, mipmapped: false)
            descriptor.usage = [.renderTarget, .shaderRead]
            descriptor.storageMode = .shared
            guard let device = MTLCreateSystemDefaultDevice(), let texture = device.makeTexture(descriptor: descriptor)
            else { return nil }
            let renderer = CARenderer(mtlTexture: texture, options: nil)
            renderer.layer = layer
            renderer.bounds = CGRect(x: 0, y: 0, width: width, height: height)
            offscreen = (renderer, texture)
        }
        guard let (renderer, texture) = offscreen else { return nil }
        renderer.beginFrame(atTime: CACurrentMediaTime(), timeStamp: nil)
        renderer.addUpdate(renderer.bounds)
        renderer.render()
        renderer.endFrame()
        var frame = Data(count: width * height * 4)
        frame.withUnsafeMutableBytes { raw in
            texture.getBytes(raw.baseAddress!, bytesPerRow: width * 4,
                             from: MTLRegionMake2D(0, 0, width, height), mipmapLevel: 0)
        }
        return (width, height, frame)
    }

    private func capture() {
        guard machine.state == .running else { return }
        guard let (width, height, frame) = framebuffer() ?? rendered() else {
            blind += 1
            // Ten seconds of a running guest with no readable framebuffer layer.
            if blind == 200 { say("E This macOS version does not give BoxCraft the guest display.") }
            return
        }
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

/// The machine's raw disk, once the inherited lease is checked: standard input is the locked identity
/// file of the machine folder that holds `efi`.
private func leasedDisk(_ efi: URL) throws -> VZVirtioBlockDeviceConfiguration {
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
    let attachment = try VZDiskImageStorageDeviceAttachment(url: image, readOnly: false)
    return VZVirtioBlockDeviceConfiguration(attachment: attachment)
}

private func persistentStorage(_ efi: URL, loader: VZEFIBootLoader) throws -> VZVirtioBlockDeviceConfiguration {
    let disk = try leasedDisk(efi)
    let dir = efi.deletingLastPathComponent()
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
    return disk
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

// macOS guests run on Apple silicon only: the framework declares its Mac platform classes for arm64.
#if arch(arm64)
/// The files that make a macOS guest's platform, published together once its install has finished.
/// crates/io/src/storage/apple.rs reads the same names.
private let macFiles = (model: "mac-hardware-model", identity: "mac-machine-id", aux: "mac-aux")

/// Wait on the main run loop for a framework callback. Each answer is moved to the main queue,
/// which wakes the loop whatever queue the framework answered on.
private func wait<T>(_ body: (@escaping (Result<T, Error>) -> Void) -> Void) throws -> T {
    var outcome: Result<T, Error>?
    body { result in DispatchQueue.main.async { outcome = result } }
    while outcome == nil { _ = RunLoop.main.run(mode: .default, before: .distantFuture) }
    return try outcome!.get()
}

private func say(_ line: String) {
    FileHandle.standardOutput.write(Data((line + "\n").utf8))
}

/// Apple's latest restore image for this Mac, or the one at BOXCRAFT_IPSW. Nothing is downloaded.
private func restoreImage(_ env: [String: String]) throws -> VZMacOSRestoreImage {
    if let path = env["BOXCRAFT_IPSW"] {
        return try wait { done in VZMacOSRestoreImage.load(from: URL(fileURLWithPath: path), completionHandler: done) }
    }
    return try wait { done in VZMacOSRestoreImage.fetchLatestSupported(completionHandler: done) }
}

/// One JSON line: where the image is, which macOS it holds, and whether and with how much this Mac runs it.
private func describeImage(_ image: VZMacOSRestoreImage) throws {
    let version = image.operatingSystemVersion
    var info: [String: Any] = [
        "url": image.url.absoluteString,
        "build": image.buildVersion,
        "version": "\(version.majorVersion).\(version.minorVersion)"
            + (version.patchVersion > 0 ? ".\(version.patchVersion)" : ""),
        "supported": false,
    ]
    if image.isSupported, let needs = image.mostFeaturefulSupportedConfiguration, needs.hardwareModel.isSupported {
        info["supported"] = true
        info["cpus"] = needs.minimumSupportedCPUCount
        info["memory"] = needs.minimumSupportedMemorySize
    }
    let json = try JSONSerialization.data(withJSONObject: info, options: [.sortedKeys])
    say(String(decoding: json, as: UTF8.self))
}

/// A display of Apple's paravirtualized GPU, which gives a macOS guest Metal.
private func macGraphics() -> VZMacGraphicsDeviceConfiguration {
    let gpu = VZMacGraphicsDeviceConfiguration()
    gpu.displays = [VZMacGraphicsDisplayConfiguration(widthInPixels: 1920, heightInPixels: 1200, pixelsPerInch: 80)]
    return gpu
}

/// Write `data` as a private file under a name of its own, then link it to `name`, never over a file there.
private func publish(_ data: Data, as name: String, in dir: URL) throws {
    let temp = dir.appendingPathComponent("mac-" + UUID().uuidString)
    defer { unlink(temp.path) }
    guard FileManager.default.createFile(atPath: temp.path, contents: data, attributes: [.posixPermissions: 0o600]),
          link(temp.path, dir.appendingPathComponent(name).path) == 0
    else { throw storageError("Cannot save the macOS platform files.") }
}

/// Install macOS from BOXCRAFT_IPSW onto the leased disk. "P percent" lines report progress. The
/// platform files appear only once the installer has finished, so a machine without them has no macOS.
private func installMac(_ env: [String: String]) throws {
    guard let path = env["BOXCRAFT_EFI"], let ipsw = env["BOXCRAFT_IPSW"],
          let cpus = Int(env["BOXCRAFT_CPUS"] ?? ""), let mib = UInt64(env["BOXCRAFT_MIB"] ?? ""), mib <= 16777216
    else { fail("Invalid VM configuration.") }
    let efi = URL(fileURLWithPath: path), dir = efi.deletingLastPathComponent()
    let disk = try leasedDisk(efi)
    for name in [macFiles.model, macFiles.identity, macFiles.aux] {
        var info = stat()
        if lstat(dir.appendingPathComponent(name).path, &info) == 0 {
            throw storageError("macOS is already installed on this machine's disk.")
        }
    }
    let source = URL(fileURLWithPath: ipsw)
    let image = try wait { done in VZMacOSRestoreImage.load(from: source, completionHandler: done) }
    guard image.isSupported, let needs = image.mostFeaturefulSupportedConfiguration, needs.hardwareModel.isSupported
    else { throw storageError("This Mac cannot run the macOS version in this restore image.") }
    let memory = mib * 1024 * 1024
    guard cpus >= needs.minimumSupportedCPUCount, memory >= needs.minimumSupportedMemorySize else {
        throw storageError("This macOS version needs at least \(needs.minimumSupportedCPUCount) virtual CPUs and "
            + "\(needs.minimumSupportedMemorySize / 1024 / 1024) MiB of memory.")
    }
    umask(0o077)
    let aux = dir.appendingPathComponent("mac-aux-" + UUID().uuidString)
    defer { unlink(aux.path) }
    let platform = VZMacPlatformConfiguration()
    platform.auxiliaryStorage = try VZMacAuxiliaryStorage(
        creatingStorageAt: aux, hardwareModel: needs.hardwareModel, options: [])
    platform.hardwareModel = needs.hardwareModel
    let identity = VZMacMachineIdentifier()
    platform.machineIdentifier = identity
    let config = VZVirtualMachineConfiguration()
    config.platform = platform
    config.bootLoader = VZMacOSBootLoader()
    config.cpuCount = cpus
    config.memorySize = memory
    config.storageDevices = [disk]
    config.graphicsDevices = [macGraphics()]
    config.keyboards = [VZUSBKeyboardConfiguration()]
    config.pointingDevices = [VZUSBScreenCoordinatePointingDeviceConfiguration()]
    try config.validate()
    let vm = VZVirtualMachine(configuration: config)
    let installer = VZMacOSInstaller(virtualMachine: vm, restoringFromImageAt: source)
    var shown = -1
    let observation = installer.progress.observe(\.fractionCompleted, options: [.initial, .new]) { progress, _ in
        let percent = Int(progress.fractionCompleted * 100)
        DispatchQueue.main.async {
            if percent != shown { shown = percent; say("P \(percent)") }
        }
    }
    defer { observation.invalidate() }
    try wait { done in installer.install(completionHandler: done) }
    // All three or none: a machine with only some of them is refused at its next start.
    var published: [String] = []
    do {
        try publish(identity.dataRepresentation, as: macFiles.identity, in: dir)
        published.append(macFiles.identity)
        try publish(needs.hardwareModel.dataRepresentation, as: macFiles.model, in: dir)
        published.append(macFiles.model)
        guard link(aux.path, dir.appendingPathComponent(macFiles.aux).path) == 0 else {
            throw storageError("Cannot save the macOS platform files.")
        }
    } catch {
        for name in published { unlink(dir.appendingPathComponent(name).path) }
        throw error
    }
}

/// The platform of an installed macOS guest, read from the files its install published.
private func macPlatform(_ efi: URL) throws -> VZMacPlatformConfiguration {
    let dir = efi.deletingLastPathComponent()
    let file = { (name: String) throws -> URL in
        let url = dir.appendingPathComponent(name)
        _ = try privateFile(url)
        return url
    }
    let model = try file(macFiles.model), identity = try file(macFiles.identity), aux = try file(macFiles.aux)
    guard let hardware = VZMacHardwareModel(dataRepresentation: try Data(contentsOf: model)),
          let machine = VZMacMachineIdentifier(dataRepresentation: try Data(contentsOf: identity))
    else { throw storageError("The macOS platform files of this machine are damaged.") }
    guard hardware.isSupported else {
        throw storageError("This Mac cannot run the macOS version installed in this machine.")
    }
    let platform = VZMacPlatformConfiguration()
    platform.hardwareModel = hardware
    platform.machineIdentifier = machine
    platform.auxiliaryStorage = VZMacAuxiliaryStorage(url: aux)
    return platform
}

/// One line read from `fd` a byte at a time, so nothing after it is taken from the socket.
private func readLine(_ fd: Int32) -> String? {
    var bytes = [UInt8](), byte: UInt8 = 0
    while bytes.count <= 4096 {
        let count = read(fd, &byte, 1)
        if count < 0 && errno == EINTR { continue }
        if count <= 0 { return nil }
        if byte == 10 { return String(decoding: bytes, as: UTF8.self) }
        bytes.append(byte)
    }
    return nil
}

/// Start options that set up the first boot after an install with the account the user chose, which
/// arrives as one JSON line on the console socket and is never written to disk.
private func provisioning() throws -> VZMacOSVirtualMachineStartOptions {
    guard let line = readLine(STDOUT_FILENO),
          let answers = try JSONSerialization.jsonObject(with: Data(line.utf8)) as? [String: Any],
          let user = answers["user"] as? String, let name = answers["full_name"] as? String,
          let password = answers["password"] as? String
    else { throw storageError("Missing answers for unattended setup.") }
    #if compiler(>=6.4)
    if #available(macOS 27.0, *) {
        let options = VZMacGuestProvisioningOptions()
        options.username = user
        options.fullName = name
        options.password = password
        options.logsInAutomatically = answers["autologin"] as? Bool ?? false
        options.enablesRemoteLogin = answers["remote_login"] as? Bool ?? false
        let start = VZMacOSVirtualMachineStartOptions()
        try start.setGuestProvisioning(options)
        return start
    }
    #endif
    throw storageError("Unattended macOS setup needs macOS 27 or later on this Mac.")
}
#endif

func run(_ action: String, machineName: String?) throws -> Bool {
    guard VZVirtualMachine.isSupported else { fail("Virtualization is unavailable on this Mac.") }
    let persistent = action.hasPrefix("disk")
    let embedded = action.hasSuffix("console")
    let env = ProcessInfo.processInfo.environment
    // A macOS guest boots Apple's own loader on the Mac platform its install saved, from a disk only.
    let mac = persistent && env["BOXCRAFT_PLATFORM"] == "mac"
    #if arch(arm64)
    if action == "mac-image" {
        try describeImage(try restoreImage(env))
        return true
    }
    if action == "mac-install" {
        try installMac(env)
        return true
    }
    #else
    if mac || action.hasPrefix("mac-") { fail("macOS guests need a Mac with Apple silicon.") }
    #endif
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
    if mac && media != nil { fail("A macOS guest boots from its disk only.") }
    guard persistent || media != nil,
          let cpus = Int(env["BOXCRAFT_CPUS"] ?? ""), let mib = UInt64(env["BOXCRAFT_MIB"] ?? ""),
          mib <= 16777216, env["BOXCRAFT_FIRMWARE"] == "UEFI" else { fail("Invalid VM configuration.") }
    config.cpuCount = cpus
    config.memorySize = mib * 1024 * 1024
    if let media {
        let iso = try VZDiskImageStorageDeviceAttachment(url: URL(fileURLWithPath: media), readOnly: true)
        config.storageDevices.append(VZUSBMassStorageDeviceConfiguration(attachment: iso))
    }
    var startOptions: VZVirtualMachineStartOptions?
    if persistent {
        guard let path = env["BOXCRAFT_EFI"] else { fail("Missing Apple EFI storage.") }
        let efi = URL(fileURLWithPath: path)
        #if arch(arm64)
        if mac {
            config.platform = try macPlatform(efi)
            config.bootLoader = VZMacOSBootLoader()
            config.storageDevices.append(try leasedDisk(efi))
            if env["BOXCRAFT_PROVISION"] == "1" { startOptions = try provisioning() }
        }
        #endif
        if !mac { config.storageDevices.append(try persistentStorage(efi, loader: loader)) }
        if embedded, env["BOXCRAFT_DETACHED"] == "1" {
            listener = try controlSocket(efi.deletingLastPathComponent())
        }
        if env["BOXCRAFT_NAT"] == "1" { config.networkDevices = [try networkDevice(efi)] }
    }
    // Rust passes folders for a disk boot only. "tag=/folder" is read-only, "tag:rw=/folder" is writable.
    // A macOS guest mounts them all by itself, each as a folder named by its tag, in one device.
    var automount: [String: VZSharedDirectory] = [:]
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
        let directory = VZSharedDirectory(url: URL(fileURLWithPath: path), readOnly: name.count == 1)
        if mac {
            automount[tag] = directory
            continue
        }
        let device = VZVirtioFileSystemDeviceConfiguration(tag: tag)
        device.share = VZSingleDirectoryShare(directory: directory)
        config.directorySharingDevices.append(device)
    }
    if !automount.isEmpty {
        let device = VZVirtioFileSystemDeviceConfiguration(tag: VZVirtioFileSystemDeviceConfiguration.macOSGuestAutomountTag)
        device.share = VZMultipleDirectoryShare(directories: automount)
        config.directorySharingDevices.append(device)
    }
    if mac, env["BOXCRAFT_SOUND"] == "1" {
        // Playback only, as on other disk guests: the guest never gets a microphone.
        let output = VZVirtioSoundDeviceOutputStreamConfiguration()
        output.sink = VZHostAudioOutputStreamSink()
        let sound = VZVirtioSoundDeviceConfiguration()
        sound.streams = [output]
        config.audioDevices = [sound]
    }
    if persistent, embedded, !mac, env["BOXCRAFT_CLIPBOARD"] == "1" {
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
    #if arch(arm64)
    if mac {
        config.graphicsDevices = [macGraphics()]
        if #available(macOS 14.0, *) { config.keyboards = [VZMacKeyboardConfiguration()] } else {
            config.keyboards = [VZUSBKeyboardConfiguration()]
        }
        // The console places the pointer at a spot on the display. The trackpad adds gestures.
        config.pointingDevices = [VZUSBScreenCoordinatePointingDeviceConfiguration(), VZMacTrackpadConfiguration()]
    }
    #endif
    if !mac {
        let gpu = VZVirtioGraphicsDeviceConfiguration()
        gpu.scanouts = [VZVirtioGraphicsScanoutConfiguration(widthInPixels: 1024, heightInPixels: 768)]
        config.graphicsDevices = [gpu]
        config.keyboards = [VZUSBKeyboardConfiguration()]
        config.pointingDevices = [VZUSBScreenCoordinatePointingDeviceConfiguration()]
        config.entropyDevices = [VZVirtioEntropyDeviceConfiguration()]
    }
    try config.validate()
    let app = NSApplication.shared
    let vm = VZVirtualMachine(configuration: config)
    if embedded {
        // No Dock icon, menu bar or window: the desktop that started this helper shows the guest.
        app.setActivationPolicy(.prohibited)
        let console = mac ? Embedded(vm, listener: listener, size: NSSize(width: 1920, height: 1200))
                          : Embedded(vm, listener: listener)
        DispatchQueue.main.async {
            guard let startOptions else { return vm.start(completionHandler: console.didStart) }
            vm.start(options: startOptions) { error in console.didStart(error.map { .failure($0) } ?? .success(())) }
        }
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
          ["probe", "check", "live", "console", "disk-console", "mac-image", "mac-install"].contains(action),
          arguments.count == 1 || (!["probe", "check", "mac-image", "mac-install"].contains(action) && arguments.count == 2)
    else { fail("Expected probe, check, mac-image, mac-install, live, console or disk-console [machine name].") }
    exit(try run(action, machineName: arguments.dropFirst().first) ? 0 : 1)
} catch { fail(error.localizedDescription) }
