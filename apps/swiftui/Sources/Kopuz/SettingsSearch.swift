import KopuzProto
import SwiftUI

struct SettingEntry: Identifiable, Sendable {
    let tab: String
    let id: String
    let title: String
    let detail: String

    init(_ tab: String, _ id: String, _ title: String.LocalizationValue, _ detail: String.LocalizationValue) {
        self.tab = tab
        self.id = id
        self.title = String(localized: title)
        self.detail = String(localized: detail)
    }

    init(_ command: Command) {
        tab = "shortcuts"
        id = "shortcut.\(command.rawValue)"
        title = command.title
        detail = String(localized: "Keyboard shortcut")
    }

    func matches(_ text: String) -> Bool {
        let terms = text.split(whereSeparator: \.isWhitespace)
        let words = "\(tab) \(title) \(detail)"
        return terms.allSatisfy { words.localizedStandardContains(String($0)) }
    }

    @MainActor func open(_ action: OpenSettingsAction? = nil) {
        UserDefaults.standard.set(tab, forKey: "settings.tab")
        SettingsSelection.shared.query = ""
        SettingsSelection.shared.target = id
        if let action { action() }
    }

    @MainActor static var available: [Self] {
        let capabilities = Daemon.shared.capabilities
        return entries.filter { row in
            switch row.id {
            case "streamQuality": capabilities.streamQuality
            case "skipExplicit": capabilities.explicitFlags
            case "pauseWatchHistory": capabilities.watchHistory
            case "syncIntervalMinutes": capabilities.sync || capabilities.scanFolders
            default: true
            }
        }
    }

