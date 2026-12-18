import Charts
import KopuzProto
import SwiftUI

typealias Station = Kopuz_V1_RadioStationInfo

extension Station {
    func matches(_ text: String) -> Bool {
        guard !text.isEmpty else { return true }
        return ([fluentIfKey(name), fluentIfKey(description_p)] + tags + streams.map { fluentIfKey($0.name) })
            .contains { $0.localizedCaseInsensitiveContains(text) }
    }
}

private struct RadioRowID: Hashable {
    enum Group { case pinned, server, directory }
    let group: Group
    let station: String
}

struct RadioPage: View {
    private var daemon: Daemon { .shared }
    @State private var stations: [Station] = []
    @State private var results: [Station] = []
    @State private var query = ""
    @State private var listError: String?
    @State private var searchError: String?
    @State private var previousQuery: String?
    @State private var fetching = true
    @State private var reload = 0
    @State private var retry = 0
    @State private var pending: [String: Bool] = [:]
    @FocusState private var focused: RadioRowID?

    private var text: String { query.trimmingCharacters(in: .whitespacesAndNewlines) }
    private var stale: Bool { fetching || text != previousQuery }

    var body: some View {
        let saved = stations.filter(\.pinned)
        let pinned = saved.filter { $0.matches(text) }
        let server = stations.filter { $0.fromSource && !$0.pinned && $0.matches(text) }
        let order = ids(pinned, .pinned) + ids(server, .server) + (stale ? [] : ids(results, .directory))
        ScrollViewReader { reader in
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 16) {
                    PageHeader(title: fluent("radio")) {
                        SearchField(text: $query, focus: false, prompt: fluent("radio_search_stations")) { command in
                            guard command == #selector(NSResponder.moveDown(_:)), let first = order.first else { return false }
                            move(to: first, reader: reader)
                            return true
                        }
                        .frame(maxWidth: 250)
                    }
                    if !saved.isEmpty || listError != nil {
                        HStack {
                            SectionHeading(verbatim: fluent("radio_selected"))
                            if pinned.isEmpty && !saved.isEmpty {
                                Text(fluent("radio_selected_hidden", ["count": String(saved.count)]))
                                    .foregroundStyle(.secondary)
                            }
                        }.padding(.horizontal, 28)
                        if let listError { failure(listError) { reload += 1 } }
                        rows(pinned, .pinned)
                    }
                    if !server.isEmpty {
                        SectionHeading(verbatim: fluent("radio_from_server")).padding(.horizontal, 28)
                        rows(server, .server)
                    }
                    directoryHeading
                    if let searchError, !stale {
                        failure(searchError) { retry += 1 }
                    } else if results.isEmpty {
                        if stale {
                            ProgressView(fluent("mac_loading_stations") + "…").frame(maxWidth: .infinity, minHeight: 140)
                        } else {
                            ContentUnavailableView {
                                Label(text.isEmpty ? fluent("mac_no_stations") : fluent("mac_no_stations_match"), systemImage: "radio")
                            } actions: {
                                if text.isEmpty { Button(fluent("retry")) { retry += 1 } }
                                else { Button(Strings.label("discover_clear_search", "Clear Search")) { query = "" } }
                            }
                        }
                    } else {
                        rows(results, .directory)
                            .disabled(stale)
                            .opacity(stale ? 0.5 : 1)
                    }
                }
                .padding(.bottom, 24)
            }
            .onKeyPress(keys: [.upArrow, .downArrow]) { press in
                guard let focused, let index = order.firstIndex(of: focused) else { return .ignored }
                let next = index + (press.key == .downArrow ? 1 : -1)
                if order.indices.contains(next) { move(to: order[next], reader: reader) }
                return .handled
            }
        }
        .navigationTitle(fluent("radio"))
        .task(id: "\(daemon.activeSource?.id ?? "")-\(daemon.generation(.servers))-\(daemon.generation(.stations))-\(reload)") {
            guard let api = daemon.api else { return }
            do {
                let fresh = try await api.getRadioStations(.init()).stations
                guard !Task.isCancelled else { return }
                stations = fresh
                listError = nil
            } catch { if !Task.isCancelled { listError = Daemon.describe(error) } }
        }
        .task(id: "\(retry)-\(text)") { await search(text) }
    }

    private func ids(_ stations: [Station], _ group: RadioRowID.Group) -> [RadioRowID] {
        stations.compactMap { $0.streams.isEmpty ? nil : RadioRowID(group: group, station: $0.id) }
    }

    private func move(to row: RadioRowID, reader: ScrollViewProxy) {
        reader.scrollTo(row)
        Task { @MainActor in
            await Task.yield()
            focused = row
        }
    }

    private var directoryHeading: some View {
        HStack {
            SectionHeading(verbatim: fluent(text.isEmpty ? "radio_top_stations" : "radio_search_results"))
            if results.count == 60 { Text(fluent("radio_showing_top", ["count": "60"])).foregroundStyle(.secondary) }
            if stale && !results.isEmpty { ProgressView().controlSize(.small) }
            Spacer()
            Text(fluent("radio_powered_by")).font(.caption).foregroundStyle(.secondary)
        }
        .padding(.horizontal, 28)
    }

    private func failure(_ text: String, retry: @escaping () -> Void) -> some View {
        HStack {
            Label(text, systemImage: "exclamationmark.triangle").foregroundStyle(.secondary)
            Button(fluent("retry"), action: retry)
        }
        .padding(.horizontal, 28)
    }

    private func rows(_ list: [Station], _ group: RadioRowID.Group) -> some View {
        ForEach(list, id: \.id) { station in
            let id = RadioRowID(group: group, station: station.id)
            let pinned = pending[station.id] ?? stations.contains { $0.id == station.id && $0.pinned }
            StationCard(station: station, id: id, focus: $focused, pinned: pinned) {
                toggle(station.id, to: !pinned)
            }
            .padding(.horizontal, 28)
            .id(id)
        }
    }

    private func search(_ query: String) async {
        guard let api = daemon.api else { return }
        fetching = true
        defer {
            if !Task.isCancelled {
                previousQuery = query
                fetching = false
            }
        }
        do {
            if !query.isEmpty { try await Task.sleep(for: .milliseconds(300)) }
            let answer = try await api.searchRadio(.with { $0.query = query; $0.limit = 60 })
            guard !Task.isCancelled else { return }
            results = Array(answer.stations.prefix(60))
            searchError = nil
        } catch { if !Task.isCancelled { searchError = Daemon.describe(error) } }
    }

    private func toggle(_ id: String, to wanted: Bool) {
        guard pending.updateValue(wanted, forKey: id) == nil else { return }
        Task {
            defer { pending[id] = nil; reload += 1 }
            while let next = pending[id] {
                guard await daemon.perform({ try await $0.pinRadioStation(.with { $0.id = id; $0.pinned = next }) }) != nil else { return }
                if let index = stations.firstIndex(where: { $0.id == id }) {
                    stations[index].pinned = next
                } else if next, var station = results.first(where: { $0.id == id }) {
                    station.pinned = true
                    stations.append(station)
                }
                if pending[id] == next { return }
            }
        }
    }
}

