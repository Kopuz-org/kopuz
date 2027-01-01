import QtQuick
import QtQuick.Controls.Basic as Controls

Dialog {
    id: dialog
    closePolicy: form.busy ? Controls.Popup.NoAutoClose : Controls.Popup.CloseOnEscape | Controls.Popup.CloseOnPressOutside
    signal added(string id)
    width: Math.min(680, (parent ? parent.width / Desktop.uiScale : 700) - 48)
    title: form.service ? Api.t("qt_add", { name: Api.text(form.service.name) }) : Api.t("mac_add_a_source")
    function startOffer(offer) {
        if (visible) {
            Store.raise(Api.t("link_unknown"), "NOTICE_LEVEL_ERROR")
            return
        }
        form.offered = offer
        open()
    }
    onOpened: form.begin()
    onClosed: form.clear()
    SourceForm {
        id: form
        objectName: "addSourceForm"
        onAdded: id => {
            dialog.added(id)
            dialog.close()
        }
    }

    actions: [
        TextButton {
            visible: !!form.service
            kind: Theme.material ? "tonal" : "text"
            icon: Theme.material ? "back" : ""
            text: Api.t("go_back")
            disabled: form.busy
            onClicked: { form.offered = null; form.reset() }
        },
        Loading { visible: form.probing; size: Theme.spacing.large },
        TextButton { objectName: "addSourceCancel"; kind: "text"; text: Api.t("cancel"); disabled: form.busy; onClicked: dialog.close() },
        TextButton {
            visible: !!form.service
            text: form.signIn === "SIGN_IN_KIND_BROWSER" ? Api.t("mac_add_and_sign_in") : Api.t("add")
            disabled: !form.canSubmit
            onClicked: form.submit()
        }
    ]
}
