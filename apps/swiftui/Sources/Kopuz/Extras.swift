import AppKit
import KopuzProto
import SwiftUI

/// The library by the folders it was scanned from: each music folder, its subfolders on disk,
/// and the songs under the one open.
struct FoldersPage: View {
    private var daemon: Daemon { .shared }
    @State private var path: String?
    /// The subfolders of `path`, read off the main thread when it changes.
    @State private var children: [String] = []
    @State private var tracks: [Track]?
    @State private var error: String?

    private var roots: [String] {
        guard let field = daemon.activeSource?.settings.first(where: { $0.key == "directories" }), field.hasValue else { return [] }
        return (try? JSONDecoder().decode([String].self, from: Data(field.value.utf8))) ?? []
    }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 24) {
                PageHeader(title: "Folders") {
                    if let path {
                        breadcrumbs(path)
                    }
                }
                let folders = path == nil ? roots : children
                if !folders.isEmpty {
                    LazyVGrid(columns: [GridItem(.adaptive(minimum: 200), spacing: 12)], alignment: .leading, spacing: 12) {
                        ForEach(folders, id: \.self) { folder in
                            Button {
                                path = folder
                            } label: {
                                Label {
                                    Text((folder as NSString).lastPathComponent)
                                } icon: {
                                    Image(systemName: "folder.fill").foregroundStyle(.tint)
                                }
                                    .lineLimit(1)
                                    .frame(maxWidth: .infinity, alignment: .leading)
                                    .padding(12)
                                    .contentShape(.rect(cornerRadius: 12))
                                    .glassCard(radius: 12)
                            }
                            .buttonStyle(.plain)
                            .help(folder)
                            .contextMenu {
                                Button("Show in Finder", systemImage: "folder") {
                                    NSWorkspace.shared.activateFileViewerSelecting([URL(fileURLWithPath: folder)])
                                }
                            }
                        }
                    }
                    .padding(.horizontal, 28)
                } else if path == nil {
                    ContentUnavailableView("No Music Folders", systemImage: "folder", description: Text("Add folders to this source in Settings."))
                        .frame(maxWidth: .infinity, minHeight: 280)
                }
                if path != nil {
                    Loadable(value: tracks, error: error, isEmpty: \.isEmpty) { tracks in
                        VStack(alignment: .leading, spacing: 8) {
                            HStack(alignment: .center) {
                                SectionHeading(title: "Songs")
                                Spacer()
                                PlayButtons(size: .regular) {
                                    daemon.play(tracks: tracks)
                                } shuffle: {
                                    daemon.play(tracks: tracks, shuffle: true)
                                }
                            }
                            .padding(.horizontal, 28)
                            TrackRows(tracks: tracks) { daemon.play(tracks: tracks, at: $0) }
                                .padding(.horizontal, 18)
                        }
                    }
                }
            }
            .padding(.bottom, 24)
        }
        .navigationTitle(path.map { ($0 as NSString).lastPathComponent } ?? String(localized: "Folders"))
        .task(id: path) {
            guard let path else { return }
            children = []
            let read = await Task.detached(priority: .userInitiated) { Self.subfolders(path) }.value
            if !Task.isCancelled { children = read }
        }
        .task(id: "\(path ?? "")-\(daemon.generation(.tracks))") { await load() }
        .onChange(of: daemon.activeSource?.id) { path = nil }
    }

    private func breadcrumbs(_ path: String) -> some View {
        let root = roots.first { path.hasPrefix($0) } ?? path
        var trail: [String] = [root]
        var current = root
        for part in path.dropFirst(root.count).split(separator: "/") {
            current = (current as NSString).appendingPathComponent(String(part))
            trail.append(current)
        }
        return HStack(spacing: 4) {
            Button("All Folders") { self.path = nil }
                .buttonStyle(.link)
            ForEach(trail, id: \.self) { step in
                Image(systemName: "chevron.right")
                    .font(.caption)
                    .foregroundStyle(.tertiary)
                Button((step as NSString).lastPathComponent) { self.path = step }
                    .buttonStyle(.link)
                    .disabled(step == path)
            }
        }
    }

    private nonisolated static func subfolders(_ path: String) -> [String] {
        let url = URL(fileURLWithPath: path)
        let entries = (try? FileManager.default.contentsOfDirectory(at: url, includingPropertiesForKeys: [.isDirectoryKey], options: [.skipsHiddenFiles])) ?? []
        return entries
            .filter { (try? $0.resourceValues(forKeys: [.isDirectoryKey]).isDirectory) == true }
            .map(\.path)
            .sorted { $0.localizedStandardCompare($1) == .orderedAscending }
    }

    private func load() async {
        guard let path, let api = daemon.api else {
            tracks = nil
            return
        }
        do {
            tracks = try await readAll { page in
                let answer = try await api.getFolderTracks(.with {
                    $0.prefix = path
                    $0.page = page
                })
                return (answer.items, answer.total)
            }
            error = nil
        } catch {
            self.error = Daemon.describe(error)
        }
    }
}