private struct StationCard: View {
    let station: Station
    let id: RadioRowID
    let focus: FocusState<RadioRowID?>.Binding
    let pinned: Bool
    let toggle: () -> Void
    @State private var expanded = false

    private var state: Playback.State { Playback.shared.state(of: .station(station.id)) }
    private var name: String { fluentIfKey(station.name) }
    private var subtitle: String { fluentIfKey(station.description_p) }

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack(spacing: 12) {
                Button(action: firstStream) {
                    HStack(spacing: 12) {
                        icon.frame(width: 56, height: 56).clipShape(.rect(cornerRadius: 8))
                        VStack(alignment: .leading, spacing: 3) {
                            HStack {
                                Text(name).font(.headline).lineLimit(1).help(name)
                                    .foregroundStyle(state == .playing ? AnyShapeStyle(.tint) : AnyShapeStyle(.primary))
                                if state == .loading {
                                    ProgressView().controlSize(.small).help(fluent("radio_connecting"))
                                } else if state == .playing {
                                    Label(fluent("radio_live"), systemImage: "waveform")
                                        .foregroundStyle(.tint).font(.caption.bold())
                                }
                            }
                            if !subtitle.isEmpty {
                                Text(subtitle).font(.callout).lineLimit(2).foregroundStyle(.secondary).help(subtitle)
                            }
                            if !station.tags.isEmpty {
                                Text(station.tags.prefix(2).joined(separator: " · ")).font(.caption)
                                    .lineLimit(1).foregroundStyle(.secondary)
                            }
                        }
                        Spacer(minLength: 0)
                    }
                    .contentShape(.rect)
                }
                .buttonStyle(.plain)
                .disabled(station.streams.isEmpty)
                .focusable()
                .focused(focus, equals: id)
                .onKeyPress(.return) { firstStream(); return .handled }

                if id.group != .server {
                    Button(action: toggle) {
                        Label(fluent(pinned ? "radio_unpin" : "radio_pin"),
                              systemImage: id.group == .pinned && pinned ? "trash" : pinned ? "checkmark" : "plus")
                        .foregroundStyle(pinned && id.group != .pinned ? AnyShapeStyle(.tint) : AnyShapeStyle(.primary))
                    }
                    .labelStyle(.iconOnly)
                    .help(fluent(pinned ? "radio_unpin" : "radio_pin"))
                    .buttonBorderShape(.circle)
                    .glassButton()
                }
            }
            HStack {
                if station.streams.count <= 1 {
                    Button(fluent("play"), systemImage: "play.fill", action: firstStream)
                        .disabled(station.streams.isEmpty)
                        .help(station.streams.isEmpty ? fluent("radio_no_streams") : name)
                } else {
                    if expanded {
                        ViewThatFits(in: .horizontal) {
                            HStack {
                                ForEach(station.streams, id: \.id) { stream in streamButton(stream) }
                            }
                            VStack(alignment: .leading) {
                                ForEach(station.streams, id: \.id) { stream in streamButton(stream) }
                            }
                        }
                    } else {
                        ForEach(station.streams.prefix(station.streams.count == 2 ? 2 : 1), id: \.id) { stream in
                            streamButton(stream)
                        }
                    }
                    if station.streams.count > 2 {
                        let hint = expanded ? fluent("radio_fewer_streams") :
                            fluent("radio_more_streams", ["count": String(station.streams.count)])
                        Button { expanded.toggle() } label: {
                            if expanded { Image(systemName: "chevron.up") }
                            else { Text("+\(station.streams.count - 1)") }
                        }
                        .help(hint)
                        .accessibilityLabel(hint)
                    }
                }
            }
            .glassButton()
            .controlSize(.small)
            .padding(.leading, 68)
        }
        .contextMenu {
            ForEach(station.streams, id: \.id) { stream in streamButton(stream) }
            if id.group != .server {
                Button(fluent(pinned ? "radio_unpin" : "radio_pin"), action: toggle)
            }
        }
    }

    private func streamButton(_ stream: Kopuz_V1_RadioStreamInfo) -> some View {
        let title = stream.name.isEmpty ? fluent("radio_live_stream") : fluentIfKey(stream.name)
        return Button(title, systemImage: "play.fill") { play(stream.id) }
            .lineLimit(1).help(title)
    }

    private func firstStream() {
        guard let stream = station.streams.first else { return }
        Playback.shared.press(.station(station.id)) { play(stream.id) }
    }

    @ViewBuilder
    private var icon: some View {
        if station.hasArtwork {
            Artwork(ref: station.artwork, symbol: "dot.radiowaves.left.and.right")
        } else if let url = URL(string: station.icon), url.scheme?.hasPrefix("http") == true {
            AsyncImage(url: url) { image in
                image.resizable().scaledToFill()
            } placeholder: {
                placeholder
            }
        } else {
            placeholder
        }
    }

    private var placeholder: some View {
        ZStack {
            Rectangle().fill(.quaternary)
            Image(systemName: "dot.radiowaves.left.and.right")
                .foregroundStyle(.secondary)
        }
    }

    private func play(_ stream: String) {
        Playback.shared.play(.station(station.id), .station(station.id, stream: stream))
    }
}

