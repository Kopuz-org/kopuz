import QtQuick
import Kopuz
import QtQuick.Layouts
import QtQuick.Controls.Basic as Controls

Item {
    id: page
    readonly property ScrollEdges scrollEdges: pages.itemAt(categories.indexOf(current))?.item?.scrollEdges ?? null
    readonly property bool available: !!Store.configView.config
    readonly property var locks: Store.configView.locks || []
    readonly property var qtLocks: Object.values(UiPrefs.config.locks || {})
    readonly property int lockCount: locks.length + qtLocks.length
    readonly property var lockNotices: {
        const notices = []
        if (locks.some(lock => lock.managedFile)) notices.push(Api.t("settings_managed_notice"))
        if (locks.some(lock => lock.dropIn)) notices.push(Api.t("settings_dropin_notice"))
        if (locks.some(lock => lock.envVar)) notices.push(Api.t("settings_env_notice"))
        for (const path of new Set(qtLocks))
            notices.push(Api.t("setting_locked_by_file", { path }))
        return notices
    }
    Component.onDestruction: Store.flushConfig()
    ThemeEditor { id: editor }
    Component.onCompleted: {
        if ((Daemon.page || "").split(",").includes("theme-editor"))
            Qt.callLater(() => editor.start(""))
    }
    Connections {
        target: ThemeLibrary
        function onEditRequested(themeId) {
            page.category = "general"
            editor.start(themeId)
        }
    }
    property string category: Nav.settings
    Connections {
        target: Nav
        function onSettingsChanged() {
            if (page.category !== Nav.settings) page.category = Nav.settings
        }
    }
    onCategoryChanged: {
        Nav.settings = category
        if (destination && destination.category !== category) SettingsIndex.target = null
    }

    readonly property var categories: SettingsIndex.categories
    readonly property var destination: SettingsIndex.target
    onDestinationChanged: if (destination) {
        category = destination.category
        Qt.callLater(locate)
    }

    function locate() {
        if (!destination || destination.category !== current.id || Nav.section !== "settings") return
        const pane = pages.itemAt(categories.indexOf(current))?.item
        if (!pane) return
        const title = destination.title
        const match = pane.matches(title.toLowerCase(), current).filter(row => row.label === title)
        const entry = match.find(row => row.target !== row.card) || match[0]
        if (!entry && pane.outputs?.loading) return
        SettingsIndex.target = null
        if (entry) choose(entry)
    }

    readonly property bool compact: width < 800 || Store.config.settingsLayout === "SETTINGS_LAYOUT_TOP_BAR"
    readonly property var current: categories.find(item => item.id === category) || categories[0]
    readonly property string query: search.text.trim().toLowerCase()
    readonly property var entries: {
        const list = []
        for (let i = 0; i < categories.length; ++i) {
            const section = categories[i]
            if (!query || section.label.toLowerCase().includes(query))
                list.push({ section, label: section.label })
            if (query && !Desktop.touchNavigation && section.id === "interface" && Commands.list.some(cmd => cmd.label.toLowerCase().includes(query)))
                list.push({ section, label: Api.t("keyboard_shortcuts"), shortcutQuery: query })
            const loader = pages.itemAt(i)
            if (query && loader && loader.item)
                list.push(...loader.item.matches(query, section))
        }
        return list
    }

    function choose(entry) {
        // Fields save when they lose focus, and the old pane is about to go.
        page.forceActiveFocus()
        category = entry.section.id
        if (entry.card) entry.card.collapsed = false
        search.text = ""
        if (entry.shortcutQuery) {
            Nav.shortcutQuery = entry.shortcutQuery
            Nav.shortcutEditorRequested()
        } else if (entry.target)
            pages.itemAt(categories.findIndex(item => item.id === entry.section.id)).item.reveal(entry.target)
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
        readonly property real compactLimit: Theme.material ? 840 : 760
        anchors.leftMargin: page.compact ? Math.max(12, (page.width - compactLimit) / 2) : Math.max(16, (page.width - 1100) / 2)
        anchors.rightMargin: anchors.leftMargin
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
                font.weight: Theme.weighted(Font.DemiBold, Theme.font.headline)
                color: Theme.m3onSurface
            }
            TextButton {
                objectName: "settingsLocks"
                Layout.fillWidth: true
                visible: page.lockCount > 0
                kind: "tonal"
                icon: "lock"
                text: Api.t("settings_locked_count", { count:page.lockCount })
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
                    readonly property bool tight: page.compact
                    readonly property bool filtering: !!page.query || (current && !!page.destination)
                    onLoaded: if (current && page.destination) Qt.callLater(page.locate)
                    Connections {
                        target: parent.current && page.destination ? parent.item?.outputs ?? null : null
                        function onLoadingChanged() { Qt.callLater(page.locate) }
                    }
                    active: page.available && (current || filtering)
                    asynchronous: !current
                    source: modelData.page
                    enabled: current && !(page.compact && page.query)
                    opacity: enabled ? 1 : 0
                    Behavior on opacity {
                        NumberAnimation {
                            duration: Theme.anim.effects
                            easing.type: Easing.BezierSpline
                            easing.bezierCurve: Theme.curve.effects
                        }
                    }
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
            onActiveFocusChanged: if (activeFocus && !page.query)
                currentIndex = page.categories.indexOf(page.current)
            Keys.onDownPressed: incrementCurrentIndex()
            Keys.onUpPressed: decrementCurrentIndex()
            Keys.onShortcutOverride: event => event.accepted = Nav.boundary(event) || [Qt.Key_Up, Qt.Key_Down].includes(event.key)
            Keys.onPressed: event => {
                if (!Nav.boundary(event)) return
                event.accepted = true
                Nav.jump(list, event.key === Qt.Key_End)
            }
            Keys.onReturnPressed: if (currentItem) page.choose(currentItem.modelData)
            Keys.onEnterPressed: if (currentItem) page.choose(currentItem.modelData)
            spacing: Theme.material ? 2 : 3
            boundsBehavior: Flickable.StopAtBounds
            property Wheel wheel: Wheel { flick: list }
            Controls.ScrollBar.vertical: ThemedScrollBar { id: indicator; surface: Theme.surface }

            AppText {
                visible: list.count === 0
                anchors.centerIn: parent
                text: Api.t("qt_no_settings")
                color: Theme.m3onSurfaceVariant
                font.pixelSize: Theme.font.larger
            }
            delegate: Item {
                id: entry
                readonly property alias background: bg
                readonly property bool cursor: list.activeFocus && index === list.currentIndex
                required property var modelData
                required property int index
                readonly property bool selected: !page.query && page.category === modelData.section.id
                readonly property bool head: index === 0 || (!page.query && !!modelData.section.first)
                readonly property bool tail: index === list.count - 1 || (!page.query && !!page.categories[index + 1]?.first)
                readonly property real topInset: head && index > 0 ? 6 : 0
                signal clicked()
                onClicked: page.choose(modelData)
                width: list.width - 8
                height: page.query ? 64 : Math.max(46, Math.min(54, (list.height - 28) / page.categories.length))
                Accessible.role: Accessible.ListItem
                Accessible.name: modelData.label

                Rectangle {
                    id: bg
                    anchors.fill: parent
                    anchors.topMargin: entry.topInset
                    readonly property real outer: Theme.kopuz ? Theme.rounding.normal : Theme.corner(16)
                    readonly property real inner: Theme.kopuz ? Theme.rounding.normal : Theme.corner(4)
                    readonly property real pressedRadius: Theme.corner(12)
                    radius: inner
                    topLeftRadius: Theme.kopuz ? radius : railState.pressed ? pressedRadius : (entry.head || entry.selected) ? outer : inner
                    topRightRadius: topLeftRadius
                    bottomLeftRadius: Theme.kopuz ? radius : railState.pressed ? pressedRadius : (entry.tail || entry.selected) ? outer : inner
                    bottomRightRadius: bottomLeftRadius
                    border.width: Desktop.keyboardNavigation && entry.cursor ? Theme.unit / 2 : 0
                    border.color: Theme.primaryIndicator
                    color: entry.selected ? Theme.secondaryContainer
                        : Theme.material ? (entry.cursor ? Theme.surfaceContainerHigh : Theme.surfaceContainer)
                        : (railState.containsMouse || entry.cursor ? Theme.surfaceContainerHighest : Theme.surfaceContainerLow)
                    Behavior on color {
                        ColorAnimation {
                            duration: Theme.anim.effects
                            easing.type: Easing.BezierSpline
                            easing.bezierCurve: Theme.curve.effects
                        }
                    }
                    Behavior on topLeftRadius {
                        NumberAnimation {
                            duration: Theme.anim.fastSpatial
                            easing.type: Easing.BezierSpline
                            easing.bezierCurve: Theme.curve.fastSpatial
                        }
                    }
                    Behavior on bottomLeftRadius {
                        NumberAnimation {
                            duration: Theme.anim.fastSpatial
                            easing.type: Easing.BezierSpline
                            easing.bezierCurve: Theme.curve.fastSpatial
                        }
                    }
                    StateLayer {
                        id: railState
                        focusable: false
                        label: entry.modelData.label
                        color: entry.selected ? Theme.m3onSecondaryContainer : Theme.m3onSurface
                        onActivated: entry.clicked()
                    }
                }
                RowLayout {
                    anchors.fill: bg
                    anchors.leftMargin: 16
                    anchors.rightMargin: 12
                    spacing: 12
                    Icon {
                        name: entry.modelData.section.icon
                        color: entry.selected ? Theme.m3onSecondaryContainer : Theme.primaryIndicator
                        size: 20
                    }
                    ColumnLayout {
                        Layout.fillWidth: true
                        spacing: 2
                        AppText {
                            Layout.fillWidth: true
                            text: entry.modelData.label
                            color: entry.selected ? Theme.m3onSecondaryContainer : Theme.m3onSurface
                            font.pixelSize: Theme.font.normal
                            font.weight: Theme.weighted(entry.selected ? Font.Bold : Font.Medium, Theme.font.normal)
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
