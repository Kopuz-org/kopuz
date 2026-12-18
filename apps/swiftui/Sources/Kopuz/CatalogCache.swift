import GRPCCore
import KopuzProto
import SwiftUI

typealias CatalogDetail = Kopuz_V1_CatalogDetail
typealias CatalogKind = Kopuz_V1_CatalogItemKind

@MainActor
final class CatalogCache {
    static let shared = CatalogCache()

    struct Key: Hashable {
        let kind: CatalogKind
        let id: String
    }

    struct Page {
        let detail: CatalogDetail
        let fetched: ContinuousClock.Instant
        func fresh(at time: ContinuousClock.Instant = .now) -> Bool { time - fetched < .seconds(600) }
    }

    private var pages: [Key: Page] = [:]
    private var epoch = 0
    private(set) var dwell: Task<Void, Never>?
    private var armed: Key?

    func clear() {
        epoch += 1
        dwell?.cancel()
        armed = nil
        pages.removeAll()
    }

    func page(_ key: Key) -> Page? { pages[key] }

    func store(_ detail: CatalogDetail, for key: Key, now: ContinuousClock.Instant = .now) {
        pages[key] = Page(detail: detail, fetched: now)
        if pages.count > 64, let oldest = pages.min(by: { $0.value.fetched < $1.value.fetched }) {
            pages[oldest.key] = nil
        }
    }

    func hover(_ key: Key, inside: Bool) {
        schedulePrefetch(key, inside: inside) { [weak self] in
            guard let api = Daemon.shared.api else { return }
            _ = try? await self?.fetch(key, api: api)
        }
    }

    func schedulePrefetch(_ key: Key, inside: Bool, fetch: @escaping @MainActor () async -> Void) {
        guard key.kind == .album || key.kind == .playlist else { return }
        guard inside || armed == key else { return }
        dwell?.cancel()
        armed = nil
        guard inside, pages[key]?.fresh() != true else { return }
        armed = key
        dwell = Task {
            try? await Task.sleep(for: .milliseconds(250))
            guard !Task.isCancelled, armed == key else { return }
            await fetch()
        }
    }

    static func canTryAlbum(after error: any Error) -> Bool {
        guard let rpc = error as? RPCError else { return false }
        return rpc.code == .notFound || rpc.code == .unimplemented
    }

    func fetch(_ key: Key, api: KopuzClient, refresh: Bool = false) async throws -> CatalogDetail {
        guard !Daemon.shared.switching else { throw CancellationError() }
        if !refresh, let page = pages[key], page.fresh() { return page.detail }
        let ticket = epoch
        let result: CatalogDetail
        do {
            result = try await api.getCatalogDetail(.with { $0.kind = key.kind; $0.id = key.id })
        } catch {
            // Some sources route albums through the playlist link.
            guard key.kind == .playlist, Self.canTryAlbum(after: error),
                  !Task.isCancelled, ticket == epoch else { throw error }
            result = try await api.getCatalogDetail(.with { $0.kind = .album; $0.id = key.id })
        }
        try Task.checkCancellation()
        guard ticket == epoch, !Daemon.shared.switching else { throw CancellationError() }
        store(result, for: key)
        return result
    }
}

struct CatalogFailure: Equatable {
    let message: String
    let signedOut: Bool
    let unsupported: Bool

    init(_ error: any Error) {
        let code = (error as? RPCError)?.code
        message = Daemon.describe(error)
        signedOut = code == .failedPrecondition || code == .unauthenticated
        unsupported = code == .unimplemented
    }
}

struct CatalogRecovery: View {
    let failure: CatalogFailure
    let retry: () -> Void
    @Environment(\.openSettings) private var openSettings

    var body: some View {
        if failure.signedOut {
            let name = Daemon.shared.activeSource?.name ?? fluent("mac_your_music_source")
            ContentUnavailableView {
                Label(fluent("mac_sign_in_to_arg1", ["v1": "\(name)"]), systemImage: "person.crop.circle")
            } actions: {
                Button(Strings.label("hub_sign_in", "Sign In") + "…") {
                    UserDefaults.standard.set("sources", forKey: "settings.tab")
                    SettingsSelection.shared.query = ""
                    openSettings()
                }
                .glassButton(prominent: true)
            }
        } else {
            ContentUnavailableView {
                Label(fluent("mac_couldn_t_load_music"), systemImage: "exclamationmark.triangle")
            } description: {
                Text(failure.message)
            } actions: {
                Button(fluent("retry"), action: retry)
            }
        }
    }
}

struct CatalogPulse: ViewModifier {
    @State private var pulse = false
    @Environment(\.accessibilityReduceMotion) private var reduced

    func body(content: Content) -> some View {
        content
            .opacity(pulse ? 0.55 : 1)
            .onAppear {
                guard !reduced, Preferences.shared.window.motion == .full else { return }
                withAnimation(.easeInOut(duration: 1).repeatForever()) { pulse = true }
            }
    }
}

struct CatalogPlaceholder: View {
    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text(fluent("mac_loading_music")).font(.title2.bold())
            HStack(spacing: 18) {
                ForEach(0..<4) { _ in
                    VStack(alignment: .leading, spacing: 8) {
                        RoundedRectangle(cornerRadius: 10).fill(.quaternary).aspectRatio(1, contentMode: .fit)
                        Text(Strings.label("mac_album_title", "Album title"))
                    }
                }
            }
        }
        .padding(.horizontal, 28)
        .redacted(reason: .placeholder)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(fluent("mac_loading_music"))
        .modifier(CatalogPulse())
    }
}
