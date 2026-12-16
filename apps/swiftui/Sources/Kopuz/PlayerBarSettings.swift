import KopuzProto
import SwiftUI

enum BarSize: String, CaseIterable {
    case small, normal, large

    var displayName: String {
        switch self {
        case .small: fluent("interface_player_cover_small")
        case .normal: fluent("ui_normal")
        case .large: fluent("interface_player_cover_large")
        }
    }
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
        Section(Strings.label("mini_player", "Mini Player")) {
            Toggle(fluent("mac_hide_the_title_bar"), isOn: $frameless)
            .settingTarget("mini")
            Toggle(fluent("mac_minimize_kopuz_while_mini_player_is_open"), isOn: $hideLibrary)
        }
        Section(fluent("mac_menu_bar")) {
            Toggle(isOn: $menuEnabled) {
                Text(fluent("mac_show_kopuz_in_the_menu_bar"))
                Text(fluent("mac_control_playback_and_reopen_kopuz_after"))
            }
            .settingTarget("menu")
            .onChange(of: menuEnabled) { PlaybackMenu.shared.configure(openWindow) }
            Toggle(fluent("mac_show_lyrics_in_the_menu_bar"), isOn: $menuLyrics)
                .disabled(!menuEnabled)
                .onChange(of: menuLyrics) { PlaybackMenu.shared.configure(openWindow) }
        }
        Section(fluent("settings_player")) {
            Picker(fluent("mac_position"), selection: preferences.binding(\.playerBarPosition) { .playerBarPosition($0) }) {
                Text(fluent("position_bottom")).tag(Kopuz_V1_PlayerBarPosition.bottom)
                Text(fluent("position_top")).tag(Kopuz_V1_PlayerBarPosition.top)
            }.setting(.playerBarPosition)
            Toggle(fluent("mac_use_player_bar_in_full_screen"), isOn: preferences.binding(\.fullscreenUsePlayerBar) { .fullscreenUsePlayerBar($0) })
                .setting(.fullscreenUsePlayerBar)
            Picker(fluent("mac_bar_size"), selection: $size) {
                ForEach(BarSize.allCases, id: \.self) { Text($0.displayName).tag($0) }
            }
            .settingTarget("bar")
            Picker(fluent("interface_player_cover"), selection: $cover) {
                Text(fluent("interface_player_cover_small")).tag(34)
                Text(fluent("interface_player_cover_medium")).tag(44)
                Text(fluent("interface_player_cover_large")).tag(54)
            }
            DisclosureGroup(fluent("mac_show_in_player_bar")) {
                Toggle(fluent("shuffle"), isOn: $shuffle)
                Toggle(fluent("mac_repeat"), isOn: $loop)
                Toggle(fluent("volume"), isOn: $volume)
                Toggle(fluent("shortcuts_queue"), isOn: $queue)
                Toggle(fluent("lyrics"), isOn: $lyrics)
                Toggle(fluent("mac_favorite"), isOn: $favorite)
                Toggle(fluent("mac_audio_quality"), isOn: $quality)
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
        LabeledContent(Strings.label("volume_scroll_step", "Volume scroll step")) {
            Slider(value: Binding(get: { value }, set: { draft = $0 }), in: 0...0.5, step: 0.01) { editing in
                if !editing, let draft {
                    preferences.edit(.volumeScrollStep(Float(draft))) { $0.volumeScrollStep = Float(draft) }
                    self.draft = nil
                }
            }
            .accessibilityLabel(Strings.label("volume_scroll_step", "Volume scroll step"))
            .frame(width: 170)
            Text(value > 0 ? value.formatted(.percent.precision(.fractionLength(0))) : fluent("mac_off"))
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
