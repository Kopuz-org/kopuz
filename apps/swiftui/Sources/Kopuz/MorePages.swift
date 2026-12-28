import Charts
import KopuzProto
import SwiftUI

typealias Station = Kopuz_V1_RadioStationInfo

// MARK: - Radio Page

/// Internet and source radio: pinned stations first, then everything the registries list, with
/// a search across them.
struct RadioPage: View {
    private var daemon: Daemon { .shared }
    @State private var stations: [Station]?
    @State private var results: [Station]?
    @State private var searchFailed = false
    @State private var searching = false
    @State private var query = ""
    @State private var error: String?
    @State private var attempt = 0
    @State private var searchAttempt = 0

    var body: some View {
        let trimmed = query.trimmingCharacters(in: .whitespacesAndNewlines)
        Color.clear
            .overlay {
                ScrollView {
                    VStack(alignment: .leading, spacing: 28) {
                        PageHeader(verbatim: fluent("radio")) {
                            HStack(spacing: 8) {
                                if searching {
                                    ProgressView().controlSize(.small)
                                }
                                InlineSearchField(placeholder: "Search Stations", text: $query)
                                    .frame(minWidth: 160, maxWidth: 240)
                            }
                        }
                        if !trimmed.isEmpty {
                            if searchFailed && results == nil {
                                ContentUnavailableView {
                                    Label("Couldn't Search Stations", systemImage: "exclamationmark.triangle")
                                } actions: {
                                    Button("Try Again") {
                                        searchFailed = false
                                        searchAttempt += 1
                                    }
                                }
                                .frame(maxWidth: .infinity, minHeight: 280)
                            } else if let results {
                                if results.isEmpty && !searching {
                                    ContentUnavailableView.search(text: trimmed)
                                        .frame(maxWidth: .infinity, minHeight: 280)
                                } else if !results.isEmpty {
                                    section("Results", results)
                                }
                            } else {
                                ProgressView()
                                    .frame(maxWidth: .infinity, minHeight: 280)
                            }
                        } else {
                            Loadable(
                                value: stations,
                                error: error,
                                isEmpty: \.isEmpty,
                                empty: ("No Stations", "dot.radiowaves.left.and.right"),
                                retry: {
                                    error = nil
                                    attempt += 1
                                }
                            ) { stations in
                                let pinned = stations.filter(\.pinned)
                                if !pinned.isEmpty { section("Pinned", pinned) }
                                let source = stations.filter { $0.fromSource && !$0.pinned }
                                if !source.isEmpty { section("From Your Source", source) }
                                let rest = stations.filter { !$0.fromSource && !$0.pinned }
                                if !rest.isEmpty { section("Stations", rest) }
                            }
                        }
                    }
                    .padding(.bottom, 24)
                }
            }
            .navigationTitle(fluent("radio"))
            .task(id: "\(daemon.generation(.stations))|\(attempt)") { await load() }
            .task(id: "\(query)|\(searchAttempt)") {
                let text = query.trimmingCharacters(in: .whitespacesAndNewlines)
                guard !text.isEmpty else {
                    results = nil
                    searchFailed = false
                    searching = false
                    return
                }
                searchFailed = false
                try? await Task.sleep(for: .milliseconds(250))
                guard !Task.isCancelled else { return }
                searching = true
                defer { searching = false }
                let answer = await daemon.perform { try await $0.searchRadio(.with {
                    $0.query = text
                    $0.limit = 60
                }) }
                guard !Task.isCancelled else { return }
                if let answer {
                    results = answer.stations
                    searchFailed = false
                } else {
                    results = nil
                    searchFailed = true
                }
            }
    }

    private func section(_ title: LocalizedStringKey, _ stations: [Station]) -> some View {
        VStack(alignment: .leading, spacing: 10) {
            SectionHeader(title: title)
                .padding(.horizontal, 28)
            LazyVGrid(columns: [GridItem(.adaptive(minimum: 260), spacing: 12)], spacing: 12) {
                ForEach(stations, id: \.id) { station in
                    StationCard(station: station) { await load() }
                }
            }
            .padding(.horizontal, 28)
        }
    }