    static let entries: [SettingEntry] = [
        .init("general", "font", "Interface font", "Choose an installed family by name."),
        .init("appearance", "customFontPath", "Font file", "Choose or remove a font file."),
        .init("general", "scale", "Interface size", "Adjust text, controls and list row height."),
        .init("general", "similar", "Show similar artists", "Suggest related artists on artist pages."),
        .init("general", "setup", "Run Setup Again", "Choose a language, add music and configure playback, services and privacy."),
        .init("general", "start", "Start page", "Open a specific library page when Kopuz launches."),
        .init("general", "width", "Page width", "Standard, wide or full width."),
        .init("general", "showSourceToggle", "Show source switcher", "Choose a music source from the sidebar."),
        .init("general", "sidebar", "Sidebar", "Reorder destinations and show or hide library pages."),
        .init("general", "playlists", "Playlists Panel", "Pinned items, playlist covers, side and width."),
        .init("general", "home", "Customize Home", "Move or hide shelves, resize the featured album and choose the Listen Now layout."),
        .init("general", "mini", "Mini Player", "Hide the title bar or minimize the library while the mini player is open."),
        .init("general", "menu", "Menu Bar", "Show playback controls and lyrics in the menu bar."),
        .init("general", "playerBarPosition", "Player position", "Show playback controls at the top or bottom."),
        .init("general", "fullscreenUsePlayerBar", "Use player bar in full screen", "Keep playback controls visible in Now Playing."),
        .init("general", "bar", "Player bar", "Size, cover, shuffle, repeat, lyrics, favorite, volume and audio quality."),
        .init("general", "sheet", "Now Playing", "Opening tab, panel side, queue style, lyrics size, backdrop and cover size."),
        .init("general", "paletteHistory", "Remember history", "Keep recent commands and searches in the command palette."),
        .init("general", "paletteLimit", "Recent items kept", "Set the command palette history length."),
        .init("general", "paletteCurrent", "Current track first", "Show the playing song's commands first in the command palette."),
        .init("general", "notifications", "Notifications", "Show messages in Kopuz or as system notifications."),
        .init("general", "version", "Kopuz version", "Copy build information and check for updates."),
        .init("general", "autoCheckUpdates", "Check for updates automatically", "Check for a newer release."),
        .init("general", "grid", "Library view", "Grid, list or tile size for albums, artists and playlists."),
        .init("general", "density", "Song density", "Comfortable or compact rows."),
        .init("general", "showRowImages", "Show artwork in lists", "Album covers in song and queue rows."),
        .init("general", "autoFetchCovers", "Fetch missing artwork automatically", "Download album covers."),
        .init("general", "syncIntervalMinutes", "Library sync interval", "Rescan folders or sync with the server on a schedule."),
        .init("general", "offline", "Work offline", "Only play local music or songs saved on this Mac."),
        .init("general", "offlineCacheEnabled", "Keep recently played songs offline", "Cache streamed songs on this Mac."),
        .init("general", "offlineCacheMaxBytes", "Offline cache size", "Set a storage limit or clear the cache."),
        .init("general", "offlineQuality", "Offline quality", "Bitrate for downloads."),
        .init("general", "reduceAnimations", "Reduce animations", "Reduce motion throughout the app."),
        .init("appearance", "language", "Language", "Choose a display language."),
        .init("appearance", "theme", "Theme", "Appearance, colors, light, dark and album artwork."),
        .init("appearance", "liveThemePath", "Live theme", "Reload a theme file when it changes."),
        .init("appearance", "customThemes", "Custom themes", "Install and manage themes."),
        .init("appearance", "coverArtBackground", "Window background", "Use the playing cover, darken it or blur it."),
        .init("appearance", "customBackgroundPath", "Custom image", "Choose or remove a background picture."),
        .init("playback", "volumeScrollStep", "Volume step", "How far the volume moves with the scroll wheel."),
        .init("playback", "outputDevice", "Output device", "Speakers, headphones or system default."),
        .init("playback", "exclusiveOutput", "Exclusive access", "Take the device for Kopuz alone so nothing else mixes into the signal."),
        .init("playback", "sampleRateMode", "Sample rate", "Follow the system or match each track."),
        .init("playback", "deviceChangeBehavior", "When the output device changes", "Keep playing or pause."),
        .init("playback", "channelMode", "Channels", "Stereo, mono, swap, left or right."),
        .init("playback", "crossfadeSeconds", "Crossfade", "Overlap the end of one song with the start of the next."),
        .init("playback", "smartCrossfade", "Smart crossfade", "Skip the fade inside an album and over silence."),
        .init("playback", "backBehavior", "Previous button", "Rewind first or always go back."),
        .init("playback", "streamQuality", "Streaming quality", "Control streaming bitrate."),
        .init("playback", "autoplayRadio", "Autoplay", "Keep playing similar music when the queue ends."),
        .init("playback", "skipExplicit", "Skip explicit songs", "Filter explicit tracks from playback."),
        .init("playback", "pauseWatchHistory", "Pause listening history", "Keep plays out of your history on the service."),
        .init("sound", "gain", "Volume normalization", "ReplayGain, album gain, track gain and clipping protection."),
        .init("sound", "equalizer", "Equalizer", "Presets and frequency bands."),
        .init("lyrics", "preferWordSyncedLyrics", "Prefer word-by-word lyrics", "Use lyrics timed per word when a provider has them."),
        .init("lyrics", "preferLocalLyrics", "Prefer lyrics in the music files", "Use embedded and .lrc lyrics before looking online."),
        .init("lyrics", "romanizeLyrics", "Romanize lyrics", "Show a Latin-script reading under Japanese, Korean, Chinese and Cyrillic lines."),
        .init("lyrics", "lyricsDepthBlur", "Blur inactive lines", "Soften the lyrics around the current line."),
        .init("lyrics", "lyricsDepthBlurStrength", "Blur strength", "Control the depth blur on inactive lyrics."),
        .init("lyrics", "lyricsOffsetAuto", "Adjust timing automatically", "Compensate for the measured output latency."),
        .init("lyrics", "lyricsOffsetMs", "Lyrics offset", "Adjust the timing in milliseconds."),
        .init("sources", "sources", "Music sources", "Add folders and servers, test connections or sign in."),
        .init("account", "account", "Account", "Profile, sign in, recovery code and Kopuz Hub devices."),
        .init("integrations", "integrations", "Integrations", "Scrobbling, Discord and connected services."),
        .init("plugins", "plugins", "Plugins", "Install, update and remove extensions from the marketplace."),
        .init("advanced", "radioRegistries", "Radio registries", "Add or remove station directories."),
        .init("advanced", "listenAddress", "Remote access", "Set the address other devices use to reach this Mac."),
        .init("advanced", "hubURL", "Kopuz Hub server", "Choose a synchronization server."),
        .init("advanced", "hubSyncEnabled", "Hub sync", "Sync your account between devices."),
        .init("advanced", "hubRemoteControlEnabled", "Remote control", "Control playback from connected devices."),
        .init("advanced", "hubPublicRemoteControlEnabled", "Public remote control", "Allow remote control through the public hub."),
        .init("advanced", "tracingEnabled", "Detailed logging", "Write a trace of what the music service does for bug reports."),
        .init("advanced", "logs", "Export logs", "Open the logs folder or save a diagnostic report."),
    ] + Command.allCases.map { SettingEntry($0) }
}

@MainActor @Observable
final class SettingsSelection {
    static let shared = SettingsSelection()
    var query = ""
    var target: String?
}

extension View {
    func settingTarget(_ id: String) -> some View {
        modifier(SettingTarget(id: id))
    }
}

private struct SettingTarget: ViewModifier {
    let id: String

