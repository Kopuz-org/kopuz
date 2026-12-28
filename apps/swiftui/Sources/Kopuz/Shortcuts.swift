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

    private static let named: [String: (KeyEquivalent, String)] = [
        "left": (.leftArrow, "\u{2190}"),
        "right": (.rightArrow, "\u{2192}"),
        "up": (.upArrow, "\u{2191}"),
        "down": (.downArrow, "\u{2193}"),
        "space": (.space, "Space"),
        "return": (.return, "\u{21A9}"),
        "tab": (.tab, "\u{21E5}"),
        "delete": (.delete, "\u{232B}"),
        "plus": ("+", "+"),
    ]

    /// Key codes of the keys stored by name.
    private static let codes: [UInt16: String] = [
        123: "left", 124: "right", 125: "down", 126: "up", 49: "space", 36: "return", 48: "tab", 51: "delete",
    ]

    /// Keys reserved by macOS or standard SwiftUI scenes (quit, close, search, full screen, sidebar/inspector, text editing).
    var isReserved: Bool {
        guard command else { return false }
        if control {
            return !option && !shift && ["f", "q", "s", "space"].contains(key)
        }
        if option {
            return !shift && ["h", "m", "w", "f", "s", "i"].contains(key)
        }
        if shift {
            return ["z", "/", "?"].contains(key)
        }
        return ["q", "w", "m", "h", ",", "x", "c", "v", "a", "z", "f", "?", "tab", "`"].contains(key)
    }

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
    case currentSong, palette, nowPlaying, queue, lyrics, newPlaylist
    case home, library, discover, radio, back, forward

    var id: Self { self }

    var title: String {
        switch self {
        case .next: String(localized: "Next")
        case .previous: String(localized: "Previous")
        case .seekForward: String(localized: "Skip Forward 5 Seconds")
        case .seekBack: String(localized: "Skip Back 5 Seconds")
        case .shuffle: String(localized: "Shuffle")
        case .loop: String(localized: "Repeat")
        case .mute: String(localized: "Mute")
        case .volumeUp: String(localized: "Increase Volume")
        case .volumeDown: String(localized: "Decrease Volume")
        case .currentSong: String(localized: "Go to Current Song")
        case .palette: String(localized: "Command Palette")
        case .nowPlaying: String(localized: "Now Playing")
        case .queue: String(localized: "Show Up Next")
        case .lyrics: String(localized: "Show Lyrics")
        case .newPlaylist: String(localized: "New Playlist")
        case .back: String(localized: "Back")
        case .forward: String(localized: "Forward")
        case .home: String(localized: "Go to Home")
        case .library: String(localized: "Go to Library")
        case .discover: String(localized: "Go to Discover")
        case .radio: String(localized: "Go to Radio")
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
    func run() {
        let daemon = Daemon.shared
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
        case .currentSong:
            if let track = daemon.track, !track.albumID.isEmpty { shell.openAlbum(of: track) }
        case .palette: Palette.shared.isOpen.toggle()
        case .nowPlaying: shell.fullPlayer.toggle()
        case .queue: shell.show(.queue)
        case .lyrics: shell.show(.lyrics)
        case .newPlaylist: shell.prompt = .newPlaylist([])
        case .back:
            if !shell.path.isEmpty {
                shell.fullPlayer = false
                shell.path.removeLast()
            }
        case .forward:
            if shell.canGoForward {
                shell.fullPlayer = false
                shell.goForward()
            }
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
    private var custom: [String: String] = UserDefaults.standard.dictionary(forKey: defaultsKey) as? [String: String] ?? [:]
    /// Which command is actively recording in Settings, so app-wide key monitors never intercept it.
    @ObservationIgnored var recordingCommand: Command?
    var isRecording: Bool { recordingCommand != nil }
    var hasCustom: Bool { !custom.isEmpty }

    func combo(_ command: Command) -> KeyCombo? {
        guard let stored = custom[command.rawValue] else { return command.standard }
        return KeyCombo(stored: stored)
    }

    func shortcut(_ command: Command) -> KeyboardShortcut? { combo(command)?.shortcut }

    func label(_ command: Command) -> String? { combo(command)?.label }

    func isCustom(_ command: Command) -> Bool { custom[command.rawValue] != nil }

    /// Give `command` this key, returning whichever command previously held it.
    @discardableResult
    func set(_ command: Command, to combo: KeyCombo?) -> Command? {
        var displaced: Command?
        if let combo {
            for other in Command.allCases where other != command && self.combo(other) == combo {
                displaced = other
                store(other, nil)
            }
        }
        store(command, combo)
        UserDefaults.standard.set(custom, forKey: Self.defaultsKey)
        return displaced
    }

    @discardableResult
    func reset(_ command: Command) -> Command? {
        guard isCustom(command) else { return nil }
        return set(command, to: command.standard)
    }

    func resetAll() {
        custom = [:]
        UserDefaults.standard.removeObject(forKey: Self.defaultsKey)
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

struct ShortcutsSettings: View {
    private var shortcuts: Shortcuts { .shared }
    @State private var recording: Command?
    @State private var feedback: String?

    var body: some View {
        SettingsForm {
            Section {
                ForEach(Command.allCases) { command in
                    LabeledContent {
                        ShortcutRecorder(command: command, recording: $recording, feedback: $feedback)
                    } label: {
                        Text(command.title)
                    }
                }
            } footer: {
                VStack(alignment: .leading, spacing: 6) {
                    if let feedback {
                        Text(feedback)
                            .font(.callout)
                            .foregroundStyle(.orange)
                    }
                    HStack {
                        Text("Click a shortcut, then press a key combination with Command. Delete clears it and Escape cancels.")
                            .foregroundStyle(.secondary)
                        Spacer()
                        Button("Restore Defaults") {
                            recording = nil
                            feedback = nil
                            shortcuts.resetAll()
                        }
                        .disabled(!shortcuts.hasCustom)
                    }
                }
            }
        }
        .onDisappear { recording = nil }
    }
}

/// One command's key as a button: click, then press the keys it should have.
/// Scoped strictly to the Settings window and cancels automatically on resign-key.
private struct ShortcutRecorder: View {
    private var shortcuts: Shortcuts { .shared }
    let command: Command
    @Binding var recording: Command?
    @Binding var feedback: String?
    @State private var keyMonitor: Any?
    @State private var recordingWindow: NSWindow?

    private var active: Bool { recording == command }

    var body: some View {
        HStack(spacing: 6) {
            if shortcuts.isCustom(command), !active {
                Button("Reset", systemImage: "arrow.uturn.backward") {
                    let displaced = shortcuts.reset(command)
                    if let displaced, let label = shortcuts.label(command) {
                        feedback = String(localized: "\(label) was moved from \u{201C}\(displaced.title)\u{201D}.")
                    } else {
                        feedback = nil
                    }
                }
                .labelStyle(.iconOnly)
                .buttonStyle(.borderless)
                .help("Restore the Standard Shortcut")
            }
            let assigned = shortcuts.label(command)
            Button {
                feedback = nil
                recording = active ? nil : command
            } label: {
                Text(active ? String(localized: "Press Keys…") : assigned ?? String(localized: "None"))
                    .monospacedDigit()
                    .frame(minWidth: 88)
            }
            .foregroundStyle(
                active ? AnyShapeStyle(.tint) : (assigned == nil ? AnyShapeStyle(.secondary) : AnyShapeStyle(.primary))
            )
            .accessibilityHint(active ? "Press a Command shortcut, Delete to clear, or Escape to cancel" : "Click to record a new shortcut")
        }
        .onChange(of: active) { _, isActive in
            if isActive { record() } else { stop() }
        }
        .onReceive(NotificationCenter.default.publisher(for: NSWindow.didResignKeyNotification)) { notification in
            if active, (notification.object as? NSWindow) === recordingWindow {
                recording = nil
            }
        }
        .onReceive(NotificationCenter.default.publisher(for: NSApplication.didResignActiveNotification)) { _ in
            if active { recording = nil }
        }
        .onDisappear(perform: stop)
    }

    private func record() {
        stop()
        let targetWindow = NSApp.keyWindow
        recordingWindow = targetWindow
        shortcuts.recordingCommand = command
        AccessibilityNotification.Announcement("Recording shortcut for \(command.title). Press a Command key combination, Delete to clear, or Escape to cancel.").post()

        keyMonitor = NSEvent.addLocalMonitorForEvents(matching: .keyDown) { event in
            // Never capture keystrokes aimed at another window.
            if let targetWindow, event.window !== targetWindow {
                recording = nil
                return event
            }
            let flags = event.modifierFlags.intersection(.deviceIndependentFlagsMask)
            let hasModifiers = !flags.intersection([.command, .control, .option]).isEmpty
            if event.keyCode == 53 {
                feedback = nil
                recording = nil
            } else if (event.keyCode == 51 || event.keyCode == 117), !hasModifiers {
                shortcuts.set(command, to: nil)
                feedback = nil
                recording = nil
            } else if !flags.contains(.command) {
                // Require Command so bare Option/Control chords never steal macOS diacritics or text editing.
                feedback = String(localized: "Shortcuts must include the Command (\u{2318}) key.")
                NSSound.beep()
            } else if let combo = KeyCombo(event: event) {
                if combo.isReserved {
                    feedback = String(localized: "\(combo.label) is reserved by macOS.")
                    NSSound.beep()
                } else {
                    let displaced = shortcuts.set(command, to: combo)
                    feedback = displaced.map { String(localized: "\(combo.label) was moved from \u{201C}\($0.title)\u{201D}.") }
                    recording = nil
                }
            } else {
                feedback = String(localized: "That key can't be used as a shortcut.")
                NSSound.beep()
            }
            return nil
        }
    }

    private func stop() {
        if let keyMonitor { NSEvent.removeMonitor(keyMonitor) }
        keyMonitor = nil
        recordingWindow = nil
        if shortcuts.recordingCommand == command {
            shortcuts.recordingCommand = nil
        }
    }
}
