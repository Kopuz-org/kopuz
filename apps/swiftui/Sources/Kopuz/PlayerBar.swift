import SwiftUI

struct PlayerBar: View {
    @Environment(Daemon.self) private var daemon

    var body: some View {
        HStack(spacing: 16) {
            VStack(alignment: .leading, spacing: 2) {
                Text(daemon.track?.title ?? String(localized: "Nothing playing"))
                    .font(.headline)
                    .lineLimit(1)
                if let artist = daemon.track?.artist {
                    Text(artist)
                        .font(.subheadline)
                        .foregroundStyle(.secondary)
                        .lineLimit(1)
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)

            ControlGroup {
                Button("Previous", systemImage: "backward.fill") { daemon.previous() }
                Button(daemon.playing ? "Pause" : "Play", systemImage: daemon.playing ? "pause.fill" : "play.fill") {
                    daemon.toggle()
                }
                Button("Next", systemImage: "forward.fill") { daemon.next() }
            }
            .labelStyle(.iconOnly)
            .controlSize(.large)
            .fixedSize()
            .disabled(daemon.track == nil)
        }
        .padding(.horizontal, 20)
        .padding(.vertical, 12)
        .background(.bar)
    }
}