    private func load() async {
        guard let api = daemon.api else { return }
        do {
            let loaded = try await api.getRadioStations(.init()).stations
            stations = loaded
            let pinned = Set(loaded.filter(\.pinned).map(\.id))
            results = results?.map { station in
                var station = station
                station.pinned = pinned.contains(station.id)
                return station
            }
            error = nil
        } catch {
            if !Task.isCancelled, !Daemon.cancelled(error), stations == nil {
                self.error = Daemon.describe(error)
            }
        }
    }
}

private struct StationCard: View {
    private var daemon: Daemon { .shared }
    let station: Station
    var changed: () async -> Void

    @Environment(\.themeColors) private var colors
    @Environment(\.accessibilityReduceMotion) private var accessibilityReduceMotion
    @State private var hovering = false

    private var state: Playback.State { Playback.shared.state(of: .station(station.id)) }
    private var reduceMotion: Bool { Preferences.shared.config.reduceAnimations || accessibilityReduceMotion }

    private var subtitle: String {
        station.description_p.isEmpty
            ? station.tags.prefix(3).joined(separator: ", ")
            : fluentIfKey(station.description_p)
    }

    var body: some View {
        let currentState = state
        let active = currentState == .playing || currentState == .paused
        Button {
            Playback.shared.press(.station(station.id)) { play(station.streams.first?.id ?? "") }
        } label: {
            HStack(spacing: 12) {
                icon
                VStack(alignment: .leading, spacing: 2) {
                    Text(station.name)
                        .fontWeight(.medium)
                        .foregroundStyle(active ? colors["accent-soft"] ?? .accentColor : colors["text"] ?? .primary)
                        .lineLimit(1)
                    if !subtitle.isEmpty {
                        Text(subtitle)
                            .font(.caption)
                            .foregroundStyle(colors["text-muted"] ?? .secondary)
                            .lineLimit(2)
                    }
                }
                Spacer(minLength: 0)
                Group {
                    if currentState == .loading {
                        PlayGlyph(state: .loading)
                            .foregroundStyle(.tint)
                    } else if currentState != .idle {
                        Image(systemName: "waveform")
                            .symbolEffect(.variableColor.iterative, isActive: currentState == .playing && !reduceMotion)
                            .foregroundStyle(.tint)
                    }
                }
                .frame(width: 20)
            }
            .padding(10)
            .frame(maxWidth: .infinity, minHeight: 72, maxHeight: .infinity, alignment: .leading)
            .contentCard(radius: 12, hovered: hovering)
        }
        .buttonStyle(TilePressStyle())
        .scrollQuietHover($hovering)
        .onDisappear { hovering = false }
        .contextMenu {
            if station.streams.count > 1 {
                ForEach(station.streams, id: \.id) { stream in
                    Button("Play \(stream.name)") { play(stream.id) }
                }
            } else {
                Button("Play", systemImage: "play") { play(station.streams.first?.id ?? "") }
            }
            Divider()
            Button(station.pinned ? "Unpin" : "Pin", systemImage: station.pinned ? "pin.slash" : "pin") {
                Task {
                    _ = await daemon.perform { [station] in try await $0.pinRadioStation(.with {
                        $0.id = station.id
                        $0.pinned = !station.pinned
                    }) }
                    await changed()
                }
            }
        }
        .accessibilityElement(children: .combine)
        .accessibilityAddTraits(.isButton)
        .accessibilityValue(accessibilityStatus(for: currentState))
        .accessibilityAction {
            Playback.shared.press(.station(station.id)) { play(station.streams.first?.id ?? "") }
        }
    }

    private func accessibilityStatus(for state: Playback.State) -> String {
        var parts: [String] = []
        switch state {
        case .playing: parts.append(String(localized: "Playing"))
        case .paused: parts.append(String(localized: "Paused"))
        case .loading: parts.append(String(localized: "Loading"))
        case .idle: break
        }
        if station.pinned { parts.append(String(localized: "Pinned")) }
        return parts.joined(separator: ", ")
    }

