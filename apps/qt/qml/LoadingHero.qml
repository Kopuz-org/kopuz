import QtQuick
import QtQuick.Layouts

Row {
    id: loading
    property bool round: false
    property real shimmer: 1
    Layout.fillWidth: true
    Layout.margins: Theme.spacing.extraLarge
    spacing: Theme.spacing.large
    Accessible.role: Accessible.ProgressBar
    Accessible.name: Api.t("discover_more_loading")
    opacity: Theme.material ? shimmer : 1

    SequentialAnimation on shimmer {
        running: loading.visible && Theme.material && Theme.spatial && Desktop.showing(loading.Window.window)
        loops: Animation.Infinite
        onRunningChanged: if (!running) loading.shimmer = 1
        NumberAnimation { to: 0.45; duration: 900; easing.type: Easing.InOutSine }
        NumberAnimation { to: 1.0; duration: 900; easing.type: Easing.InOutSine }
    }

    Rectangle {
        id: photo
        width: Math.min(UiPrefs.tileWidth, loading.width / 3)
        height: width
        color: Theme.surfaceContainerHigh
        radius: loading.round ? width / 2 : Theme.material ? Theme.corner(24) : Theme.rounding.large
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
