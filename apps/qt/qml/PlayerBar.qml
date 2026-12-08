import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Kopuz

ToolBar {
    implicitHeight: 72

    RowLayout {
        anchors.fill: parent
        anchors.leftMargin: 16
        anchors.rightMargin: 16
        spacing: 12

        ColumnLayout {
            Layout.fillWidth: true
            spacing: 2

            Label {
                Layout.fillWidth: true
                text: Daemon.loaded ? Daemon.title : qsTr("Nothing playing")
                font.bold: true
                elide: Text.ElideRight
            }
            Label {
                Layout.fillWidth: true
                text: Daemon.artist
                opacity: 0.7
                elide: Text.ElideRight
                visible: Daemon.loaded
            }
        }

        ToolButton {
            icon.name: "media-skip-backward"
            text: qsTr("Previous")
            display: AbstractButton.IconOnly
            enabled: Daemon.loaded
            onClicked: Daemon.previous()
        }
        ToolButton {
            icon.name: Daemon.playing ? "media-playback-pause" : "media-playback-start"
            text: Daemon.playing ? qsTr("Pause") : qsTr("Play")
            display: AbstractButton.IconOnly
            enabled: Daemon.loaded
            onClicked: Daemon.toggle()
        }
        ToolButton {
            icon.name: "media-skip-forward"
            text: qsTr("Next")
            display: AbstractButton.IconOnly
            enabled: Daemon.loaded
            onClicked: Daemon.next()
        }
    }
}
