import QtQuick
import QtQuick.Controls
import LiveDebug 1.0

MenuItem {
    id: item
    implicitWidth: Math.max(188, contentRow.implicitWidth + 28)
    implicitHeight: visible ? 30 : 0
    height: visible ? 30 : 0
    topInset: 0
    bottomInset: 0
    topPadding: visible ? 4 : 0
    bottomPadding: visible ? 4 : 0
    leftPadding: 10
    rightPadding: 10
    hoverEnabled: true

    arrow: Text {
        x: item.width - width - 10
        y: (item.height - height) / 2
        visible: item.visible && !!item.subMenu
        text: "▸"
        color: item.highlighted ? Theme.containerText : Theme.muted
        font.pixelSize: 11
    }

    indicator: Item {
        x: 10
        y: (item.height - height) / 2
        width: 14; height: item.visible ? 14 : 0
        visible: item.visible && item.checkable
        Rectangle {
            anchors.fill: parent
            radius: 4
            color: item.checked ? Theme.primary : "transparent"
            border.width: 1.5
            border.color: item.checked ? Theme.primary : Theme.muted
            Text {
                anchors.centerIn: parent
                visible: item.checked
                text: "✓"
                color: Theme.primaryText
                font.pixelSize: 10
                font.bold: true
            }
        }
    }

    contentItem: Item {
        id: contentRow
        implicitWidth: lbl.implicitWidth + (item.checkable ? 22 : 4) + (item.subMenu ? 18 : 0)
        implicitHeight: item.visible ? lbl.implicitHeight : 0
        Text {
            id: lbl
            visible: item.visible
            x: item.checkable ? 22 : 2
            anchors.verticalCenter: parent.verticalCenter
            text: item.text
            font.pixelSize: 12
            color: !item.enabled ? Theme.withAlpha(Theme.muted, 0.55)
                 : item.highlighted ? Theme.containerText
                 : Theme.fg
            elide: Text.ElideRight
        }
    }

    background: Rectangle {
        implicitHeight: item.visible ? 30 : 0
        radius: 7
        color: item.highlighted && item.enabled ? Theme.selBg : "transparent"
    }
}
