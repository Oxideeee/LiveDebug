import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import LiveDebug 1.0

ColumnLayout {
    id: view
    required property var project
    signal plot(string name)
    spacing: 10

    RowLayout {
        Layout.fillWidth: true
        Label {
            Layout.fillWidth: true
            text: "通道列表 · " + list.count
            color: Theme.fg
            font.bold: true
            elide: Text.ElideRight
        }
        PillButton {
            objectName: "addMathChannel"
            text: "+ 新建通道"
            compact: true
            variant: "primary"
            onClicked: view.project.showMath("", [], true)
        }
    }
    ListView {
        id: list
        Layout.fillWidth: true
        Layout.fillHeight: true
        clip: true
        spacing: 8
        model: view.project.mathRows
        ScrollBar.vertical: ScrollBar {}
        Label {
            anchors.centerIn: parent
            width: parent.width
            horizontalAlignment: Text.AlignHCenter
            wrapMode: Text.Wrap
            visible: !list.count
            text: "从变量栏拖入输入，或点击「新建通道」"
            color: Theme.muted
        }
        delegate: Rectangle {
            id: card
            required property var modelData
            width: list.width - 10
            height: content.implicitHeight + 20
            radius: 12
            color: Theme.glassCard
            border.color: Theme.glassBorder
            ColumnLayout {
                id: content
                anchors { left: parent.left; right: parent.right; top: parent.top; margins: 10 }
                spacing: 5
                RowLayout {
                    Rectangle { width: 9; height: 9; radius: 5; color: card.modelData.color || Theme.primary }
                    Label {
                        Layout.fillWidth: true
                        text: card.modelData.name
                        textFormat: Text.PlainText
                        font.bold: true
                        color: Theme.fg
                        elide: Text.ElideMiddle
                    }
                    Label {
                        objectName: "mathReading"
                        Layout.maximumWidth: card.width * 0.6
                        elide: Text.ElideRight
                        color: Theme.primary
                        textFormat: Text.PlainText
                        text: {
                            if (!view.visible || !view.project.analysisReady) return "—"
                            const frame = view.project.slowTick
                            const i = view.project.names.indexOf(card.modelData.name)
                            const value = i < 0 ? NaN : view.project.recording.at(i, view.project.fraction)
                            return isFinite(value) ? view.project.numberText(value) + (card.modelData.unit ? " " + card.modelData.unit : "") : "—"
                        }
                    }
                }
                Label {
                    Layout.fillWidth: true
                    text: card.modelData.expr
                    textFormat: Text.PlainText
                    wrapMode: Text.WrapAnywhere
                    color: Theme.fg
                }
                Label {
                    Layout.fillWidth: true
                    visible: text.length > 0
                    text: card.modelData.inputs.map((n,i) => String.fromCharCode(65+i)+" = "+n).join("    ")
                    textFormat: Text.PlainText
                    wrapMode: Text.WrapAnywhere
                    color: Theme.muted
                }
                Flow {
                    Layout.fillWidth: true
                    spacing: 6
                    PillButton {
                        objectName: "editMathChannel"
                        compact: true; text: "编辑"
                        onClicked: view.project.showMath(card.modelData.name, [], true)
                    }
                    PillButton {
                        objectName: "plotMathChannel"
                        compact: true; text: "绘图"
                        onClicked: view.plot(card.modelData.name)
                    }
                    PillButton {
                        objectName: "triggerMathChannel"
                        compact: true; text: "设为触发源"
                        onClicked: view.project.showTrigger(card.modelData.name)
                    }
                }
            }
        }
    }
}
