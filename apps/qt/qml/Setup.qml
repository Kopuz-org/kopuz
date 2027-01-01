pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Layouts
import Kopuz

Rectangle {
    id: setup
    LayoutMirroring.enabled: Api.rtl
    LayoutMirroring.childrenInherit: true
    color: Theme.surface
    signal finished()
    property int step: 0
    property string section: ""
    property var pluginTarget: null
    readonly property var sections: step === 1 || step === 6 ? [
        { key: "", label: Api.t(step === 1 ? "sources" : "mac_integrations") },
        { key: "plugins", label: Api.t("plugins") }
    ] : step === 4 ? [
        { key: "", label: Api.t("ui_style") },
        { key: "theme", label: Api.t("settings_group_theme") },
        { key: "interface", label: Api.t("settings_interface") },
        { key: "sidebar", label: Api.t("interface_sidebar") },
        { key: "home", label: Api.t("home") },
        { key: "player", label: Api.t("interface_player") }
    ] : step === 5 ? [
        { key: "", label: Api.t("interface_general") },
        { key: "library", label: Api.t("library") },
        { key: "playback", label: Api.t("mac_advanced") },
        { key: "sound", label: Api.t("mac_sound") },
        { key: "lyrics", label: Api.t("lyrics") }
    ] : []
    property bool unprompted: false
    property bool visitedAppearance: false
    property bool finishing: false
    property string failure
    readonly property bool locked: finishing || music.busy || form.busy
    readonly property int stage: step < 2 ? step : step <= 3 ? 1 : step - 2
    readonly property var steps: [Api.t("language"), Api.t("music"), Api.t("appearance"),
        Api.t("settings_group_playback"), Api.t("settings_group_services"), Api.t("onboarding_privacy_title")]
    readonly property bool wide: width >= Theme.wideContent + Theme.minimumPageWidth / 2
    readonly property var draft: form
    readonly property var connection: music
    readonly property bool needsLogin: ["login","expired"].includes(music.blocker)

    function finish(skip) {
        if (locked) return
        finishing = true
        failure = ""
        Api.call("SetFrontendPrefs", {frontend:"qt", entries:[{key:"setup_complete", value:"true"}]}, () => {
            if (skip) Store.raise(Api.t("onboarding_skip_hint"))
            setup.finished()
        }, error => {
            setup.finishing = false
            setup.failure = error.message
        })
    }
    function back() {
        if (locked || !step) return
        if ((step === 2 || step === 3) && music.added) music.undo()
        else if (step === 4 && !music.added) step = 1
        else --step
    }
    function forward() {
        if (locked) return
        if (step === 8) finish(false)
        else if (step === 1) {
            if (music.canPass) step = 4
        } else if (step === 2) {
            if (!music.added) form.submit()
            else if (!music.connecting) music.activate()
            else if (needsLogin) Store.signIn(music.added)
            else music.validate()
        } else ++step
    }
    function configurePlugin() {
        if (!pluginTarget || section) return
        if (step === 1) {
            if (form.reading || form.error) return
            const choices = form.services.filter(service => pluginTarget.services.includes(service.id))
            pluginTarget = null
            if (choices.length === 1) form.picked(choices[0])
        } else if (step === 6) {
            if (services.busy || services.error) return
            const index = services.items.findIndex(item => item.id === "plugin:" + pluginTarget.id)
            pluginTarget = null
            const card = integrations.itemAt(index)
            if (!card) return
            card.collapsed = false
            Qt.callLater(() => {
                if (!card || !card.visible) return
                const y = card.mapToItem(scroller.contentItem, 0, 0).y
                scroller.contentY = Math.max(0, Math.min(scroller.contentHeight - scroller.height, y))
            })
        }
    }
    function enter() {
        pluginTarget = null
        section = ""
        failure = ""
        if (step === 1) {
            form.begin()
            music.checkLibrary()
        } else if (step === 4 && !visitedAppearance) {
            visitedAppearance = true
            const cfg = Store.config
            if (unprompted && Theme.supportsBackdrop && !cfg.coverArtBackground && !cfg.coverArtBlur
                    && !cfg.customBackgroundPath && (cfg.coverArtDarkening ?? 60) === 60
                    && !Store.lockFor("coverArtBlur") && !Store.lockFor("coverArtBackground"))
                Store.writeConfig({coverArtBackground:true, coverArtBlur:40})
        } else if (step === 6) services.load()
        fade.restart()
        Qt.callLater(focusStep)
    }
    function containsItem(container, item) {
        for (let node = item; node; node = node.parent)
            if (node === container) return true
        return false
    }
    function focusStep() {
        scroller.contentY = scroller.originY
        const first = body.nextItemInFocusChain(true)
        if (first && containsItem(body, first)) first.forceActiveFocus(Qt.TabFocusReason)
        else next.forceActiveFocus(Qt.TabFocusReason)
    }
    onSectionChanged: {
        if (section) pluginTarget = null
        const page = details.item || scroller
        page.cancelFlick()
        page.contentY = page.originY
    }
    Connections {
        target: setup.Window.window
        function onActiveFocusItemChanged() {
            const item = setup.Window.window?.activeFocusItem
            const page = details.item || scroller
            if (!item || !setup.containsItem(page.contentItem, item)) return
            const y = item.mapToItem(page, 0, 0).y
            const margin = Theme.spacing.large
            if (y < margin || y + item.height > page.height - margin) {
                page.contentY += y < margin ? y - margin : y + item.height - page.height + margin
                page.returnToBounds()
            }
        }
    }
    Component.onDestruction: Store.flushConfig()
    property bool initialized: false
    Component.onCompleted: {
        initialized = true
        enter()
    }
    onStepChanged: if (initialized) enter()

    Connections {
        target: Plugins
        function onCatalogChanged() {
            if (setup.step === 1) form.begin()
            if (setup.step === 6) services.load()
        }
    }
    SetupMusic {
        id: music
        onActiveChanged: if (setup.initialized && setup.step === 1) checkLibrary()
        onConnected: setup.step = 3
        onRestored: setup.step = 2
    }
    MouseArea {
        anchors.fill: parent
        acceptedButtons: Qt.AllButtons
        onWheel: wheel => wheel.accepted = true
    }
    component Note: AppText {
        Layout.fillWidth: true
        color: Theme.m3onSurfaceVariant
        wrapMode: Text.Wrap
    }

    RowLayout {
        anchors.fill: parent
        anchors.margins: Theme.spacing.extraLarge
        spacing: Theme.spacing.extraLarge
        ColumnLayout {
            visible: setup.wide
            Layout.alignment: Qt.AlignTop
            Layout.topMargin: Theme.spacing.extraLarge
            Layout.preferredWidth: Theme.minimumPageWidth / 3
            Layout.maximumWidth: Theme.minimumPageWidth / 3
            spacing: Theme.material ? Theme.spacing.small : Theme.spacing.large
            Repeater {
                model: setup.steps
                delegate: Rectangle {
                    id: railStep
                    required property int index
                    required property string modelData
                    readonly property bool current: index === setup.stage
                    Layout.fillWidth: true
                    implicitWidth: stepRow.implicitWidth + (Theme.material ? Theme.navInset * 2 : 0)
                    implicitHeight: stepRow.implicitHeight + (Theme.material ? Theme.spacing.normal * 2 : 0)
                    radius: Theme.material ? height / 2 : 0
                    color: Theme.material && current ? Theme.secondaryContainer : "transparent"
                    Behavior on color {
                        ColorAnimation {
                            duration: Theme.anim.effects
                            easing.type: Easing.BezierSpline
                            easing.bezierCurve: Theme.curve.effects
                        }
                    }
                    RowLayout {
                        id: stepRow
                        anchors.fill: parent
                        anchors.leftMargin: Theme.material ? Theme.navInset : 0
                        anchors.rightMargin: Theme.material ? Theme.navInset : 0
                        spacing: Theme.spacing.larger
                        Rectangle {
                            Layout.preferredWidth: Theme.material ? 26 : stepNumber.implicitWidth
                            Layout.preferredHeight: Theme.material ? 26 : stepNumber.implicitHeight
                            radius: Theme.material ? 13 : 0
                            color: !Theme.material ? "transparent"
                                : railStep.current ? Theme.primary
                                : railStep.index < setup.stage ? Theme.primaryContainer : Theme.surfaceContainerHighest
                            Icon {
                                anchors.centerIn: parent
                                visible: Theme.material && railStep.index < setup.stage
                                name: "check"
                                size: 14
                                color: Theme.m3onPrimaryContainer
                            }
                            AppText {
                                id: stepNumber
                                anchors.centerIn: parent
                                visible: !(Theme.material && railStep.index < setup.stage)
                                text: railStep.index + 1
                                color: !Theme.material
                                    ? (railStep.current ? Theme.primaryText : Theme.m3onSurfaceVariant)
                                    : railStep.current ? Theme.m3onPrimary : Theme.m3onSurfaceVariant
                                font.pixelSize: Theme.material ? Theme.font.smaller : Theme.font.normal
                                font.weight: Theme.weighted(Font.DemiBold, Theme.material ? Theme.font.smaller : Theme.font.normal)
                            }
                        }
                        AppText {
                            Layout.fillWidth: true
                            text: railStep.modelData
                            color: railStep.current ? (Theme.material ? Theme.m3onSecondaryContainer : Theme.primaryText) : Theme.m3onSurfaceVariant
                            font.weight: Theme.weighted(railStep.current ? Font.Bold : Font.Normal, Theme.font.normal)
                            wrapMode: Text.Wrap
                        }
                    }
                }
            }
        }
        ColumnLayout {
            Layout.fillWidth: true
            Layout.fillHeight: true
            spacing: Theme.spacing.large
            ScrollHeader {
                Layout.fillWidth: true
                edges: details.item?.scrollEdges ?? scroller.scrollEdges
                horizontalPadding: Theme.spacing.larger
                AppText {
                    Layout.fillWidth: true
                    color: Theme.primaryText
                    font.weight: Theme.weighted(Font.DemiBold, Theme.font.normal)
                    text: setup.step === 8 ? "" : Api.t("onboarding_step", {current:setup.stage+1,total:setup.steps.length})
                        + " · " + setup.steps[setup.stage]
                }
                TextButton {
                    text: Api.t("first_run_skip")
                    kind: "text"
                    visible: setup.step < 8
                    disabled: setup.locked
                    onClicked: setup.finish(true)
                }
            }
            Row {
                visible: Theme.material && setup.sections.length === 2
                Layout.alignment: Qt.AlignHCenter
                spacing: 2
                Repeater {
                    model: Theme.material && setup.sections.length === 2 ? setup.sections : []
                    delegate: TextButton {
                        required property var modelData
                        required property int index
                        objectName: "setupSection." + modelData.key
                        connected: true
                        first: index === 0
                        last: index === setup.sections.length - 1
                        toggle: true
                        checked: setup.section === modelData.key
                        kind: "tonal"
                        text: modelData.label
                        onClicked: setup.section = modelData.key
                    }
                }
            }
            Flow {
                id: categories
                visible: setup.sections.length > 0 && !(Theme.material && setup.sections.length === 2)
                Layout.fillWidth: true
                Layout.alignment: Qt.AlignHCenter
                Layout.maximumWidth: Theme.wideContent
                spacing: Theme.spacing.small
                Repeater {
                    model: !(Theme.material && setup.sections.length === 2) ? setup.sections : []
                    delegate: Chip {
                        required property var modelData
                        objectName: "setupSection." + modelData.key
                        width: Math.min(implicitWidth, categories.width)
                        text: modelData.label
                        selected: setup.section === modelData.key
                        onClicked: setup.section = modelData.key
                    }
                }
            }
            Loader {
                id: details
                objectName: "setupDetails"
                visible: active
                active: !!setup.section
                Layout.fillWidth: true
                Layout.fillHeight: true
                sourceComponent: {
                    switch (setup.section) {
                    case "theme":
                    case "library": return general
                    case "plugins": return marketplace
                    case "playback": return playback
                    case "sound": return sound
                    case "lyrics": return lyrics
                    default: return layoutOptions
                    }
                }
                Component { id: general; SettingsGeneral { setupSection: setup.section } }
                Component { id: layoutOptions; SettingsInterface { setupSection: setup.section } }
                Component {
                    id: marketplace
                    SettingsPlugins {
                        setupTarget: setup.step === 1 ? "sources" : "integrations"
                        onConfigureRequested: plugin => {
                            setup.section = ""
                            setup.pluginTarget = plugin
                            Qt.callLater(setup.configurePlugin)
                        }
                    }
                }
                Component { id: playback; SettingsPlayback {} }
                Component { id: sound; SettingsSound {} }
                Component { id: lyrics; SettingsLyrics {} }
            }
            ScrollPage {
                id: scroller
                visible: !details.active
                Layout.fillWidth: true
                Layout.fillHeight: true
                topPadding: Theme.spacing.larger
                scrollEdges.surface: Theme.surface
                ColumnLayout {
                    id: body
                    Layout.alignment: Qt.AlignHCenter
                    Layout.fillWidth: true
                    Layout.maximumWidth: Math.min(Theme.wideContent, scroller.width - Theme.spacing.extraLarge * 2)
                    spacing: Theme.spacing.large
                    NumberAnimation {
                        id: fade
                        target: body
                        property: "opacity"
                        from: 0
                        to: 1
                        duration: Theme.anim.normal
                        easing.type: Easing.BezierSpline
                        easing.bezierCurve: Theme.curve.effects
                    }
                    Rectangle {
                        visible: !setup.step || setup.step === 8
                        Layout.preferredWidth: Theme.material ? 64 : Theme.font.display
                        Layout.preferredHeight: Theme.material ? 64 : Theme.font.display
                        radius: Theme.material ? Theme.corner(20) : 0
                        color: !Theme.material ? "transparent"
                            : music.outcome?.ok === false ? Theme.errorContainer : Theme.primaryContainer
                        Icon {
                            anchors.centerIn: parent
                            name: !setup.step ? "note" : music.outcome?.ok === false ? "error" : "check"
                            color: !Theme.material
                                ? (music.outcome?.ok === false ? Theme.error : Theme.primaryText)
                                : music.outcome?.ok === false ? Theme.m3onErrorContainer : Theme.m3onPrimaryContainer
                            size: Theme.material ? 32 : Theme.font.display
                        }
                    }
                    Note {
                        visible: !setup.sections.length
                        text: setup.step === 0 ? Api.t("first_run_title")
                            : setup.step === 2 ? Api.text(form.service?.name)
                            : setup.step === 3 ? Api.t("first_run_sync_title")
                            : setup.step === 8 ? Api.t("onboarding_ready_title") : setup.steps[setup.stage]
                        color: Theme.m3onSurface
                        font.pixelSize: Theme.font.headline
                        font.weight: Theme.weighted(Theme.material ? Font.ExtraBold : Font.Bold, Theme.font.headline)
                    }
                    Note { visible: !setup.step; text: Api.t("onboarding_welcome_blurb"); font.pixelSize: Theme.font.large }
                    SettingsCard {
                        visible: !setup.step
                        SettingChoice {
                            title: Api.t("language")
                            setting: "language"
                            value: Store.config.language || "auto"
                            options: [{value:"auto", label:Api.t("language_auto")}].concat(
                                JSON.parse(Daemon.languages()).map(pair => ({value:pair[0],label:pair[1]})))
                        }
                    }
                    Note { visible: !setup.step; text: Api.t("onboarding_desktop_library_note") }
                    SourceForm {
                        id: form
                        visible: setup.step === 1 || (setup.step === 2 && !music.added)
                        enabled: !music.busy
                        guided: true
                        onReadingChanged: if (!reading && setup.pluginTarget) Qt.callLater(setup.configurePlugin)
                        onPicked: service => {
                            music.choose(service)
                            form.choose(service, music.permanent)
                            setup.step = 2
                        }
                        onAcceptedDraft: request => music.save(request)
                    }
                    Note {
                        visible: setup.step === 2 && (!!music.added || !!music.error)
                        text: music.status
                        color: music.error || music.slow || music.blocker === "offline" ? Theme.error : Theme.m3onSurfaceVariant
                    }
                    TextButton {
                        visible: setup.step === 2 && music.blocker === "offline" && !!music.added?.detail
                        text: Api.t("edit_url")
                        kind: "tonal"
                        disabled: setup.locked
                        onClicked: music.undo()
                    }
                    LinearProgress {
                        Layout.fillWidth: true
                        visible: setup.step === 3 && !music.outcome
                        value: music.progress
                    }
                    Repeater {
                        model: setup.step === 3 ? music.running : []
                        delegate: Note {
                            required property var modelData
                            text: Store.jobName(modelData.kind) + (Number(modelData.total)
                                ? " · " + Api.t("first_run_progress", {current:Number(modelData.current || 0),total:Number(modelData.total)}) : "")
                        }
                    }
                    Note { visible: setup.step === 3 || setup.step === 8; text: music.summary }
                    Note {
                        visible: (setup.step === 3 || setup.step === 8) && music.outcome?.ok === false
                        text: Api.t("onboarding_fill_failed")
                        color: Theme.error
                    }
                    TextButton {
                        visible: setup.step === 3 && music.outcome?.ok === false
                        text: Api.t("update_retry")
                        onClicked: music.beginFill(true)
                    }
                    Note {
                        id: empty
                        visible: setup.step === 3 && !!music.outcome?.ok && !music.outcome.tracks && !!music.added?.capabilities?.scanFolders
                        text: Api.t("onboarding_probe_empty")
                    }
                    TextButton { visible: empty.visible; text: Api.t("add_folder"); onClicked: music.undo() }
                    SetupAppearance { visible: setup.step === 4 }
                    SettingsCard {
                        visible: setup.step === 5
                        SettingSwitch {
                            title: Api.t("soft_switch")
                            setting: "softSwitch"
                        }
                        SettingChoice {
                            title: Api.t("back_behavior")
                            setting: "backBehavior"
                            options: [
                                {value:"BACK_BEHAVIOR_REWIND_THEN_PREV",label:Api.t("back_behavior_rewind")},
                                {value:"BACK_BEHAVIOR_ALWAYS_PREV",label:Api.t("back_behavior_always_prev")}
                            ]
                        }
                        SettingSwitch {
                            id: cache
                            title: Api.t("offline_cache_enabled")
                            setting: "offlineCacheEnabled"
                            fallback: true
                        }
                        SettingChoice {
                            visible: cache.on
                            title: Api.t("offline_cache_max_size")
                            setting: "offlineCacheMaxBytes"
                            options: {
                                const sizes = [1,2,5,10,20,50].map(n => n * 1000000000)
                                if (value && !sizes.includes(value)) sizes.push(value)
                                return sizes.map(n => ({value:n,label:Api.bytes(n)}))
                            }
                        }
                    }
                    ColumnLayout {
                        id: services
                        Layout.fillWidth: true
                        visible: setup.step === 6
                        property var items: []
                        readonly property string ids: JSON.stringify(items.map(item => item.id))
                        property bool busy: false
                        property string error
                        property int revision: 0
                        function load() {
                            const mine = ++revision
                            busy = true
                            error = ""
                            Api.call("GetIntegrations", {}, reply => {
                                if (!services || mine !== services.revision) return
                                services.busy = false
                                // Refreshing installed plugins must keep edits in other integrations.
                                const drafts = new Map()
                                for (let i = 0; i < integrations.count; ++i) {
                                    const card = integrations.itemAt(i)
                                    if (card?.dirty) drafts.set(card.integration.id, card.answers)
                                }
                                services.items = reply.integrations || []
                                for (let i = 0; i < integrations.count; ++i) {
                                    const card = integrations.itemAt(i)
                                    if (!card || !drafts.has(card.integration.id)) continue
                                    card.answers = drafts.get(card.integration.id)
                                    card.collapsed = false
                                }
                                if (setup.pluginTarget) Qt.callLater(setup.configurePlugin)
                            }, failure => {
                                if (!services || mine !== services.revision) return
                                services.busy = false
                                services.error = failure.message
                            })
                        }
                        Loading { visible: services.busy }
                        EmptyState {
                            Layout.alignment: Qt.AlignHCenter
                            visible: !services.busy && (!!services.error || !services.items.length)
                            error: !!services.error
                            title: Api.t(error ? "first_run_services_failed" : "first_run_no_services")
                            detail: services.error
                            onAction: services.load()
                        }
                        Repeater {
                            id: integrations
                            model: JSON.parse(services.ids)
                            delegate: IntegrationCard {
                                required property var modelData
                                objectName: "integration." + modelData
                                title: Api.text(integration.name)
                                collapsed: true
                                integration: services.items.find(item => item.id === modelData) || ({})
                                onChanged: services.load()
                            }
                        }
                    }
                    SettingsCard {
                        visible: setup.step === 7
                        SettingSwitch {
                            title: Api.t("auto_check_updates")
                            subtitle: Api.t("onboarding_privacy_updates")
                            setting: "autoCheckUpdates"
                        }
                        SettingSwitch {
                            visible: !!music.added?.capabilities?.watchHistory
                            title: Api.t("pause_watch_history")
                            subtitle: Api.t("onboarding_privacy_watch_history")
                            setting: "pauseWatchHistory"
                        }
                    }
                }
            }
            RowLayout {
                Layout.fillWidth: true
                Layout.leftMargin: Theme.spacing.larger
                Layout.rightMargin: Theme.spacing.larger
                TextButton {
                    visible: setup.step > 0
                    text: Api.t("first_run_back")
                    kind: Theme.material ? "tonal" : "text"
                    disabled: setup.locked
                    onClicked: setup.back()
                }
                Note {
                    text: setup.failure || (setup.step === 3 ? music.error : "")
                    color: Theme.error
                }
                Loading { visible: setup.locked || form.probing || (setup.step === 2 && music.connecting && !music.blocker && !music.slow) }
                TextButton {
                    id: next
                    objectName: "guideNext"
                    visible: setup.step !== 1 || music.canPass
                    text: setup.step === 8 ? Api.t("onboarding_start_listening")
                        : setup.step !== 2 || !music.added ? Api.t("continue")
                        : setup.needsLogin && music.connecting ? Api.t("library_sign_in") : Api.t("update_retry")
                    disabled: setup.locked || (setup.step === 2 && (music.added
                        ? music.connecting && !music.slow && !music.blocker && !music.error : !form.canSubmit))
                    onClicked: setup.forward()
                }
            }
        }
    }
}
