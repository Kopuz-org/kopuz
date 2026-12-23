import QtQuick
import QtQuick.Effects
import QtTest
import Kopuz

TestCase {
    id: test
    name: "Interface"
    width: 1200
    height: 800
    visible: true
    when: windowShown

    Component { id: settings; SettingsPage { width: 980; height: 650; category: "interface" } }
    Component { id: general; SettingsGeneral { width: 980; height: 650 } }
    Component { id: background; Backdrop {} }
    Component {
        id: cornerTest
        Rectangle {
            width: 140
            height: 100
            color: "red"
            PaneCorners { radius: 24 }
        }
    }
    Component { id: service; ServiceIcon {} }
    Component { id: bar; MaterialTopBar { width: 1040 } }
    Component { id: rail; NavRail { height: 800 } }
    Component { id: side; SidePane { kind: "lyrics"; available: 1300; otherWidth: 0; width: paneWidth + gutter; height: 620 } }
    Component { id: queue; QueuePane { width: 360; height: 700 } }
    Component { id: player; PlayerBar { width: 1080; height: implicitHeight } }
    Component { id: sheet; NowPlaying { width: 1080; height: 700 } }

    function init() {
        Store.configView = { config: { uiStyle: "UI_STYLE_MATERIAL3", reduceAnimations: true } }
        Nav.pane = ""
        Nav.canPair = false
        Store.setMaterialTopBar(false)
        Store.track = null
        Store.queueIndex = 196
        UiPrefs.load([])
        Api.waiting = []
    }

    function test_sleep_timer_follows_the_daemon() {
        Store.setSleep(15)
        Store.setSleep(-1)
        Store.setSleep(0)
        const calls = Api.waiting.filter(call => call.name === "SetSleepTimer")
        compare(calls.length, 3)
        compare(calls[0].request.afterMs, 900000)
        verify(!!calls[1].request.endOfTrack)
        compare(Object.keys(calls[2].request).length, 0)
        Store.show({ intent: {}, nowMs: 2000, sleep: { deadline: { atMs: 602000, durationMs: 900000 } } })
        compare(Store.sleepMinutes, 15)
        compare(Store.sleepAt + Store.clockOffset, 602000)
        Store.show({ intent: {}, sleep: { endOfTrack: {} }, row: { key: "a" } })
        verify(Store.sleepEndOfTrack)
        Store.show({ intent: {}, row: { key: "b" } })
        verify(!Store.sleepArmed)
        verify(!Api.waiting.some(call => call.name === "Pause"))
    }

    function test_shared_backdrop_preserves_kopuz_palette() {
        const saved = { theme: "gruvbox-dark-soft", customBackgroundPath: Api.localPath(Qt.resolvedUrl("../assets/logo.png")), reduceAnimations: true }
        const material = Object.assign({}, saved, { uiStyle: "UI_STYLE_MATERIAL3" })
        Store.configView = { config: material }
        const view = createTemporaryObject(general, test)
        const picker = findChild(view, "themePicker")
        const backdrop = createTemporaryObject(background, test)
        verify(!picker.visible)
        verify(!Api.waiting.some(call => call.name === "GetCommunityThemes"))
        compare(backdrop.image, Api.fileUrl(saved.customBackgroundPath))
        tryVerify(() => backdrop.ready)
        compare(String(Theme.surface), Desktop.dark ? "#141218" : "#fef7ff")
        Store.track = { artwork: { target: { track: "example" } } }
        const cover = Theme.kopuzScheme(Object.assign({}, Palettes.named["default"], { bg: "#123456", accent: "#ffddaa" }))
        Theme.coverPalette = { dark: cover, light: cover }
        compare(String(Theme.surface), "#123456")
        UiPrefs.set("accent", "off")
        compare(String(Theme.surface), Desktop.dark ? "#141218" : "#fef7ff")

        Store.configView = { config: saved }
        compare(backdrop.image, Api.fileUrl(saved.customBackgroundPath))
        tryVerify(() => picker.visible)
        compare(picker.value, "gruvbox-dark-soft")
        compare(String(Theme.surface), "#32302f")
        verify(!Api.waiting.some(call => call.name === "GetCommunityThemes"))
        Store.configView = { config: material }
        verify(!picker.visible)
        compare(String(Theme.surface), Desktop.dark ? "#141218" : "#fef7ff")
        compare(Store.config.theme, "gruvbox-dark-soft")
    }

    SignalSpy { id: menuSpy; target: Nav; signalName: "menuRequested" }
    SignalSpy { id: files; target: Nav; signalName: "fileRequested" }
    function test_layout_preferences() {
        const view = createTemporaryObject(settings, test)
        const pane = findChild(view, "settingsPane").item
        const home = findChild(pane, "interfaceGroup.home")
        const general = findChild(pane, "interfaceGroup.interface_general")
        function row(group, key) { return Array.from(group.rows).find(item => item.preference === key) }
        row(general, "cornerRadius").commit(14)
        row(general, "spacingUnit").commit(8)
        compare(Theme.rounding.normal, 14)
        compare(Theme.unit, 8)
        files.clear()
        findChild(home, "chooseHeroImage").clicked()
        files.signalArguments[0][0].done("/pictures/cover.png")
        compare(UiPrefs.values.heroImage, "/pictures/cover.png")
        row(home, "homeHeroHeight").commit(360)
        row(home, "dialRows").nudge(1)
        compare(UiPrefs.values.homeHeroHeight, 360)
        compare(UiPrefs.values.dialRows, 3)
        home.reset()
        compare(UiPrefs.values.heroImage, "")
        compare(UiPrefs.values.homeHeroHeight, UiPrefs.defaults.homeHeroHeight)
        compare(UiPrefs.values.dialRows, UiPrefs.defaults.dialRows)
        compare(UiPrefs.values.cornerRadius, 14)
        general.reset()
        compare(UiPrefs.values.cornerRadius, -1)
        compare(UiPrefs.values.spacingUnit, 0)
    }

    function test_sidebar_panel_choice() {
        const view = createTemporaryObject(settings, test)
        const pane = findChild(view, "settingsPane").item
        const sidebar = findChild(pane, "interfaceGroup.interface_sidebar")
        const row = Array.from(sidebar.rows).find(item => item.preference === "panelAlwaysVisible")
        const choice = findChild(row, "choice")
        compare(choice.text, "qt_panel_button")
        menuSpy.clear()
        choice.clicked()
        const options = menuSpy.signalArguments[0][0]
        options.find(item => item.label === "qt_panel_always").action()
        compare(choice.text, "qt_panel_always")
        verify(!pane.matches("interface_panel_shown", "interface").length)
        sidebar.reset()
        compare(choice.text, "qt_panel_button")
        verify(pane.matches("interface_panel_shown", "interface").length > 0)
    }

    function test_settings_navigation() {
        const view = createTemporaryObject(settings, test)
        const pane = findChild(view, "settingsPane")
        const menu = findChild(view, "settingsCategories")
        const rail = findChild(view, "settingsRail")
        tryVerify(() => pane.item && pane.item.contentHeight > 2000)
        verify(!view.compact && rail && rail.visible && !menu.visible)
        verify(pane.width > 500 && pane.height > 400)
        view.width = 480
        tryVerify(() => view.compact && menu.visible && pane.width <= 480)
        view.width = 980
        Store.configView = { config: { settingsLayout: "SETTINGS_LAYOUT_TOP_BAR" } }
        tryVerify(() => view.compact && menu.visible && pane.width > 500)
    }

    Component {
        id: pressTest
        Rectangle {
            width: 100
            height: 48
            color: "black"
            Rectangle {
                anchors.fill: parent
                topLeftRadius: 24
                bottomLeftRadius: 24
                color: "transparent"
                StateLayer { color: "white" }
            }
        }
    }

    function test_pressed_corners() {
        Store.configView = { config: { uiStyle: "UI_STYLE_MATERIAL3" } }
        const view = createTemporaryObject(pressTest, test)
        mousePress(view, 8, 24)
        wait(Theme.anim.normal)
        const image = grabImage(view)
        mouseRelease(view, 8, 24)
        compare(image.pixel(1, 1), Qt.color("black"))
        compare(image.pixel(1, 46), Qt.color("black"))
        verify(image.red(98, 1) > 20)
        verify(image.red(98, 46) > 20)
    }

    Component {
        id: blurTest
        Rectangle {
            width: 140
            height: 100
            color: "black"
            Rectangle { id: wash; anchors.fill: parent; visible: false; color: "red" }
            RoundedMask { id: outline; radius: 24 }
            MultiEffect {
                anchors.fill: parent
                source: wash
                autoPaddingEnabled: false
                blurEnabled: true
                blur: 1
                maskEnabled: true
                maskSource: outline
            }
        }
    }

    function test_blur_corners() {
        if (GraphicsInfo.api === GraphicsInfo.Software)
            skip("MultiEffect needs a shader renderer")
        const view = createTemporaryObject(blurTest, test)
        tryVerify(() => grabImage(view).red(70, 50) > 160)
        const image = grabImage(view)
        for (const x of [1, view.width - 2]) {
            for (const y of [1, view.height - 2])
                compare(image.pixel(x, y), Qt.color("black"))
        }
        verify(image.red(14, 14) > 40)
    }

    function test_panel_corners() {
        const view = createTemporaryObject(cornerTest, test)
        waitForRendering(view)
        const image = grabImage(view)
        for (const x of [1, view.width - 2]) {
            for (const y of [1, view.height - 2])
                compare(image.pixel(x, y), Theme.surfaceContainer)
        }
        compare(image.pixel(12, 12), Qt.color("red"))
        compare(image.pixel(view.width / 2, 1), Qt.color("red"))
    }

    function test_service_glyph() {
        const view = createTemporaryObject(service, test)
        const path = "M0 0h24v24H0z"
        view.source = { kind: "ICON_KIND_SVG", value: path }
        compare(view.svgPath, path)
        view.source = { kind: "ICON_KIND_CLASS", value: "fa-youtube" }
        compare(view.svgPath, Icons.paths.play)
        view.source = null
        compare(view.svgPath, Icons.paths.library)
    }

    function test_service_mark_replaces_the_fallback() {
        const view = createTemporaryObject(service, test, { name: "cloud" })
        compare(view.svgPath, Icons.paths.cloud)
        view.source = { kind: "ICON_KIND_SVG", value: "M0 0h24v24H0z" }
        compare(view.svgPath, "M0 0h24v24H0z")
    }

    function test_font() {
        const view = createTemporaryObject(rail, test)
        const label = findChild(view, "railLabel")
        compare(label.font.family, Theme.materialFont)
        verify(Theme.materialFont.length > 0)
    }

    function test_rail_font_change() {
        const view = createTemporaryObject(rail, test)
        const previous = Desktop.hints
        try {
            Desktop.hints = { pixels: 13 }
            const original = view.compactWidth
            Desktop.hints = { pixels: 16 }
            findChild(view, "railDestinations").model = [{ id: "library", icon: "library", label: "Wiedergabelisten" }]
            Desktop.hints = { pixels: 22 }
            tryVerify(() => view.compactWidth > 150)
            tryVerify(() => view.compactWidth > original)
            const label = findChild(findChild(view, "nav.library"), "railLabel")
            tryVerify(() => label.implicitWidth <= label.width)
        } finally {
            Desktop.hints = previous
        }
    }

    function test_gnome_rail_controls() {
        const previous = Desktop.hints
        try {
            Desktop.hints = { session: "GNOME" }
            Store.setMaterialTopBar(true)
            const view = createTemporaryObject(rail, test)
            const toolbar = createTemporaryObject(bar, test)
            const toggle = findChild(toolbar, "toggleRail")
            verify(!toggle.toggle)
            verify(!findChild(view, "toggleRail"))
            mouseClick(toggle)
            tryVerify(() => view.expanded)
            mouseClick(toggle)
            tryVerify(() => !view.expanded)
        } finally {
            Desktop.hints = previous
        }
    }

    function test_rail() {
        const view = createTemporaryObject(rail, test)
        verify(!view.expanded)
        const narrow = view.width
        findChild(view, "toggleRail").clicked()
        tryVerify(() => view.width > narrow && view.panel)
        UiPrefs.load(Api.waiting.pop().request.entries)
        verify(view.expanded)
    }

    function test_controlsUpTop() {
        const view = createTemporaryObject(rail, test)
        const toolbar = createTemporaryObject(bar, test)
        view.y = toolbar.height
        const source = findChild(view, "railSource")
        const menu = findChild(view, "toggleRail")
        tryVerify(() => menu.visible && source.y >= menu.height)
        Store.setMaterialTopBar(true)
        tryVerify(() => !menu.visible && !source.visible)
        const toggle = findChild(toolbar, "toggleRail")
        mouseClick(toggle)
        tryVerify(() => view.expanded && !source.visible)
        mouseClick(toggle)
        tryVerify(() => !view.expanded && !source.visible)
        mouseClick(toggle)
        tryVerify(() => view.expanded && !source.visible)
        Store.setMaterialTopBar(false)
        tryVerify(() => menu.visible && source.visible && source.width > 180 && source.y >= menu.height)
    }

    function test_split_panes() {
        Nav.togglePane("queue")
        Nav.togglePane("lyrics")
        verify(Nav.paneOpen("lyrics") && !Nav.paneOpen("queue"))
        Nav.canPair = true
        Nav.togglePane("queue")
        verify(Nav.paneOpen("lyrics") && Nav.paneOpen("queue"))
        Nav.togglePane("queue")
        compare(Nav.pane, "lyrics")
        const panel = createTemporaryObject(side, test)
        const handle = findChild(panel, "resize.lyrics")
        const initial = UiPrefs.values.lyricsWidth
        mouseDrag(handle, 5, 80, 60, 0)
        verify(UiPrefs.values.lyricsWidth < initial)
        compare(UiPrefs.values.queueWidth, 360)
        panel.available = 680
        verify(panel.paneWidth <= 320)
        Nav.togglePane("lyrics")
        compare(Nav.pane, "")
    }

    function test_contrast() {
        const palette = { onSurface: "#ffffff", surface: "#141218", onSurfaceVariant: "#ddddee",
            surfaceContainerLow: "#1d1b20", surfaceContainer: "#211f26", primary: "#d0bcff", onPrimary: "#381e72",
            onPrimaryContainer: "#eaddff", primaryContainer: "#4f378b",
            onSecondaryContainer: "#e8def8", secondaryContainer: "#4a4458" }
        verify(Theme.legible(palette))
        palette.onSurfaceVariant = "#3b383e"
        verify(!Theme.legible(palette))
        palette.onSurfaceVariant = "#ddddee"
        palette.primary = palette.surface
        verify(!Theme.legible(palette))
        verify(!Theme.legible({}))
    }

    function test_hyprland_settings_follow_availability() {
        const view = createTemporaryObject(settings, test)
        const visible = () => view.categories.some(item => item.id === "hyprland")
        verify(!visible())
        Hyprland.available = true
        try {
            verify(visible())
        } finally {
            Hyprland.available = false
        }
        verify(!visible())
    }

    function test_global_search() {
        const view = createTemporaryObject(settings, test)
        const search = findChild(view, "settingsSearch")
        search.text = "Romanize"
        tryVerify(() => view.entries.some(entry => entry.label === Api.t("romanize_lyrics")))
        const match = view.entries.find(entry => entry.label === Api.t("romanize_lyrics"))
        view.choose(match)
        compare(view.category, "lyrics")
        compare(search.text, "")
        tryVerify(() => findChild(view, "settingsPane").item.flash.parent === match.target)
        view.width = 480
        search.text = "Autoplay"
        tryVerify(() => view.entries.some(entry => entry.section.id === "playback"))
        search.accepted()
        compare(view.category, "playback")
    }

    function test_reset_group() {
        const view = createTemporaryObject(settings, test)
        const group = findChild(view, "interfaceGroup.interface_player")
        UiPrefs.set("shuffle", false)
        UiPrefs.set("density", "compact")
        group.reset()
        compare(UiPrefs.values.shuffle, true)
        compare(UiPrefs.compact, true)
    }

    Component { id: shortcuts; ShortcutsSheet {} }

    function test_earlier_preferences() {
        UiPrefs.load([{ key: "shortcuts", value: '{"player.next":"F8"}' }, { key: "home_hidden", value: '["listen"]' }])
        verify(UiPrefs.values.hiddenHome.includes("jump"))
        compare(Commands.get("player.next").keys, ["F8"])
        const sheet = createTemporaryObject(shortcuts, test)
        verify(sheet.groups.length > 0)
        Commands.reset("player.next")
        compare(Commands.get("player.next").keys, ["Ctrl+Right", "Media Next"])
    }

    function test_existing_pane_width() {
        UiPrefs.load([{ key: "pane_width", value: "430" }, { key: "ui.queueWidth", value: "350" }])
        compare(UiPrefs.values.lyricsWidth, 430)
        compare(UiPrefs.values.queueWidth, 350)
    }

    function test_saved_layout() {
        const bar = createTemporaryObject(player, test)
        const original = bar.height
        UiPrefs.set("playerSize", "large")
        verify(bar.height > original)
        const call = Api.waiting.pop()
        compare(call.name, "SetFrontendPrefs")
        compare(call.request.frontend, "qt")
        UiPrefs.load([])
        compare(bar.height, original)
        UiPrefs.load(call.request.entries)
        verify(bar.height > original)
        UiPrefs.load([{ key: "ui.playerSize", value: "invalid json" }])
        compare(bar.height, original)
    }

    Component {
        id: mouseView
        Item {
            width: 400
            height: 300
            property int clicks: 0
            MouseArea { anchors.fill: parent; acceptedButtons: Qt.AllButtons; onClicked: parent.clicks++ }
            MouseHistory { id: history; objectName: "history"; z: 25 }
        }
    }

    function test_mouse_buttons() {
        const view = createTemporaryObject(mouseView, test)
        Nav.go("library")
        Nav.openAlbum("abc", "A")
        Nav.depth = 2
        Nav.go("radio")
        Nav.depth = 1
        mouseClick(view, 100, 100, Qt.BackButton)
        compare(Nav.section, "library")
        compare(Nav.trail[0].properties.albumId, "abc")
        Nav.depth = 2
        mouseClick(view, 100, 100, Qt.BackButton)
        Nav.depth = 1
        compare(Nav.trail.length, 0)
        mouseClick(view, 100, 100, Qt.ForwardButton)
        compare(Nav.trail[0].properties.albumId, "abc")
        mouseClick(view, 100, 100, Qt.ForwardButton)
        compare(Nav.section, "radio")
        verify(!Nav.canGoForward)
        mouseClick(view, 100, 100, Qt.ExtraButton4)
        compare(Nav.section, "library")
        mouseClick(view, 100, 100, Qt.ExtraButton3)
        compare(Nav.section, "radio")
        Nav.nowPlaying = true
        mouseClick(view, 100, 100, Qt.BackButton)
        verify(!Nav.nowPlaying)
        compare(Nav.section, "radio")
        compare(view.clicks, 0)
        mouseClick(view, 100, 100, Qt.LeftButton)
        compare(view.clicks, 1)
        findChild(view, "history").enabled = false
        mouseClick(view, 100, 100, Qt.BackButton)
        compare(Nav.section, "radio")
        Nav.go("home")
        Nav.previousSections = []
    }

    function test_navigation_order() {
        const first = Nav.destinations[0].id
        UiPrefs.move("navOrder", Nav.destinations, 0, 2)
        compare(Nav.destinations[2].id, first)
        UiPrefs.show("hiddenNav", first, false)
        verify(!Nav.visibleDestinations.some(item => item.id === first))
        UiPrefs.show("hiddenNav", first, true)
        verify(Nav.visibleDestinations.some(item => item.id === first))
    }

    function test_reassign_shortcut() {
        Commands.bindShortcut("player.next", "Ctrl+Left")
        verify(!Commands.get("player.previous").keys.includes("Ctrl+Left"))
        compare(Commands.get("player.next").keys, ["Ctrl+Left", "Media Next"])
        UiPrefs.load([])
        compare(Commands.get("player.next").keys, ["Ctrl+Right", "Media Next"])
    }

    function test_section_queue() {
        UiPrefs.set("queueStyle", "sections")
        Api.waiting = []
        const pane = createTemporaryObject(queue, test)
        for (const offset of [0, 500, 1000]) {
            const call = Api.waiting.shift()
            compare(call.name, "GetQueue")
            compare(call.request, { offset: offset, limit: 500 })
            const items = []
            for (let i = offset; i < Math.min(offset + 500, 1203); ++i)
                items.push({ index: i, track: { key: String(i), title: "Song " + i, artist: "Artist", durationMs: 120000 } })
            call.done({ items: items, total: 1203 })
        }
        compare(pane.total, 1203)
        compare(pane.entries.length, 1007)
        compare(pane.entries[4].key, "200")
        pane.drop({ kind: "queue", position: 197 }, 199)
        tryVerify(() => Api.waiting.some(call => call.name === "EditQueue"))
        const edit = Api.waiting.find(call => call.name === "EditQueue")
        compare(edit.request.move, { from: 197, to: 198 })
        compare(pane.entries[2].key, "197")
        edit.done({})
        pane.historyOpen = true
        compare(pane.entries[0].key, "0")
        compare(pane.entries[1202].key, "1202")
    }

    function test_visualizer() {
        const wasConnected = Daemon.connected
        Daemon.connected = true
        try {
            const barView = createTemporaryObject(player, test)
            const sheetView = createTemporaryObject(sheet, test)
            const barViz = findChild(barView, "barVisualizer")
            const sheetViz = findChild(sheetView, "sheetVisualizer")
            const radialViz = findChild(sheetView, "radialVisualizer")

            compare(UiPrefs.values.visualizer, "off")
            verify(!barViz.active)
            verify(!sheetViz.active)
            verify(!radialViz.active)
            verify(!Daemon.watchingSpectrum)

            UiPrefs.set("visualizer", "bars")
            verify(!barViz.active)
            verify(sheetViz.active)
            verify(!radialViz.active)
            verify(Daemon.watchingSpectrum)

            Daemon.spectrumFrame([0.2, 0.8, 0.4], [-0.5, 0.5, -0.2], true)
            verify(Spectrum.active)
            compare(Spectrum.bands.length, 3)

            UiPrefs.set("visualizerPlace", "both")
            verify(barViz.active)
            verify(sheetViz.active)

            UiPrefs.set("visualizer", "radial")
            verify(barViz.active)
            verify(!sheetViz.active)
            verify(radialViz.active)

            UiPrefs.set("motion", "off")
            verify(!barViz.active)
            verify(!radialViz.active)
            verify(!Daemon.watchingSpectrum)

            UiPrefs.set("motion", "full")
            UiPrefs.set("visualizer", "off")
            verify(!Daemon.watchingSpectrum)
            verify(!Spectrum.active)
            tryCompare(Spectrum, "watchers", 0)
        } finally {
            UiPrefs.load([])
            Daemon.connected = wasConnected
        }
    }
}
