pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Layouts
import Kopuz

Rectangle {
    id: state
    LayoutMirroring.enabled: Api.rtl
    LayoutMirroring.childrenInherit: true
    property bool waitingForSetup: false
    property bool onlineBefore: false
    property bool stalled: false
    readonly property bool fatal: Daemon.phase === "fatal"
    readonly property bool starting: Daemon.phase === "starting"
    readonly property bool mismatch: Daemon.phase === "daemon_older" || Daemon.phase === "daemon_newer"
    readonly property bool showActions: !waitingForSetup && (fatal || (!starting && (onlineBefore || stalled)))
    readonly property string line: {
        if (fatal) return Api.t("daemon_unreachable")
        if (mismatch) return Api.t(Daemon.phase)
        if (starting) return Api.t("starting")
        return Daemon.attempt > 1 ? Api.t("reconnecting_attempt", { attempt: Daemon.attempt }) : Api.t("connecting")
    }

    color: onlineBefore && !waitingForSetup ? Theme.alpha(Theme.scrim, 0.48) : Theme.surface
    opacity: Store.connected && !waitingForSetup ? 0 : 1
    visible: opacity > 0
    enabled: !Store.connected || waitingForSetup
    Behavior on opacity { NumberAnimation { duration: Theme.anim.normal } }
    Component.onCompleted: onlineBefore = Store.connected
    Connections {
        target: Store
        function onConnectedChanged() {
            if (Store.connected) {
                state.onlineBefore = true
                state.stalled = false
            } else if (Nav.mini) {
                Nav.mini = false
            }
        }
    }
    Timer {
        interval: 3000
        running: !Store.connected && !state.onlineBefore && !state.fatal
        onTriggered: state.stalled = true
    }
    MouseArea { anchors.fill: parent; hoverEnabled: true }
    ColumnLayout {
        anchors.centerIn: parent
        width: Math.min(Theme.minimumPageWidth, parent.width - Theme.spacing.large * 2)
        visible: !state.onlineBefore || state.waitingForSetup
        spacing: Theme.spacing.larger
        Loading {
            Layout.alignment: Qt.AlignHCenter
            size: Theme.toolbarButton * 2
            visible: !state.showActions
        }
        AppText {
            Layout.fillWidth: true
            horizontalAlignment: Text.AlignHCenter
            text: state.showActions && !state.fatal ? Api.t("daemon_down_title") : state.line
            color: Theme.m3onSurface
            font.pixelSize: Theme.font.larger
            font.weight: Theme.weighted(Font.DemiBold, Theme.font.larger)
            wrapMode: Text.Wrap
        }
        AppText {
            Layout.fillWidth: true
            horizontalAlignment: Text.AlignHCenter
            text: [state.fatal ? "" : state.line, Daemon.status].filter(Boolean).join("\n")
            color: Theme.m3onSurfaceVariant
            visible: state.showActions && !!text
            Accessible.role: Accessible.AlertMessage
            wrapMode: Text.Wrap
        }
        RowLayout {
            Layout.alignment: Qt.AlignHCenter
            spacing: Theme.spacing.normal
            opacity: state.showActions ? 1 : 0
            enabled: state.showActions
            Behavior on opacity { NumberAnimation { duration: Theme.anim.normal } }
            TextButton { text: Api.t("quit"); kind: state.fatal ? "filled" : "text"; onClicked: Qt.quit() }
            TextButton {
                objectName: "startupRetry"
                visible: !state.fatal
                text: Api.t("retry_now")
                onClicked: Daemon.retry()
            }
        }
    }
    Rectangle {
        anchors.top: parent.top
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.margins: Theme.spacing.larger
        visible: state.onlineBefore && !state.waitingForSetup
        color: Theme.secondaryContainer
        radius: Theme.rounding.normal
        height: strip.implicitHeight + Theme.spacing.normal * 2
        RowLayout {
            id: strip
            anchors.centerIn: parent
            width: parent.width - Theme.spacing.larger * 2
            spacing: Theme.spacing.normal
            Icon { name: "error"; size: Theme.font.large; color: Theme.m3onSecondaryContainer }
            AppText {
                Layout.fillWidth: true
                text: [state.line, Daemon.status].filter(Boolean).join(" · ")
                color: Theme.m3onSecondaryContainer
                wrapMode: Text.Wrap
                maximumLineCount: 3
                elide: Text.ElideRight
                Accessible.role: Accessible.AlertMessage
            }
            TextButton {
                objectName: "reconnectRetry"
                visible: !state.starting && !state.fatal
                text: Api.t("retry_now")
                kind: "text"
                textColor: Theme.m3onSecondaryContainer
                onClicked: Daemon.retry()
            }
            TextButton {
                visible: state.fatal
                text: Api.t("quit")
                kind: "text"
                textColor: Theme.m3onSecondaryContainer
                onClicked: Qt.quit()
            }
        }
    }
}