/// Every genre in the library as a card; a card opens the genre's songs.
struct GenresPage: View {
    private var daemon: Daemon { .shared }
    private var shell: Shell { .shared }
    @State private var genres: [GenreInfo]?
    @State private var error: String?

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 18) {
                PageHeader(fluent("genres"))
                Loadable(value: genres, error: error, isEmpty: \.isEmpty, empty: (fluent("mac_no_genres"), "guitars")) { genres in
                    LazyVGrid(columns: [GridItem(.adaptive(minimum: 170, maximum: 240), spacing: 18)], alignment: .leading, spacing: 18) {
                        ForEach(genres) { genre in GenreCard(info: genre) }
                    }
                    .padding(.horizontal, 28)
                }
            }
            .padding(.bottom, 24)
        }
        .navigationTitle(fluent("genres"))
        .retryableLoad(id: daemon.generation(.albums)) {
            guard let api = daemon.api else { return }
            do {
                genres = try await GenreInfo.read(api)
                error = nil
            } catch {
                if genres == nil { self.error = Daemon.describe(error) }
            }
        }
    }

    /// A steady hue per genre, so a genre keeps its card from visit to visit.
    static func hue(_ genre: String) -> Double {
        let hash = genre.unicodeScalars.reduce(UInt32(5381)) { ($0 << 5) &+ $0 &+ $1.value }
        return Double(hash % 360) / 360
    }
}

