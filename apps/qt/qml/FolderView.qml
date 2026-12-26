import QtQuick
import QtQuick.Layouts
import Qt.labs.folderlistmodel

ScrollPage {
    id: page
    topPadding: 4
    gap: 20
    property string path: ""
    property var tracks: []
    property bool loaded: false
    property string failure: ""

    readonly property var roots: Store.scanRoots
    readonly property var trail: {
        if (!path)
            return []
        const clean = s => s.replace(/\/+$/, "") || "/"
        const target = clean(path)
        const root = roots.map(clean).find(item => target === item || target.startsWith(item === "/" ? "/" : item + "/")) || target
        const steps = [root]
        let current = root === "/" ? "" : root
        for (const part of target.slice(root.length).split("/").filter(part => part.length > 0)) {
            current = current + "/" + part
            steps.push(current)
        }
        return steps
    }

    function name(folder) {
        const parts = folder.split("/").filter(part => part.length > 0)
        return parts.length > 0 ? parts[parts.length - 1] : folder
    }

    onPathChanged: load()
    readonly property int stamp: Store.generation("TABLE_TRACKS")
    onStampChanged: load()
    Connections {
        target: Store
        function onActiveSourceChanged() { page.path = "" }
    }

    function load() {
        tracks = []
        loaded = false
        failure = ""
        if (!path)
            return
        const asked = path
        Api.all("GetFolderTracks", { prefix: asked }, reply => reply.items || [], items => {
            if (!page || asked !== page.path)
                return
            page.tracks = items
            page.loaded = true
        }, error => {
            if (!page || asked !== page.path)
                return
            page.failure = error.message || Api.t("library_read_failed")
            page.loaded = true
        })
    }

    FolderListModel {
        id: children
        folder: page.path ? Api.fileUrl(page.path) : ""
        showFiles: false
        showHidden: false
        sortCaseSensitive: false
    }

    Flow {
        Layout.fillWidth: true
        Layout.leftMargin: Theme.spacing.extraLarge
        Layout.rightMargin: Theme.spacing.extraLarge
        visible: page.path.length > 0
        spacing: 4
        Chip {
            text: Api.t("mac_all_folders")
            onClicked: page.path = ""
        }
        Repeater {
            model: page.trail
            delegate: Row {
                id: step
                required property string modelData
                required property int index
                spacing: 4
                Icon {
                    anchors.verticalCenter: parent.verticalCenter
                    name: "chevron_right"
                    size: 18
                    color: Theme.m3onSurfaceVariant
                }
                Chip {
                    text: page.name(step.modelData)
                    selected: step.index === page.trail.length - 1
                    onClicked: page.path = step.modelData
                }
            }
        }
    }

    GridLayout {
        id: folders
        Layout.fillWidth: true
        Layout.leftMargin: Theme.spacing.extraLarge
        Layout.rightMargin: Theme.spacing.extraLarge
        columns: Math.max(1, Math.floor(width / 220))
        columnSpacing: 10
        rowSpacing: 10
        readonly property var list: {
            if (!page.path)
                return page.roots
            const found = []
            for (let i = 0; i < children.count; i++)
                found.push(children.get(i, "filePath"))
            return found
        }
        Repeater {
            model: folders.list
            delegate: Rectangle {
                id: folder
                required property string modelData
                function showMenu(x, y) {
                    Nav.menu([{ label: Api.t("qt_files"), icon: "open_new", action: () => Qt.openUrlExternally(Api.fileUrl(folder.modelData)) }], folder, x, y)
                }
                Layout.fillWidth: true
                implicitHeight: Theme.material ? 64 : 56
                radius: Theme.material ? (area.pressed ? Theme.corner(12) : Theme.corner(20))
                    : (area.pressed ? Theme.rounding.normal : Theme.rounding.large)
                color: Theme.material ? Theme.surfaceContainer : Theme.surfaceContainerHigh
                scale: !Theme.material || !Theme.spatial ? 1 : area.pressed ? 0.98 : 1
                Behavior on radius { NumberAnimation { duration: Theme.anim.fastSpatial; easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.curve.fastSpatial } }
                Behavior on scale { NumberAnimation { duration: Theme.anim.fastSpatial; easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.curve.fastSpatial } }
                RowLayout {
                    anchors.fill: parent
                    anchors.leftMargin: 16
                    anchors.rightMargin: 16
                    spacing: 12
                    Rectangle {
                        Layout.preferredWidth: Theme.material ? 40 : 22
                        Layout.preferredHeight: Theme.material ? 40 : 22
                        radius: Theme.material ? Theme.corner(12) : 0
                        color: Theme.material ? Theme.secondaryContainer : "transparent"
                        Icon {
                            anchors.centerIn: parent
                            name: "folder"
                            size: 22
                            color: Theme.material ? Theme.m3onSecondaryContainer : Theme.primaryIndicator
                        }
                    }
                    AppText {
                        Layout.fillWidth: true
                        text: page.name(folder.modelData)
                        color: Theme.m3onSurface
                        font.pixelSize: Theme.font.larger
                        font.weight: Theme.material ? Font.DemiBold : Font.Medium
                        elide: Text.ElideMiddle
                    }
                }
                StateLayer {
                    id: area
                    radius: folder.radius
                    acceptedButtons: Qt.LeftButton | Qt.RightButton
                    label: page.name(folder.modelData)
                    onActivated: page.path = folder.modelData
                    onMenuRequested: (x, y) => folder.showMenu(x, y)
                }
            }
        }
    }

    EmptyState {
        Layout.alignment: Qt.AlignHCenter
        visible: !page.path && page.roots.length === 0
        icon: "folder"
        title: Api.t("mac_no_music_folders")
        detail: Api.t("mac_add_folders_to_this_source_in_settings")
    }

    RowLayout {
        Layout.fillWidth: true
        Layout.leftMargin: Theme.spacing.extraLarge
        Layout.rightMargin: Theme.spacing.extraLarge
        visible: page.tracks.length > 0
        spacing: 8
        AppText {
            Layout.fillWidth: true
            text: Api.t("showcase_song_count", {count:page.tracks.length})
            color: Theme.m3onSurface
            font.pixelSize: Theme.font.title
            font.weight: Theme.material ? Font.ExtraBold : Font.Bold
        }
        Row {
            spacing: Theme.material ? 2 : 8
            TextButton {
                text: Api.t("play")
                icon: "play"
                kind: "filled"
                connected: Theme.material
                first: true
                onClicked: Store.playTracks(page.tracks, 0)
            }
            TextButton {
                text: Api.t("shuffle")
                icon: "shuffle"
                kind: "tonal"
                connected: Theme.material
                last: true
                onClicked: Store.playTracks(page.tracks, null, true)
            }
        }
    }

    TrackColumn {
        tracks: page.tracks
    }

    Loading {
        Layout.alignment: Qt.AlignHCenter
        visible: page.path.length > 0 && !page.loaded
    }
    EmptyState {
        Layout.alignment: Qt.AlignHCenter
        visible: page.path.length > 0 && page.loaded && (!!page.failure || (folders.list.length === 0 && page.tracks.length === 0))
        error: !!page.failure
        icon: "folder"
        title: page.failure ? Api.t("library_read_failed") : Api.t("no_tracks_found")
        detail: page.failure
        actionLabel: page.failure ? Api.t("retry") : ""
        onAction: page.load()
    }
}
