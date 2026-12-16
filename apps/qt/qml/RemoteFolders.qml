pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Layouts

SettingsCard {
    id: folders
    required property var source
    readonly property string sourceId: source?.id || ""
    readonly property var chosen: Store.folderPaths(source)
    property string path: ""
    property var directories: []
    property string failure: ""
    property int serial: 0
    property bool reading: false
    property bool saving: false
    title: Api.t("remote_music_folders")
    visible: !!source?.active && !!source?.authenticated && !!source?.capabilities?.browseFolders
    onVisibleChanged: if (!visible) cancel()
    onSourceIdChanged: cancel()

    function cancel() {
        ++serial
        reading = saving = false
        directories = []
        path = failure = ""
    }
    function browse(target) {
        const mine = ++serial
        path = target
        reading = true
        failure = ""
        directories = []
        Api.call("BrowseSource", {id:sourceId, path}, reply => {
            if (!folders || mine !== folders.serial) return
            folders.directories = reply.entries || []
            folders.reading = false
        }, error => {
            if (!folders || mine !== folders.serial) return
            folders.failure = Api.t("folder_browse_failed", {error:error.message})
            folders.reading = false
        })
    }
    function up() {
        const parts = path.split("/").filter(Boolean)
        parts.pop()
        browse("/" + parts.join("/"))
    }
    function update(folder, adding) {
        if (saving || !visible) return
        const mine = ++serial
        saving = true
        Store.changeFolder(sourceId, folder, adding, ok => {
            if (!folders || mine !== folders.serial) return
            folders.saving = false
            if (ok && adding) folders.cancel()
        })
    }

    Repeater {
        model: folders.chosen
        delegate: SettingRow {
            id: row
            required property string modelData
            title: modelData
            IconButton {
                icon: "remove"
                tip: Api.t("remove")
                disabled: folders.saving
                onClicked: folders.update(row.modelData, false)
            }
        }
    }
    SettingRow {
        visible: !folders.path
        title: folders.chosen.length ? "" : Api.t("no_music_folders")
        TextButton {
            text: Api.t("add_folder")
            icon: "add"
            kind: "tonal"
            disabled: folders.saving
            onClicked: folders.browse("/")
        }
    }
    SettingRow {
        visible: !!folders.path
        title: folders.path
        subtitle: folders.failure || (folders.reading ? Api.t("loading_folders") : !folders.directories.length ? Api.t("no_subfolders") : "")
        TextButton {
            visible: folders.path !== "/"
            text: Api.t("parent_folder")
            icon: "arrow_up"
            kind: "text"
            disabled: folders.saving
            onClicked: folders.up()
        }
        TextButton {
            visible: !!folders.failure
            text: Api.t("update_retry")
            kind: "tonal"
            onClicked: folders.browse(folders.path)
        }
    }
    Repeater {
        model: folders.directories
        delegate: SettingRow {
            id: entry
            required property var modelData
            title: modelData.name
            IconButton {
                icon: "chevron_right"
                tip: entry.modelData.name
                disabled: folders.saving
                onClicked: folders.browse(entry.modelData.path)
            }
        }
    }
    RowLayout {
        Layout.fillWidth: true
        visible: !!folders.path
        spacing: Theme.spacing.normal
        Item { Layout.fillWidth: true }
        TextButton {
            text: Api.t("cancel")
            kind: "text"
            disabled: folders.saving
            onClicked: folders.cancel()
        }
        TextButton {
            text: Api.t("use_this_folder")
            disabled: folders.reading || folders.saving || !!folders.failure || folders.chosen.includes(folders.path)
            onClicked: folders.update(folders.path, true)
        }
    }
}