    @ViewBuilder
    private var icon: some View {
        if station.hasArtwork {
            Artwork(ref: station.artwork, symbol: "dot.radiowaves.left.and.right", size: 52)
                .cover(52, radius: 8)
        } else if let url = URL(string: station.icon), url.scheme?.hasPrefix("http") == true {
            Artwork(url: url, symbol: "dot.radiowaves.left.and.right", size: 52)
                .cover(52, radius: 8)
        } else {
            Artwork(ref: nil, symbol: "dot.radiowaves.left.and.right", size: 52)
                .cover(52, radius: 8)
        }
    }

    private func play(_ stream: String) {
        Playback.shared.play(.station(station.id), .station(station.id, stream: stream))
    }
}

// MARK: - Genres

/// Every genre in the library as a curated low-contrast-safe card; clicking opens its songs.
struct GenresPage: View {
    private var daemon: Daemon { .shared }
    @State private var genres: [String]?
    @State private var error: String?
    @State private var attempt = 0

    var body: some View {
        Color.clear
            .overlay {
                ScrollView {
                    VStack(alignment: .leading, spacing: 14) {
                        PageHeader(verbatim: fluent("genres")) {
                            if let genres, !genres.isEmpty {
                                Text(counted(genres.count, "genre"))
                                    .foregroundStyle(.secondary)
                            }
                        }
                        Loadable(
                            value: genres,
                            error: error,
                            isEmpty: \.isEmpty,
                            empty: ("No Genres", "guitars"),
                            retry: {
                                error = nil
                                attempt += 1
                            }
                        ) { genres in
                            LazyVGrid(columns: [GridItem(.adaptive(minimum: 170, maximum: 240), spacing: 18)], alignment: .leading, spacing: 18) {
                                ForEach(genres, id: \.self) { genre in
                                    GenreCard(genre: genre)
                                }
                            }
                            .padding(.horizontal, 28)
                        }
                    }
                    .padding(.bottom, 24)
                }
            }
            .navigationTitle(fluent("genres"))
            .onChange(of: daemon.activeSource?.id) {
                genres = nil
                error = nil
            }
            .task(id: "\(daemon.activeSource?.id ?? "")|\(daemon.generation(.tracks))|\(attempt)") {
                guard let api = daemon.api else { return }
                do {
                    genres = try await api.getGenres(.init()).genres.filter { !$0.trimmingCharacters(in: .whitespaces).isEmpty }
                    error = nil
                } catch {
                    if !Task.isCancelled, !Daemon.cancelled(error), genres == nil {
                        self.error = Daemon.describe(error)
                    }
                }
            }
    }
}

private struct GenreCard: View {
    private var shell: Shell { .shared }
    let genre: String

    var body: some View {
        CategoryCard(title: genre) { shell.open(.genre(genre)) }
            .contextMenu {
                Button("Play", systemImage: "play") { Playback.shared.play(.genre(genre)) }
                Button("Shuffle", systemImage: "shuffle") { Playback.shared.play(.genre(genre), shuffle: true) }
            }
    }
}

/// A category card with curated deep tones guaranteeing WCAG AA contrast for white labels, without
/// tilted watermarks, shadows, or unconditional tooltips.
struct CategoryCard: View {
    let title: String
    let open: () -> Void

    // Curated deep macOS tones (luminance <= 0.16) so white text always meets >= 4.5:1 contrast.
    private static let palette: [(Color, Color)] = [
        (Color(red: 0.24, green: 0.31, blue: 0.52), Color(red: 0.16, green: 0.21, blue: 0.38)), // slate blue
        (Color(red: 0.45, green: 0.22, blue: 0.34), Color(red: 0.32, green: 0.14, blue: 0.24)), // plum
        (Color(red: 0.16, green: 0.39, blue: 0.42), Color(red: 0.11, green: 0.27, blue: 0.31)), // deep teal
        (Color(red: 0.50, green: 0.26, blue: 0.20), Color(red: 0.36, green: 0.17, blue: 0.13)), // terracotta
        (Color(red: 0.24, green: 0.40, blue: 0.28), Color(red: 0.16, green: 0.28, blue: 0.19)), // forest
        (Color(red: 0.35, green: 0.26, blue: 0.50), Color(red: 0.24, green: 0.17, blue: 0.37)), // indigo
        (Color(red: 0.48, green: 0.32, blue: 0.16), Color(red: 0.35, green: 0.22, blue: 0.10)), // umber
        (Color(red: 0.20, green: 0.34, blue: 0.48), Color(red: 0.13, green: 0.23, blue: 0.34)), // steel
        (Color(red: 0.46, green: 0.20, blue: 0.25), Color(red: 0.33, green: 0.13, blue: 0.17)), // crimson
        (Color(red: 0.28, green: 0.38, blue: 0.22), Color(red: 0.19, green: 0.27, blue: 0.14)), // moss
        (Color(red: 0.39, green: 0.24, blue: 0.44), Color(red: 0.27, green: 0.16, blue: 0.32)), // amethyst
        (Color(red: 0.27, green: 0.31, blue: 0.36), Color(red: 0.19, green: 0.22, blue: 0.26)), // graphite
    ]

