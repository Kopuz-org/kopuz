import AppKit
import KopuzProto
import SwiftUI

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
    /// Integration Controls belong in the Controls menu bar and Settings, not per-track menus.
    var showIntegrations = true

    private static let speedPresets: [Double] = [0.5, 0.75, 1, 1.25, 1.5, 2]
    private static let sleepPresets: [Int] = [5, 15, 30, 45, 60]

    var body: some View {
        let timer = daemon.sleepTimer
        if daemon.capabilities.musicVideos, let cut = daemon.track?.cut {
            Button(
                cut == .song ? "Switch to Video" : "Switch to Song",
                systemImage: cut == .song ? "film" : "music.note"
            ) {
                daemon.setVersion(cut == .song ? .video : .song)
                if cut == .song, !inPlayer {
                    revealVideoSurface()
                }
            }
            .disabled(daemon.loading)
        }
        if showIntegrations {
            Button("Integration Controls…", systemImage: "switch.2") {
                openWindow(id: "main")
                Shell.shared.quickControls = true
            }
        }
        Menu("Playback Speed", systemImage: "speedometer") {
            Picker("Playback Speed", selection: Binding(get: { daemon.speed }, set: { daemon.setSpeed($0) })) {
                ForEach(speedChoices, id: \.self) { speed in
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
                ForEach(sleepMinutesChoices(for: timer.choice), id: \.self) { minutes in
                    Text("\(minutes) minutes").tag(SleepAfter.minutes(minutes))
                }
                Text("End of Song").tag(SleepAfter.endOfTrack)
            }
            .pickerStyle(.inline)
            .labelsHidden()
        }
    }

    private var speedChoices: [Double] {
        var choices = Self.speedPresets
        if daemon.speed > 0, !choices.contains(where: { abs($0 - daemon.speed) < 0.001 }) {
            choices.append(daemon.speed)
            choices.sort()
        }
        return choices
    }

    private func sleepMinutesChoices(for current: SleepAfter?) -> [Int] {
        var choices = Self.sleepPresets
        if case .minutes(let minutes) = current, minutes > 0, !choices.contains(minutes) {
            choices.append(minutes)
            choices.sort()
        }
        return choices
    }

    private func revealVideoSurface() {
        if let presentation = NSApp.windows.first(where: {
            $0.isVisible && $0.identifier?.rawValue.hasPrefix("presentation") == true
        }) {
            presentation.makeKeyAndOrderFront(nil)
            return
        }
        openWindow(id: "main")
        Shell.shared.fullPlayer = true
    }
}

/// Subtle indicator shown in player chrome only while a non-1× playback speed or sleep timer is
/// active, so modes set via menu/shortcut are never silently forgotten.
struct ActivePlaybackBadge: View {
    private var daemon: Daemon { .shared }
    var inPlayer = false
    @State private var hovering = false
    @Environment(\.accessibilityReduceMotion) private var accessibilityReduceMotion

    private var reduceMotion: Bool {
        Preferences.shared.config.reduceAnimations || accessibilityReduceMotion
    }

    private var speedText: String {
        "\(daemon.speed.formatted(.number.precision(.fractionLength(0...2))))×"
    }

    var body: some View {
        let customSpeed = abs(daemon.speed - 1) > 0.001
        let sleepActive = daemon.sleepTimer.choice != nil
        if customSpeed || sleepActive {
            Menu {
                PlaybackOptions(inPlayer: inPlayer, showIntegrations: false)
            } label: {
                badgeLabel(customSpeed: customSpeed, sleepActive: sleepActive)
            }
            .menuStyle(.button)
            .buttonStyle(.plain)
            .menuIndicator(.hidden)
            .fixedSize()
            .onHover { hovering = $0 }
            .animation(reduceMotion ? nil : .snappy(duration: 0.15), value: hovering)
            .help(tooltip(customSpeed: customSpeed, sleepActive: sleepActive))
            .accessibilityLabel(tooltip(customSpeed: customSpeed, sleepActive: sleepActive))
        }
    }

    @ViewBuilder
    private func badgeLabel(customSpeed: Bool, sleepActive: Bool) -> some View {
        let content = HStack(spacing: 4) {
            if customSpeed {
                Text(speedText)
                    .font(.system(size: inPlayer ? 12 : 11, weight: .semibold).monospacedDigit())
            }
            if sleepActive {
                Image(systemName: "moon.fill")
                    .font(.system(size: inPlayer ? 11 : 10, weight: .semibold))
            }
        }
        if inPlayer {
            content
                .foregroundStyle(.primary)
                .padding(.horizontal, 10)
                .frame(height: 30)
                .glassCapsule()
                .overlay {
                    Capsule().fill(Color.primary.opacity(hovering ? 0.12 : 0))
                }
                .contentShape(.capsule)
        } else {
            content
                .foregroundStyle(.tint)
                .padding(.horizontal, 8)
                .frame(height: 24)
                .background(.tint.opacity(hovering ? 0.22 : 0.14), in: .capsule)
                .overlay {
                    Capsule().strokeBorder(.tint.opacity(0.24), lineWidth: 0.5)
                }
                .contentShape(.capsule)
        }
    }

    private func tooltip(customSpeed: Bool, sleepActive: Bool) -> String {
        var parts: [String] = []
        if customSpeed {
            parts.append(String(localized: "Playback Speed: \(speedText)"))
        }
        if sleepActive {
            if let deadline = daemon.sleepTimer.deadline {
                let time = deadline.formatted(date: .omitted, time: .shortened)
                parts.append(String(localized: "Sleep Timer: Pauses at \(time)"))
            } else {
                parts.append(String(localized: "Sleep Timer: End of Song"))
            }
        }
        return parts.joined(separator: " · ")
    }
}
