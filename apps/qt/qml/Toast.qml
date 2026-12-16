import QtQuick
import QtQuick.Layouts

Rectangle {
    id: toast
    property var current: null
    property var waiting: []
    property bool shown: false
    readonly property bool error: !!current && current.level === "NOTICE_LEVEL_ERROR"

    width: Math.min(560, Math.max(240, label.implicitWidth + 64 + (action.visible ? action.implicitWidth + 12 : 0)))
    height: Math.max(52, label.height + 24)
    radius: Theme.rounding.normal
    color: toast.error ? Theme.errorContainer : Theme.inverseSurface
    opacity: shown ? 1 : 0
    scale: shown ? 1 : 0.9
    visible: opacity > 0

    Behavior on opacity { NumberAnimation { duration: Theme.anim.small } }
    Behavior on scale { NumberAnimation { duration: Theme.anim.fastSpatial; easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.curve.fastSpatial } }

    function present(notice) {
        current = notice
        shown = true
        hide.interval = notice.action?.timeout || (notice.level === "NOTICE_LEVEL_ERROR" || notice.action ? 7000 : 4200)
        hide.restart()
    }

    function dismiss() {
        hide.stop()
        if (waiting.length > 0) {
            const next = waiting[0]
            waiting = waiting.slice(1)
            present(next)
        } else {
            shown = false
        }
    }

    Connections {
        target: Store
        function onNoticeSerialChanged() {
            const notice = { text: Store.notice, level: Store.noticeLevel, action: Store.noticeAction }
            if (!UiPrefs.values.errors && notice.level === "NOTICE_LEVEL_ERROR")
                return
            if (toast.shown && !notice.action && toast.current && toast.current.text === notice.text)
                hide.restart()
            else if (toast.shown)
                toast.waiting = toast.waiting.filter(item => item.text !== notice.text).concat([notice]).slice(-4)
            else
                toast.present(notice)
        }
    }

    Timer {
        id: hide
        interval: 4200
        onTriggered: toast.dismiss()
    }

    RowLayout {
        anchors.fill: parent
        anchors.leftMargin: 18
        anchors.rightMargin: 8
        spacing: 12
        AppText {
            id: label
            Layout.fillWidth: true
            Layout.maximumWidth: 420
            text: toast.current ? toast.current.text : ""
            color: toast.error ? Theme.m3onErrorContainer : Theme.inverseOnSurface
            font.pixelSize: Theme.font.normal
            wrapMode: Text.Wrap
            maximumLineCount: 3
            elide: Text.ElideRight
        }
        TextButton {
            id: action
            visible: !!toast.current && !!toast.current.action
            kind: "text"
            textColor: toast.error ? Theme.m3onErrorContainer : Theme.inversePrimary
            text: toast.current && toast.current.action ? toast.current.action.label : ""
            onClicked: {
                if (!toast.current || !toast.current.action)
                    return
                const run = toast.current.action.run
                toast.dismiss()
                run()
            }
        }
        AppText {
            visible: toast.waiting.length > 0
            text: "+" + toast.waiting.length
            color: toast.error ? Theme.m3onErrorContainer : Theme.inverseOnSurface
            font.pixelSize: Theme.font.small
            opacity: 0.7
        }
        IconButton {
            icon: "close"
            size: 36
            tip: qsTr("Dismiss")
            iconColor: toast.error ? Theme.m3onErrorContainer : Theme.inverseOnSurface
            onClicked: toast.dismiss()
        }
    }

    MouseArea {
        anchors.fill: parent
        z: -1
        hoverEnabled: true
        onContainsMouseChanged: containsMouse ? hide.stop() : hide.restart()
    }
}
