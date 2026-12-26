import QtQuick
import QtQuick.Controls
import LiveDebug 1.0

CheckBox {
    id: control
    implicitHeight: 26
    spacing: 6
    hoverEnabled: true

    indicator: Rectangle {
        implicitWidth: 16
        implicitHeight: 16
        x: control.leftPadding
        y: parent.height / 2 - height / 2
        radius: 4
        color: control.checked ? Theme.primary : Theme.entryBg
        border.width: 1
        border.color: control.checked ? Theme.primary : (control.hovered ? Theme.primary : Theme.glassBorder)
        Behavior on color { ColorAnimation { duration: Theme.microAnimMs } }

        Text {
            anchors.centerIn: parent
            visible: control.checked
            text: "✓"
            font.pixelSize: 11
            font.bold: true
            color: Theme.primaryText
        }
    }

    contentItem: Text {
        text: control.text
        font.pixelSize: 12
        color: control.enabled ? Theme.fg : Theme.muted
        verticalAlignment: Text.AlignVCenter
        leftPadding: control.indicator.width + control.spacing
    }
}
