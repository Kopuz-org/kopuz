pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls.Basic as Controls
import QtQuick.Layouts

Dialog {
    id: gallery
    title: Api.t("settings_group_theme")
    width: Math.min(1080, (parent ? parent.width / Desktop.uiScale : 760) - 48)
    readonly property var names: Palettes.order.concat(Object.keys(Store.config.customThemes || {}).sort((a, b) => label(a).localeCompare(label(b))))
    function label(name) { return Palettes.label(name) }
    signal picked()
    function choose(index) {
        if (index >= 0 && index < names.length && !Store.lockFor("theme")) {
            Store.setConfig("theme", names[index])
            picked()
            close()
        }
    }

    onAboutToShow: {
        grid.currentIndex = Math.max(0, names.indexOf(Theme.themeName))
        grid.positionViewAtIndex(grid.currentIndex, GridView.Contain)
    }
    onOpened: grid.forceActiveFocus()

    GridView {
        id: grid
        objectName: "themeChoices"
        Layout.fillWidth: true
        Layout.preferredHeight: Math.min(contentHeight, (gallery.parent ? gallery.parent.height / Desktop.uiScale : 700) - 240)
        clip: true
        cellWidth: Math.floor(width / Math.max(2, Math.min(6, Math.floor(width / 168))))
        cellHeight: 94
        model: gallery.names
        boundsBehavior: Flickable.StopAtBounds
        keyNavigationEnabled: true
        activeFocusOnTab: true
        highlightMoveDuration: 0
        Controls.ScrollBar.vertical: ThemedScrollBar { id: indicator; surface: Theme.surfaceContainerHigh }
        Keys.onPressed: event => {
            if (!Nav.boundary(event)) return
            event.accepted = true
            Nav.jump(grid, event.key === Qt.Key_End)
        }
        Keys.onShortcutOverride: event => event.accepted = Nav.boundary(event) || Nav.plain(event) &&
            [Qt.Key_Left, Qt.Key_Right, Qt.Key_Up, Qt.Key_Down, Qt.Key_Return, Qt.Key_Enter, Qt.Key_Space].includes(event.key)
        Keys.onReturnPressed: gallery.choose(currentIndex)
        Keys.onEnterPressed: gallery.choose(currentIndex)
        Keys.onSpacePressed: gallery.choose(currentIndex)
        delegate: Item {
            id: tile
            required property string modelData
            required property int index
            readonly property var colors: Palettes.get(modelData)
            readonly property bool chosen: modelData === Theme.themeName
            width: grid.cellWidth
            height: grid.cellHeight
            Rectangle {
                id: swatch
                anchors.fill: parent
                anchors.margins: 4
                color: tile.colors.bg
                radius: Theme.material ? (swatchArea.pressed ? Theme.corner(14) : Theme.corner(20)) : Theme.rounding.normal
                scale: !Theme.material || !Theme.spatial ? 1 : swatchArea.pressed ? 0.97 : swatchArea.containsMouse ? 1.02 : 1
                border.width: Desktop.keyboardNavigation && tile.GridView.isCurrentItem && grid.activeFocus ? 3 : (Theme.material && tile.chosen ? 2 : 1)
                border.color: border.width > 1 ? Theme.readable(Theme.primary, tile.colors.bg, 3) : Theme.outlineVariant
                Behavior on radius {
                    NumberAnimation {
                        duration: Theme.anim.fastSpatial
                        easing.type: Easing.BezierSpline
                        easing.bezierCurve: Theme.curve.fastSpatial
                    }
                }
                Behavior on scale {
                    NumberAnimation {
                        duration: Theme.anim.fastSpatial
                        easing.type: Easing.BezierSpline
                        easing.bezierCurve: Theme.curve.fastSpatial
                    }
                }
                Row {
                    x: 14
                    y: 14
                    spacing: 4
                    Repeater {
                        model: ["accent", "highlight", "progress"]
                        Rectangle {
                            required property string modelData
                            width: 22
                            height: 22
                            radius: width / 2
                            color: tile.colors[modelData]
                        }
                    }
                }
                Rectangle {
                    anchors.top: parent.top
                    anchors.right: parent.right
                    anchors.margins: 12
                    visible: tile.chosen
                    width: Theme.material ? 24 : 20
                    height: width
                    radius: width / 2
                    color: Theme.material ? Theme.primary : "transparent"
                    Icon {
                        anchors.centerIn: parent
                        name: "check"
                        color: Theme.material ? Theme.m3onPrimary : caption.color
                        size: Theme.material ? 16 : 20
                    }
                }
                AppText {
                    id: caption
                    x: 14
                    width: parent.width - 28
                    anchors.bottom: parent.bottom
                    anchors.bottomMargin: 12
                    text: gallery.label(tile.modelData)
                    color: Theme.readable(tile.colors.text, tile.colors.bg)
                    font.pixelSize: Theme.font.normal
                    font.weight: Font.DemiBold
                    elide: Text.ElideRight
                }
                StateLayer {
                    id: swatchArea
                    focusable: false
                    radius: swatch.radius
                    label: caption.text
                    color: caption.color
                    Accessible.checked: tile.chosen
                    Accessible.checkable: true
                    onActivated: gallery.choose(tile.index)
                }
            }
        }
    }
    actions: [TextButton { text: Api.t("cancel"); kind: "text"; onClicked: gallery.close() }]
}
