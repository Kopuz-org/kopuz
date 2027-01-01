pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: root
    property var track: null
    property color color: Theme.m3onSurfaceVariant
    property color hoverColor: Theme.m3onSurface
    property real fontSize: Theme.font.normal
    property int fontWeight: Font.Normal
    property int horizontalAlignment: Text.AlignLeft
    property bool disabled: false
    property bool closeNowPlaying: false
    property bool allowContextMenu: false
    property bool allowFallbackSearch: false
    signal activated(var credit)
    signal menuRequested(Item item, real x, real y)

    readonly property var entries: {
        const credits = (track?.credits || []).filter(item => item && item.name)
        if (credits.length > 0)
            return credits
        return track?.artist ? [{ name: track.artist, key: "" }] : []
    }
    readonly property string text: entries.length > 0 ? entries.map(item => item.name).join(", ") : (track?.artist || "")
    readonly property bool multiple: entries.length > 1
    readonly property bool singleClickable: !disabled && entries.length === 1 && (!!entries[0].key || allowFallbackSearch)

    function openEntry(entry) {
        if (closeNowPlaying)
            Nav.nowPlaying = false
        if (entry?.key)
            Nav.openArtist(entry.key, entry.name)
        else if (allowFallbackSearch && entry?.name)
            Nav.openArtistOf(track)
        activated(entry)
    }

    implicitWidth: multiple ? multi.implicitWidth : single.implicitWidth
    implicitHeight: multiple ? multi.implicitHeight : single.implicitHeight
    clip: true

    AppText {
        id: single
        visible: !root.multiple
        anchors.fill: parent
        text: root.text
        color: root.singleClickable && singleHit.containsMouse ? root.hoverColor : root.color
        font.pixelSize: root.fontSize
        font.weight: Theme.weighted(root.fontWeight, root.fontSize)
        font.underline: root.singleClickable && (singleHit.containsMouse || singleHit.activeFocus)
        horizontalAlignment: root.horizontalAlignment
        verticalAlignment: Text.AlignVCenter
        elide: Text.ElideRight
        StateLayer {
            id: singleHit
            focusable: false
            disabled: !root.singleClickable
            role: Accessible.Link
            acceptedButtons: root.allowContextMenu ? (Qt.LeftButton | Qt.RightButton) : Qt.LeftButton
            label: single.text
            onPressed: mouse => {
                if (mouse.modifiers & (Qt.ControlModifier | Qt.ShiftModifier))
                    mouse.accepted = false
            }
            onActivated: root.openEntry(root.entries[0])
            onMenuRequested: (x, y) => root.menuRequested(singleHit, x, y)
        }
    }

    Row {
        id: multi
        visible: root.multiple
        anchors.verticalCenter: parent.verticalCenter
        x: root.horizontalAlignment === Text.AlignRight ? Math.max(0, root.width - width) : 0
        spacing: 0
        Repeater {
            model: root.multiple ? root.entries : []
            delegate: Row {
                id: part
                required property var modelData
                required property int index
                readonly property bool clickable: !root.disabled && !!modelData.key
                spacing: 0
                AppText {
                    visible: part.index > 0
                    anchors.verticalCenter: parent.verticalCenter
                    text: ", "
                    color: root.color
                    font.pixelSize: root.fontSize
                    font.weight: Theme.weighted(root.fontWeight, root.fontSize)
                }
                AppText {
                    id: piece
                    anchors.verticalCenter: parent.verticalCenter
                    text: part.modelData.name
                    color: part.clickable && hit.containsMouse ? root.hoverColor : root.color
                    font.pixelSize: root.fontSize
                    font.weight: Theme.weighted(root.fontWeight, root.fontSize)
                    font.underline: part.clickable && (hit.containsMouse || hit.activeFocus)
                    StateLayer {
                        id: hit
                        objectName: "artistLink." + part.index
                        focusable: false
                        disabled: !part.clickable
                        role: Accessible.Link
                        acceptedButtons: root.allowContextMenu ? (Qt.LeftButton | Qt.RightButton) : Qt.LeftButton
                        label: piece.text
                        onPressed: mouse => {
                            if (mouse.modifiers & (Qt.ControlModifier | Qt.ShiftModifier))
                                mouse.accepted = false
                        }
                        onActivated: root.openEntry(part.modelData)
                        onMenuRequested: (x, y) => root.menuRequested(hit, x, y)
                    }
                }
            }
        }
    }
}
