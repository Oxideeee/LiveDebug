import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import LiveDebug 1.0

Dialog {
    id: dlg
    title: "Cortex-M HardFault 故障诊断"
    modal: false
    width: Math.min(680, (parent?.width || 720) - 24)
    height: Math.min(580, (parent?.height || 620) - 24)
    background: Rectangle {
        radius: Theme.radiusLg
        color: Theme.glassPopup
        border.color: Theme.glassBorder
    }

    required property QtObject backend
    required property string projectSource
    required property string elfRaw
    required property string deviceName

    property var report: null
    readonly property bool hardwareConnected: !!backend && backend.isHardware()
    readonly property var scenarios: [
        {id: "bfsr_preciserr", label: "BusFault · 精确数据总线访问错误 (PRECISERR + BFAR)"},
        {id: "ufsr_divzero", label: "UsageFault · 整数除零异常 (DIVBYZERO)"},
        {id: "mmfsr_daccviol", label: "MemManage · MPU/只读区数据违例 (DACCVIOL + MMAR)"},
        {id: "ufsr_undefinstr", label: "UsageFault · 未定义指令 / 跳飞 (UNDEFINSTR)"},
        {id: "impreciserr", label: "BusFault · 异步写缓冲不精确错误 (IMPRECISERR)"},
        {id: "healthy", label: "正常运行状态 (无活跃 Fault)"}
    ]

    function runDiagnose(scenarioId) {
        const sc = scenarioId || scenarios[scenarioBox.currentIndex]?.id || "bfsr_preciserr"
        if (hardwareConnected && !scenarioId) {
            report = JSON.parse(backend.diagnoseLiveFault(projectSource, elfRaw, deviceName, sc, allowHaltBox.checked))
        } else {
            report = JSON.parse(backend.diagnoseFault(projectSource, elfRaw, deviceName, sc))
        }
        return report
    }

    onOpened: runDiagnose()

    contentItem: ColumnLayout {
        spacing: 8
        RowLayout {
            Layout.fillWidth: true
            Label { text: dlg.hardwareConnected ? "真机模式" : "诊断场景"; color: Theme.fg }
            ThemedComboBox {
                id: scenarioBox
                visible: !dlg.hardwareConnected
                Layout.fillWidth: true
                model: dlg.scenarios.map(s => s.label)
                onActivated: dlg.runDiagnose()
            }
            ThemedCheckBox {
                id: allowHaltBox
                visible: dlg.hardwareConnected
                Layout.fillWidth: true
                checked: false
                text: "允许短暂暂停内核以读取 Stacked PC/LR（默认仅无侵入读取 SCB）"
            }
            PillButton { compact: true; variant: "primary"; text: "诊断"; onClicked: dlg.runDiagnose() }
        }
        Rectangle {
            Layout.fillWidth: true
            implicitHeight: summaryLbl.implicitHeight + 14
            radius: 6
            color: dlg.report?.in_fault ? "#3d1e24" : "#183328"
            border.color: dlg.report?.in_fault ? "#f28b82" : "#81c995"
            Label {
                id: summaryLbl
                anchors.fill: parent
                anchors.margins: 7
                wrapMode: Text.Wrap
                textFormat: Text.PlainText
                color: dlg.report?.in_fault ? "#ffd6d2" : "#c8f5d4"
                text: dlg.report ? (dlg.report.summary + "  [" + dlg.report.vect_name + "]") : "点击诊断查看 Cortex-M 异常解析"
            }
        }
        Rectangle {
            Layout.fillWidth: true
            Layout.fillHeight: true
            color: "#101620"
            radius: 6
            border.color: "#2b3b4e"
            ScrollView {
                anchors.fill: parent
                anchors.margins: 8
                clip: true
                TextArea {
                    id: reportArea
                    readOnly: true
                    wrapMode: TextArea.WrapAnywhere
                    font.family: "monospace"
                    color: "#e6edf6"
                    background: null
                    text: {
                        const r = dlg.report
                        if (!r || !r.ok) return "等待诊断…"
                        const lines = []
                        lines.push("目标: " + r.device + "  模式: " + r.target_mode + "  栈源: " + r.stack_source + (r.stack_addr ? " (" + r.stack_addr + ")" : ""))
                        if (r.fault_addr) {
                            lines.push("故障地址 (" + r.fault_addr_label + "): " + r.fault_addr + "  —  " + r.fault_addr_hint)
                        }
                        lines.push("")
                        lines.push("== 硬件异常位解码 ==")
                        if (!r.findings.length) {
                            lines.push("  无活跃 Fault 状态位")
                        } else {
                            for (const f of r.findings) {
                                lines.push("  [" + f.register + "." + f.bit_name + "] " + f.title)
                                lines.push("    " + f.detail)
                            }
                        }
                        if (r.stacked_pc_loc) {
                            lines.push("")
                            lines.push("== 异常压栈上下文 ==")
                            lines.push("  Stacked PC: " + r.stacked_pc_loc.display)
                            if (r.stacked_lr_loc) lines.push("  Stacked LR: " + r.stacked_lr_loc.display)
                            const sf = r.stacked_frame || {}
                            lines.push("  " + Object.entries(sf).map(([k, v]) => k + "=0x" + ((v >>> 0).toString(16).toUpperCase().padStart(8, "0"))).join("  "))
                        }
                        lines.push("")
                        lines.push("== SCB 寄存器 ==")
                        lines.push("  " + Object.entries(r.scb_regs || {}).map(([k, v]) => k + "=0x" + ((v >>> 0).toString(16).toUpperCase().padStart(8, "0"))).join("  "))
                        return lines.join("\n")
                    }
                }
            }
        }
        RowLayout {
            Layout.fillWidth: true
            Button {
                text: "复制报告"
                enabled: !!dlg.report?.ok
                onClicked: dlg.backend.copyTable(reportArea.text)
            }
            Item { Layout.fillWidth: true }
            Button { text: "关闭"; onClicked: dlg.close() }
        }
    }
}
