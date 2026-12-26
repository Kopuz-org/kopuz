import QtQuick
import QtQuick.Layouts
import QtQuick.Controls.Basic as Controls

Dialog {
    id: dialog
    icon: "edit"
    title: Api.t("playlist_edit_details")

    property var playlist: null
    property string privacy: ""
    property bool sending: false
    property string error: ""

    function start(item) {
        item = Object.assign({}, item, Store.marks["details:" + item.id] || {})
        playlist = item
        name.text = item.name || ""
        description.text = item.description || ""
        privacy = item.privacy && item.privacy !== "PLAYLIST_PRIVACY_UNSPECIFIED" ? item.privacy : ""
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
        const about = description.text.trim()
        if (title === playlist.name && about === (playlist.description || "") && privacy === (playlist.privacy || "")) {
            close()
            return
        }
        // The sidebar does not know a playlist's description or privacy, so leave out what was not filled in.
        const edit = { id: playlist.id, name: title }
        if (about || playlist.description || playlist.privacy) edit.description = about
        if (privacy) edit.privacy = privacy
        sending = true
        const mine = playlist
        const source = Store.sourceId
        Api.call("RenamePlaylist", edit, () => {
            if (source === Store.sourceId)
                Store.mark("details:" + edit.id, Object.assign({}, Store.marks["details:" + edit.id], edit))
            Store.reload()
            if (dialog.playlist !== mine) return
            dialog.sending = false
            dialog.close()
        }, failure => {
            if (dialog.playlist !== mine) {
                Store.raise(failure.message, "NOTICE_LEVEL_ERROR")
                return
            }
            dialog.sending = false
            dialog.error = failure.message
        })
    }

    TextInputField { id: name; objectName: "playlistName"; Layout.fillWidth: true; placeholder: Api.t("source_name"); onAccepted: dialog.save() }
    Controls.TextArea {
        id: description
        objectName: "playlistDescription"
        Layout.fillWidth: true
        Layout.minimumHeight: Theme.font.normal * 5
        wrapMode: TextEdit.Wrap
        placeholderText: Api.t("playlist_description")
        Accessible.name: placeholderText
        font.pixelSize: Theme.font.normal
        font.family: Theme.interfaceFont
        color: Theme.m3onSurface
        placeholderTextColor: Theme.m3onSurfaceVariant
        selectionColor: Theme.alpha(Theme.primary, 0.4)
        selectedTextColor: Theme.m3onSurface
        padding: Theme.spacing.normal
        background: Rectangle {
            radius: Theme.material ? Theme.corner(12) : Theme.rounding.small
            color: Theme.material ? Theme.surfaceContainer : Theme.surfaceContainerHighest
            border.width: description.activeFocus ? 2 : 1
            border.color: description.activeFocus ? Theme.primaryIndicator : Theme.material ? Theme.outlineVariant : Theme.outline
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

    Rectangle {
        Layout.fillWidth: true
        visible: dialog.error.length > 0
        implicitHeight: errText.implicitHeight + (Theme.material ? Theme.spacing.normal * 2 : 0)
        radius: Theme.material ? Theme.corner(16) : 0
        color: Theme.material ? Theme.errorContainer : "transparent"
        AppText {
            id: errText
            anchors.left: parent.left
            anchors.right: parent.right
            anchors.verticalCenter: parent.verticalCenter
            anchors.leftMargin: Theme.material ? Theme.spacing.normal : 0
            anchors.rightMargin: Theme.material ? Theme.spacing.normal : 0
            text: dialog.error
            color: Theme.material ? Theme.m3onErrorContainer : Theme.error
            wrapMode: Text.Wrap
        }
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
