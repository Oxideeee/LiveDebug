import QtQuick
import QtQuick.Effects
import LiveDebug 1.0
import QtQuick.Controls
import QtQuick.Layouts

// 2.5 Time Machine historical review / replay bar (1:1 Python qt_app.py::_build_time_machine_bar)
Rectangle {
    id: tmBar
    required property var projectWindow
    readonly property bool expanded: projectWindow.reviewing || projectWindow.tmBarVisible
    property real tmHeight: expanded ? 44 : 0
    Behavior on tmHeight { NumberAnimation { duration: Theme.animMs; easing.type: Easing.OutCubic } }
    visible: tmHeight > 0.5
    clip: true
    Layout.fillWidth: true
    Layout.preferredHeight: tmHeight
    color: Theme.headBg
    Rectangle { anchors { left: parent.left; right: parent.right; top: parent.top } height: 1; color: Theme.border }
    readonly property color tmAccent: Theme.isDark ? "#C084FC" : "#7C3AED"
    readonly property real curTime: { if (!tmBar.visible) return 0; const _t = projectWindow.slowTick; return projectWindow.recording.start() + projectWindow.recording.duration() * projectWindow.fraction }
    readonly property real endTime: { if (!tmBar.visible) return 0; const _t = projectWindow.slowTick; return projectWindow.recording.start() + projectWindow.recording.duration() }
    RowLayout {
        anchors { fill: parent; leftMargin: 14; rightMargin: 14 }
        spacing: 8
        // LIVE / REPLAY badge
        Rectangle {
            implicitWidth: 62; implicitHeight: 24; radius: 6
            color: projectWindow.browsing ? Theme.withAlpha(tmBar.tmAccent, 0.18) : Theme.withAlpha(Theme.ok, 0.14)
            Label {
                anchors.centerIn: parent
                text: projectWindow.browsing ? "REPLAY" : "LIVE"
                color: projectWindow.browsing ? tmBar.tmAccent : Theme.ok
                font.pixelSize: 11; font.bold: true
            }
        }
        // Previous sample step (monochrome vector icon — 1:1 Python make_step_icon)
        PillButton {
            compact: true; implicitWidth: 38; implicitHeight: 28; leftPadding: 0; rightPadding: 0
            text: ""
            contentItem: Item {
                Canvas {
                    anchors.centerIn: parent; width: 12; height: 12
                    onPaint: {
                        const ctx = getContext("2d"); ctx.clearRect(0,0,12,12)
                        ctx.fillStyle = Theme.fg
                        ctx.fillRect(1.5, 2, 1.8, 8)
                        ctx.beginPath(); ctx.moveTo(10.5, 2); ctx.lineTo(10.5, 10); ctx.lineTo(4.2, 6); ctx.closePath(); ctx.fill()
                    }
                }
            }
            onClicked: projectWindow.stepReplaySample(-1)
        }
        // Play / Pause primary pill (monochrome vector icon — 1:1 Python make_play_icon / make_pause_icon)
        PillButton {
            compact: true; variant: "primary"; implicitWidth: 46; implicitHeight: 28; leftPadding: 0; rightPadding: 0
            text: ""
            contentItem: Item {
                Canvas {
                    id: tmPlayIcon
                    anchors.centerIn: parent; width: 12; height: 12
                    property bool isPlaying: projectWindow.playing
                    onIsPlayingChanged: requestPaint()
                    onPaint: {
                        const ctx = getContext("2d"); ctx.clearRect(0,0,12,12)
                        ctx.fillStyle = Theme.primaryText
                        if (isPlaying) {
                            ctx.fillRect(2, 1.8, 2.8, 8.4)
                            ctx.fillRect(7.2, 1.8, 2.8, 8.4)
                        } else {
                            ctx.beginPath(); ctx.moveTo(2.5, 1.5); ctx.lineTo(2.5, 10.5); ctx.lineTo(10.5, 6); ctx.closePath(); ctx.fill()
                        }
                    }
                }
            }
            onClicked: projectWindow.togglePlayback()
        }
        // Next sample step (monochrome vector icon — 1:1 Python make_step_icon)
        PillButton {
            compact: true; implicitWidth: 38; implicitHeight: 28; leftPadding: 0; rightPadding: 0
            text: ""
            contentItem: Item {
                Canvas {
                    anchors.centerIn: parent; width: 12; height: 12
                    onPaint: {
                        const ctx = getContext("2d"); ctx.clearRect(0,0,12,12)
                        ctx.fillStyle = Theme.fg
                        ctx.beginPath(); ctx.moveTo(1.5, 2); ctx.lineTo(1.5, 10); ctx.lineTo(7.8, 6); ctx.closePath(); ctx.fill()
                        ctx.fillRect(8.7, 2, 1.8, 8)
                    }
                }
            }
            onClicked: projectWindow.stepReplaySample(1)
        }
        // Global Time Machine scrubber slider
        ThemedSlider {
            Layout.fillWidth: true
            value: projectWindow.fraction
            onMoved: projectWindow.seekTime(projectWindow.recording.start() + value * projectWindow.recording.duration())
        }
        // Current / total time monospace readout ("35.697s / 35.697s")
        Label {
            Layout.minimumWidth: 142
            horizontalAlignment: Text.AlignRight
            font.family: "monospace"; font.pixelSize: 12; font.bold: true
            color: Theme.fg
            textFormat: Text.PlainText
            text: tmBar.curTime.toFixed(3) + "s / " + tmBar.endTime.toFixed(3) + "s"
        }
        // Replay speed selector
        ThemedComboBox {
            Layout.preferredWidth: 72
            popupMinWidth: 72
            implicitHeight: 28
            model: ["0.25×", "0.5×", "1×", "2×", "5×"]
            currentIndex: 2
            onActivated: i => projectWindow.replaySpeed = [0.25, 0.5, 1.0, 2.0, 5.0][i] || 1.0
        }
        // Collapse button
        PillButton {
            compact: true; implicitHeight: 28
            text: "收起"
            onClicked: projectWindow.exitTimeMachine(true)
        }
    }
}
