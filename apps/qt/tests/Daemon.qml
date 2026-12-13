pragma Singleton
import QtQuick

// With no endpoint, Api.waiting captures the requests without touching a running daemon.
QtObject {
    property string base: ""
    property bool connected: false
    signal received(string json)
    function t(key, args) { return key }
    function setLanguage(language) {}
    function languages() { return '[["en","English"]]' }
}
