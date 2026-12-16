import QtQuick
import QtQuick.Layouts
import QtQuick.Controls.Basic as Controls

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
        if (!playlist || sending) return
        if (!title) {
            error = Api.t("playlist_name_required")
            name.focusInput()
            return
        }
        if (title === playlist.name && description.text.trim() === (playlist.description || "") && privacy === playlist.privacy) {
            close()
            return
        }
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

    TextInputField { id: name; Layout.fillWidth: true; placeholder: Api.t("source_name"); onAccepted: dialog.save() }
    Controls.TextArea {
        id: description
        objectName: "playlistDescription"
        Layout.fillWidth: true
        Layout.minimumHeight: Theme.font.normal * 5
        wrapMode: TextEdit.Wrap
        placeholderText: Api.t("playlist_description")
        font.pixelSize: Theme.font.normal
        font.family: Theme.interfaceFont
        color: Theme.m3onSurface
        placeholderTextColor: Theme.m3onSurfaceVariant
        selectionColor: Theme.primary
        selectedTextColor: Theme.m3onPrimary
        padding: Theme.spacing.normal
        background: Rectangle {
            radius: Theme.rounding.small
            color: Theme.surfaceContainerHighest
            border.width: description.activeFocus ? 2 : 1
            border.color: description.activeFocus ? Theme.primaryIndicator : Theme.outline
        }
    }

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
            disabled: dialog.sending
            onClicked: dialog.save()
        }
    ]
}
