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
}