struct GenreCard: View {
    private var daemon: Daemon { .shared }
    private var shell: Shell { .shared }
    let info: GenreInfo
    private var genre: String { info.id }

    var body: some View {
        CategoryCard(title: genre, artwork: info.artwork) { shell.open(.genre(genre)) }
            .contextMenu {
                Button(fluent("play"), systemImage: "play") { play(shuffle: false) }
                Button(fluent("shuffle"), systemImage: "shuffle") { play(shuffle: true) }
            }
    }

    private func play(shuffle: Bool) {
        let name = genre
        let source = daemon.activeSource?.id
        Task {
            guard let songs = await daemon.perform({ try await GenreInfo.songs(name, api: $0) }),
                  !songs.isEmpty, source == daemon.activeSource?.id else { return }
            Playback.shared.play(.songs("genre:\(name)"), tracks: songs, shuffle: shuffle)
        }
    }
}

/// A category as a colored card with its name in the corner, the way Music shows genres and
/// moods.
struct CategoryCard: View {
    let title: String
    var artwork: Kopuz_V1_ArtworkRef?
    let open: () -> Void
    @State private var hovering = false

    var body: some View {
        let hue = GenresPage.hue(title)
        Button(action: open) {
            LinearGradient(
                colors: [
                    Color(hue: hue, saturation: 0.62, brightness: 0.82),
                    Color(hue: (hue + 0.07).truncatingRemainder(dividingBy: 1), saturation: 0.72, brightness: 0.58),
                ],
                startPoint: .topLeading,
                endPoint: .bottomTrailing
            )
            .aspectRatio(16 / 10, contentMode: .fit)
            .overlay(alignment: .topTrailing) {
                if let artwork {
                    Artwork(ref: artwork).cover(radius: 6)
                        .frame(width: 56, height: 56)
                        .padding(10)
                } else {
                    Image(systemName: "music.quarternote.3")
                        .font(.system(size: 44, weight: .semibold))
                        .foregroundStyle(.white.opacity(0.16))
                        .rotationEffect(.degrees(12))
                        .padding(14)
                }
            }
            .overlay(alignment: .bottomLeading) {
                Text(title)
                    .font(.title3.bold())
                    .foregroundStyle(.white)
                    .lineLimit(2)
                    .multilineTextAlignment(.leading)
                    .shadow(color: .black.opacity(0.15), radius: 2, y: 1)
                    .padding(14)
            }
            .brightness(hovering ? -0.06 : 0)
                .clipShape(.rect(cornerRadius: 10, style: .continuous))
                .contentShape(.rect(cornerRadius: 10, style: .continuous))
        }
        .buttonStyle(.plain)
        .scrollQuietHover($hovering)
        .help(title)
    }
}

struct GenrePage: View {
    private var daemon: Daemon { .shared }
    let genre: String
    @State private var tracks: [Track]?
    @State private var error: String?
    @State private var order = GenreOrder()

    private var target: PlayTarget { .songs("genre:\(genre)") }

