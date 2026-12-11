import QtQuick
import QtQuick.Layouts

/// What plugins draw on a page: each panel's headings, text, songs and buttons, rendered for the
/// album, artist or song the page shows.
ColumnLayout {
    id: panels
    /// "PANEL_PLACE_ALBUM", "PANEL_PLACE_ARTIST" or "PANEL_PLACE_NOW_PLAYING".
    property string place
    /// `{ albumId }`, `{ artistKey }` or `{ trackKey }`.
    property var target: ({})
    property var rendered: []

    Layout.fillWidth: true
    Layout.leftMargin: Theme.spacing.extraLarge
    Layout.rightMargin: Theme.spacing.extraLarge
    spacing: 16
    visible: rendered.length > 0

    readonly property string stamp: JSON.stringify(target) + ":" + Plugins.panels.length
    onStampChanged: render()
    Component.onCompleted: render()

    function render() {
        const list = Plugins.panelsFor(place)
        const asked = stamp
        if (list.length === 0 || Object.keys(target).length === 0) {
            rendered = []
            return
        }
        const out = []
        let left = list.length
        list.forEach((panel, at) => {
            Api.call("RenderPluginPanel", Object.assign({ plugin: panel.plugin, id: panel.id }, target), reply => {
                const blocks = reply.blocks || []
                const keys = [].concat(...blocks.filter(block => block.tracks).map(block => block.tracks.keys || []))
                const finish = byKey => {
                    out[at] = { panel: panel, blocks: blocks.map(block => block.tracks ? { tracks: (block.tracks.keys || []).map(key => byKey[key]).filter(track => !!track) } : block) }
                    left -= 1
                    if (left === 0 && asked === panels.stamp)
                        panels.rendered = out.filter(item => item && item.blocks.length > 0)
                }
                if (keys.length === 0)
                    finish({})
                else
                    Api.call("GetTracksByKeys", { keys: keys }, found => {
                        const map = {}
                        for (const track of found.items || [])
                            map[track.key] = track
                        finish(map)
                    }, () => finish({}))
            }, () => {
                left -= 1
                if (left === 0 && asked === panels.stamp)
                    panels.rendered = out.filter(item => item && item.blocks.length > 0)
            })
        })
    }

    Repeater {
        model: panels.rendered
        delegate: Rectangle {
            id: card
            required property var modelData
            Layout.fillWidth: true
            implicitHeight: body.implicitHeight + 36
            radius: Theme.rounding.large
            color: Theme.surfaceContainerLow

            ColumnLayout {
                id: body
                anchors.left: parent.left
                anchors.right: parent.right
                anchors.top: parent.top
                anchors.margins: 18
                spacing: 10

                RowLayout {
                    spacing: 8
                    Icon { name: "extension"; size: 18; color: Theme.primary }
                    Text {
                        text: card.modelData.panel.title
                        color: Theme.primary
                        font.pixelSize: Theme.font.normal
                        font.weight: Font.DemiBold
                    }
                }

                Repeater {
                    model: card.modelData.blocks
                    delegate: Loader {
                        id: block
                        required property var modelData
                        Layout.fillWidth: true
                        sourceComponent: modelData.heading !== undefined ? heading
                            : modelData.text !== undefined ? paragraph
                            : modelData.tracks !== undefined ? songs
                            : modelData.action !== undefined ? button : null

                        Component {
                            id: heading
                            Text {
                                text: block.modelData.heading
                                color: Theme.m3onSurface
                                font.pixelSize: Theme.font.title
                                font.weight: Font.Bold
                                wrapMode: Text.Wrap
                            }
                        }
                        Component {
                            id: paragraph
                            Text {
                                text: block.modelData.text
                                color: Theme.m3onSurfaceVariant
                                font.pixelSize: Theme.font.larger
                                wrapMode: Text.Wrap
                                lineHeight: 1.2
                            }
                        }
                        Component {
                            id: songs
                            TrackColumn {
                                Layout.leftMargin: 0
                                Layout.rightMargin: 0
                                tracks: block.modelData.tracks
                            }
                        }
                        Component {
                            id: button
                            RowLayout {
                                TextButton {
                                    kind: "tonal"
                                    text: block.modelData.action.label
                                    onClicked: Plugins.run({ plugin: card.modelData.panel.plugin, id: block.modelData.action.action }, {
                                        tracks: panels.target.trackKey ? [panels.target.trackKey] : [],
                                        album: panels.target.albumId,
                                        artist: panels.target.artistKey
                                    })
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}
