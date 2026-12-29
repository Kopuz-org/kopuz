import QtQuick
import QtTest
import Kopuz

TestCase {
    id: test
    name: "DesktopTheme"
    visible: true
    when: windowShown
    width: 760
    height: 560

    Component { id: cover; Cover {} }
    Component { id: gallery; ThemeGallery {} }
    Component { id: general; SettingsGeneral { width: 720; height: 520 } }

    function init() {
        Store.configView = { config: { reduceAnimations: true } }
        Store.track = null
        UiPrefs.load([])
        Desktop.hints = ({})
        Daemon.portal = ""
        Nav.nowPlaying = false
        Theme.forced = ""
    }

    function test_placeholder_fits_cover() {
        const view = createTemporaryObject(cover, test)
        const note = findChild(view, "coverPlaceholder")
        verify(!note.visible)
        view.width = 48
        verify(!note.visible)
        view.height = 12
        verify(!note.visible)
        view.height = 48
        verify(note.visible)
        view.width = 0
        verify(!note.visible)
    }

    function test_gallery_keys() {
        const view = createTemporaryObject(gallery, test)
        view.open()
        tryVerify(() => view.opened)
        const grid = findChild(view.contentItem, "themeChoices")
        tryVerify(() => grid.activeFocus && grid.currentItem !== null && grid.width > 0)
        waitForPolish(grid)
        keyClick(Qt.Key_Right)
        compare(grid.currentIndex, 1)
        keyClick(Qt.Key_Return)
        tryVerify(() => !view.opened)
        compare(Store.config.theme, Palettes.order[1])
    }

    function setting(item, key) {
        if (item.setting === key)
            return item
        for (const child of item.children) {
            const row = setting(child, key)
            if (row)
                return row
        }
        return null
    }

    function test_appearance_rows_data() {
        return [{ tag: "kopuz" }, { tag: "material" }]
    }

    function test_appearance_rows(data) {
        Theme.forced = data.tag
        UiPrefs.set("themeSource", "palette")
        const view = createTemporaryObject(general, test)
        const live = setting(view, "liveThemePath")
        const blur = setting(view, "coverArtBlur")
        const dim = setting(view, "coverArtDarkening")
        verify(findChild(view, "themePicker").visible)
        verify(setting(view, "customFontPath").visible)
        verify(setting(view, "customBackgroundPath").visible)
        verify(!blur.visible && !dim.visible && !live.visible)
        Store.setConfig("coverArtBackground", true)
        verify(Theme.backdrop && blur.visible && dim.visible)
        compare(dim.step, 5)
        compare(blur.step, 5)
        UiPrefs.set("themeSource", "live")
        verify(live.visible && !blur.visible && !dim.visible)
        tryCompare(live, "subtitle", "/test/matugen.json")
        UiPrefs.set("themeSource", "desktop")
        verify(!live.visible)
        const installed = Qt.fontFamilies()[0]
        UiPrefs.set("font", installed)
        compare(Theme.interfaceFont, installed)
    }

    function test_partial_light_palette() {
        const colors = Palettes.merge({ bg: "#fafafa" })
        verify(Theme.contrast(colors.text, colors.bg) >= 4.5)
        verify(Theme.contrast(colors["text-muted"], colors.raised) >= 4.5)
    }

    function test_desktop_look() {
        const dark = { window: Qt.color("#222222"), base: Qt.color("#292929"), windowText: Qt.color("#eeeeee"),
            accent: Qt.color("#ffbb77"), highlight: Qt.color("#cc6600"), highlightedText: Qt.color("#111111") }
        compare(Theme.desktopScheme(dark, true).surface, dark.window)
        compare(Theme.desktopScheme(dark, true).primary, dark.accent)
        compare(Theme.desktopScheme(dark, false).surface, Palettes.named["default-light"].bg)
        verify(Desktop.isDark(Qt.ColorScheme.Unknown, dark.window))
        verify(!Desktop.isDark(Qt.ColorScheme.Light, dark.window))
        verify(Desktop.isDark(Qt.ColorScheme.Dark, Qt.color("white")))
        UiPrefs.set("themeSource", "desktop")
        Desktop.hints = { family: "Test UI", pixels: 17, spacing: 4, animations: false }
        for (const style of ["kopuz", "material"]) {
            Theme.forced = style
            compare(Theme.interfaceFont, "Test UI")
            compare(Theme.font.normal, 17)
            verify(UiPrefs.compact)
            compare(Theme.anim.fastSpatial, 0)
            compare(Theme.source, "desktop")
            verify(!Theme.followsCover)
        }
        UiPrefs.set("density", "comfortable")
        verify(!UiPrefs.compact)
        UiPrefs.set("font", "missing-font-family-kopuz")
        compare(Theme.interfaceFont, "Test UI")
    }

    function test_desktop_metrics() {
        UiPrefs.set("themeSource", "desktop")
        for (const spacing of [-1, 0, undefined]) {
            Desktop.hints = { session: "KDE", spacing, pixels: -1 }
            compare(Theme.unit, 6)
            compare(Desktop.pixels, 14)
            verify(!Desktop.compact)
        }
        for (const session of ["KDE", "GNOME", "sway", "qtile", "xmonad", "dwm", "herbstluftwm", "leftwm"]) {
            Desktop.hints = { session, pixels: 13, spacing: 5 }
            Theme.forced = "kopuz"
            const radius = session === "KDE" ? 5 : session === "GNOME" ? 12 : 8
            compare(Theme.rounding.normal, radius)
            compare(Theme.rounding.extraLarge, radius * 2)
            compare(Theme.font.small, 11)
            compare(Theme.font.smaller, 12)
            Theme.forced = "material"
            compare(Theme.unit, 5)
            compare(Theme.rounding.normal, 16)
            compare(Theme.rounding.extraLarge, 32)
            compare(Theme.corner(24), 24)
        }
    }

    function test_dark_preference_with_light_palette() {
        Desktop.hints = { session: "GNOME" }
        const white = Qt.color("white")
        const scheme = Theme.desktopScheme({ window: white, base: white, windowText: Qt.color("black"),
            highlight: Qt.color("#3584e4"), highlightedText: white }, true)
        compare(scheme.surface, "#222226")
        compare(scheme.surfaceContainerLow, "#2e2e32")
        verify(Theme.contrast(scheme.onSurface, scheme.surfaceContainerHigh) >= 4.5)
    }

    function test_flat_light_desktop_containers() {
        Desktop.hints = { session: "GNOME" }
        const window = Qt.color("#faf9f8")
        const palette = { window, base: window, windowText: Qt.color("#2e2e32"),
            highlight: Qt.color("#c88800"), highlightedText: Qt.color("white") }
        try {
            Theme.forced = "kopuz"
            const kopuz = Theme.desktopScheme(palette, false)
            compare(kopuz.surfaceContainer, kopuz.surface)
            Theme.forced = "material"
            const scheme = Theme.desktopScheme(palette, false)
            verify(Theme.contrast(scheme.surface, scheme.surfaceContainer) >= 1.05)
            verify(Theme.contrast(scheme.surfaceContainer, scheme.surfaceContainerHighest) > 1)
            verify(Theme.contrast(scheme.onSurface, scheme.surfaceContainerHighest) >= 4.5)
            const raised = Theme.desktopScheme({ window, base: Qt.color("#2e2e32"), windowText: palette.windowText,
                highlight: palette.highlight, highlightedText: palette.highlightedText }, true)
            compare(raised.surfaceContainerLow, "#2e2e32")
        } finally {
            Theme.forced = ""
        }
    }

    function test_portal_changes() {
        Desktop.hints = { session: "ubuntu:GNOME", pixels: 14, family: "Test", dpi: 96 }
        UiPrefs.set("themeSource", "desktop")
        Daemon.portal = JSON.stringify({ "font-name": "Noto Sans Medium Italic 10",
            "action-right-click-titlebar": "none", "action-middle-click-titlebar": "minimize" })
        compare(Desktop.family, "Noto Sans")
        compare(Desktop.windowRadius, 15)
        compare(Desktop.rightClick, "none")
        compare(Desktop.middleClick, "minimize")
        Daemon.portal = JSON.stringify({ "gnome-accent": "yellow" })
        compare(Theme.primary, Qt.color("#c88800"))
        Daemon.portal = JSON.stringify({ "gnome-accent": "green" })
        compare(Theme.primary, Qt.color("#3a944a"))
        Daemon.portal = JSON.stringify({ "color-scheme": 1, "accent-color": [0.2, 0.6, 1], "gnome-accent": "green",
            "font-name": "DejaVu Serif 12", "enable-animations": false, "overlay-scrolling": false })
        verify(Desktop.dark && Desktop.reducedMotion && Desktop.persistentScrollbars)
        compare(Theme.interfaceFont, "DejaVu Serif")
        compare(Theme.font.normal, 16)
        compare(Theme.accent, Qt.color("#3399ff"))
        Daemon.portal = JSON.stringify({ "color-scheme": 2, "accent-color": null, "font-name": "Andale Mono 10.5" })
        verify(!Desktop.dark && !Desktop.reducedMotion)
        compare(Theme.interfaceFont, "Andale Mono")
        compare(Theme.font.normal, 14)
        compare(Theme.accent, Desktop.colors.highlight)
        Desktop.hints = { session: "KDE", kdeAccent: "#e62d42", family: "Noto Sans" }
        compare(Theme.accent, Qt.color("#e62d42"))
        compare(Theme.interfaceFont, "Noto Sans")
    }

    function test_desktop_fallbacks() {
        for (const session of ["KDE", "GNOME", "sway"]) {
            Desktop.hints = { session }
            for (const dark of [true, false]) {
                const wrong = Qt.color(dark ? "white" : "black")
                const palette = { window: wrong, base: wrong, windowText: wrong, accent: Qt.color("#3584e4"),
                    highlight: Qt.color("#3584e4"), highlightedText: Qt.color("white") }
                const scheme = Theme.desktopScheme(palette, dark)
                const expected = session === "KDE" ? (dark ? "#31363b" : "#eff0f1")
                    : session === "GNOME" ? (dark ? "#222226" : "#fafafb")
                    : Palettes.named[dark ? "default" : "default-light"].bg
                compare(scheme.surface, expected)
                verify(Theme.contrast(scheme.onSurface, scheme.surface) >= 4.5)
            }
        }
    }

    function test_accessible_accent_data() { return [{tag: "dark"}, {tag: "light"}] }
    function test_accessible_accent(data) {
        UiPrefs.set("themeSource", "desktop")
        UiPrefs.set("appearance", data.tag)
        for (const style of ["kopuz", "material"]) {
            Theme.forced = style
            for (const accent of ["#3daee9", "#c88800", "#3584e4"]) {
                Desktop.hints = { session: "KDE", kdeAccent: accent }
                compare(String(Theme.primary), accent)
                verify(Theme.contrast(Theme.primaryText, Theme.textGround) >= 4.5)
                for (const ground of [Theme.surface, Theme.chrome, Theme.surfaceContainerLow, Theme.surfaceContainerHigh,
                    Theme.surfaceContainerHighest, Theme.textGround])
                    verify(Theme.contrast(Theme.primaryIndicator, ground) >= 3, Theme.primaryIndicator + " on " + ground)
                compare(Theme.errorFill, Qt.color("#da4453"))
                verify(Theme.contrast(Theme.errorFill, Theme.m3onError) >= 4.5)
                verify(Theme.contrast(Theme.m3onPrimary, Theme.primary) >= 4.5)
            }
        }
    }

    function test_shadow() {
        Desktop.hints = { session: "GNOME", waylandFrame: true }
        compare(Desktop.shadowMargin(true, Window.Windowed, false, false), 24)
        compare(Desktop.shadowMargin(true, Window.Windowed, true, false), 0)
        compare(Desktop.shadowMargin(true, Window.Windowed, false, true), 0)
        compare(Desktop.shadowMargin(false, Window.Windowed, false, false), 0)
        for (const state of [Window.Maximized, Window.FullScreen])
            compare(Desktop.shadowMargin(true, state, false, false), 0)
        Desktop.hints = { session: "GNOME" }
        compare(Desktop.shadowMargin(true, Window.Windowed, false, false), 0)
    }

    function test_frame() {
        compare(Desktop.decoration("KDE", false), "system")
        compare(Desktop.decoration("ubuntu:GNOME", false), "custom")
        compare(Desktop.decoration("niri", false), "off")
        compare(Desktop.decoration("", true), "off")
        Desktop.hints = { session: "sway" }
        compare(Desktop.titlebar, "off")
        UiPrefs.set("automaticFrame", false)
        compare(Desktop.titlebar, "custom")
        Store.configView = { config: { titlebarMode: "TITLEBAR_MODE_SYSTEM" } }
        compare(Desktop.titlebar, "system")
    }

    function test_cover_transition() {
        UiPrefs.set("themeSource", "cover")
        UiPrefs.set("appearance", "light")
        const original = Palettes.materialLight
        const next = Object.assign({}, original, { surface: "#fff2e0", surfaceContainer: "#ffe8d9", primary: "#773300" })
        Theme.coverPalette = { light: original, source: original.primary }
        tryCompare(Theme, "easing", true)
        Store.configView = { config: { reduceAnimations: false } }
        try {
            Theme.coverPalette = { light: next, source: next.primary }
            compare(Theme.surface, Qt.color(original.surface))
            compare(Theme.surfaceContainer, Qt.color(original.surfaceContainer))
            compare(Theme.primary, Qt.color(original.primary))
            tryCompare(Theme, "surface", Qt.color(next.surface))
            tryCompare(Theme, "surfaceContainer", Qt.color(next.surfaceContainer))
            tryCompare(Theme, "primary", Qt.color(next.primary))
            Theme.coverPalette = { light: original, source: original.primary }
            compare(Theme.surface, Qt.color(next.surface))
            Store.configView = { config: { reduceAnimations: true } }
            compare(Theme.surface, Qt.color(original.surface))
            compare(Theme.primary, Qt.color(original.primary))
        } finally {
            Store.configView = { config: { reduceAnimations: true } }
            Theme.coverPalette = null
        }
        compare(Theme.surface, Qt.color("#fff7f2"))
    }

    function test_missing_cover_drops_previous_colors() {
        UiPrefs.set("themeSource", "cover")
        Store.track = { artwork: { target: { track: "missing" } } }
        Theme.coverPalette = { dark: {}, light: {}, source: "#123456", chroma: 0 }
        tryCompare(Theme, "coverPalette", null)
        compare(String(Theme.surface), Desktop.dark ? "#1c1510" : "#fff7f2")
    }

    function test_live_updates() {
        UiPrefs.set("themeSource", "live")
        const view = createTemporaryObject(general, test)
        const row = setting(view, "liveThemePath")
        tryVerify(() => Daemon.watching > 0)
        const first = Daemon.watching
        const colors = JSON.stringify({ vars: { bg: "#182635", accent: "#efbd82", text: "invalid" },
            roles: { surfaceContainerHigh: "#333355", tertiary: "#ffdddd" } })
        Daemon.paletteRead(first, "file.json", colors, "")
        compare(Theme.surface, Qt.color("#182635"))
        compare(Theme.m3onSurface, Qt.color(Palettes.named["default"].text))
        verify(Theme.surfaceContainerHigh !== Qt.color("#333355"))
        Theme.forced = "material"
        compare(Theme.surfaceContainerHigh, Qt.color("#333355"))
        compare(Theme.tertiary, Qt.color("#ffdddd"))
        for (const error of ["unreadable", "malformed", "unrecognized"]) {
            Daemon.paletteRead(first, "file.json", "", error)
            compare(Theme.surface, Qt.color("#182635"))
            const key = { unreadable: "qt_read", malformed: "qt_json", unrecognized: "qt_no_colors" }[error]
            compare(row.subtitle, Api.t(key, { path: "file.json" }))
        }
        Daemon.paletteRead(first, "file.json", JSON.stringify({ vars: { bg: "#252535", accent: "#88bbff" }, roles: {} }), "")
        compare(row.subtitle, "file.json")
        compare(Theme.primary, Qt.color("#88bbff"))
        UiPrefs.set("appearance", Theme.dark ? "light" : "dark")
        tryVerify(() => Daemon.watching !== first)
        compare(Daemon.watchingDark, Theme.dark)
        const stale = Daemon.watching
        Store.setConfig("liveThemePath", "/other.json")
        Daemon.paletteRead(stale, "file.json", colors, "")
        compare(Theme.liveColors, null)
        tryCompare(row, "subtitle", "/other.json")
        Daemon.paletteRead(first, "file.json", colors, "")
        compare(Theme.liveColors, null)
        UiPrefs.set("themeSource", "desktop")
        tryCompare(Daemon, "watching", 0)
    }

    function test_locked_theme() {
        UiPrefs.set("themeSource", "desktop")
        Store.configView = { config: { theme: "nord", reduceAnimations: true },
            locks: [{ key: "SETTING_KEY_THEME", managedFile: "/managed" }] }
        compare(Theme.source, "palette")
        compare(String(Theme.surface), Palettes.named.nord.bg)
    }

    function test_named_palettes() {
        for (const name of Palettes.order) {
            Store.configView = { config: { theme: name, reduceAnimations: true } }
            for (const ground of [Theme.surface, Theme.surfaceContainerLow, Theme.surfaceContainer, Theme.surfaceContainerHigh, Theme.surfaceContainerHighest]) {
                for (const ink of [Theme.m3onSurface, Theme.m3onSurfaceVariant, Theme.primaryText])
                    verify(Theme.contrast(ink, ground) >= 4.5, name + " " + ink + " / " + ground)
            }
            verify(Theme.contrast(Theme.primary, Theme.m3onPrimary) >= 4.5, name)
            verify(Theme.contrast(Theme.primaryContainer, Theme.m3onPrimaryContainer) >= 4.5, name)
        }
    }

    function test_accent_scope() {
        UiPrefs.set("accent", "sheet")
        verify(!Theme.followsCover)
        Nav.nowPlaying = true
        verify(Theme.followsCover)
        UiPrefs.set("accent", "off")
        verify(!Theme.followsCover)
    }

    Component {
        id: sample
        AppText {
            text: "-0:59"
            font.pixelSize: Theme.font.small
            font.features: { "tnum": 1 }
        }
    }
    function test_text_keeps_its_font_across_styles() {
        Theme.forced = "kopuz"
        const label = createTemporaryObject(sample, this)
        for (const style of ["material", "kopuz", "material"]) {
            Theme.forced = style
            tryVerify(() => Math.abs(label.font.letterSpacing - (style === "material" ? 0.4 : 0)) < 0.02)
            compare(label.font.family, Theme.interfaceFont)
            compare(label.font.pixelSize, Theme.font.small)
        }
    }
    function test_material_scales() {
        Store.configView = { config: {} }
        Desktop.hints = { session: "KDE", pixels: 14 }
        Theme.forced = "material"
        const radii = [Theme.rounding.small, Theme.rounding.normal, Theme.rounding.large, Theme.rounding.extraLarge, Theme.paneRadius]
        for (const radius of radii)
            verify([4, 8, 12, 16, 20, 28, 32, 48].includes(radius), radius)
        compare([Theme.font.small, Theme.font.smaller, Theme.font.normal, Theme.font.larger, Theme.font.title,
            Theme.font.dialog, Theme.font.headline, Theme.font.display], [12, 12, 14, 16, 22, 24, 28, 36])
        compare([Theme.anim.fastSpatial, Theme.anim.defaultSpatial, Theme.anim.slowSpatial], [350, 500, 650])
        compare(Theme.scrimOpacity, 0.32)
        compare(Theme.weighted(Font.ExtraBold, Theme.font.headline), Font.Medium)
        compare(Theme.weighted(Font.Bold, Theme.font.normal), Font.Bold)
        compare([Theme.pressedCorner(40), Theme.selectedCorner(40), Theme.pressedCorner(56), Theme.selectedCorner(56)], [8, 12, 12, 16])
    }
    function test_default_palette_hierarchy_and_reduced_spectrum() {
        compare(Palettes.named["default"].bg, "#111113")
        compare(Palettes.named["default"].raised, "#18181b")
        compare(Palettes.named["default"].surface, "#52525b")
        compare(Palettes.named["default"].text, "#f4f4f5")
        compare(Palettes.named["default"]["text-muted"], "#a1a1aa")
        compare(Palettes.named["amoled"].bg, "#000000")
        compare(UiPrefs.defaults.backdrop, "solid")
        Theme.forced = "kopuz"
        compare(Theme.playerHeight, 84)
        const scheme = Theme.kopuzScheme(Palettes.named["default"])
        verify(Qt.color(scheme.surfaceContainer).hslLightness > Qt.color(scheme.surfaceContainerLow).hslLightness)
        verify(Qt.color(scheme.surfaceContainerHigh).hslLightness > Qt.color(scheme.surfaceContainer).hslLightness)
        UiPrefs.set("motion", "full")
        compare(Spectrum.fps, 45)
        UiPrefs.set("motion", "reduced")
        compare(Spectrum.fps, 24)
    }
}
