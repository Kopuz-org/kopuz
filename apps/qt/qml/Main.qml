import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Kopuz

ApplicationWindow {
    id: window
    width: 1100
    height: 720
    minimumWidth: 640
    minimumHeight: 420
    visible: true
    title: Daemon.loaded ? Daemon.title + " · Kopuz" : "Kopuz"

    RowLayout {
        anchors.fill: parent
        anchors.bottomMargin: bar.height
        spacing: 0

        ListView {
            id: sidebar
            Layout.preferredWidth: 220
            Layout.fillHeight: true
            currentIndex: 0
            model: [qsTr("Home"), qsTr("Library"), qsTr("Search"), qsTr("Radio"), qsTr("Playlists"), qsTr("Settings")]
            delegate: ItemDelegate {
                required property string modelData
                required property int index
                width: ListView.view.width
                text: modelData
                highlighted: ListView.isCurrentItem
                onClicked: sidebar.currentIndex = index
            }
        }

        ToolSeparator {
            orientation: Qt.Vertical
            Layout.fillHeight: true
        }

        Pane {
            Layout.fillWidth: true
            Layout.fillHeight: true

            Label {
                anchors.centerIn: parent
                text: Daemon.connected ? sidebar.model[sidebar.currentIndex] : qsTr("Connecting to kopuzd…")
                font.pixelSize: 22
                opacity: 0.7
            }
        }
    }

    PlayerBar {
        id: bar
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.bottom: parent.bottom
    }
}
