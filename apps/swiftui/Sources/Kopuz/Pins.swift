import AppKit
import KopuzProto
import SwiftUI
import UniformTypeIdentifiers

/// Albums, artists, playlists and folders pinned to the sidebar. They live where the GPUI app
/// keeps them, in the daemon's preferences for frontend "gpui" under "panel", so both apps share
/// one list. Every change reads the stored panel again and writes it back with only the pins
/// changed, keeping the GPUI app's other panel settings. A pin shows on the source it was made on;
/// one stored before pins named their source shows on all of them.
@MainActor @Observable
final class Pins {
    static let shared = Pins()

    struct Pin: Codable, Hashable, Identifiable {
        enum Kind: String, Codable { case album, artist, playlist, folder }
        var kind: Kind
        var rawID: String
        var name: String
        var source: String?

        enum CodingKeys: String, CodingKey { case kind, rawID = "id", name, source }

        init(kind: Kind, id: String, name: String, source: String? = nil) {
            self.kind = kind
            rawID = id
            self.name = name
            self.source = source
        }

        var id: String { "\(kind.rawValue)|\(rawID)|\(source ?? "")" }

        func belongs(to active: String?) -> Bool { source == nil || source == active }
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

    /// One pin or unpin on its way to the daemon.
    struct Change {
        let id = UUID()
        let pin: Pin
        let source: String?
        let adding: Bool

        func applied(to pins: [Pin]) -> [Pin] {
            var pins = pins.filter { $0.kind != pin.kind || $0.rawID != pin.rawID || !$0.belongs(to: source) }
            if adding { pins.append(Pin(kind: pin.kind, id: pin.rawID, name: pin.name, source: source)) }
            return pins
        }
    }

    /// The pins as the daemon last had them; `stored` adds the changes still being saved.
    @ObservationIgnored private var confirmed: [Pin] = []
    @ObservationIgnored private var changes: [Change] = []
    @ObservationIgnored private var saves = 0
    private var stored: [Pin] = []
    /// The pins of the active source.
    var pins: [Pin] { stored.filter { $0.belongs(to: daemon.activeSource?.id) } }
    /// The GPUI app's "show pinned" switch, honoured here too.
    private(set) var shown = true
    private var daemon: Daemon { .shared }
    @ObservationIgnored private var writeTask: Task<Void, Never>?

    func isPinned(_ kind: Pin.Kind, _ id: String) -> Bool {
        pins.contains { $0.kind == kind && $0.rawID == id }
    }

    /// Reads again when a save finished meanwhile, as the answer may predate it.
    func load() async {
        var seen: Int
        var panel: [String: Any]
        repeat {
            seen = saves
            guard let answer = await readPanel() else { return }
            panel = answer
        } while seen != saves
        apply(panel)
    }

    /// Pin it, or unpin it when it is already pinned. The sidebar shows the change at once and takes
    /// it back if saving fails.
    func toggle(_ pin: Pin) {
        let change = Change(pin: pin, source: daemon.activeSource?.id, adding: !isPinned(pin.kind, pin.rawID))
        changes.append(change)
        show()
        let previous = writeTask
        writeTask = Task {
            await previous?.value
            let saved = await save(change)
            if saved {
                saves += 1
                confirmed = change.applied(to: confirmed)
            }
            changes.removeAll { $0.id == change.id }
            show()
            if !saved { await load() }
        }
    }

    private func save(_ change: Change) async -> Bool {
        guard var panel = await readPanel() else { return false }
        panel["pins"] = Self.changed(
            panel["pins"] as? [[String: Any]] ?? [], pin: change.pin, source: change.source, adding: change.adding
        )
        guard let data = try? JSONSerialization.data(withJSONObject: panel),
              let json = String(data: data, encoding: .utf8) else { return false }
        return await daemon.perform { try await $0.setFrontendPrefs(.with {
            $0.frontend = Self.frontend
            $0.entries = [.with {
                $0.key = Self.key
                $0.value = json
            }]
        }) } != nil
    }