    var body: some View {
        let displayed = tracks.map(order.apply)
        ScrollView {
            VStack(alignment: .leading, spacing: 18) {
                PageHeader(title: genre) {
                    if let displayed, !displayed.isEmpty {
                        PlayButtons(target: target) {
                            Playback.shared.play(target, tracks: displayed)
                        } shuffle: {
                            Playback.shared.play(target, tracks: displayed, shuffle: true)
                        }
                    }
                }
                Loadable(value: displayed, error: error, isEmpty: \.isEmpty, empty: (fluent("mac_no_songs"), "music.note")) { songs in
                    HStack {
                        Text(counted(songs.count, .song)).foregroundStyle(.secondary)
                        Spacer()
                        ViewThatFits(in: .horizontal) {
                            HStack(spacing: 18) {
                                ForEach(GenreOrder.Column.allCases, id: \.self) { column in
                                    Button { order.cycle(column) } label: {
                                        HStack(spacing: 4) {
                                            Text(column.displayName)
                                            if order.column == column {
                                                Image(systemName: order.descending ? "chevron.down" : "chevron.up")
                                            }
                                        }
                                    }
                                    .accessibilityValue(order.column == column ? (order.descending ? fluent("sort_descending") : fluent("sort_ascending")) : fluent("mac_unsorted"))
                                }
                            }
                            .buttonStyle(.borderless)
                            .fixedSize()
                            Color.clear.frame(width: 0, height: 0)
                        }
                    }
                    .padding(.horizontal, 28)
                    TrackRows(tracks: songs, deletable: true) { Playback.shared.play(row: $0, of: songs, in: target) }
                        .padding(.horizontal, 18)
                }
            }
            .padding(.bottom, 24)
        }
        .trackSelection(displayed, deletable: daemon.capabilities.deleteFromDisk) { row in
            if let displayed { Playback.shared.play(row: row, of: displayed, in: target) }
        }
        .navigationTitle(genre)
        .retryableLoad(id: "\(genre)|\(daemon.generation(.tracks))|\(daemon.generation(.albums))") {
            guard let api = daemon.api else { return }
            do {
                let songs = try await GenreInfo.songs(genre, api: api)
                guard !Task.isCancelled else { return }
                tracks = songs
                error = nil
            } catch {
                if !Task.isCancelled { tracks = nil; self.error = Daemon.describe(error) }
            }
        }
    }
}

struct ListeningBucket: Identifiable {
    let id: Int64
    var plays: UInt64 = 0

    static func grouped(_ rows: [Kopuz_V1_DayPlays], days: UInt32,
                        today: Int64 = Int64(Date.now.timeIntervalSince1970 / 86_400)) -> [Self] {
        guard days != 1, !rows.isEmpty else { return [] }
        let start = days == 0 ? rows.map(\.day).min() ?? today : today - Int64(days) + 1
        let first = min(today, max(0, start))
        let width = (today - first + 60) / 60
        var result = stride(from: first, through: today, by: Int(width)).map { Self(id: $0) }
        for row in rows where (first...today).contains(row.day) {
            result[Int((row.day - first) / width)].plays += UInt64(row.plays)
        }
        return result
    }
}

private struct ListeningChart: View {
    let bars: [ListeningBucket]

    var body: some View {
        let stub = Double(bars.map(\.plays).max() ?? 1) / 70
        Chart(bars) { bar in
            BarMark(
                x: .value(fluent("mac_day"), Date(timeIntervalSince1970: TimeInterval(bar.id) * 86_400 + 43_200)),
                y: .value(fluent("plays"), bar.plays == 0 ? stub : Double(bar.plays))
            )
            .foregroundStyle(bar.plays == 0 ? Color.secondary.opacity(0.5) : Color.accentColor)
            .cornerRadius(2)
            .accessibilityValue(Text(counted(bar.plays, .play)))
        }
        .chartYAxis { AxisMarks(position: .leading) }
        .frame(height: 180)
        .padding(.horizontal, 28)
        .accessibilityLabel(fluent("mac_listening_history"))
    }
}

/// What you have listened to over a period: totals, plays per day, and the top songs, artists
/// and albums.
struct StatsPage: View {
    private var daemon: Daemon { .shared }
    @State private var days: UInt32 = 30
    @State private var stats: Kopuz_V1_ListeningStats?
    @State private var error: String?
    @State private var retry = 0

