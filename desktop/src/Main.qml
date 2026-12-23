import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import LiveDebug 1.0

ApplicationWindow {
    id: root
    required property list<string> channels
    width: 1000
    height: 600
    minimumWidth: 640
    minimumHeight: 340
    visible: true
    title: "LiveDebug · Rust / Qt Quick"
    color: "#101620"

    function refresh() {
        wave.select(channel.currentIndex, zoom.value, pan.value)
        readout.text = wave.sample(pointer.mouseX / wave.width)
    }

    ColumnLayout {
        anchors.fill: parent
        anchors.margins: 20
        spacing: 14
        RowLayout {
            Label { text: "LiveDebug"; color: "#e6edf6"; font.bold: true; font.pixelSize: 19 }
            ComboBox {
                id: channel
                Layout.preferredWidth: 180
                model: root.channels
                onActivated: root.refresh()
            }
            Label {
                id: readout
                Layout.fillWidth: true
                elide: Text.ElideRight
                color: "#c9d9ed"
                visible: pointer.containsMouse
            }
            Item { Layout.fillWidth: true; visible: !pointer.containsMouse }
            Label { text: zoom.value + "×"; color: "#c9d9ed" }
            Slider {
                id: zoom
                from: 1
                to: 128
                stepSize: 1
                Layout.preferredWidth: 130
                onMoved: root.refresh()
            }
            Button {
                text: "1×"
                onClicked: { zoom.value = 1; pan.value = 0; root.refresh() }
            }
        }
        Rectangle {
            Layout.fillHeight: true
            Layout.fillWidth: true
            color: "#172231"
            clip: true
            Repeater {
                model: 9
                Rectangle {
                    required property int index
                    width: 1; height: parent.height
                    x: parent.width*(index+1)/10
                    color: "#28394c"
                }
            }
            Repeater {
                model: 9
                Rectangle {
                    required property int index
                    height: 1; width: parent.width
                    y: parent.height*(index+1)/10
                    color: "#28394c"
                }
            }
            Wave { id: wave; anchors.fill: parent }
            Rectangle {
                visible: pointer.containsMouse
                x: pointer.mouseX
                width: 1; height: parent.height
                color: "#9cb2cc"
            }
            MouseArea {
                id: pointer
                anchors.fill: parent
                hoverEnabled: true
                property real origin
                property real startPan
                onPressed: { origin = mouseX; startPan = pan.value }
                onPositionChanged: {
                    if (pressed && zoom.value > 1) {
                        pan.value = startPan + (origin-mouseX)/width/(zoom.value-1)
                        root.refresh()
                    } else readout.text = wave.sample(mouseX/width)
                }
                onWheel: event => {
                    const x = event.x/width
                    const t = pan.value*(1-1/zoom.value) + x/zoom.value
                    zoom.value = Math.round(zoom.value*(event.angleDelta.y > 0 ? 2 : 0.5))
                    pan.value = zoom.value > 1 ? (t*zoom.value-x)/(zoom.value-1) : 0
                    root.refresh()
                }
            }
        }
        Slider {
            id: pan
            Layout.fillWidth: true
            enabled: zoom.value > 1
            onMoved: root.refresh()
        }
    }
}
