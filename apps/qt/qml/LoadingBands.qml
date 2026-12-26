import QtQuick
import QtQuick.Layouts

Column {
    id: bands
    property int rows: 3
    property bool tiles: true
    property bool round: false
    readonly property int columns: tiles ? Math.max(1, Math.floor(width / (UiPrefs.tileWidth + spacing))) : 1
    readonly property real cell: Math.floor((width - (columns - 1) * spacing) / columns)
    property real shimmer: 1
    Layout.fillWidth: true
    Layout.leftMargin: Theme.spacing.extraLarge
    Layout.rightMargin: Theme.spacing.extraLarge
    spacing: tiles ? Theme.spacing.large : Theme.spacing.smaller
    Accessible.role: Accessible.ProgressBar
    Accessible.name: Api.t("discover_more_loading")
    opacity: Theme.material ? shimmer : 1

    SequentialAnimation on shimmer {
        running: bands.visible && Theme.material && Theme.spatial && Desktop.showing(bands.Window.window)
        loops: Animation.Infinite
        onRunningChanged: if (!running) bands.shimmer = 1
        NumberAnimation { to: 0.45; duration: 900; easing.type: Easing.InOutSine }
        NumberAnimation { to: 1.0; duration: 900; easing.type: Easing.InOutSine }
    }

    Repeater {
        model: bands.visible ? bands.rows : 0
        Row {
            spacing: bands.spacing
            Repeater {
                model: bands.columns
                Row {
                    width: bands.cell
                    spacing: Theme.spacing.normal
                    Rectangle {
                        width: bands.tiles ? bands.cell : Theme.spacing.extraLarge + Theme.spacing.normal
                        height: width
                        radius: bands.round ? width / 2 : Theme.material ? Theme.corner(bands.tiles ? 20 : 12) : Theme.rounding.small
                        color: Theme.surfaceContainerHigh
                    }
                    Column {
                        visible: !bands.tiles
                        spacing: Theme.spacing.small
                        anchors.verticalCenter: parent.verticalCenter
                        Rectangle {
                            width: bands.width * 0.42
                            height: Theme.spacing.normal
                            radius: height / 2
                            color: Theme.surfaceContainerHigh
                        }
                        Rectangle {
                            width: bands.width * 0.26
                            height: Theme.spacing.smaller
                            radius: height / 2
                            color: Theme.surfaceContainerHigh
                        }
                    }
                }
            }
        }
    }
}
