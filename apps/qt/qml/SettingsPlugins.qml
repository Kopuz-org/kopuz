import QtQuick
import QtQuick.Layouts

SettingsPane {
    id: pane
    property string setupTarget: ""
    signal configureRequested(var plugin)
    property var catalog: null
    property var busy: ({})
    property var pending: null

    property string failure: ""
    property bool loading: false
    property int serial: 0
    property bool themes: !setupTarget && SettingsIndex.themes
    Connections {
        target: SettingsIndex
        enabled: !pane.setupTarget
        function onThemesChanged() { pane.themes = SettingsIndex.themes }
    }
    readonly property bool working: Object.keys(busy).length > 0
    readonly property var tabs: [
        {value:false,label:Api.t("plugins")},
        {value:true,label:Api.t("marketplace_themes")}
    ]
    onThemesChanged: {
        contentY = 0
        if (!setupTarget) SettingsIndex.themes = themes
        if (themes && gallery) gallery.load()
    }

    Component.onCompleted: {
        load()
        if (themes && !gallery.loading) gallery.load()
    }
    function load() {
        const request = ++serial
        loading = true
        failure = ""
        Api.call("GetPlugins", {}, reply => {
            if (!pane || request !== pane.serial) return
            pane.catalog = reply
            pane.loading = false
        }, error => {
            if (!pane || request !== pane.serial) return
            pane.failure = error.message || Api.t("settings_read_failed")
            pane.loading = false
        })
    }

    function onDisk(plugin) { return plugin.installedVersion !== undefined || !!plugin.update }
    function removable(plugin) { return onDisk(plugin) && !plugin.system && plugin.origin === "PLUGIN_ORIGIN_COMMUNITY" }
    function badges(plugin) {
        const labels = [Api.t(plugin.origin === "PLUGIN_ORIGIN_OFFICIAL" ? "plugin_official" : "plugin_community")]
        if (plugin.system) labels.push(Api.t("plugin_system"))
        if (!plugin.sandboxed) labels.push(Api.t("plugin_native"))
        if (plugin.integration) labels.push(Api.t("plugin_integration"))
        return labels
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
        { key: "$playback:control", field: "controlsPlayback", label: Api.t("mac_controls_playback") },
        { key: "$library:read", field: "readsLibrary", label: Api.t("mac_reads_your_library") },
        { key: "$audio:read", field: "readsAudio", label: Api.t("mac_reads_audio") },
        { key: "$storage:own", field: "keepsStorage", label: Api.t("mac_keeps_its_own_data") },
        { key: "$folders:read", field: "readsFolders", label: Api.t("mac_reads_music_folders") }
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
        if (working) return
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
        if (working) return
        const id = request.id
        mark(id, true)
        Api.call("InstallPlugin", request, () => {
            Plugins.load()
            Plugins.catalogChanged()
            if (!pane) return
            pane.mark(id, false)
            pane.load()
        }, failure => {
            if (pane) pane.mark(id, false)
            Store.raise(failure.message, "NOTICE_LEVEL_ERROR")
        })
    }

    function confirmRemoval(plugin) {
        if (working || !removable(plugin)) return
        Nav.prompt({title:Api.t("plugin_remove"), text:Api.t("plugin_remove_body",{name:plugin.name}),
                    icon:"delete", destructive:true, confirm:Api.t("plugin_remove"),
                    done:() => { if (pane) pane.uninstall(plugin) }})
    }
    function uninstall(plugin) {
        if (working || !removable(plugin)) return
        mark(plugin.id, true)
        Api.call("UninstallPlugin", { id: plugin.id }, () => {
            Plugins.load()
            Plugins.catalogChanged()
            if (!pane) return
            pane.mark(plugin.id, false)
            pane.load()
        }, error => {
            if (pane) pane.mark(plugin.id, false)
            Store.raise(error.message, "NOTICE_LEVEL_ERROR")
        })
    }

    function accessLabels(permissions) {
        const hosts = permissions.filter(value => !grants.some(grant => grant.key === value))
        const labels = []
        if (hosts.length > 0)
            labels.push(Api.t("plugin_reaches", { hosts: hosts.map(host => host === "$server" ? Api.t("plugin_your_server") : host).join(", ") }))
        for (const grant of grants) {
            if (permissions.includes(grant.key))
                labels.push(grant.label)
        }
        return labels
    }

    function permissions(plugin) {
        const parts = (plugin.services || []).concat(accessLabels(consent(plugin, null)))
        if (!plugin.sandboxed) parts.push(Api.t("mac_not_sandboxed"))
        return parts.join("  ·  ")
    }

    Segmented {
        objectName: "marketSegments"
        visible: !pane.setupTarget && Theme.material
        Layout.fillWidth: true
        options: pane.tabs
        value: pane.themes
        onChosen: choice => pane.themes = choice
    }
    Row {
        visible: !pane.setupTarget && !Theme.material
        spacing: Theme.unit
        Repeater {
            model: pane.tabs
            delegate: Chip {
                required property var modelData
                text: modelData.label
                selected: pane.themes === modelData.value
                onClicked: pane.themes = modelData.value
            }
        }
    }
    CommunityThemes {
        id: gallery
        objectName: "communityThemes"
        visible: pane.themes
    }
    AppText {
        Layout.fillWidth: true
        visible: !pane.themes
        text: Api.t("plugins_description")
        color: Theme.m3onSurfaceVariant
        wrapMode: Text.Wrap
    }
    Loading {
        Layout.alignment: Qt.AlignHCenter
        visible: !pane.themes && pane.loading && !pane.catalog
    }
    AppText {
        Layout.fillWidth: true
        visible: !pane.themes && !!pane.catalog?.marketplaceError
        text: visible ? Api.t("plugins_marketplace_unreachable", {error:pane.catalog.marketplaceError}) : ""
        color: Theme.warning
        wrapMode: Text.Wrap
    }
    EmptyState {
        objectName: "pluginFailure"
        Layout.alignment: Qt.AlignHCenter
        visible: !pane.themes && !!pane.failure
        error: true
        title: Api.t("settings_read_failed")
        detail: pane.failure
        onAction: pane.load()
    }

    Repeater {
        model: {
            if (!pane.catalog || pane.themes) return []
            const plugins = (pane.catalog.plugins || []).filter(plugin =>
                pane.setupTarget !== "sources" || plugin.services?.length)
            const installed = { title: Api.t("plugins_installed"), plugins: plugins.filter(pane.onDisk) }
            const available = { marketplace: true, title: Api.t("plugins_marketplace"), plugins: plugins.filter(plugin => !pane.onDisk(plugin)) }
            return pane.setupTarget ? [available, installed] : [installed, available]
        }
        delegate: SettingsCard {
            id: group
            required property var modelData
            visible: modelData.plugins.length > 0 || !!modelData.marketplace
            title: modelData.title
            EmptyState {
                objectName: "pluginEmpty"
                Layout.alignment: Qt.AlignHCenter
                Layout.margins: Theme.spacing.larger
                visible: !group.modelData.plugins.length && !pane.loading
                title: Api.t("plugins_marketplace_empty")
                icon: "extension"
            }
            Repeater {
                model: group.modelData.plugins
                delegate: Item {
                    id: row
                    required property var modelData
                    readonly property var plugin: modelData
                    Layout.fillWidth: true
                    implicitHeight: body.implicitHeight + 24

                    GridLayout {
                        id: body
                        columns: width < Theme.font.normal * 36 ? 1 : 3
                        columnSpacing: Theme.spacing.larger
                        rowSpacing: Theme.spacing.small
                        anchors.left: parent.left
                        anchors.right: parent.right
                        anchors.verticalCenter: parent.verticalCenter
                        anchors.leftMargin: Theme.spacing.large
                        anchors.rightMargin: Theme.spacing.large

                        Rectangle {
                            visible: body.columns > 1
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
                                    Layout.fillWidth: true
                                    Layout.minimumWidth: 0
                                    wrapMode: Text.Wrap
                                    text: row.plugin.name
                                    color: Theme.m3onSurface
                                    font.pixelSize: Theme.font.larger
                                    font.weight: Font.DemiBold
                                }
                                AppText {
                                    text: row.plugin.installedVersion || row.plugin.availableVersion || ""
                                    color: Theme.m3onSurfaceVariant
                                    font.pixelSize: Theme.font.smaller
                                }
                            }
                            Flow {
                                Layout.fillWidth: true
                                spacing: Theme.unit
                                Repeater {
                                    model: pane.badges(row.plugin)
                                    delegate: AppText {
                                        required property string modelData
                                        text: modelData
                                        leftPadding: Theme.spacing.small
                                        rightPadding: leftPadding
                                        topPadding: Theme.unit / 2
                                        bottomPadding: topPadding
                                        color: Theme.m3onSurface
                                        font.pixelSize: Theme.font.smaller
                                        Rectangle {
                                            z: -1
                                            anchors.fill: parent
                                            radius: Theme.rounding.small
                                            color: Theme.surfaceContainerHigh
                                        }
                                    }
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
                                color: Theme.m3onSurfaceVariant
                                font.pixelSize: Theme.font.smaller
                                wrapMode: Text.Wrap
                            }
                            RowLayout {
                                spacing: 12
                                AppText {
                                    visible: !!row.plugin.author
                                    text: Api.t("plugin_by", {author:row.plugin.author || ""})
                                    Layout.fillWidth: true
                                    wrapMode: Text.Wrap
                                    color: Theme.m3onSurfaceVariant
                                    font.pixelSize: Theme.font.smaller
                                }
                                AppText {
                                    visible: !!row.plugin.homepage
                                    text: Api.t("mac_website")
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
                        GridLayout {
                            columns: body.columns === 1 ? 3 : 1
                            Layout.alignment: Qt.AlignTop | Qt.AlignRight
                            columnSpacing: Theme.unit
                            rowSpacing: Theme.unit
                            Loading {
                                visible: !!pane.busy[row.plugin.id]
                                size: Theme.spacing.extraLarge
                            }
                            TextButton {
                                visible: !pane.busy[row.plugin.id] && (!!row.plugin.update ||
                                         (!pane.onDisk(row.plugin) && row.plugin.origin !== "PLUGIN_ORIGIN_OFFICIAL"))
                                objectName: (row.plugin.update ? "updatePlugin." : "installPlugin.") + row.plugin.id
                                text: Api.t(row.plugin.update ? "plugin_update" : "plugin_install")
                                disabled: pane.working
                                onClicked: pane.install(row.plugin)
                            }
                            TextButton {
                                visible: row.plugin.installedVersion !== undefined &&
                                         (pane.setupTarget === "sources" || !!row.plugin.integration)
                                objectName: "setupPlugin." + row.plugin.id
                                kind: "tonal"
                                text: Api.t("plugin_set_up")
                                disabled: pane.working
                                onClicked: {
                                    if (pane.setupTarget) pane.configureRequested(row.plugin)
                                    else Nav.settings = "integrations"
                                }
                            }
                            TextButton {
                                visible: !pane.busy[row.plugin.id] && pane.removable(row.plugin)
                                kind: "text"
                                objectName: "removePlugin." + row.plugin.id
                                text: Api.t("plugin_remove")
                                disabled: pane.working
                                onClicked: pane.confirmRemoval(row.plugin)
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
            ? Api.t("qt_additional", { name: pane.pending.name })
            : Api.t("mac_allow_these_permissions_for_arg1_question", { v1: pane.pending.name })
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
                text: Api.t("mac_allow")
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
