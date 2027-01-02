import AppKit
import KopuzProto
import SwiftUI

enum VisualizerStyle: String, CaseIterable, Sendable {
    case off
    case bars
    case wave
    case mirror
    case radial

    nonisolated static let key = "ui.visualizer"

    @MainActor
    var title: String {
        switch self {
        case .off: fluent("disabled")
        case .bars: fluent("visualizer_bars")
        case .wave: fluent("visualizer_wave")
        case .mirror: fluent("visualizer_mirror")
        case .radial: fluent("visualizer_radial")
        }
    }

    nonisolated static func clampUnit(_ value: Float) -> CGFloat {
        value.isFinite ? CGFloat(min(max(value, 0), 1)) : 0
    }

    nonisolated static func clampSigned(_ value: Float) -> CGFloat {
        value.isFinite ? CGFloat(min(max(value, -1), 1)) : 0
    }
}

@MainActor
@Observable
private final class SpectrumFeed {
    var bands: [Float] = []
    var waveform: [Float] = []
    var hasSignal = false

    func apply(_ frame: Kopuz_V1_SpectrumFrame) {
        bands = frame.bands
        waveform = frame.waveform
        hasSignal = frame.active
    }

    func reset() {
        bands = []
        waveform = []
        hasSignal = false
    }
}

/// Live audio visualizer fed by the daemon's `WatchSpectrum` stream.
struct AudioVisualizer: View {
    let active: Bool
    @AppStorage(VisualizerStyle.key) private var styleRaw = VisualizerStyle.off.rawValue
    @State private var feed = SpectrumFeed()
    @State private var appHidden = NSApp.isHidden
    private var daemon: Daemon { .shared }

    private var style: VisualizerStyle {
        VisualizerStyle(rawValue: styleRaw) ?? .off
    }

    var body: some View {
        let currentStyle = style
        let running = currentStyle != .off && active && !appHidden && daemon.connected
        Group {
            if running, feed.hasSignal || !feed.bands.isEmpty || !feed.waveform.isEmpty {
                Canvas { context, size in
                    draw(style: currentStyle, bands: feed.bands, waveform: feed.waveform, in: &context, size: size)
                }
            }
        }
        .onReceive(NotificationCenter.default.publisher(for: NSApplication.didHideNotification)) { _ in
            appHidden = true
        }
        .onReceive(NotificationCenter.default.publisher(for: NSApplication.didUnhideNotification)) { _ in
            appHidden = false
        }
        .task(id: "\(currentStyle.rawValue)|\(running)") {
            guard running else {
                feed.reset()
                return
            }
            let target = feed
            defer { target.reset() }
            while !Task.isCancelled {
                if let api = daemon.api {
                    try? await api.watchSpectrum(.with {
                        $0.bands = 32
                        $0.fps = 30
                    }) { response in
                        for try await frame in response.messages {
                            if Task.isCancelled { break }
                            await target.apply(frame)
                        }
                    }
                }
                target.reset()
                guard !Task.isCancelled else { break }
                try? await Task.sleep(for: .seconds(1))
            }
        }
    }

    private func draw(
        style: VisualizerStyle,
        bands: [Float],
        waveform: [Float],
        in context: inout GraphicsContext,
        size: CGSize
    ) {
        guard size.width > 1, size.height > 1 else { return }
        switch style {
        case .off:
            return
        case .bars:
            drawBars(bands: bands, mirror: false, in: &context, size: size)
        case .mirror:
            drawBars(bands: bands, mirror: true, in: &context, size: size)
        case .wave:
            drawWave(waveform: waveform, bands: bands, in: &context, size: size)
        case .radial:
            drawRadial(bands: bands, in: &context, size: size)
        }
    }

    private func drawBars(
        bands: [Float],
        mirror: Bool,
        in context: inout GraphicsContext,
        size: CGSize
    ) {
        guard !bands.isEmpty else { return }
        let slot = size.width / CGFloat(bands.count)
        let width = min(max(slot * 0.62, 2), 20)
        let inset = (slot - width) * 0.5
        let maxHeight = mirror ? size.height * 0.34 : size.height * 0.42
        let radius = width * 0.5
        for (index, raw) in bands.enumerated() {
            let level = VisualizerStyle.clampUnit(raw)
            let height = max(2, level * maxHeight)
            let x = CGFloat(index) * slot + inset
            let rect: CGRect
            if mirror {
                rect = CGRect(x: x, y: size.height * 0.5 - height, width: width, height: height * 2)
            } else {
                rect = CGRect(x: x, y: size.height - height, width: width, height: height)
            }
            let alpha = 0.10 + 0.24 * level
            context.fill(
                Path(roundedRect: rect, cornerRadius: radius),
                with: .color(.white.opacity(alpha))
            )
        }
    }

    private func drawWave(
        waveform: [Float],
        bands: [Float],
        in context: inout GraphicsContext,
        size: CGSize
    ) {
        let samples: [CGFloat]
        if !waveform.isEmpty {
            samples = waveform.map(VisualizerStyle.clampSigned)
        } else if !bands.isEmpty {
            samples = bands.enumerated().map { idx, val in
                VisualizerStyle.clampUnit(val) * (idx.isMultiple(of: 2) ? 1 : -1)
            }
        } else {
            return
        }
        guard samples.count >= 2 else { return }
        let centerY = size.height * 0.5
        let amp = size.height * 0.28
        let step = size.width / CGFloat(samples.count - 1)
        var path = Path()
        for (index, sample) in samples.enumerated() {
            let point = CGPoint(x: CGFloat(index) * step, y: centerY - sample * amp)
            if index == 0 {
                path.move(to: point)
            } else {
                path.addLine(to: point)
            }
        }
        context.stroke(
            path,
            with: .color(.white.opacity(0.28)),
            style: StrokeStyle(lineWidth: 2.5, lineCap: .round, lineJoin: .round)
        )
    }

    private func drawRadial(
        bands: [Float],
        in context: inout GraphicsContext,
        size: CGSize
    ) {
        guard !bands.isEmpty else { return }
        let center = CGPoint(x: size.width * 0.5, y: size.height * 0.5)
        let minSide = min(size.width, size.height)
        let inner = minSide * 0.24
        let reach = minSide * 0.20
        let count = CGFloat(bands.count)
        for (index, raw) in bands.enumerated() {
            let level = VisualizerStyle.clampUnit(raw)
            let angle = (CGFloat(index) / count) * .pi * 2
            let outer = inner + max(4, level * reach)
            let start = CGPoint(x: center.x + cos(angle) * inner, y: center.y + sin(angle) * inner)
            let end = CGPoint(x: center.x + cos(angle) * outer, y: center.y + sin(angle) * outer)
            var spoke = Path()
            spoke.move(to: start)
            spoke.addLine(to: end)
            context.stroke(
                spoke,
                with: .color(.white.opacity(0.10 + 0.26 * level)),
                style: StrokeStyle(lineWidth: 3.5, lineCap: .round)
            )
        }
    }
}
