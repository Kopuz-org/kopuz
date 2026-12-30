import AppKit
import AVKit
import KopuzProto
import SwiftUI

/// The library by the folders it was scanned from: each music folder, its subfolders on disk,
/// and the songs under the open folder.
struct FoldersPage: View {
    private var daemon: Daemon { .shared }
    private var shell: Shell { .shared }
    private nonisolated static let pageSize: UInt32 = 150

    var initialPath: String? = nil

    @State private var children: [String] = []
    @State private var tracks: [Track]?
    @State private var total: UInt32 = 0
    @State private var loadingMore = false
    /// Counts first pages, so a later page read for an earlier listing is dropped.
    @State private var loads = 0
    @State private var error: String?
    @State private var attempt = 0

    private var path: String? { initialPath }

    private var roots: [String] {
        guard let field = daemon.activeSource?.settings.first(where: { $0.key == "directories" }), field.hasValue else { return [] }
        return (try? JSONDecoder().decode([String].self, from: Data(field.value.utf8))) ?? []
    }

    private var hasMore: Bool {
        guard let tracks else { return false }
        return tracks.count < Int(total)
    }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 20) {
                VStack(alignment: .leading, spacing: 8) {
                    PageHeader(verbatim: path.map { ($0 as NSString).lastPathComponent } ?? String(localized: "Folders"))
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
                            FolderGridCard(
                                title: (folder as NSString).lastPathComponent,
                                tooltip: folder
                            ) {
                                shell.open(.folder(folder))
                            }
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
                if let path {
                    if let tracks, tracks.isEmpty, !children.isEmpty, error == nil {
                        EmptyView()
                    } else if tracks == nil, error == nil, !children.isEmpty {
                        ProgressView()
                            .controlSize(.small)
                            .frame(maxWidth: .infinity)
                            .padding(.vertical, 16)
                    } else {
                        Loadable(
                            value: tracks,
                            error: error,
                            isEmpty: \.isEmpty,
                            empty: ("No Songs in Folder", "music.note"),
                            retry: {
                                error = nil
                                attempt += 1
                            }
                        ) { tracks in
                            VStack(alignment: .leading, spacing: 8) {
                                SectionHeader(title: "Songs") {
                                    let list = PlayTarget.songs("folder\u{1F}\(path)")
                                    PlayButtons(target: list) {
                                        Playback.shared.play(list) { await allTracks(in: path) }
                                    } shuffle: {
                                        Playback.shared.play(list, shuffle: true) { await allTracks(in: path) }
                                    }
                                }
                                .padding(.horizontal, 28)
                                TrackRows(
                                    tracks: tracks,
                                    separators: true,
                                    deletable: daemon.capabilities.deleteFromDisk
                                ) {
                                    Playback.shared.play(.songs("folder\u{1F}\(path)"), from: ($0, tracks[$0].key)) {
                                        await allTracks(in: path)
                                    }
                                }
                                .padding(.horizontal, 18)

                                if hasMore {
                                    ProgressView()
                                        .controlSize(.small)
                                        .frame(maxWidth: .infinity)
                                        .padding(.vertical, 14)
                                        .whileVisible("folder-\(path)-\(tracks.count)-\(loads)") {
                                            await loadMore(for: path)
                                        }
                                }
                            }
                        }
                    }
                }
            }
            .padding(.bottom, 24)
        }
        .navigationTitle(path.map { ($0 as NSString).lastPathComponent } ?? String(localized: "Folders"))
        .task(id: path) {
            guard let path else {
                children = []
                return
            }
            children = []
            let read = await Task.detached(priority: .userInitiated) { Self.subfolders(path) }.value
            if !Task.isCancelled { children = read }
        }
        .task(id: "\(path ?? "")-\(daemon.activeSource?.id ?? "")-\(daemon.generation(.tracks))-\(attempt)") {
            await loadInitial()
        }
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
            Button("All Folders") {
                if let firstFolder = shell.path.firstIndex(where: { if case .folder = $0 { return true }; return false }) {
                    shell.path = Array(shell.path.prefix(firstFolder))
                } else {
                    shell.select(.folders)
                }
            }
            .buttonStyle(.link)
            .lineLimit(1)

            ForEach(trail, id: \.self) { step in
                Image(systemName: "chevron.right")
                    .font(.caption)
                    .foregroundStyle(.tertiary)
                if step == path {
                    Text((step as NSString).lastPathComponent)
                        .foregroundStyle(.secondary)
                        .lineLimit(1)
                } else {
                    Button((step as NSString).lastPathComponent) {
                        navigateToBreadcrumb(step)
                    }
                    .buttonStyle(.link)
                    .lineLimit(1)
                }
            }
        }
    }

    private func navigateToBreadcrumb(_ step: String) {
        if let existing = shell.path.lastIndex(of: .folder(step)) {
            shell.path = Array(shell.path.prefix(existing + 1))
        } else {
            shell.open(.folder(step))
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

    private static func folderPrefix(for path: String) -> String {
        path.hasSuffix("/") ? path : path + "/"
    }

    private func loadInitial() async {
        guard let path, let api = daemon.api else {
            tracks = nil
            total = 0
            return
        }
        let prefix = Self.folderPrefix(for: path)
        do {
            let answer = try await api.getFolderTracks(.with {
                $0.prefix = prefix
                $0.page.offset = 0
                $0.page.limit = Self.pageSize
            })
            guard !Task.isCancelled else { return }
            loads += 1
            loadingMore = false
            tracks = answer.items
            total = answer.total
            error = nil
        } catch {
            if !Task.isCancelled && !Daemon.cancelled(error), tracks == nil {
                self.error = Daemon.describe(error)
            }
        }
    }

    /// Every song in the folder, as the page may have read only the first of them.
    private func allTracks(in path: String) async -> [Track]? {
        if let tracks, !hasMore { return tracks }
        return await daemon.perform { [prefix = Self.folderPrefix(for: path)] api in
            try await readAll { page in
                let answer = try await api.getFolderTracks(.with {
                    $0.prefix = prefix
                    $0.page = page
                })
                return (answer.items, answer.total)
            }
        }
    }

    private func loadMore(for path: String) async {
        guard !loadingMore, hasMore, let current = tracks, let api = daemon.api else { return }
        let prefix = Self.folderPrefix(for: path)
        loadingMore = true
        let load = loads
        defer { if load == loads { loadingMore = false } }
        do {
            let answer = try await api.getFolderTracks(.with {
                $0.prefix = prefix
                $0.page.offset = UInt32(current.count)
                $0.page.limit = Self.pageSize
            })
            guard !Task.isCancelled, load == loads else { return }
            total = answer.total
            let seen = Set(current.map(\.key))
            let fresh = answer.items.filter { !seen.contains($0.key) }
            if fresh.isEmpty {
                total = UInt32(current.count)
            } else {
                tracks = current + fresh
            }
        } catch {
            if !Task.isCancelled && !Daemon.cancelled(error) {
                daemon.raise(Notice(level: .error, text: Daemon.describe(error)))
            }
        }
    }
}

/// Loaded ahead: a menu shows only the items it had when it opened.
@MainActor
@Observable
final class SourceAccountsStore {
    static let shared = SourceAccountsStore()

    private(set) var accounts: [Kopuz_V1_SourceAccount] = []
    @ObservationIgnored private var loadedKey = ""
    @ObservationIgnored private var loadedSource = ""
    @ObservationIgnored private var loadTask: Task<Void, Never>?

    func ensureLoaded(sourceID: String?, supported: Bool, revision: Int) {
        guard supported, let sourceID else {
            loadedKey = ""
            if !accounts.isEmpty { accounts = [] }
            return
        }
        let key = "\(sourceID)-\(revision)"
        guard key != loadedKey else { return }
        loadedKey = key
        if sourceID != loadedSource {
            loadedSource = sourceID
            if !accounts.isEmpty { accounts = [] }
        }
        loadTask?.cancel()
        loadTask = Task {
            let fetched = await Daemon.shared.perform { try await $0.getSourceAccounts(.with { $0.id = sourceID }) }?.accounts
            guard !Task.isCancelled, self.loadedKey == key else { return }
            if let fetched { self.accounts = fetched } else { self.loadedKey = "" }
        }
    }

    func switchTo(_ account: Kopuz_V1_SourceAccount, on sourceID: String) {
        Task {
            _ = await Daemon.shared.perform { try await $0.switchSourceAccount(.with {
                $0.id = sourceID
                if account.hasID { $0.account = account.id }
            }) }
            await Daemon.shared.loadSources()
            if let refreshed = await Daemon.shared.perform({ try await $0.getSourceAccounts(.with { $0.id = sourceID }) })?.accounts {
                self.accounts = refreshed
            }
        }
    }
}

/// The accounts a source can switch between, as an inline picker inside the source menu.
struct SourceAccounts: View {
    private var daemon: Daemon { .shared }
    private var store: SourceAccountsStore { .shared }

    var body: some View {
        let sourceID = daemon.activeSource?.id
        let supported = daemon.capabilities.accounts
        let revision = daemon.configRevision
        let accounts = store.accounts

        Group {
            if accounts.count > 1, let sourceID {
                Picker("Account", selection: Binding(
                    get: { accounts.firstIndex(where: \.active) ?? 0 },
                    set: { idx in
                        guard accounts.indices.contains(idx) else { return }
                        store.switchTo(accounts[idx], on: sourceID)
                    }
                )) {
                    ForEach(Array(accounts.enumerated()), id: \.offset) { index, account in
                        Text(account.hasHandle ? "\(account.name) (\(account.handle))" : account.name).tag(index)
                    }
                }
                .pickerStyle(.inline)
            }
        }
        .onAppear {
            store.ensureLoaded(sourceID: sourceID, supported: supported, revision: revision)
        }
        .task(id: "\(sourceID ?? "")-\(supported)-\(revision)") {
            store.ensureLoaded(sourceID: sourceID, supported: supported, revision: revision)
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

extension Kopuz_V1_OutputKind {
    /// How a menu draws an output of this kind.
    var symbol: String {
        switch self {
        case .airPlay: "airplayaudio"
        case .bluetooth: "headphones"
        case .wired: "cable.connector"
        case .display: "tv"
        case .cast: "tv.and.mediabox"
        case .network: "network"
        case .virtual, .aggregate: "waveform"
        default: "hifispeaker"
        }
    }
}

/// Local audio devices and receivers discovered by the daemon. AirPlay opens the macOS picker
/// for Kopuz's own output context.
struct AudioOutputMenu: View {
    private var daemon: Daemon { .shared }
    private var preferences: Preferences { .shared }
    var height: CGFloat = 30
    /// Shows the speaker's name beside the glyph while audio goes over AirPlay.
    var named = false
    var idle: HierarchicalShapeStyle = .secondary
    @State private var outputs: [Kopuz_V1_OutputDevice] = []
    @State private var receivers: [Kopuz_V1_ExternalDevice] = []
    @State private var open = false
    @State private var discovering = false
    @State private var outputError: String?

    private struct Discovery: Equatable {
        let connected: Bool
        let source: String
    }

    static let soundSettings = URL(string: "x-apple.systempreferences:com.apple.Sound-Settings.extension")

    var body: some View {
        let discovery = discovery
        Button {
            open.toggle()
        } label: {
            label
        }
        .buttonStyle(.plain)
        .help(help)
        .accessibilityLabel("Audio Output")
        .accessibilityValue(daemon.output?.name ?? "")
        .popover(isPresented: $open, arrowEdge: .bottom) {
            ViewThatFits(in: .vertical) {
                outputList
                    .padding(12)
                    .fixedSize(horizontal: false, vertical: true)
                ScrollView {
                    outputList
                        .padding(12)
                }
            }
            .frame(width: 302)
            .frame(maxHeight: 404)
            .task(id: discovery) { await discover(discovery) }
        }
    }

    private var outputList: some View {
        VStack(alignment: .leading, spacing: 6) {
            HStack {
                Text("Audio Output")
                    .font(.subheadline.weight(.semibold))
                    .accessibilityAddTraits(.isHeader)
                Spacer()
                if discovering && outputs.isEmpty {
                    ProgressView().controlSize(.mini)
                }
            }
            VStack(alignment: .leading, spacing: 2) {
                let route = outputs.first(where: \.isDefault)
                let current = daemon.output.flatMap { $0.systemDefault ? $0 : nil }
                let name = route?.name ?? current?.name
                outputRow(
                    id: "",
                    title: name.map { "System Default (\($0))" } ?? "System Default",
                    symbol: route?.kind.symbol ?? current?.kind.symbol ?? "hifispeaker"
                )
                if !outputs.isEmpty {
                    Divider().padding(.vertical, 2)
                }
                ForEach(outputs, id: \.id) { output in
                    outputRow(id: output.id, title: output.name, symbol: output.kind.symbol)
                }
            }
            .disabled(!daemon.connected || daemon.external != nil || preferences.lock(.outputDevice) != nil)
            if let lock = preferences.lock(.outputDevice) {
                Text(lock)
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
            }
            if daemon.external != nil {
                Text("Local outputs apply when Kopuz plays audio directly.")
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
            }
            if let outputError {
                Text(outputError)
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
            }
            let available = receivers.filter { receiver in
                receiver.hasOutput
                    ? !receiver.hasPicker || AirPlayPicker.available
                    : daemon.deviceSource != nil
            }
            if !available.isEmpty || playingAway {
                Divider()
                Text("Play On")
                    .font(.subheadline.weight(.semibold))
                    .accessibilityAddTraits(.isHeader)
                ForEach(available, id: \.id) { receiver in
                    AudioOutputRow(
                        title: receiver.name,
                        symbol: receiver.hasOutput ? receiver.output.symbol : "hifispeaker",
                        selected: receiver.active
                    ) {
                        play(on: receiver)
                    }
                }
                if playingAway {
                    AudioOutputRow(title: "This Mac", symbol: "laptopcomputer") {
                        open = false
                        select(nil, source: source)
                    }
                }
            }
            if let url = Self.soundSettings {
                Divider()
                AudioOutputRow(title: "AirPlay and Sound Settings…", symbol: "airplayaudio") {
                    AirPlayPicker.cancelPending()
                    open = false
                    NSWorkspace.shared.open(url)
                }
            }
        }
    }

    private func outputRow(id: String, title: String, symbol: String) -> some View {
        let selection = preferences.outputDeviceBinding
        return AudioOutputRow(title: title, symbol: symbol, selected: !playingAway && selection.wrappedValue == id) {
            guard daemon.external == nil else { return }
            AirPlayPicker.cancelPending()
            open = false
            if selection.wrappedValue != id {
                selection.wrappedValue = id
            } else if playingAway {
                select(nil, source: source)
            }
        }
    }

    private var away: Kopuz_V1_OutputRoute? {
        daemon.output.flatMap { $0.kind == .airPlay || $0.kind == .cast ? $0 : nil }
    }

    private var playingAway: Bool {
        daemon.external != nil
            || receivers.contains(where: \.active)
            || daemon.output.map { $0.id.hasPrefix("airplay:") || $0.id.hasPrefix("cast:") } == true
    }

    private var label: some View {
        HStack(spacing: 4) {
            Image(systemName: daemon.external != nil ? "hifispeaker.fill" : away?.kind == .cast ? Kopuz_V1_OutputKind.cast.symbol : "airplayaudio")
            if named, let away {
                Text(away.name)
                    .font(.caption)
                    .lineLimit(1)
                    .frame(maxWidth: 110)
                    .fixedSize()
            }
        }
        .foregroundStyle(away != nil || daemon.external != nil ? AnyShapeStyle(.tint) : AnyShapeStyle(idle))
        .frame(minWidth: 30, minHeight: height)
        .contentShape(.rect)
    }

    private var help: String {
        if let output = daemon.output { return "Playing on \(output.name)" }
        return "Audio Output"
    }

    private var source: String {
        daemon.deviceSource ?? daemon.activeSource?.id ?? ""
    }

    private var discovery: Discovery {
        Discovery(connected: daemon.connected, source: source)
    }

    private func isCurrent(_ request: Discovery) -> Bool {
        open && !Task.isCancelled && request == discovery
    }

    private func discover(_ request: Discovery) async {
        guard isCurrent(request) else { return }
        guard request.connected, let api = daemon.api else {
            outputs = []
            receivers = []
            outputError = String(localized: "Connecting to Kopuz…")
            return
        }
        discovering = true
        defer { discovering = false }
        while isCurrent(request) {
            async let local: Void = loadOutputs(api, request: request)
            async let remote: Void = loadReceivers(api, request: request)
            _ = await (local, remote)
            discovering = false
            try? await Task.sleep(for: .seconds(5))
        }
    }

    private func loadOutputs(_ api: KopuzClient, request: Discovery) async {
        do {
            let devices = try await api.getOutputDevices(.init()).devices
            guard isCurrent(request) else { return }
            outputs = devices
            outputError = nil
        } catch {
            guard isCurrent(request), !Daemon.cancelled(error) else { return }
            outputs = []
            outputError = Daemon.describe(error)
        }
    }

    private func loadReceivers(_ api: KopuzClient, request: Discovery) async {
        let found = try? await api.getExternalDevices(.with { $0.sourceID = request.source }).devices
        guard isCurrent(request) else { return }
        if let found { receivers = found }
    }

    private func play(on target: Kopuz_V1_ExternalDevice) {
        let sourceID = source
        open = false
        guard target.hasPicker else { return select(target.id, source: sourceID) }
        AirPlayPicker.show(context: target.picker, isCurrent: { daemon.connected && source == sourceID }) { opened in
            if opened {
                select(target.id, source: sourceID)
            } else {
                daemon.raise(.init(level: .error, text: fluent("output_airplay_picker_failed")))
            }
        }
    }

    private func select(_ device: String?, source: String) {
        AirPlayPicker.cancelPending()
        Task {
            _ = await daemon.perform { try await $0.selectExternalDevice(.with {
                $0.sourceID = source
                if let device { $0.deviceID = device }
            }) }
        }
    }
}

/// One full-width keyboard-focusable action in the output popover.
private struct AudioOutputRow: View {
    let title: String
    let symbol: String
    var selected = false
    let action: () -> Void
    @Environment(\.isEnabled) private var enabled
    @State private var hovered = false

    var body: some View {
        Button(action: action) {
            HStack(spacing: 8) {
                Image(systemName: symbol)
                    .frame(width: 20)
                    .foregroundStyle(.secondary)
                Text(title)
                    .lineLimit(1)
                Spacer(minLength: 4)
                if selected {
                    Image(systemName: "checkmark")
                        .font(.caption.weight(.semibold))
                        .foregroundStyle(.tint)
                        .accessibilityHidden(true)
                }
            }
            .padding(.horizontal, 6)
            .frame(minHeight: 28)
            .contentShape(.rect)
            .opacity(enabled ? 1 : 0.45)
            .background(hovered && enabled ? Color.primary.opacity(0.08) : Color.clear, in: .rect(cornerRadius: 6))
        }
        .buttonStyle(.plain)
        .onHover { hovered = $0 }
        .accessibilityAddTraits(selected ? .isSelected : [])
    }
}

/// The system's AirPlay picker, whose host view is removed once it closes.
@MainActor
enum AirPlayPicker {
    private static var pending: AVRoutePickerView?
    private static var presented: AVRoutePickerView?
    private static let cleanupDelegate = CleanupDelegate()

    private final class CleanupDelegate: NSObject, AVRoutePickerViewDelegate {
        nonisolated func routePickerViewDidEndPresentingRoutes(_ routePickerView: AVRoutePickerView) {
            MainActor.assumeIsolated {
                routePickerView.removeFromSuperview()
                if AirPlayPicker.presented === routePickerView {
                    AirPlayPicker.presented = nil
                }
            }
        }
    }

    static func cancelPending() {
        pending?.removeFromSuperview()
        pending = nil
    }

    nonisolated static var contextAvailable: Bool {
        guard let context = NSClassFromString("AVOutputContext") as? NSObject.Type else { return false }
        let shared = context.responds(to: NSSelectorFromString("defaultSharedOutputContext"))
            || context.responds(to: NSSelectorFromString("iTunesAudioContext"))
        return shared && AVSampleBufferAudioRenderer.instancesRespond(to: NSSelectorFromString("setOutputContext:"))
    }

    static var available: Bool {
        AVRoutePickerView.instancesRespond(to: NSSelectorFromString("setOutputContextID:"))
    }

    static func show(
        context: String,
        isCurrent: @escaping @MainActor () -> Bool,
        opened: @escaping @MainActor (Bool) -> Void
    ) {
        cancelPending()
        let bind = NSSelectorFromString("setOutputContextID:")
        guard available, let window = NSApp.mainWindow ?? NSApp.keyWindow, let content = window.contentView else {
            return opened(false)
        }
        let picker = AVRoutePickerView(frame: .zero)
        picker.delegate = cleanupDelegate
        picker.perform(bind, with: context)
        let at = content.convert(window.mouseLocationOutsideOfEventStream, from: nil)
        picker.frame = NSRect(origin: at, size: NSSize(width: 1, height: 1))
        picker.alphaValue = 0
        content.addSubview(picker)
        pending = picker
        // The picker answers a press only once it is in a window and laid out.
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.2) {
            guard pending === picker else { return }
            guard isCurrent() else {
                cancelPending()
                return
            }
            pending = nil
            let didOpen = picker.accessibilityPerformPress()
            if didOpen {
                presented?.removeFromSuperview()
                presented = picker
            } else {
                picker.removeFromSuperview()
            }
            opened(didOpen)
        }
    }
}

/// An artist's biography and similar artists.
struct ArtistAboutView: View {
    private var daemon: Daemon { .shared }
    private var shell: Shell { .shared }
    let key: String
    let name: String
    @State private var about: Kopuz_V1_ArtistAbout?
    @State private var similar: [Kopuz_V1_SimilarArtist] = []
    @State private var expanded = false

    private static let collapseThreshold = 260

    var body: some View {
        VStack(alignment: .leading, spacing: 28) {
            if let about, about.hasBiography, !about.biography.isEmpty {
                let expandable = about.biography.count > Self.collapseThreshold
                VStack(alignment: .leading, spacing: 10) {
                    SectionHeader(title: "About \(name)")
                    Text(about.biography)
                        .foregroundStyle(.secondary)
                        .frame(maxWidth: 720, alignment: .leading)
                        .lineLimit(expandable && !expanded ? 4 : nil)
                        .textSelection(.enabled)
                        .fixedSize(horizontal: false, vertical: true)
                    if expandable || (about.hasLink && URL(string: about.link) != nil) {
                        HStack(spacing: 14) {
                            if expandable {
                                Button(expanded ? "Show Less" : "Show More") {
                                    withAnimation(.snappy(duration: 0.2)) { expanded.toggle() }
                                }
                                .buttonStyle(.link)
                            }
                            if about.hasLink, let url = URL(string: about.link) {
                                Link("View on Source", destination: url)
                            }
                        }
                    }
                }
                .padding(.horizontal, 28)
            }
            let others = similar.isEmpty ? (about?.similar ?? []) : similar
            if !others.isEmpty {
                VStack(alignment: .leading, spacing: 10) {
                    SectionHeader(title: "Similar Artists")
                    ChipFlowLayout(spacing: 8) {
                        ForEach(Array(others.prefix(20).enumerated()), id: \.offset) { _, artist in
                            let inLibrary = artist.hasKey && !artist.key.isEmpty
                            FlatChipButton(
                                title: artist.name,
                                symbol: inLibrary ? nil : "magnifyingglass"
                            ) {
                                if inLibrary {
                                    shell.open(.artist(key: artist.key, name: artist.name))
                                } else {
                                    shell.searchFromLink(artist.name)
                                }
                            }
                        }
                    }
                }
                .padding(.horizontal, 28)
            }
        }
        .task(id: key) {
            about = nil
            similar = []
            expanded = false
            guard let api = daemon.api else { return }
            let fetchInfo = daemon.capabilities.artistInfo
            async let bioTask: Kopuz_V1_ArtistAbout? = fetchInfo
                ? (try? await api.getArtistInfo(.with { $0.key = key }))?.about
                : nil
            async let similarTask: [Kopuz_V1_SimilarArtist] =
                (try? await api.getSimilarArtists(.with { $0.name = name }))?.artists ?? []
            let (loadedAbout, loadedSimilar) = await (bioTask, similarTask)
            guard !Task.isCancelled else { return }
            about = loadedAbout
            similar = loadedSimilar
        }
    }
}

/// Lays chips out in lines.
private struct ChipFlowLayout: Layout {
    var spacing: CGFloat = 8

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        let maxWidth = proposal.width ?? .infinity
        var x: CGFloat = 0
        var y: CGFloat = 0
        var rowHeight: CGFloat = 0
        var usedWidth: CGFloat = 0

        for subview in subviews {
            let size = subview.sizeThatFits(ProposedViewSize(width: maxWidth.isFinite ? maxWidth : nil, height: nil))
            let width = min(size.width, maxWidth)
            if x > 0 && x + width > maxWidth {
                y += rowHeight + spacing
                x = 0
                rowHeight = 0
            }
            usedWidth = max(usedWidth, x + width)
            x += width + spacing
            rowHeight = max(rowHeight, size.height)
        }
        return CGSize(width: proposal.width ?? usedWidth, height: y + rowHeight)
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        let maxWidth = bounds.width
        var x = bounds.minX
        var y = bounds.minY
        var rowHeight: CGFloat = 0

        for subview in subviews {
            let size = subview.sizeThatFits(ProposedViewSize(width: maxWidth, height: nil))
            let width = min(size.width, maxWidth)
            if x > bounds.minX && x + width > bounds.maxX {
                y += rowHeight + spacing
                x = bounds.minX
                rowHeight = 0
            }
            subview.place(at: CGPoint(x: x, y: y), proposal: ProposedViewSize(width: width, height: size.height))
            x += width + spacing
            rowHeight = max(rowHeight, size.height)
        }
    }
}
