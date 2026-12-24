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
    private var daemon: Daemon { .shared }
    @Environment(\.openWindow) private var openWindow
    /// Set in Now Playing, which shows the video itself.
    var inPlayer = false

    var body: some View {
        let timer = daemon.sleepTimer
        if daemon.capabilities.musicVideos, let cut = daemon.track?.cut {
            Button(cut == .song ? "Switch to Video" : "Switch to Song") {
                daemon.setVersion(cut == .song ? .video : .song)
                if cut == .song, !inPlayer {
                    openWindow(id: "main")
                    Shell.shared.fullPlayer = true
                }
            }
            .disabled(daemon.loading)
        }
        Button("Integration Controls…", systemImage: "switch.2") {
            openWindow(id: "main")
            Shell.shared.quickControls = true
        }
        Menu("Playback Speed", systemImage: "speedometer") {
            Picker("Playback Speed", selection: Binding(get: { daemon.speed }, set: { daemon.setSpeed($0) })) {
                ForEach([0.5, 0.75, 1, 1.25, 1.5, 2], id: \.self) { speed in
                    Text("\(speed.formatted())×").tag(speed)
                }
            }
            .pickerStyle(.inline)
            .labelsHidden()
        }
        Menu("Sleep Timer", systemImage: "moon") {
            if let deadline = timer.deadline {
                Text("Pauses at \(deadline, style: .time)")
                Divider()
            }
            Picker("Sleep Timer", selection: Binding(
                get: { timer.choice }, set: { daemon.setSleepTimer($0) }
            )) {
                Text("Off").tag(nil as SleepAfter?)
                ForEach([5, 15, 30, 45, 60], id: \.self) { minutes in
                    Text("\(minutes) minutes").tag(SleepAfter.minutes(minutes))
                }
                Text("End of Song").tag(SleepAfter.endOfTrack)
            }
            .pickerStyle(.inline)
            .labelsHidden()
        }
    }
}