    private static func swatch(for title: String) -> (Color, Color) {
        let hash = title.unicodeScalars.reduce(UInt32(5381)) { ($0 << 5) &+ $0 &+ $1.value }
        return palette[Int(hash % UInt32(palette.count))]
    }

    var body: some View {
        let pair = Self.swatch(for: title)
        Button(action: open) {
            LinearGradient(colors: [pair.0, pair.1], startPoint: .topLeading, endPoint: .bottomTrailing)
                .aspectRatio(16 / 10, contentMode: .fit)
                .overlay(alignment: .bottomLeading) {
                    Text(title)
                        .font(.title3.weight(.semibold))
                        .foregroundStyle(.white)
                        .lineLimit(2)
                        .multilineTextAlignment(.leading)
                        .padding(14)
                }
                .clipShape(.rect(cornerRadius: 10, style: .continuous))
                .overlay {
                    RoundedRectangle(cornerRadius: 10, style: .continuous)
                        .strokeBorder(.white.opacity(0.08), lineWidth: 0.5)
                }
                .contentShape(.rect(cornerRadius: 10, style: .continuous))
        }
        .buttonStyle(TilePressStyle())
    }
}

struct GenrePage: View {
    private var daemon: Daemon { .shared }
    private nonisolated static let pageSize: UInt32 = 150
    let genre: String

    @State private var tracks: [Track]?
    @State private var total: UInt32 = 0
    @State private var loadingMore = false
    @State private var error: String?
    @State private var attempt = 0

    private var hasMore: Bool {
        guard let tracks else { return false }
        return tracks.count < Int(total)
    }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 14) {
                VStack(alignment: .leading, spacing: 4) {
                    PageHeader(verbatim: genre) {
                        PlayButtons(target: .genre(genre)) {
                            Playback.shared.play(.genre(genre))
                        } shuffle: {
                            Playback.shared.play(.genre(genre), shuffle: true)
                        }
                        .disabled(tracks?.isEmpty ?? true)
                    }
                    if let tracks, !tracks.isEmpty {
                        Text(counted(max(total, UInt32(tracks.count)), "song"))
                            .font(.callout)
                            .foregroundStyle(.secondary)
                            .monospacedDigit()
                            .padding(.horizontal, 28)
                    }
                }
                Loadable(
                    value: tracks,
                    error: error,
                    isEmpty: \.isEmpty,
                    empty: ("No Songs", "music.note"),
                    retry: {
                        error = nil
                        attempt += 1
                    }
                ) { tracks in
                    TrackRows(
                        tracks: tracks,
                        separators: true,
                        deletable: daemon.capabilities.deleteFromDisk
                    ) {
                        Playback.shared.play(row: $0, of: tracks, from: .genre(genre))
                    }
                    .padding(.horizontal, 18)

                    if hasMore {
                        ProgressView()
                            .controlSize(.small)
                            .frame(maxWidth: .infinity)
                            .padding(.vertical, 14)
                            .whileVisible("genre-\(genre)-\(tracks.count)") {
                                await loadMore()
                            }
                    }
                }
            }
            .padding(.bottom, 24)
        }
        .navigationTitle(genre)
        .onChange(of: daemon.activeSource?.id) {
            tracks = nil
            total = 0
            error = nil
        }
        .task(id: "\(genre)-\(daemon.activeSource?.id ?? "")-\(daemon.generation(.tracks))-\(attempt)") {
            await loadInitial()
        }
    }

    private func loadInitial() async {
        guard let api = daemon.api else { return }
        do {
            let answer = try await api.getGenreTracks(.with {
                $0.genre = genre
                $0.page.offset = 0
                $0.page.limit = Self.pageSize
            })
            guard !Task.isCancelled else { return }
            tracks = answer.items
            total = answer.total
            error = nil
        } catch {
            if !Task.isCancelled, !Daemon.cancelled(error), tracks == nil {
                self.error = Daemon.describe(error)
            }
        }
    }

    private func loadMore() async {
        guard !loadingMore, hasMore, let current = tracks, let api = daemon.api else { return }
        loadingMore = true
        defer { loadingMore = false }
        do {
            let answer = try await api.getGenreTracks(.with {
                $0.genre = genre
                $0.page.offset = UInt32(current.count)
                $0.page.limit = Self.pageSize
            })
            guard !Task.isCancelled else { return }
            total = answer.total
            let seen = Set(current.map(\.key))
            let fresh = answer.items.filter { !seen.contains($0.key) }
            if fresh.isEmpty {
                total = UInt32(current.count)
            } else {
                tracks = current + fresh
            }
        } catch {
            if !Task.isCancelled, !Daemon.cancelled(error) {
                daemon.raise(Notice(level: .error, text: Daemon.describe(error)))
            }
        }
    }
}

