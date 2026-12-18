import SwiftUI
import KopuzProto

enum SleepAfter: Hashable {
    case minutes(Int)
    case endOfTrack
}

struct SleepTimer {
    let choice: SleepAfter?
    let deadline: Date?

    init(_ state: Kopuz_V1_PlayerState) {
        switch state.sleep.kind {
        case .deadline(let timer):
            choice = .minutes(Int(timer.durationMs / 60_000))
            deadline = Date.now.addingTimeInterval((Double(timer.atMs) - Double(state.nowMs)) / 1000)
        case .endOfTrack:
            choice = .endOfTrack
            deadline = nil
        case nil:
            choice = nil
            deadline = nil
        }
    }
}

struct PlaybackOptions: View {
    @Environment(\.openWindow) private var openWindow
    private var daemon: Daemon { .shared }

    var body: some View {
        let timer = daemon.sleepTimer
        if daemon.capabilities.musicVideos, let cut = daemon.track?.cut {
            Button(cut == .song ? fluent("mac_switch_to_video") : fluent("mac_switch_to_song")) {
                daemon.setVersion(cut == .song ? .video : .song)
                if cut == .song { Shell.shared.fullPlayer = true }
            }
            .disabled(daemon.loading)
        }
        if daemon.hasQuickControls {
            Button(fluent("mac_integration_controls") + "…", systemImage: "switch.2") { Shell.shared.quickControls = true }
        }
        if PlayerWindow.otherDisplayFrame != nil {
            Button(fluent("mac_player_on_other_display"), systemImage: "display.2") { openWindow(id: "presentation") }
        }
        Menu(Strings.label("playback_speed", "Playback Speed"), systemImage: "speedometer") {
            Picker(Strings.label("playback_speed", "Playback Speed"), selection: Binding(get: { daemon.speed }, set: { daemon.setSpeed($0) })) {
                ForEach([0.5, 0.75, 1, 1.25, 1.5, 2], id: \.self) { speed in
                    Text("\(speed.formatted())×").tag(speed)
                }
            }
            .pickerStyle(.inline)
            .labelsHidden()
        }
        Menu(Strings.label("sleep_timer", "Sleep Timer"), systemImage: "moon") {
            if let deadline = timer.deadline {
                Text(fluent("mac_pauses_at_arg1", ["v1": deadline.formatted(.dateTime.hour().minute().locale(Strings.locale))]))
                Divider()
            }
            Picker(Strings.label("sleep_timer", "Sleep Timer"), selection: Binding(
                get: { timer.choice }, set: { daemon.setSleepTimer($0) }
            )) {
                Text(fluent("sleep_timer_off")).tag(nil as SleepAfter?)
                ForEach([5, 15, 30, 45, 60], id: \.self) { minutes in
                    Text(fluent("mac_arg1_minutes", ["v1": "\(minutes)"])).tag(SleepAfter.minutes(minutes))
                }
                Text(fluent("mac_end_of_song")).tag(SleepAfter.endOfTrack)
            }
            .pickerStyle(.inline)
            .labelsHidden()
        }
    }
}
