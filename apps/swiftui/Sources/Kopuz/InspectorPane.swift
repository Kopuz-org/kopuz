import KopuzProto
import SwiftUI

struct InspectorPane: View {
    private var shell: Shell { .shared }

    var body: some View {
        @Bindable var shell = shell
        VStack(spacing: 0) {
            Picker("Pane", selection: $shell.pane) {
                ForEach(Pane.allCases) { pane in
                    Text(pane.title).tag(pane)
                }
            }
            .pickerStyle(.segmented)
            .labelsHidden()
            .controlSize(.large)
            .padding(.horizontal, 14)
            .padding(.vertical, 10)
            Group {
                switch shell.pane {
                case .queue: QueuePane()
                case .lyrics: LyricsPane()
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
        }
    }
}

private struct QueuePane: View {
    private var daemon: Daemon { .shared }
    @State private var items: [Kopuz_V1_QueueItem] = []

    private var current: UInt32? { daemon.state.queue.hasIndex ? daemon.state.queue.index : nil }

    var body: some View {
        List {
            if let track = daemon.track {
                Section("Now Playing") {
                    QueueRow(track: track, current: true)
                }
            }
            let upcoming = items.filter { $0.index != current }
            Section("Up Next") {
                if upcoming.isEmpty {
                    Text("Nothing queued")
                        .foregroundStyle(.secondary)
                }
                ForEach(upcoming, id: \.index) { item in
                    QueueRow(track: item.track, current: false)
                        .contentShape(.rect)
                        .onTapGesture(count: 2) { daemon.jump(to: item.index) }
                        .contextMenu {
                            Button("Play", systemImage: "play") { daemon.jump(to: item.index) }
                        }
                }
            }
        }
        .listStyle(.inset)
        .scrollContentBackground(.hidden)
        .task(id: "\(daemon.queueRevision)-\(current ?? 0)") {
            guard let api = daemon.api else { return }
            let start = current ?? 0
            if let window = try? await api.getQueue(.with {
                $0.offset = start
                $0.limit = 100
            }) {
                items = window.items
            }
        }
    }
}

private struct QueueRow: View {
    let track: Track
    let current: Bool

    var body: some View {
        HStack(spacing: 10) {
            Artwork(ref: track.hasArtwork ? track.artwork : nil)
                .cover(36, radius: 5)
            VStack(alignment: .leading, spacing: 1) {
                Text(track.title)
                    .fontWeight(current ? .semibold : .regular)
                    .lineLimit(1)
                Text(track.artist)
                    .font(.callout)
                    .foregroundStyle(.secondary)
                    .lineLimit(1)
            }
            Spacer(minLength: 0)
            Text(track.durationText)
                .font(.callout.monospacedDigit())
                .foregroundStyle(.secondary)
        }
        .padding(.vertical, 2)
    }
}

/// Synced lyrics follow the playhead and scroll the current line to the middle; a click on a line
/// seeks there. Plain lyrics show as text.
private struct LyricsPane: View {
    private var daemon: Daemon { .shared }
    @State private var lyrics: Kopuz_V1_Lyrics?
    @State private var loading = false

    var body: some View {
        Group {
            if let lyrics, !lyrics.synced.isEmpty {
                synced(lyrics.synced)
            } else if let lyrics, lyrics.hasPlain, !lyrics.plain.isEmpty {
                ScrollView {
                    Text(lyrics.plain)
                        .font(.title3.weight(.medium))
                        .lineSpacing(6)
                        .textSelection(.enabled)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .padding(20)
                }
            } else if loading {
                ProgressView()
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
            } else {
                ContentUnavailableView("No Lyrics", systemImage: "quote.bubble")
            }
        }
        .task(id: daemon.track?.key) {
            lyrics = nil
            guard let key = daemon.track?.key, let api = daemon.api else { return }
            loading = true
            lyrics = try? await api.getLyrics(.with { $0.key = key })
            loading = false
        }
    }

    private func synced(_ lines: [Kopuz_V1_LyricLine]) -> some View {
        ScrollViewReader { proxy in
            TimelineView(.periodic(from: .now, by: 0.2)) { _ in
                let now = UInt64(daemon.position() * 1000)
                let active = lines.lastIndex { $0.startMs <= now }
                ScrollView {
                    VStack(alignment: .leading, spacing: 14) {
                        ForEach(Array(lines.enumerated()), id: \.offset) { index, line in
                            Text(line.text.isEmpty ? "♪" : line.text)
                                .font(.title2.weight(.bold))
                                .foregroundStyle(index == active ? AnyShapeStyle(.primary) : AnyShapeStyle(.tertiary))
                                .blur(radius: index == active ? 0 : 0.6)
                                .scaleEffect(index == active ? 1 : 0.97, anchor: .leading)
                                .animation(.smooth(duration: 0.35), value: active)
                                .frame(maxWidth: .infinity, alignment: .leading)
                                .contentShape(.rect)
                                .onTapGesture { daemon.seek(to: Double(line.startMs) / 1000) }
                                .id(index)
                        }
                    }
                    .padding(20)
                    .padding(.vertical, 120)
                }
                .scrollIndicators(.never)
                .onChange(of: active, initial: true) { old, active in
                    guard let active else { return }
                    if old == nil {
                        proxy.scrollTo(active, anchor: .center)
                    } else {
                        withAnimation(.smooth(duration: 0.5)) {
                            proxy.scrollTo(active, anchor: .center)
                        }
                    }
                }
            }
        }
    }
}
