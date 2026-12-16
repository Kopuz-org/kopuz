import QtQuick
import QtQuick.Layouts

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

    // InstallPlugin.network carries both hosts and the grants from PluginInfo::consent().
    readonly property var grants: [
        { key: "$playback:control", field: "controlsPlayback", label: qsTr("Controls playback") },
        { key: "$library:read", field: "readsLibrary", label: qsTr("Reads your library") },
        { key: "$audio:read", field: "readsAudio", label: qsTr("Reads audio") },
        { key: "$storage:own", field: "keepsStorage", label: qsTr("Keeps its own data") },
        { key: "$folders:read", field: "readsFolders", label: qsTr("Reads music folders") }
    ]

    function consent(plugin, update) {
        const network = ((update || plugin).network || []).slice()
        const added = update ? update.addedHosts || [] : []
        for (const grant of grants) {
            if (plugin[grant.field] || added.includes(grant.key))
                network.push(grant.key)
        }
        return network
    }

    function install(plugin) {
        const network = consent(plugin, plugin.update)
        const added = plugin.update ? plugin.update.addedHosts || [] : network
        const request = { id: plugin.id, network: network }
        if (added.length > 0) {
            pending = { request: request, name: plugin.name, update: !!plugin.update, added: added }
            allow.open()
        } else {
            submit(request)
        }
    }

    function submit(request) {
        const id = request.id
        mark(id, true)
        Api.call("InstallPlugin", request, () => {
            pane.mark(id, false)
            pane.load()
            Plugins.load()
        }, failure => {
            pane.mark(id, false)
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

    function accessLabels(permissions) {
        const hosts = permissions.filter(value => !grants.some(grant => grant.key === value))
        const labels = []
        if (hosts.length > 0)
            labels.push(qsTr("Connects to %1").arg(hosts.map(host => host === "$server" ? Api.t("plugin_your_server") : host).join(", ")))
        for (const grant of grants) {
            if (permissions.includes(grant.key))
                labels.push(grant.label)
        }
        return labels
    }

    function permissions(plugin) {
        const parts = (plugin.services || []).concat(accessLabels(consent(plugin, null)))
        if (!plugin.sandboxed) parts.push(qsTr("Not sandboxed"))
        return parts.join("  ·  ")
    }

    Loading {
        Layout.alignment: Qt.AlignHCenter
        visible: !pane.catalog
    }

    AppText {
        Layout.fillWidth: true
        visible: !!pane.catalog && !!pane.catalog.marketplaceError
        text: pane.catalog ? pane.catalog.marketplaceError || "" : ""
        color: Theme.m3onSurfaceVariant
        wrapMode: Text.Wrap
    }

    Repeater {
        model: pane.catalog ? [
            { title: Api.t("plugins_installed"), plugins: (pane.catalog.plugins || []).filter(plugin => plugin.installedVersion !== undefined) },
            { title: qsTr("Available"), plugins: (pane.catalog.plugins || []).filter(plugin => plugin.installedVersion === undefined) }
        ] : []
        delegate: SettingsCard {
            id: group
            required property var modelData
            visible: modelData.plugins.length > 0 || modelData.title === Api.t("plugins_installed")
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
                                AppText {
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
                                AppText {
                                    text: row.plugin.installedVersion || row.plugin.availableVersion || ""
                                    color: Theme.m3onSurfaceVariant
                                    font.pixelSize: Theme.font.smaller
                                }
                            }
                            AppText {
                                Layout.fillWidth: true
                                visible: !!row.plugin.description
                                text: row.plugin.description || ""
                                color: Theme.m3onSurfaceVariant
                                font.pixelSize: Theme.font.normal
                                wrapMode: Text.Wrap
                            }
                            AppText {
                                Layout.fillWidth: true
                                visible: text.length > 0
                                text: pane.permissions(row.plugin)
                                color: Theme.outline
                                font.pixelSize: Theme.font.smaller
                                wrapMode: Text.Wrap
                            }
                            RowLayout {
                                spacing: 12
                                AppText {
                                    visible: !!row.plugin.author
                                    text: row.plugin.author || ""
                                    color: Theme.m3onSurfaceVariant
                                    font.pixelSize: Theme.font.smaller
                                }
                                AppText {
                                    visible: !!row.plugin.homepage
                                    text: qsTr("Website")
                                    color: Theme.primaryText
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
                                objectName: "updatePlugin." + row.plugin.id
                                text: Api.t("plugin_update")
                                onClicked: pane.install(row.plugin)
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
                                objectName: "installPlugin." + row.plugin.id
                                text: Api.t("plugin_install")
                                onClicked: pane.install(row.plugin)
                            }
                        }
                    }
                }
            }
        }
    }

    Dialog {
        id: allow
        objectName: "pluginConsent"
        icon: "extension"
        title: !pane.pending ? "" : pane.pending.update
            ? qsTr("Allow additional access for %1?").arg(pane.pending.name)
            : qsTr("Allow access for %1?").arg(pane.pending.name)
        onClosed: pane.pending = null
        AppText {
            objectName: "pluginAccess"
            Layout.fillWidth: true
            text: pane.pending ? pane.accessLabels(pane.pending.added).join("\n") : ""
            textFormat: Text.PlainText
            color: Theme.m3onSurfaceVariant
            font.pixelSize: Theme.font.larger
            lineHeight: 1.4
            wrapMode: Text.Wrap
        }
        actions: [
            TextButton { kind: "text"; text: Api.t("cancel"); onClicked: allow.close() },
            TextButton {
                objectName: "allowPlugin"
                text: qsTr("Allow")
                disabled: !pane.pending || !allow.opened
                onClicked: {
                    if (!pane.pending)
                        return
                    const request = pane.pending.request
                    allow.close()
                    pane.submit(request)
                }
            }
        ]
    }
}
