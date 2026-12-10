import QtQuick
import QtQuick.Layouts

/// A cover with a title and subtitle under it, for grids and shelves. Hovered, the cover lifts
/// and a play button springs up in its corner.
Item {
    id: tile
    property string title
    property string subtitle
    property var artwork: null
    property string icon: "album"
    property bool round: false
    property bool playable: true

    signal open
    signal play
    signal menu(real x, real y)

    implicitWidth: 168
    implicitHeight: width + 54

    readonly property bool hovered: area.containsMouse || playArea.containsMouse

    Cover {
        id: cover
        width: tile.width
        height: tile.width
        artwork: tile.artwork
        icon: tile.icon
        radius: tile.round ? width / 2 : Theme.material ? Theme.rounding.large : Theme.rounding.normal
        scale: !Theme.material ? 1 : area.pressed ? 0.97 : tile.hovered ? 1.03 : 1

        Behavior on scale {
            NumberAnimation {
                duration: Theme.anim.defaultSpatial
                easing.type: Easing.BezierSpline
                easing.bezierCurve: Theme.curve.defaultSpatial
            }
        }

        MouseArea {
            id: area
            anchors.fill: parent
            hoverEnabled: true
            cursorShape: Qt.PointingHandCursor
            acceptedButtons: Qt.LeftButton | Qt.RightButton
            onClicked: mouse => {
                if (mouse.button === Qt.RightButton)
                    tile.menu(mouse.x, mouse.y)
                else
                    tile.open()
            }
        }

        Rectangle {
            id: playButton
            anchors.right: parent.right
            anchors.bottom: parent.bottom
            anchors.margins: 10
            width: 48
            height: 48
            radius: playArea.pressed ? 14 : 24
            color: Theme.primaryContainer
            visible: tile.playable && !tile.round
            opacity: tile.hovered ? 1 : 0
            scale: tile.hovered ? 1 : 0.6

            Behavior on opacity { NumberAnimation { duration: Theme.anim.small } }
            Behavior on scale {
                NumberAnimation {
                    duration: Theme.anim.fastSpatial
                    easing.type: Easing.BezierSpline
                    easing.bezierCurve: Theme.curve.fastSpatial
                }
            }
            Behavior on radius {
                NumberAnimation {
                    duration: Theme.anim.fastSpatial
                    easing.type: Easing.BezierSpline
                    easing.bezierCurve: Theme.curve.fastSpatial
                }
            }

            Icon {
                anchors.centerIn: parent
                name: "play"
                size: 24
                color: Theme.m3onPrimaryContainer
            }
            MouseArea {
                id: playArea
                anchors.fill: parent
                hoverEnabled: true
                cursorShape: Qt.PointingHandCursor
                onClicked: tile.play()
            }
        }
    }

    ColumnLayout {
        anchors.top: cover.bottom
        anchors.topMargin: 10
        anchors.left: parent.left
        anchors.right: parent.right
        spacing: 2

        Text {
            Layout.fillWidth: true
            text: tile.title
            color: Theme.m3onSurface
            font.pixelSize: Theme.font.larger
            font.weight: Font.DemiBold
            elide: Text.ElideRight
            horizontalAlignment: tile.round ? Text.AlignHCenter : Text.AlignLeft
        }
        Text {
            Layout.fillWidth: true
            visible: tile.subtitle.length > 0
            text: tile.subtitle
            color: Theme.m3onSurfaceVariant
            font.pixelSize: Theme.font.normal
            elide: Text.ElideRight
            horizontalAlignment: tile.round ? Text.AlignHCenter : Text.AlignLeft
        }
    }
}
