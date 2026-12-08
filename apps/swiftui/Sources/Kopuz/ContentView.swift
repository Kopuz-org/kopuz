import SwiftUI

enum Destination: String, CaseIterable, Identifiable {
    case home, library, search, radio, playlists, settings

    var id: Self { self }

    var title: LocalizedStringKey {
        switch self {
        case .home: "Home"
        case .library: "Library"
        case .search: "Search"
        case .radio: "Radio"
        case .playlists: "Playlists"
        case .settings: "Settings"
        }
    }

    var symbol: String {
        switch self {
        case .home: "house"
        case .library: "music.note.list"
        case .search: "magnifyingglass"
        case .radio: "dot.radiowaves.left.and.right"
        case .playlists: "music.note.square.stack"
        case .settings: "gearshape"
        }
    }
}

struct ContentView: View {
    @Environment(Daemon.self) private var daemon
    @State private var destination: Destination? = .home

    var body: some View {
        NavigationSplitView {
            List(Destination.allCases, selection: $destination) { item in
                Label(item.title, systemImage: item.symbol)
            }
            .navigationSplitViewColumnWidth(min: 180, ideal: 200)
        } detail: {
            Group {
                if daemon.connected {
                    ContentUnavailableView(destination?.title ?? "Kopuz", systemImage: destination?.symbol ?? "music.note")
                } else {
                    ContentUnavailableView {
                        Label("Connecting to kopuzd", systemImage: "bolt.horizontal")
                    } description: {
                        Text(daemon.status)
                    }
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .safeAreaInset(edge: .bottom) { PlayerBar() }
        }
    }
}
