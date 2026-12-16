#if KOPUZ_PERF
import AppKit
import Darwin
import OSLog
import QuartzCore

/// Drives scripted input at the display's frame rate and records how long the main thread was
/// busy in each frame. Built only with `-DKOPUZ_PERF` (see perf/README.md); the stock SwiftUI
/// baseline in perf/baseline compiles this same file, so both apps are measured the same way.
///
/// Each frame posts its input through `NSApp.sendEvent`. While the window is occluded (a headless
/// or locked session) AppKit does not display it, so the harness then lays out and commits the
/// window itself each frame.
@MainActor
final class PerfHarness {
    let window: NSWindow
    private let out: FileHandle
    private let theme: String
    private let interval: TimeInterval
    private var timer: Timer?
    private var tick: CheckedContinuation<Void, Never>?
    private var observer: CFRunLoopObserver?
    private var awakeSince: TimeInterval?
    private var bucket: TimeInterval = 0
    private var frames: [Double] = []
    private var lastTick: TimeInterval = 0
    private var gaps: [Double] = []
    /// Main-thread CPU time per frame. Busy time is wall-clock and grows when other processes
    /// preempt the thread on a loaded machine; CPU time does not.
    private var cpuFrames: [Double] = []
    private var lastCPU: TimeInterval = 0
    /// Main-thread instructions retired per frame, in millions: unlike either time it does not
    /// change with load or with which core class the thread ran on, so A/B runs compare on it.
    private var instructions: [Double] = []
    private var lastInstructions: UInt64 = 0
    private var recording = false
    /// How far the last `scrollToEnd` moved the page, written with the scenario so a run that
    /// never reached its page shows up.
    private var travelled: CGFloat = 0
    private let signposter = OSSignposter(subsystem: "moe.kopuz.perf", category: .pointsOfInterest)
    private var activity: NSObjectProtocol?

    init(window: NSWindow, output: String, theme: String = "system") {
        self.theme = theme
        self.window = window
        FileManager.default.createFile(atPath: output, contents: nil)
        out = FileHandle(forWritingAtPath: output) ?? .standardOutput
        let fps = max(window.screen?.maximumFramesPerSecond ?? 60, 30)
        interval = 1.0 / Double(fps)
        // An occluded app is put to sleep by App Nap, which would stretch the frame timer.
        activity = ProcessInfo.processInfo.beginActivity(
            options: [.userInitiated, .latencyCritical], reason: "Scripted frame measurement")
        installObserver()
        let timer = Timer(timeInterval: interval, repeats: true) { [weak self] _ in
            MainActor.assumeIsolated { self?.fire() }
        }
        timer.tolerance = 0
        RunLoop.main.add(timer, forMode: .common)
        self.timer = timer
    }

    var refreshRate: Int { Int((1 / interval).rounded()) }

    private func installObserver() {
        let activities = CFRunLoopActivity.afterWaiting.rawValue | CFRunLoopActivity.beforeWaiting.rawValue
        let observer = CFRunLoopObserverCreateWithHandler(nil, activities, true, 0) { [weak self] _, activity in
            MainActor.assumeIsolated {
                guard let self else { return }
                let now = CACurrentMediaTime()
                if activity == .afterWaiting {
                    self.awakeSince = now
                } else if let since = self.awakeSince {
                    self.bucket += now - since
                    self.awakeSince = nil
                }
            }
        }
        CFRunLoopAddObserver(CFRunLoopGetMain(), observer, .commonModes)
        self.observer = observer
    }

    private func fire() {
        let now = CACurrentMediaTime()
        if let since = awakeSince {
            bucket += now - since
            awakeSince = now
        }
        let cpu = Self.mainThreadCPU()
        let retired = Self.instructionsRetired()
        if recording {
            frames.append(bucket * 1000)
            gaps.append((now - lastTick) * 1000)
            cpuFrames.append((cpu - lastCPU) * 1000)
            instructions.append(Double(retired &- lastInstructions) / 1e6)
        }
        lastCPU = cpu
        lastInstructions = retired
        bucket = 0
        lastTick = now
        let waiting = tick
        tick = nil
        waiting?.resume()
    }

    /// Commit what the frame's input changed, then wait for the next frame.
    func frame() async {
        commit()
        await withCheckedContinuation { tick = $0 }
    }

    func frames(_ count: Int) async {
        for _ in 0..<count { await frame() }
    }

    /// Wait up to `limit` frames for `done`, without recording.
    func wait(upTo limit: Int = 600, until done: () -> Bool) async {
        var left = limit
        while !done(), left > 0 {
            await frame()
            left -= 1
        }
    }

