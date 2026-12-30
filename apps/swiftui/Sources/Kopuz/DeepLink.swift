import KopuzProto
import SwiftUI

enum DeepLink: Equatable {
    case page(Destination)
    case library(LibraryTab)
    case detail(Route)
    case settings(String?)
    case search(String)
    case play(Kopuz_V1_QueueContext)
    case queue(String)
    case listen(String)
    case jam(String)
    case addSource(SourceOffer)

    init?(_ url: URL) {
        guard var parts = URLComponents(url: url, resolvingAgainstBaseURL: false),
              parts.scheme?.lowercased() == "kopuz", let host = parts.host?.lowercased() else { return nil }
        let segments = parts.percentEncodedPath.split(separator: "/")
        let path = segments.compactMap { String($0).removingPercentEncoding }
        guard path.count == segments.count else { return nil }
        parts.percentEncodedQuery = parts.percentEncodedQuery?.replacingOccurrences(of: "+", with: "%20")
        switch (host, path.count) {
        case ("open", 1) where path[0] == "settings": self = .settings(nil)
        case ("open", 2) where path[0] == "settings":
            let aliases = ["audio": "sound", "connectivity": "advanced", "library": "general", "hub": "account"]
            let tab = aliases[path[1]] ?? path[1]
            guard ["general", "appearance", "playback", "sound", "lyrics", "sources", "account",
                   "extensions", "integrations", "plugins", "shortcuts", "advanced"].contains(tab) else { return nil }
            self = .settings(tab)
        case ("open", 1) where path[0] == "search": self = .search("")
        case ("open", 1):
            let libraryTabs: [String: LibraryTab] = [
                "songs": .songs, "albums": .albums, "artists": .artists, "playlists": .playlists,
            ]
            if let tab = libraryTabs[path[0]] {
                self = .library(tab)
            } else {
                let pages: [String: Destination] = [
                    "home": .home, "library": .library, "discover": .discover, "radio": .radio,
                    "favorites": .favorites, "activity": .stats, "downloads": .downloads, "downloader": .downloads,
                    "genres": .genres, "folders": .folders,
                ]
                guard let page = pages[path[0]] else { return nil }
                self = .page(page)
            }
        case ("songs", 0): self = .library(.songs)
        case ("albums", 0): self = .library(.albums)
        case ("artists", 0): self = .library(.artists)
        case ("playlists", 0): self = .library(.playlists)
        case ("album", 1): self = .detail(.album(id: path[0], title: ""))
        case ("artist", 1): self = .detail(.artist(key: path[0], name: ""))
        case ("playlist", 1): self = .detail(.playlist(path[0]))
        case ("search", 0):
            guard let text = parts.queryItems?.first(where: { $0.name == "q" })?.value?
                .trimmingCharacters(in: .whitespacesAndNewlines), !text.isEmpty else { return nil }
            self = .search(text)
        case ("play", 2):
            switch path[0] {
            case "album": self = .play(.album(path[1]))
            case "artist": self = .play(.artist(path[1]))
            case "playlist": self = .play(.playlist(path[1]))
            case "track": self = .play(.with { $0.tracks.keys = [path[1]] })
            default: return nil
            }
        case ("queue", 2) where path[0] == "track": self = .queue(path[1])
        case ("j", 1): self = .listen(url.absoluteString)
        case ("jam", 1):
            let code = path[0]
            guard (4...16).contains(code.count), code.allSatisfy({ $0.isASCII && ($0.isLetter || $0.isNumber) }) else { return nil }
            self = .jam(code.uppercased())
        case ("add-source", 1):
            var values: [String: String] = [:]
            for item in parts.queryItems ?? [] {
                values[item.name] = item.value
            }
            self = .addSource(SourceOffer(
                service: path[0], username: values.removeValue(forKey: "username") ?? "",
                password: values.removeValue(forKey: "password") ?? "", values: values
            ))
        default: return nil
        }
    }
}

struct SourceOffer: Equatable, Identifiable {
    let id = UUID()
    let service: String
    let username: String
    let password: String
    let values: [String: String]

    static func == (lhs: SourceOffer, rhs: SourceOffer) -> Bool {
        lhs.service == rhs.service
            && lhs.username == rhs.username
            && lhs.password == rhs.password
            && lhs.values == rhs.values
    }

    func answers(for fields: [FieldSpec]) -> FormAnswers {
        var result = FormAnswers(fields)
        for field in fields {
            switch field.kind.tag {
            case .url, .text, .choice, .radio, .toggle:
                if let value = values[field.key] { result[field.key] = value }
            default: break
            }
        }
        return result
    }
}

struct LinkHandler: ViewModifier {
    @Environment(\.openSettings) private var openSettings
    @State private var invalidLink = false
    @State private var pending: [DeepLink] = []
    @State private var offer: SourceOffer?
    private var daemon: Daemon { .shared }

    func body(content: Content) -> some View {
        content
            .onOpenURL { url in
                guard let link = DeepLink(url) else { invalidLink = true; return }
                pending.append(link)
                drain()
            }
            .alert("This link can’t be opened", isPresented: $invalidLink) {}
            .onChange(of: daemon.connected, initial: true) { drain() }
            .onChange(of: daemon.sourcesLoaded) { drain() }
            .sheet(item: $offer) { offer in
                AddSourceSheet(offer: offer) { id in daemon.selectSource(id) }
            }
    }

    private func drain() {
        guard daemon.connected else { return }
        let shell = Shell.shared
        let links = pending
        pending.removeAll()
        for link in links {
            switch link {
            case .page(.discover) where !daemon.sourcesLoaded, .page(.folders) where !daemon.sourcesLoaded:
                pending.append(link)
            case .page(let destination):
                if destination == .discover, !daemon.capabilities.discover, daemon.capabilities.pages.isEmpty {
                    daemon.raise(Notice(level: .info, text: String(localized: "Discover isn't available on this source")))
                } else if destination == .folders, !daemon.capabilities.scanFolders {
                    daemon.raise(Notice(level: .info, text: String(localized: "Folders aren't available on this source")))
                } else {
                    shell.select(destination)
                }
            case .library(let tab):
                shell.openLibrary(tab)
            case .detail(let route):
                shell.openFromLink(route)
            case .settings(let tab):
                if let tab { UserDefaults.standard.set(tab, forKey: "settings.tab") }
                openSettings()
            case .search(let text):
                shell.searchFromLink(text)
            case .play(let context):
                daemon.play(context)
            case .queue(let key):
                Task {
                    if await daemon.perform({ try await $0.setQueue(.with {
                        $0.mode = .append
                        $0.context.tracks.keys = [key]
                    }) }) != nil {
                        daemon.raise(Notice(level: .info, text: String(localized: "Added to Queue")))
                    }
                }
            case .listen(let url):
                Task { _ = await daemon.perform { try await $0.openListenLink(.with { $0.link = url }) } }
            case .jam(let code):
                Task {
                    if await daemon.perform({ try await $0.jamJoin(.with { $0.inviteCode = code }) }) != nil {
                        await Hub.shared.loadJam()
                        daemon.raise(Notice(level: .info, text: String(localized: "Joined Jam \(code)")))
                        Shell.shared.openJam()
                    }
                }
            case .addSource(let source):
                offer = source
            }
        }
    }
}
