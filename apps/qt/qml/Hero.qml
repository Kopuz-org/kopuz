import QtQuick
import QtQuick.Layouts
import QtQuick.Effects

/// The top of an album, artist or playlist: its cover large, a blurred wash of it behind, the
/// title and the play buttons.
Item {
    id: hero
    property var artwork: null
    property string kicker
    property string title
    property string subtitle
    property string detail
    property bool round: false
    property string icon: "album"
    default property alias actions: buttons.data

    Layout.fillWidth: true
    implicitHeight: 320

    Item {
        id: wash
        anchors.fill: parent
        clip: true
        Image {
            id: washCover
            anchors.centerIn: parent
            width: parent.width * 1.2
            height: width
            source: Api.art(hero.artwork, false)
            sourceSize: Qt.size(128, 128)
            fillMode: Image.PreserveAspectCrop
            asynchronous: true
            visible: false
        }
        MultiEffect {
            anchors.fill: washCover
            source: washCover
            blurEnabled: true
            blur: 1
            blurMax: 64
            saturation: 0.2
            opacity: 0.45
        }
        Rectangle {
            anchors.fill: parent
            gradient: Gradient {
                GradientStop { position: 0; color: Theme.alpha(Theme.surface, 0.2) }
                GradientStop { position: 1; color: Theme.surface }
            }
        }
    }

    RowLayout {
        anchors.fill: parent
        anchors.margins: Theme.spacing.extraLarge
        anchors.topMargin: 40
        spacing: 28

        Cover {
            Layout.preferredWidth: 232
            Layout.preferredHeight: 232
            Layout.alignment: Qt.AlignBottom
            artwork: hero.artwork
            hq: true
            icon: hero.icon
            radius: hero.round ? 116 : Theme.rounding.large
        }

        ColumnLayout {
            Layout.fillWidth: true
            Layout.alignment: Qt.AlignBottom
            spacing: 6

            Text {
                visible: hero.kicker.length > 0
                text: hero.kicker.toUpperCase()
                color: Theme.primary
                font.pixelSize: Theme.font.smaller
                font.weight: Font.Bold
                font.letterSpacing: 1
            }
            Text {
                Layout.fillWidth: true
                text: hero.title
                color: Theme.m3onSurface
                font.pixelSize: Theme.font.display
                font.weight: Font.Black
                wrapMode: Text.Wrap
                maximumLineCount: 2
                elide: Text.ElideRight
            }
            Text {
                Layout.fillWidth: true
                visible: hero.subtitle.length > 0
                text: hero.subtitle
                color: Theme.m3onSurface
                font.pixelSize: Theme.font.large
                font.weight: Font.Medium
                elide: Text.ElideRight
            }
            Text {
                Layout.fillWidth: true
                visible: hero.detail.length > 0
                text: hero.detail
                color: Theme.m3onSurfaceVariant
                font.pixelSize: Theme.font.normal
                elide: Text.ElideRight
            }
            RowLayout {
                id: buttons
                Layout.topMargin: 14
                spacing: 10
            }
        }
    }
}
