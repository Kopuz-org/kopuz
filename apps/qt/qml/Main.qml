import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Layouts
import QtQuick.Dialogs
import Kopuz

/// The window: the rail at the side, the section's pages stacked in the middle, the queue or
/// lyrics in a pane beside them, the player floating over the bottom, and the full player over all.
ApplicationWindow {
    id: window
    width: 1280
    height: 820
    minimumWidth: 760
    minimumHeight: 560
    visible: true
    color: Theme.material ? Theme.surfaceContainer : Theme.surface
    title: Store.track ? Store.track.title + " · " + Store.track.artist : "Kopuz"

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

    /// A section starts a fresh stack: its page alone, easing up into place.
    function showSection() {
        stack.clear(StackView.Immediate)
        if (Nav.section.startsWith("page:") && Nav.sourcePage)
            stack.push(Qt.resolvedUrl("CatalogPage.qml"), { kind: "CATALOG_ITEM_PAGE", itemId: Nav.sourcePage.id, title: Nav.sourcePage.title }, StackView.Immediate)
        else
            stack.push(Qt.resolvedUrl(sectionPages[Nav.section] || "HomePage.qml"), {}, StackView.Immediate)
        arrive.restart()
    }

    Connections {
        target: Nav
        function onSectionChanged() { window.showSection() }
        function onPushRequested(page, properties) { stack.push(Qt.resolvedUrl(page + ".qml"), properties) }
        function onBackRequested() { if (stack.depth > 1) stack.pop() }
        function onCopyRequested(text) {
            clipboard.text = text
            clipboard.selectAll()
            clipboard.copy()
            clipboard.text = ""
        }
        function onMenuRequested(entries, point) {
            menu.entries = entries
            menu.x = Math.min(point.x, window.width - menu.width - 8)
            menu.y = Math.max(8, Math.min(point.y, window.height - menu.implicitHeight - 8))
            menu.open()
        }
    }

    /// "artist" or "album": open the playing song's, once it is known.
    property string opening: ""
    Connections {
        target: Store
        enabled: window.opening.length > 0
        function onTrackChanged() {
            if (!Store.track)
                return
            if (window.opening === "artist")
                Nav.openArtistOf(Store.track)
            else
                Nav.openAlbum(Store.track.albumId, Store.track.album)
            window.opening = ""
        }
    }

    Component.onCompleted: {
        const before = Nav.section
        for (const part of Daemon.page.split(",").filter(part => !!part)) {
            if (part === "nowplaying")
                Nav.nowPlaying = true
            else if (part.startsWith("style:"))
                Theme.forced = part.slice(6)
            else if (part.startsWith("nav:")) {
                Nav.position = part.slice(4)
                window.navPinned = true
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
            else if (part === "artist" || part === "album")
                window.opening = part
            else if (part.startsWith("library:")) {
                Nav.libraryTab = part.slice(8)
                Nav.section = "library"
            } else if (part.startsWith("settings:")) {
                Nav.settings = part.slice(9)
                Nav.section = "settings"
            }
        }
        if (Nav.section === before)
            showSection()
        checkSetup()
    }

    Shortcut { sequence: "Space"; enabled: !(activeFocusItem instanceof TextInput) && !!Store.track; onActivated: Store.toggle() }
    Shortcut { sequence: "Ctrl+Right"; onActivated: Store.next() }
    Shortcut { sequence: "Ctrl+Left"; onActivated: Store.previous() }
    Shortcut {
        sequence: "Ctrl+F"
        onActivated: {
            if (Theme.material)
                Nav.go("search")
            else
                Nav.focusSearchRequested()
        }
    }
    Shortcut { sequences: [StandardKey.Back, "Alt+Left", "Escape"]; onActivated: Nav.nowPlaying ? Nav.nowPlaying = false : Nav.back() }
    Shortcut { sequence: "Ctrl+1"; onActivated: Nav.go("home") }
    Shortcut { sequence: "Ctrl+2"; enabled: !!Store.capabilities.discover; onActivated: Nav.go("discover") }
    Shortcut { sequence: "Ctrl+3"; onActivated: Nav.go("search") }
    Shortcut { sequence: "Ctrl+4"; onActivated: Nav.go("library") }
    Shortcut { sequence: "Ctrl+5"; onActivated: Nav.go("radio") }
    Shortcut { sequence: "Ctrl+6"; onActivated: Nav.go("settings") }
    Shortcut { sequence: "Ctrl+Shift+F"; onActivated: Nav.nowPlaying = !Nav.nowPlaying }

    ColumnLayout {
        anchors.fill: parent
        spacing: 0

        TopBar {
            Layout.fillWidth: true
            visible: !Theme.material
        }

        RowLayout {
            Layout.fillWidth: true
            Layout.fillHeight: true
            spacing: 0

            NavRail {
                Layout.fillHeight: true
                visible: Theme.material
            }
            KopuzSidebar {
                Layout.fillHeight: true
                visible: !Theme.material && Nav.position === "left" && !Nav.sidebarHidden
            }

            Rectangle {
                Layout.fillWidth: true
                Layout.fillHeight: true
                Layout.topMargin: Theme.material ? 10 : 0
                Layout.leftMargin: Theme.material ? 10 : 0
                Layout.rightMargin: Theme.material ? 10 : 0
                radius: Theme.material ? 24 : 0
                color: Theme.surface
                clip: true

                StackView {
                    id: stack
                    anchors.fill: parent
                    onDepthChanged: Nav.depth = depth

                    pushEnter: Transition {
                        ParallelAnimation {
                            NumberAnimation { property: "x"; from: 60; to: 0; duration: Theme.anim.defaultSpatial; easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.curve.emphasizedDecel }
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
                            NumberAnimation { property: "x"; from: 0; to: 60; duration: Theme.anim.small; easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.curve.emphasizedAccel }
                            NumberAnimation { property: "opacity"; from: 1; to: 0; duration: Theme.anim.small }
                        }
                    }
                }

                ParallelAnimation {
                    id: arrive
                    NumberAnimation { target: stack; property: "opacity"; from: 0; to: 1; duration: Theme.anim.normal; easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.curve.standard }
                    NumberAnimation { target: stack; property: "anchors.topMargin"; from: 18; to: 0; duration: Theme.anim.defaultSpatial; easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.curve.emphasizedDecel }
                }

                IconButton {
                    anchors.top: parent.top
                    anchors.left: parent.left
                    anchors.margins: 14
                    z: 2
                    visible: stack.depth > 1 && Theme.material
                    icon: "back"
                    kind: "tonal"
                    tip: qsTr("Back")
                    onClicked: Nav.back()
                }
            }

            Item {
                id: side
                Layout.fillHeight: true
                Layout.preferredWidth: Nav.pane ? (Theme.material ? 370 : 360) : 0
                clip: true
                Behavior on Layout.preferredWidth {
                    NumberAnimation { duration: Theme.anim.defaultSpatial; easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.curve.emphasizedDecel }
                }

                Rectangle {
                    width: 360
                    anchors.top: parent.top
                    anchors.bottom: parent.bottom
                    anchors.left: parent.left
                    anchors.topMargin: Theme.material ? 10 : 0
                    radius: Theme.material ? 24 : 0
                    color: Theme.material ? Theme.surface : Theme.surfaceContainerLow
                    clip: true

                    Rectangle {
                        visible: !Theme.material
                        width: 1
                        anchors.top: parent.top
                        anchors.bottom: parent.bottom
                        color: Theme.outlineVariant
                        z: 3
                    }

                    Loader {
                        anchors.fill: parent
                        active: Nav.pane === "queue"
                        sourceComponent: QueuePane {}
                    }
                    Loader {
                        anchors.fill: parent
                        anchors.margins: 20
                        active: Nav.pane === "lyrics"
                        sourceComponent: LyricsView { fontSize: Theme.font.title }
                    }
                    Loader {
                        anchors.fill: parent
                        active: Nav.pane === "panels"
                        sourceComponent: ScrollPage {
                            topPadding: 20
                            PluginPanels {
                                Layout.leftMargin: 12
                                Layout.rightMargin: 12
                                place: "PANEL_PLACE_NOW_PLAYING"
                                target: Store.track ? { trackKey: Store.track.key } : ({})
                            }
                        }
                    }
                }
            }
        }

        PlayerBar {
            Layout.fillWidth: true
            Layout.preferredHeight: 92
            visible: Theme.material
        }
        KopuzPlayerBar {
            Layout.fillWidth: true
            Layout.preferredHeight: 96
            visible: !Theme.material
        }
    }

    Loader {
        id: full
        anchors.fill: parent
        z: 10
        active: Nav.nowPlaying || opacity > 0
        opacity: Nav.nowPlaying ? 1 : 0
        y: Nav.nowPlaying ? 0 : 60
        sourceComponent: NowPlaying {}
        Behavior on opacity { NumberAnimation { duration: Theme.anim.normal; easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.curve.standard } }
    }

    /// First-run setup, over everything until it is finished or skipped.
    property bool setupOpen: false
    property int setupStep: 0
    /// Test routes: setup is decided by the route, and the navigation's place pinned.
    property bool setupSkipped: false
    property bool navPinned: false
    property bool setupChecked: false
    Connections {
        target: Store
        function onConnectedChanged() { window.checkSetup() }
    }
    Connections {
        target: Nav
        function onSetupRequested() {
            window.setupStep = 0
            window.setupOpen = true
        }
    }
    /// Before the navigation's place is chosen here, it follows the GPUI app's.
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

    function checkSetup() {
        if (setupChecked || !Store.connected)
            return
        setupChecked = true
        Api.call("GetFrontendPrefs", { frontend: "qt" }, reply => {
            const prefs = reply.prefs || []
            const done = prefs.some(pref => pref.key === "setup_complete" && pref.value.trim() === "true")
            if (!done && !window.setupSkipped)
                window.setupOpen = true
            const position = prefs.find(pref => pref.key === "nav_position")
            if (window.navPinned)
                return
            if (position)
                Nav.position = position.value === "left" ? "left" : "top"
            else
                window.adoptGpuiNav()
        }, () => window.setupChecked = false)
    }
    Loader {
        anchors.fill: parent
        z: 30
        active: window.setupOpen
        sourceComponent: Setup {
            step: window.setupStep
            onFinished: window.setupOpen = false
        }
    }

    Toast {
        anchors.bottom: parent.bottom
        anchors.bottomMargin: Nav.nowPlaying ? 24 : (Theme.material ? 92 : 96) + 16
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
                promptField.forceActiveFocus()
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
        Text {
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
            onCommitted: prompt.accept()
        }
        actions: [
            TextButton { kind: "text"; text: qsTr("Cancel"); onClicked: prompt.close() },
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
            const path = decodeURIComponent(selectedFolder.toString().replace(/^file:\/\//, ""))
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
            onCommitted: send.clicked()
        }
        actions: [
            TextButton { kind: "text"; text: qsTr("Cancel"); onClicked: ask.close() },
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

    Rectangle {
        anchors.fill: parent
        z: 30
        color: Theme.surface
        opacity: Store.connected ? 0 : 1
        visible: opacity > 0
        Behavior on opacity { NumberAnimation { duration: Theme.anim.large } }
        MouseArea { anchors.fill: parent; hoverEnabled: true }
        ColumnLayout {
            anchors.centerIn: parent
            spacing: 18
            Loading { Layout.alignment: Qt.AlignHCenter; size: 64 }
            Text {
                Layout.alignment: Qt.AlignHCenter
                text: Daemon.status || qsTr("Starting Kopuz")
                color: Theme.m3onSurfaceVariant
                font.pixelSize: Theme.font.larger
            }
        }
    }
}
