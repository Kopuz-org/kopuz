import KopuzProto
import SwiftUI

/// Now playing on the left, transport and the seek bar in the middle, the panes and volume on the
/// right: the current app's bar, as a floating glass panel.
struct PlayerBar: View {
    /// How much room scrolling content leaves under itself so its last rows clear the bar.
    static let clearance: CGFloat = 96

    @Environment(Daemon.self) private var daemon
    @Environment(Shell.self) private var shell

    var body: some View {
        HStack(spacing: 16) {
            NowPlaying()
                .frame(minWidth: 150, maxWidth: 300, alignment: .leading)
                .layoutPriority(3)
            VStack(spacing: 4) {
                Transport()
                SeekBar()
            }
            .frame(minWidth: 220, idealWidth: 440, maxWidth: 500)
            .layoutPriority(2)
            Extras()
                .frame(maxWidth: .infinity, alignment: .trailing)
        }
        .padding(.horizontal, 14)
        .padding(.vertical, 10)
        .glassPanel()
        .padding(.horizontal, 12)
        .padding(.bottom, 12)
        .disabled(!daemon.connected)
    }
}

private struct NowPlaying: View {
    @Environment(Daemon.self) private var daemon
    @Environment(Shell.self) private var shell

    var body: some View {
        HStack(spacing: 12) {
            let track = daemon.track
            Artwork(ref: track?.hasArtwork == true ? track?.artwork : nil)
                .cover(48, radius: 6)
                .onTapGesture { shell.show(.lyrics) }
            VStack(alignment: .leading, spacing: 2) {
                Text(track?.title ?? String(localized: "Not Playing"))
                    .font(.headline)
                    .lineLimit(1)
                if let track {
                    Button(track.artist) { shell.openArtist(of: track) }
                        .buttonStyle(.plain)
                        .font(.subheadline)
                        .foregroundStyle(.secondary)
                        .lineLimit(1)
                }
            }
            if let track {
                FavoriteButton(key: track.key)
            }
        }
    }
}

private struct Transport: View {
    @Environment(Daemon.self) private var daemon

    var body: some View {
        HStack(spacing: 22) {
            Button("Shuffle", systemImage: "shuffle") { daemon.toggleShuffle() }
                .foregroundStyle(daemon.shuffle ? AnyShapeStyle(.tint) : AnyShapeStyle(.secondary))
            Button("Previous", systemImage: "backward.fill") { daemon.previous() }
                .font(.title3)
            Button(daemon.playing ? "Pause" : "Play", systemImage: daemon.playing ? "pause.fill" : "play.fill") {
                daemon.toggle()
            }
            .font(.title)
            .contentTransition(.symbolEffect(.replace))
            Button("Next", systemImage: "forward.fill") { daemon.next() }
                .font(.title3)
            Button("Repeat", systemImage: daemon.loop == .track ? "repeat.1" : "repeat") { daemon.cycleLoop() }
                .foregroundStyle(daemon.loop == .queue || daemon.loop == .track ? AnyShapeStyle(.tint) : AnyShapeStyle(.secondary))
                .contentTransition(.symbolEffect(.replace))
        }
        .labelStyle(.iconOnly)
        .buttonStyle(.plain)
        .disabled(daemon.track == nil)
    }
}

private struct SeekBar: View {
    @Environment(Daemon.self) private var daemon
    @State private var scrub: Double?

    var body: some View {
        TimelineView(.periodic(from: .now, by: 0.25)) { _ in
            let duration = daemon.duration
            let position = scrub ?? daemon.position()
            HStack(spacing: 8) {
                Text(Duration.seconds(position).clock)
                    .frame(width: 40, alignment: .trailing)
                Slider(
                    value: Binding(
                        get: { duration > 0 ? position / duration : 0 },
                        set: { scrub = $0 * duration }
                    ),
                    onEditingChanged: { editing in
                        if !editing, let scrub {
                            daemon.seek(to: scrub)
                            self.scrub = nil
                        }
                    }
                )
                .controlSize(.mini)
                .disabled(duration <= 0 || daemon.track?.seekable == false)
                Text(Duration.seconds(duration).clock)
                    .frame(width: 40, alignment: .leading)
            }
            .font(.caption.monospacedDigit())
            .foregroundStyle(.secondary)
        }
    }
}

private struct Extras: View {
    @Environment(Daemon.self) private var daemon
    @Environment(Shell.self) private var shell

    var body: some View {
        HStack(spacing: 12) {
            paneButton(.lyrics)
            paneButton(.queue)
            Button(daemon.state.muted ? "Unmute" : "Mute", systemImage: volumeSymbol) { daemon.toggleMute() }
                .contentTransition(.symbolEffect(.replace))
                .frame(width: 22)
            Slider(
                value: Binding(
                    get: { Double(daemon.state.muted ? 0 : daemon.state.volume) },
                    set: { daemon.setVolume(Float($0)) }
                ),
                in: 0...1
            )
            .controlSize(.mini)
            .frame(minWidth: 50, idealWidth: 90, maxWidth: 90)
        }
        .labelStyle(.iconOnly)
        .buttonStyle(.plain)
        .foregroundStyle(.secondary)
    }

    private func paneButton(_ pane: Pane) -> some View {
        let shown = shell.inspector && shell.pane == pane
        return Button(pane.title, systemImage: pane.symbol) { shell.show(pane) }
            .foregroundStyle(shown ? AnyShapeStyle(.tint) : AnyShapeStyle(.secondary))
            .help(pane.title)
    }

    private var volumeSymbol: String {
        let volume = daemon.state.volume
        if daemon.state.muted || volume == 0 { return "speaker.slash.fill" }
        if volume < 0.34 { return "speaker.wave.1.fill" }
        if volume < 0.67 { return "speaker.wave.2.fill" }
        return "speaker.wave.3.fill"
    }
}

extension View {
    /// Float the player bar over a page, with room left under its scrolling content to clear it.
    /// Each page carries its own, since a pushed page covers anything attached to the stack.
    func withPlayerBar() -> some View {
        contentMargins(.bottom, PlayerBar.clearance, for: .scrollContent)
            .overlay(alignment: .bottom) { PlayerBar() }
    }

    /// Liquid Glass where the system has it, a material panel before that.
    @ViewBuilder
    func glassPanel(radius: CGFloat = 20) -> some View {
        if #available(macOS 26.0, *) {
            glassEffect(.regular, in: .rect(cornerRadius: radius, style: .continuous))
        } else {
            background(.regularMaterial, in: .rect(cornerRadius: radius, style: .continuous))
                .overlay {
                    RoundedRectangle(cornerRadius: radius, style: .continuous)
                        .strokeBorder(.primary.opacity(0.08), lineWidth: 0.5)
                }
                .shadow(color: .black.opacity(0.15), radius: 12, y: 4)
        }
    }
}
