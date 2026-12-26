import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import LiveDebug 1.0

// 1:1 replica of Python live_debug/qt_dialogs.py::FaultDiagnosisDialog (Screenshot 15)
Dialog {
    id: dlg
    title: "HardFault 一键诊断"
    modal: false
    anchors.centerIn: parent
    width: Math.min(720, (parent?.width || 780) - 24)
    height: Math.min(580, (parent?.height || 640) - 24)
    padding: 0
    header: Item { visible: false; height: 0 }
    footer: Item { visible: false; height: 0 }

    signal activity(string message, string level)
    required property QtObject backend
    required property string projectSource
    required property string elfRaw
    required property string deviceName

    signal jumpToMemory(real addr)

    property var report: null
    property int activeTab: 0
    property string diagTimestamp: ""
    property bool hardwareConnected: false

    function formatNow() {
        const d = new Date()
        const p = n => String(n).padStart(2, "0")
        return d.getFullYear() + "-" + p(d.getMonth() + 1) + "-" + p(d.getDate()) + " " + p(d.getHours()) + ":" + p(d.getMinutes()) + ":" + p(d.getSeconds())
    }

    function runDiagnose(scenarioId) {
        const sc = scenarioId || "bfsr_preciserr"
        if (hardwareConnected && !scenarioId) {
            report = JSON.parse(backend.diagnoseLiveFault(projectSource, elfRaw, deviceName, sc, true))
        } else {
            report = JSON.parse(backend.diagnoseFault(projectSource, elfRaw, deviceName, sc))
        }
        diagTimestamp = formatNow()
        const summary = !report.ok ? (report.error || "诊断失败") : !report.in_fault ? "未检测到活跃故障" :
            (report.findings || []).map(f => f.register + "." + f.bit_name + " " + f.title).join("，") || "检测到异常"
        activity("Fault 诊断 · " + summary, !report.ok ? "error" : report.in_fault ? "warn" : "ok")
        return report
    }

    function fmtHex32(v) {
        if (v === undefined || v === null || !isFinite(v)) return "-"
        return "0x" + ((v >>> 0).toString(16).toUpperCase().padStart(8, "0"))
    }

    function buildConclusionText(r) {
        if (!r || !r.ok) return "等待诊断…"
        const lines = []
        if (!r.in_fault) {
            lines.push("当前未检测到活跃 HardFault / BusFault / MemManage / UsageFault 标志位。")
            lines.push("")
            lines.push("排查建议:")
            lines.push("  1. 若系统仅表现卡死但 CFSR=0、HFSR=0: 请检查是否陷入外设轮询死循环、高优先级中断饿死、关闭全局中断或 WFI/低功耗睡眠。")
        } else {
            lines.push("硬件异常解码:")
            for (const f of (r.findings || [])) {
                lines.push("  • [" + f.register + "." + f.bit_name + "] " + f.title)
                lines.push("    " + f.detail)
            }
            if (r.fault_addr) {
                lines.push("")
                lines.push("异常访问地址 (" + r.fault_addr_label + "): " + r.fault_addr)
                lines.push("  " + r.fault_addr_hint)
            }
        }
        return lines.join("\n")
    }

    function buildRegsText(r) {
        if (!r || !r.ok) return ""
        const lines = ["== 核心寄存器 =="]
        for (const [k, v] of Object.entries(r.core_regs || {})) lines.push("  " + k.padEnd(6) + " = " + fmtHex32(v))
        lines.push("", "== SCB 故障状态寄存器 ==")
        for (const [k, v] of Object.entries(r.scb_regs || {})) lines.push("  " + k.padEnd(6) + " = " + fmtHex32(v))
        const sf = r.stacked_frame || {}
        if (Object.keys(sf).length > 0) {
            lines.push("", "== 异常压栈帧 (" + (r.stack_source || "MSP") + " = " + (r.stack_addr || "-") + ") ==")
            for (const [k, v] of Object.entries(sf)) lines.push("  " + k.padEnd(6) + " = " + fmtHex32(v))
        }
        return lines.join("\n")
    }

    function buildFullText(r) {
        if (!r || !r.ok) return ""
        return [
            "=== LiveDebug Cortex-M HardFault 诊断报告 ===",
            "设备: " + (r.device || deviceName) + "  时间: " + diagTimestamp,
            "结论: " + (r.summary || ""),
            "",
            buildConclusionText(r),
            "",
            buildRegsText(r)
        ].join("\n")
    }

    onOpened: runDiagnose()

    background: Rectangle {
        radius: Theme.radiusLg
        color: Theme.winBg
        border.width: 1
        border.color: Theme.glassBorder
    }

    ThemedFileDialog {
        id: exportReportDlg
        rememberKey: "csv"
        backend: dlg.backend
        title: "导出 HardFault 诊断报告"
        saveMode: true
        defaultSuffix: "txt"
        filterItems: [{label: "文本报告 (*.txt)", exts: "txt"}, {label: "所有文件 (*)", exts: ""}]
        onFileAccepted: p => dlg.backend.saveTextFile(p, dlg.buildFullText(dlg.report))
    }

    contentItem: ColumnLayout {
        anchors.fill: parent
        anchors.margins: 18
        spacing: 12

        // Header: "HardFault 一键诊断 [状态正常]   [重新诊断] ×" (Screenshot 15)
        RowLayout {
            Layout.fillWidth: true
            spacing: 8
            Label { text: "HardFault 一键诊断"; color: Theme.fg; font.pixelSize: 15; font.bold: true }
            Rectangle {
                implicitWidth: badgeText.implicitWidth + 14
                implicitHeight: 22
                radius: 11
                color: dlg.report?.in_fault ? Theme.withAlpha(Theme.danger, 0.22) : Theme.withAlpha(Theme.ok, 0.2)
                border.color: dlg.report?.in_fault ? Theme.danger : Theme.ok
                Label {
                    id: badgeText
                    anchors.centerIn: parent
                    font.pixelSize: 11
                    font.bold: true
                    color: dlg.report?.in_fault ? Theme.danger : Theme.ok
                    text: dlg.report?.in_fault ? "检测到异常" : "状态正常"
                }
            }
            Item { Layout.fillWidth: true }
            PillButton { compact: true; variant: "primary"; text: "重新诊断"; onClicked: dlg.runDiagnose() }
            PillButton {
                compact: true; variant: "ghost"
                implicitWidth: 26; implicitHeight: 26; leftPadding: 0; rightPadding: 0
                text: "×"
                onClicked: dlg.close()
            }
        }

        // Summary Banner (Screenshot 15)
        Rectangle {
            Layout.fillWidth: true
            implicitHeight: bannerCol.implicitHeight + 18
            radius: Theme.radiusMd
            color: dlg.report?.in_fault ? Theme.withAlpha(Theme.danger, 0.14) : Theme.withAlpha(Theme.entryBg, 0.72)
            border.color: dlg.report?.in_fault ? Theme.withAlpha(Theme.danger, 0.55) : Theme.glassBorder
            ColumnLayout {
                id: bannerCol
                anchors { left: parent.left; right: parent.right; verticalCenter: parent.verticalCenter; margins: 12 }
                spacing: 4
                Label {
                    Layout.fillWidth: true
                    wrapMode: Text.Wrap
                    font.pixelSize: 13
                    font.bold: true
                    color: dlg.report?.in_fault ? Theme.danger : Theme.fg
                    text: dlg.report ? (dlg.report.in_fault ? dlg.report.summary : "未检测到活跃 HardFault / BusFault / UsageFault / MemManage 异常（内核运行状态正常）。") : "正在诊断…"
                }
                Label {
                    Layout.fillWidth: true
                    elide: Text.ElideRight
                    font.pixelSize: 11
                    color: Theme.muted
                    text: {
                        const r = dlg.report
                        if (!r) return ""
                        return (r.device || dlg.deviceName) + " · " + (dlg.hardwareConnected ? "J-Link" : "Mock") +
                            " · " + (r.vect_name || "Thread 模式") +
                            " · 栈 " + (r.stack_source || "MSP") + "=" + (r.stack_addr || "-") +
                            " · 内核已恢复运行 · " + dlg.diagTimestamp
                    }
                }
            }
        }

        // 3 Pill Tabs (Screenshot 15)
        RowLayout {
            Layout.fillWidth: true
            spacing: 6
            Repeater {
                model: ["诊断结论与源码定位", "寄存器与异常栈帧", "完整报告原文"]
                delegate: PillButton {
                    required property string modelData
                    required property int index
                    compact: true
                    text: modelData
                    highlighted: dlg.activeTab === index
                    variant: dlg.activeTab === index ? "tonal" : "ghost"
                    onClicked: dlg.activeTab = index
                }
            }
            Item { Layout.fillWidth: true }
        }

        // Tab content box
        Rectangle {
            Layout.fillWidth: true
            Layout.fillHeight: true
            color: Theme.plotBg
            radius: Theme.radiusSm
            border.color: Theme.withAlpha(Theme.border, 0.55)
            ScrollView {
                anchors.fill: parent
                anchors.margins: 10
                clip: true
                TextArea {
                    id: reportArea
                    readOnly: true
                    wrapMode: TextArea.WrapAnywhere
                    font.family: "monospace"
                    font.pixelSize: 12
                    color: Theme.fg
                    background: null
                    text: dlg.activeTab === 0 ? dlg.buildConclusionText(dlg.report)
                        : dlg.activeTab === 1 ? dlg.buildRegsText(dlg.report)
                        : dlg.buildFullText(dlg.report)
                }
            }
        }

        // Structured ELF source lookup lines (Screenshot 15 bottom block)
        GridLayout {
            Layout.fillWidth: true
            columns: 2
            columnSpacing: 12
            rowSpacing: 4
            Label { text: "崩溃时刻 Stacked PC"; color: Theme.muted; font.pixelSize: 12 }
            Label {
                Layout.fillWidth: true; elide: Text.ElideRight; font.family: "monospace"; font.pixelSize: 12; color: Theme.fg
                text: dlg.report?.stacked_pc_loc?.display || "-"
            }
            Label { text: "上级返回 Stacked LR"; color: Theme.muted; font.pixelSize: 12 }
            Label {
                Layout.fillWidth: true; elide: Text.ElideRight; font.family: "monospace"; font.pixelSize: 12; color: Theme.fg
                text: dlg.report?.stacked_lr_loc?.display || "-"
            }
            Label { text: "当前内核 PC"; color: Theme.muted; font.pixelSize: 12 }
            Label {
                Layout.fillWidth: true; elide: Text.ElideRight; font.family: "monospace"; font.pixelSize: 12; color: Theme.fg
                text: dlg.report?.pc_loc?.display || "-"
            }
            Label { text: "异常访问地址"; color: Theme.muted; font.pixelSize: 12 }
            Label {
                Layout.fillWidth: true; elide: Text.ElideRight; font.family: "monospace"; font.pixelSize: 12
                color: dlg.report?.fault_addr ? Theme.danger : Theme.muted
                text: dlg.report?.fault_addr ? (dlg.report.fault_addr + " (" + dlg.report.fault_addr_label + ")") : "-"
            }
            Label { text: "栈回溯候选"; color: Theme.muted; font.pixelSize: 12 }
            Label {
                Layout.fillWidth: true; elide: Text.ElideRight; font.family: "monospace"; font.pixelSize: 12; color: Theme.muted
                text: dlg.report?.lr_loc?.display || "-"
            }
        }

        // Footer: 在内存监视中查看异常地址 ... 导出报告…  复制报告  [关闭] (Screenshot 15)
        RowLayout {
            Layout.fillWidth: true
            spacing: 8
            PillButton {
                compact: true; variant: "ghost"
                text: "在内存监视中查看异常地址"
                enabled: !!(dlg.report?.fault_addr || dlg.report?.stack_addr)
                onClicked: {
                    const hex = dlg.report?.fault_addr || dlg.report?.stack_addr || ""
                    const addr = parseInt(hex, 16)
                    if (isFinite(addr)) dlg.jumpToMemory(addr)
                }
            }
            Item { Layout.fillWidth: true }
            PillButton {
                compact: true; variant: "ghost"; text: "导出报告…"
                enabled: !!dlg.report?.ok
                onClicked: exportReportDlg.open()
            }
            PillButton {
                compact: true; variant: "ghost"; text: "复制报告"
                enabled: !!dlg.report?.ok
                onClicked: dlg.backend.copyTable(dlg.buildFullText(dlg.report))
            }
            PillButton { compact: true; variant: "primary"; text: "关闭"; onClicked: dlg.close() }
        }
    }
}
