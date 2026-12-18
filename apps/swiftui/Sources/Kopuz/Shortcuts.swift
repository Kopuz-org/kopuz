import AppKit
import SwiftUI

/// A key with its modifiers, as the menus bind it, Settings shows it and defaults store it.
struct KeyCombo: Hashable {
    /// One character, or the name of a key that has no character: `left`, `space`, `return`.
    var key: String
    var command = false
    var shift = false
    var option = false
    var control = false

    static let spaceLabel = "Space"

    /// Keep the keycap spelling in shortcuts and let VoiceOver pronounce it in the chosen language.
    static func spokenLabel(_ label: String) -> String {
        guard label.hasSuffix(spaceLabel) else { return label }
        return String(label.dropLast(spaceLabel.count)) + fluent("mac_space")
    }

    private static let named: [String: (KeyEquivalent, String)] = [
        "left": (.leftArrow, "\u{2190}"),
        "right": (.rightArrow, "\u{2192}"),
        "up": (.upArrow, "\u{2191}"),
        "down": (.downArrow, "\u{2193}"),
        "space": (.space, spaceLabel),
        "return": (.return, "\u{21A9}"),
        "tab": (.tab, "\u{21E5}"),
        "delete": (.delete, "\u{232B}"),
        "plus": ("+", "+"),
    ]

    /// Key codes of the keys stored by name.
    private static let codes: [UInt16: String] = [
        123: "left", 124: "right", 125: "down", 126: "up", 49: "space", 36: "return", 48: "tab", 51: "delete",
    ]

    var shortcut: KeyboardShortcut {
        var modifiers: EventModifiers = []
        if command { modifiers.insert(.command) }
        if shift { modifiers.insert(.shift) }
        if option { modifiers.insert(.option) }
        if control { modifiers.insert(.control) }
        let equivalent = Self.named[key]?.0 ?? KeyEquivalent(key.first ?? " ")
        return KeyboardShortcut(equivalent, modifiers: modifiers)
    }

    /// The combination the way a menu prints it.
    var label: String {
        (control ? "\u{2303}" : "") + (option ? "\u{2325}" : "") + (shift ? "\u{21E7}" : "") + (command ? "\u{2318}" : "")
            + (Self.named[key]?.1 ?? key.uppercased())
    }

    var reserved: Bool {
        guard command || control || option else { return true }
        return switch stored {
        case "command+q", "command+w", "command+m", "command+h", "command+,",
             "command+a", "command+x", "command+c", "command+v", "command+z",
             "command+f", "command+g", "command+p", "command+tab", "command+space",
             "command+`", "command+.", "command+?", "command+/", "command+delete",
             "shift+command+z", "shift+command+w", "shift+command+g", "shift+command+q",
             "shift+command+/", "shift+command+3", "shift+command+4", "shift+command+5",
             "option+command+h", "option+command+m", "option+command+w", "option+command+space",
             "control+command+f", "control+command+s", "control+command+space", "control+command+q",
             "control+m", "control+tab", "control+shift+tab", "option+up", "option+down":
            true
        default: false
        }
    }

    var stored: String {
        ([control ? "control" : nil, option ? "option" : nil, shift ? "shift" : nil, command ? "command" : nil]
            .compactMap(\.self) + [key]).joined(separator: "+")
    }

    init(_ key: String, command: Bool = true, shift: Bool = false, option: Bool = false, control: Bool = false) {
        self.key = key
        self.command = command
        self.shift = shift
        self.option = option
        self.control = control
    }

    init?(stored: String) {
        let parts = stored.split(separator: "+").map(String.init)
        guard let key = parts.last, !key.isEmpty else { return nil }
        self.init(
            key,
            command: parts.dropLast().contains("command"),
            shift: parts.dropLast().contains("shift"),
            option: parts.dropLast().contains("option"),
            control: parts.dropLast().contains("control")
        )
    }

