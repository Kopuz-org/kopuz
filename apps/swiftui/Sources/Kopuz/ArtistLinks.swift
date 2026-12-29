import KopuzProto
import SwiftUI

/// The artists a song is billed to, each opening its own page.
struct ArtistLinks: View {
    let track: Track
    let open: (Route) -> Void

    /// Where each credited artist's name stands in the billing. One without a page still takes its
    /// place, so a shorter name inside it is not linked.
    static func links(in billing: String, credits: [(key: String, name: String)]) -> [(range: Range<String.Index>, key: String, name: String)] {
        var found: [(range: Range<String.Index>, key: String, name: String)] = []
        for credit in credits.sorted(by: { $0.name.count > $1.name.count }) where !credit.name.isEmpty {
            var from = billing.startIndex
            while let range = billing.range(of: credit.name, options: .caseInsensitive, range: from..<billing.endIndex) {
                from = range.upperBound
                guard !found.contains(where: { $0.range.overlaps(range) }) else { continue }
                found.append((range, credit.key, credit.name))
                break
            }
        }
        return found.filter { !$0.key.isEmpty }.sorted { $0.range.lowerBound < $1.range.lowerBound }
    }

    /// The pages behind `track`'s artists. A billing that spells none of them opens the first.
    static func routes(of track: Track) -> [(name: String, route: Route)] {
        track.credits.filter { !$0.key.isEmpty }.map { ($0.name, .artist(key: $0.key, name: $0.name)) }
    }

    var body: some View {
        let routes = Self.routes(of: track)
        if routes.isEmpty {
            Text(track.artist)
        } else if routes.count == 1 {
            Button(track.artist) { open(routes[0].route) }
                .buttonStyle(.plain)
        } else {
            Text(billing)
                .environment(\.openURL, OpenURLAction { url in
                    if let index = Int(url.lastPathComponent), routes.indices.contains(index) { open(routes[index].route) }
                    return .handled
                })
                .accessibilityElement(children: .ignore)
                .accessibilityLabel(track.artist)
                .accessibilityActions {
                    ForEach(Array(routes.enumerated()), id: \.offset) { _, artist in
                        Button(artist.name) { open(artist.route) }
                    }
                }
        }
    }

    private var billing: AttributedString {
        let keyed = track.credits.filter { !$0.key.isEmpty }
        let links = Self.links(in: track.artist, credits: track.credits.map { ($0.key, $0.name) })
        var text = AttributedString(track.artist)
        if links.isEmpty {
            text.link = URL(string: "artist:/0")
            return text
        }
        for link in links {
            guard let index = keyed.firstIndex(where: { $0.key == link.key }),
                  let range = Range(link.range, in: text) else { continue }
            text[range].link = URL(string: "artist:/\(index)")
        }
        return text
    }
}

/// Go to Artist, or a submenu when several are credited.
struct GoToArtistItems: View {
    let track: Track
    let open: (Route) -> Void

    var body: some View {
        let routes = ArtistLinks.routes(of: track)
        if routes.count > 1 {
            Menu("Go to Artist", systemImage: "music.microphone") {
                ForEach(Array(routes.enumerated()), id: \.offset) { _, artist in
                    Button(artist.name) { open(artist.route) }
                }
            }
        } else if let artist = routes.first {
            Button("Go to Artist", systemImage: "music.microphone") { open(artist.route) }
        }
    }
}
