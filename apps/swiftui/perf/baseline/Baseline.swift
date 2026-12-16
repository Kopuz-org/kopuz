import AppKit
import SwiftUI

// A stock SwiftUI app with the Songs table and the album grid of the Kopuz app, built from the
// same tracks and cover files and nothing else, so its frame times say what SwiftUI itself costs.

struct Song: Identifiable, Decodable {
    let title: String
    let artist: String
    let album: String
    let cover: Int
    var id: String { "\(album)/\(title)/\(cover)" }
}

struct AlbumTile: Identifiable {
    let id: Int
    let title: String
    let artist: String
}

enum Store {
    static let root = URL(fileURLWithPath: ProcessInfo.processInfo.environment["BASELINE_DATA"] ?? ".")
    static let songs: [Song] = {
        let data = (try? Data(contentsOf: root.appendingPathComponent("baseline-tracks.json"))) ?? Data("[]".utf8)
        let all = (try? JSONDecoder().decode([Song].self, from: data)) ?? []
        return Array(all.sorted { $0.album < $1.album }.prefix(200))
    }()
    static let albums: [AlbumTile] = {
        let data = (try? Data(contentsOf: root.appendingPathComponent("baseline-tracks.json"))) ?? Data("[]".utf8)
        let all = (try? JSONDecoder().decode([Song].self, from: data)) ?? []
        var seen: [Int: AlbumTile] = [:]
        for song in all where seen[song.cover] == nil {
            seen[song.cover] = AlbumTile(id: song.cover, title: song.album, artist: song.artist)
        }
        return seen.values.sorted { $0.artist < $1.artist }
    }()
    static func cover(_ index: Int) -> URL {
        root.appendingPathComponent(String(format: "covers/%03d.jpg", index))
    }
}

enum Section: String, CaseIterable, Identifiable {
    case songs = "Songs", albums = "Albums"
    var id: Self { self }
}

@Observable final class Model {
    static let shared = Model()
    var section: Section? = .songs
}

struct Cover: View {
    let index: Int
    let size: CGFloat
    var body: some View {
        AsyncImage(url: Store.cover(index)) { image in
            image.resizable().aspectRatio(contentMode: .fill)
        } placeholder: {
            Color.secondary.opacity(0.2)
        }
        .frame(width: size, height: size)
        .clipShape(RoundedRectangle(cornerRadius: 4))
    }
}

struct SongsView: View {
    @State private var selection: Set<String> = []
    var body: some View {
        Table(Store.songs, selection: $selection) {
            TableColumn("Title") { song in
                HStack(spacing: 10) {
                    Cover(index: song.cover, size: 28)
                    Text(song.title).lineLimit(1)
                }
            }
            .width(min: 96, ideal: 300)
            TableColumn("Artist", value: \.artist).width(min: 60, ideal: 180)
            TableColumn("Album", value: \.album).width(min: 60, ideal: 200)
            TableColumn("Plays") { _ in Text("0").monospacedDigit() }.width(min: 44, ideal: 54)
            TableColumn("") { _ in Image(systemName: "heart").opacity(0.3) }.width(24)
            TableColumn("Time") { _ in Text("0:20").monospacedDigit().foregroundStyle(.secondary) }.width(44)
        }
        .alternatingRowBackgrounds()
        .navigationTitle("Songs")
    }
}

struct AlbumsView: View {
    var body: some View {
        ScrollView {
            LazyVGrid(columns: [GridItem(.adaptive(minimum: 150, maximum: 210), spacing: 18, alignment: .top)], spacing: 22) {
                ForEach(Store.albums) { album in
                    VStack(alignment: .leading, spacing: 4) {
                        AsyncImage(url: Store.cover(album.id)) { image in
                            image.resizable().aspectRatio(1, contentMode: .fill)
                        } placeholder: {
                            Color.secondary.opacity(0.2)
                        }
                        .aspectRatio(1, contentMode: .fit)
                        .clipShape(RoundedRectangle(cornerRadius: 8))
                        Text(album.title).font(.headline).lineLimit(1)
                        Text(album.artist).foregroundStyle(.secondary).lineLimit(1)
                    }
                }
            }
            .padding(28)
        }
        .navigationTitle("Albums")
    }
}

struct ContentView: View {
    @Bindable var model = Model.shared
    var body: some View {
        NavigationSplitView {
            List(Section.allCases, selection: $model.section) { section in
                Label(section.rawValue, systemImage: section == .songs ? "music.note" : "rectangle.stack")
            }
        } detail: {
            switch model.section {
            case .albums: AlbumsView()
            default: SongsView()
            }
        }
    }
}

final class Delegate: NSObject, NSApplicationDelegate {
    func applicationDidFinishLaunching(_ notification: Notification) {
        NSApp.setActivationPolicy(.regular)
        Task { @MainActor in await BaselineScenarios.run() }
    }
}

@main
struct BaselineApp: App {
    @NSApplicationDelegateAdaptor private var delegate: Delegate
    var body: some Scene {
        Window("Baseline", id: "main") {
            ContentView().frame(minWidth: 900, minHeight: 560)
        }
        .defaultSize(width: 1280, height: 800)
    }
}

@MainActor
enum BaselineScenarios {
    static func run() async {
        let env = ProcessInfo.processInfo.environment
        guard let output = env["KOPUZ_PERF_OUT"] else { return }
        try? await Task.sleep(for: .seconds(1))
        guard let window = NSApp.windows.first(where: { $0.canBecomeMain }) else { return }
        window.setFrame(NSRect(x: 0, y: 0, width: 1280, height: 800), display: true)
        let h = PerfHarness(window: window, output: output)
        let speed = CGFloat(Double(env["KOPUZ_PERF_SPEED"] ?? "") ?? 40)
        let rounds = Int(env["KOPUZ_PERF_ROUNDS"] ?? "") ?? 1
        for _ in 0..<rounds {
            Model.shared.section = .songs
            await h.frames(90)
            if let scroll = h.pageScrollView() {
                h.scrollToTop(scroll)
                await h.frames(30)
                await h.measure("songs-scroll") { await h.scrollToEnd(of: scroll, speed: speed, limit: 900) }
                h.scrollToTop(scroll)
                await h.frames(30)
                await h.measure("songs-hover") {
                    let rect = scroll.convert(scroll.bounds, to: nil)
                    for i in 0..<180 {
                        h.move(to: NSPoint(x: rect.minX + 200, y: rect.maxY - 40 - CGFloat(i) * 3))
                        await h.frame()
                    }
                }
            }
            Model.shared.section = .albums
            await h.frames(90)
            if let scroll = h.pageScrollView() {
                h.scrollToTop(scroll)
                await h.frames(30)
                await h.measure("albums-scroll") { await h.scrollToEnd(of: scroll, speed: speed, limit: 900) }
            }
            await h.measure("sidebar-switch") {
                for i in 0..<18 {
                    Model.shared.section = i % 2 == 0 ? .songs : .albums
                    await h.frames(10)
                }
            }
            Model.shared.section = .songs
            await h.frames(60)
            await h.measure("resize") {
                for i in 0..<120 {
                    let t = Double(i) / 119
                    let width = 1280 - 380 * sin(t * .pi)
                    window.setFrame(NSRect(x: 0, y: 0, width: width, height: 800), display: false)
                    await h.frame()
                }
            }
        }
        h.finish()
        NSApp.terminate(nil)
    }
}
