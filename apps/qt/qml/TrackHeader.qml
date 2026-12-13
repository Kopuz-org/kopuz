import QtQuick
import QtQuick.Layouts

Item {
    id: header
    property bool showsAlbum: true
    implicitHeight: 36

    RowLayout {
        anchors.fill: parent
        anchors.leftMargin: 8
        anchors.rightMargin: 12
        spacing: 14
        Label {
            Layout.preferredWidth: 24
            horizontalAlignment: Text.AlignRight
            text: "#"
        }
        Item { Layout.preferredWidth: 40 }
        Label {
            Layout.fillWidth: true
            Layout.preferredWidth: 3
            text: Api.t("title")
        }
        Label {
            Layout.fillWidth: true
            Layout.preferredWidth: 2
            visible: header.showsAlbum && header.width > 640
            text: Api.t("album")
        }
        Item { Layout.preferredWidth: 32 }
        Item {
            Layout.preferredWidth: 48
            implicitHeight: 16
            Icon {
                anchors.right: parent.right
                anchors.verticalCenter: parent.verticalCenter
                name: "timer"
                size: 15
                color: Theme.m3onSurfaceVariant
            }
        }
    }

    Rectangle {
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.bottom: parent.bottom
        height: 1
        color: Theme.outlineVariant
    }

    component Label: AppText {
        color: Theme.m3onSurfaceVariant
        font.pixelSize: Theme.font.normal
        font.weight: Font.Medium
        elide: Text.ElideRight
    }
}
