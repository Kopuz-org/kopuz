import QtQuick
import QtTest
import Kopuz

TestCase {
    id: test
    name: "WindowTheme"
    when: windowShown
    Component { id: shell; Main { visible: false } }
    Component { id: dialog; Dialog {} }
    Component { id: menu; Menu {} }

    Component { id: dropdown; Dropdown { text: "Date added" } }
    Component { id: chip; Chip { text: "Songs" } }

    Component { id: action; TextButton { text: "Open" } }

    function test_kopuz_controls() {
        Theme.forced = "kopuz"
        const view = createTemporaryObject(shell, test, { desktopHints: { session: "GNOME" } })
        const button = createTemporaryObject(dropdown, view.contentItem)
        const tab = createTemporaryObject(chip, view.contentItem)
        compare(button.height, tab.height)
        const textButton = createTemporaryObject(action, view.contentItem)
        compare(findChild(button, "roundedDropdown").radius, Theme.rounding.normal)
        compare(findChild(textButton, "textButtonSurface").radius, Theme.rounding.normal)
        compare(createTemporaryObject(menu, view.contentItem).background.radius, 12)
        view.desktopHints = { session: "KDE" }
        compare(findChild(button, "roundedDropdown").radius, Theme.rounding.normal)
        Theme.forced = "material"
        tryVerify(() => !findChild(button, "roundedDropdown"))
        tryCompare(findChild(textButton, "textButtonSurface"), "radius", textButton.height / 2)
        Theme.forced = "kopuz"
    }

    function test_a_tile_keeps_its_size() {
        Daemon.page = "nosetup"
        const view = createTemporaryObject(shell, test, { width: 1260, height: 900 })
        const saved = { key: "window", value: JSON.stringify({ x: 0, y: 0, width: 800, height: 600, maximized: true }) }
        view.tiled = true
        view.restoreGeometry(saved)
        compare(view.width, 1260)
        compare(view.height, 900)
        compare(view.normalGeometry.width, 800)
        view.tiled = false
        view.restoreGeometry({ key: "window", value: JSON.stringify({ x: 0, y: 0, width: 800, height: 600 }) })
        compare(view.width, 800)
    }

    function test_button_layout() {
        Daemon.page = "nosetup"
        const view = createTemporaryObject(shell, test, { desktopHints: { session: "GNOME" } })
        const root = view.contentItem
        verify(!!findChild(root, "window.close"))
        verify(!findChild(root, "window.minimize"))
        for (const style of ["kopuz", "material"]) {
            Theme.forced = style
            Daemon.portal = JSON.stringify({ "button-layout": "close,minimize:maximize",
                "action-double-click-titlebar": "minimize" })
            compare(Desktop.doubleClick, "minimize")
            const close = findChild(root, "window.close")
            const minimize = findChild(root, "window.minimize")
            const maximize = findChild(root, "window.maximize")
            verify(!!close && !!minimize && !!maximize)
            verify(!close.closeHover)
            close.down = true
            verify(close.closeHover)
            compare(close.background.children[0].color, Theme.errorFill)
            close.down = false
            verify(!close.closeHover)
            compare(close.parent, minimize.parent)
            verify(close.parent !== maximize.parent)
            compare(close.symbol, "window-close-symbolic")
            compare(maximize.symbol, "window-maximize-symbolic")
            for (const button of [close, minimize, maximize]) {
                compare(button.icon.name, "")
                verify(button.icon.source.toString().endsWith("/" + button.symbol + ".png"))
                compare(button.icon.width, 16)
            }
            const fixture = close.icon.source.toString()
            view.desktopHints = { session: "GNOME", windowIcons: { [maximize.symbol]: fixture } }
            compare(maximize.icon.source.toString(), fixture)
            view.desktopHints = { session: "GNOME" }
            Daemon.portal = JSON.stringify({ "button-layout": "close,minimize,maximize:appmenu" })
            compare(findChild(root, "window.maximize").parent, findChild(root, "window.close").parent)
        }
    }

    function test_gnome_rtl_buttons() {
        Daemon.connected = true
        Daemon.page = "nosetup,nav:left,home"
        Daemon.portal = JSON.stringify({ "button-layout": "appmenu:minimize,maximize,close" })
        const view = createTemporaryObject(shell, test, { visible: true, width: 1000, desktopHints: { session: "GNOME" } })
        const root = view.contentItem
        try {
            for (const style of ["kopuz", "material"]) {
                Theme.forced = style
                for (const language of ["en", "ar"]) {
                    Store.configView = { config: { language, reduceAnimations: true } }
                    const close = findChild(root, "window.close")
                    const minimize = findChild(root, "window.minimize")
                    tryVerify(() => close.visible && close.width > 0)
                    const rtl = language === "ar"
                    tryVerify(() => (close.mapToItem(root, 0, 0).x < root.width / 2) === rtl, 2000, style + " " + language)
                    const order = minimize.mapToItem(root, 0, 0).x - close.mapToItem(root, 0, 0).x
                    verify(rtl ? order > 0 : order < 0, style + " " + language)
                }
            }
        } finally {
            Store.configView = { config: { language: "en" } }
            Daemon.portal = ""
        }
    }

    function test_plasma_custom_frame() {
        Daemon.connected = true
        Daemon.page = "nosetup,nav:left,home"
        Theme.forced = "material"
        UiPrefs.load([{ key: "ui.automaticFrame", value: "false" }])
        Store.configView = { config: { titlebarMode: "TITLEBAR_MODE_SYSTEM" } }
        const view = createTemporaryObject(shell, test, { visible: true, desktopHints: { session: "KDE" } })
        const root = view.contentItem
        const close = findChild(root, "window.close")
        verify(!!close && !close.visible)
        Store.configView = { config: { titlebarMode: "TITLEBAR_MODE_CUSTOM" } }
        tryVerify(() => close.visible && close.width > 0)
        for (const action of ["minimize", "maximize", "close"]) {
            const button = findChild(root, "window." + action)
            compare(button.symbol, "window-" + action)
            verify(button.icon.source.toString().endsWith("/breeze/window-" + action + ".png"))
            tryVerify(() => {
                const pos = button.mapToItem(root, 0, 0)
                if (pos.x < 0 || pos.x + button.width > root.width)
                    return false
                const image = grabImage(root)
                const paper = image.pixel(pos.x + 1, pos.y + 1)
                for (let y = 5; y < button.height - 5; ++y)
                    for (let x = 5; x < button.width - 5; ++x)
                        if (Theme.contrast(image.pixel(pos.x + x, pos.y + y), paper) >= 3)
                            return true
                return false
            }, 2000, action)
        }
        compare(Desktop.windowRadius, 5)
        view.desktopHints = { session: "KDE", kdeButtons: "XI:_AM", waylandFrame: true }
        const left = findChild(root, "window.close")
        const right = findChild(root, "window.menu")
        tryVerify(() => left.visible && right.visible)
        compare(left.parent.buttons, ["close", "minimize"])
        compare(right.parent.buttons, ["spacer", "maximize", "menu"])
        tryVerify(() => left.mapToItem(root, 0, 0).x < root.width / 2
            && right.mapToItem(root, 0, 0).x > root.width / 2)
        view.requestActivate()
        tryVerify(() => view.active)
        view.keyboardNavigation = true
        right.forceActiveFocus(Qt.TabFocusReason)
        tryVerify(() => right.activeFocus)
        keyClick(Qt.Key_Space)
        compare(Nav.menuPoint, right.mapToItem(null, 0, right.height))
        tryCompare(view, "popupOpen", true)
        keyClick(Qt.Key_Escape)
        tryCompare(view, "popupOpen", false)
        view.desktopHints = { session: "KDE", kdeButtons: "X:" }
        tryVerify(() => !findChild(root, "window.maximize"))
        compare(findChild(root, "window.close").parent.buttons, ["close"])
    }

    function test_header_is_painted() {
        Daemon.connected = true
        Daemon.page = "nosetup,nav:top,home"
        Theme.forced = "kopuz"
        const view = createTemporaryObject(shell, test, { visible: true })
        const bar = findChild(view.contentItem, "kopuzToolbar")
        tryVerify(() => bar.visible && bar.height > 0)
        waitForRendering(bar)
        const image = grabImage(view.contentItem)
        const background = image.pixel(0, 0)
        for (let y = 8; y < bar.height - 8; y += 2)
            for (let x = 10; x < bar.width; x += 2)
                if (Theme.contrast(image.pixel(x, y), background) >= 3)
                    return
        fail("The header background covers every control")
    }

    function test_surfaces_data() {
        const cases = []
        for (const style of ["kopuz", "material"])
            for (const mode of ["light", "dark", "system"])
                for (const system of ["light", "dark"])
                    cases.push({ tag: [style, mode, system].join("-"), style, mode, system })
        return cases
    }

    function checkSurface(surface, dark) {
        verify(!!surface)
        const fill = surface.color
        verify(!!fill && fill.a === 1, surface.objectName + " must paint its own background")
        const luminance = Theme.contrast(fill, "black") * 0.05 - 0.05
        compare(luminance < 0.5, dark, surface.objectName + " " + fill)
        verify(Theme.contrast(Theme.m3onSurface, fill) >= 4.5)
        verify(Theme.contrast(Theme.m3onSurfaceVariant, fill) >= 4.5)
    }

    function checkControls(item, fill, counts) {
        if (item instanceof Text && item.text) {
            verify(Theme.contrast(item.color, fill) >= 4.5, item.text + " on " + fill)
            ++counts.text
        } else if (item.iconColor !== undefined && item.connected !== undefined) {
            const ground = item.connected ? (item.checked ? Theme.primary : Theme.surfaceContainerHighest)
                : item.kind === "tonal" ? Theme.secondaryContainer : fill
            verify(Theme.contrast(item.iconColor, ground) >= 3, item.icon + " on " + ground)
            ++counts.icons
        } else if (item.ink !== undefined && item.fill !== undefined) {
            verify(Theme.contrast(item.ink, item.fill) >= 3)
            verify(Theme.contrast(item.fill, fill) >= 3)
            ++counts.icons
        }
        for (const child of item.children)
            checkControls(child, fill, counts)
    }

    function test_surfaces(data) {
        Theme.forced = ""
        Desktop.colorScheme = data.system === "dark" ? Qt.ColorScheme.Dark : Qt.ColorScheme.Light
        UiPrefs.load([{ key: "ui.appearance", value: JSON.stringify(data.mode) }])
        Store.configView = { config: { reduceAnimations: true, uiStyle: data.style === "material" ? "UI_STYLE_MATERIAL3" : "UI_STYLE_NORMAL" } }
        Store.track = { key: "music", title: "Test song", artist: "Test artist", durationMs: 180000 }
        Daemon.page = "nosetup,nav:left,library:songs"
        const view = createTemporaryObject(shell, test, { visible: true })
        verify(!!view)
        const root = view.contentItem
        const dark = (data.mode === "system" ? data.system : data.mode) === "dark"
        const material = data.style === "material"
        checkSurface(view, dark)
        compare(view.palette.window, view.color)
        verify(Theme.contrast(view.palette.buttonText, view.palette.button) >= 4.5)
        verify(Theme.contrast(view.palette.text, view.palette.base) >= 4.5)
        verify(Theme.contrast(view.palette.highlightedText, view.palette.highlight) >= 4.5)
        for (const name of ["scene", material ? "navigationRail" : "navigationSidebar", "pageSurface",
                "playlistPanel", material ? "materialToolbar" : "kopuzToolbar", "dockSurface.queue"])
            checkSurface(findChild(root, name), dark)
        checkSurface(createTemporaryObject(dialog, root).background, dark)
        checkSurface(createTemporaryObject(menu, root).background, dark)
        const bar = findChild(root, "playerLoader").item
        checkSurface(bar, dark)
        tryVerify(() => isFinite(bar.width) && bar.width > 0)
        const counts = { text: 0, icons: 0 }
        checkControls(bar, bar.color, counts)
        verify(counts.text >= 3 && counts.icons >= 5)
        Desktop.colorScheme = data.system === "dark" ? Qt.ColorScheme.Light : Qt.ColorScheme.Dark
        const after = data.mode === "system" ? !dark : dark
        checkSurface(view, after)
        checkSurface(bar, after)
        checkSurface(findChild(root, "pageSurface"), after)
        checkControls(bar, bar.color, { text: 0, icons: 0 })
    }

    function cleanup() {
        Daemon.connected = false
        Daemon.portal = ""
        Theme.forced = ""
        Desktop.colorScheme = Qt.binding(() => Qt.styleHints.colorScheme)
        UiPrefs.load([])
        Store.track = null
        Store.configView = {}
        Api.waiting = []
        Daemon.page = ""
        Nav.position = "top"
    }
}
