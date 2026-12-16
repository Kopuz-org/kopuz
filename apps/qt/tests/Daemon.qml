pragma Singleton
import QtQuick

// With no endpoint, Api.waiting captures the requests without touching a running daemon.
QtObject {
    function copperPalette() { return '{"light":{"surface":"#fff7f2"},"dark":{"surface":"#1c1510"}}' }
    function defaultPalettePath() { return "/test/matugen.json" }
    property string liveJson: "null"
    function livePalette(path) { return liveJson }
    property string page: ""
    property string status: ""
    property string base: ""
    property bool connected: false
    signal received(string json)
    signal trayAction(string action)
    property string trayMenu: ""
    function updateTray(json) { trayMenu = json; return !!json }
    function t(key, args) { return key }
    function exportImage(bytes, path) { return true }
    function setLanguage(language) {}
    function languages() { return '[["en","English"]]' }
}
