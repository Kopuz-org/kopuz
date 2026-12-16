import KopuzProto
import SwiftUI

enum BarSize: String, CaseIterable {
    case small, normal, large
    var scale: CGFloat {
        switch self {
        case .small: 0.88
        case .normal: 1
        case .large: 1.15
        }
    }
}

struct PlayerBarSettings: View {
    private var preferences: Preferences { .shared }
    @WindowSetting("bar.size") private var size = BarSize.normal
    @WindowSetting("bar.cover") private var cover = 44
    @WindowSetting("bar.shuffle") private var shuffle = true
    @WindowSetting("bar.repeat") private var loop = true
    @WindowSetting("bar.volume") private var volume = true
    @WindowSetting("bar.queue") private var queue = true
    @WindowSetting("bar.lyrics") private var lyrics = true
    @WindowSetting("bar.favorite") private var favorite = true
    @WindowSetting("bar.quality") private var quality = false
    @WindowSetting("mini.frameless") private var frameless = false
    @WindowSetting("mini.hideLibrary") private var hideLibrary = false
    @WindowSetting("menu.enabled") private var menuEnabled = false
    @WindowSetting("menu.lyrics") private var menuLyrics = false
    @Environment(\.openWindow) private var openWindow

    var body: some View {
        Section("Mini Player") {
            Toggle("Hide the title bar", isOn: $frameless)
            .settingTarget("mini")
            Toggle("Minimize Kopuz while Mini Player is open", isOn: $hideLibrary)
        }
        Section("Menu Bar") {
            Toggle(isOn: $menuEnabled) {
                Text("Show Kopuz in the menu bar")
                Text("Control playback and reopen Kopuz after closing the library window.")
            }
            .settingTarget("menu")
            .onChange(of: menuEnabled) { PlaybackMenu.shared.configure(openWindow) }
            Toggle("Show lyrics in the menu bar", isOn: $menuLyrics)
                .disabled(!menuEnabled)
                .onChange(of: menuLyrics) { PlaybackMenu.shared.configure(openWindow) }
        }
        Section("Player") {
            Picker("Position", selection: preferences.binding(\.playerBarPosition) { .playerBarPosition($0) }) {
                Text("Bottom").tag(Kopuz_V1_PlayerBarPosition.bottom)
                Text("Top").tag(Kopuz_V1_PlayerBarPosition.top)
            }.setting(.playerBarPosition)
            Toggle("Use player bar in full screen", isOn: preferences.binding(\.fullscreenUsePlayerBar) { .fullscreenUsePlayerBar($0) })
                .setting(.fullscreenUsePlayerBar)
            Picker("Bar size", selection: $size) {
                ForEach(BarSize.allCases, id: \.self) { Text($0.rawValue.capitalized).tag($0) }
            }
            .settingTarget("bar")
            Picker("Cover size", selection: $cover) {
                Text("Small").tag(34)
                Text("Medium").tag(44)
                Text("Large").tag(54)
            }
            DisclosureGroup("Show in player bar") {
                Toggle("Shuffle", isOn: $shuffle)
                Toggle("Repeat", isOn: $loop)
                Toggle("Volume", isOn: $volume)
                Toggle("Queue", isOn: $queue)
                Toggle("Lyrics", isOn: $lyrics)
                Toggle("Favorite", isOn: $favorite)
                Toggle("Audio quality", isOn: $quality)
            }
            InterfaceReset(.player)
        }
    }
}

struct VolumeStep: View {
    private var preferences: Preferences { .shared }
    @State private var draft: Double?

    var body: some View {
        let value = draft ?? Double(preferences.config.volumeScrollStep)
        LabeledContent("Volume scroll step") {
            Slider(value: Binding(get: { value }, set: { draft = $0 }), in: 0...0.5, step: 0.01) { editing in
                if !editing, let draft {
                    preferences.edit(.volumeScrollStep(Float(draft))) { $0.volumeScrollStep = Float(draft) }
                    self.draft = nil
                }
            }
            .accessibilityLabel("Volume scroll step")
            .frame(width: 170)
            Text(value > 0 ? value.formatted(.percent.precision(.fractionLength(0))) : "Off")
                .monospacedDigit().frame(minWidth: 42, alignment: .trailing)
        }
        .setting(.volumeScrollStep)
    }
}

struct VolumeWheel {
    private var remainder = 0.0

    mutating func change(_ delta: Double, precise: Bool, step: Float) -> Float {
        guard step > 0 else { remainder = 0; return 0 }
        remainder = min(3, max(-3, remainder + delta / (precise ? 60 : 1)))
        let steps = remainder.rounded(.towardZero)
        remainder -= steps
        return Float(steps) * step
    }
}

/// Only participate in wheel hit testing. Clicks and drags belong to the control below.
struct VolumeScroll: NSViewRepresentable {
    func makeNSView(context: Context) -> Receiver { Receiver() }
    func updateNSView(_ view: Receiver, context: Context) { view.enabled = context.environment.isEnabled }

    final class Receiver: NSView {
        var enabled = true
        var eventType: () -> NSEvent.EventType? = { NSApp.currentEvent?.type }
        var step: () -> Float = { Preferences.shared.config.volumeScrollStep }
        var adjust: (Float) -> Void = { delta in
            let daemon = Daemon.shared
            daemon.setVolume((daemon.muted ? 0 : daemon.volume) + delta)
        }
        private var wheel = VolumeWheel()

        override func hitTest(_ point: NSPoint) -> NSView? {
            // SwiftUI can report the entire hosting window as this view's visibleRect.
            guard enabled, eventType() == .scrollWheel, step() > 0,
                  bounds.contains(convert(point, from: superview)) else { return nil }
            return super.hitTest(point)
        }

        override func scrollWheel(with event: NSEvent) {
            let increment = step()
            guard enabled, increment > 0, event.scrollingDeltaY != 0 else {
                super.scrollWheel(with: event)
                return
            }
            let delta = wheel.change(event.scrollingDeltaY, precise: event.hasPreciseScrollingDeltas, step: increment)
            if delta != 0 { adjust(delta) }
        }
    }
}