    func body(content: Content) -> some View {
        let active = SettingsSelection.shared.target == id
        content
            .id(id)
            .background {
                if active {
                    RoundedRectangle(cornerRadius: 6).fill(.tint.opacity(0.16)).padding(-5)
                }
            }
            .task(id: active) {
                guard active else { return }
                try? await Task.sleep(for: .seconds(2))
                if !Task.isCancelled, SettingsSelection.shared.target == id { SettingsSelection.shared.target = nil }
            }
    }
}

struct SettingResults: View {
    let query: String

    var body: some View {
        let matches = SettingEntry.available.filter { $0.matches(query) }
        let groups = Dictionary(grouping: matches, by: \.tab)
        if matches.isEmpty {
            ContentUnavailableView.search(text: query)
        } else {
            GroupedSettingsForm {
                ForEach(groups.keys.sorted(), id: \.self) { tab in
                    Section(tab.capitalized) {
                        ForEach(groups[tab] ?? []) { entry in
                            Button { entry.open() } label: {
                                HStack {
                                    VStack(alignment: .leading, spacing: 2) {
                                        Text(entry.title)
                                        Text(entry.detail).font(.callout).foregroundStyle(.secondary)
                                    }
                                    Spacer()
                                    Image(systemName: "chevron.forward").foregroundStyle(.tertiary)
                                }
                                .contentShape(.rect)
                            }
                            .buttonStyle(.plain)
                        }
                    }
                }
            }
        }
    }
}

extension Kopuz_V1_ConfigEdit.OneOf_Edit {
    var settingKey: Kopuz_V1_SettingKey? {
        switch self {
        case .autoCheckUpdates: .autoCheckUpdates
        case .autoFetchCovers: .autoFetchCovers
        case .autoplayRadio: .autoplayRadio
        case .backBehavior: .backBehavior
        case .channelMode: .channelMode
        case .crossfadeSeconds: .crossfadeSeconds
        case .customThemes: .customThemes
        case .deviceChangeBehavior: .deviceChangeBehavior
        case .exclusiveOutput: .exclusiveOutput
        case .fullscreenUsePlayerBar: .fullscreenUsePlayerBar
        case .hubPublicRemoteControlEnabled: .hubPublicRemoteControlEnabled
        case .hubRemoteControlEnabled: .hubRemoteControlEnabled
        case .hubSyncEnabled: .hubSyncEnabled
        case .hubURL: .hubURL
        case .language: .language
        case .listenAddress: .listenAddress
        case .liveThemePath: .liveThemePath
        case .lyricsDepthBlur: .lyricsDepthBlur
        case .lyricsDepthBlurStrength: .lyricsDepthBlurStrength
        case .lyricsOffsetAuto: .lyricsOffsetAuto
        case .lyricsOffsetMs: .lyricsOffsetMs
        case .offlineCacheEnabled: .offlineCacheEnabled
        case .offlineCacheMaxBytes: .offlineCacheMaxBytes
        case .offlineQuality: .offlineQuality
        case .outputDevice: .outputDevice
        case .pauseWatchHistory: .pauseWatchHistory
        case .playerBarPosition: .playerBarPosition
        case .preferLocalLyrics: .preferLocalLyrics
        case .preferWordSyncedLyrics: .preferWordSyncedLyrics
        case .radioRegistries: .radioRegistries
        case .reduceAnimations: .reduceAnimations
        case .romanizeLyrics: .romanizeLyrics
        case .sampleRateMode: .sampleRateMode
        case .showRowImages: .showRowImages
        case .showSourceToggle: .showSourceToggle
        case .skipExplicit: .skipExplicit
        case .smartCrossfade: .smartCrossfade
        case .streamQuality: .streamQuality
        case .syncIntervalMinutes: .syncIntervalMinutes
        case .theme: .theme
        case .coverArtBackground: .coverArtBackground
        case .coverArtDarkening: .coverArtDarkening
        case .coverArtBlur: .coverArtBlur
        case .customBackgroundPath: .customBackgroundPath
        case .customFontPath: .customFontPath
        case .tracingEnabled: .tracingEnabled
        case .volumeScrollStep: .volumeScrollStep
        default: nil
        }
    }
}

struct ManagedSettings: View {
    let locks: [Kopuz_V1_SettingLock]

    var body: some View {
        let managed = locks.filter { if case .managedFile = $0.by { true } else { false } }.count
        let files = locks.filter { if case .dropIn = $0.by { true } else { false } }.count
        let environment = locks.filter { if case .envVar = $0.by { true } else { false } }.count
        HStack(spacing: 14) {
            if managed > 0 { Label("Managed file (\(managed))", systemImage: "lock") }
            if files > 0 { Label("Drop-in files (\(files))", systemImage: "doc.on.doc") }
            if environment > 0 { Label("Environment (\(environment))", systemImage: "terminal") }
        }
        .foregroundStyle(.secondary).font(.callout)
    }
}
