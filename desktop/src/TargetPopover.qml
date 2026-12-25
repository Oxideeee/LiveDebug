import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import QtQuick.Dialogs as Dialogs
import LiveDebug 1.0

// 1:1 replica of live_debug/qt_dialogs.py::TargetPopover
Dialog {
    id: dlg
    title: "目标与工程配置"
    modal: true
    width: Math.min(580, (parent?.width || 640) - 24)

    required property QtObject backend
    required property string projectPath
    required property string elfPath
    required property string deviceName
    required property string probeType // "jlink" | "mock"
    required property string probeSerial
    required property int speedKhz
    required property real pollMs
    required property bool autoReloadElf

    signal targetApplied(var state)
    signal openProjectRequested(string path)
    signal saveProjectRequested()
    signal reloadElfRequested(string path)

    property var detectedProbes: []
    property var recentList: []
    property bool syncingRate: false

    readonly property var probeIds: ["jlink", "mock"]
    readonly property var probeLabels: ["SEGGER J-Link (SWD)", "模拟模式 (Mock / Demo)"]
    readonly property var devicePresets: [
        "STM32F407IG", "STM32F407VG", "STM32F427IG",
        "STM32F103C8", "STM32F103ZE", "STM32G474RE",
        "STM32H723VG", "STM32H743VI", "nRF52840_xxAA",
        "RP2040", "Cortex-M4", "Cortex-M7"
    ]

    function scanProbes() {
        try {
            detectedProbes = JSON.parse(backend.discoverProbes())
            if (detectedProbes.length > 0 && !serialEdit.text.trim()) {
                serialEdit.text = detectedProbes[0].serial || ""
            }
        } catch (e) { detectedProbes = [] }
    }

    onOpened: {
        elfEdit.text = elfPath
        autoReloadChk.checked = autoReloadElf
        probeBox.currentIndex = Math.max(0, probeIds.indexOf(probeType))
        serialEdit.text = probeSerial
        devEdit.text = deviceName || "STM32F407IG"
        speedSpin.value = Math.max(100, Math.min(50000, speedKhz || 4000))
        const ms = Math.max(0.1, Math.min(5000, pollMs || 4.0))
        pollMsEdit.text = ms.toFixed(2)
        pollHzEdit.text = (1000.0 / ms).toFixed(1)
        try { recentList = backend.recent("list", "") } catch (e) { recentList = [] }
        scanProbes()
    }

    background: Rectangle {
        radius: Theme.radiusLg
        color: Theme.glassPopup
        border.width: 1
        border.color: Theme.glassBorder
    }

    Dialogs.FileDialog {
        id: elfPicker
        title: "选择固件 ELF / AXF"
        nameFilters: ["固件 ELF (*.elf *.axf *.ELF *.AXF)", "所有文件 (*)"]
        onAccepted: elfEdit.text = dlg.backend.localPath(selectedFile)
    }

    Dialogs.FileDialog {
        id: projectPicker
        title: "打开工程或 ELF"
        nameFilters: ["LiveDebug 工程 / ELF (*.livedebug *.elf *.axf)", "所有文件 (*)"]
        onAccepted: {
            dlg.close()
            dlg.openProjectRequested(dlg.backend.localPath(selectedFile))
        }
    }

    contentItem: ColumnLayout {
        spacing: 12

        Label {
            text: "目标与工程配置"
            color: Theme.fg
            font.pixelSize: 15
            font.bold: true
        }

        GridLayout {
            Layout.fillWidth: true
            columns: 2
            columnSpacing: 12
            rowSpacing: 10

            // 工程档案
            Label { text: "工程档案"; color: Theme.muted; font.pixelSize: 12 }
            RowLayout {
                Layout.fillWidth: true
                spacing: 6
                Label {
                    Layout.fillWidth: true
                    elide: Text.ElideMiddle
                    textFormat: Text.PlainText
                    color: dlg.projectPath ? Theme.fg : Theme.muted
                    text: dlg.projectPath ? dlg.projectPath.split(/[\\/]/).pop() : "未打开独立工程"
                }
                PillButton { compact: true; text: "打开…"; onClicked: projectPicker.open() }
                PillButton {
                    compact: true; variant: "ghost"; text: "最近 ▾"
                    enabled: dlg.recentList.length > 0
                    onClicked: recentMenu.popup()
                    Menu {
                        id: recentMenu
                        Instantiator {
                            model: dlg.recentList
                            delegate: MenuItem {
                                required property string modelData
                                text: modelData
                                onTriggered: { dlg.close(); dlg.openProjectRequested(modelData) }
                            }
                            onObjectAdded: (i, item) => recentMenu.insertItem(i, item)
                            onObjectRemoved: (i, item) => recentMenu.removeItem(item)
                        }
                    }
                }
                PillButton { compact: true; text: "另存为…"; onClicked: { dlg.close(); dlg.saveProjectRequested() } }
            }

            // 固件 ELF
            Label { text: "固件 ELF"; color: Theme.muted; font.pixelSize: 12 }
            RowLayout {
                Layout.fillWidth: true
                spacing: 6
                ThemedTextField {
                    id: elfEdit
                    Layout.fillWidth: true
                    placeholderText: "固件 .elf / .axf"
                }
                PillButton { compact: true; text: "浏览…"; onClicked: elfPicker.open() }
                PillButton {
                    compact: true; variant: "ghost"; text: "重载"
                    enabled: elfEdit.text.trim().length > 0
                    onClicked: dlg.reloadElfRequested(elfEdit.text.trim())
                }
            }

            Item { width: 1; height: 1 }
            ThemedCheckBox {
                id: autoReloadChk
                text: "监听 ELF 变更并自动热重载符号与地址"
            }

            // 调试探针
            Label { text: "调试探针"; color: Theme.muted; font.pixelSize: 12 }
            RowLayout {
                Layout.fillWidth: true
                spacing: 6
                ThemedComboBox {
                    id: probeBox
                    Layout.fillWidth: true
                    model: dlg.probeLabels
                }
                PillButton {
                    compact: true; variant: "ghost"; text: "扫描"
                    ToolTip.visible: hovered; ToolTip.text: "扫描本机已连接的 USB J-Link 探针"
                    onClicked: {
                        dlg.scanProbes()
                        if (dlg.detectedProbes.length > 0) {
                            probeBox.currentIndex = 0
                            serialEdit.text = dlg.detectedProbes[0].serial || ""
                        }
                    }
                }
            }

            // 探针地址 / SN
            Label { text: "探针地址 / SN"; color: Theme.muted; font.pixelSize: 12 }
            RowLayout {
                Layout.fillWidth: true
                spacing: 6
                ThemedTextField {
                    id: serialEdit
                    Layout.fillWidth: true
                    enabled: probeBox.currentIndex === 0
                    placeholderText: dlg.detectedProbes.length > 0
                        ? ("已检测到: " + dlg.detectedProbes[0].label)
                        : "J-Link USB 序列号（如 29734569）"
                }
                ThemedComboBox {
                    visible: dlg.detectedProbes.length > 1 && probeBox.currentIndex === 0
                    Layout.preferredWidth: 160
                    model: dlg.detectedProbes.map(p => p.label)
                    onActivated: i => { if (dlg.detectedProbes[i]) serialEdit.text = dlg.detectedProbes[i].serial || "" }
                }
            }

            // 目标芯片
            Label { text: "目标芯片"; color: Theme.muted; font.pixelSize: 12 }
            RowLayout {
                Layout.fillWidth: true
                spacing: 6
                ThemedTextField {
                    id: devEdit
                    Layout.fillWidth: true
                    placeholderText: "STM32F407IG"
                }
                ThemedComboBox {
                    Layout.preferredWidth: 148
                    model: ["常用芯片…"].concat(dlg.devicePresets)
                    onActivated: i => { if (i > 0) devEdit.text = dlg.devicePresets[i - 1] }
                }
            }

            // SWD 时钟
            Label { text: "SWD 时钟"; color: Theme.muted; font.pixelSize: 12 }
            RowLayout {
                Layout.fillWidth: true
                spacing: 8
                SpinBox {
                    id: speedSpin
                    from: 100; to: 50000; stepSize: 500; value: 4000
                    editable: true
                    Layout.preferredWidth: 150
                }
                Label { text: "kHz"; color: Theme.muted; font.pixelSize: 12 }
                Item { Layout.fillWidth: true }
            }

            // 采样周期 ms ↔ Hz
            Label { text: "采样周期"; color: Theme.muted; font.pixelSize: 12 }
            RowLayout {
                Layout.fillWidth: true
                spacing: 6
                ThemedTextField {
                    id: pollMsEdit
                    Layout.preferredWidth: 96
                    onTextEdited: {
                        if (dlg.syncingRate) return
                        const ms = parseFloat(text)
                        if (isFinite(ms) && ms >= 0.1) {
                            dlg.syncingRate = true
                            pollHzEdit.text = (1000.0 / ms).toFixed(1)
                            dlg.syncingRate = false
                        }
                    }
                }
                Label { text: "ms  ≈"; color: Theme.muted; font.pixelSize: 12 }
                ThemedTextField {
                    id: pollHzEdit
                    Layout.preferredWidth: 96
                    onTextEdited: {
                        if (dlg.syncingRate) return
                        const hz = parseFloat(text)
                        if (isFinite(hz) && hz >= 0.2) {
                            dlg.syncingRate = true
                            pollMsEdit.text = (1000.0 / hz).toFixed(2)
                            dlg.syncingRate = false
                        }
                    }
                }
                Label { text: "Hz"; color: Theme.muted; font.pixelSize: 12 }
                Item { Layout.fillWidth: true }
            }
        }

        RowLayout {
            Layout.fillWidth: true
            spacing: 8
            Label {
                Layout.fillWidth: true
                color: Theme.accent
                font.pixelSize: 11
                elide: Text.ElideRight
                text: dlg.detectedProbes.length > 0
                    ? ("已发现探针: " + dlg.detectedProbes.map(p => p.label).join(", "))
                    : "未检测到 USB J-Link，可切换至模拟模式"
            }
            PillButton { compact: true; variant: "ghost"; text: "取消"; onClicked: dlg.reject() }
            PillButton {
                compact: true; variant: "primary"; text: "确定"
                onClicked: {
                    const ms = Math.max(0.1, Math.min(5000, parseFloat(pollMsEdit.text) || 4.0))
                    dlg.targetApplied({
                        elf: elfEdit.text.trim(),
                        device: devEdit.text.trim() || "STM32F407IG",
                        probe: dlg.probeIds[probeBox.currentIndex] || "jlink",
                        probe_serial: serialEdit.text.trim(),
                        speed: speedSpin.value,
                        poll_ms: ms,
                        auto_reload_elf: autoReloadChk.checked
                    })
                    dlg.accept()
                }
            }
        }
    }
}
