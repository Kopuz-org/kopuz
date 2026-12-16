import KopuzProto
import SwiftUI
import UserNotifications

struct NoticeHistory {
    var history: [Notice] = []
    var visible: [Notice] = []
    var unseen = 0

    mutating func reconnected() {
        unseen -= history.prefix(unseen).filter(\.daemonGone).count
        history.removeAll(where: \.daemonGone)
        visible.removeAll(where: \.daemonGone)
    }

    mutating func record(_ notice: Notice, show: Bool) {
        var entry = notice
        entry.undo = nil
        if let index = history.firstIndex(where: { $0.text == entry.text }) {
            if index < unseen { unseen -= 1 }
            entry.repeats += history.remove(at: index).repeats
        }
        history.insert(entry, at: 0)
        if history.count > 100 { history.removeLast() }
        unseen = min(unseen + 1, history.count)

        visible.removeAll { $0.text == notice.text || ($0.song && notice.song) }
        if show { visible.append(notice) }
    }
}

extension Notice {
    var symbol: String {
        if song { return "music.note" }
        switch level {
        case .error: return "exclamationmark.octagon.fill"
        case .warning: return "exclamationmark.triangle.fill"
        default: return "info.circle.fill"
        }
    }

    var timeout: Duration? {
        if undo != nil { return .seconds(6) }
        return level == .error ? nil : .seconds(4)
    }

    func wanted(in defaults: UserDefaults) -> Bool {
        if level == .error && defaults.bool(forKey: "notifications.hideErrors") { return false }
        if let job, defaults.bool(forKey: "notifications.hideJob.\(job.rawValue)") { return false }
        return true
    }
}

enum TrackNotification: String { case off, app, desktop }

extension Daemon {
    func announce(_ track: Track) {
        let choice = TrackNotification(rawValue: UserDefaults.standard.string(forKey: "notifications.track") ?? "") ?? .off
        guard choice != .off else { return }
        let notice = Notice(level: .info, text: [track.title, track.artist].filter { !$0.isEmpty }.joined(separator: "\n"), song: true)
        guard choice == .desktop, Bundle.main.bundleIdentifier != nil else {
            raise(notice)
            return
        }
        Task {
            let content = UNMutableNotificationContent()
            content.title = track.title
            content.body = track.artist
            do {
                try await UNUserNotificationCenter.current().add(.init(identifier: "now-playing", content: content, trigger: nil))
            } catch { raise(notice) }
        }
    }
}

struct NotificationSettings: View {
    @WindowSetting("notifications.hideErrors") private var hideErrors = false
    @WindowSetting("notifications.track") private var track = TrackNotification.off

    var body: some View {
        Section(fluent("notifications")) {
            Toggle(fluent("mac_show_errors"), isOn: Binding(get: { !hideErrors }, set: { hideErrors = !$0 }))
            .settingTarget("notifications")
            Picker(fluent("mac_song_changes"), selection: $track) {
                Text(fluent("crossfade_off")).tag(TrackNotification.off)
                Text(fluent("plugin_native")).tag(TrackNotification.app)
                Text(fluent("mac_desktop")).tag(TrackNotification.desktop)
            }
            .onChange(of: track) { _, choice in
                guard choice == .desktop else { return }
                Task {
                    guard Bundle.main.bundleIdentifier != nil,
                          (try? await UNUserNotificationCenter.current().requestAuthorization(options: .alert)) == true else {
                        if track == .desktop {
                            track = .app
                            Daemon.shared.raise(.init(level: .warning, text: fluent("mac_desktop_notifications_are_unavailable_song_changes")))
                        }
                        return
                    }
                }
            }
            DisclosureGroup(fluent("mac_job_notifications")) {
                ForEach(Kopuz_V1_JobKind.allCases.filter { !$0.title.isEmpty }, id: \.self) { kind in
                    JobNotification(kind: kind)
                }
            }
            InterfaceReset(.notifications)
        }
    }
}

private struct JobNotification: View {
    let kind: Kopuz_V1_JobKind
    @WindowSetting private var hidden: Bool

    init(kind: Kopuz_V1_JobKind) {
        self.kind = kind
        _hidden = WindowSetting(wrappedValue: false, "notifications.hideJob.\(kind.rawValue)")
    }

    var body: some View {
        Toggle(kind.title, isOn: Binding(get: { !hidden }, set: { hidden = !$0 }))
    }
}

struct NotificationBell: View {
    @State private var open = false
    private var daemon: Daemon { .shared }

    var body: some View {
        let unseen = daemon.notices.unseen
        Button(fluent("notifications"), systemImage: "bell") { open.toggle() }
            .badge(activityBadge(unseen))
            .accessibilityValue(Text(fluent("mac_arg1_unread", ["v1": "\(unseen)"])))
            .help(fluent("notifications"))
            .popover(isPresented: $open) {
                ToolbarPopover(title: fluent("notifications")) {
                    if !daemon.notices.history.isEmpty {
                        Button(fluent("clear")) { daemon.clearNotices() }
                    }
                } rows: {
                    if daemon.notices.history.isEmpty {
                        PopoverEmpty(title: fluent("mac_no_notifications"), symbol: "bell")
                    } else {
                        ForEach(daemon.notices.history) { notice in
                            HStack(alignment: .firstTextBaseline, spacing: 10) {
                                Image(systemName: notice.symbol).accessibilityHidden(true)
                                Text(notice.text).textSelection(.enabled)
                                Spacer(minLength: 0)
                                if notice.repeats > 1 {
                                    Text("×\(notice.repeats)").foregroundStyle(.secondary)
                                }
                            }
                        }
                    }
                }
                .onChange(of: unseen, initial: true) { _, _ in
                    if unseen > 0 { daemon.markSeen() }
                }
            }
    }
}