    private func show() {
        let pins = changes.reduce(confirmed) { $1.applied(to: $0) }
        if pins != stored { stored = pins }
    }

    /// The stored list with `pin` added to or removed from `source`; every other source keeps its own.
    static func changed(_ list: [[String: Any]], pin: Pin, source: String?, adding: Bool) -> [[String: Any]] {
        var list = list.filter {
            let held = $0["source"] as? String
            return $0["kind"] as? String != pin.kind.rawValue || $0["id"] as? String != pin.rawID
                || (held != nil && held != source)
        }
        if adding {
            var entry = ["kind": pin.kind.rawValue, "id": pin.rawID, "name": pin.name]
            entry["source"] = source
            list.append(entry)
        }
        return list
    }

    private func apply(_ panel: [String: Any]) {
        confirmed = Self.pins(in: panel)
        show()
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
            return Pin(kind: kind, id: id, name: pin["name"] as? String ?? id, source: pin["source"] as? String)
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
    @AppStorage("sidebar.pinned") private var expanded = true

    @ViewBuilder
    var body: some View {
        if pins.shown, !pins.pins.isEmpty {
            Section(isExpanded: $expanded) {
                ForEach(pins.pins) { pin in
                    PinnedRow(pin: pin)
                }
            } header: {
                Text(fluent("pinned"))
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .contentShape(.rect)
                    .contextMenu { SidebarItemMenu(item: .pinned) }
            }
        }
    }
}

private struct PinnedRow: View {
    private var daemon: Daemon { .shared }
    private var shell: Shell { .shared }
    @Environment(\.backgroundProminence) private var prominence
    @State private var hovering = false
    let pin: Pins.Pin

    private var isActive: Bool {
        guard !shell.searching else { return false }
        switch pin.kind {
        case .playlist:
            return shell.section == .playlist(pin.rawID) && shell.path.isEmpty
        case .folder:
            return shell.section == .playlistFolder(pin.rawID) && shell.path.isEmpty
        case .album:
            if case .album(let id, _) = shell.path.last { return id == pin.rawID }
            return false
        case .artist:
            if case .artist(let key, _) = shell.path.last { return key == pin.rawID }
            return false
        }
    }

    private var isPlaying: Bool {
        switch pin.kind {
        case .playlist: Playback.shared.isCurrent(.playlist(pin.rawID))
        case .album: Playback.shared.isCurrent(.album(pin.rawID))
        case .artist: Playback.shared.isCurrent(.artist(pin.rawID))
        case .folder: false
        }
    }