/// The accounts a source can switch between, as an inline picker inside the source menu.
struct SourceAccounts: View {
    private var daemon: Daemon { .shared }
    @State private var accounts: [Kopuz_V1_SourceAccount] = []

    var body: some View {
        Group {
            if accounts.count > 1, let source = daemon.activeSource {
                Picker("Account", selection: Binding(
                    get: { accounts.firstIndex(where: \.active) ?? 0 },
                    set: { switchTo(accounts[$0], on: source.id) }
                )) {
                    ForEach(Array(accounts.enumerated()), id: \.offset) { index, account in
                        Text(account.hasHandle ? "\(account.name) (\(account.handle))" : account.name).tag(index)
                    }
                }
                .pickerStyle(.inline)
            }
        }
        .task(id: "\(daemon.activeSource?.id ?? "")-\(daemon.capabilities.accounts)-\(daemon.configRevision)") {
            guard daemon.capabilities.accounts, let id = daemon.activeSource?.id else {
                accounts = []
                return
            }
            accounts = await daemon.perform { try await $0.getSourceAccounts(.with { $0.id = id }) }?.accounts ?? []
        }
    }

    private func switchTo(_ account: Kopuz_V1_SourceAccount, on source: String) {
        Task {
            _ = await daemon.perform { try await $0.switchSourceAccount(.with {
                $0.id = source
                if account.hasID { $0.account = account.id }
            }) }
            await daemon.loadSources()
            accounts = await daemon.perform { try await $0.getSourceAccounts(.with { $0.id = source }) }?.accounts ?? accounts
        }
    }
}

/// Where the source plays: this Mac or one of its own devices, such as a speaker it controls.
struct ExternalDevicesMenu: View {
    private var daemon: Daemon { .shared }
    @State private var devices: [Kopuz_V1_ExternalDevice] = []

    var body: some View {
        Menu {
            Button {
                select(nil)
            } label: {
                Label("This Mac", systemImage: devices.contains(where: \.active) ? "laptopcomputer" : "checkmark")
            }
            if !devices.isEmpty { Divider() }
            ForEach(devices, id: \.id) { device in
                Button {
                    select(device.id)
                } label: {
                    Label(device.name, systemImage: device.active ? "checkmark" : "hifispeaker")
                }
            }
            Divider()
            Button("Refresh", systemImage: "arrow.clockwise") { Task { await load() } }
        } label: {
            Image(systemName: devices.contains(where: \.active) ? "hifispeaker.fill" : "hifispeaker")
                .foregroundStyle(devices.contains(where: \.active) ? AnyShapeStyle(.tint) : AnyShapeStyle(.secondary))
                .frame(width: 30, height: 30)
                .contentShape(.circle)
        }
        .menuStyle(.button)
        .buttonStyle(.plain)
        .menuIndicator(.hidden)
        .frame(width: 30, height: 30)
        .help("Play On")
        .task(id: daemon.activeSource?.id) { await load() }
    }

    private func load() async {
        guard let id = daemon.activeSource?.id, let api = daemon.api else { return }
        devices = (try? await api.getExternalDevices(.with { $0.sourceID = id }))?.devices ?? []
    }

    private func select(_ device: String?) {
        guard let source = daemon.activeSource?.id else { return }
        Task {
            _ = await daemon.perform { try await $0.selectExternalDevice(.with {
                $0.sourceID = source
                if let device { $0.deviceID = device }
            }) }
            await load()
        }
    }
}

/// Song menu items that only some sources offer: star ratings, keeping a song out of
/// recommendations, downloads and saving its audio.
struct TrackExtras: View {
    private var daemon: Daemon { .shared }
    private var hub: Hub { .shared }
    let track: Track

    var body: some View {
        let capabilities = daemon.capabilities
        if capabilities.ratings {
            Menu("Rating", systemImage: "star") {
                ForEach(0...5, id: \.self) { stars in
                    Button(stars == 0 ? String(localized: "None") : String(repeating: "\u{2605}", count: stars)) {
                        rate(UInt32(stars))
                    }
                }
            }
        }
        if capabilities.dontRecommend {
            Button("Don't Recommend", systemImage: "hand.thumbsdown") {
                let key = track.key
                Task {
                    if await daemon.perform({ try await $0.dontRecommend(.with { $0.key = key }) }) != nil {
                        daemon.raise(Notice(level: .info, text: String(localized: "You'll hear less like this")))
                    }
                }
            }
        }
        if capabilities.downloads || capabilities.ripAudio || hub.room != nil {
            Divider()
        }
        if capabilities.downloads {
            if track.offline {
                Button("Remove Download", systemImage: "trash") {
                    let key = track.key
                    Task { _ = await daemon.perform { try await $0.removeDownload(.with { $0.key = key }) } }
                }
            } else {
                Button("Download", systemImage: "arrow.down.circle") { daemon.download([track.key]) }
            }
        }
        if capabilities.ripAudio {
            Button("Save Audio To…", systemImage: "square.and.arrow.down") { daemon.ripAudio([track.key]) }
        }
        if hub.room != nil {
            Button("Add to Jam", systemImage: "person.2.wave.2") { hub.enqueue([track.key]) }
        }
    }