    /// The combination a key press makes, or nil for one a menu could not carry.
    init?(event: NSEvent) {
        let flags = event.modifierFlags.intersection(.deviceIndependentFlagsMask)
        let key: String
        if let name = Self.codes[event.keyCode] {
            key = name
        } else if let character = event.charactersIgnoringModifiers?.lowercased().first, !character.isWhitespace,
                  character.unicodeScalars.allSatisfy({ $0.value >= 0x21 && $0.value < 0xF700 }) {
            key = character == "+" ? "plus" : String(character)
        } else {
            return nil
        }
        self.init(
            key,
            command: flags.contains(.command),
            shift: flags.contains(.shift),
            option: flags.contains(.option),
            control: flags.contains(.control)
        )
    }
}

/// Every verb that has a key. The menus, the palette and Settings all read this list.
enum Command: String, CaseIterable, Identifiable {
    case next, previous, seekForward, seekBack, shuffle, loop, mute, volumeUp, volumeDown
    case currentSong, palette, nowPlaying, queue, lyrics, playlistsPanel, newPlaylist
    case home, library, discover, radio, back, forward

    var id: Self { self }

    var title: String {
        switch self {
        case .next: Strings.label("mac_next", "Next")
        case .previous: Strings.label("mac_previous", "Previous")
        case .seekForward: Strings.label("mac_skip_forward_5_seconds", "Skip Forward 5 Seconds")
        case .seekBack: Strings.label("mac_skip_back_5_seconds", "Skip Back 5 Seconds")
        case .shuffle: Strings.label("shuffle", "Shuffle")
        case .loop: fluent("mac_repeat")
        case .mute: Strings.label("toggle_mute", "Mute")
        case .volumeUp: Strings.label("mac_increase_volume", "Increase Volume")
        case .volumeDown: Strings.label("mac_decrease_volume", "Decrease Volume")
        case .currentSong: Strings.label("mac_go_to_current_song", "Go to Current Song")
        case .palette: Strings.label("command_palette", "Command Palette")
        case .nowPlaying: Strings.label("now_playing", "Now Playing")
        case .queue: fluent("mac_show_up_next")
        case .lyrics: fluent("mac_show_lyrics")
        case .playlistsPanel: fluent("toggle_playlists_panel")
        case .newPlaylist: Strings.label("mac_new_playlist", "New Playlist")
        case .back: Strings.label("go_back", "Back")
        case .forward: Strings.label("go_forward", "Forward")
        case .home: Strings.label("mac_go_to_home", "Go to Home")
        case .library: Strings.label("mac_go_to_songs", "Go to Songs")
        case .discover: Strings.label("mac_go_to_discover", "Go to Discover")
        case .radio: Strings.label("mac_go_to_radio", "Go to Radio")
        }
    }

    var standard: KeyCombo? {
        switch self {
        case .next: KeyCombo("right")
        case .previous: KeyCombo("left")
        case .seekForward: KeyCombo("right", option: true)
        case .seekBack: KeyCombo("left", option: true)
        case .shuffle: nil
        case .loop: KeyCombo("r")
        case .mute: KeyCombo("down", option: true)
        case .volumeUp: KeyCombo("up")
        case .volumeDown: KeyCombo("down")
        case .currentSong: KeyCombo("l")
        case .palette: KeyCombo("k")
        case .nowPlaying: KeyCombo("f", shift: true)
        case .queue: KeyCombo("u", option: true)
        case .lyrics: KeyCombo("l", option: true)
        case .playlistsPanel: KeyCombo("p", control: true)
        case .newPlaylist: KeyCombo("n")
        case .back: KeyCombo("[")
        case .forward: KeyCombo("]")
        case .home: KeyCombo("1")
        case .library: KeyCombo("2")
        case .discover: KeyCombo("3")
        case .radio: KeyCombo("4")
        }
    }

