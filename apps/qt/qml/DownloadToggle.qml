import QtQuick

IconButton {
    id: button
    property var tracks: []
    property var trackKeys: tracks.map(track => track.key)
    readonly property var keys: [...new Set(trackKeys)]
    readonly property var missing: keys.filter(key => !Store.downloads.has(key))
    readonly property bool busy: missing.some(key => Store.downloading.has(key))
    property bool sending: false
    visible: !!Store.capabilities.downloads && keys.length > 0
    toggle: true
    checked: missing.length === 0
    disabled: sending || busy || DownloadBatch.starting
    tip: Api.t(checked ? "remove_download" : "download_offline") + " · " + (keys.length - missing.length) + "/" + keys.length
    icon: sending || busy ? "" : checked ? "delete" : "download"
    Loading {
        anchors.centerIn: parent
        visible: button.sending || button.busy
        size: button.iconSize
    }
    onClicked: {
        sending = true
        if (!checked) {
            DownloadBatch.start(missing, () => { if (button) button.sending = false })
            return
        }
        DownloadBatch.remove(keys, () => { if (button) button.sending = false })
    }
}
