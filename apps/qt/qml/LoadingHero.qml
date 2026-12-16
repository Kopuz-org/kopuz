import QtQuick
import QtQuick.Layouts

Row {
    id: loading
    property bool round: false
    Layout.fillWidth: true
    Layout.margins: Theme.spacing.extraLarge
    spacing: Theme.spacing.large
    Accessible.role: Accessible.ProgressBar
    Accessible.name: Api.t("discover_more_loading")

    Rectangle {
        id: photo
        width: Math.min(UiPrefs.tileWidth, loading.width / 3)
        height: width
        color: Theme.surfaceContainerHigh
        radius: loading.round ? width / 2 : Theme.rounding.large
    }
    Column {
        anchors.verticalCenter: parent.verticalCenter
        width: Math.max(0, loading.width - photo.width - loading.spacing)
        spacing: Theme.spacing.normal
        Repeater {
            model: [0.25, 0.6, 0.4]
            Rectangle {
                required property int index
                required property real modelData
                width: parent.width * modelData
                height: index === 1 ? Theme.font.title : Theme.font.normal
                color: Theme.surfaceContainerHigh
                radius: height / 2
            }
        }
    }
}