    @MainActor
    func run(daemon: Daemon = .shared) {
        let shell = Shell.shared
        switch self {
        case .next: daemon.next()
        case .previous: daemon.previous()
        case .seekForward: daemon.skip(by: 5)
        case .seekBack: daemon.skip(by: -5)
        case .shuffle: daemon.toggleShuffle()
        case .loop: daemon.cycleLoop()
        case .mute: daemon.toggleMute()
        case .volumeUp: daemon.setVolume(min(1, daemon.volume + 0.05))
        case .volumeDown: daemon.setVolume(max(0, daemon.volume - 0.05))
        case .currentSong: if let track = daemon.track { shell.openAlbum(of: track) }
        case .palette: Palette.shared.isOpen.toggle()
        case .nowPlaying: shell.fullPlayer.toggle()
        case .queue: shell.show(.queue)
        case .lyrics: shell.show(.lyrics)
        case .playlistsPanel: SidebarLayout.shared.panel.toggle()
        case .newPlaylist: shell.prompt = .newPlaylist([])
        case .back: shell.goBack()
        case .forward: shell.goForward()
        case .home: shell.select(.home)
        case .library: shell.select(.library)
        case .discover:
            let capabilities = daemon.capabilities
            if capabilities.discover || !capabilities.pages.isEmpty { shell.select(.discover) }
        case .radio: shell.select(.radio)
        }
    }
}

/// The key each command answers to: its standard one unless Settings changed or removed it.
@MainActor
@Observable
final class Shortcuts {
    static let shared = Shortcuts()
    private static let defaultsKey = "shortcuts.custom"

    /// Only the commands that differ from their standard key; an empty string is "no key".
    private var custom: [String: String]
    private let defaults: UserDefaults

    init(defaults: UserDefaults = .standard) {
        self.defaults = defaults
        custom = defaults.dictionary(forKey: Self.defaultsKey) as? [String: String] ?? [:]
    }

    func reload() {
        let saved = defaults.dictionary(forKey: Self.defaultsKey) as? [String: String] ?? [:]
        if custom != saved { custom = saved }
    }

    static func neighbor(of command: Command, down: Bool, in rows: [Command]) -> Command? {
        guard let index = rows.firstIndex(of: command) else { return nil }
        let target = index + (down ? 1 : -1)
        return rows.indices.contains(target) ? rows[target] : nil
    }

    func combo(_ command: Command) -> KeyCombo? {
        guard let stored = custom[command.rawValue] else { return command.standard }
        guard let combo = KeyCombo(stored: stored) else { return nil }
        return combo.reserved ? nil : combo
    }

    func shortcut(_ command: Command) -> KeyboardShortcut? { combo(command)?.shortcut }

    func label(_ command: Command) -> String? { combo(command)?.label }

    func isCustom(_ command: Command) -> Bool { custom[command.rawValue] != nil }

    /// Return the owner without changing either binding until the user confirms.
    @discardableResult
    func set(_ command: Command, to combo: KeyCombo?, reassign: Bool = false) -> Command? {
        guard combo?.reserved != true else { return nil }
        if let combo, let owner = Command.allCases.first(where: { $0 != command && self.combo($0) == combo }) {
            guard reassign else { return owner }
            store(owner, nil)
        }
        store(command, combo)
        defaults.set(custom, forKey: Self.defaultsKey)
        return nil
    }

    func resetAll() {
        custom = [:]
        defaults.removeObject(forKey: Self.defaultsKey)
    }

    private func store(_ command: Command, _ combo: KeyCombo?) {
        custom[command.rawValue] = combo == command.standard ? nil : (combo?.stored ?? "")
    }
}

extension View {
    /// Bind a menu item to whatever key its command has right now.
    @MainActor
    func keyboardShortcut(_ command: Command) -> some View {
        keyboardShortcut(Shortcuts.shared.shortcut(command))
    }
}

extension Command {
    enum Group: String, CaseIterable, Identifiable {
        case playback = "Playback", queue = "Queue", library = "Library", navigation = "Navigation", view = "View", app = "App"

        var displayName: String {
            switch self {
            case .playback: fluent("settings_group_playback")
            case .queue: fluent("shortcuts_queue")
            case .library: fluent("library")
            case .navigation: fluent("interface_nav")
            case .view: fluent("view")
            case .app: fluent("shortcuts_app")
            }
        }
        var id: Self { self }

        var commands: [Command] { Command.allCases.filter { $0.group == self } }

