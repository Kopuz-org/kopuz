import QtQuick
import QtQuick.Layouts

/// The plugin catalog: what is installed, what the marketplace offers, and updates waiting.
SettingsPane {
    id: pane
    property var catalog: null
    property var busy: ({})
    property var pending: null

    Component.onCompleted: load()
    function load() {
        Api.call("GetPlugins", {}, reply => pane.catalog = reply,
            failure => pane.catalog = { plugins: [], marketplaceError: failure.message })
    }

    function mark(id, on) {
        const next = Object.assign({}, busy)
        if (on)
            next[id] = true
        else
            delete next[id]
        busy = next
    }

    function install(plugin, network, added) {
        if (added.length > 0 && !(pending && pending.confirmed)) {
            pending = { plugin: plugin, network: network, added: added }
            allow.open()
            return
        }
        pending = null
        mark(plugin.id, true)
        Api.call("InstallPlugin", { id: plugin.id, network: network }, () => {
            pane.mark(plugin.id, false)
            pane.load()
            Plugins.load()
        }, failure => {
            pane.mark(plugin.id, false)
            Store.raise(failure.message, "NOTICE_LEVEL_ERROR")
        })
    }

    function uninstall(plugin) {
        mark(plugin.id, true)
        Api.call("UninstallPlugin", { id: plugin.id }, () => {
            pane.mark(plugin.id, false)
            pane.load()
            Plugins.load()
        }, () => pane.mark(plugin.id, false))
    }

    function permissions(plugin) {
        const parts = []
        if ((plugin.services || []).length > 0)
            parts.push(plugin.services.join(", "))
        if ((plugin.network || []).length > 0)
            parts.push(qsTr("Connects to %1").arg(plugin.network.map(host => host === "$server" ? qsTr("your server") : host).join(", ")))
        if (plugin.readsLibrary) parts.push(qsTr("Reads your library"))
        if (plugin.readsFolders) parts.push(qsTr("Reads music folders"))
        if (plugin.readsAudio) parts.push(qsTr("Reads audio"))
        if (plugin.controlsPlayback) parts.push(qsTr("Controls playback"))
        if (plugin.keepsStorage) parts.push(qsTr("Keeps its own data"))
        if (!plugin.sandboxed) parts.push(qsTr("Not sandboxed"))
        return parts.join("  ·  ")
    }

    Loading {
        Layout.alignment: Qt.AlignHCenter
        visible: !pane.catalog
    }

    Text {
        Layout.fillWidth: true
        visible: !!pane.catalog && !!pane.catalog.marketplaceError
        text: pane.catalog ? pane.catalog.marketplaceError || "" : ""
        color: Theme.m3onSurfaceVariant
        wrapMode: Text.Wrap
    }

    Repeater {
        model: pane.catalog ? [
            { title: qsTr("Installed"), plugins: (pane.catalog.plugins || []).filter(plugin => plugin.installedVersion !== undefined) },
            { title: qsTr("Available"), plugins: (pane.catalog.plugins || []).filter(plugin => plugin.installedVersion === undefined) }
        ] : []
        delegate: SettingsCard {
            id: group
            required property var modelData
            visible: modelData.plugins.length > 0 || modelData.title === qsTr("Installed")
            title: modelData.title
            footer: modelData.plugins.length === 0 ? qsTr("No plugins installed") : ""
            Repeater {
                model: group.modelData.plugins
                delegate: Item {
                    id: row
                    required property var modelData
                    readonly property var plugin: modelData
                    Layout.fillWidth: true
                    implicitHeight: body.implicitHeight + 24

                    RowLayout {
                        id: body
                        anchors.left: parent.left
                        anchors.right: parent.right
                        anchors.verticalCenter: parent.verticalCenter
                        anchors.leftMargin: 20
                        anchors.rightMargin: 16
                        spacing: 16

                        Rectangle {
                            Layout.alignment: Qt.AlignTop
                            Layout.preferredWidth: 44
                            Layout.preferredHeight: 44
                            radius: 14
                            color: Theme.tertiaryContainer
                            Icon {
                                anchors.centerIn: parent
                                name: row.plugin.integration ? "link" : "extension"
                                size: 22
                                color: Theme.m3onTertiaryContainer
                            }
                        }
                        ColumnLayout {
                            Layout.fillWidth: true
                            spacing: 3
                            RowLayout {
                                spacing: 6
                                Text {
                                    text: row.plugin.name
                                    color: Theme.m3onSurface
                                    font.pixelSize: Theme.font.larger
                                    font.weight: Font.DemiBold
                                }
                                Icon {
                                    visible: row.plugin.origin === "PLUGIN_ORIGIN_OFFICIAL"
                                    name: "check"
                                    size: 16
                                    color: Theme.primary
                                }
                                Text {
                                    text: row.plugin.installedVersion || row.plugin.availableVersion || ""
                                    color: Theme.m3onSurfaceVariant
                                    font.pixelSize: Theme.font.smaller
                                }
                            }
                            Text {
                                Layout.fillWidth: true
                                visible: !!row.plugin.description
                                text: row.plugin.description
                                color: Theme.m3onSurfaceVariant
                                font.pixelSize: Theme.font.normal
                                wrapMode: Text.Wrap
                            }
                            Text {
                                Layout.fillWidth: true
                                visible: text.length > 0
                                text: pane.permissions(row.plugin)
                                color: Theme.outline
                                font.pixelSize: Theme.font.smaller
                                wrapMode: Text.Wrap
                            }
                            RowLayout {
                                spacing: 12
                                Text {
                                    visible: !!row.plugin.author
                                    text: row.plugin.author
                                    color: Theme.m3onSurfaceVariant
                                    font.pixelSize: Theme.font.smaller
                                }
                                Text {
                                    visible: !!row.plugin.homepage
                                    text: qsTr("Website")
                                    color: Theme.primary
                                    font.pixelSize: Theme.font.smaller
                                    font.underline: true
                                    MouseArea {
                                        anchors.fill: parent
                                        cursorShape: Qt.PointingHandCursor
                                        onClicked: Qt.openUrlExternally(row.plugin.homepage)
                                    }
                                }
                            }
                        }
                        ColumnLayout {
                            Layout.alignment: Qt.AlignTop
                            spacing: 6
                            Loading {
                                visible: !!pane.busy[row.plugin.id]
                                size: 28
                            }
                            TextButton {
                                visible: !pane.busy[row.plugin.id] && !!row.plugin.update
                                text: qsTr("Update")
                                onClicked: pane.install(row.plugin, row.plugin.update.network || [], row.plugin.update.addedHosts || [])
                            }
                            TextButton {
                                visible: !pane.busy[row.plugin.id] && row.plugin.installedVersion !== undefined && !row.plugin.system
                                kind: "outlined"
                                text: qsTr("Uninstall")
                                onClicked: pane.uninstall(row.plugin)
                            }
                            TextButton {
                                visible: !pane.busy[row.plugin.id] && row.plugin.installedVersion === undefined
                                kind: "tonal"
                                text: qsTr("Install")
                                onClicked: pane.install(row.plugin, row.plugin.network || [], row.plugin.network || [])
                            }
                        }
                    }
                }
            }
        }
    }

    Dialog {
        id: allow
        icon: "cloud"
        title: pane.pending ? qsTr("Allow %1 to connect to the internet?").arg(pane.pending.plugin.name) : ""
        Text {
            Layout.fillWidth: true
            text: pane.pending ? qsTr("It will reach %1.").arg(pane.pending.added.join(", ")) : ""
            color: Theme.m3onSurfaceVariant
            font.pixelSize: Theme.font.larger
            wrapMode: Text.Wrap
        }
        actions: [
            TextButton { kind: "text"; text: qsTr("Cancel"); onClicked: { pane.pending = null; allow.close() } },
            TextButton {
                text: qsTr("Allow")
                onClicked: {
                    const pending = pane.pending
                    allow.close()
                    pending.confirmed = true
                    pane.pending = pending
                    pane.install(pending.plugin, pending.network, pending.added)
                }
            }
        ]
    }
}
