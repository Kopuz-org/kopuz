import AppKit
import KopuzProto
import SwiftUI

/// Covers from `GetArtwork`, cached by target and version so a changed cover is fetched again and
/// an unchanged one never is. Concurrent asks for one cover share a single request.
@MainActor
final class ArtworkStore {
    static let shared = ArtworkStore()

    private let cache = NSCache<NSString, NSImage>()
    private var pending: [String: Task<NSImage?, Never>] = [:]

    init() {
        cache.countLimit = 600
    }

    func image(for ref: Kopuz_V1_ArtworkRef, hq: Bool, api: KopuzClient?) async -> NSImage? {
        guard let api, let request = Self.request(for: ref.target, hq: hq) else { return nil }
        let key = "\(ref.target)|\(ref.version)|\(hq)" as NSString
        if let image = cache.object(forKey: key) { return image }
        if let task = pending[key as String] { return await task.value }
        let task = Task<NSImage?, Never> {
            let data = try? await api.getArtwork(request) { response in
                var data = Data()
                for try await chunk in response.messages {
                    data.append(chunk.data)
                }
                return data
            }
            return data.flatMap(NSImage.init(data:))
        }
        pending[key as String] = task
        let image = await task.value
        pending[key as String] = nil
        if let image { cache.setObject(image, forKey: key) }
        return image
    }

    private static func request(for target: Kopuz_V1_ArtworkTarget, hq: Bool) -> Kopuz_V1_ArtworkRequest? {
        var request = Kopuz_V1_ArtworkRequest()
        request.hq = hq
        switch target.entity {
        case .track(let key): request.track = key
        case .album(let id): request.album = id
        case .playlist(let id): request.playlist = id
        case .catalog(let id): request.catalog = id
        case .station(let id): request.station = id
        case .artistKey(let key): request.artistKey = key
        case .account(let id): request.account = id
        case nil: return nil
        }
        return request
    }
}

/// A cover, or a tinted placeholder with `symbol` while it loads or when there is none.
struct Artwork: View {
    @Environment(Daemon.self) private var daemon
    let ref: Kopuz_V1_ArtworkRef?
    var symbol = "music.note"
    var hq = false
    @State private var image: NSImage?

    var body: some View {
        Rectangle()
            .fill(.quaternary)
            .overlay {
                if let image {
                    Image(nsImage: image)
                        .resizable()
                        .scaledToFill()
                } else {
                    GeometryReader { proxy in
                        Image(systemName: symbol)
                            .font(.system(size: max(10, proxy.size.width * 0.3)))
                            .foregroundStyle(.tertiary)
                            .frame(maxWidth: .infinity, maxHeight: .infinity)
                    }
                }
            }
            .clipped()
            .task(id: ref) {
                guard let ref else {
                    image = nil
                    return
                }
                image = await ArtworkStore.shared.image(for: ref, hq: hq, api: daemon.api)
            }
    }
}

extension View {
    /// A square cover with the continuous corners and hairline edge macOS uses for album art.
    func cover(_ size: CGFloat? = nil, radius: CGFloat = 8) -> some View {
        self
            .aspectRatio(1, contentMode: .fit)
            .frame(width: size, height: size)
            .clipShape(.rect(cornerRadius: radius, style: .continuous))
            .overlay {
                RoundedRectangle(cornerRadius: radius, style: .continuous)
                    .strokeBorder(.primary.opacity(0.08), lineWidth: 0.5)
            }
    }
}
