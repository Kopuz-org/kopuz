import AppKit
import KopuzProto
import SwiftUI
import UniformTypeIdentifiers

/// Albums, artists, playlists and folders pinned to the sidebar. They live where the GPUI app
/// keeps them, in the daemon's preferences for frontend "gpui" under "panel", so both apps share
/// one list. Every change reads the stored panel again and writes it back with only the pins
/// changed, keeping the GPUI app's other panel settings.
@MainActor @Observable
final class Pins {
    static let shared = Pins()

    struct Pin: Codable, Hashable, Identifiable {
        enum Kind: String, Codable {
            case album, artist, playlist, folder

            var displayName: String {
                switch self {
                case .album: fluent("album")
                case .artist: fluent("artist")
                case .playlist: fluent("pinned_playlist")
                case .folder: fluent("pinned_folder")
                }
            }
        }
        var kind: Kind
        var rawID: String
        var name: String

        enum CodingKeys: String, CodingKey { case kind, rawID = "id", name }

        init(kind: Kind, id: String, name: String) {
            self.kind = kind
            rawID = id
            self.name = name
        }

        var id: String { "\(kind.rawValue)|\(rawID)" }

        /// The page an album, artist or folder pin opens. A playlist pin is a sidebar page itself.
        var route: Route? {
            switch kind {
            case .album: .album(id: rawID, title: name)
            case .artist: .artist(key: rawID, name: name)
            case .folder: .playlistFolder(rawID)
            case .playlist: nil
            }
        }

        /// Whether `route` is this pin's page, whatever title it was opened with.
        func opens(_ route: Route) -> Bool {
            switch (kind, route) {
            case (.album, .album(let id, _)), (.artist, .artist(let id, _)), (.folder, .playlistFolder(let id)): id == rawID
            default: false
            }
        }
        var symbol: String {
            switch kind {
            case .album: "square.stack"
            case .artist: "music.microphone"
            case .playlist: "music.note.list"
            case .folder: "folder"
            }
        }
    }

    nonisolated static let frontend = "gpui"
    nonisolated static let key = "panel"

    private(set) var pins: [Pin] = []
    /// The GPUI app's "show pinned" switch, honoured here too.
    private(set) var shown = true
    private let daemon: Daemon

    init(daemon: Daemon = .shared) {
        self.daemon = daemon
    }

    /// The write queued by the last change, for callers that need it to have landed.
    var saved: Task<Void, Never>? { saving }

    func isPinned(_ kind: Pin.Kind, _ id: String) -> Bool {
        pins.contains { $0.kind == kind && $0.rawID == id }
    }

    func load() async {
        guard let panel = await readPanel() else { return }
        apply(panel)
    }

    func toggle(_ pin: Pin) {
        let remove = isPinned(pin.kind, pin.rawID)
        changePins { list in
            if remove { list.removeAll { $0.id == pin.id } }
            else if !list.contains(where: { $0.id == pin.id }) { list.append(pin) }
        }
    }

    /// Option-Up or Option-Down: one place up or down.
    static func movement(_ event: NSEvent) -> Int? {
        guard event.modifierFlags.intersection([.command, .option, .control, .shift]) == .option else { return nil }
        switch event.keyCode {
        case 126: return -1
        case 125: return 1
        default: return nil
        }
    }

    static func reordered(_ ids: [String], moving id: String, by delta: Int) -> [String]? {
        guard let index = ids.firstIndex(of: id), ids.indices.contains(index + delta) else { return nil }
        var result = ids
        result.swapAt(index, index + delta)
        return result
    }

    func move(_ pin: Pin, by delta: Int) {
        changePins { list in
            guard let index = list.firstIndex(where: { $0.id == pin.id }), list.indices.contains(index + delta) else { return }
            list.swapAt(index, index + delta)
        }
    }

    func reorder(from: Int, to: Int) {
        guard pins.indices.contains(from), pins.indices.contains(to) else { return }
        let source = pins[from].id
        let target = pins[to].id
        changePins { list in
            guard let a = list.firstIndex(where: { $0.id == source }),
                  let b = list.firstIndex(where: { $0.id == target }) else { return }
            let moved = list.remove(at: a)
            list.insert(moved, at: b)
        }
    }

    func clearPins() {
        changePins { $0.removeAll() }
    }

    func setShown(_ value: Bool) {
        save { $0["show_pins"] = value }
    }

    private func changePins(_ change: @escaping (inout [Pin]) -> Void) {
        save { panel in
            var stored = Self.pins(in: panel)
            change(&stored)
            panel["pins"] = stored.map { ["kind": $0.kind.rawValue, "id": $0.rawID, "name": $0.name] }
        }
    }

