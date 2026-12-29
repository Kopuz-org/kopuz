import QtQuick
import QtQuick.Layouts

ColumnLayout {
    id: page
    required property string folderId
    readonly property string barTitle: contents.folder ? contents.folder.name : ""
    readonly property alias scrollEdges: contents.scrollEdges
    spacing: Theme.spacing.normal
    RowLayout {
        Layout.fillWidth: true
        Layout.topMargin: Theme.spacing.large
        Layout.leftMargin: Theme.spacing.large
        Layout.rightMargin: Theme.spacing.large
        spacing: Theme.material ? 8 : 6
        IconButton {
            icon: "back"
            kind: Theme.material ? "tonal" : "standard"
            tip: Api.t("go_back")
            onClicked: Nav.back()
        }
        TextButton {
            kind: Theme.material ? "tonal" : "text"
            text: Api.t("playlists")
            onClicked: Nav.openLibrary("playlists")
        }
        AppText { text: "/"; color: Theme.m3onSurfaceVariant }
        AppText {
            Layout.fillWidth: true
            text: contents.folder ? contents.folder.name : ""
            color: Theme.m3onSurface
            font.pixelSize: Theme.material ? Theme.font.headline : Theme.font.title
            font.weight: Theme.weighted(Theme.material ? Font.ExtraBold : Font.DemiBold, Theme.material ? Theme.font.headline : Theme.font.title)
            elide: Text.ElideRight
        }
        IconButton {
            id: menu
            visible: !!contents.folder
            icon: "more"
            kind: Theme.material ? "tonal" : "standard"
            tip: Api.t("more_options")
            onClicked: Nav.menu(Nav.folderMenu(contents.folder), menu, 0, height)
        }
    }
    PlaylistGrid {
        id: contents
        Layout.fillHeight: true
        Layout.fillWidth: true
        folderId: page.folderId
        visible: !!folder && !Store.playlistsError
        done: true
        emptyTitle: Api.t("playlist_folder_empty")
        emptyIcon: "folder"
    }
    Item {
        Layout.fillHeight: true
        Layout.fillWidth: true
        visible: !contents.visible
        Loading { anchors.centerIn: parent; visible: !Store.playlistsLoaded && !Store.playlistsError }
        EmptyState {
            anchors.centerIn: parent
            visible: Store.playlistsLoaded || !!Store.playlistsError
            icon: "folder"
            error: !!Store.playlistsError
            title: Api.t(error ? "library_read_failed" : "playlist_folder_missing")
            detail: Store.playlistsError
            actionLabel: Api.t(error ? "retry" : "playlists")
            onAction: error ? Store.loadPlaylists() : Nav.openLibrary("playlists")
        }
    }
}
