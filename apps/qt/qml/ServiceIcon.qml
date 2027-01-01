import QtQuick

Icon {
    property var source: null
    size: 22
    name: Api.glyph(source, "library")
    svgPath: source && source.kind === "ICON_KIND_SVG" && source.value ? source.value : Icons.paths[name] || ""
}
