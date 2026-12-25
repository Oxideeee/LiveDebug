import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import LiveDebug 1.0

Dialog {
    id: dlg
    title: "A/B 区间函数拟合"
    modal: false
    width: Math.min(620, (parent?.width || 660) - 24)
    height: Math.min(540, (parent?.height || 580) - 24)
    background: Rectangle { radius: Theme.radiusLg; color: Theme.winBg; border.color: Theme.glassBorder }
    header: Rectangle {
        implicitHeight: 38; radius: Theme.radiusLg; color: Theme.headBg
        Rectangle { anchors { left: parent.left; right: parent.right; bottom: parent.bottom } height: 10; color: Theme.headBg }
        Label { anchors.centerIn: parent; text: "A/B 区间函数拟合 — Live Debug"; color: Theme.fg; font.pixelSize: 13; font.bold: true }
    }
    footer: Item { visible: false; height: 0 }

    required property QtObject backend
    required property var channelList
    required property var channelNames
    required property var channelScales
    required property real markA
    required property real markB
    signal overlayApplied(int channel, var result)
    signal overlayCleared()

    readonly property var methods: [
        {key: "linear", label: "线性拟合   (y = a·τ + b)"},
        {key: "poly", label: "多项式拟合   (y = Σ cₖ·τᵏ)"},
        {key: "sine", label: "正弦波拟合   (y = A·sin(2πf·τ + φ) + C)"},
        {key: "damped_sine", label: "阻尼正弦拟合   (y = A·e^(b·τ)·sin(2πf·τ + φ) + C)"},
        {key: "exp", label: "指数拟合   (y = a·e^(b·τ) + c)"},
        {key: "log", label: "对数拟合   (y = a·ln(τ + s) + b)"},
        {key: "power", label: "幂函数拟合   (y = a·(τ + s)^b + c)"},
        {key: "gaussian", label: "高斯脉冲拟合   (y = A·e^(-(τ−μ)²/(2σ²)) + C)"}
    ]

    property var lastResult: null
    readonly property string methodKey: methods[methodBox.currentIndex]?.key || "linear"

    function openWithMethod(key) {
        const idx = methods.findIndex(m => m.key === key)
        if (idx >= 0) methodBox.currentIndex = idx
        open()
    }

    function runFit() {
        if (!channelList.length || channelBox.currentIndex < 0) return null
        const ch = channelList[channelBox.currentIndex]
        const scale = channelScales[channelBox.currentIndex] || 1
        const req = {
            method: methodKey,
            degree: Math.round(degSpin.value),
            time_base: tbaseBox.currentIndex === 1 ? "absolute" : "relative",
            with_offset: offsetCheck.checked,
            x_shift: Number(shiftEdit.text) || (methodKey === "log" ? 1.0 : 0.1),
            scale: scale
        }
        lastResult = JSON.parse(backend.fitInterval(ch, markA, markB, JSON.stringify(req)))
        return lastResult
    }

    onOpened: runFit()

    contentItem: ColumnLayout {
        spacing: 8
        Label {
            textFormat: Text.PlainText
            color: "#8ea3be"
            text: "A = " + Math.min(dlg.markA, dlg.markB).toFixed(4) + " s   B = " + Math.max(dlg.markA, dlg.markB).toFixed(4) +
                  " s   Δt = " + Math.abs(dlg.markB - dlg.markA).toFixed(4) + " s"
        }
        GridLayout {
            columns: 2
            columnSpacing: 10
            rowSpacing: 8
            Layout.fillWidth: true
            Label { text: "拟合通道"; color: Theme.muted }
            ThemedComboBox {
                id: channelBox
                Layout.fillWidth: true
                model: dlg.channelNames
                onActivated: dlg.runFit()
            }
            Label { text: "拟合方式"; color: Theme.muted }
            ThemedComboBox {
                id: methodBox
                Layout.fillWidth: true
                model: dlg.methods.map(m => m.label)
                currentIndex: 2
                onActivated: dlg.runFit()
            }
            Label { text: "时间基准"; color: Theme.muted }
            ThemedComboBox {
                id: tbaseBox
                Layout.fillWidth: true
                model: ["相对起点 t₀ (τ = t − t₀)", "全局绝对时间 (t)"]
                onActivated: dlg.runFit()
            }
        }
        RowLayout {
            Layout.fillWidth: true
            spacing: 10
            Label { visible: dlg.methodKey === "poly"; text: "阶数"; color: Theme.muted }
            ThemedSpinBox {
                id: degSpin
                visible: dlg.methodKey === "poly"
                Layout.preferredWidth: 110
                from: 1; to: 10; value: 2; stepSize: 1; decimals: 0
                onValueEdited: dlg.runFit()
            }
            ThemedCheckBox {
                id: offsetCheck
                visible: ["exp", "power", "gaussian"].includes(dlg.methodKey)
                checked: dlg.methodKey !== "power"
                text: "含常数偏置 c"
                onToggled: dlg.runFit()
            }
            Label { visible: ["log", "power"].includes(dlg.methodKey); text: "偏移 s"; color: Theme.muted }
            ThemedTextField {
                id: shiftEdit
                visible: ["log", "power"].includes(dlg.methodKey)
                Layout.preferredWidth: 84
                text: dlg.methodKey === "log" ? "1.0" : "0.1"
                onEditingFinished: dlg.runFit()
            }
            Item { Layout.fillWidth: true }
            PillButton { compact: true; variant: "primary"; text: "重新拟合"; onClicked: dlg.runFit() }
        }
        Rectangle {
            Layout.fillWidth: true
            Layout.fillHeight: true
            color: Theme.plotBg
            radius: 10
            border.color: Theme.glassBorder
            ScrollView {
                anchors.fill: parent
                anchors.margins: 8
                clip: true
                TextArea {
                    readOnly: true
                    wrapMode: TextArea.WrapAnywhere
                    color: dlg.lastResult?.ok ? Theme.fg : Theme.warn
                    background: null
                    text: {
                        const r = dlg.lastResult
                        if (!r) return "等待拟合…"
                        if (!r.ok) return "拟合失败: " + (r.error || "")
                        const lines = [
                            "模型: " + r.method_label + "   点数: " + r.n_points + (r.archived ? " (含归档估算)" : ""),
                            "数学式: y(t) = " + r.expr_math,
                            "代码式: " + r.code_expr,
                            "R² = " + Number(r.r2).toFixed(6) + "   RMSE = " + Number(r.rmse).toPrecision(5) + "   MaxErr = " + Number(r.max_err).toPrecision(5)
                        ]
                        if (r.note) lines.push("说明: " + r.note)
                        const entries = Object.entries(r.params || {}).map(([k, v]) => k + " = " + Number(v).toPrecision(6))
                        if (entries.length) lines.push("参数: " + entries.join("   "))
                        return lines.join("\n")
                    }
                }
            }
        }
        RowLayout {
            Layout.fillWidth: true
            spacing: 8
            PillButton {
                compact: true; variant: "primary"
                text: "叠加到波形"
                enabled: !!dlg.lastResult?.ok
                onClicked: dlg.overlayApplied(dlg.channelList[channelBox.currentIndex], dlg.lastResult)
            }
            PillButton {
                compact: true
                text: "清除叠加"
                onClicked: dlg.overlayCleared()
            }
            PillButton {
                compact: true
                text: "复制公式"
                enabled: !!dlg.lastResult?.ok
                onClicked: dlg.backend.copyTable(dlg.lastResult.expr_math + "\n" + dlg.lastResult.code_expr)
            }
            Item { Layout.fillWidth: true }
            PillButton { compact: true; variant: "ghost"; text: "关闭"; onClicked: dlg.close() }
        }
    }
}
