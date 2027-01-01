import QtQuick
import QtTest
import Kopuz

TestCase {
    id: test
    name: "PaneLayout"
    when: windowShown
    Component { id: shell; Main {} }

    function init() {
        Daemon.page = "nosetup,nav:top,library:songs"
        Nav.pane = ""
        Nav.sidebarHidden = false
        Store.setMaterialTopBar(false)
        Store.configView = { config: { reduceAnimations: true } }
        Store.playlists = [{ id: "p", name: "Weekend mix" }]
        UiPrefs.load([])
        UiPrefs.set("panelSide", "right")
    }

    function cleanup() {
        Store.setMaterialTopBar(false)
        Nav.sidebarHidden = false
        Theme.forced = ""
        Store.configView = {}
        Store.playlists = []
        UiPrefs.load([])
        Nav.pane = ""
        Api.waiting = []
        Daemon.page = ""
    }

    function test_queueAtStartup_data() { return test_supportingPane_data() }

    function test_queueAtStartup(data) {
        failOnWarning(/Radius .*cannot be less than 0/)
        Theme.forced = data.tag
        Store.configView = { config: {} }
        Daemon.page = "nosetup,nav:top,minimum,library:songs,queue"
        UiPrefs.set("panelSide", "left")
        const view = createTemporaryObject(shell, test)
        const root = view.contentItem
        const page = findChild(root, "pageSurface")
        const queue = findChild(root, "dockSurface.queue")
        tryVerify(() => !findChild(root, "playlistPanel").visible && queue.visible)
        tryVerify(() => queue.mapToItem(root, queue.width, 0).x === view.width - (Theme.material ? Theme.paneGap : 0))
        compare(view.width, view.minimumWidth)
        verify(queue.visible && queue.width >= 300)
        verify(!page.visible || page.width >= Theme.minimumPageWidth)
        Nav.pane = ""
        tryVerify(() => !queue.visible && page.visible && page.width >= Theme.minimumPageWidth)
    }

    function test_sideSwap() {
        const view = createTemporaryObject(shell, test)
        const queue = findChild(view.contentItem, "dockSurface.queue")
        UiPrefs.set("queueSide", "left")
        Nav.pane = "queue"
        tryVerify(() => queue.visible && queue.width >= 280)
        Nav.nowPlaying = true
        wait(50)
        Nav.nowPlaying = false
        tryCompare(Nav, "floatingInset", 0)
    }

    function test_supportingPane_data() {
        return [{ tag: "kopuz" }, { tag: "material" }]
    }

    function test_emptyLibrary_data() { return test_supportingPane_data() }

    function test_emptyLibrary(data) {
        Theme.forced = data.tag
        Store.playlists = []
        Daemon.page = "nosetup,settings:general,nav:" + (Theme.material ? "left" : "top")
        const view = createTemporaryObject(shell, test)
        const page = findChild(view.contentItem, "pageSurface")
        const rail = findChild(view.contentItem, "navigationRail")
        for (const width of [760, 1280, 1600]) {
            view.width = width
            verify(!view.libraryVisible)
            const button = findChild(view.contentItem, "libraryToggle")
            verify(button && button.visible)
            tryVerify(() => page.width >= width - (Theme.material ? rail.width + Theme.paneGap * 3
                : button.width + Theme.spacing.small * 2))
            view.toggleLibrary()
            tryVerify(() => findChild(view.contentItem, "libraryPopup").visible)
            view.toggleLibrary()
        }
        Store.playlists = [{ id: "p", name: "Weekend mix" }]
        tryVerify(() => view.libraryVisible)
        verify(findChild(view.contentItem, "playlistPanel").visible)
    }

    function test_sidebarModes_data() {
        return [{ tag: "kopuz" }, { tag: "material" }, { tag: "vaxry" }]
    }

    function test_sidebarModes(data) {
        failOnWarning(/Detected recursive rearrange/)
        Theme.forced = data.tag
        Daemon.page = "nosetup,nav:left,library:songs"
        Store.setMaterialTopBar(true)
        const view = createTemporaryObject(shell, test)
        const root = view.contentItem
        const sidebar = findChild(root, Theme.material ? "navigationRail" : "navigationSidebar")
        const panel = findChild(root, "playlistPanel")
        const button = findChild(sidebar, "libraryToggle")
        verify(!findChild(findChild(root, "kopuzToolbar"), "libraryToggle"))
        verify(!findChild(findChild(root, "materialToolbar"), "libraryToggle"))
        tryVerify(() => button.visible && button.checked && panel.visible)
        button.clicked()
        tryVerify(() => !panel.visible && !button.checked)
        UiPrefs.set("panelAlwaysVisible", true)
        const prefs = Api.waiting.pop().request.entries
        UiPrefs.load(prefs.concat([{ key: "ui.panel", value: "false" }]))
        for (const expanded of [false, true]) {
            UiPrefs.set("railExpanded", expanded)
            for (const top of [true, false]) {
                Store.setMaterialTopBar(top)
                tryVerify(() => panel.visible && !button.visible && panel.height > 0)
                tryVerify(() => panel.mapToItem(sidebar, 0, 0).y >= sidebar.height)
                tryCompare(panel, "width", sidebar.width)
                view.toggleLibrary()
                verify(view.libraryVisible)
                verify(!UiPrefs.values.panel)
            }
        }
        UiPrefs.set("panelAlwaysVisible", false)
        tryVerify(() => button.visible && !panel.visible)
        button.clicked()
        tryVerify(() => panel.visible)
        Nav.sidebarHidden = true
        Store.setMaterialTopBar(true)
        tryVerify(() => !sidebar.visible && !panel.visible)
        view.toggleLibrary()
        tryVerify(() => sidebar.visible && panel.visible)
        UiPrefs.save({ pins: false, playlists: false })
        tryVerify(() => !panel.visible && !button.visible)
    }

    function test_shortRail() {
        Theme.forced = "material"
        Daemon.page = "nosetup,minimum,nav:left,library:songs"
        const view = createTemporaryObject(shell, test)
        const rail = findChild(view.contentItem, "navigationRail")
        const panel = findChild(view.contentItem, "playlistPanel")
        const button = findChild(rail, "libraryToggle")
        tryVerify(() => button.visible && button.height > 0)
        tryVerify(() => button.mapToItem(rail, 0, button.height).y <= rail.height)
        const popup = findChild(view.contentItem, "libraryPopup")
        verify(!panel.visible && !button.checked)
        button.clicked()
        tryVerify(() => popup.visible)
        view.height = 900
        tryVerify(() => !popup.visible && panel.visible)
        verify(panel.compactRail)
        compare(panel.mapToItem(rail, panel.width / 2, 0).x, rail.width / 2)
        view.height = view.minimumHeight
        tryVerify(() => !panel.visible)
        UiPrefs.set("panelAlwaysVisible", true)
        UiPrefs.set("railExpanded", true)
        tryVerify(() => !button.visible && !panel.collapsed && panel.width >= rail.minimumExpandedWidth)
    }

    function test_popupScale_data() {
        return [{ tag: "small", scale: 80 }, { tag: "normal", scale: 100 }, { tag: "large", scale: 140 }]
    }

    function test_popupScale(data) {
        Theme.forced = "material"
        Daemon.page = "nosetup,nav:left,library:songs"
        const view = createTemporaryObject(shell, test, { width: 1400, height: 900 })
        UiPrefs.set("scale", data.scale)
        const zoom = data.scale / 100
        Nav.menuRequested([{ label: "One" }, { label: "Two" }], Qt.point(view.width - 10, view.height - 10))
        const menu = findChild(view.contentItem, "contextMenu")
        tryCompare(menu, "opened", true)
        compare(menu.scale, zoom)
        verify(menu.x + menu.width * zoom <= view.width - 8)
        verify(menu.y + menu.height * zoom <= view.height - 8)
        menu.close()
        tryVerify(() => !menu.visible)
    }

    function test_supportingPane(data) {
        Theme.forced = data.tag
        const view = createTemporaryObject(shell, test)
        const root = view.contentItem
        const library = findChild(root, "playlistPanel")
        const page = findChild(root, "pageSurface")
        function left(item) { return item.mapToItem(root, 0, 0).x }
        function aligned(item) {
            tryVerify(() => item.visible && page.visible && item.height > 0)
            tryCompare(item, "height", page.height)
            compare(item.mapToItem(root, 0, 0).y, page.mapToItem(root, 0, 0).y)
            compare(left(item) - left(page) - page.width, Theme.paneGap)
            compare(item.radius, page.radius)
            compare(item.color, page.color)
        }
        tryVerify(() => page.width > Theme.minimumPageWidth)
        aligned(library)
        if (Theme.material)
            compare(view.width - left(library) - library.width, Theme.paneGap)
        const row = findChild(library, "panelRow.0")
        compare(row.height, Theme.navRowHeight)
        verify(!findChild(library, "panelClose"))
        const toggle = findChild(library, "libraryToggle")
        verify(toggle.visible && toggle.checked)
        const initial = page.width
        toggle.clicked()
        compare(library.parent.extent, 0)
        verify(!toggle.checked)
        const tab = findChild(root, "libraryToggle")
        verify(tab.visible && !tab.checked)
        const closedWidth = initial + library.width + Theme.paneGap - tab.width - Theme.spacing.small * 2
        tryCompare(page, "width", closedWidth)
        for (const kind of ["queue", "lyrics", "panels"]) {
            Nav.pane = kind
            const pane = findChild(root, "dockSurface." + kind)
            tryVerify(() => page.width < initial)
            tryVerify(() => pane.width > 0 && pane.height === page.height)
            aligned(pane)
            Nav.pane = ""
            tryCompare(page, "width", closedWidth)
        }
        view.width = view.minimumWidth
        view.height = view.minimumHeight
        tryVerify(() => page.width < 800)
        view.toggleLibrary()
        const popup = findChild(root, "libraryPopup")
        tryVerify(() => popup.visible && popup.contentItem.item?.visible)
        tryVerify(() => !!findChild(popup.contentItem.item, "panelRow.0"))
        verify(page.width >= Theme.minimumPageWidth)
        view.toggleLibrary()
        tryVerify(() => !popup.visible)
        Nav.pane = "queue"
        const queue = findChild(root, "dockSurface.queue")
        tryVerify(() => queue.visible && queue.width >= 300)
        verify(!page.visible || page.width >= Theme.minimumPageWidth)
        Nav.pane = ""
        tryVerify(() => page.visible && page.width >= Theme.minimumPageWidth)
    }
}