    func commit() {
        guard !window.occlusionState.contains(.visible), let view = window.contentView else { return }
        view.layoutSubtreeIfNeeded()
        window.displayIfNeeded()
        CATransaction.flush()
    }

    /// Record every frame `body` drives and write one JSON line for `name`.
    func measure(_ name: String, _ body: () async -> Void) async {
        await frame()
        frames = []
        gaps = []
        cpuFrames = []
        instructions = []
        let cpuStart = Self.mainThreadCPU()
        let start = CACurrentMediaTime()
        let id = signposter.makeSignpostID()
        let state = signposter.beginInterval("scenario", id: id, "\(name, privacy: .public)")
        recording = true
        travelled = 0
        await body()
        await frame()
        recording = false
        signposter.endInterval("scenario", state)
        let wall = CACurrentMediaTime() - start
        let cpu = Self.mainThreadCPU() - cpuStart
        write(name: name, start: start, wall: wall, cpu: cpu)
    }

    private func write(name: String, start: TimeInterval, wall: TimeInterval, cpu: TimeInterval) {
        let budget = interval * 1000
        let sorted = frames.sorted()
        func percentile(_ p: Double) -> Double {
            sorted.isEmpty ? 0 : sorted[min(sorted.count - 1, Int(Double(sorted.count) * p))]
        }
        let hitches = frames.map { max(0, $0 - budget) }
        let row: [String: Any] = [
            "scenario": name,
            "theme": theme,
            "start_uptime": start,
            "visible": window.occlusionState.contains(.visible),
            "refresh_hz": refreshRate,
            "frames": frames.count,
            "seconds": wall,
            "busy_median_ms": percentile(0.5),
            "busy_p95_ms": percentile(0.95),
            "busy_max_ms": sorted.last ?? 0,
            "over_16_7": frames.filter { $0 > 16.67 }.count,
            "over_8_3": frames.filter { $0 > 8.33 }.count,
            "hitch_ms_per_s": hitches.reduce(0, +) / max(wall, 0.001),
            "hitches_over_1_frame": hitches.filter { $0 > budget }.count,
            "hitches_over_3_frames": hitches.filter { $0 > budget * 3 }.count,
            "main_cpu_pct": cpu / max(wall, 0.001) * 100,
            "gap_max_ms": gaps.max() ?? 0,
            "scrolled_pt": Double(travelled),
            "busy_ms": frames.map { ($0 * 100).rounded() / 100 },
            "cpu_ms": cpuFrames.map { ($0 * 100).rounded() / 100 },
            "minstr": instructions.map { ($0 * 100).rounded() / 100 },
        ]
        if let data = try? JSONSerialization.data(withJSONObject: row, options: [.sortedKeys]) {
            out.write(data)
            out.write(Data("\n".utf8))
        }
    }

    func finish() {
        timer?.invalidate()
        try? out.close()
    }

    private typealias SelfCounts = @convention(c) (Int32, UnsafeMutableRawPointer, Int) -> Int32
    private static let selfCounts = dlsym(UnsafeMutableRawPointer(bitPattern: -2), "thread_selfcounts")
        .map { unsafeBitCast($0, to: SelfCounts.self) }

    /// `thread_selfcounts(1, …)` fills instructions then cycles for the calling thread.
    private static func instructionsRetired() -> UInt64 {
        var counts: (UInt64, UInt64) = (0, 0)
        guard let selfCounts, withUnsafeMutableBytes(of: &counts, { selfCounts(1, $0.baseAddress!, 16) }) == 0 else { return 0 }
        return counts.0
    }

    private static func mainThreadCPU() -> TimeInterval {
        var info = thread_basic_info()
        var count = mach_msg_type_number_t(MemoryLayout<thread_basic_info>.size / MemoryLayout<integer_t>.size)
        let thread = pthread_mach_thread_np(pthread_self())
        let result = withUnsafeMutablePointer(to: &info) {
            $0.withMemoryRebound(to: integer_t.self, capacity: Int(count)) {
                thread_info(thread, thread_flavor_t(THREAD_BASIC_INFO), $0, &count)
            }
        }
        guard result == KERN_SUCCESS else { return 0 }
        let user = Double(info.user_time.seconds) + Double(info.user_time.microseconds) / 1e6
        let system = Double(info.system_time.seconds) + Double(info.system_time.microseconds) / 1e6
        return user + system
    }

    // MARK: Input

