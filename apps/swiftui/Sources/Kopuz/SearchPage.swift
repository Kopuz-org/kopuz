import KopuzProto
import SwiftUI

struct SearchPage: View {
    @Environment(Daemon.self) private var daemon
    @Environment(Shell.self) private var shell
    let query: String
    @State private var results: Kopuz_V1_SearchResults?
    @State private var error: String?

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 28) {
                Loadable(
                    value: results,
                    error: error,
                    isEmpty: { $0.tracks.isEmpty && $0.albums.isEmpty },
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
                            TrackRows(tracks: Array(results.tracks.prefix(20))) {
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
                }
            }
            .padding(.vertical, 24)
        }
        .navigationTitle("Search")
        .task(id: query) {
            try? await Task.sleep(for: .milliseconds(250))
            guard !Task.isCancelled, let api = daemon.api else { return }
            do {
                results = try await api.search(.with { $0.query = query })
                error = nil
            } catch {
                if !Task.isCancelled { self.error = String(describing: error) }
            }
        }
    }
}