    @ObservationIgnored private var saving: Task<Void, Never>?

    private func save(_ change: @escaping @MainActor (inout [String: Any]) -> Void) {
        let previous = saving
        saving = Task {
            await previous?.value
            guard var panel = await readPanel() else { return }
            change(&panel)
            guard let data = try? JSONSerialization.data(withJSONObject: panel),
                  let json = String(data: data, encoding: .utf8) else { return }
            let saved = await daemon.perform { try await $0.setFrontendPrefs(.with {
                $0.frontend = Self.frontend
                $0.entries = [.with {
                    $0.key = Self.key
                    $0.value = json
                }]
            }) }
            if saved != nil { apply(panel) }
        }
    }

    private func apply(_ panel: [String: Any]) {
        let pins = Self.pins(in: panel)
        if pins != self.pins { self.pins = pins }
        let shown = panel["show_pins"] as? Bool ?? true
        if shown != self.shown { self.shown = shown }
    }

    /// The stored panel object, empty when the GPUI app never wrote one; nil when it cannot be read.
    private func readPanel() async -> [String: Any]? {
        guard let list = await daemon.perform({ try await $0.getFrontendPrefs(.with { $0.frontend = Self.frontend }) }) else { return nil }
        guard let pref = list.prefs.first(where: { $0.key == Self.key }) else { return [:] }
        return (try? JSONSerialization.jsonObject(with: Data(pref.value.utf8))) as? [String: Any] ?? [:]
    }

    private static func pins(in panel: [String: Any]) -> [Pin] {
        guard let raw = panel["pins"],
              let data = try? JSONSerialization.data(withJSONObject: raw) else { return [] }
        return (try? JSONDecoder().decode([Pin].self, from: data)) ?? []
    }
}

/// Pin to Sidebar, or Unpin from Sidebar, for one object.
struct PinItem: View {
    let pin: Pins.Pin

    var body: some View {
        let pinned = Pins.shared.isPinned(pin.kind, pin.rawID)
        Button(pinned ? Strings.label("unpin_from_sidebar", "Unpin from Sidebar") : Strings.label("pin_to_sidebar", "Pin to Sidebar"), systemImage: pinned ? "pin.slash" : "pin") {
            Pins.shared.toggle(pin)
        }
    }
}

/// The sidebar's pinned items, above the playlists, as the GPUI app shows them.
struct PinnedSection: View {
    var rail = false
    private var pins: Pins { .shared }
    private var daemon: Daemon { .shared }
    private var shell: Shell { .shared }

    var body: some View {
        @Bindable var shell = shell
        Group {
            if pins.shown, !pins.pins.isEmpty {
                if rail {
                    rows
                } else {
                    Section(fluent("pinned"), isExpanded: $shell.pinnedExpanded) { rows }
                }
            }
        }
        .task(id: "\(daemon.connected)-\(daemon.activeSource?.id ?? "")") { await pins.load() }
    }

    private var rows: some View {
        ForEach(pins.pins) { pin in
            row(pin)
                .accessibilityAction(named: Strings.label("move_up", "Move Up")) { pins.move(pin, by: -1) }
                .accessibilityAction(named: Strings.label("move_down", "Move Down")) { pins.move(pin, by: 1) }
        }
        .onMove { from, to in
            guard let start = from.first else { return }
            pins.reorder(from: start, to: start < to ? to - 1 : to)
        }
    }

    @ViewBuilder
    private func row(_ pin: Pins.Pin) -> some View {
        let label = Label {
            VStack(alignment: .leading) {
                Text(pin.name).lineLimit(1)
                Text(pin.kind.displayName).font(.caption).foregroundStyle(.secondary)
            }
        } icon: {
            Artwork(ref: artwork(pin), symbol: pin.symbol)
                .cover(18, radius: pin.kind == .artist ? 9 : 4)
        }
        .help(pin.name)
        switch pin.kind {
        case .playlist:
            label
                .tag(SidebarItem.page(.playlist(pin.rawID)))
                .contextMenu {
                    if let playlist = daemon.playlists.first(where: { $0.id == pin.rawID }) {
                        PlaylistActions(playlist: playlist)
                    } else {
                        PinItem(pin: pin)
                    }
                }
        case .album:
            label
                .tag(SidebarItem.pin(pin.id))
                .contextMenu { AlbumMenu(id: pin.rawID, title: pin.name) }
        case .artist:
            label
                .tag(SidebarItem.pin(pin.id))
                .contextMenu { ArtistMenu(key: pin.rawID, name: pin.name) }
        case .folder:
            label
                .tag(SidebarItem.pin(pin.id))
                .contextMenu {
                    if let folder = daemon.folders.first(where: { $0.id == pin.rawID }) {
                        FolderMenu(folder: folder)
                    } else {
                        PinItem(pin: pin)
                    }
                }
        }
    }

