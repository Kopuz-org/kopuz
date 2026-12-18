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

    private var roots: [String] { daemon.musicFolders }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 24) {
                PageHeader(title: fluent("folders")) {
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
                                    .padding(6)
                            }
                            .buttonBorderShape(.roundedRectangle(radius: 12))
                            .glassButton()
                            .help(folder)
                            .contextMenu {
                                Button(fluent("mac_show_in_finder"), systemImage: "folder") {
                                    NSWorkspace.shared.activateFileViewerSelecting([URL(fileURLWithPath: folder)])
                                }
                            }
                        }
                    }
                    .padding(.horizontal, 28)
                } else if path == nil {
                    ContentUnavailableView(fluent("mac_no_music_folders"), systemImage: "folder", description: Text(fluent("mac_add_folders_to_this_source_in_settings")))
                        .frame(maxWidth: .infinity, minHeight: 280)
                }
                if path != nil {
                    Loadable(value: tracks, error: error, isEmpty: \.isEmpty) { tracks in
                        VStack(alignment: .leading, spacing: 8) {
                            HStack(alignment: .center) {
                                SectionHeading(title: fluent("search_filter_songs"))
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
        .navigationTitle(path.map { ($0 as NSString).lastPathComponent } ?? fluent("folders"))
        .task(id: path) {
            guard let path else { return }
            children = []
            let read = await Task.detached(priority: .userInitiated) { Self.subfolders(path) }.value
            if !Task.isCancelled { children = read }
        }
        .retryableLoad(id: "\(path ?? "")-\(daemon.generation(.tracks))") { await load() }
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
            Button(fluent("mac_all_folders")) { self.path = nil }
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
                Picker(fluent("source_account"), selection: Binding(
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

extension Kopuz_V1_OutputKind {
    var wireless: Bool {
        switch self {
        case .airPlay, .bluetooth, .cast, .network: true
        default: false
        }
    }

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
    @State private var outputError: String?
    @State private var receiverError: String?
    @State private var retry = 0
    @State private var loadingOutputs = false
    @State private var loadingReceivers = false
    @State private var selecting = false
    @State private var pairing: Kopuz_V1_ExternalDevice?

    private struct Discovery: Equatable {
        let connected: Bool
        let source: String
        let retry: Int
    }

    static let soundSettings = URL(string: "x-apple.systempreferences:com.apple.Sound-Settings.extension")

    var body: some View {
        if daemon.output != nil || daemon.external != nil {
            let discovery = discovery
            Button { open.toggle() } label: { label }
            .buttonStyle(.plain)
            .help(help)
            .accessibilityLabel(fluent("mac_audio_output"))
            .accessibilityValue(deviceName ?? "")
            .popover(isPresented: $open, arrowEdge: .bottom) {
                Group {
                    if let pairing, let api = daemon.api {
                        ReceiverPairing(target: pairing, api: api) { paired in
                            guard self.pairing?.id == pairing.id else { return }
                            self.pairing = nil
                            if paired && isCurrent(discovery) { select(pairing.id, source: discovery.source) }
                        }
                    } else {
                        PopoverContent { outputList }
                    }
                }
                .onDisappear { pairing = nil }
                .onChange(of: discovery) { pairing = nil }
                .padding(16)
                .frame(width: 344)
                .task(id: discovery) { await discover(discovery) }
            }
        }
    }

    private var outputList: some View {
        VStack(alignment: .leading, spacing: 6) {
            Text(fluent("mac_audio_output"))
                .font(.subheadline.weight(.semibold))
                .accessibilityAddTraits(.isHeader)
            if loadingOutputs { ProgressView(fluent("mac_finding_outputs") + "…").controlSize(.small) }
            VStack(alignment: .leading, spacing: 2) {
                let route = outputs.first(where: \.isDefault)
                let current = daemon.output.flatMap { $0.systemDefault ? $0 : nil }
                let name = route?.name ?? current?.name
                outputRow(
                    id: "",
                    title: name.map { fluent("mac_system_default_arg1", ["v1": "\($0)"]) } ?? Strings.label("output_device_system_default", "System Default"),
                    symbol: route?.kind.symbol ?? current?.kind.symbol ?? "hifispeaker"
                )
                ForEach(outputs, id: \.id) { output in
                    outputRow(id: output.id, title: output.name, symbol: output.kind.symbol)
                }
            }
            .disabled(!daemon.connected || daemon.external != nil || preferences.lock(.outputDevice) != nil)
            if daemon.external != nil {
                Text(fluent("mac_local_outputs_apply_when_kopuz_plays"))
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }
            if let outputError {
                failure(outputError)
            }
            let available = receivers.filter { $0.hasOutput || daemon.deviceSource != nil }
            if !available.isEmpty || playingAway || loadingReceivers || receiverError != nil {
                Divider()
                Text(Strings.label("external_play_on", "Play On"))
                    .font(.subheadline.weight(.semibold))
                    .accessibilityAddTraits(.isHeader)
                AudioOutputRow(title: fluent("mac_this_mac"), symbol: "laptopcomputer", selected: !playingAway) {
                    if playingAway { select(nil, source: source) }
                }
                .disabled(selecting)
                if loadingReceivers { ProgressView(fluent("mac_finding_devices") + "…").controlSize(.small) }
                if let receiverError { failure(receiverError) }
                ForEach(available, id: \.id) { receiver in
                    AudioOutputRow(
                        title: receiver.name,
                        symbol: receiver.hasOutput ? receiver.output.symbol : "hifispeaker",
                        detail: receiver.pairing ? fluent("output_pair_required") : receiver.kind,
                        // The player's route is pushed as it changes; the fetched list is seconds old.
                        selected: receiver.hasOutput ? daemon.output?.id == receiver.id : receiver.active
                    ) {
                        if receiver.pairing { pairing = receiver }
                        else { select(receiver.id, source: source) }
                    }
                }
                .disabled(selecting)
            }
            if let url = Self.soundSettings {
                Divider()
                AudioOutputRow(title: fluent("mac_airplay_and_sound_settings") + "…", symbol: "airplayaudio") {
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
            open = false
            if selection.wrappedValue != id {
                // A changed device setting brings the player back once the new output is ready.
                selection.wrappedValue = id
            } else if playingAway {
                select(nil, source: source)
            }
        }
    }

    private func failure(_ text: String) -> some View {
        HStack {
            Text(text).font(.caption).foregroundStyle(.secondary)
            Spacer()
            Button(fluent("retry")) { retry += 1 }.controlSize(.small)
        }
    }

    private var deviceName: String? {
        if let external = daemon.external { return external.hasDevice ? external.device : external.kind }
        return daemon.output?.name
    }

    private var wireless: Bool { daemon.external != nil || daemon.output?.kind.wireless == true }

    private var playingAway: Bool {
        daemon.external != nil
            || receivers.contains { !$0.hasOutput && $0.active }
            || daemon.output.map { $0.id.hasPrefix("airplay:") || $0.id.hasPrefix("cast:") } == true
    }

    private var label: some View {
        HStack(spacing: 4) {
            Image(systemName: daemon.external != nil ? "hifispeaker.fill" : daemon.output?.kind.symbol ?? "hifispeaker")
            if named, wireless, let deviceName {
                Text(deviceName)
                    .font(.caption)
                    .lineLimit(1)
                    .frame(maxWidth: 110)
                    .fixedSize()
            }
        }
        .foregroundStyle(wireless ? AnyShapeStyle(.tint) : AnyShapeStyle(idle))
        .frame(minWidth: 30, minHeight: height)
        .contentShape(.rect)
    }

    private var help: String {
        if let deviceName { return fluent("mac_playing_on_arg1", ["v1": "\(deviceName)"]) }
        return fluent("mac_audio_output")
    }

    private var source: String {
        daemon.deviceSource ?? daemon.activeSource?.id ?? ""
    }

    private var discovery: Discovery {
        Discovery(connected: daemon.connected, source: source, retry: retry)
    }

    private func isCurrent(_ request: Discovery) -> Bool {
        open && !Task.isCancelled && request == discovery
    }

    private func discover(_ request: Discovery) async {
        guard isCurrent(request) else { return }
        receivers = []
        receiverError = nil
        outputError = nil
        loadingOutputs = request.connected
        loadingReceivers = request.connected
        guard request.connected, let api = daemon.api else {
            outputs = []
            outputError = fluent("mac_connecting_to_kopuz") + "…"
            return
        }
        // New receivers can arrive after opening. The popover cancels both reads on dismissal.
        while isCurrent(request) {
            async let local: Void = loadOutputs(api, request: request)
            async let remote: Void = loadReceivers(api, request: request)
            _ = await (local, remote)
            try? await Task.sleep(for: .seconds(5))
        }
    }

    private func loadOutputs(_ api: KopuzClient, request: Discovery) async {
        defer { if isCurrent(request) { loadingOutputs = false } }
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
        defer { if isCurrent(request) { loadingReceivers = false } }
        do {
            let found = try await api.getExternalDevices(.with { $0.sourceID = request.source }).devices
            guard isCurrent(request) else { return }
            receiverError = nil
            receivers = found
        } catch {
            guard isCurrent(request), !Daemon.cancelled(error) else { return }
            receiverError = Daemon.describe(error)
        }
    }

    private func select(_ device: String?, source: String) {
        guard !selecting else { return }
        selecting = true
        Task {
            defer { selecting = false }
            _ = await daemon.perform({ try await $0.selectExternalDevice(.with {
                $0.sourceID = source
                if let device { $0.deviceID = device }
            }) })
            guard open, self.source == source else { return }
            retry += 1
        }
    }
}

/// One full-width keyboard-focusable action in the output popover.
private struct AudioOutputRow: View {
    let title: String
    let symbol: String
    var detail: String?
    var selected = false
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            HStack(spacing: 8) {
                Image(systemName: symbol)
                    .frame(width: 20)
                    .foregroundStyle(.secondary)
                VStack(alignment: .leading, spacing: 2) {
                    Text(title).lineLimit(2)
                    if let detail, !detail.isEmpty {
                        Text(detail).font(.caption).foregroundStyle(.secondary)
                    }
                }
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
        }
        .buttonStyle(.borderless)
        .tint(.primary)
        .accessibilityAddTraits(selected ? .isSelected : [])
    }
}

enum PairingStep: Equatable {
    case start, enter, submit(String), failed(String)

    func request(for id: String) -> Kopuz_V1_PairExternalDeviceRequest? {
        var request = Kopuz_V1_PairExternalDeviceRequest()
        request.deviceID = id
        switch self {
        case .start: break
        case .submit(let code):
            guard !code.isEmpty, code.allSatisfy({ $0.isASCII && $0.isNumber }) else { return nil }
            request.code = code
        case .enter, .failed: return nil
        }
        return request
    }
}

private struct ReceiverPairing: View {
    let target: Kopuz_V1_ExternalDevice
    let api: KopuzClient
    let finish: (Bool) -> Void
    @State private var step = PairingStep.start
    @State private var code = ""
    @FocusState private var focused: Bool

    var body: some View {
        let prompt = fluent("output_pair_prompt", ["device": target.name])
        VStack(alignment: .leading, spacing: 12) {
            Text(prompt).fixedSize(horizontal: false, vertical: true)
            switch step {
            case .start, .submit:
                ProgressView().controlSize(.small).accessibilityLabel(prompt)
            case .enter:
                TextField(prompt, text: $code)
                    .labelsHidden()
                    .focused($focused)
                    .onAppear { focused = true }
                    .onSubmit { if !code.isEmpty { step = .submit(code) } }
                    .onChange(of: code) { code = code.filter { $0.isASCII && $0.isNumber } }
            case .failed(let reason):
                Text(reason).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
            }
            HStack {
                Spacer()
                Button(fluent("cancel"), role: .cancel) { finish(false) }
                    .keyboardShortcut(.cancelAction)
                if case .failed = step {
                    Button(fluent("output_pair_new_code")) { step = .start }
                        .keyboardShortcut(.defaultAction)
                } else {
                    Button(fluent("output_pair")) { step = .submit(code) }
                        .keyboardShortcut(.defaultAction)
                        .disabled(step != .enter || code.isEmpty)
                }
            }
        }
        .task(id: step) {
            guard let request = step.request(for: target.id) else { return }
            do {
                _ = try await api.pairExternalDevice(request)
                guard !Task.isCancelled else { return }
                if request.hasCode { finish(true) }
                else { step = .enter }
            } catch {
                guard !Task.isCancelled else { return }
                code = ""
                step = .failed(Daemon.describe(error))
            }
        }
    }
}

/// An artist's biography and the artists like them, where the source knows them.
struct ArtistAboutView: View {
    @WindowSetting("artists.similar") private var showSimilar = true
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
                    SectionHeading(title: fluent("mac_about_arg1", ["v1": "\(name)"]))
                    Text(about.biography)
                        .foregroundStyle(.secondary)
                        .frame(maxWidth: 720, alignment: .leading)
                        .lineLimit(expanded ? nil : 4)
                        .textSelection(.enabled)
                        .fixedSize(horizontal: false, vertical: true)
                    HStack {
                        Button(expanded ? fluent("mac_less") : fluent("mac_more")) { withAnimation { expanded.toggle() } }
                            .buttonStyle(.link)
                        if about.hasLink, let url = URL(string: about.link) {
                            Link(fluent("mac_read_more"), destination: url)
                        }
                    }
                }
                .padding(.horizontal, 28)
            }
            let others = similar.isEmpty ? (about?.similar ?? []) : similar
            if showSimilar, !others.isEmpty {
                VStack(alignment: .leading, spacing: 10) {
                    SectionHeading(title: Strings.label("similar_artists", "Similar Artists"))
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
        }
        .task(id: showSimilar ? name : nil) {
            guard showSimilar, let api = daemon.api else { similar = []; return }
            similar = (try? await api.getSimilarArtists(.with { $0.name = name }))?.artists ?? []
        }
    }
}

private struct FlowChips: View {
    let names: [String]
    let open: (Int) -> Void

    var body: some View {
        ScrollView(.horizontal) {
            LazyHStack(spacing: 8) {
                ForEach(Array(names.prefix(20).enumerated()), id: \.offset) { index, name in
                    Button(name) { open(index) }
                        .glassButton()
                        .buttonBorderShape(.capsule)
                }
            }
        }
        .shelfOverflow()
    }
}
