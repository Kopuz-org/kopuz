import QtQuick
import QtQuick.Layouts

Item {
    id: row
    property var track: ({})
    property int position: 0
    property bool first: position === 0
    property bool last: ListView.view ? position === ListView.view.count - 1 : false
    property bool numbered: false
    property bool showsAlbum: true
    property bool indexed: !Theme.material && !numbered

    property var selection: null
    property bool keyed: false
    readonly property bool selected: !!selection && selection.count > 0 && selection.has(track.key)

    signal play
    signal menu(real x, real y)

    readonly property bool current: Store.track !== null && Store.track.key === track.key
    readonly property color ink: Theme.material && selected ? Theme.m3onPrimaryContainer
        : Theme.material && current ? Theme.m3onSecondaryContainer : Theme.m3onSurface
    readonly property color detail: Theme.material && (current || selected) ? ink : Theme.m3onSurfaceVariant
    readonly property bool favorite: Store.isFavorite(track.key)

    implicitHeight: UiPrefs.compact ? 44 : 56
    Accessible.role: Accessible.ListItem
    Accessible.name: (track.title || "") + (track.artist ? ", " + track.artist : "")
    Accessible.selected: selected

    Rectangle {
        anchors.fill: parent
        z: 3
        radius: Theme.rounding.small
        color: "transparent"
        border.width: 2
        border.color: Theme.primary
        visible: row.keyed
    }

    Rectangle {
        anchors.fill: parent
        anchors.bottomMargin: Theme.material ? 2 : 0
        radius: !Theme.material ? Theme.rounding.small : row.current ? height / 2 : 5
        topLeftRadius: Theme.material && row.first && !row.current ? 18 : radius
        topRightRadius: topLeftRadius
        bottomLeftRadius: Theme.material && row.last && !row.current ? 18 : radius
        bottomRightRadius: bottomLeftRadius
        color: Theme.material ? (row.selected ? Theme.primaryContainer : row.current ? Theme.secondaryContainer : Theme.surfaceContainerLow)
            : row.selected ? Theme.alpha(Theme.primary, 0.2) : row.current ? Theme.alpha(Theme.primary, 0.1) : "transparent"
        Behavior on color { ColorAnimation { duration: Theme.anim.effects } }
        Behavior on radius { NumberAnimation { duration: Theme.anim.fastSpatial; easing.type: Easing.OutCubic } }

        StateLayer {
            id: area
            focusable: false
            radius: parent.radius
            acceptedButtons: Qt.LeftButton | Qt.RightButton
            onDoubleClicked: row.play()
            onClicked: mouse => {
                if (mouse.button === Qt.RightButton) {
                    if (row.selected && row.selection.count > 1) {
                        const picked = row.selection
                        Nav.menu(Nav.tracksMenu(picked.tracks(), () => picked.clear()), row, mouse.x, mouse.y)
                        return
                    }
                    if (row.selection && !row.selected)
                        row.selection.clear()
                    row.menu(mouse.x, mouse.y)
                } else if (row.selection)
                    row.selection.click(row.position, mouse.modifiers)
            }
        }
    }

    RowLayout {
        anchors.fill: parent
        anchors.leftMargin: 8
        anchors.rightMargin: 12
        spacing: 14

        AppText {
            visible: row.indexed
            Layout.preferredWidth: 24
            horizontalAlignment: Text.AlignRight
            text: row.position + 1
            color: row.current ? Theme.primary : Theme.alpha(Theme.m3onSurface, 0.6)
            font.pixelSize: Theme.font.normal
            font.features: { "tnum": 1 }
        }

        Item {
            Layout.preferredWidth: row.numbered ? 28 : UiPrefs.compact ? 34 : 40
            Layout.preferredHeight: UiPrefs.compact ? 34 : 40

            Cover {
                anchors.fill: parent
                visible: !row.numbered && Store.config.showRowImages !== false
                artwork: row.track.artwork || null
                radius: Theme.rounding.small - 2
            }

            AppText {
                anchors.centerIn: parent
                visible: row.numbered && !(area.containsMouse || playArea.containsMouse) && !row.current
                text: row.track.trackNumber || row.position + 1
                color: row.detail
                font.pixelSize: Theme.font.normal
                font.features: { "tnum": 1 }
            }

            Rectangle {
                anchors.fill: parent
                radius: row.numbered ? width / 2 : Theme.rounding.small - 2
                color: row.numbered ? "transparent" : Theme.alpha(Theme.scrim, 0.45)
                visible: area.containsMouse || playArea.containsMouse || row.current

                Equalizer {
                    anchors.centerIn: parent
                    visible: row.current && Store.playing && !(area.containsMouse || playArea.containsMouse)
                    color: row.numbered ? Theme.primary : "white"
                }
                Icon {
                    anchors.centerIn: parent
                    visible: area.containsMouse || playArea.containsMouse || !Store.playing
                    name: "play"
                    size: 20
                    color: row.numbered ? Theme.primary : "white"
                }
            }
            MouseArea {
                id: playArea
                anchors.fill: parent
                hoverEnabled: true
                cursorShape: Qt.PointingHandCursor
                onClicked: row.play()
            }
        }

        ColumnLayout {
            Layout.fillWidth: true
            Layout.preferredWidth: 3
            spacing: 2

            AppText {
                Layout.fillWidth: true
                text: row.track.title || ""
                color: row.current && !Theme.material ? Theme.primary : row.ink
                font.pixelSize: Theme.font.larger
                font.weight: row.current ? Font.DemiBold : Font.Normal
                elide: Text.ElideRight
            }
            AppText {
                Layout.fillWidth: true
                text: row.track.artist || ""
                color: row.detail
                font.pixelSize: Theme.font.normal
                elide: Text.ElideRight
            }
        }

        AppText {
            Layout.fillWidth: true
            Layout.preferredWidth: 2
            visible: row.showsAlbum && row.width > 640
            text: row.track.album || ""
            color: row.detail
            font.pixelSize: Theme.font.normal
            elide: Text.ElideRight
        }

        IconButton {
            icon: row.favorite ? "favorite" : "favorite_border"
            size: 32
            iconColor: row.favorite ? (Theme.material ? Theme.tertiary : Theme.primary) : Theme.m3onSurfaceVariant
            tip: row.favorite ? Api.t("remove_from_favorites") : Api.t("add_to_favorites")
            focusable: true
            opacity: row.favorite || area.containsMouse || containsMouse || activeFocus ? 1 : 0
            onClicked: Store.setFavorite(row.track.key, !row.favorite)
        }

        AppText {
            Layout.preferredWidth: 48
            horizontalAlignment: Text.AlignRight
            text: row.track.durationMs ? Api.clock(row.track.durationMs) : ""
            color: row.detail
            font.pixelSize: Theme.font.normal
            font.features: { "tnum": 1 }
        }
    }
}
