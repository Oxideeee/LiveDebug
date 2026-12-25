import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import LiveDebug 1.0

// Dark Material Design 3 SpinBox with internal stacked ∧/∨ arrows and suffix (1:1 Python QSpinBox/QDoubleSpinBox)
Item {
    id: root
    property real value: 0
    property real from: 0
    property real to: 100
    property real stepSize: 1
    property int decimals: 0
    property string suffix: ""
    property bool enabledInput: true

    signal valueEdited(real newValue)

    implicitWidth: 96
    implicitHeight: 30

    function clampVal(v) {
        if (!isFinite(v)) return value
        return Math.max(from, Math.min(to, v))
    }
    function formatted(v) {
        return Number(v).toFixed(decimals) + suffix
    }
    function commitText() {
        const raw = field.text.replace(suffix, "").trim()
        const num = parseFloat(raw)
        if (isFinite(num)) {
            const next = clampVal(num)
            if (Math.abs(next - value) > 1e-9) {
                value = next
                valueEdited(value)
            } else {
                field.text = formatted(value)
            }
        } else {
            field.text = formatted(value)
        }
    }
    function stepBy(delta) {
        if (!enabledInput) return
        const next = clampVal(Number((value + delta).toFixed(Math.max(decimals, 4))))
        if (Math.abs(next - value) > 1e-9) {
            value = next
            valueEdited(value)
        }
    }

    onValueChanged: if (!field.activeFocus) field.text = formatted(value)
    Component.onCompleted: field.text = formatted(value)

    Rectangle {
        anchors.fill: parent
        radius: 8
        color: Theme.entryBg
        border.width: field.activeFocus ? 1.5 : 1
        border.color: field.activeFocus ? Theme.primary : Theme.glassBorder
    }

    TextInput {
        id: field
        anchors { left: parent.left; right: arrows.left; top: parent.top; bottom: parent.bottom; leftMargin: 8; rightMargin: 3 }
        verticalAlignment: Text.AlignVCenter
        color: root.enabledInput ? Theme.fg : Theme.muted
        selectionColor: Theme.selBg
        selectedTextColor: Theme.containerText
        font.pixelSize: 12
        selectByMouse: true
        clip: true
        enabled: root.enabledInput
        onEditingFinished: root.commitText()
        Keys.onUpPressed: root.stepBy(root.stepSize)
        Keys.onDownPressed: root.stepBy(-root.stepSize)
    }

    WheelHandler {
        enabled: root.enabledInput && field.activeFocus
        onWheel: e => root.stepBy(e.angleDelta.y > 0 ? root.stepSize : -root.stepSize)
    }

    Column {
        id: arrows
        anchors { right: parent.right; rightMargin: 4; verticalCenter: parent.verticalCenter }
        spacing: 1
        Rectangle {
            width: 18; height: 12; radius: 4
            color: upMa.containsMouse ? Theme.hover : Theme.withAlpha(Theme.btnBg, 0.7)
            Label { anchors.centerIn: parent; text: "⌃"; color: Theme.muted; font.pixelSize: 10 }
            MouseArea {
                id: upMa
                anchors.fill: parent
                hoverEnabled: true
                cursorShape: Qt.PointingHandCursor
                onClicked: root.stepBy(root.stepSize)
            }
        }
        Rectangle {
            width: 18; height: 12; radius: 4
            color: dnMa.containsMouse ? Theme.hover : Theme.withAlpha(Theme.btnBg, 0.7)
            Label { anchors.centerIn: parent; text: "⌄"; color: Theme.muted; font.pixelSize: 10 }
            MouseArea {
                id: dnMa
                anchors.fill: parent
                hoverEnabled: true
                cursorShape: Qt.PointingHandCursor
                onClicked: root.stepBy(-root.stepSize)
            }
        }
    }
}
