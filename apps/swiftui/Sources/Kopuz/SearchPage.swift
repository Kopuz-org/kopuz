import KopuzProto
import SwiftUI

struct SearchPage: View {
    private var daemon: Daemon { .shared }
    private var shell: Shell { .shared }
    let query: String
    @State private var filter: String?
    @State private var results: Kopuz_V1_SearchResults?
    @State private var error: String?
    @State private var loadingMore = false

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 28) {
                PageHeader(title: "Search") {
                    Text("Results for \u{201C}\(query)\u{201D}")
                        .foregroundStyle(.secondary)
                }
                .padding(.bottom, -12)
                let filters = daemon.capabilities.searchFilters
                if !filters.isEmpty {
                    ScrollView(.horizontal, showsIndicators: false) {
                        HStack(spacing: 8) {
                            ForEach(Array(filters.enumerated()), id: \.element.id) { index, option in
                                chip(LocalizedStringKey(option.label.string), selected: filter == option.id || (filter == nil && index == 0)) {
                                    filter = index == 0 ? nil : option.id
                                }
                            }
                        }
                        .padding(.horizontal, 28)
                    }
                    .padding(.bottom, -8)
                }
                Loadable(
                    value: results,
                    error: error,
                    isEmpty: { $0.tracks.isEmpty && $0.albums.isEmpty && $0.shelves.isEmpty },
                    empty: ("No Results", "magnifyingglass")
                ) { results in
                    if results.hasCorrection {
                        Text("Showing results for \(Text(results.correction).bold())")
                            .foregroundStyle(.secondary)
                            .padding(.horizontal, 28)
                    }
                    if !results.tracks.isEmpty {
                        VStack(alignment: .leading, spacing: 8) {
                            Text("Songs")
                                .font(.title2.bold())
                                .padding(.horizontal, 28)
                            TrackRows(tracks: filter == nil ? Array(results.tracks.prefix(20)) : results.tracks) {
                                daemon.play(tracks: results.tracks, at: $0)
                            }
                            .padding(.horizontal, 18)
                        }
                    }
                    if !results.albums.isEmpty {
                        Shelf(title: "Albums") {
                            ForEach(results.albums, id: \.id) { album in
                                Tile(
                                    title: album.title,
                                    subtitle: album.artist,
                                    artwork: album.hasArtwork ? album.artwork : nil,
                                    play: { daemon.play(.album(album.id)) }
                                )
                                .frame(width: 170)
                                .onTapGesture { shell.open(.album(id: album.id, title: album.title)) }
                            }
                        }
                    }
                    ForEach(Array(results.shelves.enumerated()), id: \.offset) { _, shelf in
                        CatalogShelfView(shelf: shelf)
                    }
                    if results.hasContinuation {
                        HStack {
                            Spacer()
                            if loadingMore {
                                ProgressView().controlSize(.small)
                            } else {
                                Button("Load More", action: more)
                            }
                            Spacer()
                        }
                    }
                }
            }
            .padding(.bottom, 24)
        }
        .navigationTitle("Search")
        .task(id: "\(query)-\(filter ?? "")") {
            try? await Task.sleep(for: .milliseconds(250))
            guard !Task.isCancelled, let api = daemon.api else { return }
            do {
                let filter = filter
                results = try await api.search(.with {
                    $0.query = query
                    if let filter { $0.filter = filter }
                })
                error = nil
            } catch {
                if !Task.isCancelled { self.error = Daemon.describe(error) }
            }
        }
        .onChange(of: daemon.activeSource?.id) { filter = nil }
    }

    private func chip(_ title: LocalizedStringKey, selected: Bool, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Text(title)
                .padding(.horizontal, 12)
                .padding(.vertical, 5)
                .background(selected ? AnyShapeStyle(.tint) : AnyShapeStyle(.quaternary), in: .capsule)
                .foregroundStyle(selected ? AnyShapeStyle(.white) : AnyShapeStyle(.primary))
        }
        .buttonStyle(.plain)
    }

    private func more() {
        guard let current = results, current.hasContinuation else { return }
        loadingMore = true
        let (query, filter, token) = (query, filter, current.continuation)
        Task {
            if let page = await daemon.perform({ try await $0.search(.with {
                $0.query = query
                if let filter { $0.filter = filter }
                $0.continuation = token
            }) }) {
                var merged = current
                merged.tracks += page.tracks
                merged.albums += page.albums
                merged.shelves += page.shelves
                if page.hasContinuation { merged.continuation = page.continuation } else { merged.clearContinuation() }
                results = merged
            }
            loadingMore = false
        }
    }
}

/// What the source suggests for the words typed so far, under the search field.
struct SearchSuggestionList: View {
    private var shell: Shell { .shared }

    var body: some View {
        ForEach(Array(shell.suggestions.enumerated()), id: \.offset) { _, suggestion in
            if suggestion.hasItem {
                Label(suggestion.item.title, systemImage: suggestion.item.kind.symbol)
                    .searchCompletion(suggestion.text)
            } else {
                Label(suggestion.text, systemImage: suggestion.fromHistory ? "clock.arrow.circlepath" : "magnifyingglass")
                    .searchCompletion(suggestion.text)
            }
        }
    }
}

extension Shell {
    func loadSuggestions() async {
        let query = query.trimmingCharacters(in: .whitespaces)
        guard !query.isEmpty else {
            suggestions = []
            return
        }
        try? await Task.sleep(for: .milliseconds(150))
        guard !Task.isCancelled, let api = Daemon.shared.api else { return }
        let answer = try? await api.getSearchSuggestions(.with { $0.query = query })
        if !Task.isCancelled { suggestions = Array((answer?.suggestions ?? []).prefix(8)) }
    }
}
