import QtQuick
import QtTest
import Kopuz

TestCase {
    id: test
    name: "InterfaceConfig"
    width: 1080
    height: 800
    visible: true
    when: windowShown
    Component { id: settings; SettingsInterface { anchors.fill: parent } }
    Component { id: general; SettingsGeneral { anchors.fill: parent } }
    Component { id: setupLook; SetupAppearance { width: 960 } }
    Component { id: home; HomePage { anchors.fill: parent } }
    Component { id: dial; QuickDial { width: 800 } }
    Component { id: main; Main { visible: false } }
    SignalSpy { id: clipboard; target: Nav; signalName: "copyRequested" }

    function configure(values, defaults = {}) {
        const locks = {}
        for (const key of Object.keys(values))
            locks[key] = "/config/qt.d/layout.toml"
        Daemon.customization = JSON.stringify({ path: "/config/qt.toml", defaults, values, locks })
    }

    function init() {
        Store.configView = { config: { reduceAnimations: true } }
        Store.capabilities = {}
        Store.activeSource = { id: "local", name: "Local" }
        Nav.position = "top"
        Daemon.page = ""
        UiPrefs.load([])
        Api.waiting = []
        clipboard.clear()
    }

    function cleanup() {
        Daemon.customization = ""
        UiPrefs.load([])
        Api.waiting = []
    }

    function test_liveOverridesAndDefaults() {
        configure({ scale: 125, panelAlwaysVisible: true, controlsUpTop: true, navPosition: "left" },
                  { quality: true, density: "compact" })
        UiPrefs.load([{ key: "ui.scale", value: "90" }, { key: "ui.quality", value: "false" },
                      { key: "materialTopBar", value: "false" }])
        compare(UiPrefs.values.scale, 125)
        verify(!UiPrefs.values.quality)
        verify(UiPrefs.compact)
        verify(Store.materialTopBar && Nav.effectivePosition === "left")
        verify(UiPrefs.lockFor("scale").includes("layout.toml"))
        UiPrefs.set("scale", 100)
        Store.setMaterialTopBar(false)
        Nav.setPosition("top")
        verify(!Api.waiting.some(call => call.name === "SetFrontendPrefs"))
        UiPrefs.save({ scale: 140, density: "comfortable", panelAlwaysVisible: false })
        const writes = Api.waiting.filter(call => call.name === "SetFrontendPrefs")
        compare(writes.length, 1)
        compare(writes[0].request.entries.map(item => item.key), ["ui.density"])
        verify(UiPrefs.values.panelAlwaysVisible)
        Daemon.customization = ""
        compare(UiPrefs.values.scale, 90)
        compare(UiPrefs.values.density, "comfortable")
        verify(!UiPrefs.values.panelAlwaysVisible && !Store.materialTopBar)
        compare(Nav.effectivePosition, "top")
    }

    function test_interfaceControls() {
        const view = createTemporaryObject(settings, test)
        const row = view.matches("", "interface").find(entry => entry.target.preference === "scale").target
        verify(!row.inactive)
        configure({ scale: 110, playerZoom: 1.3, spacingUnit: 8, cornerRadius: 11, accentColor: "#abe012" })
        verify(row.inactive && row.lock.includes("layout.toml"))
        compare(row.value, 110)
        compare(Theme.unit, 8)
        compare(Theme.rounding.normal, 11)
        compare(String(Theme.primary), "#abe012")
        compare(Store.nowPlayingScale, 1.3)
        view.resetInterface()
        compare(row.value, 110)
        findChild(view, "copyQtToml").clicked()
        compare(clipboard.count, 1)
        compare(JSON.parse(clipboard.signalArguments[0][0]).scale, 110)
        Daemon.customization = ""
        verify(!row.inactive)
    }

    function test_lockedSidebarAndShortcuts() {
        configure({ pins: false, hiddenNav: ["radio"], shortcuts: { "view.lyrics": ["Shift+L"] } })
        const menu = Nav.customizeMenu()
        verify(menu.find(item => item.label === "interface_panel_show_pins").disabled)
        verify(!menu.find(item => item.label === "interface_panel_show_playlists").disabled)
        compare(Commands.get("view.lyrics").keys, ["Shift+L"])
        Commands.bindShortcut("view.lyrics", "Ctrl+L")
        verify(!Api.waiting.some(call => call.name === "SetFrontendPrefs"))
        Daemon.customization = ""
        compare(Commands.get("view.lyrics").keys, ["L"])
    }

    function test_defaultNavigationBeforeImportedLayout() {
        const window = createTemporaryObject(main, test)
        configure({}, { navPosition: "top" })
        window.adoptGpuiNav()
        Api.waiting.pop().done({prefs:[{key:"nav", value:'{"position":"left"}'}]})
        compare(Nav.effectivePosition, "top")
        Daemon.customization = ""
        compare(Nav.effectivePosition, "left")
    }

    function test_catalogHeroAndQuickDial() {
        Store.capabilities = { discover: true }
        configure({ feedOrder: ["hero", "dial"], homeHeroHeight: 360, dialRows: 1 })
        const view = createTemporaryObject(home, test)
        tryVerify(() => Api.waiting.some(call => call.name === "GetRecentlyAddedAlbums"))
        verify(!Api.waiting.some(call => call.name === "GetAlbums"))
        const albums = [{id:"album", title:"Weekend", artist:"Band"}]
        Api.waiting.filter(call => call.name === "GetRecentlyAddedAlbums").pop().done({albums, total:1})
        tryVerify(() => !!findChild(view, "heroCover"))
        verify(view.featured)
        compare(UiPrefs.home[0].id, "hero")
        compare(view.library.lead.id, "album")
        const tiles = createTemporaryObject(dial, test)
        compare(tiles.perPage, tiles.columns)
        const path = Api.localPath(Qt.resolvedUrl("../assets/logo.png"))
        configure({ heroImage: path, dialRows: 3 })
        tryVerify(() => findChild(view, "heroCover")?.ready)
        compare(tiles.perPage, tiles.columns * 3)
        configure({ hiddenFeed: ["hero"] })
        tryVerify(() => !view.featured && !findChild(view, "heroCover"))
    }

    function test_discreteCustomStyles() {
        Daemon.customization = JSON.stringify({
            path: "/config/qt.toml",
            defaults: {},
            values: { trayLyrics: true },
            locks: { trayLyrics: "/config/qt.toml" },
            styleOverrides: {
                kopuz: {
                    defaults: { density: "compact" },
                    values: { cornerRadius: 5 },
                    locks: { cornerRadius: "/config/qt.toml" }
                },
                vaxry: {
                    defaults: {},
                    values: { cornerRadius: 2, quality: true },
                    locks: { cornerRadius: "/config/qt.toml", quality: "/config/qt.toml" }
                },
                material: {
                    defaults: { ambient: "glow" },
                    values: { railExpanded: true, cornerRadius: 22 },
                    locks: { railExpanded: "/config/qt.toml", cornerRadius: "/config/qt.toml" }
                }
            },
            styles: {
                studio: {
                    id: "studio",
                    name: "Studio",
                    base: "material",
                    defaults: { quality: true },
                    values: { panelWidth: 292, cornerRadius: 18, accentColor: "#e68a5c" },
                    locks: { panelWidth: "/config/qt.toml", cornerRadius: "/config/qt.toml", accentColor: "/config/qt.toml" }
                }
            }
        })
        compare(Theme.styles.length, 4)
        compare(Theme.styles[3].value, "custom:studio")
        compare(Theme.styles[3].label, "Studio")
        // Built-in Kopuz (normal) gets kopuz-only overrides + unified values.
        verify(!Theme.material && !Theme.sectioned)
        compare(UiPrefs.values.cornerRadius, 5)
        compare(UiPrefs.values.density, "compact")
        verify(UiPrefs.values.trayLyrics)
        verify(!UiPrefs.values.railExpanded)
        compare(UiPrefs.values.panelWidth, 260)

        // Material 3 Expressive gets material-only overrides + unified values.
        Theme.selectStyle("UI_STYLE_MATERIAL3")
        verify(Theme.material)
        compare(UiPrefs.values.cornerRadius, 22)
        verify(UiPrefs.values.railExpanded)
        compare(UiPrefs.values.ambient, "glow")
        verify(UiPrefs.values.trayLyrics)

        // Discrete custom style gets its own overrides + unified values, without built-in overrides.
        Theme.selectStyle("custom:studio")
        compare(Theme.styleValue, "custom:studio")
        verify(Theme.material)
        compare(UiPrefs.values.panelWidth, 292)
        compare(UiPrefs.values.cornerRadius, 18)
        verify(UiPrefs.values.quality)
        verify(!UiPrefs.values.railExpanded)
        verify(UiPrefs.values.trayLyrics)
        verify(UiPrefs.locked("panelWidth"))
        compare(String(Theme.primary), "#e68a5c")

        const setup = createTemporaryObject(setupLook, test)
        const card = findChild(setup, "customStyleCard.studio")
        verify(!!card && card.chosen)

        const gen = createTemporaryObject(general, test)
        const row = findChild(gen, "settingsUiStyle")
        compare(row.value, "custom:studio")

        // Vaxry gets vaxry-only overrides + unified values.
        Theme.selectStyle("UI_STYLE_VAXRY")
        compare(Theme.styleValue, "UI_STYLE_VAXRY")
        verify(Theme.sectioned && !Theme.material)
        compare(UiPrefs.values.cornerRadius, 2)
        verify(UiPrefs.values.quality)
        compare(UiPrefs.values.panelWidth, 260)
        verify(!UiPrefs.locked("panelWidth"))
        verify(UiPrefs.values.trayLyrics)
    }
}
