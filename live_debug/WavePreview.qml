import QtQuick
import QtQuick.Controls
import QtQuick.Layouts

ApplicationWindow {
    id: root
    required property var trace
    required property string caption
    width: 960
    height: 540
    visible: true
    title: "LiveDebug · Qt Quick"
    color: "#101620"
    ColumnLayout {
        anchors.fill: parent
        anchors.margins: 20
        spacing: 14
        RowLayout {
            Label { text: root.caption; color: "#c9d9ed"; Layout.fillWidth: true }
            Label { text: zoom.value + "×"; color: "#62dfce" }
            Slider { id: zoom; from: 1; to: 32; stepSize: 1; onValueChanged: plot.requestPaint() }
            Button { text: "1×"; onClicked: { zoom.value = 1; pan.value = 0 } }
        }
        Canvas {
            id: plot
            objectName: "wave"
            Layout.fillHeight: true
            Layout.fillWidth: true
            onPaint: {
                const ctx = getContext("2d")
                ctx.fillStyle = "#172231"
                ctx.fillRect(0, 0, width, height)
                ctx.strokeStyle = "#28394c"
                ctx.lineWidth = 1
                ctx.beginPath()
                for (let i = 1; i < 10; ++i) {
                    ctx.moveTo(width*i/10, 0)
                    ctx.lineTo(width*i/10, height)
                    ctx.moveTo(0, height*i/10)
                    ctx.lineTo(width, height*i/10)
                }
                ctx.stroke()
                const p = root.trace.points(Math.floor(width), zoom.value, pan.value)
                ctx.beginPath()
                ctx.strokeStyle = "#62dfce"
                ctx.lineWidth = 1.6
                for (let j = 0; j < p.length; j += 2) {
                    const x = width*p[j], y = height*(0.94-0.88*p[j+1])
                    if (!j) ctx.moveTo(x, y)
                    ctx.lineTo(x+0.01, y)
                }
                ctx.stroke()
            }
        }
        Slider {
            id: pan
            Layout.fillWidth: true
            enabled: zoom.value > 1
            onValueChanged: plot.requestPaint()
        }
    }
}
