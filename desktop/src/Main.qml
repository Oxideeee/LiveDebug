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

    required property bool live
    property bool collecting: live
    property string failure: ""
    Timer {
        interval: 33
        running: root.collecting
        repeat: true
        onTriggered: {
            root.failure = root.recording.pump()
            rate.text = Math.round(root.recording.rate()) + " Hz"
            if (root.failure.length) root.collecting = false
            root.startTime = root.recording.start()
            root.duration = root.recording.duration()
            root.refresh()
        }
    }
    required property QtObject recording
    required property real startTime
    required property real duration
    readonly property real span: duration / zoom.value
    readonly property real leftTime: startTime + pan.value * (duration - span)
    readonly property var colors: ["#62dfce", "#ffb46a", "#b8a2ff", "#f085ad"]
    property real marker: NaN
    property int revision: 0
    function refresh() {
        for (let i = 0; i < waves.count; ++i) {
            const w = waves.itemAt(i)
            if (w && w.visible) w.select(w.channel, zoom.value, pan.value)
        }
        ++revision
    }
    function resetView() { zoom.value = 1; pan.value = 0; marker = NaN; refresh() }
    function exercise() { zoom.value = 4; pan.value = 0.5; refresh() }
    function firstSample() { return waves.itemAt(0).sample(0.5) }

    ColumnLayout {
        anchors.fill: parent
        anchors.margins: 18
        spacing: 10
        RowLayout {
            RecordButton {
                objectName: "recordButton"
                backend: root.recording
                collecting: root.collecting
                visible: root.live && root.recording.isLive()
            }
            OpenProject { objectName: "openProject"; backend: root.recording }
            Button {
                visible: root.live
                enabled: !root.failure.length
                text: root.collecting ? "停止" : "运行"
                onClicked: {
                    root.collecting = !root.collecting
                    root.recording.run(root.collecting)
                    if (root.collecting) root.resetView()
                }
            }
            Label { id: rate; visible: root.live; color: "#62dfce" }
            Label { visible: !root.live || root.width >= 850; text: "LiveDebug"; color: "#e6edf6"; font.bold: true; font.pixelSize: 19 }
            Label {
                Layout.fillWidth: true
                color: "#acbdd5"
                elide: Text.ElideRight
                text: root.failure || (isNaN(root.marker) ? "右键设置时间标记" :
                      "Δt " + (root.leftTime + pointer.mouseX / pointer.width * root.span - root.marker).toPrecision(6) + " s")
            }
            Label { text: zoom.value + "×"; color: "#c9d9ed" }
            Slider {
                id: zoom
                from: 1
                to: 128
                stepSize: 1
                Layout.preferredWidth: 130
                onMoved: root.refresh()
            }
            Button { text: "1×"; onClicked: root.resetView() }
        }
        RowLayout {
            Layout.fillHeight: true
            ColumnLayout {
                Layout.preferredWidth: 205
                Layout.maximumWidth: 205
                Label { text: "通道  ·  独立纵轴"; color: "#acbdd5" }
                Repeater {
                    id: controls
                    model: Math.min(4, root.channels.length)
                    ColumnLayout {
                        required property int index
                        readonly property int channel: selector.currentIndex
                        readonly property bool active: enabledBox.checked
                        RowLayout {
                            CheckBox {
                                id: enabledBox
                                checked: true
                                enabled: index > 0
                                onToggled: Qt.callLater(root.refresh)
                            }
                            ComboBox {
                                id: selector
                                Layout.preferredWidth: 155
                                model: root.channels
                                currentIndex: index
                                onActivated: root.refresh()
                            }
                        }
                        Label {
                            Layout.fillWidth: true
                            elide: Text.ElideRight
                            color: root.colors[index]
                            text: {
                                const w = waves.itemAt(index)
                                const tick = root.revision
                                return active && w ? w.sample(pointer.containsMouse ? pointer.mouseX / pointer.width : 0.5) : ""
                            }
                        }
                    }
                }
                Item { Layout.fillHeight: true }
            }
            ColumnLayout {
                Layout.fillWidth: true
                Rectangle {
                    Layout.fillHeight: true
                    Layout.fillWidth: true
                    color: "#172231"
                    objectName: "plot"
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
                    Repeater {
                        id: waves
                        model: controls.count
                        Wave {
                            required property int index
                            readonly property var control: controls.itemAt(index)
                            readonly property int channel: control ? control.channel : index
                            visible: control ? control.active : true
                            anchors.fill: parent
                            Component.onCompleted: {
                                attach(root.recording, root.colors[index])
                                select(channel, zoom.value, pan.value)
                            }
                        }
                    }
                    Rectangle {
                        visible: !isNaN(root.marker)
                        x: visible ? (root.marker-root.leftTime)/root.span*parent.width : 0
                        width: 1; height: parent.height
                        color: "#ffb46a"
                    }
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
                        acceptedButtons: Qt.LeftButton | Qt.RightButton
                        onPressed: event => {
                            if (event.button === Qt.RightButton) {
                                root.marker = root.leftTime + mouseX / width * root.span
                            }
                            origin = mouseX
                            startPan = pan.value
                        }
                        onPositionChanged: {
                            if ((pressedButtons & Qt.LeftButton) && zoom.value > 1) {
                                pan.value = startPan + (origin-mouseX)/width/(zoom.value-1)
                                root.refresh()
                            }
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
                RowLayout {
                    Repeater {
                        model: 3
                        Label {
                            required property int index
                            Layout.fillWidth: true
                            horizontalAlignment: [Text.AlignLeft, Text.AlignHCenter, Text.AlignRight][index]
                            color: "#acbdd5"
                            text: (root.leftTime + root.span * index / 2).toPrecision(6) + " s"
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
    }
    Component.onCompleted: {
        Theme.loadPayload(JSON.parse(recording.loadUiConfig()))
        Qt.callLater(refresh)
    }
}
