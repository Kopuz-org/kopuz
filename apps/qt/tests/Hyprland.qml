pragma Singleton
import QtQuick

QtObject {
    property bool available: false
    function bindShortcuts(bindings) {}
    readonly property int rounding: 8
    readonly property string accent: ""
}
