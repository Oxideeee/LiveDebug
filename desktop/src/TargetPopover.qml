import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import LiveDebug 1.0

// 1:1 replica of live_debug/qt_dialogs.py::TargetPopover (Screenshot 1)
Popup {
    enter: PopupMotion { }
    exit: PopupMotion { closing: true }
    id: dlg
    parent: Overlay.overlay
    anchors.centerIn: parent
    modal: true
    focus: true
    closePolicy: Popup.CloseOnEscape
    width: Math.min(584, (parent?.width || 640) - 24)
    padding: 0

    required property QtObject backend
    required property string projectPath
    required property string elfPath
    required property string deviceName
    required property string probeType // "jlink" | "stlink" | "cmsis-dap" | "openocd" | "pyocd" | "gdb" | "mock"
    required property string probeSerial
    required property int speedKhz
    required property real pollMs
    required property bool autoReloadElf
    property bool adaptivePollPace: true
    property bool hardwareConnected: false
    onHardwareConnectedChanged: if (!hardwareConnected) inspection.close()

    signal targetApplied(var state)
    signal openProjectRequested(string path)
    signal saveProjectRequested()
    signal reloadElfRequested(string path)
    signal presetApplied(var presetData)

    property var detectedProbes: []
    property var recentList: []
    property var presetNames: []
    property string lastHwProbe: "jlink"
    property bool syncingRate: false
    property bool syncingProbe: false

    readonly property var probeIds: ["jlink", "stlink", "cmsis-dap", "openocd", "pyocd", "gdb", "probe-rs", "multi", "mock"]
    readonly property var probeLabels: [
        "SEGGER J-Link",
        "ST-Link",
        "CMSIS-DAP / DAPLink",
        "OpenOCD (TCL)",
        "PyOCD",
        "GDB Server (TCP)",
        "probe-rs",
        "多探针路由",
        "离线模拟 (Mock)"
    ]
    readonly property var devicePresets: [
        "STM32F407IG", "STM32F407VG", "STM32F427IG",
        "STM32F103C8", "STM32F103ZE", "STM32G474RE",
        "STM32H723VG", "STM32H743VI", "nRF52840_xxAA",
        "RP2040", "Cortex-M4", "Cortex-M7"
    ]

    function reloadPresetList() {
        const map = (Theme.config && Theme.config.workspace_presets) ? Theme.config.workspace_presets : ({})
        presetNames = Object.keys(map).sort()
    }

    function selectProbe(p) {
        if (!p || !probeIds.includes(p.driver)) return
        syncingProbe = true
        lastHwProbe = p.driver
        probeBox.currentIndex = probeIds.indexOf(p.driver)
        mockChk.checked = false
        serialEdit.text = p.mode.slice(p.mode.indexOf(":") + 1)
        syncingProbe = false
    }
    function scanProbes() {
        backend.discoverProbes(json => {
            if (!dlg.visible) return
            detectedProbes = JSON.parse(json)
            selectProbe(detectedProbes[0])
        })
    }

    onOpened: {
        elfEdit.text = elfPath
        autoReloadChk.checked = autoReloadElf
        adaptiveChk.checked = adaptivePollPace
        syncingProbe = true
        const pid = probeIds.includes(probeType) ? probeType : "jlink"
        if (pid !== "mock") lastHwProbe = pid
        probeBox.currentIndex = Math.max(0, probeIds.indexOf(pid))
        mockChk.checked = (pid === "mock")
        syncingProbe = false
        serialEdit.text = probeSerial
        devBox.editText = deviceName || "STM32F407IG"
        speedSpin.value = Math.max(100, Math.min(50000, speedKhz || 4000))
        const ms = Math.max(0.1, Math.min(5000, pollMs || 0.5))
        syncingRate = true
        pollMsSpin.value = ms
        pollHzSpin.value = 1000.0 / ms
        syncingRate = false
        reloadPresetList()
        presetBox.currentIndex = 0
        try { recentList = backend.recent("list", "") } catch (e) { recentList = [] }
        detectedProbes = []
    }

    background: GlassPanel {}

    // Check the selected file against the attached session, even if the user
    // has not applied the draft connection settings in this popup.
    Popup {
        id: inspection
        objectName: "targetInspection"
        parent: Overlay.overlay
        anchors.centerIn: parent
        width: Math.min(480, (parent?.width || 640) - 32)
        padding: 20
        modal: true
        focus: true
        enter: PopupMotion {}
        exit: PopupMotion { closing: true }
        background: GlassPanel { underlay: true }
        property var info: ({})
        property string checkedFile: ""
        readonly property var check: info.check || ({})
        function run() {
            checkedFile = elfEdit.text.trim()
            info = ({})
            const error = dlg.backend.inspectTarget(dlg.projectPath, checkedFile)
            if (error) info = {check: {status: "unknown", message: error}}
            else inspectionTimer.start()
        }
        Timer {
            id: inspectionTimer
            interval: 50
            repeat: true
            onTriggered: {
                const value = dlg.backend.takeInspection()
                if (!value) return
                stop()
                inspection.info = JSON.parse(value)
            }
        }
        contentItem: ColumnLayout {
            spacing: 12
            Label { text: "已连接目标 · 只读快照"; color: Theme.fg; font.pixelSize: 16; font.bold: true }
            Repeater {
                model: [
                    ["连接配置", inspection.info.device], ["链路", inspection.info.link],
                    ["采集状态", inspection.info.state], ["内核", inspection.info.core], ["Device ID", inspection.info.id],
                    ["Flash", inspection.info.flash], ["UID", inspection.info.uid],
                    ["ELF", inspection.checkedFile || "未选择"]
                ]
                delegate: RowLayout {
                    required property var modelData
                    Layout.fillWidth: true
                    Label { Layout.preferredWidth: 86; text: modelData[0]; color: Theme.muted }
                    Label {
                        Layout.fillWidth: true
                        text: modelData[1] || "—"
                        textFormat: Text.PlainText
                        color: Theme.fg
                        elide: Text.ElideMiddle
                    }
                }
            }
            Rectangle { Layout.fillWidth: true; implicitHeight: 1; color: Theme.border }
            Label {
                Layout.fillWidth: true
                textFormat: Text.PlainText
                wrapMode: Text.Wrap
                color: inspection.check.status === "match" ? Theme.ok :
                       inspection.check.status === "mismatch" ? Theme.danger : Theme.warn
                text: inspectionTimer.running ? "正在读取目标…" :
                      (inspection.check.status === "match" ? "片段匹配" :
                       inspection.check.status === "mismatch" ? "固件不匹配" : "无法验证") +
                      " · " + (inspection.check.message || "")
            }
            Label {
                Layout.fillWidth: true
                text: "只抽查部分 Flash 数据。更换固件或重新构建后请再次检查。"
                wrapMode: Text.Wrap
                font.pixelSize: 12
                color: Theme.muted
            }
            RowLayout {
                Layout.alignment: Qt.AlignRight
                PillButton {
                    text: "重新检查"
                    compact: true
                    enabled: dlg.hardwareConnected && !inspectionTimer.running
                    onClicked: inspection.run()
                }
                PillButton { compact: true; variant: "primary"; text: "关闭"; onClicked: inspection.close() }
            }
        }
    }

    ThemedFileDialog {
        id: elfPicker
        rememberKey: "elf"
        backend: dlg.backend
        title: "选择固件 ELF"
        filterItems: [
            {label: "ELF/AXF (*.elf *.axf *.out)", exts: "elf,axf,out"},
            {label: "所有文件 (*)", exts: ""}
        ]
        onFileAccepted: p => elfEdit.text = p
    }

    ThemedFileDialog {
        id: projectPicker
        rememberKey: "project"
        backend: dlg.backend
        title: "打开 LiveDebug 工程"
        filterItems: [
            {label: "LiveDebug 工程 (*.livedebug)", exts: "livedebug"},
            {label: "ELF/AXF (*.elf *.axf *.out)", exts: "elf,axf,out"},
            {label: "所有文件 (*)", exts: ""}
        ]
        onFileAccepted: p => {
            dlg.close()
            dlg.openProjectRequested(p)
        }
    }

    Dialog {
        enter: PopupMotion { }
        exit: PopupMotion { closing: true }
        id: savePresetDlg
        parent: Overlay.overlay
        anchors.centerIn: parent
        title: "保存工作区预设"
        modal: true
        background: GlassPanel { underlay: true }
        header: Rectangle {
            implicitHeight: 36; radius: Theme.radiusLg; color: Theme.headBg
            Rectangle { anchors { left: parent.left; right: parent.right; bottom: parent.bottom } height: 10; color: Theme.headBg }
            Label { anchors.centerIn: parent; text: "保存工作区预设"; color: Theme.fg; font.pixelSize: 13; font.bold: true }
        }
        footer: Item { visible: false; height: 0 }
        onAccepted: {
            const name = presetNameField.text.trim()
            if (!name) return
            const presets = Object.assign({}, (Theme.config && Theme.config.workspace_presets) || ({}))
            presets[name] = {
                elf: elfEdit.text.trim(),
                device: devBox.editText.trim() || "STM32F407IG",
                probe: mockChk.checked ? "mock" : (dlg.probeIds[probeBox.currentIndex] || "jlink"),
                probe_serial: serialEdit.text.trim(),
                speed: Math.round(speedSpin.value),
                poll_ms: pollMsSpin.value,
                auto_reload_elf: autoReloadChk.checked,
                adaptive_poll_pace: adaptiveChk.checked
            }
            const res = JSON.parse(dlg.backend.saveUiConfig(JSON.stringify({workspace_presets: presets})))
            if (res.ok && res.config) Theme.applyConfig(res.config)
            dlg.reloadPresetList()
            const idx = dlg.presetNames.indexOf(name)
            if (idx >= 0) presetBox.currentIndex = idx + 1
            presetNameField.text = ""
        }
        ColumnLayout {
            spacing: 10
            ThemedTextField {
                id: presetNameField
                implicitWidth: 280
                placeholderText: "输入预设名称（如 HeavyEngineer_Gimbal）"
                onAccepted: savePresetDlg.accept()
            }
            RowLayout {
                Layout.fillWidth: true
                Item { Layout.fillWidth: true }
                PillButton { compact: true; variant: "ghost"; text: "取消"; onClicked: savePresetDlg.reject() }
                PillButton { compact: true; variant: "primary"; text: "保存"; onClicked: savePresetDlg.accept() }
            }
        }
    }

    ColumnLayout {
        anchors.fill: parent
        spacing: 0

        // Title bar matching Python "目标与工程配置 — Live Debug"
        Rectangle {
            Layout.fillWidth: true
            implicitHeight: 38
            radius: Theme.radiusLg
            color: Theme.headBg
            Rectangle { anchors { left: parent.left; right: parent.right; bottom: parent.bottom } height: 12; color: Theme.headBg }
            Rectangle { anchors { left: parent.left; right: parent.right; bottom: parent.bottom } height: 1; color: Theme.withAlpha(Theme.border, 0.5) }
            Label {
                anchors.centerIn: parent
                text: "目标与工程配置 — Live Debug"
                color: Theme.fg
                font.pixelSize: 13
                font.bold: true
            }
            PillButton {
                anchors { right: parent.right; rightMargin: 8; verticalCenter: parent.verticalCenter }
                compact: true; variant: "ghost"
                implicitWidth: 24; implicitHeight: 24; leftPadding: 0; rightPadding: 0
                text: "×"
                onClicked: dlg.close()
            }
        }

        ColumnLayout {
            Layout.fillWidth: true
            Layout.margins: 18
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
                        font.pixelSize: 12
                        color: dlg.projectPath ? Theme.fg : Theme.muted
                        text: dlg.projectPath ? dlg.projectPath.split(/[\\/]/).pop() : "未打开独立工程"
                    }
                    PillButton { compact: true; text: "打开…"; onClicked: projectPicker.open() }
                    PillButton {
                        compact: true; variant: "ghost"; text: "最近 ▾"
                        enabled: dlg.recentList.length > 0
                        onClicked: recentMenu.popup()
                        ThemedMenu {
                            id: recentMenu
                            Instantiator {
                                model: dlg.recentList
                                delegate: ThemedMenuItem {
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

                // 工作区预设
                Label { text: "工作区预设"; color: Theme.muted; font.pixelSize: 12 }
                RowLayout {
                    Layout.fillWidth: true
                    spacing: 6
                    ThemedComboBox {
                        id: presetBox
                        Layout.fillWidth: true
                        model: ["(当前 / 自定义)"].concat(dlg.presetNames)
                    }
                    PillButton {
                        compact: true; text: "应用"
                        enabled: presetBox.currentIndex > 0
                        onClicked: {
                            const key = dlg.presetNames[presetBox.currentIndex - 1]
                            const map = (Theme.config && Theme.config.workspace_presets) || ({})
                            const p = map[key]
                            if (!p) return
                            elfEdit.text = p.elf || ""
                            devBox.editText = p.device || "STM32F407IG"
                            serialEdit.text = p.probe_serial || ""
                            speedSpin.value = p.speed || 4000
                            pollMsSpin.value = p.poll_ms || 0.5
                            pollHzSpin.value = 1000.0 / Math.max(0.1, pollMsSpin.value)
                            autoReloadChk.checked = p.auto_reload_elf !== false
                            adaptiveChk.checked = p.adaptive_poll_pace !== false
                            const pid = p.probe || "jlink"
                            probeBox.currentIndex = Math.max(0, dlg.probeIds.indexOf(pid))
                            mockChk.checked = (pid === "mock")
                            dlg.presetApplied(p)
                        }
                    }
                    PillButton {
                        compact: true; variant: "primary"; text: "保存预设"
                        onClicked: savePresetDlg.open()
                    }
                    PillButton {
                        compact: true; variant: "ghost"; text: "删除"
                        enabled: presetBox.currentIndex > 0
                        onClicked: {
                            const key = dlg.presetNames[presetBox.currentIndex - 1]
                            const presets = Object.assign({}, (Theme.config && Theme.config.workspace_presets) || ({}))
                            delete presets[key]
                            const res = JSON.parse(dlg.backend.saveUiConfig(JSON.stringify({workspace_presets: presets})))
                            if (res.ok && res.config) Theme.applyConfig(res.config)
                            dlg.reloadPresetList()
                            presetBox.currentIndex = 0
                        }
                    }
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
                        objectName: "inspectTargetButton"
                        compact: true
                        text: "目标检查"
                        enabled: dlg.hardwareConnected && !inspectionTimer.running
                        onClicked: {
                            inspection.run()
                            inspection.open()
                        }
                    }
                    PillButton {
                        compact: true; variant: "ghost"; text: "重载"
                        enabled: elfEdit.text.trim().length > 0 && !mockChk.checked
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
                        onActivated: i => {
                            if (dlg.syncingProbe) return
                            dlg.syncingProbe = true
                            const pid = dlg.probeIds[i] || "jlink"
                            if (pid !== "mock" && pid !== dlg.lastHwProbe) serialEdit.text = ""
                            if (pid !== "mock") dlg.lastHwProbe = pid
                            mockChk.checked = (pid === "mock")
                            dlg.syncingProbe = false
                        }
                    }
                    PillButton {
                        compact: true; variant: "ghost"; text: "扫描"
                        onClicked: dlg.scanProbes()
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
                        enabled: !mockChk.checked
                        placeholderText: ["gdb", "openocd"].includes(dlg.probeIds[probeBox.currentIndex])
                            ? "host:port（留空自动）" : dlg.probeIds[probeBox.currentIndex] === "multi"
                            ? "gdb:localhost:3333|openocd:localhost:6666" : "探针序列号（留空自动）"
                    }
                    ThemedComboBox {
                        visible: dlg.detectedProbes.length > 1 && !mockChk.checked
                        Layout.preferredWidth: 160
                        model: dlg.detectedProbes.map(p => p.label)
                        onActivated: i => dlg.selectProbe(dlg.detectedProbes[i])
                    }
                }

                // 目标芯片 (single full-width editable dropdown matching Screenshot 1)
                Label { text: "目标芯片"; color: Theme.muted; font.pixelSize: 12 }
                ThemedComboBox {
                    id: devBox
                    Layout.fillWidth: true
                    editable: true
                    model: dlg.devicePresets
                    onActivated: i => { if (i >= 0) editText = dlg.devicePresets[i] }
                }

                // SWD 时钟
                Label { text: "SWD 时钟"; color: Theme.muted; font.pixelSize: 12 }
                ThemedSpinBox {
                    id: speedSpin
                    Layout.fillWidth: true
                    from: 100; to: 50000; stepSize: 500; decimals: 0; value: 4000
                    suffix: " kHz"
                }

                // 采样周期 / 频率
                Label { text: "采样周期 / 频率"; color: Theme.muted; font.pixelSize: 12 }
                RowLayout {
                    Layout.fillWidth: true
                    spacing: 8
                    ThemedSpinBox {
                        id: pollMsSpin
                        Layout.fillWidth: true
                        from: 0.10; to: 5000.0; stepSize: 0.5; decimals: 2; value: 0.50
                        suffix: " ms"
                        onValueEdited: v => {
                            if (dlg.syncingRate) return
                            dlg.syncingRate = true
                            pollHzSpin.value = 1000.0 / Math.max(0.10, v)
                            dlg.syncingRate = false
                        }
                    }
                    Label { text: "≈"; color: Theme.muted; font.pixelSize: 12 }
                    ThemedSpinBox {
                        id: pollHzSpin
                        Layout.fillWidth: true
                        from: 0.2; to: 10000.0; stepSize: 50.0; decimals: 1; value: 2000.0
                        suffix: " Hz"
                        onValueEdited: v => {
                            if (dlg.syncingRate) return
                            dlg.syncingRate = true
                            pollMsSpin.value = Math.max(0.10, Math.min(5000.0, 1000.0 / Math.max(0.2, v)))
                            dlg.syncingRate = false
                        }
                    }
                }

                Item { width: 1; height: 1 }
                ThemedCheckBox {
                    id: adaptiveChk
                    checked: true
                    text: "超限自动按探针极速采样 (关闭硬件上限跳拍告警)"
                }

                Item { width: 1; height: 1 }
                ThemedCheckBox {
                    id: mockChk
                    text: "离线模拟 (Mock)"
                    onToggled: {
                        if (dlg.syncingProbe) return
                        dlg.syncingProbe = true
                        const targetId = checked ? "mock" : dlg.lastHwProbe
                        probeBox.currentIndex = Math.max(0, dlg.probeIds.indexOf(targetId))
                        dlg.syncingProbe = false
                    }
                }
            }

            RowLayout {
                Layout.fillWidth: true
                spacing: 8
                Item { Layout.fillWidth: true }
                PillButton { compact: true; variant: "ghost"; text: "取消"; onClicked: dlg.close() }
                PillButton {
                    compact: true; variant: "primary"; text: "确定"
                    onClicked: {
                        const pid = mockChk.checked ? "mock" : (dlg.probeIds[probeBox.currentIndex] || "jlink")
                        dlg.targetApplied({
                            elf: elfEdit.text.trim(),
                            device: devBox.editText.trim() || "STM32F407IG",
                            probe: pid,
                            probe_serial: serialEdit.text.trim(),
                            speed: Math.round(speedSpin.value),
                            poll_ms: pollMsSpin.value,
                            auto_reload_elf: autoReloadChk.checked,
                            adaptive_poll_pace: adaptiveChk.checked
                        })
                        dlg.close()
                    }
                }
            }
        }
    }
}
