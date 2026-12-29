import QtQuick
import QtQuick.Layouts

Item {
    id: row
    property string title
    property string subtitle
    property string preference
    property string preferenceLock: preference
    property string setting
    property string lockKey: setting
    property bool disabled: false
    property bool selected: false
    default property alias control: end.data

    readonly property string lock: (lockKey && Store.lockFor(lockKey)) || UiPrefs.lockFor(preferenceLock)
    readonly property bool inactive: disabled || lock.length > 0 || !enabled

    readonly property bool stacked: width < Theme.font.normal * 40
    readonly property var siblings: parent ? Array.from(parent.visibleChildren) : []
    readonly property int siblingIndex: siblings.indexOf(row)
    readonly property bool firstRow: siblingIndex <= 0
    readonly property bool lastRow: siblingIndex < 0 || siblingIndex === siblings.length - 1
    readonly property bool striped: siblingIndex % 2 === 1
    readonly property bool saved: indicator.running
    property Timer indicator: Timer { interval: 2000 }
    property Connections writes: Connections {
        target: Store
        function onConfigSaved(name) {
            if (row.lockKey && name === row.lockKey) row.indicator.restart()
        }
    }

    Layout.fillWidth: true
    implicitHeight: Math.max(Theme.toolbarButton + Theme.spacing.normal, layout.implicitHeight + Theme.spacing.large)
    HoverHandler { id: hover }
    Rectangle {
        anchors.fill: parent
        readonly property real outer: Theme.corner(16)
        readonly property real inner: Theme.corner(4)
        readonly property real pressedRadius: Theme.corner(16)
        radius: Theme.material ? inner : Theme.rounding.normal
        topLeftRadius: !Theme.material ? radius : rowState.pressed ? pressedRadius : (row.firstRow || row.selected) ? outer : inner
        topRightRadius: topLeftRadius
        bottomLeftRadius: !Theme.material ? radius : rowState.pressed ? pressedRadius : (row.lastRow || row.selected) ? outer : inner
        bottomRightRadius: bottomLeftRadius
        color: Theme.material
            ? (row.selected ? Theme.secondaryContainer : Theme.surfaceContainer)
            : Theme.alpha(Theme.m3onSurface, hover.hovered ? 0.07 : row.striped ? 0.026 : 0)
        Behavior on color {
            ColorAnimation {
                duration: Theme.anim.effects
                easing.type: Easing.BezierSpline
                easing.bezierCurve: Theme.curve.effects
            }
        }
        Behavior on topLeftRadius {
            NumberAnimation {
                duration: Theme.anim.fastSpatial
                easing.type: Easing.BezierSpline
                easing.bezierCurve: Theme.curve.fastSpatial
            }
        }
        Behavior on bottomLeftRadius {
            NumberAnimation {
                duration: Theme.anim.fastSpatial
                easing.type: Easing.BezierSpline
                easing.bezierCurve: Theme.curve.fastSpatial
            }
        }
        StateLayer {
            id: rowState
            visible: Theme.material
            focusable: false
            disabled: row.inactive
            cursorShape: Qt.ArrowCursor
            label: row.title
            color: row.selected ? Theme.m3onSecondaryContainer : Theme.m3onSurface
        }
    }
    GridLayout {
        id: layout
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.leftMargin: Theme.spacing.large
        anchors.rightMargin: Theme.spacing.large
        anchors.verticalCenter: parent.verticalCenter
        columns: row.stacked ? 1 : 2
        columnSpacing: Theme.spacing.normal
        rowSpacing: Theme.spacing.small
        ColumnLayout {
            Layout.fillWidth: true
            Layout.minimumWidth: 0
            spacing: Theme.unit / 2
            opacity: row.inactive ? (Theme.material ? 0.38 : 0.5) : 1
            AppText {
                Layout.fillWidth: true
                text: row.title
                color: Theme.m3onSurface
                font.pixelSize: Theme.font.larger
                wrapMode: Text.Wrap
            }
            AppText {
                Layout.fillWidth: true
                visible: row.subtitle.length > 0
                text: row.subtitle
                color: Theme.m3onSurfaceVariant
                font.pixelSize: Theme.font.normal
                wrapMode: Text.Wrap
            }
            RowLayout {
                visible: row.lock.length > 0
                spacing: 6
                Icon {
                    name: "lock"
                    size: 14
                    color: Theme.m3onSurfaceVariant
                }
                AppText {
                    Layout.fillWidth: true
                    text: row.lock
                    color: Theme.m3onSurfaceVariant
                    font.pixelSize: Theme.font.smaller
                    wrapMode: Text.Wrap
                }
            }
            RowLayout {
                visible: row.saved
                spacing: Theme.spacing.small
                Icon { name: "check"; color: Theme.success; size: Theme.font.normal }
                AppText { text: Api.t("setting_saved"); color: Theme.success; font.pixelSize: Theme.font.small }
            }
        }
        RowLayout {
            id: end
            Layout.fillWidth: row.stacked
            Layout.maximumWidth: row.stacked ? layout.width : layout.width * 0.65
            spacing: Theme.spacing.small
            enabled: !row.inactive
            opacity: row.inactive ? 0.38 : 1
        }
    }
}