    private func rate(_ stars: UInt32) {
        let key = track.key
        Task { _ = await daemon.perform { try await $0.setStarRating(.with {
            $0.key = key
            $0.stars = stars
        }) } }
    }
}

/// Like, dislike and remove-from-history for a source's own items, where it offers them.
struct CatalogItemExtras: View {
    private var daemon: Daemon { .shared }
    let item: CatalogItem
    var changed: () -> Void = {}

    var body: some View {
        let actions = item.actions
        if actions.hasRateRef, daemon.capabilities.rate {
            Divider()
            let rating = actions.hasRating ? actions.rating : .none
            Button(rating == .like ? "Remove Like" : "Like", systemImage: rating == .like ? "hand.thumbsup.fill" : "hand.thumbsup") {
                rate(rating == .like ? .none : .like)
            }
            Button(rating == .dislike ? "Remove Dislike" : "Dislike", systemImage: rating == .dislike ? "hand.thumbsdown.fill" : "hand.thumbsdown") {
                rate(rating == .dislike ? .none : .dislike)
            }
        }
        if actions.hasHistoryToken, daemon.capabilities.removeFromHistory {
            Button("Remove from History", systemImage: "clock.badge.xmark", role: .destructive) {
                let token = actions.historyToken
                Task {
                    if await daemon.perform({ try await $0.removeFromHistory(.with { $0.token = token }) }) != nil { changed() }
                }
            }
        }
    }

    private func rate(_ rating: Kopuz_V1_Rating) {
        let ref = item.actions.rateRef
        Task {
            if await daemon.perform({ try await $0.rate(.with {
                $0.itemRef = ref
                $0.rating = rating
            }) }) != nil { changed() }
        }
    }
}

/// An artist's biography and the artists like them, where the source knows them.
struct ArtistAboutView: View {
    private var daemon: Daemon { .shared }
    private var shell: Shell { .shared }
    let key: String
    let name: String
    @State private var about: Kopuz_V1_ArtistAbout?
    @State private var similar: [Kopuz_V1_SimilarArtist] = []
    @State private var expanded = false

    var body: some View {
        VStack(alignment: .leading, spacing: 34) {
            if let about, about.hasBiography, !about.biography.isEmpty {
                VStack(alignment: .leading, spacing: 10) {
                    SectionHeading(title: "About \(name)")
                    Text(about.biography)
                        .foregroundStyle(.secondary)
                        .frame(maxWidth: 720, alignment: .leading)
                        .lineLimit(expanded ? nil : 4)
                        .textSelection(.enabled)
                        .fixedSize(horizontal: false, vertical: true)
                    HStack {
                        Button(expanded ? "Less" : "More") { withAnimation { expanded.toggle() } }
                            .buttonStyle(.link)
                        if about.hasLink, let url = URL(string: about.link) {
                            Link("Read More", destination: url)
                        }
                    }
                }
                .padding(.horizontal, 28)
            }
            let others = similar.isEmpty ? (about?.similar ?? []) : similar
            if !others.isEmpty {
                VStack(alignment: .leading, spacing: 10) {
                    SectionHeading(title: "Similar Artists")
                        .padding(.horizontal, 28)
                    FlowChips(names: others.map(\.name)) { index in
                        let artist = others[index]
                        if artist.hasKey, !artist.key.isEmpty {
                            shell.open(.artist(key: artist.key, name: artist.name))
                        } else {
                            shell.query = artist.name
                        }
                    }
                }
            }
        }
        .task(id: key) {
            guard let api = daemon.api else { return }
            if daemon.capabilities.artistInfo {
                about = (try? await api.getArtistInfo(.with { $0.key = key }))?.about
            }
            similar = (try? await api.getSimilarArtists(.with { $0.name = name }))?.artists ?? []
        }
    }
}

private struct FlowChips: View {
    let names: [String]
    let open: (Int) -> Void

    var body: some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 8) {
                ForEach(Array(names.prefix(20).enumerated()), id: \.offset) { index, name in
                    Button(name) { open(index) }
                        .glassButton()
                        .buttonBorderShape(.capsule)
                }
            }
        }
        .scrollIndicators(.never)
        .shelfOverflow()
    }
}
