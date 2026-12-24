import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Layouts
import QtQuick.Dialogs
import QtQuick.Effects
import QtCore
import Kopuz

ApplicationWindow {
    id: window
    property bool keyboardNavigation: false
    property bool touchNavigation: false
    Binding { target: Desktop; property: "keyboardNavigation"; value: window.keyboardNavigation }
    Binding { target: Desktop; property: "touchNavigation"; value: window.touchNavigation }
    property var desktopHints: ({})
    Binding { target: Desktop; property: "hints"; value: window.desktopHints }
    Binding { target: Desktop; property: "uiScale"; value: window.uiScale }
    readonly property bool wayland: Qt.platform.pluginName.startsWith("wayland")
    signal windowMenuRequested()
    readonly property string iconTheme: Desktop.portal["icon-theme"] || ""
    property bool tiled: false
    readonly property bool transparentFrame: (Desktop.gnome || Desktop.plasma) && wayland && Desktop.titlebar === "custom"
    readonly property int shadowMargin: Desktop.shadowMargin(transparentFrame, visibility, tiled, compactWindow.active)
    readonly property int inputInset: Math.max(0, shadowMargin - 6)
    width: 1350
    height: 800
    minimumWidth: compactWindow.active ? compactWindow.item?.implicitWidth ?? 380 : 720 + 2 * shadowMargin
    minimumHeight: compactWindow.active ? compactWindow.item?.implicitHeight ?? 148 : 480 + 2 * shadowMargin
    visible: true
    // Keep the alpha surface across maximize, or Mutter occludes the wallpaper on restore.
    color: transparentFrame ? "transparent" : Theme.chrome
    palette.window: Theme.material ? (Theme.settledScheme.surfaceContainer || "#211f26") : (Theme.settledScheme.surface || "#141218")
    palette.windowText: Theme.settledScheme.onSurface || "#e6e0e9"
    palette.base: Theme.settledScheme.surface || "#141218"
    palette.alternateBase: Theme.settledScheme.surfaceContainerLow || "#1d1b20"
    palette.text: Theme.settledScheme.onSurface || "#e6e0e9"
    palette.placeholderText: Theme.settledScheme.onSurfaceVariant || "#cac4d0"
    palette.button: Theme.settledScheme.surfaceContainer || "#211f26"
    palette.buttonText: Theme.settledScheme.onSurface || "#e6e0e9"
    palette.highlight: Theme.settledScheme.primary || "#d0bcff"
    palette.highlightedText: Theme.settledScheme.onPrimary || "#381e72"
    palette.link: Theme.settledScheme.primary || "#d0bcff"
    palette.toolTipBase: Theme.settledScheme.inverseSurface || "#e6e0e9"
    palette.toolTipText: Theme.settledScheme.inverseOnSurface || "#322f35"
    title: Application.displayName

    readonly property bool customTitle: Desktop.titlebar === "custom" && visibility !== Window.FullScreen
    readonly property bool framelessDrag: Desktop.titlebar !== "system" && Desktop.frame !== "off" && visibility !== Window.FullScreen
    readonly property bool topPlayer: Store.config.playerBarPosition === "PLAYER_BAR_POSITION_TOP"
    readonly property int playerHeight: UiPrefs.playerHeight(scene.width / uiScale)
    readonly property real uiScale: scene.width > 0 && scene.height > 0 && !compactWindow.active
        ? Math.min(scene.width / 720, scene.height / 480, UiPrefs.values.scale / 100) : 1
    readonly property real floatingInset: Nav.nowPlaying || !picked.visible ? 0
        : Math.ceil(picked.height + (picked.anchors.bottomMargin - bottomInset) / uiScale)
    Binding {
        target: Nav
        property: "floatingInset"
        value: window.floatingInset + (!Nav.nowPlaying && toasts.height > 0
            ? toasts.height + Theme.spacing.larger / window.uiScale
            : tips.active ? tips.height + Theme.spacing.larger / window.uiScale : 0)
    }
    readonly property int bottomInset: topPlayer ? 0 : playerHeight * uiScale
    readonly property bool macTitlebar: !!desktopHints.macTitlebar && !compactWindow.active
    readonly property real trafficLights: macTitlebar && visibility !== Window.FullScreen ? 80 : 0
    readonly property bool titleRow: customTitle || trafficLights > 0
    readonly property real titleRowHeight: titleRow ? toolbar.height * uiScale : 0
    readonly property real titlebarHeight: Nav.nowPlaying && full.anchors.topMargin === 0 && full.item
        ? full.item.titlebarHeight : toolbar.height * uiScale
    flags: Qt.Window | (macTitlebar ? Qt.ExpandedClientAreaHint | Qt.NoTitleBarBackgroundHint
        : Desktop.titlebar !== "system" ? Qt.FramelessWindowHint : 0)
    font.family: Theme.interfaceFont

    // A mapped Wayland surface can retain its previous decoration after a flags change.
    property bool remapPending: false
    Connections {
        target: Desktop
        function onTitlebarChanged() {
            if (window.wayland && (Desktop.plasma || Desktop.gnome) && window.visible) {
                window.remapPending = true
                Qt.callLater(window.remapFrame)
            }
        }
    }
    function remapFrame() {
        if (remapPending && (visibility === Window.Windowed || visibility === Window.Maximized)) {
            remapPending = false
            const maximized = visibility === Window.Maximized
            hide()
            if (maximized)
                showMaximized()
            else
                showNormal()
        }
    }

    StageWindow { id: stage; hostScreen: window.screen }
    Loader {
        active: Qt.platform.pluginName === "cocoa"
        sourceComponent: MacMenu { window: window }
    }
    Tray {
        id: tray
        objectName: "systemTray"
        window: window
        onInstalledChanged: if (!installed && !window.visible && !Nav.mini) showWindow()
    }
    HyprlandIntegration { window: window }
    Loader {
        active: Hyprland.available && UiPrefs.values.hyprLyrics && !!Store.track
        sourceComponent: LyricsOverlay {}
    }
    onClosing: close => {
        if (compactWindow.active) {
            close.accepted = false
            Nav.mini = false
            return
        }
        if (stage.visible)
            stage.close()
        if (tray.installed && !Desktop.mac) {
            close.accepted = false
            window.hide()
        }
    }

    readonly property var sectionPages: ({
        home: "HomePage.qml",
        discover: "DiscoverPage.qml",
        search: "SearchPage.qml",
        library: "LibraryPage.qml",
        radio: "RadioPage.qml",
        stats: "StatsPage.qml",
        downloads: "DownloadsPage.qml",
        settings: "SettingsPage.qml"
    })

    function showSection() { stack.show() }

    Connections {
        target: Nav
        function onSectionChanged() { window.showSection() }
        function onPushRequested() { stack.show(1) }
        function onBackRequested() { stack.show(-1) }
        function onReplaceRequested() { stack.show() }
        function onCopyRequested(text) {
            clipboard.text = text
            clipboard.selectAll()
            clipboard.copy()
            clipboard.text = ""
        }
        function onMenuRequested(entries, point) {
            const host = stage.active && stage.visible ? stage : window
            const popup = host === stage ? stage.popup : menu
            popup.entries = entries
            popup.x = Math.max(8, Math.min(Api.rtl ? point.x - popup.width * Desktop.uiScale : point.x, host.width - popup.width * Desktop.uiScale - 8))
            const tall = Math.min(entries.reduce((sum, entry) => sum + (entry.divider ? 9 : popup.rowHeight), 16) * Desktop.uiScale, host.height - 16)
            const below = host.height - point.y - 8
            popup.y = below >= tall ? Math.max(8, point.y) : Math.max(8, Math.min(point.y - tall, host.height - tall - 8))
            popup.open()
        }
    }

    property string opening: ""
    Connections {
        target: Store
        enabled: window.opening.length > 0
        function onTrackChanged() {
            if (!Store.track)
                return
            if (window.opening === "metadata")
                Nav.editRequested(Store.track)
            else if (window.opening === "artist")
                Nav.openArtistOf(Store.track)
            else
                Nav.openAlbum(Store.track.albumId, Store.track.album)
            window.opening = ""
        }
    }

    function acceptOpen(request) {
        openRequests.accept(request)
    }
    function reopen() {
        if (Nav.mini)
            Nav.mini = false
        if (visibility === Window.Minimized)
            showNormal()
        else if (!visible)
            show()
        raise()
        requestActivate()
    }
    OpenRequests {
        id: openRequests
        onRaiseWindow: window.reopen()
        onAddSource: offer => offered.startOffer(offer)
    }
    AddSourceDialog {
        id: offered
        onAdded: id => Store.selectSource(id)
    }

    Component.onCompleted: {
        const before = Nav.section
        for (const part of Daemon.page.split(",").filter(part => !!part)) {
            if (part === "nowplaying")
                Nav.nowPlaying = true
            else if (part.startsWith("style:"))
                Theme.forced = part.slice(6)
            else if (part === "system:dark" || part === "system:light")
                Desktop.colorScheme = part === "system:dark" ? Qt.ColorScheme.Dark : Qt.ColorScheme.Light
            else if (part.startsWith("nav:")) {
                Nav.position = part.slice(4)
                window.navPinned = true
            }
            else if (part === "minimum") {
                window.width = window.minimumWidth
                window.height = window.minimumHeight
            }
            else if (part === "nosetup")
                window.setupSkipped = true
            else if (part === "setup") {
                window.setupSkipped = true
                window.setupOpen = true
            } else if (part.startsWith("setup:")) {
                window.setupSkipped = true
                window.setupOpen = true
                window.setupStep = Number(part.slice(6))
            }
            else if (part === "queue" || part === "lyrics" || part === "panels")
                Nav.pane = part
            else if (sectionPages[part])
                Nav.section = part
            else if (part === "artist" || part === "album" || part === "metadata")
                window.opening = part
            else if (part.startsWith("genre:"))
                Qt.callLater(() => Nav.open("GenrePage", { genre: part.slice(6) }))
            else if (part.startsWith("catalog:")) {
                const [, kind, ...id] = part.split(":")
                Qt.callLater(() => Nav.open("CatalogPage", { kind: "CATALOG_ITEM_" + kind.toUpperCase(), itemId: id.join(":") }))
            }
            else if (part.startsWith("playlist:"))
                Qt.callLater(() => Nav.open("PlaylistPage", { playlistId: part.slice(9) }))
            else if (part.startsWith("search:")) {
                Nav.query = part.slice(7)
                Nav.section = "search"
            } else if (part.startsWith("library:")) {
                Nav.libraryTab = part.slice(8)
                Nav.section = "library"
            } else if (part === "scroll-shots")
                shot.step = 0
            else if (part.startsWith("shot:"))
                shot.path = part.slice(5)
            else if (part.startsWith("palette"))
                Qt.callLater(() => Nav.paletteRequested(part.slice(8)))
            else if (part === "toggle-library")
                Qt.callLater(window.toggleLibrary)
            else if (part === "shortcuts")
                Qt.callLater(() => Nav.shortcutsRequested())
            else if (part === "mini")
                Qt.callLater(() => Nav.mini = true)
            else if (part === "fullscreen")
                Qt.callLater(() => Nav.fullScreenRequested())
            else if (part.startsWith("settings:")) {
                const category = part.slice(9)
                SettingsIndex.themes = category === "themes"
                Nav.settings = SettingsIndex.themes ? "plugins" : SettingsIndex.categoryFor(category)
                Nav.section = "settings"
            }
        }
        if (Nav.section === before)
            showSection()
        checkSetup()
    }

    readonly property bool typing: activeFocusItem instanceof TextInput || activeFocusItem instanceof TextEdit

    Instantiator {
        model: Commands.list
        delegate: Shortcut {
            required property var modelData
            // Qt leaves Cmd with an arrow to the app, but in a field it moves the cursor.
            sequences: window.typing ? modelData.keys.filter(key => !["Ctrl+Left", "Ctrl+Right"].includes(key)) : modelData.keys
            autoRepeat: /^(player\.(seek|volume)|view\.zoom)/.test(modelData.id)
            context: Qt.ApplicationShortcut
            enabled: Store.connected && !window.setupOpen && !shortcutsSheet.recording && modelData.keys.length > 0 && (modelData.typing !== false || !window.typing) && (!window.popupOpen || modelData.typing !== false && /^(player\.|view\.zoom|app\.palette)/.test(modelData.id)) && !commandPalette.opened
            onActivated: Commands.run(modelData.id)
        }
    }
    readonly property bool popupOpen: Nav.openPopups > 0
    property int miniVisibility: Window.Windowed

    Shortcut {
        sequence: "Ctrl+B"
        // The floating panel is modal, and only application shortcuts reach past it to close it again.
        context: Qt.ApplicationShortcut
        enabled: Store.connected && UiPrefs.panelEnabled && !window.setupOpen
            && (!window.popupOpen || libraryPopup.visible && Nav.openPopups === 1) && !commandPalette.opened
        onActivated: window.toggleLibrary()
    }
    readonly property bool hasLibraryRows: (UiPrefs.values.pins && Store.pins.length > 0)
        || (UiPrefs.values.playlists && Store.panelEntries.length > 0)
    readonly property bool libraryVisible: librarySlot.open || libraryPopup.visible
    function toggleLibrary() {
        if (!UiPrefs.panelEnabled)
            return
        if (Nav.effectivePosition === "left" && !Nav.railVisible) {
            Nav.sidebarHidden = false
            if (librarySlot.open)
                return
        }
        if (libraryPopup.visible)
            libraryPopup.close()
        else if (UiPrefs.values.panelAlwaysVisible)
            return
        else if (!hasLibraryRows || !contentArea.fitsLibrary)
            libraryPopup.open()
        else
            UiPrefs.set("panel", !UiPrefs.values.panel)
    }
    Popup {
        id: libraryPopup
        objectName: "libraryPopup"
        parent: Overlay.overlay
        modal: true
        focus: true
        padding: 0
        readonly property PopupCount counter: PopupCount { shown: libraryPopup.visible }
        Overlay.modal: Rectangle { color: Theme.alpha(Theme.scrim, 0.45) }
        x: scene.x + (contentArea.rightPanel ? scene.width - width - Theme.paneGap * window.uiScale : Theme.paneGap * window.uiScale)
        y: scene.y + contentArea.y * window.uiScale + Theme.paneGap * window.uiScale
        width: Math.max(UiPrefs.defaults.panelWidth, UiPrefs.values.panelWidth) * window.uiScale
        height: contentArea.height * window.uiScale - Theme.paneGap * 2 * window.uiScale
        background: null
        contentItem: Loader {
            active: libraryPopup.visible
            sourceComponent: Item {
                PlaylistsPanel {
                    width: parent.width / window.uiScale
                    height: parent.height / window.uiScale
                    transformOrigin: Item.TopLeft
                    scale: window.uiScale
                    onRight: contentArea.rightPanel
                    floating: true
                    onNavigated: libraryPopup.close()
                }
            }
        }
    }
    Shortcut {
        sequence: "Escape"
        enabled: !shortcutsSheet.recording && !commandPalette.opened && !window.popupOpen && !window.typing
        onActivated: {
            if (Nav.mini)
                Nav.mini = false
            else if (Nav.nowPlaying)
                Nav.nowPlaying = false
            else if (Nav.selectionCount > 0)
                Nav.clearSelection()
            else if (Nav.pane)
                Nav.pane = ""
            else if (window.visibility === Window.FullScreen)
                window.showNormal()
            else
                scene.forceActiveFocus()
        }
    }

    MouseHistory {
        parent: scene
        z: 25
        enabled: Store.connected && !window.setupOpen && !window.popupOpen && !commandPalette.opened
    }

    function windowMenu(anchor, x, y) {
        // Qt's Wayland menu follows the pointer, even for a keyboard activation.
        if (Desktop.hints.waylandFrame && !keyboardNavigation) {
            window.windowMenuRequested()
            return
        }
        Nav.menu([
            { label: Api.t("minimize"), action: () => window.showMinimized() },
            { label: window.visibility === Window.Maximized ? Api.t("restore_window") : Api.t("maximize"),
                action: () => window.toggleMaximized() },
            { divider: true },
            { label: Api.t("close"), action: () => window.close() }
        ], anchor, x, y)
    }

    function toggleMaximized() {
        if (visibility === Window.Maximized)
            showNormal()
        else
            showMaximized()
    }

    // Blur a static silhouette, so playback never invalidates the window shadow.
    Rectangle {
        anchors.fill: scene
        visible: window.shadowMargin > 0
        radius: Desktop.windowRadius
        color: Theme.shadow
        layer.enabled: visible
        layer.effect: MultiEffect {
            shadowEnabled: true
            shadowBlur: 0.85
            blurMax: 18
            shadowVerticalOffset: 5
            shadowOpacity: window.active ? 0.45 : 0.22
        }
    }

    // Item grabs exclude the native window clear color. Paint the gaps between panes too.
    Rectangle {
        id: scene
        objectName: "scene"
        visible: !compactWindow.active
        anchors.fill: parent
        anchors.margins: window.shadowMargin
        color: Theme.chrome
        layer.enabled: window.shadowMargin > 0
        layer.effect: MultiEffect {
            maskEnabled: true
            maskSource: windowMask
            maskThresholdMin: 0.5
            maskSpreadAtMin: 1
        }
    }
    RoundedMask {
        id: windowMask
        parent: scene
        radius: Desktop.windowRadius
        layer.enabled: window.shadowMargin > 0
    }

    Rectangle {
        anchors.fill: scene
        visible: window.shadowMargin > 0
        z: 49
        radius: Desktop.windowRadius
        color: "transparent"
        border.width: 1
        border.color: Theme.alpha(Theme.m3onSurface, 0.15)
    }

    Repeater {
        model: !window.tiled && !compactWindow.active && window.framelessDrag && window.visibility === Window.Windowed
            ? [Qt.LeftEdge, Qt.TopEdge, Qt.RightEdge, Qt.BottomEdge, Qt.LeftEdge | Qt.TopEdge,
               Qt.RightEdge | Qt.TopEdge, Qt.LeftEdge | Qt.BottomEdge, Qt.RightEdge | Qt.BottomEdge] : []
        delegate: MouseArea {
            required property int modelData
            readonly property bool horizontal: !!(modelData & (Qt.LeftEdge | Qt.RightEdge))
            readonly property bool vertical: !!(modelData & (Qt.TopEdge | Qt.BottomEdge))
            z: 50
            readonly property int inset: window.inputInset
            readonly property int grip: window.shadowMargin ? 7 : 5
            width: horizontal ? (vertical ? grip * 2 : grip) : parent.width - 2 * inset
            height: vertical ? (horizontal ? grip * 2 : grip) : parent.height - 2 * inset
            x: modelData & Qt.RightEdge ? parent.width - width - inset : inset
            y: modelData & Qt.BottomEdge ? parent.height - height - inset : inset
            cursorShape: !horizontal ? Qt.SizeVerCursor : !vertical ? Qt.SizeHorCursor
                : (modelData === (Qt.LeftEdge | Qt.TopEdge) || modelData === (Qt.RightEdge | Qt.BottomEdge))
                    ? Qt.SizeFDiagCursor : Qt.SizeBDiagCursor
            onPressed: window.startSystemResize(modelData)
        }
    }

    Rectangle {
        id: headerBackground
        parent: scene
        visible: toolbar.visible && Nav.hasBar
        width: scene.width
        height: toolbar.height * window.uiScale
        color: Theme.material ? stack.currentItem?.scrollEdges?.headerTone ?? Theme.surface : Theme.surface
        Behavior on color { ColorAnimation { duration: Theme.anim.effects } }
    }

    GridLayout {
        id: frame
        z: 1
        parent: scene
        width: parent.width / window.uiScale
        height: parent.height / window.uiScale
        transformOrigin: Item.TopLeft
        scale: window.uiScale
        rowSpacing: 0
        columnSpacing: 0
        columns: 1

        RowLayout {
            id: toolbar
            z: 1
            Layout.fillWidth: true
            Layout.row: 0
            Layout.column: 0
            spacing: 0
            visible: window.titleRow || Nav.hasBar
            Layout.leftMargin: window.trafficLights / window.uiScale
            // GTK and libadwaita header bars put the end button group at the left in RTL.
            LayoutMirroring.enabled: Desktop.gnome && contentArea.rtl

            WindowButtons { id: leftButtons; side: 0; host: window }
            TopBar {
                objectName: "kopuzToolbar"
                interactive: Store.connected && !window.setupOpen
                color: headerBackground.color
                Layout.fillWidth: true
                Layout.minimumWidth: 0
                visible: Nav.hasBar && (!Theme.material || Nav.preferredPosition === "top")
                LayoutMirroring.enabled: contentArea.rtl
                LayoutMirroring.childrenInherit: true
                dragWindow: window.framelessDrag || window.titleRow
            }
            MaterialTopBar {
                objectName: "materialToolbar"
                interactive: Store.connected && !window.setupOpen
                color: headerBackground.color
                Layout.fillWidth: true
                Layout.minimumWidth: 0
                visible: Theme.material && Nav.preferredPosition === "left" && Nav.hasBar
                LayoutMirroring.enabled: contentArea.rtl
                LayoutMirroring.childrenInherit: true
                dragWindow: window.framelessDrag || window.titleRow
            }
            Rectangle {
                color: Theme.chrome
                visible: window.titleRow && !Nav.hasBar
                Layout.fillWidth: true
                Layout.preferredHeight: 36
                AppText {
                    anchors.verticalCenter: parent.verticalCenter
                    readonly property real balance: ((rightButtons.visible ? rightButtons.width + 12 : 0)
                        + (controls.visible ? controls.width + 8 : 0)
                        - (leftButtons.visible ? leftButtons.width + 12 : 0)
                        - window.trafficLights / window.uiScale)
                        * (toolbar.LayoutMirroring.enabled ? -1 : 1)
                    x: Math.max(0, balance) + 12
                    width: Math.max(0, parent.width - Math.abs(balance) - 24)
                    horizontalAlignment: Text.AlignHCenter
                    text: window.title
                    elide: Text.ElideRight
                    font.pixelSize: Theme.font.normal
                    font.weight: Font.DemiBold
                    color: Theme.m3onSurface
                }
                WindowDrag {}
            }
            WindowButtons { id: rightButtons; side: 1; host: window }
            RowLayout {
                id: controls
                visible: window.customTitle && !Desktop.gnome && !Desktop.plasma
                Layout.rightMargin: 8
                spacing: 4
                IconButton { icon: "remove"; size: 32; tip: Api.t("minimize"); onClicked: window.showMinimized() }
                IconButton {
                    icon: "open_full"
                    size: 32
                    tip: window.visibility === Window.Maximized ? Api.t("restore_window") : Api.t("maximize")
                    onClicked: window.toggleMaximized()
                }
                IconButton {
                    icon: "close"
                    kind: "filled"
                    filledColor: containsMouse ? Theme.errorFill : Theme.secondaryContainer
                    iconColor: containsMouse ? Theme.m3onError : Theme.m3onSecondaryContainer
                    size: 32
                    tip: Api.t("close")
                    onClicked: window.close()
                }
            }
        }

        StatusBanner {
            id: status
            enabled: Store.connected && !window.setupOpen
            room: Math.max(Theme.toolbarButton, frame.height - window.playerHeight - Theme.minimumPageWidth * 0.7)
            Layout.row: window.topPlayer ? 2 : 1
            Layout.column: 0
            Layout.fillWidth: true
            Layout.margins: implicitHeight > 0 ? Theme.spacing.smaller : 0
        }

        GridLayout {
            id: contentArea
            enabled: Store.connected && !window.setupOpen
            Layout.row: window.topPlayer ? 3 : 2
            Layout.column: 0
            Layout.fillWidth: true
            Layout.fillHeight: true
            Layout.minimumWidth: 0
            Layout.minimumHeight: 0
            readonly property bool rtl: Api.rtl
            readonly property bool rightPanel: (UiPrefs.values.panelSide === "right") !== rtl
            readonly property bool hasSidebar: !Theme.material && Nav.railVisible
            readonly property bool merged: Nav.railVisible
            readonly property bool topNav: Nav.effectivePosition === "top"
            readonly property bool compactRail: rail.visible && !rail.expanded
            readonly property real inset: Theme.material ? Theme.paneGap : 0
            readonly property bool railRight: UiPrefs.panelEnabled ? rightPanel : rtl
            readonly property real dockSize: !Nav.pane ? 0
                : Nav.paired && Nav.canPair ? UiPrefs.values.queueWidth + UiPrefs.values.lyricsWidth + Theme.paneGap
                : Nav.pane === "lyrics" ? UiPrefs.values.lyricsWidth : UiPrefs.values.queueWidth
            readonly property real room: frame.width - (dockSize ? dockSize + Theme.paneGap : 0) - Theme.minimumPageWidth - inset * 3
            // Below this the merged list is a sliver that shows less than two rows.
            readonly property bool roomy: !merged || height - navMaxHeight >= 2 * Theme.navRowHeight + 4 * Theme.spacing.normal
            readonly property bool fitsLibrary: roomy && (compactRail || playlists.desired + (merged ? 0 : Theme.paneGap) <= room)
            onFitsLibraryChanged: if (fitsLibrary && window.hasLibraryRows && UiPrefs.panelOpen && libraryPopup.visible) libraryPopup.close()
            readonly property real navWidth: {
                const preferred = librarySlot.open && !compactRail ? playlists.desired
                    : Theme.material ? rail.implicitWidth : sidebar.implicitWidth
                const minimum = rail.visible && rail.expanded ? rail.minimumExpandedWidth : 0
                return Math.min(preferred, Math.max(minimum, frame.width - Theme.minimumPageWidth - inset * 3))
            }
            rowSpacing: 0
            columnSpacing: 0
            columns: 3

            readonly property real navMaxHeight: Math.max(240, Math.round((frame.height - window.playerHeight - (toolbar.visible ? toolbar.height : 0) - status.implicitHeight) * 0.58))

            NavRail {
                id: rail
                objectName: "navigationRail"
                onRight: contentArea.railRight
                Layout.row: 0
                Layout.column: contentArea.railRight ? 2 : 0
                Layout.fillHeight: !librarySlot.visible
                Layout.maximumHeight: Layout.fillHeight ? Infinity : contentArea.navMaxHeight
                Layout.preferredWidth: contentArea.navWidth
                Layout.leftMargin: onRight ? 0 : contentArea.inset
                Layout.rightMargin: onRight ? contentArea.inset : 0
                visible: Theme.material && Nav.railVisible
            }
            KopuzSidebar {
                id: sidebar
                objectName: "navigationSidebar"
                onRight: contentArea.railRight
                Layout.row: 0
                Layout.column: contentArea.railRight ? 2 : 0
                Layout.fillHeight: !librarySlot.visible
                Layout.maximumHeight: Layout.fillHeight ? Infinity : contentArea.navMaxHeight
                Layout.preferredWidth: contentArea.navWidth
                visible: contentArea.hasSidebar
            }
            // With navigation across the top the playlists panel is the only sidebar.
            PanelToggle {
                visible: available && contentArea.topNav && !librarySlot.visible
                Layout.row: 0
                Layout.column: contentArea.rightPanel ? 2 : 0
                Layout.alignment: Qt.AlignTop
                Layout.margins: Theme.spacing.small
            }
            PaneSlot {
                id: librarySlot
                onOpenChanged: if (open && libraryPopup.visible) libraryPopup.close()
                open: (contentArea.topNav || contentArea.merged) && UiPrefs.panelEnabled
                    && UiPrefs.panelOpen && (UiPrefs.values.panelAlwaysVisible
                        || (window.hasLibraryRows && (playlists.resizing || contentArea.fitsLibrary)))
                resizing: playlists.resizing || contentArea.merged
                span: contentArea.merged ? contentArea.navWidth : playlists.width + Theme.paneGap
                Layout.row: contentArea.merged ? 1 : 0
                Layout.column: contentArea.rightPanel ? 2 : 0
                Layout.leftMargin: contentArea.merged && !contentArea.rightPanel ? contentArea.inset : 0
                Layout.rightMargin: contentArea.merged && contentArea.rightPanel ? contentArea.inset : 0
                Layout.topMargin: contentArea.inset
                Layout.bottomMargin: contentArea.inset

                PlaylistsPanel {
                    id: playlists
                    objectName: "playlistPanel"
                    merged: contentArea.merged
                    compactRail: contentArea.compactRail
                    onRight: contentArea.rightPanel
                    width: merged ? parent.width : UiPrefs.values.panelAlwaysVisible && !contentArea.fitsLibrary
                        ? UiPrefs.railWidth : desired
                    height: parent.height
                    readonly property real gap: merged ? 0 : Theme.paneGap - contentArea.inset
                    x: onRight ? gap : parent.width - width - gap
                }
            }

            RowLayout {
                id: workspace
                Layout.row: 0
                Layout.rowSpan: contentArea.merged && librarySlot.visible ? 2 : 1
                Layout.column: 1
                Layout.margins: contentArea.inset
                Layout.minimumWidth: 0
                Layout.minimumHeight: 0
                Layout.fillWidth: true
                Layout.fillHeight: true
                layoutDirection: (UiPrefs.values.queueSide === "left") !== contentArea.rtl ? Qt.RightToLeft : Qt.LeftToRight
                spacing: 0
                readonly property bool compact: width < 400 + contentArea.dockSize + Theme.paneGap
                PaneSurface {
                    Layout.fillWidth: true
                    Layout.fillHeight: true
                    Layout.minimumWidth: 0
                    id: pageSurface
                    objectName: "pageSurface"

                    Backdrop { anchors.fill: parent }

                    Rectangle {
                        anchors.fill: parent
                        radius: parent.radius
                        visible: Theme.wash.a > 0 && !Theme.flat
                        opacity: Theme.wash.a
                        gradient: Gradient {
                            GradientStop { position: 0; color: Theme.alpha(Theme.wash, 0.16) }
                            GradientStop { position: 1; color: Theme.alpha(Theme.wash, Theme.ambient === "glow" ? 0 : 0.08) }
                        }
                    }

                    PageHost {
                        id: stack
                        LayoutMirroring.enabled: contentArea.rtl
                        LayoutMirroring.childrenInherit: true
                        objectName: "pageHost"
                        sections: window.sectionPages
                        anchors.horizontalCenter: parent.horizontalCenter
                        anchors.top: parent.top
                        anchors.bottom: parent.bottom
                        width: Math.min(parent.width, UiPrefs.pageLimit)
                        enabled: !scrim.visible
                    }
                    MouseArea {
                        anchors.fill: parent
                        acceptedButtons: Qt.NoButton
                        enabled: stack.width < width && !stack.frozen
                        onWheel: event => {
                            const target = stack.currentItem?.scrollEdges?.viewport?.wheel
                            if (!target || (event.x >= stack.x && event.x <= stack.x + stack.width))
                                event.accepted = false
                            else target.route(event)
                        }
                    }
                    Rectangle {
                        id: scrim
                        objectName: "paneScrim"
                        anchors.fill: parent
                        z: 4
                        radius: Theme.paneRadius
                        color: Theme.alpha(Theme.scrim,0.45)
                        visible: workspace.compact && !!Nav.pane
                        MouseArea {
                            anchors.fill: parent
                            onClicked: Nav.pane = ""
                            onWheel: event => event.accepted = true
                        }
                    }

                    Rectangle {
                        id: backBar
                        LayoutMirroring.enabled: Api.rtl
                        LayoutMirroring.childrenInherit: true
                        anchors.top: stack.top
                        anchors.horizontalCenter: stack.horizontalCenter
                        width: stack.width
                        height: backButton.size + Theme.spacing.normal * 2
                        visible: stack.depth > 1 && !Nav.hasBar
                        readonly property var page: stack.currentItem
                        readonly property bool raised: !!page?.scrollEdges?.before
                        radius: Theme.paneRadius
                        bottomLeftRadius: 0
                        bottomRightRadius: 0
                        color: raised ? page.scrollEdges.headerTone : "transparent"
                        Behavior on color { ColorAnimation { duration: Theme.anim.effects } }
                        z: 2

                        RowLayout {
                            anchors.fill: parent
                            anchors.margins: Theme.spacing.normal
                            spacing: Theme.spacing.normal
                            IconButton {
                                id: backButton
                                icon: "back"
                                kind: backBar.raised ? "standard" : "tonal"
                                tip: Commands.tip("nav.back", Api.t("go_back"))
                                onClicked: Nav.backOrParent()
                            }
                            Cover {
                                visible: backBar.raised && !!backBar.page?.barPlay
                                Layout.preferredHeight: backButton.size
                                Layout.preferredWidth: backButton.size
                                artwork: backBar.page?.detail?.artwork || null
                                icon: "person"
                                radius: width / 2
                            }
                            AppText {
                                Layout.fillWidth: true
                                text: backBar.raised ? backBar.page?.barTitle || "" : ""
                                font.pixelSize: Theme.font.title
                                color: Theme.m3onSurface
                                elide: Text.ElideRight
                            }
                            IconButton {
                                visible: backBar.raised && !!backBar.page?.barPlay
                                icon: "play"
                                tip: Api.t("play")
                                onClicked: backBar.page.barPlay()
                            }
                        }
                    }
                    Binding {
                        target: backBar.page?.scrollEdges ?? null
                        property: "barInset"
                        value: backBar.visible && backBar.raised ? backBar.height : 0
                        when: !!backBar.page?.scrollEdges
                    }
                }

                Binding {
                    target: Nav
                    property: "canPair"
                    value: Theme.material && workspace.width >= 1180
                }

                SidePane {
                    kind: Nav.pane === "panels" ? "panels" : "queue"
                    available: workspace.width
                    floatingLayer: workspace.compact ? pageSurface : null
                    onLeft: workspace.layoutDirection === Qt.RightToLeft
                    otherWidth: lyricsSide.width
                }
                SidePane {
                    id: lyricsSide
                    kind: "lyrics"
                    available: workspace.width
                    floatingLayer: workspace.compact ? pageSurface : null
                    onLeft: workspace.layoutDirection === Qt.RightToLeft
                    otherWidth: 0
                }
            }
        }

        Loader {
            Layout.fillWidth: true
            id: barLoader
            enabled: Store.connected && !window.setupOpen
            objectName: "playerLoader"
            z: 1
            Layout.preferredHeight: window.playerHeight
            Layout.column: 0
            Layout.row: window.topPlayer ? 1 : 3
            source: "PlayerBar.qml"
        }
    }

    Loader {
        id: full
        enabled: Store.connected
        parent: scene
        anchors.fill: parent
        anchors.topMargin: Store.config.fullscreenUsePlayerBar && window.topPlayer ? (frame.height - contentArea.height) * window.uiScale : 0
        anchors.bottomMargin: Store.config.fullscreenUsePlayerBar ? window.bottomInset : 0
        z: 10
        objectName: "nowPlayingLoader"
        active: Nav.nowPlaying || opacity > 0
        opacity: Nav.nowPlaying ? 1 : 0
        sourceComponent: NowPlaying {
            leadingInset: Store.config.fullscreenUsePlayerBar && window.topPlayer ? 0 : window.trafficLights
            host: full.anchors.topMargin > 0 ? null : window
            flightLayer: scene
            barCover: barLoader.item?.coverSlot ?? null
            progress: full.opacity
        }
        Behavior on opacity {
            NumberAnimation {
                objectName: "sheetTransition"
                duration: Theme.spatial && Nav.nowPlaying ? Theme.anim.large : Theme.anim.normal
                easing.type: Easing.BezierSpline
                easing.bezierCurve: Theme.curve.standard
            }
        }
    }

    property bool setupUnprompted: false
    property bool setupComplete: false
    property bool setupOpen: false
    property int setupStep: 0
    property bool setupSkipped: false
    property bool navPinned: false
    property bool setupChecked: false
    property int setupEpoch: 0
    Connections {
        target: Store
        function onConnectedChanged() {
            if (Store.connected) {
                window.checkSetup()
            } else {
                window.setupChecked = false
                Nav.setupDecided = false
                window.setupEpoch++
            }
        }
        function onRestartRequested() { Qt.quit() }
    }
    Connections {
        target: Nav
        function onSetupRequested() {
            if (window.setupOpen) return
            window.setupUnprompted = false
            Api.call("SetFrontendPrefs", {frontend:"qt", entries:[{key:"setup_complete", value:"false"}]},
                () => window.setupComplete = false)
            window.setupStep = 0
            window.setupOpen = true
        }
    }
    function adoptGpuiNav(revision = Nav.positionRevision) {
        if (navPinned || revision !== Nav.positionRevision) return
        Api.call("GetFrontendPrefs", { frontend: "gpui" }, reply => {
            if (window.navPinned || revision !== Nav.positionRevision) return
            const nav = (reply.prefs || []).find(pref => pref.key === "nav")
            if (!nav)
                return
            try {
                if (JSON.parse(nav.value).position === "left")
                    Nav.position = Qt.binding(() => UiPrefs.defaults.navPosition || "left")
            } catch (ignored) {
                Store.retryError({}, () => window.adoptGpuiNav(revision))
            }
        }, error => {
            if (window && !window.navPinned && revision === Nav.positionRevision)
                Store.retryError(error, () => window.adoptGpuiNav(revision))
        })
    }

    property bool geometryRestored: false
    property var normalGeometry: null
    function restoreGeometry(pref) {
        geometryRestored = true
        if (shot.path || compactWindow.saved || Daemon.page.split(",").includes("minimum")) return
        if (!pref) {
            if (!wayland && screen) {
                x = screen.virtualX + Math.max(0, Math.round((screen.width - width) / 2))
                y = screen.virtualY + Math.max(0, Math.round((screen.height - height) / 2))
            }
            return
        }
        let saved
        try {
            saved = JSON.parse(pref.value)
        } catch (ignored) {
            return
        }
        normalGeometry = saved
        // The compositor sizes a tile. Asking for another size draws past its edge.
        if (tiled) return
        const screens = Application.screens
        let targetScreen = null
        if (saved.x !== undefined && saved.y !== undefined) {
            for (const item of screens) {
                if (saved.x + 80 >= item.virtualX && saved.x <= item.virtualX + item.width - 80
                        && saved.y + 80 >= item.virtualY && saved.y <= item.virtualY + item.height - 80) {
                    targetScreen = item
                    break
                }
            }
        }
        const screenWidth = targetScreen?.width || Screen.desktopAvailableWidth || 1920
        const screenHeight = targetScreen?.height || Screen.desktopAvailableHeight || 1080
        if (saved.width > 0 && saved.height > 0) {
            width = Math.max(minimumWidth, Math.min(saved.width, screenWidth) + 2 * shadowMargin)
            height = Math.max(minimumHeight, Math.min(saved.height, screenHeight) + 2 * shadowMargin)
        }
        if (targetScreen) {
            x = Math.max(targetScreen.virtualX, Math.min(saved.x, targetScreen.virtualX + targetScreen.width - 80))
            y = Math.max(targetScreen.virtualY, Math.min(saved.y, targetScreen.virtualY + targetScreen.height - 80))
        } else if (saved.x !== undefined && saved.y !== undefined && saved.x >= 0 && saved.y >= 0
                && saved.x < screenWidth - 80 && saved.y < screenHeight - 80) {
            x = saved.x
            y = saved.y
        }
        if (saved.maximized)
            showMaximized()
    }
    function noteGeometry() {
        if (!geometryRestored || compactWindow.saved || tiled)
            return
        if (visibility === Window.Windowed || visibility === Window.Maximized)
            geometrySave.restart()
    }
    onWidthChanged: noteGeometry()
    onHeightChanged: noteGeometry()
    onXChanged: noteGeometry()
    onYChanged: noteGeometry()
    onVisibilityChanged: {
        if (remapPending)
            Qt.callLater(window.remapFrame)
        noteGeometry()
    }
    Timer {
        id: geometrySave
        interval: 800
        onTriggered: {
            // The tiled state arrives after the resize it came with.
            if (window.tiled || compactWindow.saved) return
            if (window.visibility === Window.Windowed)
                window.normalGeometry = { x: window.x, y: window.y, width: window.width - 2 * window.shadowMargin, height: window.height - 2 * window.shadowMargin }
            const value = Object.assign({}, window.normalGeometry, { maximized: window.visibility === Window.Maximized })
            UiPrefs.write([{ key: "window", value: JSON.stringify(value) }])
        }
    }

    function checkSetup() {
        if (setupChecked || !Store.connected)
            return
        setupChecked = true
        const epoch = setupEpoch
        const revision = Nav.positionRevision
        Api.call("GetFrontendPrefs", { frontend: "qt" }, reply => {
            if (epoch !== window.setupEpoch) return
            const prefs = reply.prefs || []
            const start = UiPrefs.config.values?.start
                ?? prefs.find(pref => pref.key === "ui.start")?.value
                ?? UiPrefs.config.defaults?.start
            if (!Daemon.page && !openRequests.pending.length && start && Nav.section === "home") {
                try {
                    const id = start.startsWith('"') ? JSON.parse(start) : start
                    if (id !== "home" && Nav.destinations.some(item => item.id === id))
                        Nav.destination(id)
                } catch (ignored) {}
            }
            const done = prefs.some(pref => pref.key === "setup_complete" && pref.value.trim() === "true")
            Nav.setupDecided = true
            window.setupComplete = done
            if (!done && !window.setupSkipped && !window.setupOpen) {
                window.setupUnprompted = true
                window.setupOpen = true
            }
            window.restoreGeometry(prefs.find(pref => pref.key === "window"))
            const sort = prefs.find(pref => pref.key === "library_sort")
            if (sort) {
                try {
                    Nav.librarySort = Object.assign({}, Nav.librarySort, JSON.parse(sort.value))
                } catch (ignored) {}
            }
            const position = prefs.find(pref => pref.key === "nav_position")
            openRequests.ready = true
            if (window.navPinned || revision !== Nav.positionRevision)
                return
            if (position)
                Nav.position = position.value === "left" ? "left" : "top"
            else
                window.adoptGpuiNav()
        }, error => {
            if (epoch !== window.setupEpoch) return
            Store.retryError(error, window.checkSetup)
            window.setupChecked = false
            openRequests.ready = true
        })
    }
    Loader {
        anchors.fill: parent
        anchors.topMargin: window.titleRowHeight
        z: 30
        parent: scene
        active: window.setupOpen
        sourceComponent: Setup {
            unprompted: window.setupUnprompted
            step: window.setupStep
            onFinished: {
                window.setupComplete = true
                window.setupOpen = false
            }
        }
    }

    Timer {
        id: shot
        property string path: ""
        property int step: -1
        property bool settled: false
        interval: step < 0 ? 7000 : step === 0 ? 3000 : 450
        running: path.length > 0
        function position(item, fraction) {
            if (!item || !item.visible)
                return
            if (item instanceof Flickable) {
                if (item.contentHeight + item.topMargin + item.bottomMargin > item.height)
                    item.contentY = item.originY - item.topMargin + fraction * (item.contentHeight + item.topMargin + item.bottomMargin - item.height)
                if (item.contentWidth + item.leftMargin + item.rightMargin > item.width)
                    item.contentX = item.originX - item.leftMargin + fraction * (item.contentWidth + item.leftMargin + item.rightMargin - item.width)
            }
            for (const child of item.children)
                position(child, fraction)
        }
        onTriggered: {
            const target = compactWindow.item || miniLoader.item?.controls || scene
            const overlay = frame.Overlay.overlay
            if (step >= 0 && step % 2 === 0) {
                position(target, step / 4)
                position(overlay, step / 4)
                ++step
                restart()
                return
            }
            // The first jump can fetch another page or refine a delegate height estimate.
            if (step === 5 && !settled) {
                settled = true
                position(target, 1)
                position(overlay, 1)
                restart()
                return
            }
            const output = step < 0 ? path : path.replace(/\.png$/, "-" + ["start", "middle", "end"][(step - 1) / 2] + ".png")
            function saveFrame() {
                target.grabToImage(result => {
                    result.saveToFile(output)
                    if (shot.step < 0 || shot.step === 5)
                        Qt.quit()
                    else {
                        ++shot.step
                        shot.restart()
                    }
                })
            }
            // The native overlay itself has no QML engine to handle grabToImage.
            const popup = overlay?.visible ? Array.from(overlay.children).reverse().find(item => item.visible && item.contentItem) : null
            if (!popup || !popup.contentItem.grabToImage(top => {
                top.saveToFile(output.replace(/\.png$/, "-overlay.png"))
                saveFrame()
            }))
                saveFrame()
        }
    }

    Palette { id: commandPalette }
    ShortcutReference { id: shortcutReference }
    ShortcutsSheet { id: shortcutsSheet }
    SourceLogin {}
    UploadDialog { id: uploader }
    DownloadDialog { id: urlDownload }
    PlaylistDetailsDialog { id: playlistDetails }
    Shortcut {
        sequence: StandardKey.SelectAll
        enabled: !shortcutsSheet.recording && !window.typing && !!Nav.listFocus
        onActivated: Nav.listFocus.all()
    }

    Connections {
        target: Nav
        function onPaletteRequested(query) { commandPalette.show(query) }
        function onShortcutsRequested() { shortcutReference.open() }
        function onShortcutEditorRequested() {
            if (Desktop.touchNavigation) shortcutReference.open()
            else shortcutsSheet.open()
        }
        function onDownloadUrl() { urlDownload.show() }
        function onUploadRequested(source) { uploader.start(source) }
        function onDetailsRequested(playlist) { playlistDetails.start(playlist) }
        function onStageRequested() { stage.toggle() }
        function onFullScreenRequested() {
            if (window.visibility === Window.FullScreen)
                window.showNormal()
            else
                window.showFullScreen()
        }
        function onSectionReset() { window.showSection() }
        function onBatchEditRequested(tracks) { editor.editAll(tracks) }
        function onFileRequested(spec) {
            filePicker.spec = spec
            filePicker.title = spec.title || ""
            filePicker.nameFilters = spec.nameFilters || []
            filePicker.fileMode = spec.save ? FileDialog.SaveFile : FileDialog.OpenFile
            filePicker.currentFolder = StandardPaths.writableLocation(StandardPaths.MusicLocation)
            if (spec.name)
                filePicker.selectedFile = filePicker.currentFolder + "/" + spec.name
            filePicker.open()
        }
        function onMiniChanged() {
            if (Nav.mini) {
                miniLoader.active = true
                if (miniLoader.item) {
                    miniLoader.item.present(window.screen)
                    if (miniLoader.item.visible) {
                        if (UiPrefs.values.miniHidesMain) {
                            window.miniVisibility = window.visibility
                            window.hide()
                        }
                        return
                    }
                }
                miniLoader.active = false
                compactWindow.shrink()
            } else {
                miniLoader.active = false
                compactWindow.restore()
                if (!window.visible)
                    window.visibility = [Window.Maximized, Window.FullScreen].includes(window.miniVisibility)
                        ? window.miniVisibility : Window.Windowed
                if (Store.connected) {
                    window.raise()
                    window.requestActivate()
                }
            }
        }
    }

    FileDialog {
        id: filePicker
        property var spec: ({})
        onAccepted: {
            const path = Api.localPath(selectedFile)
            if (spec.done)
                spec.done(path)
        }
    }

    Loader {
        id: miniLoader
        active: false
        sourceComponent: MiniPlayer { mainVisible: window.visible; onExpand: Nav.mini = false }
    }

    Loader {
        id: compactWindow
        objectName: "miniFallback"
        active: false
        anchors.fill: parent
        z: 100
        property var saved: null
        sourceComponent: MiniControls { onExpand: Nav.mini = false }
        function shrink() {
            saved = { x: window.x, y: window.y, width: window.width, height: window.height,
                maxWidth: window.maximumWidth, maxHeight: window.maximumHeight, visibility: window.visibility }
            geometrySave.stop()
            window.showNormal()
            active = true
            window.maximumWidth = window.minimumWidth
            window.maximumHeight = window.minimumHeight
            window.width = window.minimumWidth
            window.height = window.minimumHeight
        }
        function restore() {
            if (!saved) return
            window.maximumWidth = saved.maxWidth
            window.maximumHeight = saved.maxHeight
            active = false
            window.width = saved.width
            window.height = saved.height
            window.x = saved.x
            window.y = saved.y
            window.visibility = saved.visibility
            saved = null
        }
    }

    SelectionBar {
        id: picked
        LayoutMirroring.enabled: Api.rtl
        LayoutMirroring.childrenInherit: true
        parent: scene
        zoom: window.uiScale
        transformOrigin: Item.Bottom
        anchors.horizontalCenter: parent.horizontalCenter
        anchors.bottom: parent.bottom
        anchors.bottomMargin: window.bottomInset + 16
        z: 15
    }

    Loader {
        id: tips
        parent: scene
        active: window.setupComplete && !UiPrefs.values.tipsClosed && !window.setupOpen
            && !Nav.nowPlaying && !Nav.mini && !Nav.selectionCount && !toasts.height
        anchors.right: parent.right
        anchors.rightMargin: Theme.spacing.larger
        scale: window.uiScale
        transformOrigin: Item.BottomRight
        anchors.bottom: parent.bottom
        anchors.bottomMargin: window.bottomInset + Theme.spacing.larger
        z: 16
        sourceComponent: FirstTips {}
    }
    Toast {
        id: toasts
        parent: scene
        scale: window.uiScale
        transformOrigin: Nav.nowPlaying ? Item.Top : Item.Bottom
        // Swapping top and bottom anchors sets both for a moment, which stretches the column for good.
        y: Nav.nowPlaying ? Theme.spacing.larger
            + (window.topPlayer && Store.config.fullscreenUsePlayerBar ? full.anchors.topMargin
                : window.trafficLights > 0 ? window.titlebarHeight : 0)
            : parent.height - height - window.bottomInset - Theme.spacing.larger - window.floatingInset * window.uiScale
        anchors.horizontalCenter: parent.horizontalCenter
        z: 20
    }

    Menu {
        id: menu
        objectName: "contextMenu"
        parent: Overlay.overlay
        margins: window.shadowMargin + 8
    }

    TextEdit {
        id: clipboard
        visible: false
    }

    Connections {
        target: Nav
        function onPromptRequested(spec) {
            const prompt = promptComponent.createObject(window.contentItem, {spec})
            prompt.show()
        }
        function onEditRequested(track) { editor.edit(track) }
        function onFolderRequested(done) {
            folderPicker.done = done
            folderPicker.open()
        }
    }

    Component {
        id: promptComponent
        PromptDialog { onClosed: destroy() }
    }

    EditInfoDialog {
        id: editor
    }

    FolderDialog {
        id: folderPicker
        property var done: null
        onAccepted: {
            const path = Api.localPath(selectedFolder)
            if (done)
                done(path)
        }
    }

    ConnectionState {
        waitingForSetup: Store.connected && !window.setupSkipped && !openRequests.ready
        parent: scene
        anchors.fill: parent
        anchors.topMargin: window.titleRowHeight
        z: 40
    }
}
