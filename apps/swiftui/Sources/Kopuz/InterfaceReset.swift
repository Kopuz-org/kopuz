import KopuzProto
import SwiftUI

enum InterfaceGroup: String, CaseIterable {
    case general = "General"
    case navigation = "Navigation"
    case sidebar = "Sidebar"
    case panel = "Playlists Panel"
    case home = "Home"
    case library = "Library"
    case notifications = "Notifications"
    case palette = "Command Palette"
    case player = "Player"
    case nowPlaying = "Now Playing"
    case shortcuts = "Keyboard Shortcuts"
    case all = "Interface"

    var sections: [Self] {
        self == .all ? Self.allCases.filter { $0 != .all } : [self]
    }

    @MainActor func reset() {
        let prefs = Preferences.shared
        var edits: [Kopuz_V1_ConfigEdit.OneOf_Edit] = []
        let sidebar = SidebarLayout.shared
        func flag(_ key: String, _ value: Bool) { WindowSetting(wrappedValue: value, key).wrappedValue = value }
        func number(_ key: String, _ value: Int) { WindowSetting(wrappedValue: value, key).wrappedValue = value }

        for section in sections {
            switch section {
            case .general:
                number("interface.scale", 100)
                WindowSetting(wrappedValue: "", "appearance.font").wrappedValue = ""
                flag("artists.similar", true)
            case .navigation:
                WindowSetting(wrappedValue: "home", "navigation.start").wrappedValue = "home"
                sidebar.pageWidth = 0
                edits.append(.showSourceToggle(true))
            case .sidebar:
                sidebar.order = []
                sidebar.hidden = []
                sidebar.playlists = true
                sidebar.covers = true
                if !Pins.shared.shown { Pins.shared.setShown(true) }
            case .panel:
                sidebar.panel = true
                sidebar.right = false
                sidebar.width = 260
                sidebar.panelOrder = []
                if !Pins.shared.pins.isEmpty { Pins.shared.clearPins() }
            case .home:
                for key in ["home.local", "home.catalog"] {
                    WindowSetting(wrappedValue: Data(), key).wrappedValue = Data()
                }
            case .library:
                for facet in ["albums", "artists", "playlists"] {
                    flag(facet + ".list", false)
                    flag(facet + ".descending", false)
                    WindowSetting(wrappedValue: GridOrder.title, facet + ".order").wrappedValue = .title
                    number(facet + ".tile", 180)
                }
                flag("library.compact", false)
                edits.append(.showRowImages(true))
            case .notifications:
                flag("notifications.hideErrors", false)
                WindowSetting(wrappedValue: TrackNotification.off, "notifications.track").wrappedValue = .off
                for kind in Kopuz_V1_JobKind.allCases {
                    flag("notifications.hideJob.\(kind.rawValue)", false)
                }
            case .palette:
                Palette.shared.history = true
                Palette.shared.currentFirst = true
                Palette.shared.limit = 5
            case .player:
                WindowSetting(wrappedValue: BarSize.normal, "bar.size").wrappedValue = .normal
                number("bar.cover", 44)
                for key in ["shuffle", "repeat", "volume", "queue", "lyrics", "favorite"] { flag("bar." + key, true) }
                for key in ["bar.quality", "bar.remaining", "mini.frameless", "mini.hideLibrary", "menu.enabled", "menu.lyrics"] {
                    flag(key, false)
                }
                edits += [.playerBarPosition(.bottom), .fullscreenUsePlayerBar(false)]
            case .nowPlaying:
                Shell.shared.nowPlayingSide = .lyrics
                for key in ["queue.classic", "queue.left", "sheet.left"] { flag(key, false) }
                WindowSetting(wrappedValue: SheetBackdrop.palette, "sheet.backdrop").wrappedValue = .palette
                WindowSetting<Double>(wrappedValue: 100, "lyrics.size").wrappedValue = 100.0
                number("sheet.hero", 0)
            case .shortcuts:
                Shortcuts.shared.resetAll()
            case .all:
                break
            }
        }
        let allowed = edits.filter { edit in
            guard let key = edit.settingKey else { return false }
            return prefs.lock(key) == nil
        }
        if !allowed.isEmpty { prefs.editAll(allowed) }
    }
}

struct InterfaceReset: View {
    let group: InterfaceGroup
    @State private var confirming = false
    init(_ group: InterfaceGroup) { self.group = group }

    var body: some View {
        if SettingsSelection.shared.query.isEmpty {
            Button("Reset \(group.rawValue)…") { confirming = true }
                .confirmationDialog("Reset \(group.rawValue)?", isPresented: $confirming) {
                    Button("Reset \(group.rawValue)", role: .destructive) { group.reset() }
                } message: {
                    if group == .all || group == .panel {
                        Text("Restore the default layout and remove sidebar pins. Your music and playlists will stay in your library.")
                    } else {
                        Text("Restore the default settings for this section.")
                    }
                }
        }
    }
}
