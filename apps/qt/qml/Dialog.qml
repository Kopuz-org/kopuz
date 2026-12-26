import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Layouts

Popup {
    id: dialog
    property string title
    property string icon
    default property alias content: body.data
    property alias actions: buttons.data
    readonly property alias viewport: scroller

    function reveal(item) {
        const y = item.mapToItem(scroller.contentItem, 0, 0).y
        const top = y - Theme.spacing.small
        // The top wins when the item is taller than the view.
        scroller.contentY = Math.max(0, Math.min(scroller.contentHeight - scroller.height, top,
            Math.max(y + item.height + Theme.spacing.small - scroller.height, scroller.contentY)))
    }

    parent: Overlay.overlay
    // anchors.centerIn keeps the scale from when the popup opened.
    x: Math.round(((parent?.width || 0) - width) / 2)
    y: Math.round(((parent?.height || 0) - height) / 2)
    scale: Desktop.uiScale
    width: Math.min(560, (parent ? parent.width / Desktop.uiScale : 600) - 48)
    height: Math.min(implicitHeight, (parent ? parent.height / Desktop.uiScale : 600) - 48)
    modal: true
    focus: true
    padding: 24
    closePolicy: Popup.CloseOnEscape | Popup.CloseOnPressOutside
    readonly property PopupCount counter: PopupCount { shown: dialog.visible }

    Overlay.modal: Rectangle {
        color: Theme.alpha(Theme.scrim, 0.45)
        Behavior on opacity {
            NumberAnimation {
                duration: Theme.anim.effects
                easing.type: Easing.BezierSpline
                easing.bezierCurve: Theme.curve.effects
            }
        }
    }

    enter: Transition {
        NumberAnimation { property: "scale"; from: (Theme.material ? 0.94 : 0.97) * Desktop.uiScale; to: Desktop.uiScale; duration: Theme.anim.defaultSpatial; easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.curve.defaultSpatial }
        NumberAnimation { property: "opacity"; from: 0; to: 1; duration: Theme.anim.fastEffects; easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.curve.fastEffects }
    }
    exit: Transition {
        NumberAnimation { property: "scale"; to: (Theme.material ? 0.96 : 0.98) * Desktop.uiScale; duration: Theme.anim.fastSpatial; easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.curve.fastSpatial }
        NumberAnimation { property: "opacity"; to: 0; duration: Theme.anim.fastEffects; easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.curve.fastEffects }
    }

    background: Rectangle {
        radius: Theme.material ? Theme.corner(28) : Theme.rounding.large
        color: Theme.surfaceContainerHigh
    }

    contentItem: ColumnLayout {
        LayoutMirroring.enabled: Api.rtl
        LayoutMirroring.childrenInherit: true
        spacing: 16

        Icon {
            Layout.alignment: Qt.AlignHCenter
            visible: dialog.icon.length > 0
            name: dialog.icon
            size: 24
            color: Theme.secondary
        }
        ScrollHeader {
            edges: indicator.edges
            Layout.fillWidth: true
            visible: dialog.title.length > 0
            Layout.leftMargin: -padding
            Layout.rightMargin: -padding
            padding: Theme.spacing.small
            AppText {
                Layout.fillWidth: true
                text: dialog.title
                color: Theme.m3onSurface
                font.pixelSize: Theme.font.title
                font.weight: Font.DemiBold
                horizontalAlignment: dialog.icon.length > 0 ? Text.AlignHCenter : Text.AlignLeft
                wrapMode: Text.Wrap
            }
        }
        Flickable {
            id: scroller
            property Wheel wheel: Wheel { flick: scroller; inPopup: true }
            ScrollBar.vertical: ThemedScrollBar { id: indicator; surface: Theme.surfaceContainerHigh }
            Layout.fillWidth: true
            Layout.fillHeight: true
            Layout.preferredHeight: body.implicitHeight
            // Run the scrollbar through the dialog's padding, clear of the controls.
            readonly property real gutter: Theme.spacing.larger
            Layout.rightMargin: -gutter
            contentHeight: body.implicitHeight
            clip: true
            boundsBehavior: Flickable.StopAtBounds
            ColumnLayout {
                id: body
                x: Api.rtl ? scroller.gutter : 0
                width: parent.width - scroller.gutter
                spacing: 12
            }
        }
        Flow {
            id: buttons
            Layout.alignment: Qt.AlignRight
            Layout.maximumWidth: parent.width
            // Flow keeps its first implicit width, and would wrap an action shown later.
            Layout.preferredWidth: Array.from(children).filter(item => item.visible)
                .reduce((sum, item) => sum + item.implicitWidth + spacing, -spacing)
            spacing: 8
        }
    }
}