// MARK: - Listening Stats

/// What you have listened to over a period: totals, plays per day, and interactive top songs,
/// artists, and albums.
struct StatsPage: View {
    private var daemon: Daemon { .shared }
    private var shell: Shell { .shared }

    private struct DayPoint: Identifiable {
        let id: Int64
        let date: Date
        let plays: UInt32
    }

    @State private var days: UInt32 = 30
    @State private var stats: Kopuz_V1_ListeningStats?
    @State private var chartDays: [DayPoint] = []
    @State private var activeDays = 0
    @State private var selectedDate: Date?
    @State private var loading = false
    @State private var error: String?
    @State private var attempt = 0

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 28) {
                PageHeader(title: "Listening") {
                    HStack(spacing: 10) {
                        if loading {
                            ProgressView().controlSize(.small)
                        }
                        ViewThatFits(in: .horizontal) {
                            periodPicker
                                .pickerStyle(.segmented)
                                .fixedSize()
                            periodPicker
                                .pickerStyle(.menu)
                                .fixedSize()
                        }
                    }
                }
                Loadable(
                    value: stats,
                    error: error,
                    isEmpty: { $0.plays == 0 },
                    empty: ("Nothing Played Yet", "chart.bar"),
                    emptyDescription: "Songs you play in this period show up here.",
                    retry: {
                        error = nil
                        attempt += 1
                    }
                ) { stats in
                    LazyVGrid(columns: [GridItem(.adaptive(minimum: 180), spacing: 12)], spacing: 12) {
                        figure("Plays", stats.plays.formatted(), "play.circle")
                        figure("Listening Time", Self.formatListeningTime(stats.seconds), "clock")
                        if days != 1 && activeDays > 0 {
                            figure("Active Days", activeDays.formatted(), "calendar")
                        }
                    }
                    .padding(.horizontal, 28)

                    if days != 1, chartDays.count > 1 {
                        VStack(alignment: .leading, spacing: 8) {
                            Group {
                                if let hovered = selectedPoint {
                                    Text("\(hovered.date.formatted(date: .abbreviated, time: .omitted)) · \(counted(hovered.plays, "play"))")
                                } else {
                                    Text("Plays per Day")
                                }
                            }
                            .font(.caption.monospacedDigit())
                            .foregroundStyle(.secondary)
                            .lineLimit(1)
                            Chart(chartDays) { point in
                                BarMark(
                                    x: .value("Day", point.date, unit: .day),
                                    y: .value("Plays", point.plays)
                                )
                                .foregroundStyle(selectedPoint?.id == point.id ? AnyShapeStyle(.tint) : AnyShapeStyle(.tint.opacity(0.85)))
                                .cornerRadius(3)
                            }
                            .chartYAxis { AxisMarks(position: .leading) }
                            .chartXSelection(value: $selectedDate)
                            .frame(height: 180)
                            .accessibilityLabel("Plays per day")
                        }
                        .padding(.horizontal, 28)
                    }

                    LazyVGrid(columns: [GridItem(.adaptive(minimum: 260), spacing: 28, alignment: .top)], alignment: .leading, spacing: 34) {
                        if !stats.tracks.isEmpty {
                            ranking(
                                "Top Songs",
                                symbol: "play.fill",
                                rows: Array(stats.tracks.prefix(10)).map { track in
                                    RankingItem(
                                        id: track.key,
                                        title: track.title,
                                        subtitle: track.artist,
                                        plays: track.plays,
                                        action: {
                                            Playback.shared.play(
                                                .track(track.key),
                                                .with { $0.tracks.keys = [track.key] },
                                                at: 0
                                            )
                                        }
                                    )
                                }
                            )
                        }
                        if !stats.artists.isEmpty {
                            ranking(
                                "Top Artists",
                                symbol: "magnifyingglass",
                                rows: Array(stats.artists.prefix(10)).enumerated().map { idx, artist in
                                    RankingItem(
                                        id: "artist-\(idx)-\(artist.name)",
                                        title: artist.name,
                                        subtitle: artist.detail,
                                        plays: artist.plays,
                                        action: { shell.searchFromLink(artist.name) }
                                    )
                                }
                            )
                        }
                        if !stats.albums.isEmpty {
                            ranking(
                                "Top Albums",
                                symbol: "magnifyingglass",
                                rows: Array(stats.albums.prefix(10)).enumerated().map { idx, album in
                                    RankingItem(
                                        id: "album-\(idx)-\(album.name)",
                                        title: album.name,
                                        subtitle: album.detail,
                                        plays: album.plays,
                                        action: { shell.searchFromLink(album.name) }
                                    )
                                }
                            )
                        }
                    }
                    .padding(.horizontal, 28)
                }
            }
            .padding(.bottom, 24)
        }
        .navigationTitle("Listening")
        .onChange(of: daemon.activeSource?.id) {
            stats = nil
            chartDays = []
            activeDays = 0
            selectedDate = nil
            error = nil
        }
        .task(id: "\(days)-\(daemon.activeSource?.id ?? "")-\(daemon.generation(.recents))-\(attempt)") {
            await load()
        }
    }

    private var selectedPoint: DayPoint? {
        guard let selectedDate else { return nil }
        return chartDays.min { abs($0.date.timeIntervalSince(selectedDate)) < abs($1.date.timeIntervalSince(selectedDate)) }
    }

    private func load() async {
        guard let api = daemon.api else { return }
        loading = true
        defer { loading = false }
        do {
            let result = try await api.getListeningStats(.with { if days > 0 { $0.days = days } })
            guard !Task.isCancelled else { return }
            let computedDays = Self.buildDayPoints(result.days)
            stats = result
            chartDays = computedDays
            activeDays = computedDays.filter { $0.plays > 0 }.count
            selectedDate = nil
            error = nil
        } catch {
            guard !Task.isCancelled, !Daemon.cancelled(error) else { return }
            if stats == nil {
                self.error = Daemon.describe(error)
            } else {
                daemon.raise(Notice(level: .error, text: Daemon.describe(error)))
            }
        }
    }

    /// Convert daemon UTC day counts to local-midnight `Date`s once on load instead of inside `Chart`.
    private static func buildDayPoints(_ days: [Kopuz_V1_DayPlays]) -> [DayPoint] {
        var utc = Calendar(identifier: .gregorian)
        utc.timeZone = .gmt
        var local = Calendar(identifier: .gregorian)
        local.timeZone = .current
        return days.map { day in
            let midnight = Date(timeIntervalSince1970: TimeInterval(day.day) * 86400)
            let localDate = local.date(from: utc.dateComponents([.year, .month, .day], from: midnight)) ?? midnight
            return DayPoint(id: day.day, date: localDate, plays: day.plays)
        }
    }

    private var periodPicker: some View {
        Picker("Period", selection: $days) {
            Text(fluent("listening_day")).tag(UInt32(1))
            Text(fluent("listening_week")).tag(UInt32(7))
            Text(fluent("listening_month")).tag(UInt32(30))
            Text(fluent("listening_year")).tag(UInt32(365))
            Text(fluent("listening_all_time")).tag(UInt32(0))
        }
        .labelsHidden()
    }

    private static func formatListeningTime(_ seconds: some BinaryInteger) -> String {
        let total = Int64(seconds)
        let allowed: Set<Duration.UnitsFormatStyle.Unit> = total < 60 ? [.seconds] : [.days, .hours, .minutes]
        return Duration.seconds(total).formatted(
            .units(allowed: allowed, width: .abbreviated, maximumUnitCount: 2)
        )
    }

    private func figure(_ title: LocalizedStringKey, _ value: String, _ symbol: String) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            Label(title, systemImage: symbol)
                .font(.subheadline)
                .foregroundStyle(.secondary)
                .lineLimit(1)
            Text(value)
                .font(.title.bold())
                .monospacedDigit()
                .lineLimit(1)
                .minimumScaleFactor(0.7)
        }
        .padding(16)
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        .contentCard(radius: 12)
    }

    private struct RankingItem: Identifiable {
        let id: String
        let title: String
        let subtitle: String
        let plays: UInt32
        let action: () -> Void
    }

    private func ranking(_ title: LocalizedStringKey, symbol: String, rows: [RankingItem]) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            SectionHeader(title: title)
                .padding(.bottom, 6)
            VStack(spacing: 0) {
                ForEach(Array(rows.enumerated()), id: \.element.id) { index, row in
                    RankingRow(
                        rank: index + 1,
                        title: row.title,
                        subtitle: row.subtitle,
                        plays: row.plays,
                        actionSymbol: symbol,
                        showDivider: index < rows.count - 1,
                        action: row.action
                    )
                }
            }
            .padding(.horizontal, -6)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }
}

