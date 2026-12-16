import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Layouts
import QtQuick.Dialogs
import QtQuick.Effects
import QtCore
import Kopuz

ApplicationWindow {
    id: window
    property var desktopHints: ({})
    Binding { target: Desktop; property: "hints"; value: window.desktopHints }
    readonly property bool wayland: Qt.platform.pluginName.startsWith("wayland")
    readonly property bool transparentFrame: Desktop.gnome && wayland && Desktop.titlebar === "custom"
    readonly property int shadowMargin: transparentFrame && !compactWindow.active && visibility === Window.Windowed ? 24 : 0
    readonly property int inputInset: Math.max(0, shadowMargin - 6)
    width: 1280 + 2 * shadowMargin
    height: 820 + 2 * shadowMargin
    minimumWidth: compactWindow.active ? compactWindow.item?.implicitWidth ?? 380 : 760 + 2 * shadowMargin
    minimumHeight: compactWindow.active ? compactWindow.item?.implicitHeight ?? 148 : 560 + 2 * shadowMargin
    visible: true
    // Keep the alpha surface across maximize, or Mutter occludes the wallpaper on restore.
    color: transparentFrame ? "transparent" : Theme.chrome
    palette.window: Theme.chrome
    palette.windowText: Theme.m3onSurface
    palette.base: Theme.surface
    palette.alternateBase: Theme.surfaceContainerLow
    palette.text: Theme.m3onSurface
    palette.placeholderText: Theme.m3onSurfaceVariant
    palette.button: Theme.surfaceContainer
    palette.buttonText: Theme.m3onSurface
    palette.highlight: Theme.primary
    palette.highlightedText: Theme.m3onPrimary
    palette.link: Theme.primaryText
    palette.toolTipBase: Theme.inverseSurface
    palette.toolTipText: Theme.inverseOnSurface
    title: Application.displayName

    readonly property bool customTitle: Desktop.titlebar === "custom" && visibility !== Window.FullScreen
    readonly property bool framelessDrag: Desktop.titlebar !== "system" && Desktop.frame !== "off" && visibility !== Window.FullScreen
    readonly property bool topPlayer: Store.config.playerBarPosition === "PLAYER_BAR_POSITION_TOP"
    readonly property int playerHeight: UiPrefs.playerHeight(scene.width / uiScale)
    readonly property real uiScale: Math.min(scene.width / 760, scene.height / 560, UiPrefs.values.scale / 100)
    readonly property real floatingInset: Nav.nowPlaying || !picked.visible ? 0
        : Math.ceil((picked.height + picked.anchors.bottomMargin - bottomInset) / uiScale)
    Binding {
        target: Nav
        property: "floatingInset"
        value: window.floatingInset + (!Nav.nowPlaying && toasts.height > 0
            ? (toasts.height + Theme.spacing.larger) / window.uiScale
            : tips.active ? (tips.height + Theme.spacing.larger) / window.uiScale : 0)
    }
    readonly property int bottomInset: topPlayer ? 0 : playerHeight * uiScale
    flags: Qt.Window | (Desktop.titlebar !== "system" ? Qt.FramelessWindowHint : 0)
    font.family: Theme.interfaceFont

    // Qt 6.8 leaves KWin's server frame attached when only the window flags change.
    Connections {
        target: Desktop
        function onTitlebarChanged() {
            if (window.wayland && Desktop.plasma && window.visible)
                Qt.callLater(window.remapFrame)
        }
    }
    function remapFrame() {
        if (visibility === Window.Windowed || visibility === Window.Maximized) {
            const state = visibility
            hide()
            visibility = state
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
        if (tray.installed) {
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

    function showSection() {
        stack.clear(StackView.Immediate)
        if (Nav.section.startsWith("page:") && Nav.sourcePage)
            stack.push(Qt.resolvedUrl("CatalogPage.qml"), { kind: "CATALOG_ITEM_PAGE", itemId: Nav.sourcePage.id, title: Nav.sourcePage.title }, StackView.Immediate)
        else
            stack.push(Qt.resolvedUrl(sectionPages[Nav.section] || "HomePage.qml"), {}, StackView.Immediate)
        for (const entry of Nav.trail)
            stack.push(Qt.resolvedUrl(entry.page + ".qml"), entry.properties, StackView.Immediate)
        arrive.restart()
    }

    Connections {
        target: Nav
        function onSectionChanged() { window.showSection() }
        function onPushRequested(page, properties) { stack.push(Qt.resolvedUrl(page + ".qml"), properties) }
        function onBackRequested() { if (stack.depth > 1) stack.pop() }
        function onReplaceRequested(page, properties) { stack.replace(Qt.resolvedUrl(page + ".qml"), properties, StackView.Immediate) }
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
            popup.x = Math.max(8, Math.min(point.x, host.width - popup.width - 8))
            const tall = Math.min(entries.reduce((sum, entry) => sum + (entry.divider ? 9 : 42), 16), host.height - 16)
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
    OpenRequests {
        id: openRequests
        onRaiseWindow: {
            if (Nav.mini)
                Nav.mini = false
            if (window.visibility === Window.Minimized)
                window.showNormal()
            else if (!window.visible)
                window.show()
            window.raise()
            window.requestActivate()
        }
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
                Nav.settings = part.slice(9)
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
            sequences: modelData.keys
            context: Qt.ApplicationShortcut
            enabled: Store.connected && !window.setupOpen && !shortcutsSheet.recording && modelData.keys.length > 0 && (modelData.typing !== false || (!window.typing && !window.popupOpen)) && !commandPalette.opened
            onActivated: Commands.run(modelData.id)
        }
    }
    readonly property bool popupOpen: Nav.openPopups > 0 || menu.opened || prompt.opened || editor.opened || ask.opened || shortcutsSheet.opened || uploader.opened || playlistDetails.opened

    Shortcut {
        sequence: "Ctrl+B"
        enabled: Store.connected && !window.setupOpen && !window.popupOpen && !commandPalette.opened
        onActivated: window.toggleLibrary()
    }
    readonly property bool libraryVisible: librarySlot.open || libraryPopup.visible
    function toggleLibrary() {
        if (libraryPopup.visible)
            libraryPopup.close()
        else if (!contentArea.fitsLibrary)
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
        x: scene.x + (contentArea.rightPanel ? scene.width - width - Theme.paneGap : Theme.paneGap)
        y: scene.y + contentArea.y * window.uiScale + Theme.paneGap
        width: Math.max(UiPrefs.defaults.panelWidth, UiPrefs.values.panelWidth)
        height: contentArea.height * window.uiScale - Theme.paneGap * 2
        background: null
        contentItem: Loader {
            active: libraryPopup.visible
            sourceComponent: PlaylistsPanel {
                onRight: contentArea.rightPanel
                floating: true
                onNavigated: libraryPopup.close()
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
            else if (window.visibility === Window.FullScreen)
                window.showNormal()
            else if (Nav.selectionCount > 0)
                Nav.clearSelection()
        }
    }

    MouseHistory {
        z: 11
        enabled: Store.connected && !window.setupOpen && !window.popupOpen && !commandPalette.opened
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
        radius: Desktop.radius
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
        radius: Desktop.radius
        layer.enabled: window.shadowMargin > 0
    }

    Repeater {
        model: !compactWindow.active && window.framelessDrag && window.visibility === Window.Windowed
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

    GridLayout {
        id: frame
        enabled: Store.connected
        parent: scene
        width: parent.width / window.uiScale
        height: parent.height / window.uiScale
        transformOrigin: Item.TopLeft
        scale: window.uiScale
        rowSpacing: 0
        columnSpacing: 0
        columns: 1

        RowLayout {
            z: 1
            Layout.fillWidth: true
            Layout.row: 0
            Layout.column: 0
            spacing: 0
            visible: window.customTitle || Nav.hasBar

            WindowButtons { id: leftButtons; side: 0; host: window }
            TopBar {
                objectName: "kopuzToolbar"
                Layout.fillWidth: true
                Layout.minimumWidth: 0
                visible: Nav.hasBar && (!Theme.material || Nav.position === "top")
                LayoutMirroring.enabled: contentArea.rtl
                LayoutMirroring.childrenInherit: true
                dragWindow: window.framelessDrag || window.customTitle
            }
            MaterialTopBar {
                objectName: "materialToolbar"
                contentEdges: stack.currentItem?.scrollEdges ?? null
                Layout.fillWidth: true
                Layout.minimumWidth: 0
                visible: Theme.material && Nav.position === "left" && Nav.hasBar
                LayoutMirroring.enabled: contentArea.rtl
                LayoutMirroring.childrenInherit: true
                dragWindow: window.framelessDrag || window.customTitle
            }
            Rectangle {
                color: Theme.chrome
                visible: window.customTitle && !Nav.hasBar
                Layout.fillWidth: true
                Layout.preferredHeight: 44
                AppText {
                    anchors.verticalCenter: parent.verticalCenter
                    readonly property real balance: (rightButtons.visible ? rightButtons.width + 12 : 0)
                        + (controls.visible ? controls.width + 8 : 0) - (leftButtons.visible ? leftButtons.width + 12 : 0)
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
                visible: window.customTitle && !Desktop.gnome
                Layout.rightMargin: 8
                spacing: 4
                IconButton { icon: "remove"; size: 32; tip: qsTr("Minimize"); onClicked: window.showMinimized() }
                IconButton {
                    icon: "open_full"
                    size: 32
                    tip: window.visibility === Window.Maximized ? qsTr("Restore") : qsTr("Maximize")
                    onClicked: window.toggleMaximized()
                }
                IconButton { icon: "close"; kind: "tonal"; size: 32; tip: qsTr("Close"); onClicked: window.close() }
            }
        }

        StatusBanner {
            id: status
            room: Math.max(Theme.toolbarButton, frame.height - window.playerHeight - Theme.minimumPageWidth * 0.7)
            Layout.row: window.topPlayer ? 2 : 1
            Layout.column: 0
            Layout.fillWidth: true
            Layout.margins: implicitHeight > 0 ? Theme.spacing.smaller : 0
        }

        GridLayout {
            id: contentArea
            Layout.row: window.topPlayer ? 3 : 2
            Layout.column: 0
            Layout.fillWidth: true
            Layout.fillHeight: true
            Layout.minimumWidth: 0
            Layout.minimumHeight: 0
            readonly property bool rtl: Qt.locale(Store.config.language || Qt.locale().name).textDirection === Qt.RightToLeft
            readonly property bool rightPanel: (UiPrefs.values.panelSide === "right") !== rtl
            readonly property bool hasSidebar: !Theme.material && Nav.railVisible
            readonly property bool merged: hasSidebar || (rail.visible && rail.expanded)
            readonly property real inset: Theme.material ? Theme.paneGap : 0
            readonly property bool railRight: merged && librarySlot.visible ? rightPanel : rtl
            readonly property real dockSize: !Nav.pane ? 0 : Nav.pane === "lyrics" ? UiPrefs.values.lyricsWidth : UiPrefs.values.queueWidth
            readonly property real room: frame.width - (dockSize ? dockSize + Theme.paneGap : 0) - Theme.minimumPageWidth - inset * 2
            readonly property bool fitsLibrary: playlists.desired + (merged ? 0 : Theme.paneGap + (rail.visible ? rail.implicitWidth : 0)) <= room
            onFitsLibraryChanged: if (fitsLibrary && libraryPopup.visible) libraryPopup.close()
            readonly property real navWidth: librarySlot.visible && merged ? playlists.desired
                : Theme.material ? rail.implicitWidth : sidebar.implicitWidth
            rowSpacing: 0
            columnSpacing: 0
            columns: 3

            NavRail {
                id: rail
                objectName: "navigationRail"
                Layout.row: 0
                Layout.column: contentArea.railRight ? 2 : 0
                Layout.fillHeight: !librarySlot.visible || !contentArea.merged
                Layout.maximumHeight: Layout.fillHeight ? contentArea.height : contentArea.height * 0.6
                Layout.preferredWidth: contentArea.navWidth
                visible: Theme.material && Nav.railVisible
            }
            KopuzSidebar {
                id: sidebar
                objectName: "navigationSidebar"
                Layout.row: 0
                Layout.column: contentArea.railRight ? 2 : 0
                Layout.fillHeight: !librarySlot.visible
                Layout.maximumHeight: Layout.fillHeight ? contentArea.height : contentArea.height * 0.6
                Layout.preferredWidth: contentArea.navWidth
                visible: contentArea.hasSidebar
            }
            PaneSlot {
                id: librarySlot
                open: UiPrefs.values.panel && (UiPrefs.values.pins || UiPrefs.values.playlists)
                    && (playlists.resizing || contentArea.fitsLibrary)
                resizing: playlists.resizing || contentArea.merged
                span: playlists.desired + (contentArea.merged ? 0 : Theme.paneGap)
                Layout.row: contentArea.merged ? 1 : 0
                Layout.column: !contentArea.merged && contentArea.rightPanel === contentArea.rtl ? 1 : contentArea.rightPanel ? 2 : 0
                Layout.topMargin: contentArea.inset
                Layout.bottomMargin: contentArea.inset

                PlaylistsPanel {
                    id: playlists
                    objectName: "playlistPanel"
                    merged: contentArea.merged
                    onRight: contentArea.rightPanel
                    width: merged ? parent.width : desired
                    height: parent.height
                    readonly property real gap: merged ? 0 : Theme.paneGap - contentArea.inset
                    x: onRight ? gap : parent.width - width - gap
                }
            }

            RowLayout {
                id: workspace
                Layout.row: 0
                Layout.rowSpan: contentArea.merged && librarySlot.visible ? 2 : 1
                Layout.column: librarySlot.visible && !contentArea.merged && contentArea.rightPanel === contentArea.rtl
                    ? (contentArea.rtl ? 0 : 2) : 1
                Layout.margins: contentArea.inset
                Layout.minimumWidth: 0
                Layout.minimumHeight: 0
                Layout.fillWidth: true
                Layout.fillHeight: true
                layoutDirection: (UiPrefs.values.queueSide === "left") !== contentArea.rtl ? Qt.RightToLeft : Qt.LeftToRight
                spacing: 0
                readonly property bool compact: width < Theme.minimumPageWidth + 300 + Theme.paneGap
                PaneSurface {
                    Layout.fillWidth: true
                    Layout.fillHeight: true
                    Layout.minimumWidth: 0
                    visible: !workspace.compact || !Nav.pane
                    objectName: "pageSurface"

                    Backdrop { anchors.fill: parent }

                    Rectangle {
                        anchors.fill: parent
                        radius: parent.radius
                        visible: Theme.wash.a > 0
                        opacity: Theme.wash.a
                        gradient: Gradient {
                            GradientStop { position: 0; color: Theme.alpha(Theme.wash, 0.16) }
                            GradientStop { position: 1; color: Theme.alpha(Theme.wash, Theme.ambient === "glow" ? 0 : 0.08) }
                        }
                    }

                    StackView {
                        id: stack
                        anchors.horizontalCenter: parent.horizontalCenter
                        anchors.top: parent.top
                        anchors.bottom: parent.bottom
                        width: Math.min(parent.width, UiPrefs.pageLimit)
                        onDepthChanged: Nav.depth = depth

                        pushEnter: Transition {
                            ParallelAnimation {
                                NumberAnimation { property: "x"; from: 24; to: 0; duration: Theme.anim.defaultSpatial; easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.curve.emphasizedDecel }
                                NumberAnimation { property: "opacity"; from: 0; to: 1; duration: Theme.anim.small }
                            }
                        }
                        pushExit: Transition {
                            NumberAnimation { property: "opacity"; from: 1; to: 0; duration: Theme.anim.small }
                        }
                        popEnter: Transition {
                            NumberAnimation { property: "opacity"; from: 0; to: 1; duration: Theme.anim.small }
                        }
                        popExit: Transition {
                            ParallelAnimation {
                                NumberAnimation { property: "x"; from: 0; to: 24; duration: Theme.anim.fastSpatial; easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.curve.emphasizedAccel }
                                NumberAnimation { property: "opacity"; from: 1; to: 0; duration: Theme.anim.small }
                            }
                        }
                    }

                    NumberAnimation {
                        id: arrive
                        target: stack
                        property: "opacity"
                        from: 0
                        to: 1
                        duration: Theme.anim.small
                        easing.type: Easing.BezierSpline
                        easing.bezierCurve: Theme.curve.standard
                    }

                    Rectangle {
                        id: backBar
                        anchors.top: stack.top
                        anchors.horizontalCenter: stack.horizontalCenter
                        width: stack.width
                        height: backButton.size + Theme.spacing.normal * 2
                        visible: stack.depth > 1 && !Nav.hasBar
                        readonly property var page: stack.currentItem
                        readonly property bool raised: !!page?.scrollEdges?.before
                        topLeftRadius: Theme.paneRadius
                        topRightRadius: Theme.paneRadius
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
                    standalone: workspace.compact
                    onLeft: workspace.layoutDirection === Qt.RightToLeft
                    otherWidth: lyricsSide.width
                }
                SidePane {
                    id: lyricsSide
                    kind: "lyrics"
                    available: workspace.width
                    standalone: workspace.compact
                    onLeft: workspace.layoutDirection === Qt.RightToLeft
                    otherWidth: 0
                }
            }
        }

        Loader {
            Layout.fillWidth: true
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
        active: Nav.nowPlaying || opacity > 0
        opacity: Nav.nowPlaying ? 1 : 0
        transform: Translate {
            y: Nav.nowPlaying ? 0 : 60
            Behavior on y { NumberAnimation { duration: Theme.anim.defaultSpatial; easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.curve.emphasizedDecel } }
        }
        sourceComponent: NowPlaying {}
        Behavior on opacity { NumberAnimation { duration: Theme.anim.normal; easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.curve.standard } }
    }

    property bool setupComplete: false
    property bool setupOpen: false
    property int setupStep: 0
    property bool setupSkipped: false
    property bool navPinned: false
    property bool setupChecked: false
    Connections {
        target: Store
        function onConnectedChanged() { window.checkSetup() }
        function onRestartRequested() { Qt.quit() }
    }
    Connections {
        target: Nav
        function onSetupRequested() {
            window.setupStep = 0
            window.setupOpen = true
        }
    }
    function adoptGpuiNav() {
        Api.call("GetFrontendPrefs", { frontend: "gpui" }, reply => {
            const nav = (reply.prefs || []).find(pref => pref.key === "nav")
            if (!nav)
                return
            try {
                if (JSON.parse(nav.value).position === "left")
                    Nav.position = "left"
            } catch (ignored) {
            }
        }, () => {})
    }

    property bool geometryRestored: false
    property var normalGeometry: null
    function restoreGeometry(pref) {
        geometryRestored = true
        if (!pref || shot.path || compactWindow.saved)
            return
        let saved
        try {
            saved = JSON.parse(pref.value)
        } catch (ignored) {
            return
        }
        const screenWidth = Screen.desktopAvailableWidth || 1920
        const screenHeight = Screen.desktopAvailableHeight || 1080
        if (saved.width > 0 && saved.height > 0) {
            width = Math.max(minimumWidth, Math.min(saved.width, screenWidth))
            height = Math.max(minimumHeight, Math.min(saved.height, screenHeight))
        }
        if (saved.x !== undefined && saved.y !== undefined && saved.x < screenWidth - 80 && saved.y < screenHeight - 80) {
            x = Math.max(0, saved.x)
            y = Math.max(0, saved.y)
        }
        if (saved.maximized)
            showMaximized()
    }
    function noteGeometry() {
        if (!geometryRestored || compactWindow.saved)
            return
        if (visibility === Window.Windowed)
            normalGeometry = { x: x, y: y, width: width, height: height }
        if (visibility === Window.Windowed || visibility === Window.Maximized)
            geometrySave.restart()
    }
    onWidthChanged: noteGeometry()
    onHeightChanged: noteGeometry()
    onXChanged: noteGeometry()
    onYChanged: noteGeometry()
    onVisibilityChanged: noteGeometry()
    Timer {
        id: geometrySave
        interval: 800
        onTriggered: {
            const value = Object.assign({}, window.normalGeometry || { width: window.width, height: window.height }, { maximized: window.visibility === Window.Maximized })
            Api.call("SetFrontendPrefs", { frontend: "qt", entries: [{ key: "window", value: JSON.stringify(value) }] }, () => {}, () => {})
        }
    }

    function checkSetup() {
        if (setupChecked || !Store.connected)
            return
        setupChecked = true
        Api.call("GetFrontendPrefs", { frontend: "qt" }, reply => {
            const prefs = reply.prefs || []
            const start = prefs.find(pref => pref.key === "ui.start")
            if (!Daemon.page && !openRequests.pending.length && start && Nav.section === "home") {
                try {
                    const id = JSON.parse(start.value)
                    if (id !== "home" && Nav.destinations.some(item => item.id === id))
                        Nav.destination(id)
                } catch (ignored) {}
            }
            const done = prefs.some(pref => pref.key === "setup_complete" && pref.value.trim() === "true")
            window.setupComplete = done
            if (!done && !window.setupSkipped)
                window.setupOpen = true
            window.restoreGeometry(prefs.find(pref => pref.key === "window"))
            const sort = prefs.find(pref => pref.key === "library_sort")
            if (sort) {
                try {
                    Nav.librarySort = Object.assign({}, Nav.librarySort, JSON.parse(sort.value))
                } catch (ignored) {}
            }
            const position = prefs.find(pref => pref.key === "nav_position")
            openRequests.ready = true
            if (window.navPinned)
                return
            if (position)
                Nav.position = position.value === "left" ? "left" : "top"
            else
                window.adoptGpuiNav()
        }, () => {
            window.setupChecked = false
            openRequests.ready = true
        })
    }
    Loader {
        anchors.fill: parent
        z: 30
        parent: scene
        active: window.setupOpen
        sourceComponent: Setup {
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
    ShortcutsSheet { id: shortcutsSheet }
    Dialog {
        id: password
        property var source: null
        title: Api.t("login_to_service", {service: source?.name || ""})
        onClosed: { user.text = ""; secret.text = ""; source = null }
        Connections {
            target: Store
            function onPasswordRequested(source) {
                password.source = source
                password.open()
            }
        }
        property string error
        onOpened: {
            error = ""
            user.text = ""
            secret.text = ""
            user.focusInput()
        }
        TextInputField {
            id: user
            Layout.fillWidth: true
            placeholder: Api.t("username")
        }
        TextInputField {
            id: secret
            Layout.fillWidth: true
            placeholder: Api.t("password")
            secret: true
            onAccepted: if (!login.disabled) login.clicked()
        }
        AppText {
            Layout.fillWidth: true
            visible: password.error.length > 0
            text: password.error
            color: Theme.error
            wrapMode: Text.Wrap
        }
        actions: [
            TextButton { kind: "text"; text: Api.t("cancel"); onClicked: password.close() },
            TextButton {
                id: login
                text: Api.t("login")
                disabled: !user.text || !secret.text
                onClicked: Api.call("LoginSource", { serverId: password.source.id, username: user.text, password: secret.text }, () => {
                    Store.loadSources()
                    password.close()
                }, error => password.error = error.message)
            }
        ]
    }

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
        function onShortcutsRequested() { shortcutsSheet.open() }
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
                        if (UiPrefs.values.miniHidesMain) window.hide()
                        return
                    }
                }
                miniLoader.active = false
                compactWindow.shrink()
            } else {
                miniLoader.active = false
                compactWindow.restore()
                if (!window.visible) window.show()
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
        sourceComponent: MiniPlayer { onExpand: Nav.mini = false }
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
        parent: scene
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
        anchors.bottom: parent.bottom
        anchors.bottomMargin: window.bottomInset + Theme.spacing.larger
        z: 16
        sourceComponent: FirstTips {}
    }
    Toast {
        id: toasts
        parent: scene
        anchors.top: Nav.nowPlaying ? parent.top : undefined
        anchors.topMargin: Theme.spacing.larger + (window.topPlayer && Store.config.fullscreenUsePlayerBar ? window.playerHeight * window.uiScale : 0)
        anchors.bottom: Nav.nowPlaying ? undefined : parent.bottom
        anchors.bottomMargin: window.bottomInset + Theme.spacing.larger + window.floatingInset * window.uiScale
        anchors.horizontalCenter: parent.horizontalCenter
        z: 20
    }

    Menu {
        id: menu
        parent: Overlay.overlay
    }

    TextEdit {
        id: clipboard
        visible: false
    }

    Connections {
        target: Nav
        function onPromptRequested(spec) {
            prompt.spec = spec
            promptField.text = spec.value || ""
            prompt.open()
            if (spec.input)
                promptField.focusInput()
        }
        function onEditRequested(track) { editor.edit(track) }
        function onFolderRequested(done) {
            folderPicker.done = done
            folderPicker.open()
        }
    }

    Dialog {
        id: prompt
        property var spec: ({})
        icon: spec.icon || ""
        title: spec.title || ""
        function accept() {
            if (spec.input && promptField.text.trim().length === 0)
                return
            const done = spec.done
            const answer = promptField.text.trim()
            prompt.close()
            if (done)
                done(answer)
        }
        AppText {
            Layout.fillWidth: true
            visible: !!prompt.spec.text
            text: prompt.spec.text || ""
            color: Theme.m3onSurfaceVariant
            font.pixelSize: Theme.font.larger
            wrapMode: Text.Wrap
        }
        TextInputField {
            id: promptField
            Layout.fillWidth: true
            visible: !!prompt.spec.input
            placeholder: prompt.spec.placeholder || ""
            onAccepted: prompt.accept()
        }
        actions: [
            TextButton {
                visible: !!prompt.spec.folder
                icon: "folder"
                kind: "text"
                text: Api.t("add_folder")
                onClicked: Nav.folderRequested(path => {
                    const load = prompt.spec.folder
                    prompt.close()
                    load(path)
                })
            },
            TextButton { kind: "text"; text: Api.t("cancel"); onClicked: prompt.close() },
            TextButton {
                text: prompt.spec.confirm || qsTr("OK")
                disabled: !!prompt.spec.input && promptField.text.trim().length === 0
                onClicked: prompt.accept()
            }
        ]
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

    Connections {
        target: Plugins
        function onAskRequested(action, target) {
            ask.action = action
            ask.target = target
            answer.text = ""
            ask.open()
        }
    }

    Dialog {
        id: ask
        property var action: null
        property var target: null
        icon: "extension"
        title: ask.action ? ask.action.label : ""
        TextInputField {
            id: answer
            Layout.fillWidth: true
            placeholder: ask.action && ask.action.ask ? ask.action.ask : ""
            onAccepted: if (!send.disabled) send.clicked()
        }
        actions: [
            TextButton { kind: "text"; text: Api.t("cancel"); onClicked: ask.close() },
            TextButton {
                id: send
                text: qsTr("Run")
                disabled: answer.text.length === 0
                onClicked: {
                    if (answer.text.length === 0)
                        return
                    ask.close()
                    Plugins.run(ask.action, ask.target, answer.text)
                }
            }
        ]
    }

    ConnectionState {
        parent: scene
        anchors.fill: parent
        z: 40
    }
}
