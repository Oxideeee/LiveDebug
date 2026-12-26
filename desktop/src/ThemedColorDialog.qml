import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import LiveDebug 1.0

Dialog {
    id: picker
    parent: Overlay.overlay
    anchors.centerIn: parent
    modal: true
    focus: true
    title: "选择颜色"
    width: Math.min(416, (parent?.width || 448) - 32)
    height: Math.min(432, (parent?.height || 464) - 32)
    padding: 20
    header: null
    footer: null
    enter: PopupMotion {}
    exit: PopupMotion { closing: true }
    background: GlassPanel { underlay: true }
    property color selectedColor: Theme.primary
    property real hue: 0
    property real saturation: 0
    property real brightness: 1
    readonly property color sample: Qt.hsva(hue, saturation, brightness, 1)

    function pick(c) {
        const q = Qt.color(c)
        if (q.hsvHue >= 0) hue = q.hsvHue
        saturation = q.hsvSaturation
        brightness = q.hsvValue
    }
    onAboutToShow: pick(selectedColor)

    // Workspace panels own several pickers. Only allocate the controls while open.
    contentItem: Loader {
        active: picker.visible
        sourceComponent: ColumnLayout {
            spacing: 12
            Label { text: picker.title; color: Theme.fg; font.bold: true; font.pixelSize: 16 }
            RowLayout {
                Layout.fillWidth: true
                spacing: 6
                Repeater {
                    model: ["#F87171","#FFA657","#FACC15","#4ADE80","#2DD4BF","#22D3EE",
                            "#60A5FA","#818CF8","#C084FC","#F472B6","#FFFFFF","#111827"]
                    Rectangle {
                        required property string modelData
                        Layout.fillWidth: true
                        implicitHeight: 25
                        radius: 9
                        color: modelData
                        border.color: Theme.glassBorder
                        MouseArea { anchors.fill: parent; cursorShape: Qt.PointingHandCursor; onClicked: picker.pick(parent.color) }
                    }
                }
            }
            Rectangle {
                Layout.fillWidth: true
                Layout.fillHeight: true
                radius: 8
                gradient: Gradient {
                    orientation: Gradient.Horizontal
                    GradientStop { position: 0; color: "white" }
                    GradientStop { position: 1; color: Qt.hsva(picker.hue,1,1,1) }
                }
                Rectangle {
                    anchors.fill: parent
                    radius: 8
                    gradient: Gradient {
                        GradientStop { position: 0; color: "transparent" }
                        GradientStop { position: 1; color: "black" }
                    }
                }
                Rectangle {
                    width: 14; height: 14; radius: 7
                    x: picker.saturation*parent.width - 7
                    y: (1-picker.brightness)*parent.height - 7
                    color: picker.sample
                    border.color: picker.brightness > 0.72 ? "#10131A" : "white"
                    border.width: 2
                }
                MouseArea {
                    anchors.fill: parent
                    function updateSV(m) {
                        picker.saturation = Math.max(0,Math.min(1,m.x/width))
                        picker.brightness = Math.max(0,Math.min(1,1-m.y/height))
                    }
                    onPressed: m => updateSV(m)
                    onPositionChanged: m => { if (pressed) updateSV(m) }
                }
            }
            ThemedSlider {
                Layout.fillWidth: true
                from: 0; to: 1
                value: picker.hue
                onMoved: picker.hue = value
                background: Rectangle {
                    x: parent.leftPadding; width: parent.availableWidth
                    anchors.verticalCenter: parent.verticalCenter
                    height: 12; radius: 6
                    gradient: Gradient {
                        orientation: Gradient.Horizontal
                        GradientStop { position: 0; color: "red" }
                        GradientStop { position: 1/6; color: "yellow" }
                        GradientStop { position: 2/6; color: "lime" }
                        GradientStop { position: 0.5; color: "cyan" }
                        GradientStop { position: 4/6; color: "blue" }
                        GradientStop { position: 5/6; color: "magenta" }
                        GradientStop { position: 1; color: "red" }
                    }
                }
            }
            RowLayout {
                spacing: 6
                Rectangle { implicitWidth: 34; implicitHeight: 32; radius: 9; color: picker.sample; border.color: Theme.border }
                ThemedTextField {
                    id: hex
                    Layout.preferredWidth: 100
                    text: picker.sample.toString().toUpperCase()
                    validator: RegularExpressionValidator { regularExpression: /#[0-9a-fA-F]{6}/ }
                    onTextEdited: if (acceptableInput) picker.pick(text)
                    onActiveFocusChanged: if (!activeFocus) text = Qt.binding(() => picker.sample.toString().toUpperCase())
                }
                Repeater {
                    model: ["r","g","b"]
                    RowLayout {
                        required property string modelData
                        spacing: 2
                        Label { text: modelData.toUpperCase(); color: Theme.muted }
                        ThemedTextField {
                            Layout.fillWidth: true
                            leftPadding: 6; rightPadding: 4
                            validator: IntValidator { bottom: 0; top: 255 }
                            readonly property int channel: Math.round(picker.sample[modelData]*255)
                            text: String(channel)
                            onActiveFocusChanged: if (!activeFocus) text = Qt.binding(() => String(channel))
                            onTextEdited: if (acceptableInput) {
                                const c = picker.sample
                                const n = Number(text)/255
                                picker.pick(Qt.rgba(modelData==="r" ? n : c.r, modelData==="g" ? n : c.g, modelData==="b" ? n : c.b, 1))
                            }
                        }
                    }
                }
            }
            RowLayout {
                Item { Layout.fillWidth: true }
                PillButton { text: "取消"; variant: "ghost"; onClicked: picker.reject() }
                PillButton {
                    text: "确定"; variant: "primary"
                    onClicked: { picker.selectedColor = picker.sample; picker.accept() }
                }
            }
        }
    }
}
