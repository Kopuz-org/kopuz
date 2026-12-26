import QtQuick
import QtQuick.Layouts

Flow {
    id: grid
    required property var albums
    required property bool asRow
    readonly property int columns: asRow ? 1 : Math.max(1, Math.floor((width + spacing) / (UiPrefs.tileWidth + spacing)))
    Layout.fillWidth: true
    Layout.leftMargin: Theme.spacing.large
    Layout.rightMargin: Theme.spacing.large
    spacing: asRow ? (Theme.material ? 4 : Theme.spacing.smaller) : Theme.spacing.large

    Repeater {
        model: grid.visible ? grid.albums : []
        AlbumTile {
            width: Math.floor((grid.width + grid.spacing) / grid.columns) - grid.spacing
            asRow: grid.asRow
            subtitle: modelData.year ? String(modelData.year) : ""
            playing: Store.track?.albumId === modelData.id
        }
    }
}
