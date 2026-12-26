import QtQuick
import QtQuick.Controls
import LiveDebug 1.0

ComboBox {
    id: control
    implicitHeight: 28
    hoverEnabled: true
    property real popupMinWidth: 0
    signal committed(string value)
    onActivated: i => committed(textAt(i))

    delegate: ItemDelegate {
        width: ListView.view ? ListView.view.width : control.width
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

    contentItem: Item {
        implicitHeight: 24
        Text {
            visible: !control.editable
            anchors { fill: parent; leftMargin: 10; rightMargin: 22 }
            text: control.displayText
            font.pixelSize: 12
            color: control.enabled ? Theme.fg : Theme.muted
            verticalAlignment: Text.AlignVCenter
            elide: Text.ElideRight
        }
        TextInput {
            id: editableField
            visible: control.editable
            enabled: control.editable
            anchors { fill: parent; leftMargin: 10; rightMargin: 22 }
            text: control.editText
            font.pixelSize: 12
            color: control.enabled ? Theme.fg : Theme.muted
            selectionColor: Theme.selBg
            selectedTextColor: Theme.containerText
            verticalAlignment: Text.AlignVCenter
            selectByMouse: true
            clip: true
            onTextEdited: control.editText = text
            onEditingFinished: {
                if (control.editable) control.committed(text)
            }
            Keys.onReturnPressed: {
                control.editText = text
                control.accepted()
                control.committed(text)
            }
            Keys.onEnterPressed: {
                control.editText = text
                control.accepted()
                control.committed(text)
            }
        }
    }

    background: Rectangle {
        radius: Theme.radiusPill
        color: control.down ? Theme.btnActive : (control.hovered ? Theme.hover : Theme.entryBg)
        border.width: 1
        border.color: control.activeFocus || control.popup.visible ? Theme.primary : Theme.glassBorder
        Behavior on color { ColorAnimation { duration: Theme.microAnimMs } }
    }

    popup: Popup {
        enter: PopupMotion { compact: true }
        exit: PopupMotion { compact: true; closing: true }
        y: control.height + 4
        x: Math.min(0, control.width - width)
        width: Math.max(control.width, control.popupMinWidth)
        implicitHeight: Math.min(260, contentItem.implicitHeight + 8)
        padding: 4
        margins: 6
        contentItem: ListView {
            clip: true
            implicitHeight: contentHeight
            model: control.popup.visible ? control.delegateModel : null
            currentIndex: control.highlightedIndex
            ScrollIndicator.vertical: ScrollIndicator {}
        }
        background: GlassPanel {
            radius: Theme.radiusMd
            underlay: true
            border.width: 1
            border.color: Theme.glassBorder
        }
    }
}
