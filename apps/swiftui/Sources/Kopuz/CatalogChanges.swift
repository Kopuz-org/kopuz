import KopuzProto
import SwiftUI

@MainActor @Observable
final class CatalogChanges {
    static let shared = CatalogChanges()
    private var removedTokens = Set<String>()
    private var ratings: [String: Kopuz_V1_Rating] = [:]
    private var hearts: [String: Bool] = [:]
    @ObservationIgnored private var submitting = Set<String>()

    func clear() {
        removedTokens.removeAll()
        ratings.removeAll()
        hearts.removeAll()
        submitting.removeAll()
    }

    func removed(_ actions: Kopuz_V1_CatalogActions) -> Bool {
        actions.hasHistoryToken && removedTokens.contains(actions.historyToken)
    }

    func remove(_ item: CatalogItem, changed: @escaping () -> Void = {}) {
        let token = item.actions.historyToken
        let daemon = Daemon.shared
        let source = daemon.activeSource?.id
        Task {
            guard await daemon.perform({ try await $0.removeFromHistory(.with { $0.token = token }) }) != nil,
                  source == daemon.activeSource?.id else { return }
            removedTokens.insert(token)
            changed()
        }
    }

    func changedFavorite(_ key: String, on: Bool) { hearts[key] = on }

    func rating(_ item: CatalogItem) -> Kopuz_V1_Rating {
        let actions = item.actions
        let held = ratings[actions.rateRef] ?? (actions.hasRating ? actions.rating : .none)
        guard item.hasTrack, let favorite = hearts[item.track.key] else { return held }
        if favorite { return .like }
        return held == .like ? .none : held
    }

    func rate(_ item: CatalogItem, to newValue: Kopuz_V1_Rating, changed: @escaping () -> Void) {
        let ref = item.actions.rateRef
        let daemon = Daemon.shared
        let source = daemon.activeSource?.id
        guard submitting.insert(ref).inserted else { return }
        Task {
            defer { submitting.remove(ref) }
            guard await daemon.perform({ try await $0.rate(.with {
                $0.itemRef = ref
                $0.rating = newValue
            }) }) != nil, source == daemon.activeSource?.id else { return }
            ratings[ref] = newValue
            if item.hasTrack {
                let key = item.track.key
                hearts[key] = nil
                let liked = newValue == .like
                if daemon.isFavorite(key) != liked { daemon.setFavorite(key, liked) }
            }
            changed()
        }
    }
}
