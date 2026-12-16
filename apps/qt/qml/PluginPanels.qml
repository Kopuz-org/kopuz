import QtQuick
import QtQuick.Layouts

ColumnLayout {
    id: panels
    property string place
    property var target: ({})
    property var rendered: []
    property string selected: ""
    property bool loading: false
    property int serial: 0

    Layout.fillWidth: true
    Layout.leftMargin: Theme.spacing.extraLarge
    Layout.rightMargin: Theme.spacing.extraLarge
    spacing: 16
    visible: rendered.length > 0

    readonly property string stamp: JSON.stringify([target, place, selected, Plugins.panels])
    onStampChanged: render()
    Component.onCompleted: render()

    function render() {
        const asked = ++serial
        const list = Plugins.panelsFor(place).filter(panel => !selected || selected === JSON.stringify([panel.plugin, panel.id]))
        rendered = []
        loading = false
        if (list.length === 0 || Object.keys(target).length === 0) {
            rendered = []
            return
        }
        loading = true
        const out = []
        let left = list.length
        function settled() {
            if (--left || !panels || asked !== panels.serial)
                return
            panels.rendered = out.filter(item => item && item.blocks.length > 0)
            panels.loading = false
        }
        list.forEach((panel, at) => {
            Api.call("RenderPluginPanel", Object.assign({ plugin: panel.plugin, id: panel.id }, target), reply => {
                const blocks = reply.blocks || []
                const keys = [].concat(...blocks.filter(block => block.tracks).map(block => block.tracks.keys || []))
                const finish = byKey => {
                    out[at] = { panel: panel, blocks: blocks.map(block => block.tracks ? { tracks: (block.tracks.keys || []).map(key => byKey[key]).filter(track => !!track) } : block) }
                    settled()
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
            }, settled)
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
                    Icon { name: "extension"; size: 18; color: Theme.primaryIndicator }
                    AppText {
                        text: card.modelData.panel.title
                        color: Theme.primaryText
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
                            AppText {
                                text: block.modelData.heading
                                color: Theme.m3onSurface
                                font.pixelSize: Theme.font.title
                                font.weight: Font.Bold
                                wrapMode: Text.Wrap
                            }
                        }
                        Component {
                            id: paragraph
                            AppText {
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
                                    onClicked: Plugins.runPanel(card.modelData.panel.plugin, block.modelData.action.action, {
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
