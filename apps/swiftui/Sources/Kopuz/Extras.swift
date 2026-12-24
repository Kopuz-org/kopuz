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
                VStack(alignment: .leading, spacing: 8) {
                    PageHeader("Folders")
                    if let path {
                        ScrollView(.horizontal, showsIndicators: false) {
                            breadcrumbs(path)
                                .padding(.horizontal, 28)
                        }
                        .scrollIndicators(.never)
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
                                let list = PlayTarget.songs("folder\u{1F}\(path ?? "")")
                                PlayButtons(target: list) {
                                    Playback.shared.play(list, tracks: tracks)
                                } shuffle: {
                                    Playback.shared.play(list, tracks: tracks, shuffle: true)
                                }
                            }
                            .padding(.horizontal, 28)
                            TrackRows(tracks: tracks) { Playback.shared.play(row: $0, of: tracks, in: .songs("folder\u{1F}\(path ?? "")")) }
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
        .onChange(of: path) {
            tracks = nil
            error = nil
        }
        .task(id: "\(path ?? "")-\(daemon.generation(.tracks))") { await load() }
        .onChange(of: daemon.activeSource?.id) { path = nil }
    }

    private func breadcrumbs(_ path: String) -> some View {
        let root = roots.first { root in
            path == root || path.hasPrefix(root.hasSuffix("/") ? root : root + "/")
        } ?? path
        var trail: [String] = [root]
        var current = root
        for part in path.dropFirst(root.count).split(separator: "/") {
            current = (current as NSString).appendingPathComponent(String(part))
            trail.append(current)
        }
        return HStack(spacing: 4) {
            Button("All Folders") { self.path = nil }
                .buttonStyle(.link)
                .lineLimit(1)
            ForEach(trail, id: \.self) { step in
                Image(systemName: "chevron.right")
                    .font(.caption)
                    .foregroundStyle(.tertiary)
                Button((step as NSString).lastPathComponent) { self.path = step }
                    .buttonStyle(.link)
                    .lineLimit(1)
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
            if !Task.isCancelled && !Daemon.cancelled(error) {
                self.error = Daemon.describe(error)
            }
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

extension Daemon {
    var deviceSource: String? {
        if let activeSource, activeSource.authenticated && activeSource.capabilities.externalDevices {
            return activeSource.id
        }
        guard Hub.shared.signedIn, Preferences.shared.config.allowsRemoteControl else { return nil }
        return activeSource?.id ?? "hub"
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
        .accessibilityLabel("Play On")
        .task(id: daemon.deviceSource) { await load() }
    }

    private func load() async {
        guard let id = daemon.deviceSource, let api = daemon.api else { return }
        devices = (try? await api.getExternalDevices(.with { $0.sourceID = id }))?.devices ?? []
    }

    private func select(_ device: String?) {
        guard let source = daemon.deviceSource else { return }
        Task {
            _ = await daemon.perform { try await $0.selectExternalDevice(.with {
                $0.sourceID = source
                if let device { $0.deviceID = device }
            }) }
            await load()
        }
    }
}

extension Kopuz_V1_OutputKind {
    /// How a menu draws an output of this kind.
    var symbol: String {
        switch self {
        case .airPlay: "airplayaudio"
        case .bluetooth: "headphones"
        case .wired: "cable.connector"
        case .display: "tv"
        case .network: "network"
        case .virtual, .aggregate: "waveform"
        default: "hifispeaker"
        }
    }
}

/// Where this Mac's music goes: the daemon's output now, the outputs it can switch to, and the
/// source's own devices. macOS gives AirPlay speakers to the whole system, not to one process,
/// so the daemon reaches them by following the system output picked in Sound settings.
struct AudioOutputMenu: View {
    private var daemon: Daemon { .shared }
    var height: CGFloat = 30
    /// Shows the speaker's name beside the glyph while audio goes over AirPlay.
    var named = false
    var idle: HierarchicalShapeStyle = .secondary
    @State private var outputs: [Kopuz_V1_OutputDevice] = []

    static let soundSettings = URL(string: "x-apple.systempreferences:com.apple.Sound-Settings.extension")

    var body: some View {
        let prefs = Preferences.shared
        Menu {
            Picker("Audio Output", selection: prefs.outputDeviceBinding) {
                systemDefault.tag("")
                ForEach(outputs, id: \.id) { output in
                    Label(output.name, systemImage: output.kind.symbol).tag(output.id)
                }
            }
            .pickerStyle(.inline)
            .disabled(prefs.lock(.outputDevice) != nil)
            if let url = Self.soundSettings {
                Button("AirPlay and Sound Settings…", systemImage: "airplayaudio") {
                    NSWorkspace.shared.open(url)
                }
            }
            if daemon.deviceSource != nil {
                Divider()
                ExternalDevicesMenu()
            }
        } label: {
            label
        }
        .menuStyle(.button)
        .buttonStyle(.plain)
        .menuIndicator(.hidden)
        .help(help)
        .accessibilityLabel("Audio Output")
        .accessibilityValue(daemon.output?.name ?? "")
        .task(id: daemon.output) { await load() }
    }

    private var airPlay: Kopuz_V1_OutputRoute? {
        daemon.output.flatMap { $0.kind == .airPlay ? $0 : nil }
    }

    private var label: some View {
        HStack(spacing: 4) {
            Image(systemName: daemon.external != nil ? "hifispeaker.fill" : "airplayaudio")
            if named, let airPlay {
                Text(airPlay.name)
                    .font(.caption)
                    .lineLimit(1)
                    .frame(maxWidth: 110)
                    .fixedSize()
            }
        }
        .foregroundStyle(airPlay != nil || daemon.external != nil ? AnyShapeStyle(.tint) : AnyShapeStyle(idle))
        .frame(minWidth: 30, minHeight: height)
        .contentShape(.rect)
    }

    private var systemDefault: some View {
        let route = daemon.output.flatMap { $0.systemDefault ? $0 : nil }
        return Label(
            route.map { "System Default (\($0.name))" } ?? "System Default",
            systemImage: route?.kind.symbol ?? "hifispeaker"
        )
    }

    private var help: String {
        if let output = daemon.output { return "Playing on \(output.name)" }
        return "Audio Output"
    }

    private func load() async {
        guard daemon.connected else { return }
        outputs = (try? await daemon.api?.getOutputDevices(.init()).devices) ?? outputs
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
    @State private var clampedHeight: CGFloat = 0
    @State private var fullHeight: CGFloat = 0

    private var truncated: Bool { fullHeight > clampedHeight + 1 }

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
                        .onGeometryChange(for: CGFloat.self) { $0.size.height } action: {
                            if !expanded { clampedHeight = $0 }
                        }
                        .background {
                            Text(about.biography)
                                .frame(maxWidth: 720, alignment: .leading)
                                .fixedSize(horizontal: false, vertical: true)
                                .hidden()
                                .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { fullHeight = $0 }
                        }
                    if expanded || truncated || (about.hasLink && URL(string: about.link) != nil) {
                        HStack {
                            if expanded || truncated {
                                Button(expanded ? "Less" : "More") { withAnimation { expanded.toggle() } }
                                    .buttonStyle(.link)
                            }
                            if about.hasLink, let url = URL(string: about.link) {
                                Link("Read More", destination: url)
                            }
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
            .padding(.vertical, 2)
        }
        .scrollIndicators(.never)
        .shelfOverflow()
    }
}
