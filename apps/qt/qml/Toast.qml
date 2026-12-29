pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Layouts

Column {
    id: stack
    LayoutMirroring.enabled: Api.rtl
    LayoutMirroring.childrenInherit: true
    width: Math.min(Theme.minimumPageWidth, parent.width / scale - Theme.spacing.large * 2)
    spacing: Theme.spacing.small
    property var records: []

    function dismiss(record) {
        records = records.filter(item => item !== record)
    }
    function present(record) {
        const keep = records.filter(item => item.text !== record.text && !(record.kind === "track" && item.kind === "track"))
        records = [Object.assign({ at: Date.now() }, record)].concat(keep)
    }
    Connections {
        target: Store
        function onToastRequested(record) { stack.present(record) }
        function onRetracted(kind) { stack.records = stack.records.filter(item => item.kind !== kind) }
    }
    Repeater {
        model: Math.min(3, stack.records.length)
        delegate: Rectangle {
            id: toast
            required property int index
            readonly property var record: stack.records[index] || null
            readonly property bool error: record?.level === "NOTICE_LEVEL_ERROR"
            readonly property color ink: error && !Theme.material ? Theme.m3onErrorContainer : Theme.inverseOnSurface
            readonly property string glyph: error || record?.level === "NOTICE_LEVEL_WARNING" ? "error"
                : record?.kind === "track" ? "note" : "info"
            width: Math.min(stack.width, body.implicitWidth + Theme.spacing.larger * 2)
            height: Math.max(Theme.material ? 48 : 0, body.implicitHeight + Theme.spacing.small * 2)
            x: (stack.width - width) / 2
            radius: Theme.material ? Theme.corner(4) : Theme.rounding.normal
            color: error && !Theme.material ? Theme.errorContainer : Theme.inverseSurface
            Accessible.role: Accessible.AlertMessage
            Accessible.name: record?.text || ""
            transform: Translate { id: slide; y: 0 }
            onRecordChanged: {
                fade.stop()
                enterAnim.stop()
                opacity = 1
                slide.y = 0
                if (record && Theme.material && Theme.spatial)
                    enterAnim.restart()
                expire.stop()
                if (!record || record.level === "NOTICE_LEVEL_ERROR" || record.kind === "spotify_pairing")
                    return
                expire.interval = Math.max(1, (record.action?.timeout || 4200) - (Date.now() - record.at))
                expire.restart()
            }
            ParallelAnimation {
                id: enterAnim
                NumberAnimation {
                    target: slide
                    property: "y"
                    from: 16
                    to: 0
                    duration: Theme.anim.fastSpatial
                    easing.type: Easing.BezierSpline
                    easing.bezierCurve: Theme.curve.fastSpatial
                }
                NumberAnimation {
                    target: toast
                    property: "opacity"
                    from: 0
                    to: 1
                    duration: Theme.anim.fastEffects
                    easing.type: Easing.BezierSpline
                    easing.bezierCurve: Theme.curve.fastEffects
                }
            }
            Timer {
                id: expire
                onTriggered: fade.start()
            }
            NumberAnimation {
                id: fade
                target: toast
                property: "opacity"
                to: 0
                duration: Theme.anim.fastEffects
                easing.type: Easing.BezierSpline
                easing.bezierCurve: Theme.curve.fastEffects
                onFinished: stack.dismiss(toast.record)
            }
            RowLayout {
                id: body
                anchors.centerIn: parent
                width: parent.width - Theme.spacing.larger * 2
                spacing: Theme.spacing.smaller
                Icon {
                    name: toast.glyph
                    size: Theme.material ? 24 : Theme.font.large
                    color: toast.ink
                }
                AppText {
                    Layout.fillWidth: true
                    text: toast.record?.text || ""
                    color: toast.ink
                    font.pixelSize: Theme.font.normal
                    wrapMode: Text.Wrap
                    maximumLineCount: 3
                    elide: Text.ElideRight
                }
                TextButton {
                    visible: !!toast.record?.action
                    kind: "text"
                    textColor: toast.error && !Theme.material ? toast.ink : Theme.inversePrimary
                    text: toast.record?.action?.label || ""
                    onClicked: {
                        const run = toast.record.action.run
                        stack.dismiss(toast.record)
                        run()
                    }
                }
                IconButton {
                    icon: "close"
                    size: Theme.toolbarButton
                    tip: Api.t("close")
                    iconColor: toast.ink
                    onClicked: stack.dismiss(toast.record)
                }
            }
        }
    }
}