        var fixed: [(String, String)] {
            switch self {
            case .playback: [(fluent("mac_play_or_pause"), KeyCombo.spaceLabel)]
            case .queue: [(fluent("mac_move_song"), "⌥↑ / ⌥↓"), (fluent("mac_remove_song"), "⌫")]
            case .library: [(fluent("mac_filter"), "/"), (Strings.label("select_all", "Select All"), "⌘A")]
            case .navigation: [(fluent("mac_next_library_view"), "⌃⇥")]
            case .view: [(Strings.label("mini_player", "Mini Player"), "⌃M")]
            case .app: [(fluent("keyboard_shortcuts"), "?"), (fluent("settings"), "⌘,")]
            }
        }
    }

    var group: Group {
        switch self {
        case .next, .previous, .seekForward, .seekBack, .mute, .volumeUp, .volumeDown: .playback
        case .shuffle, .loop, .queue: .queue
        case .newPlaylist, .currentSong: .library
        case .back, .forward, .home, .library, .discover, .radio: .navigation
        case .nowPlaying, .lyrics, .playlistsPanel: .view
        case .palette: .app
        }
    }

    @MainActor var tooltip: String {
        let title = self == .shuffle ? fluent(Daemon.shared.shuffle ? "shuffle_on" : "shuffle_off") : self.title
        guard let label = Shortcuts.shared.label(self) else { return title }
        return "\(title) (\(label))"
    }
}

struct ShortcutsSheet: View {
    @Environment(\.dismiss) private var dismiss
    @Environment(\.openSettings) private var openSettings

    var body: some View {
        VStack(spacing: 18) {
            HStack {
                Text(fluent("keyboard_shortcuts")).font(.title2.bold())
                Spacer()
                Button(fluent("mac_edit_shortcuts") + "…") {
                    dismiss()
                    UserDefaults.standard.set("shortcuts", forKey: "settings.tab")
                    openSettings()
                }
                Button(fluent("done_editing")) { dismiss() }.keyboardShortcut(.defaultAction)
            }
            ScrollView {
                HStack(alignment: .top, spacing: 30) {
                    column([.playback, .queue, .library])
                    column([.navigation, .view, .app])
                }
            }
        }
        .padding(22)
        .frame(width: 720, height: 550)
        .onExitCommand { dismiss() }
    }

    private func column(_ groups: [Command.Group]) -> some View {
        VStack(alignment: .leading, spacing: 7) {
            ForEach(groups) { group in
                Text(group.displayName).font(.headline).padding(.top, 6)
                Divider()
                ForEach(group.fixed, id: \.0) { name, key in
                    row(name, key)
                }
                ForEach(group.commands) { command in
                    if let key = Shortcuts.shared.label(command) { row(command.title, key) }
                }
            }
        }
    }

    private func row(_ title: String, _ key: String) -> some View {
        HStack {
            Text(title)
            Spacer()
            Text(key).font(.system(.body, design: .rounded).weight(.medium))
                .accessibilityLabel(KeyCombo.spokenLabel(key))
                .padding(.horizontal, 7).padding(.vertical, 2)
                .background(.quaternary, in: .rect(cornerRadius: 5))
        }.accessibilityElement(children: .combine)
    }
}

struct ShortcutsSettings: View {
    private var shortcuts: Shortcuts { .shared }
    @State private var filter = ""
    @State private var recording: Command?
    @FocusState private var focused: Command?

    var body: some View {
        let shown = Command.Group.allCases.flatMap(\.commands).filter {
            filter.isEmpty || $0.title.localizedStandardContains(filter)
                || $0.group.displayName.localizedStandardContains(filter)
                || shortcuts.label($0)?.localizedStandardContains(filter) == true
        }
        SettingsForm {
            TextField(fluent("mac_filter_shortcuts"), text: $filter)
            if shown.isEmpty { ContentUnavailableView.search(text: filter) }
            ForEach(Command.Group.allCases) { group in
                let rows = shown.filter { $0.group == group }
                if !rows.isEmpty {
                    Section(group.displayName) {
                        ForEach(rows) { command in
                            LabeledContent(command.title) {
                                ShortcutRecorder(command: command, focused: $focused, recording: $recording)
                            }.settingTarget("shortcut.\(command.rawValue)")
                        }
                    }
                }
            }
            Section {
                HStack {
                    Text(fluent("mac_click_a_shortcut_then_press_the"))
                        .foregroundStyle(.secondary)
                    Spacer()
                    InterfaceReset(.shortcuts)
                }
            }
        }
        .onKeyPress(keys: [.upArrow, .downArrow]) { key in
            guard recording == nil, let focused else { return .ignored }
            if let next = Shortcuts.neighbor(of: focused, down: key.key == .downArrow, in: shown) {
                self.focused = next
            }
            return .handled
        }
    }
}

