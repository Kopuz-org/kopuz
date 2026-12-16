import KopuzProto
import SwiftUI
import OSLog

enum DeepLink: Equatable {
    case page(Destination)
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
                   "integrations", "plugins", "shortcuts", "advanced"].contains(tab) else { return nil }
            self = .settings(tab)
        case ("open", 1) where path[0] == "search": self = .search("")
        case ("open", 1):
            let pages: [String: Destination] = [
                "home": .home, "library": .library, "discover": .discover, "radio": .radio,
                "favorites": .favorites, "activity": .stats, "downloads": .downloads, "downloader": .downloads,
                "albums": .albums, "artists": .artists, "playlists": .playlists,
            ]
            guard let page = pages[path[0]] else { return nil }
            self = .page(page)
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
    var id: String { service }
    let service: String
    let username: String
    let password: String
    let values: [String: String]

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

struct LaunchRequest {
    var offline = false
    var links: [DeepLink] = []
    var files: [String] = []

    init(arguments: [String], route: String? = nil, directory: URL = URL.currentDirectory()) {
        if let route, let url = URL(string: "kopuz://open/\(route)"), let link = DeepLink(url) {
            links.append(link)
        }
        var literal = false
        for argument in arguments {
            if !literal {
                if argument == "--" { literal = true; continue }
                if argument == "--offline" { offline = true; continue }
                if argument.hasPrefix("-") {
                    Logger().warning("Ignoring unknown launch option \(argument, privacy: .private)")
                    continue
                }
                if let url = URL(string: argument) {
                    if url.isFileURL { appendFile(url); continue }
                    if let link = DeepLink(url) { links.append(link); continue }
                }
            }
            appendFile(URL(filePath: argument, relativeTo: directory))
        }
    }

    mutating func appendFile(_ url: URL) {
        guard url.isFileURL, ["", "localhost"].contains(url.host?.lowercased() ?? ""),
              (try? url.resourceValues(forKeys: [.isRegularFileKey]).isRegularFile) == true else { return }
        files.append(url.resolvingSymlinksInPath().path)
    }
}

struct LinkHandler: ViewModifier {
    // Reopening the window must not replay the launch arguments.
    @MainActor private static var launch: LaunchRequest? = LaunchRequest(
        arguments: Array(CommandLine.arguments.dropFirst()), route: ProcessInfo.processInfo.environment["KOPUZ_ROUTE"]
    )
    @Environment(\.openSettings) private var openSettings
    @Environment(\.openWindow) private var openWindow
    @State private var invalidLink = false
    @State private var pending = LaunchRequest(arguments: [])
    @State private var offer: SourceOffer?
    private var daemon: Daemon { .shared }

    func body(content: Content) -> some View {
        content
            .modifier(SetupGate())
            .onAppear {
                if let request = Self.launch {
                    Self.launch = nil
                    pending = request
                    drain()
                }
            }
            .onOpenURL(perform: received)
            .task(id: pending.files) {
                guard !pending.files.isEmpty else { return }
                // SwiftUI delivers one callback per document in a Finder selection.
                do { try await Task.sleep(for: .milliseconds(80)) } catch { return }
                drain()
            }
            .alert(Strings.label("link_unknown", "This link can’t be opened"), isPresented: $invalidLink) {}
            .onChange(of: daemon.connected) { drain() }
            .sheet(item: $offer) { offer in
                AddSourceSheet(offer: offer) { id in daemon.selectSource(id) }
            }
    }

    private func received(_ url: URL) {
        PlayerWindow.showLibrary(openWindow)
        if url.isFileURL {
            pending.appendFile(url)
            return
        }
        guard let link = DeepLink(url) else { invalidLink = true; return }
        pending.links.append(link)
        drain()
    }

    private func drain() {
        guard daemon.connected else { return }
        let shell = Shell.shared
        if pending.offline { daemon.setOffline(true) }
        for link in pending.links {
            switch link {
            case .page(let destination): shell.select(destination)
            case .detail(let route): shell.open(route)
            case .settings(let tab):
                if let tab { UserDefaults.standard.set(tab, forKey: "settings.tab") }
                openSettings()
            case .search(let text):
                if text.isEmpty {
                    shell.fullPlayer = false
                    Palette.shared.isOpen = true
                } else {
                    shell.discover(text)
                }
            case .play(let context): daemon.play(context)
            case .queue(let key):
                Task { _ = await daemon.perform { try await $0.setQueue(.with {
                    $0.mode = .append
                    $0.context.tracks.keys = [key]
                }) } }
            case .listen(let url):
                Task { _ = await daemon.perform { try await $0.openListenLink(.with { $0.link = url }) } }
            case .jam(let code):
                Task {
                    _ = await daemon.perform { try await $0.jamJoin(.with { $0.inviteCode = code }) }
                    await Hub.shared.loadJam()
                }
            case .addSource(let source): offer = source
            }
        }
        if !pending.files.isEmpty {
            daemon.play(.with { $0.tracks.keys = pending.files }, at: 0, shuffle: false)
        }
        pending = LaunchRequest(arguments: [])
    }
}

extension Shell {
    func discover(_ text: String) {
        select(.discover)
        query = text
    }
}