    private func artwork(_ pin: Pins.Pin) -> Kopuz_V1_ArtworkRef? {
        switch pin.kind {
        case .album: .with { $0.target.album = pin.rawID }
        case .artist: .with { $0.target.artistKey = pin.rawID }
        case .playlist: daemon.playlists.first { $0.id == pin.rawID }.flatMap { $0.hasArtwork ? $0.artwork : nil }
        case .folder: nil
        }
    }
}

/// Copy Image and Save Image… for a cover, which the GPUI app adds to a menu opened on the
/// picture itself.
struct PictureItems: View {
    let ref: Kopuz_V1_ArtworkRef
    /// The suggested file name without its extension.
    let name: String

    var body: some View {
        Divider()
        Button(Strings.label("copy_image", "Copy Image"), systemImage: "doc.on.doc") { Pictures.copy(ref) }
        Button(fluent("mac_save_image") + "…", systemImage: "square.and.arrow.down") { Pictures.save(ref, name: name) }
    }
}

extension View {
    /// `menu`, ending in the picture items, on a cover; the row or tile around it keeps its own.
    func pictureMenu<Menu: View>(_ ref: Kopuz_V1_ArtworkRef?, name: String, @ViewBuilder menu: () -> Menu) -> some View {
        let items = menu()
        return contextMenu {
            items
            if let ref { PictureItems(ref: ref, name: name) }
        }
    }
}

@MainActor
enum Pictures {
    static func copy(_ ref: Kopuz_V1_ArtworkRef) {
        Task {
            let daemon = Daemon.shared
            guard let (data, _) = await full(ref), let image = NSImage(data: data) else {
                daemon.raise(Notice(level: .error, text: fluent("image_copy_failed", ["error": fluent("mac_no_picture")])))
                return
            }
            NSPasteboard.general.clearContents()
            if NSPasteboard.general.writeObjects([image]) {
                daemon.raise(Notice(level: .info, text: fluent("image_copied")))
            } else {
                daemon.raise(Notice(level: .error, text: fluent("image_copy_failed", ["error": fluent("mac_the_clipboard_did_not_take_the_image")])))
            }
        }
    }

    static func save(_ ref: Kopuz_V1_ArtworkRef, name: String) {
        Task {
            let daemon = Daemon.shared
            guard let (data, type) = await full(ref) else {
                daemon.raise(Notice(level: .error, text: fluent("image_save_failed", ["error": fluent("mac_no_picture")])))
                return
            }
            let ext = UTType(mimeType: type)?.preferredFilenameExtension ?? "jpg"
            let unsafe = CharacterSet(charactersIn: "/\\:*?\"<>|")
            let stem = name.unicodeScalars.map { unsafe.contains($0) ? "_" : String($0) }.joined()
                .trimmingCharacters(in: .whitespaces)
            let panel = NSSavePanel()
            panel.nameFieldStringValue = (stem.isEmpty ? "artwork" : stem) + "." + ext
            panel.directoryURL = FileManager.default.urls(for: .picturesDirectory, in: .userDomainMask).first
            guard panel.runModal() == .OK, let url = panel.url else { return }
            do {
                try data.write(to: url)
                daemon.raise(Notice(level: .info, text: fluent("image_saved")))
            } catch {
                daemon.raise(Notice(level: .error, text: fluent("image_save_failed", ["error": error.localizedDescription])))
            }
        }
    }

    /// The full-size picture and its content type.
    private static func full(_ ref: Kopuz_V1_ArtworkRef) async -> (Data, String)? {
        var request = Kopuz_V1_ArtworkRequest()
        request.hq = true
        switch ref.target.entity {
        case .track(let key): request.track = key
        case .album(let id): request.album = id
        case .playlist(let id): request.playlist = id
        case .catalog(let id): request.catalog = id
        case .station(let id): request.station = id
        case .artistKey(let key): request.artistKey = key
        case .account(let id): request.account = id
        case nil: return nil
        }
        let sent = request
        let answer = await Daemon.shared.perform { api in
            try await api.getArtwork(sent) { response in
                var data = Data()
                var type = ""
                for try await chunk in response.messages {
                    if type.isEmpty { type = chunk.contentType }
                    data.append(chunk.data)
                }
                return (data, type)
            }
        }
        guard let answer, !answer.0.isEmpty else { return nil }
        return answer
    }
}
