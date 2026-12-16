import QtQuick
import QtQuick.Layouts

Dialog {
    id: dialog
    icon: "edit"
    title: Api.t("playlist_edit_details")

    property var playlist: null
    property string privacy: "PLAYLIST_PRIVACY_PRIVATE"
    property bool sending: false
    property string error: ""

    function start(item) {
        item = Object.assign({}, item, Store.marks["details:" + item.id] || {})
        playlist = item
        name.text = item.name || ""
        description.text = item.description || ""
        privacy = item.privacy && item.privacy !== "PLAYLIST_PRIVACY_UNSPECIFIED" ? item.privacy : "PLAYLIST_PRIVACY_PRIVATE"
        error = ""
        sending = false
        open()
    }

    function save() {
        const title = name.text.trim()
        if (!playlist || !title)
            return
        sending = true
        const edit = { id: playlist.id, name: title, description: description.text.trim(), privacy }
        const source = Store.sourceId
        Api.call("RenamePlaylist", edit, () => {
            if (source === Store.sourceId)
                Store.mark("details:" + edit.id, edit)
            dialog.sending = false
            Store.reload()
            dialog.close()
        }, failure => {
            dialog.sending = false
            dialog.error = failure.message
        })
    }

    TextInputField { id: name; Layout.fillWidth: true; placeholder: Api.t("source_name") }
    TextInputField { id: description; Layout.fillWidth: true; placeholder: Api.t("playlist_description") }

    Segmented {
        Layout.fillWidth: true
        Layout.topMargin: 4
        options: [
            { value: "PLAYLIST_PRIVACY_PRIVATE", label: Api.t("playlist_privacy_private") },
            { value: "PLAYLIST_PRIVACY_UNLISTED", label: Api.t("playlist_privacy_unlisted") },
            { value: "PLAYLIST_PRIVACY_PUBLIC", label: Api.t("playlist_privacy_public") }
        ]
        value: dialog.privacy
        onChosen: value => dialog.privacy = value
    }

    AppText {
        Layout.fillWidth: true
        visible: dialog.error.length > 0
        text: dialog.error
        color: Theme.error
        wrapMode: Text.Wrap
    }

    actions: [
        TextButton { kind: "text"; text: Api.t("cancel"); onClicked: dialog.close() },
        TextButton {
            text: Api.t("save")
            disabled: dialog.sending || !name.text.trim()
            onClicked: dialog.save()
        }
    ]
}
