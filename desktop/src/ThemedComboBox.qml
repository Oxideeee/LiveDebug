import QtQuick
import QtQuick.Controls
import LiveDebug 1.0

ComboBox {
    id: control
    implicitHeight: 28
    hoverEnabled: true

    delegate: ItemDelegate {
        width: control.width
        height: 30
        highlighted: control.highlightedIndex === index
        contentItem: Text {
            text: modelData
            color: highlighted ? Theme.containerText : Theme.fg
            font.pixelSize: 12
            elide: Text.ElideRight
            verticalAlignment: Text.AlignVCenter
        }
        background: Rectangle {
            radius: 6
            color: highlighted ? Theme.primaryContainer : (hovered ? Theme.hover : "transparent")
        }
    }

    indicator: Text {
        x: control.width - width - 8
        y: control.topPadding + (control.availableHeight - height) / 2
        text: "▾"
        font.pixelSize: 11
        color: control.enabled ? Theme.muted : Theme.border
    }

    contentItem: TextInput {
        leftPadding: 10
        rightPadding: 22
        text: control.editable ? control.editText : control.displayText
        readOnly: !control.editable
        font.pixelSize: 12
        color: control.enabled ? Theme.fg : Theme.muted
        selectionColor: Theme.selBg
        selectedTextColor: Theme.containerText
        verticalAlignment: Text.AlignVCenter
        selectByMouse: control.editable
        clip: true
        onTextEdited: if (control.editable) control.editText = text
    }

    background: Rectangle {
        radius: Theme.radiusPill
        color: control.down ? Theme.btnActive : (control.hovered ? Theme.hover : Theme.entryBg)
        border.width: 1
        border.color: control.activeFocus || control.popup.visible ? Theme.primary : Theme.glassBorder
        Behavior on color { ColorAnimation { duration: Theme.animMs } }
    }

    popup: Popup {
        y: control.height + 4
        width: Math.max(control.width, 130)
        implicitHeight: Math.min(260, contentItem.implicitHeight + 8)
        padding: 4
        contentItem: ListView {
            clip: true
            implicitHeight: contentHeight
            model: control.popup.visible ? control.delegateModel : null
            currentIndex: control.highlightedIndex
            ScrollIndicator.vertical: ScrollIndicator {}
        }
        background: Rectangle {
            radius: Theme.radiusMd
            color: Theme.glassPopup
            border.width: 1
            border.color: Theme.glassBorder
        }
    }
}