private struct RankingRow: View {
    let rank: Int
    let title: String
    let subtitle: String
    let plays: UInt32
    let actionSymbol: String
    let showDivider: Bool
    let action: () -> Void
    @State private var hovering = false
    @Environment(\.themeColors) private var colors

    var body: some View {
        Button(action: action) {
            HStack(spacing: 10) {
                Text("\(rank)")
                    .font(.callout.monospacedDigit())
                    .foregroundStyle(colors["text-muted"] ?? .secondary)
                    .frame(width: 20, alignment: .trailing)

                VStack(alignment: .leading, spacing: 1) {
                    Text(title)
                        .foregroundStyle(colors["text"] ?? .primary)
                        .lineLimit(1)
                    if !subtitle.isEmpty {
                        Text(subtitle)
                            .font(.callout)
                            .foregroundStyle(colors["text-muted"] ?? .secondary)
                            .lineLimit(1)
                    }
                }
                Spacer(minLength: 4)
                Text(counted(plays, "play"))
                    .font(.callout.monospacedDigit())
                    .foregroundStyle(colors["text-muted"] ?? .secondary)
                    .lineLimit(1)
                    .fixedSize()
                Image(systemName: actionSymbol)
                    .font(.caption2)
                    .foregroundStyle(.tertiary)
                    .frame(width: 14)
            }
            .padding(.horizontal, 6)
            .padding(.vertical, 5)
            .frame(minHeight: 38)
            .background(
                hovering ? (colors["raised"].map(AnyShapeStyle.init) ?? AnyShapeStyle(.quaternary)) : AnyShapeStyle(.clear),
                in: .rect(cornerRadius: 6, style: .continuous)
            )
            .contentShape(.rect)
        }
        .buttonStyle(TilePressStyle())
        .scrollQuietHover($hovering)
        .onDisappear { hovering = false }
        .overlay(alignment: .bottom) {
            if showDivider && !hovering {
                Divider().padding(.leading, 36)
            }
        }
    }
}
