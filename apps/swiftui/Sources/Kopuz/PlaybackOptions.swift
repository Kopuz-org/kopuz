import SwiftUI

enum SleepAfter: Hashable {
    case minutes(Int)
    case endOfTrack
}

@MainActor
@Observable
final class SleepTimer {
    private(set) var choice: SleepAfter?
    private(set) var deadline: Date?
    private var track: String?
    private var timer: Task<Void, Never>?
    private let pause: () -> Void

    init(pause: @escaping () -> Void) { self.pause = pause }

    func set(_ choice: SleepAfter?, track: String?) {
        timer?.cancel()
        timer = nil
        deadline = nil
        self.choice = choice
        self.track = track
        guard case .minutes(let minutes) = choice else { return }
        let seconds = minutes * 60
        deadline = Date.now.addingTimeInterval(Double(seconds))
        timer = Task { [weak self] in
            do { try await Task.sleep(for: .seconds(seconds)) } catch { return }
            self?.fire()
        }
    }

    func update(track: String?) {
        guard choice == .endOfTrack else { return }
        if self.track == nil { self.track = track }
        else if self.track != track { fire() }
    }

    private func fire() {
        set(nil, track: nil)
        pause()
    }
}

struct PlaybackOptions: View {
    private var daemon: Daemon { .shared }

    var body: some View {
        let timer = daemon.sleepTimer
        if daemon.capabilities.musicVideos, let cut = daemon.track?.cut {
            Button(cut == .song ? "Switch to Video" : "Switch to Song") {
                daemon.setVersion(cut == .song ? .video : .song)
                if cut == .song { Shell.shared.fullPlayer = true }
            }
            .disabled(daemon.loading)
        }
        Button("Integration Controls…", systemImage: "switch.2") { Shell.shared.quickControls = true }
        Menu("Playback Speed", systemImage: "speedometer") {
            Picker("Playback Speed", selection: Binding(get: { daemon.speed }, set: daemon.setSpeed)) {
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
                get: { timer.choice }, set: { timer.set($0, track: daemon.track?.key) }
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
