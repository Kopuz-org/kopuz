import SwiftUI

/// Snow for a moment when the app opens on Christmas Eve or Christmas Day.
struct SnowOverlay: View {
    nonisolated static let key = "appearance.snow"
    private static var launched = false

    @AppStorage(Self.key) private var wanted = true
    @Environment(\.accessibilityReduceMotion) private var accessibilityReduceMotion
    @Environment(\.colorScheme) private var scheme
    @State private var start: Date?

    nonisolated static func festive(_ date: Date, calendar: Calendar = Calendar(identifier: .gregorian)) -> Bool {
        let day = calendar.dateComponents([.month, .day], from: date)
        return day.month == 12 && (day.day == 24 || day.day == 25)
    }

    private var ready: Bool { Preferences.shared.view != nil && Daemon.shared.connected }

    var body: some View {
        ZStack {
            if let start, wanted {
                IsolatedHost { Snowfall(start: start, dark: scheme == .dark) }
                    .allowsHitTesting(false)
                    .accessibilityHidden(true)
                    .ignoresSafeArea()
            }
        }
        .task(id: ready) {
            guard ready, !Self.launched else { return }
            Self.launched = true
            guard wanted, Self.festive(.now),
                  !accessibilityReduceMotion, !Preferences.shared.config.reduceAnimations else { return }
            start = .now
            try? await Task.sleep(for: .seconds(Snowfall.length))
            start = nil
        }
    }
}

struct Snowfall: View {
    static let length: TimeInterval = 32
    /// How long new flakes keep coming.
    private nonisolated static let falling: TimeInterval = 16

    private struct Flake {
        let x: Double
        let born: TimeInterval
        /// From 0, far off, to 1, near.
        let depth: Double
        let phase: Double

        init(_ random: inout some RandomNumberGenerator) {
            x = .random(in: 0...1, using: &random)
            born = .random(in: 0...Snowfall.falling, using: &random)
            depth = pow(.random(in: 0...1, using: &random), 2)
            phase = .random(in: 0...(2 * .pi), using: &random)
        }
    }

    let start: Date
    let dark: Bool
    @State private var flakes: [Flake] = {
        var random = SystemRandomNumberGenerator()
        return (0..<260).map { _ in Flake(&random) }
    }()

    var body: some View {
        TimelineView(.animation) { timeline in
            Canvas { context, size in
                let age = timeline.date.timeIntervalSince(start)
                let fade = min(1, max(0, (Self.length - age) / 0.6))
                for flake in flakes where age > flake.born {
                    let time = age - flake.born
                    let radius = 1.2 + 2.3 * flake.depth
                    let y = time * (60 + 80 * flake.depth) - radius
                    guard y < size.height + radius else { continue }
                    let x = flake.x * size.width + sin(time * (0.6 + 0.5 * flake.depth) + flake.phase) * (12 + 14 * flake.depth)
                    context.fill(
                        Path(ellipseIn: CGRect(x: x - radius, y: y - radius, width: radius * 2, height: radius * 2)),
                        with: .color((dark ? Color.white : .gray).opacity((0.35 + 0.5 * flake.depth) * fade * (dark ? 1 : 0.55)))
                    )
                }
            }
        }
    }
}
