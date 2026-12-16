import QtQuick
import Kopuz
import QtQuick.Layouts
import QtQuick.Controls.Basic as Controls

Item {
    id: page
    readonly property ScrollEdges scrollEdges: pages.itemAt(categories.indexOf(current))?.item?.scrollEdges ?? null
    readonly property bool available: !!Store.configView.config
    readonly property var locks: Store.configView.locks || []
    readonly property var lockNotices: {
        const notices = []
        if (locks.some(lock => lock.managedFile)) notices.push(Api.t("settings_managed_notice"))
        if (locks.some(lock => lock.dropIn)) notices.push(Api.t("settings_dropin_notice"))
        if (locks.some(lock => lock.envVar)) notices.push(Api.t("settings_env_notice"))
        return notices
    }
    Component.onDestruction: Store.flushConfig()
    property string category: Nav.settings
    onCategoryChanged: Nav.settings = category

    readonly property var categories: [
        { id: "general", icon: "settings", label: Api.t("settings_general"), page: "SettingsGeneral.qml" },
        { id: "interface", icon: "tune", label: Api.t("settings_interface"), page: "SettingsInterface.qml" },
        { id: "playback", icon: "play", label: Api.t("settings_group_playback"), page: "SettingsPlayback.qml" },
        { id: "sound", icon: "tune", label: qsTr("Sound"), page: "SettingsSound.qml" },
        { id: "lyrics", icon: "lyrics", label: Api.t("lyrics"), page: "SettingsLyrics.qml" },
        { id: "sources", icon: "library", label: Api.t("sources"), page: "SettingsSources.qml" },
        { id: "account", icon: "person", label: Api.t("source_account"), page: "SettingsAccount.qml" },
        { id: "integrations", icon: "link", label: qsTr("Integrations"), page: "SettingsIntegrations.qml" },
        { id: "plugins", icon: "extension", label: Api.t("plugins"), page: "SettingsPlugins.qml" },
        { id: "advanced", icon: "build", label: qsTr("Advanced"), page: "SettingsAdvanced.qml" }
    ].concat(Hyprland.available ? [{ id: "hyprland", icon: "graphic_eq", label: "Hyprland", page: "SettingsHyprland.qml" }] : [])

    readonly property bool compact: width < 820 || (!Theme.material && Store.config.settingsLayout === "SETTINGS_LAYOUT_TOP_BAR")
    readonly property var current: categories.find(item => item.id === category) || categories[0]
    readonly property string query: search.text.trim().toLowerCase()
    readonly property var entries: {
        const list = []
        for (let i = 0; i < categories.length; ++i) {
            const section = categories[i]
            if (!query || section.label.toLowerCase().includes(query))
                list.push({ section, label: section.label })
            if (query && section.id === "interface" && Commands.list.some(cmd => cmd.label.toLowerCase().includes(query)))
                list.push({ section, label: Api.t("keyboard_shortcuts"), shortcutQuery: query })
            const loader = pages.itemAt(i)
            if (query && loader && loader.item)
                list.push(...loader.item.matches(query, section))
        }
        return list
    }

    function choose(entry) {
        category = entry.section.id
        if (entry.card) entry.card.collapsed = false
        search.text = ""
        if (entry.shortcutQuery) {
            Nav.shortcutQuery = entry.shortcutQuery
            Nav.shortcutsRequested()
        } else if (entry.target)
            pages.itemAt(categories.indexOf(entry.section)).item.reveal(entry.target)
    }

    EmptyState {
        objectName: "settingsUnavailable"
        visible: !page.available
        anchors.centerIn: parent
        error: true
        title: Api.t("settings_unavailable")
        detail: Api.t("settings_unavailable_hint")
        onAction: Store.loadConfig()
    }

    GridLayout {
        visible: page.available
        anchors.fill: parent
        anchors.leftMargin: page.compact ? 12 : Math.max(16, (page.width - 1100) / 2)
        anchors.rightMargin: page.compact ? 12 : Math.max(16, (page.width - 1100) / 2)
        columns: page.compact ? 1 : 2
        columnSpacing: 12
        rowSpacing: 0

        ColumnLayout {
            Layout.fillWidth: page.compact
            Layout.fillHeight: !page.compact
            Layout.preferredWidth: page.compact ? 0 : 254
            Layout.minimumWidth: 0
            Layout.topMargin: 16
            Layout.bottomMargin: 12
            spacing: 16

            AppText {
                visible: !page.compact
                Layout.leftMargin: 12
                text: Api.t("settings")
                font.pixelSize: Theme.font.headline
                font.weight: Font.DemiBold
                color: Theme.m3onSurface
            }
            TextButton {
                objectName: "settingsLocks"
                Layout.fillWidth: true
                visible: page.locks.length > 0
                kind: "tonal"
                icon: "lock"
                text: Api.t("settings_locked_count", { count:page.locks.length })
                onClicked: Nav.prompt({title:text, icon:"lock", text:page.lockNotices.join("\n\n"), confirm:Api.t("done_editing")})
            }
            Repeater {
                model: page.compact || page.height < Theme.font.normal * 45 ? [] : page.lockNotices
                delegate: AppText {
                    required property string modelData
                    Layout.fillWidth: true
                    color: Theme.m3onSurfaceVariant
                    wrapMode: Text.Wrap
                    font.pixelSize: Theme.font.small
                    text: modelData
                }
            }
            ScrollHeader {
                edges: page.compact ? page.scrollEdges : navigationPane.item?.scrollEdges ?? null
                Layout.fillWidth: true
                spacing: Theme.spacing.small
                TextButton {
                    objectName: "settingsCategories"
                    visible: page.compact
                    icon: "expand_more"
                    text: page.current.label
                    kind: "tonal"
                    onClicked: Nav.menu(page.categories.map(section => ({
                        label: section.label, icon: section.icon, checked: page.category === section.id,
                        action: () => page.choose({ section })
                    })), this, 0, height)
                }
                SearchBar {
                    id: search
                    objectName: "settingsSearch"
                    Layout.fillWidth: true
                    Layout.minimumWidth: 0
                    placeholder: Api.t("settings_search")
                    onAccepted: if (page.entries.length) page.choose(page.entries[0])
                }
            }

            Loader {
                id: navigationPane
                active: !page.compact
                visible: active
                Layout.fillHeight: true
                Layout.fillWidth: true
                Layout.minimumHeight: 0
                sourceComponent: navigation
            }
        }

        Item {
            Layout.fillWidth: true
            Layout.fillHeight: true
            Layout.minimumWidth: 0
            Layout.minimumHeight: 0

            Repeater {
                id: pages
                model: page.categories
                delegate: Loader {
                    required property var modelData
                    readonly property bool current: modelData.id === page.current.id
                    objectName: current ? "settingsPane" : ""
                    anchors.fill: parent
                    readonly property bool filtering: !!page.query
                    active: page.available && (current || filtering)
                    asynchronous: !current
                    source: modelData.page
                    enabled: current && !(page.compact && page.query)
                    opacity: enabled ? 1 : 0
                    Behavior on opacity { NumberAnimation { duration: Theme.anim.effects } }
                }
            }
            Loader {
                anchors.fill: parent
                active: page.compact && !!page.query
                visible: active
                sourceComponent: navigation
            }
        }
    }

    Component {
        id: navigation
        ListView {
            id: list
            readonly property alias scrollEdges: indicator.edges
            clip: true
            objectName: "settingsRail"
            model: page.entries
            activeFocusOnTab: true
            keyNavigationWraps: true
            onActiveFocusChanged: if (activeFocus && !page.query)
                currentIndex = page.categories.indexOf(page.current)
            Keys.onDownPressed: incrementCurrentIndex()
            Keys.onUpPressed: decrementCurrentIndex()
            Keys.onShortcutOverride: event => event.accepted = [Qt.Key_Up, Qt.Key_Down, Qt.Key_Space].includes(event.key)
            Keys.onReturnPressed: if (currentItem) page.choose(currentItem.modelData)
            Keys.onEnterPressed: if (currentItem) page.choose(currentItem.modelData)
            Keys.onSpacePressed: if (currentItem) page.choose(currentItem.modelData)
            spacing: 3
            boundsBehavior: Flickable.StopAtBounds
            property Wheel wheel: Wheel { flick: list }
            Controls.ScrollBar.vertical: ThemedScrollBar { id: indicator; surface: Theme.surface }

            AppText {
                visible: list.count === 0
                anchors.centerIn: parent
                text: qsTr("No matching settings")
                color: Theme.m3onSurfaceVariant
                font.pixelSize: Theme.font.larger
            }
            delegate: Controls.ItemDelegate {
                id: entry
                focusPolicy: Qt.NoFocus
                readonly property bool cursor: list.activeFocus && index === list.currentIndex
                required property var modelData
                required property int index
                readonly property bool selected: !page.query && page.category === modelData.section.id
                readonly property bool head: index === 0 || (!page.query && (index === 5 || index === 8 || index === 10))
                readonly property bool tail: index === list.count - 1 || (!page.query && (index === 4 || index === 7 || index === 9))
                width: list.width - 8
                height: page.query ? 64 : Math.max(46, Math.min(54, (list.height - 28) / page.categories.length))
                topInset: head && index > 0 ? 6 : 0
                leftPadding: 16
                rightPadding: 12
                topPadding: topInset
                bottomPadding: 0
                Accessible.name: modelData.label
                onClicked: page.choose(modelData)
                HoverHandler { cursorShape: Qt.PointingHandCursor }
                background: Rectangle {
                    readonly property real outer: entry.down ? 12 : 22
                    topLeftRadius: entry.head || entry.selected ? outer : 5
                    topRightRadius: topLeftRadius
                    bottomLeftRadius: entry.tail || entry.selected ? outer : 5
                    bottomRightRadius: bottomLeftRadius
                    border.width: entry.cursor ? Theme.unit / 2 : 0
                    border.color: Theme.primaryIndicator
                    color: entry.selected ? Theme.secondaryContainer : entry.hovered || entry.cursor
                        ? Theme.surfaceContainerHighest : Theme.surfaceContainerLow
                    Behavior on color { ColorAnimation { duration: Theme.anim.effects } }
                    Behavior on topLeftRadius { NumberAnimation { duration: Theme.anim.fastSpatial; easing.type: Easing.OutCubic } }
                    Behavior on bottomLeftRadius { NumberAnimation { duration: Theme.anim.fastSpatial; easing.type: Easing.OutCubic } }
                }
                contentItem: RowLayout {
                    spacing: 12
                    Icon {
                        name: entry.modelData.section.icon
                        color: entry.selected ? Theme.m3onSecondaryContainer : Theme.primary
                        size: 20
                    }
                    ColumnLayout {
                        Layout.fillWidth: true
                        spacing: 2
                        AppText {
                            Layout.fillWidth: true
                            text: entry.modelData.label
                            color: entry.selected ? Theme.m3onSecondaryContainer : Theme.m3onSurface
                            font.pixelSize: 14
                            font.weight: entry.selected ? Font.Bold : Font.Medium
                            elide: Text.ElideRight
                        }
                        AppText {
                            visible: !!entry.modelData.target || !!entry.modelData.shortcutQuery
                            Layout.fillWidth: true
                            text: entry.modelData.section.label
                            color: Theme.m3onSurfaceVariant
                            font.pixelSize: Theme.font.smaller
                            elide: Text.ElideRight
                        }
                    }
                }
            }
        }
    }
}
