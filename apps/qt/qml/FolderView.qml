import QtQuick
import QtQuick.Layouts
import Qt.labs.folderlistmodel

/// The library by the folders it was scanned from: each music folder, its subfolders on disk,
/// and the songs under the one open.
ScrollPage {
    id: page
    topPadding: 4
    gap: 20
    property string path: ""
    property var tracks: []
    property bool loaded: false

    readonly property var roots: {
        const source = Store.activeSource
        const field = source ? (source.settings || []).find(item => item.key === "directories") : null
        if (!field || !field.value)
            return []
        try {
            return JSON.parse(field.value)
        } catch (error) {
            return []
        }
    }
    readonly property var trail: {
        if (!path)
            return []
        const root = roots.find(item => path.startsWith(item)) || path
        const steps = [root]
        let current = root
        for (const part of path.slice(root.length).split("/").filter(part => part.length > 0)) {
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
        if (!path)
            return
        const asked = path
        Api.all("GetFolderTracks", { prefix: asked }, reply => ({ items: reply.items || [], total: reply.total || 0 }), items => {
            if (asked !== page.path)
                return
            page.tracks = items
            page.loaded = true
        })
    }

    FolderListModel {
        id: children
        folder: page.path ? "file://" + page.path : ""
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
            text: qsTr("All folders")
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
                Layout.fillWidth: true
                implicitHeight: 56
                radius: area.pressed ? Theme.rounding.normal : Theme.rounding.large
                color: Theme.surfaceContainerHigh
                Behavior on radius { NumberAnimation { duration: Theme.anim.fastSpatial; easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.curve.fastSpatial } }
                RowLayout {
                    anchors.fill: parent
                    anchors.leftMargin: 16
                    anchors.rightMargin: 16
                    spacing: 12
                    Icon {
                        name: "folder"
                        size: 22
                        color: Theme.primary
                    }
                    Text {
                        Layout.fillWidth: true
                        text: page.name(folder.modelData)
                        color: Theme.m3onSurface
                        font.pixelSize: Theme.font.larger
                        font.weight: Font.Medium
                        elide: Text.ElideMiddle
                    }
                }
                StateLayer {
                    id: area
                    radius: folder.radius
                    acceptedButtons: Qt.LeftButton | Qt.RightButton
                    onClicked: mouse => {
                        if (mouse.button === Qt.RightButton)
                            Nav.menu([{ label: qsTr("Show in Files"), icon: "open_new", action: () => Qt.openUrlExternally("file://" + folder.modelData) }], folder, mouse.x, mouse.y)
                        else
                            page.path = folder.modelData
                    }
                }
            }
        }
    }

    ColumnLayout {
        Layout.alignment: Qt.AlignHCenter
        Layout.topMargin: 60
        visible: !page.path && page.roots.length === 0
        spacing: 8
        Icon {
            Layout.alignment: Qt.AlignHCenter
            name: "folder"
            size: 48
            color: Theme.m3onSurfaceVariant
        }
        Text {
            Layout.alignment: Qt.AlignHCenter
            text: qsTr("No music folders")
            color: Theme.m3onSurface
            font.pixelSize: Theme.font.title
            font.weight: Font.DemiBold
        }
        Text {
            Layout.alignment: Qt.AlignHCenter
            text: qsTr("Add folders to this source in Settings.")
            color: Theme.m3onSurfaceVariant
            font.pixelSize: Theme.font.normal
        }
    }

    RowLayout {
        Layout.leftMargin: Theme.spacing.extraLarge
        Layout.rightMargin: Theme.spacing.extraLarge
        visible: page.tracks.length > 0
        spacing: 8
        Text {
            Layout.fillWidth: true
            text: Api.plural(qsTr("%1 song"), qsTr("%1 songs"), page.tracks.length)
            color: Theme.m3onSurface
            font.pixelSize: Theme.font.title
            font.weight: Font.Bold
        }
        TextButton {
            text: qsTr("Play")
            icon: "play"
            onClicked: Store.playTracks(page.tracks, 0)
        }
        TextButton {
            text: qsTr("Shuffle")
            icon: "shuffle"
            kind: "tonal"
            onClicked: Store.playTracks(page.tracks, 0, true)
        }
    }

    TrackColumn {
        tracks: page.tracks
    }

    Loading {
        Layout.alignment: Qt.AlignHCenter
        visible: page.path.length > 0 && !page.loaded
    }
}
