import QtQuick
import LiveDebug 1.0

// 1:1 replica of live_debug/qt_workspace.py::_TopSnapBar (Win11-style 4-group layout snap bar)
Rectangle {
    id: bar
    width: 368
    height: 68
    radius: 14
    color: Theme.glassPopup
    border.width: 1
    border.color: Theme.glassBorder
    visible: shown
    opacity: shown ? 1.0 : 0.0
    Behavior on opacity { NumberAnimation { duration: Theme.animMs; easing.type: Easing.OutCubic } }

    property bool shown: false
    property string hoverZone: ""

    readonly property var slots: [
        // Group 0: Full 1/1
        {zone: "full", x: 12, y: 10, w: 78, h: 48},
        // Group 1: Left / Right 1/2
        {zone: "left", x: 100, y: 10, w: 37.5, h: 48},
        {zone: "right", x: 140.5, y: 10, w: 37.5, h: 48},
        // Group 2: Top / Bottom 1/2
        {zone: "top", x: 188, y: 10, w: 78, h: 22.5},
        {zone: "bottom", x: 188, y: 35.5, w: 78, h: 22.5},
        // Group 3: 4 Quadrants 1/4
        {zone: "tl", x: 276, y: 10, w: 37.5, h: 22.5},
        {zone: "tr", x: 316.5, y: 10, w: 37.5, h: 22.5},
        {zone: "bl", x: 276, y: 35.5, w: 37.5, h: 22.5},
        {zone: "br", x: 316.5, y: 35.5, w: 37.5, h: 22.5}
    ]

    function zoneAt(stagePt) {
        if (!shown) return ""
        const lx = stagePt.x - x
        const ly = stagePt.y - y
        if (lx < 0 || ly < 0 || lx > width || ly > height) return ""
        for (const s of slots) {
            if (lx >= s.x - 2 && lx <= s.x + s.w + 2 && ly >= s.y - 2 && ly <= s.y + s.h + 2)
                return s.zone
        }
        return ""
    }

    Repeater {
        model: bar.slots
        Rectangle {
            required property var modelData
            readonly property bool hot: bar.hoverZone === modelData.zone
            x: modelData.x; y: modelData.y; width: modelData.w; height: modelData.h
            radius: 4
            color: hot ? Theme.withAlpha(Theme.primary, 0.85) : Theme.withAlpha(Theme.btnBg, 0.86)
            border.width: hot ? 1.5 : 1
            border.color: hot ? Theme.primary : Theme.border
            Behavior on color { ColorAnimation { duration: Theme.animations ? 90 : 0 } }
        }
    }
}