    var body: some View {
        let indicatorStyle: AnyShapeStyle = (isActive || prominence == .increased)
            ? AnyShapeStyle(.primary)
            : AnyShapeStyle(.secondary)
        let label = Label {
            HStack(spacing: 6) {
                Text(pin.name)
                    .lineLimit(1)
                    .truncationMode(.tail)
                if isPlaying {
                    Spacer(minLength: 0)
                    Image(systemName: daemon.playing ? "waveform" : "pause.fill")
                        .font(.system(size: 11, weight: .semibold))
                        .foregroundStyle(indicatorStyle)
                        .accessibilityLabel(daemon.playing ? "Playing" : "Paused")
                }
            }
        } icon: {
            if pin.kind == .folder {
                SidebarIcon(symbol: "folder", active: isActive)
            } else {
                Artwork(ref: artwork, symbol: pin.symbol)
                    .cover(18, radius: 4, circle: pin.kind == .artist)
                    .frame(width: 20, height: 18)
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .contentShape(.rect)

        rowButton(label)
            .buttonStyle(.plain)
            .help(pin.name)
            .onHover { hovering = $0 }
            .listRowBackground(
                RoundedRectangle(cornerRadius: 6, style: .continuous)
                    .fill(isActive ? Color.primary.opacity(0.10) : hovering ? Color.primary.opacity(0.05) : .clear)
                    .padding(.horizontal, 10)
            )
    }

    @ViewBuilder
    private func rowButton<RowLabel: View>(_ label: RowLabel) -> some View {
        switch pin.kind {
        case .playlist:
            Button { shell.select(.playlist(pin.rawID)) } label: { label }
                .contextMenu {
                    if let playlist = daemon.playlists.first(where: { $0.id == pin.rawID }) {
                        PlaylistActions(playlist: playlist)
                    } else {
                        PinItem(pin: pin)
                    }
                }
                .dropDestination(for: String.self) { keys, _ in
                    guard daemon.capabilities.playlists != .none,
                          let playlist = daemon.playlists.first(where: { $0.id == pin.rawID }) else { return false }
                    let clean = keys.filter { !$0.isEmpty && !$0.contains("\n") && !$0.contains("\r") }
                    guard !clean.isEmpty else { return false }
                    Task {
                        guard let found = await daemon.perform({ try await $0.getTracksByKeys(.with { $0.keys = clean }) }) else { return }
                        let tracks = (!found.items.isEmpty || daemon.capabilities.scanFolders)
                            ? found.items
                            : clean.filter { $0.contains(":") && !$0.contains(" ") }.map { key in Track.with { $0.key = key } }
                        if !tracks.isEmpty { daemon.add(tracks, to: playlist) }
                    }
                    return true
                }
        case .album:
            Button { shell.openFromLink(.album(id: pin.rawID, title: pin.name)) } label: { label }
                .contextMenu { AlbumMenu(id: pin.rawID, title: pin.name) }
        case .artist:
            Button { shell.openFromLink(.artist(key: pin.rawID, name: pin.name)) } label: { label }
                .contextMenu { ArtistMenu(key: pin.rawID, name: pin.name) }
        case .folder:
            Button { shell.select(.playlistFolder(pin.rawID)) } label: { label }
                .contextMenu {
                    if let folder = daemon.folders.first(where: { $0.id == pin.rawID }) {
                        FolderMenu(folder: folder)
                    } else {
                        PinItem(pin: pin)
                    }
                }
        }
    }

    private var artwork: Kopuz_V1_ArtworkRef? {
        switch pin.kind {
        case .album:
            return .with { $0.target.album = pin.rawID }
        case .artist:
            return .with { $0.target.artistKey = pin.rawID }
        case .playlist:
            guard let playlist = daemon.playlists.first(where: { $0.id == pin.rawID }) else { return nil }
            if playlist.hasArtwork { return playlist.artwork }
            guard let first = playlist.trackKeys.first else { return nil }
            return .with { $0.target = .with { $0.track = first } }
        case .folder:
            return nil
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
    /// `menu`, ending in the picture items, on a cover.
    func pictureMenu<Menu: View>(_ ref: Kopuz_V1_ArtworkRef?, name: String, @ViewBuilder menu: @escaping () -> Menu) -> some View {
        contextMenu {
            menu()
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
            let contentType = UTType(mimeType: type) ?? .jpeg
            let ext = contentType.preferredFilenameExtension ?? "jpg"
            let unsafe = CharacterSet(charactersIn: "/\\:*?\"<>|")
            let stem = name.unicodeScalars.map { unsafe.contains($0) ? "_" : String($0) }.joined()
                .trimmingCharacters(in: .whitespaces)
            let panel = NSSavePanel()
            panel.allowedContentTypes = [contentType]
            panel.nameFieldStringValue = (stem.isEmpty ? "artwork" : stem) + "." + ext
            panel.directoryURL = FileManager.default.urls(for: .picturesDirectory, in: .userDomainMask).first
            let response: NSApplication.ModalResponse
            if let window = NSApp.keyWindow ?? NSApp.mainWindow {
                response = await panel.beginSheetModal(for: window)
            } else {
                response = await panel.begin()
            }
            guard response == .OK, let url = panel.url else { return }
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
