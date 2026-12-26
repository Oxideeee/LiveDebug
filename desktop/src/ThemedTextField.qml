import QtQuick
import QtQuick.Controls
import LiveDebug 1.0

TextField {
    id: control
    implicitHeight: 30
    leftPadding: 12
    rightPadding: 12
    color: Theme.fg
    placeholderTextColor: Theme.muted
    selectionColor: Theme.primaryContainer
    selectedTextColor: Theme.containerText
    font.pixelSize: 12
    selectByMouse: true

    background: Rectangle {
        radius: Theme.radiusPill
        color: Theme.entryBg
        border.width: 1
        border.color: control.activeFocus ? Theme.primary : Theme.glassBorder
        Behavior on border.color { ColorAnimation { duration: Theme.microAnimMs } }
    }
}