    /// The vertical scroll view under the middle of the detail column: the page on screen.
    func pageScrollView() -> NSScrollView? {
        let point = NSPoint(x: window.frame.width * 0.6, y: window.frame.height * 0.5)
        var view = window.contentView?.superview?.hitTest(point)
        while let current = view {
            if let scroll = current as? NSScrollView, let document = scroll.documentView,
               document.frame.height > scroll.contentView.bounds.height + 1 {
                return scroll
            }
            view = current.superview
        }
        return nil
    }

    private func globalPoint(_ windowPoint: NSPoint) -> CGPoint {
        let screen = window.convertPoint(toScreen: windowPoint)
        let top = NSScreen.screens.first?.frame.maxY ?? 0
        return CGPoint(x: screen.x, y: top - screen.y)
    }

    func centre(of view: NSView) -> NSPoint {
        view.convert(NSPoint(x: view.bounds.midX, y: view.bounds.midY), to: nil)
    }

    private static let windowField = CGEventField(rawValue: 51)!
    private typealias SetWindowLocation = @convention(c) (CGEvent, CGPoint) -> Void
    private static let setWindowLocation = unsafeBitCast(
        dlsym(UnsafeMutableRawPointer(bitPattern: -2), "CGEventSetWindowLocation"), to: SetWindowLocation.self)

    /// One continuous (pixel) scroll event at `point` (window coordinates), `dy` points down the
    /// page. It carries no gesture phase: posted events with a phase leave the scroll
    /// view where it is.
    func scroll(at point: NSPoint, dy: CGFloat) {
        guard let event = CGEvent(scrollWheelEvent2Source: nil, units: .pixel, wheelCount: 1,
                                  wheel1: Int32(-dy), wheel2: 0, wheel3: 0) else { return }
        event.location = globalPoint(point)
        event.setIntegerValueField(.scrollWheelEventIsContinuous, value: 1)
        event.setDoubleValueField(.scrollWheelEventFixedPtDeltaAxis1, value: -dy)
        event.setIntegerValueField(.scrollWheelEventPointDeltaAxis1, value: Int64(-dy))
        // NSEvent(cgEvent:) leaves an event without a window unless the window server's private
        // window field and window-relative location are set; without a window NSApp drops it.
        event.setIntegerValueField(Self.windowField, value: Int64(window.windowNumber))
        Self.setWindowLocation(event, CGPoint(x: point.x, y: window.frame.height - point.y))
        guard let ns = NSEvent(cgEvent: event) else { return }
        NSApp.sendEvent(ns)
    }

    /// Scroll the page under `point` down at `speed` points per frame until it reaches the end
    /// or `limit` frames pass.
    func scrollToEnd(of scroll: NSScrollView, speed: CGFloat, limit: Int) async {
        let point = centre(of: scroll)
        await driveScroll(scroll, limit: limit) { self.scroll(at: point, dy: speed) }
    }

    /// Move the document directly for split comparisons without posting input events.
    func advanceDocument(_ scroll: NSScrollView, speed: CGFloat, limit: Int) async {
        await driveScroll(scroll, limit: limit) {
            let clip = scroll.contentView
            let next = clip.bounds.offsetBy(dx: 0, dy: speed)
            clip.scroll(to: clip.constrainBoundsRect(next).origin)
            scroll.reflectScrolledClipView(clip)
        }
    }

    private func driveScroll(_ scroll: NSScrollView, limit: Int, step: () -> Void) async {
        var left = limit
        var still = 0
        travelled = 0
        var last = scroll.contentView.bounds.origin.y
        // The end is where the page stops moving: content insets under the toolbar make the
        // document height alone an unreliable bottom.
        while left > 0, still < 5 {
            step()
            await frame()
            travelled = scroll.contentView.bounds.origin.y
            let y = scroll.contentView.bounds.origin.y
            still = y == last ? still + 1 : 0
            last = y
            left -= 1
        }
    }

    func scrollToTop(_ scroll: NSScrollView) {
        scroll.contentView.scroll(to: .zero)
        scroll.reflectScrolledClipView(scroll.contentView)
    }

    func move(to point: NSPoint) {
        guard let event = NSEvent.mouseEvent(
            with: .mouseMoved, location: point, modifierFlags: [], timestamp: ProcessInfo.processInfo.systemUptime,
            windowNumber: window.windowNumber, context: nil, eventNumber: 0, clickCount: 0, pressure: 0
        ) else { return }
        NSApp.sendEvent(event)
    }
}
#endif
