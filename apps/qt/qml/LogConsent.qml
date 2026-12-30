import QtQuick
import QtQuick.Controls.Basic as Basic
import QtQuick.Layouts

Dialog {
    id: consent
    objectName: "logConsent"
    property bool ready: false
    readonly property bool undecided: Store.configView.config !== undefined && !Store.pendingConfigEdits
        && (Store.config.logCollectionEnabled ?? null) === null && !Store.lockFor("logCollectionEnabled")
    readonly property bool due: ready && undecided && Nav.openPopups === 0
    onDueChanged: Qt.callLater(ask)
    onUndecidedChanged: if (!undecided) close()
    Component.onCompleted: ask()
    function ask() { if (due) open() }
    closePolicy: Basic.Popup.NoAutoClose
    title: Api.t("log_collection_prompt_title")

    AppText {
        Layout.fillWidth: true
        text: Api.t("log_collection_prompt_body")
        color: Theme.m3onSurfaceVariant
        font.pixelSize: Theme.font.larger
        wrapMode: Text.Wrap
    }
    actions: [
        TextButton {
            objectName: "logConsentDecline"
            kind: "text"
            text: Api.t("log_collection_keep_disabled")
            onClicked: Store.setConfig("logCollectionEnabled", false)
        },
        TextButton {
            objectName: "logConsentAccept"
            text: Api.t("log_collection_enable")
            onClicked: Store.setConfig("logCollectionEnabled", true)
        }
    ]
}
