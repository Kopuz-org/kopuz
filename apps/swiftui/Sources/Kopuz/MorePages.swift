import Charts
import KopuzProto
import SwiftUI

typealias Station = Kopuz_V1_RadioStationInfo

/// Internet and source radio: pinned stations first, then everything the registries list, with
/// a search across them.
struct RadioPage: View {
    private var daemon: Daemon { .shared }
    @State private var stations: [Station]?
    @State private var results: [Station]?
    @State private var query = ""
    @State private var error: String?

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 34) {
                PageHeader(title: "Radio") {
                    TextField("Search Stations", text: $query, prompt: Text("Search Stations"))
                        .textFieldStyle(.roundedBorder)
                        .frame(maxWidth: 240)
                }
                if let results {
                    if results.isEmpty {
                        ContentUnavailableView.search(text: query)
                            .frame(maxWidth: .infinity, minHeight: 280)
                    } else {
                        section("Results", results)
                    }
                } else {
                    Loadable(value: stations, error: error, isEmpty: \.isEmpty, empty: ("No Stations", "dot.radiowaves.left.and.right")) { stations in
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
        .navigationTitle("Radio")
        .retryableLoad(id: daemon.generation(.stations)) { await load() }
        .task(id: query) {
            let text = query.trimmingCharacters(in: .whitespaces)
            guard !text.isEmpty else {
                results = nil
                return
            }
            try? await Task.sleep(for: .milliseconds(300))
            guard !Task.isCancelled else { return }
            results = await daemon.perform { try await $0.searchRadio(.with {
                $0.query = text
                $0.limit = 60
            }) }?.stations ?? []
        }
    }

    private func section(_ title: LocalizedStringKey, _ stations: [Station]) -> some View {
        VStack(alignment: .leading, spacing: 10) {
            SectionHeading(title: title)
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
            stations = try await api.getRadioStations(.init()).stations
            error = nil
        } catch {
            if stations == nil { self.error = Daemon.describe(error) }
        }
    }
}

private struct StationCard: View {
    private var daemon: Daemon { .shared }
    let station: Station
    var changed: () async -> Void
    @State private var hovering = false

    @Environment(\.accessibilityReduceMotion) private var accessibilityReduceMotion

    private var state: Playback.State { Playback.shared.state(of: .station(station.id)) }
    private var reduceMotion: Bool { Preferences.shared.window.reduceAnimations || accessibilityReduceMotion }

    var body: some View {
        Button {
            Playback.shared.press(.station(station.id)) { play(station.streams.first?.id ?? "") }
        } label: {
            HStack(spacing: 12) {
                icon
                    .frame(width: 52, height: 52)
                    .clipShape(.rect(cornerRadius: 8, style: .continuous))
                    .overlay {
                        RoundedRectangle(cornerRadius: 8, style: .continuous)
                            .strokeBorder(.primary.opacity(0.08), lineWidth: 0.5)
                    }
                VStack(alignment: .leading, spacing: 2) {
                    Text(station.name)
                        .fontWeight(.medium)
                        .lineLimit(1)
                    Text(station.description_p.isEmpty ? station.tags.prefix(3).joined(separator: ", ") : fluentIfKey(station.description_p))
                        .font(.caption)
                        .foregroundStyle(.secondary)
                        .lineLimit(2)
                }
                Spacer(minLength: 0)
                let state = state
                if state == .loading {
                    PlayGlyph(state: .loading)
                        .foregroundStyle(.tint)
                } else if hovering, state != .idle {
                    PlayGlyph(state: state)
                        .foregroundStyle(.tint)
                } else if state != .idle {
                    Image(systemName: "waveform")
                        .symbolEffect(.variableColor.iterative, isActive: state == .playing && !reduceMotion)
                        .foregroundStyle(.tint)
                } else if hovering {
                    Image(systemName: "play.fill")
                        .foregroundStyle(.secondary)
                }
            }
            .padding(.vertical, 6)
        }
        .buttonBorderShape(.roundedRectangle(radius: 12))
        .glassButton()
        .scrollQuietHover($hovering)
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
    @State private var genres: [String]?
    @State private var error: String?

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 18) {
                PageHeader("Genres")
                Loadable(value: genres, error: error, isEmpty: \.isEmpty, empty: ("No Genres", "guitars")) { genres in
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
        .navigationTitle("Genres")
        .retryableLoad(id: daemon.generation(.tracks)) {
            guard let api = daemon.api else { return }
            do {
                genres = try await api.getGenres(.init()).genres.filter { !$0.trimmingCharacters(in: .whitespaces).isEmpty }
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

private struct GenreCard: View {
    private var daemon: Daemon { .shared }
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

/// A category as a colored card with its name in the corner, the way Music shows genres and
/// moods.
struct CategoryCard: View {
    let title: String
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
                Image(systemName: "music.quarternote.3")
                    .font(.system(size: 44, weight: .semibold))
                    .foregroundStyle(.white.opacity(0.16))
                    .rotationEffect(.degrees(12))
                    .padding(14)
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

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 18) {
                PageHeader(title: LocalizedStringKey(genre)) {
                    PlayButtons(target: .genre(genre)) {
                        Playback.shared.play(.genre(genre))
                    } shuffle: {
                        Playback.shared.play(.genre(genre), shuffle: true)
                    }
                }
                Loadable(value: tracks, error: error, isEmpty: \.isEmpty, empty: ("No Songs", "music.note")) { tracks in
                    TrackRows(tracks: tracks, deletable: true) { Playback.shared.play(row: $0, of: tracks, from: .genre(genre)) }
                        .padding(.horizontal, 18)
                }
            }
            .padding(.bottom, 24)
        }
        .trackSelection(tracks) { row in
            if let tracks { Playback.shared.play(row: row, of: tracks, from: .genre(genre)) }
        }
        .navigationTitle(genre)
        .retryableLoad(id: genre) {
            guard let api = daemon.api else { return }
            do {
                tracks = try await readAll { page in
                    let answer = try await api.getGenreTracks(.with {
                        $0.genre = genre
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
                x: .value("Day", Date(timeIntervalSince1970: TimeInterval(bar.id) * 86_400 + 43_200)),
                y: .value("Plays", bar.plays == 0 ? stub : Double(bar.plays))
            )
            .foregroundStyle(bar.plays == 0 ? Color.secondary.opacity(0.5) : Color.accentColor)
            .cornerRadius(2)
            .accessibilityValue(Text("\(bar.plays) plays"))
        }
        .chartYAxis { AxisMarks(position: .leading) }
        .frame(height: 180)
        .padding(.horizontal, 28)
        .accessibilityLabel("Listening history")
    }
}

/// What you have listened to over a period: totals, plays per day, and the top songs, artists
/// and albums.
struct StatsPage: View {
    private var daemon: Daemon { .shared }
    @State private var days: UInt32 = 30
    @State private var stats: Kopuz_V1_ListeningStats?
    @State private var error: String?
    @State private var expanded: Bool?
    @State private var retry = 0

    var body: some View {
        GeometryReader { geometry in
            let show = expanded ?? (geometry.size.height >= 700)
            VStack(alignment: .leading, spacing: 8) {
                PageHeader(title: "Listening") {
                    Button(show ? "Hide Statistics" : "Show Statistics", systemImage: show ? "chevron.up" : "chevron.down") {
                        expanded = !show
                    }.labelStyle(.iconOnly)
                    Picker("Period", selection: $days) {
                        Text(fluent("listening_day")).tag(UInt32(1))
                        Text("Week").tag(UInt32(7))
                        Text("Month").tag(UInt32(30))
                        Text("Year").tag(UInt32(365))
                        Text("All Time").tag(UInt32(0))
                    }
                    .pickerStyle(.segmented)
                    .labelsHidden()
                    .fixedSize()
                }
                if let error {
                    HStack {
                        Text(error).foregroundStyle(.secondary).lineLimit(2)
                        Button("Retry") { retry += 1 }
                    }.padding(.horizontal, 28)
                } else if show {
                    ScrollView { statistics.padding(.vertical, 12) }
                        .playingPaneEdges(fade: 12) { EmptyView() }
                        .frame(maxHeight: geometry.size.height * 0.4)
                }
                SongsTable(.listening)
            }
        }
        .navigationTitle("Listening")
        .task(id: "\(days)-\(daemon.generation(.recents))-\(retry)") {
            guard let api = daemon.api else { return }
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

    private var statistics: some View {
        Loadable(value: stats, error: nil, isEmpty: { $0.plays == 0 }, empty: ("Nothing Played Yet", "chart.bar")) { stats in
            VStack(alignment: .leading, spacing: 28) {
                LazyVGrid(columns: [GridItem(.adaptive(minimum: 180), spacing: 12)], spacing: 12) {
                    figure("Plays", "\(stats.plays)", "play.circle")
                    figure("Listening time", Duration.seconds(Int64(stats.seconds)).formatted(.units(allowed: [.days, .hours, .minutes], width: .abbreviated, maximumUnitCount: 2)), "clock")
                    figure("Artists", "\(stats.artists.count)", "music.microphone")
                }
                .padding(.horizontal, 28)
                let bars = ListeningBucket.grouped(stats.days, days: days)
                if !bars.isEmpty { ListeningChart(bars: bars) }
                LazyVGrid(columns: [GridItem(.adaptive(minimum: 260), spacing: 28, alignment: .top)], alignment: .leading, spacing: 34) {
                    ranking("Top Songs", stats.tracks.prefix(10).map { ($0.title, $0.artist, $0.plays) })
                    ranking("Top Artists", stats.artists.prefix(10).map { ($0.name, $0.detail, $0.plays) })
                    ranking("Top Albums", stats.albums.prefix(10).map { ($0.name, $0.detail, $0.plays) })
                }
                .padding(.horizontal, 28)
            }
            .padding(.bottom, 24)
        }
    }

    private func figure(_ title: LocalizedStringKey, _ value: String, _ symbol: String) -> some View {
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

    private func ranking(_ title: LocalizedStringKey, _ rows: [(String, String, UInt32)]) -> some View {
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
                    Text(counted(row.2, "play"))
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