    var body: some View {
        let show = Shell.shared.showsStatistics
        GeometryReader { geometry in
            VStack(alignment: .leading, spacing: 8) {
                PageHeader(title: fluent("mac_listening")) {
                    Button(show ? fluent("mac_hide_statistics") : fluent("mac_show_statistics"), systemImage: show ? "chevron.up" : "chevron.down") {
                        Shell.shared.showsStatistics.toggle()
                    }.labelStyle(.iconOnly)
                    ViewThatFits(in: .horizontal) {
                        period.pickerStyle(.segmented).fixedSize()
                        period.pickerStyle(.menu).fixedSize()
                    }
                }
                if show, let error {
                    HStack {
                        Text(error).foregroundStyle(.secondary).lineLimit(2)
                        Button(fluent("retry")) { retry += 1 }
                    }.padding(.horizontal, 28)
                } else if show {
                    ScrollView { statistics.padding(.vertical, 12) }
                        .playingPaneEdges(fade: 12) { EmptyView() }
                        .frame(maxHeight: geometry.size.height * 0.4)
                }
                SongsTable(.listening)
            }
        }
        .uncappedPage()
        .navigationTitle(fluent("mac_listening"))
        .task(id: "\(show)-\(days)-\(daemon.generation(.recents))-\(retry)") {
            guard show, let api = daemon.api else { return }
            error = nil
            do {
                let result = try await api.getListeningStats(.with { if days > 0 { $0.days = days } })
                guard !Task.isCancelled else { return }
                stats = result
            } catch {
                if !Task.isCancelled { self.error = Daemon.describe(error) }
            }
        }
    }

    private var period: some View {
        Picker(fluent("mac_period"), selection: $days) {
            Text(fluent("listening_day")).tag(UInt32(1))
            Text(fluent("mac_week")).tag(UInt32(7))
            Text(fluent("mac_month")).tag(UInt32(30))
            Text(fluent("listening_year")).tag(UInt32(365))
            Text(Strings.label("listening_all_time", "All Time")).tag(UInt32(0))
        }
        .labelsHidden()
    }

    private var statistics: some View {
        Loadable(value: stats, error: nil, isEmpty: { $0.plays == 0 }, empty: (fluent("mac_nothing_played_yet"), "chart.bar")) { stats in
            VStack(alignment: .leading, spacing: 28) {
                LazyVGrid(columns: [GridItem(.adaptive(minimum: 180), spacing: 12)], spacing: 12) {
                    figure(fluent("plays"), "\(stats.plays)", "play.circle")
                    figure(fluent("mac_listening_time"), Duration.seconds(Int64(stats.seconds)).formatted(.units(allowed: [.days, .hours, .minutes], width: .abbreviated, maximumUnitCount: 2).locale(Strings.locale)), "clock")
                    figure(fluent("artists"), "\(stats.artists.count)", "music.microphone")
                }
                .padding(.horizontal, 28)
                let bars = ListeningBucket.grouped(stats.days, days: days)
                if !bars.isEmpty { ListeningChart(bars: bars) }
                LazyVGrid(columns: [GridItem(.adaptive(minimum: 260), spacing: 28, alignment: .top)], alignment: .leading, spacing: 34) {
                    ranking(fluent("mac_top_songs"), stats.tracks.prefix(10).map { ($0.title, $0.artist, $0.plays) })
                    ranking(fluent("top_artists"), stats.artists.prefix(10).map { ($0.name, $0.detail, $0.plays) })
                    ranking(Strings.label("listening_top_albums", "Top Albums"), stats.albums.prefix(10).map { ($0.name, $0.detail, $0.plays) })
                }
                .padding(.horizontal, 28)
            }
            .padding(.bottom, 24)
        }
    }

    private func figure(_ title: String, _ value: String, _ symbol: String) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            Label(title, systemImage: symbol)
                .font(.subheadline)
                .foregroundStyle(.secondary)
            Text(value)
                .font(.title.bold())
                .monospacedDigit()
        }
        .padding(16)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(.quinary, in: .rect(cornerRadius: 12, style: .continuous))
    }

    private func ranking(_ title: String, _ rows: [(String, String, UInt32)]) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(title)
                .font(.title3.bold())
                .padding(.bottom, 6)
            ForEach(Array(rows.enumerated()), id: \.offset) { index, row in
                HStack(spacing: 10) {
                    Text("\(index + 1)")
                        .font(.callout.monospacedDigit())
                        .foregroundStyle(.secondary)
                        .frame(width: 20, alignment: .trailing)
                    VStack(alignment: .leading, spacing: 1) {
                        Text(row.0).lineLimit(1)
                        if !row.1.isEmpty {
                            Text(row.1)
                                .font(.callout)
                                .foregroundStyle(.secondary)
                                .lineLimit(1)
                        }
                    }
                    Spacer(minLength: 4)
                    Text(counted(row.2, .play))
                        .font(.callout.monospacedDigit())
                        .foregroundStyle(.secondary)
                }
                .padding(.vertical, 4)
                .overlay(alignment: .bottom) {
                    if index < rows.count - 1 {
                        Divider().padding(.leading, 30)
                    }
                }
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }
}
