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
        Store.configView = { config: { reduceAnimations: true } }
        Store.playlists = [{ id: "p", name: "Weekend mix" }]
        UiPrefs.load([])
        UiPrefs.set("panelSide", "right")
    }

    function cleanup() {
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
        Daemon.page = "nosetup,minimum,library:songs,queue"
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
            tryVerify(() => page.width >= width - (Theme.material ? rail.width + Theme.paneGap * 2 : 0))
            view.toggleLibrary()
            tryVerify(() => findChild(view.contentItem, "libraryPopup").visible)
            view.toggleLibrary()
        }
        Store.playlists = [{ id: "p", name: "Weekend mix" }]
        tryVerify(() => view.libraryVisible)
        verify(findChild(view.contentItem, "playlistPanel").visible)
    }

    function test_supportingPane(data) {
        Theme.forced = data.tag
        if (Theme.material) Daemon.page = "nosetup,nav:left,library:songs"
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
        if (Theme.material) {
            const rail = findChild(root, "navigationRail")
            compare(left(page) - rail.width, Theme.paneGap)
            compare(view.width - left(library) - library.width, Theme.paneGap)
        }
        const row = findChild(library, "panelRow.0")
        compare(row.height, Theme.navRowHeight)
        verify(!findChild(library, "panelClose"))
        const toggle = findChild(findChild(root, Theme.material ? "navigationRail" : "kopuzToolbar"), "libraryToggle")
        verify(toggle.visible && toggle.checked)
        const initial = page.width
        toggle.clicked()
        compare(library.parent.extent, 0)
        verify(!toggle.checked)
        tryCompare(page, "width", initial + library.width + Theme.paneGap)
        for (const kind of ["queue", "lyrics", "panels"]) {
            Nav.pane = kind
            const pane = findChild(root, "dockSurface." + kind)
            tryVerify(() => page.width < initial)
            tryVerify(() => pane.width > 0 && pane.height === page.height)
            aligned(pane)
            Nav.pane = ""
            tryCompare(page, "width", initial + library.width + Theme.paneGap)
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
