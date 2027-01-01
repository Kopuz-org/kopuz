import QtQuick
import QtTest
import Kopuz

TestCase {
    id: test
    name: "Connection"
    width: 760
    height: 560
    visible: true
    when: windowShown
    Component { id: panel; ConnectionState { anchors.fill: parent } }
    function init() {
        Api.waiting = []
        UiPrefs.load([])
        Store.configView = { config: { reduceAnimations: true } }
        Daemon.connected = false
        Daemon.phase = ""
        Daemon.attempt = 0
        Daemon.status = ""
        Daemon.retries = 0
    }
    function test_stalled_data() { return [{tag:"kopuz"}, {tag:"material"}] }
    function test_stalled(data) {
        Theme.forced = data.tag
        const offline = createTemporaryObject(panel, test)
        const retry = findChild(offline, "startupRetry")
        compare(offline.line, "connecting")
        verify(!retry.enabled)
        Daemon.phase = "starting"
        offline.stalled = true
        compare(offline.line, "starting")
        verify(!retry.enabled)
        for (const phase of ["daemon_older", "daemon_newer"]) {
            Daemon.phase = phase
            compare(offline.line, phase)
            verify(retry.enabled && retry.visible)
        }
        mouseClick(retry)
        compare(Daemon.retries, 1)
        Daemon.phase = "fatal"
        verify(!retry.visible)
        compare(offline.line, "daemon_unreachable")
    }
    function test_reconnect() {
        const offline = createTemporaryObject(panel, test)
        Daemon.connected = true
        verify(offline.onlineBefore)
        Nav.mini = true
        Daemon.phase = "failed"
        Daemon.attempt = 2
        Daemon.status = "Lost"
        Daemon.connected = false
        verify(!Nav.mini)
        compare(offline.line, "reconnecting_attempt")
        const retry = findChild(offline, "reconnectRetry")
        tryVerify(() => retry.visible)
        waitForRendering(offline)
        mouseClick(retry)
        compare(Daemon.retries, 1)
        Daemon.connected = true
        tryCompare(offline, "visible", false)
    }
    function test_store_disconnect_source_switch_and_config_race() {
        Store.activeSource = { id: "src-a", name: "A" }
        Store.playlists = [{ id: "pa", name: "Old" }]
        Store.playlistFolders = [{ id: "fa", name: "Folder", playlistIds: ["pa"] }]
        Store.playlistsLoaded = true
        Store.playlistSource = "src-a"
        Store.favorites = { t1: true }
        Store.favoritesSource = "src-a"
        Store.downloading = new Set(["t1"])
        Store.downloadStatuses = [{ key: "t1", state: "DOWNLOAD_ITEM_QUEUED" }]
        Store.sonicFrom = { key: "t1" }

        Store.activeSource = { id: "src-b", name: "B" }
        compare(Store.playlists.length, 0)
        compare(Store.playlistFolders.length, 0)
        compare(Object.keys(Store.favorites).length, 0)
        compare(Store.downloading.size, 0)
        compare(Store.downloadStatuses.length, 0)
        compare(Store.sonicFrom, null)

        Store.playlists = [{ id: "pb", name: "B list" }]
        Store.playlistsLoaded = true
        Store.playlistSource = "src-b"
        Store.pendingSource = "src-c"
        Store.loadPlaylists("src-c")
        Api.waiting.pop().fail({ message: "unreachable" })
        compare(Store.playlists.length, 0)
        verify(!Store.playlistsLoaded)

        Store.loadFavorites("src-b")
        const staleFav = Api.waiting.pop()
        Store.loadFavorites("src-b")
        const freshFav = Api.waiting.pop()
        freshFav.done({ refs: ["k2"] })
        staleFav.done({ refs: ["k1"] })
        verify(Store.isFavorite("k2"))
        verify(!Store.isFavorite("k1"))

        Daemon.connected = true
        Store.playing = true
        Store.anchorPlaying = true
        Store.switchingTo = "src-c"
        Store.browserSource = "src-c"
        Store.jobs = { j1: { id: "j1" } }
        Store.stopping = new Set(["j1"])
        Store.pendingConfigEdits = 2
        Daemon.connected = false
        verify(!Store.playing)
        verify(!Store.anchorPlaying)
        compare(Store.switchingTo, "")
        compare(Store.browserSource, "")
        compare(Object.keys(Store.jobs).length, 0)
        compare(Store.stopping.size, 0)
        compare(Store.pendingConfigEdits, 0)

        Api.waiting = []
        Store.configView = { config: { autoplayRadio: false, skipSponsors: false } }
        Store.writeConfig({ autoplayRadio: true })
        const firstEdit = Api.waiting.pop()
        Store.writeConfig({ skipSponsors: true })
        const secondEdit = Api.waiting.pop()
        Store.handle({ configChanged: {} })
        verify(!Api.waiting.some(call => call.name === "GetConfig"))
        firstEdit.fail({ message: "conflict" })
        verify(!Api.waiting.some(call => call.name === "GetConfig"))
        verify(Store.config.skipSponsors)
        secondEdit.done({ view: { config: { autoplayRadio: false, skipSponsors: true } }, outcomes: [{ applied: {} }] })
        verify(!Store.config.autoplayRadio && Store.config.skipSponsors)
    }
}
