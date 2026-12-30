import QtQuick
import QtTest
import Kopuz

TestCase {
    id: test
    name: "LogConsent"
    width: 900
    height: 700
    visible: true
    when: windowShown
    Component { id: consent; LogConsent {} }

    function init() {
        Store.configView = {}
        Store.pendingConfigEdits = 0
        Nav.openPopups = 0
        Api.waiting = []
    }
    function config(values) { return { config: Object.assign({ reduceAnimations: true }, values) } }
    function show() {
        const dialog = createTemporaryObject(consent, test, { ready: true })
        verify(!dialog.opened, "settings have not loaded")
        Store.configView = config({})
        tryCompare(dialog, "opened", true)
        return dialog
    }

    function test_answer_data() { return [{ tag: "Decline", on: false }, { tag: "Accept", on: true }] }
    function test_answer(data) {
        const dialog = show()
        keyClick(Qt.Key_Escape)
        verify(dialog.opened)
        mouseClick(findChild(dialog.contentItem, "logConsent" + data.tag))
        tryCompare(dialog, "visible", false)
        const call = Api.waiting.pop()
        compare(call.request.edits, [{ logCollectionEnabled: { value: data.on } }])
        call.done({ view: config({ logCollectionEnabled: data.on }), outcomes: [{ applied: {} }] })
        verify(!dialog.visible)
    }
    function test_failed_save_asks_again() {
        const dialog = show()
        mouseClick(findChild(dialog.contentItem, "logConsentDecline"))
        tryCompare(dialog, "visible", false)
        Api.waiting.pop().fail({ message: "Refused" })
        Store.configView = config({})
        tryCompare(dialog, "opened", true)
    }
    function test_not_asked_data() {
        return [
            { tag: "declined", view: config({ logCollectionEnabled: false }), ready: true },
            { tag: "accepted", view: config({ logCollectionEnabled: true }), ready: true },
            { tag: "locked", view: Object.assign(config({}), { locks: [{ key: "SETTING_KEY_LOG_COLLECTION_ENABLED", envVar: "X" }] }), ready: true },
            { tag: "setup", view: config({}), ready: false }
        ]
    }
    function test_not_asked(data) {
        const dialog = createTemporaryObject(consent, test, { ready: data.ready })
        Store.configView = data.view
        wait(20)
        verify(!dialog.visible)
    }
}