/// One command's key as a button: click, then press the keys it should have.
private struct ShortcutRecorder: View {
    private var shortcuts: Shortcuts { .shared }
    let command: Command
    var focused: FocusState<Command?>.Binding
    @Binding var recording: Command?
    @State private var monitor: Any?
    @State private var reserved: KeyCombo?
    @State private var conflict: (owner: Command, combo: KeyCombo)?

    var body: some View {
        HStack(spacing: 6) {
            if let reserved {
                Text(fluent("mac_reserved_shortcut", ["v1": reserved.label]))
                    .foregroundStyle(.red)
                    .fixedSize(horizontal: false, vertical: true)
            } else if let conflict {
                Text(fluent("mac_arg1_is_assigned_to_arg2", ["v1": "\(conflict.combo.label)", "v2": conflict.owner.title]))
                    .foregroundStyle(.red)
                Button(fluent("mac_reassign")) {
                    shortcuts.set(command, to: conflict.combo, reassign: true)
                    self.conflict = nil
                }
                Button(fluent("cancel")) { self.conflict = nil }
            } else if shortcuts.isCustom(command), monitor == nil {
                Circle().fill(.tint).frame(width: 5, height: 5).accessibilityLabel(fluent("mac_customized"))
                Button(fluent("theme_reset"), systemImage: "arrow.uturn.backward") { assign(command.standard) }
                    .labelStyle(.iconOnly)
                    .buttonStyle(.borderless)
                    .help(fluent("mac_restore_the_standard_shortcut"))
            }
            Button {
                if monitor == nil { record() } else { stop() }
            } label: {
                let label = monitor != nil ? fluent("mac_press_keys") + "…" : shortcuts.label(command) ?? fluent("mac_none")
                Text(label)
                    .accessibilityLabel(KeyCombo.spokenLabel(label))
                    .monospacedDigit()
                    .frame(minWidth: 84)
            }
            .focused(focused, equals: command)
            .foregroundStyle(monitor != nil ? AnyShapeStyle(.tint) : AnyShapeStyle(.primary))
            if monitor != nil {
                Button(fluent("clear")) { assign(nil); stop() }
            }
        }
        .onChange(of: recording) { if recording != command, monitor != nil { stop() } }
        .onDisappear { stop() }
        .onReceive(NotificationCenter.default.publisher(for: NSWindow.didResignKeyNotification)) { _ in stop() }
    }

    private func assign(_ combo: KeyCombo?) {
        conflict = nil
        reserved = combo?.reserved == true ? combo : nil
        guard reserved == nil else { return }
        if let owner = shortcuts.set(command, to: combo), let combo {
            conflict = (owner, combo)
        }
    }

    private func record() {
        conflict = nil
        reserved = nil
        recording = command
        monitor = NSEvent.addLocalMonitorForEvents(matching: .keyDown) { event in
            let flags = event.modifierFlags.intersection(.deviceIndependentFlagsMask)
            let chord = !flags.intersection([.command, .control, .option]).isEmpty
            if event.keyCode == 53 {
                stop()
            } else if event.keyCode == 51, !chord {
                assign(nil)
                stop()
            } else if chord, let combo = KeyCombo(event: event) {
                // A bare key would be taken from every text field, so one is never recorded.
                assign(combo)
                stop()
            } else {
                NSSound.beep()
            }
            return nil
        }
    }

    private func stop() {
        if let monitor { NSEvent.removeMonitor(monitor) }
        monitor = nil
        if recording == command { recording = nil }
    }
}
