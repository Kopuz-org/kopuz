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
        enum Kind: String, Codable { case album, artist, playlist, folder }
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
    private var daemon: Daemon { .shared }
    @ObservationIgnored private var writeTask: Task<Void, Never>?

    func isPinned(_ kind: Pin.Kind, _ id: String) -> Bool {
        pins.contains { $0.kind == kind && $0.rawID == id }
    }

    func load() async {
        guard let panel = await readPanel() else { return }
        apply(panel)
    }

    /// Pin it, or unpin it when it is already pinned. The sidebar shows the change at once and
    /// goes back to the stored list when the daemon refuses it; the write's own
    /// FrontendPrefsChanged event then reloads the list, as it does for a pin made elsewhere.
    func toggle(_ pin: Pin) {
        let adding = !isPinned(pin.kind, pin.rawID)
        if adding {
            pins.append(pin)
        } else {
            pins.removeAll { $0.id == pin.id }
        }
        let previous = writeTask
        writeTask = Task {
            await previous?.value
            guard var panel = await readPanel() else {
                pins.removeAll { $0.id == pin.id }
                if !adding { pins.append(pin) }
                return
            }
            var stored = panel["pins"] as? [[String: Any]] ?? []
            stored.removeAll { $0["kind"] as? String == pin.kind.rawValue && $0["id"] as? String == pin.rawID }
            if adding { stored.append(["kind": pin.kind.rawValue, "id": pin.rawID, "name": pin.name]) }
            panel["pins"] = stored
            guard let data = try? JSONSerialization.data(withJSONObject: panel),
                  let json = String(data: data, encoding: .utf8) else {
                await load()
                return
            }
            let saved = await daemon.perform { try await $0.setFrontendPrefs(.with {
                $0.frontend = Self.frontend
                $0.entries = [.with {
                    $0.key = Self.key
                    $0.value = json
                }]
            }) }
            if saved == nil {
                await load()
            }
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
        return (try? JSONSerialization.jsonObject(with: Data(pref.value.utf8))) as? [String: Any]
    }

    /// Read one by one, so a pin of a kind this app does not know hides only itself.
    private static func pins(in panel: [String: Any]) -> [Pin] {
        (panel["pins"] as? [[String: Any]] ?? []).compactMap { pin in
            guard let kind = (pin["kind"] as? String).flatMap(Pin.Kind.init), let id = pin["id"] as? String else { return nil }
            return Pin(kind: kind, id: id, name: pin["name"] as? String ?? id)
        }
    }
}

/// Pin to Sidebar, or Unpin from Sidebar, for one object.
struct PinItem: View {
    let pin: Pins.Pin

    var body: some View {
        let pinned = Pins.shared.isPinned(pin.kind, pin.rawID)
        Button(pinned ? "Unpin from Sidebar" : "Pin to Sidebar", systemImage: pinned ? "pin.slash" : "pin") {
            Pins.shared.toggle(pin)
        }
    }
}

/// The sidebar's pinned items, above the playlists, as the GPUI app shows them.
struct PinnedSection: View {
    private var pins: Pins { .shared }
    private var daemon: Daemon { .shared }
    private var shell: Shell { .shared }
    @AppStorage("sidebar.pinned") private var expanded = true

    var body: some View {
        Group {
            if pins.shown, !pins.pins.isEmpty {
                Section("Pinned", isExpanded: $expanded) {
                    ForEach(pins.pins) { pin in
                        row(pin)
                    }
                }
            }
        }
        .task(id: "\(daemon.connected)-\(daemon.activeSource?.id ?? "")") { await pins.load() }
    }

    @ViewBuilder
    private func row(_ pin: Pins.Pin) -> some View {
        let label = Label {
            Text(pin.name).lineLimit(1)
        } icon: {
            Artwork(ref: artwork(pin), symbol: pin.symbol)
                .cover(18, radius: pin.kind == .artist ? 9 : 4)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .contentShape(.rect)
        .help(pin.name)
        switch pin.kind {
        case .playlist:
            Button { shell.select(.playlist(pin.rawID)) } label: { label }
                .buttonStyle(.plain)
                .contextMenu {
                    if let playlist = daemon.playlists.first(where: { $0.id == pin.rawID }) {
                        PlaylistActions(playlist: playlist)
                    } else {
                        PinItem(pin: pin)
                    }
                }
        case .album:
            Button { shell.open(.album(id: pin.rawID, title: pin.name)) } label: { label }
                .buttonStyle(.plain)
                .contextMenu { AlbumMenu(id: pin.rawID, title: pin.name) }
        case .artist:
            Button { shell.open(.artist(key: pin.rawID, name: pin.name)) } label: { label }
                .buttonStyle(.plain)
                .contextMenu { ArtistMenu(key: pin.rawID, name: pin.name) }
        case .folder:
            Button { shell.open(.playlistFolder(pin.rawID)) } label: { label }
                .buttonStyle(.plain)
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
        Button("Copy Image", systemImage: "doc.on.doc") { Pictures.copy(ref) }
        Button("Save Image…", systemImage: "square.and.arrow.down") { Pictures.save(ref, name: name) }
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
                daemon.raise(Notice(level: .error, text: fluent("image_copy_failed", ["error": String(localized: "No picture")])))
                return
            }
            NSPasteboard.general.clearContents()
            if NSPasteboard.general.writeObjects([image]) {
                daemon.raise(Notice(level: .info, text: fluent("image_copied")))
            } else {
                daemon.raise(Notice(level: .error, text: fluent("image_copy_failed", ["error": String(localized: "The clipboard did not take the image")])))
            }
        }
    }

    static func save(_ ref: Kopuz_V1_ArtworkRef, name: String) {
        Task {
            let daemon = Daemon.shared
            guard let (data, type) = await full(ref) else {
                daemon.raise(Notice(level: .error, text: fluent("image_save_failed", ["error": String(localized: "No picture")])))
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
