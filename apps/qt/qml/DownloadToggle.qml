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
    disabled: sending || busy
    tip: Api.t(checked ? "remove_download" : "download_offline") + " · " + (keys.length - missing.length) + "/" + keys.length
    icon: checked ? "check" : "download"
    onClicked: {
        sending = true
        let pending = checked ? keys.length : 1
        const finish = error => {
            if (error)
                Store.raise(error.message, "NOTICE_LEVEL_ERROR")
            if (--pending === 0) {
                Store.refreshDownloads()
                if (button)
                    button.sending = false
            }
        }
        if (checked) {
            for (const key of keys)
                Api.call("RemoveDownload", { key }, () => finish(), finish)
        } else {
            Api.call("StartDownloads", { keys: missing }, () => finish(), finish)
        }
    }
}
