import QtQuick
import QtTest
import Kopuz

TestCase {
    id: test
    name: "Status"
    width: 760
    height: 560
    visible: true
    when: windowShown
    Component { id: strips; StatusBanner { width: test.width } }
    Component { id: tips; FirstTips {} }
    SignalSpy { id: restart; target: Store; signalName: "restartRequested" }
    readonly property var release: ({ version: "2", releaseUrl: "https://example.com", installable: true })
    function init() {
        UiPrefs.load([])
        Store.configView = { config: { autoCheckUpdates: true, reduceAnimations: true } }
        Store.update = {}
        Store.updateRequested = false
        Store.jobs = {}
        Store.stopping = new Set()
        Store.showError(null)
        Store.network = {}
        Api.waiting = []
        restart.clear()
    }
    function test_stack_data() { return [{tag:"kopuz"}, {tag:"material"}] }
    function test_stack(data) {
        Theme.forced = data.tag
        const pane = createTemporaryObject(strips, test)
        const update = findChild(pane, "updateStrip")
        const network = findChild(pane, "networkStrip")
        const scan = findChild(pane, "scanStrip")
        const error = findChild(pane, "playbackStrip")
        Store.update = { available: release }
        Store.network = { leftSource: "a" }
        Store.handle({jobProgress:{id:"s",kind:"JOB_KIND_SCAN",current:10,total:20}})
        Store.showError({message:"Refused"})
        tryVerify(() => update.visible && network.visible && scan.visible && error.visible)
        tryVerify(() => update.y < network.y && network.y < scan.y && scan.y < error.y)
        pane.room = 10
        const summary = findChild(pane, "summaryStrip")
        verify(summary.visible && summary.danger)
        summary.run()
        const popup = findChild(pane, "statusDetails")
        tryCompare(popup, "opened", true)
        verify(update.visible && error.visible)
        pane.room = Infinity
        tryCompare(popup, "visible", false)
        compare(scan.fraction, 0.5)
        scan.run()
        verify(scan.busy)
        compare(Api.waiting.pop().request, { id: "s" })
        Store.handle({jobFinished:{id:"s",kind:"JOB_KIND_SCAN",ok:true}})
        verify(!scan.visible && !Store.stopping.size)
        error.dismissed()
        Store.showError({message:"Refused"})
        verify(!error.visible)
        Store.showError(null)
        Store.showError({message:"Refused"})
        verify(error.visible)
        network.dismissed()
        verify(!network.visible)
        Store.network = { internetDown: true }
        verify(network.visible)
        update.dismissed()
        verify(!update.visible)
        Store.update = { available: { version: "3" } }
        verify(update.visible)
    }
    function test_requestedRestartOnly() {
        const pane = createTemporaryObject(strips, test)
        const update = findChild(pane, "updateStrip")
        Store.update = { ready: "2" }
        compare(restart.count, 0)
        Store.update = { failed: release }
        compare(update.action, "update_retry")
        compare(update.url, release.releaseUrl)
        update.run()
        compare(Api.waiting.pop().request, { appPid: 4123 })
        Store.configView = { config: {} }
        verify(!update.visible)
        Store.update = { downloading: { version: "2" } }
        tryVerify(() => update.visible)
        Store.update = { ready: "2" }
        compare(update.message, "update_restarting")
        compare(restart.count, 1)
    }
    Component { id: library; LibraryPage { width: 630; height: 306 } }
    function test_shortLibrary_data() { return [{tag:"kopuz"}, {tag:"material"}] }
    function test_shortLibrary(data) {
        Theme.forced = data.tag
        Nav.libraryTab = "songs"
        Nav.libraryFilters = {}
        const page = createTemporaryObject(library, test)
        const popup = findChild(page, "compactFilters")
        tryVerify(() => page.view.height > Theme.toolbarButton * 2)
        Nav.focusLibraryFilter()
        tryCompare(popup, "opened", true)
        const field = findChild(popup.contentItem, "libraryFilter")
        field.text = "Band"
        tryCompare(page, "search", "Band")
        page.height = 600
        tryCompare(popup, "visible", false)
        compare(findChild(page, "libraryFilter").text, "Band")
    }
    function test_tips() {
        UiPrefs.set("shortcuts", { "app.palette": ["Ctrl+G"] })
        const card = createTemporaryObject(tips, test)
        compare(card.shortcut, Commands.keyLabel("Ctrl+G"))
        mouseClick(findChild(card, "closeTips"))
        verify(UiPrefs.values.tipsClosed)
        compare(Api.waiting.pop().request.entries[0].key, "ui.tipsClosed")
    }
}
