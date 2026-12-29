import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import LiveDebug 1.0

// 1:1 replica of Python live_debug/qt_ai_dialog.py::AiBridgeDialog (Screenshot 11)
Popup {
    enter: PopupMotion { }
    exit: PopupMotion { closing: true }
    id: dlg
    parent: Overlay.overlay
    anchors.centerIn: parent
    modal: false
    focus: true
    closePolicy: Popup.CloseOnEscape
    width: Math.min(820, (parent?.width || 900) - 32)
    height: Math.min(672, (parent?.height || 720) - 24)
    padding: 0

    required property QtObject backend
    required property string projectSource

    required property string device
    required property string probeName
    required property string elfPath
    required property string svdPath
    required property var watches
    signal toast(string msg)
    signal activity(string message, string level)
    signal refreshContext()
    readonly property string toolNames: "ld_get_state / ld_search_symbols / ld_get_code_location / ld_read_snapshot / ld_analyze_wave / ld_read_svd / ld_diagnose_fault / ld_read_rtt / ld_manage_window / ld_manage_watch / ld_bind_plots / ld_bind_pose / ld_batch / ld_write_vars / ld_inject_signal / ld_bind_external_policy / ld_emergency_stop / ld_probe_control / ld_manage_capsule / ld_manage_math / ld_preview_math / ld_manage_versions / ld_restore_version / ld_list_operations / ld_blackbox / ld_fit_model / ld_manage_identification / ld_compare_shadow / ld_manage_tuning / ld_apply_tuning / ld_rollback_tuning / ld_frequency_response / ld_identify_system / ld_find_resonance / ld_analyze_delay / ld_manage_filter / ld_preview_filter / ld_compare_filter / ld_export_filter / ld_analyze_spectrogram / ld_manage_response / ld_analyze_response / ld_manage_experiments / ld_compare_experiments / ld_manage_trigger / ld_create_algorithm / ld_update_algorithm / ld_compile_algorithm / ld_bind_algorithm / ld_run_algorithm / ld_set_algorithm_params / ld_test_algorithm / ld_compare_algorithm"
    readonly property string prompt:
        "你是连接到 LiveDebug 嵌入式实时调试器的 AI 控制与诊断工程师。\n当前上下文：芯片 `" +
        (device || "STM32F407IG") +
        "` | 探针 `" +
        (probeName || "（未连接探针）") +
        "` | ELF `" +
        (elfPath || "（尚未加载 ELF）") +
        "` | SVD `" +
        (svdPath || "（未加载 SVD）") +
        "`\n当前观测变量：[" +
        (watches.slice(0, 10).map(w => w.name || "").join(", ") || "（空）") +
        "] | 权限状态：" +
        (allowWrite ? "已解锁实写" : "只读保护中（write_unlocked=False）") +
        "\n\n工作守则（务必遵守）：\n1. 优先使用 MCP 工具（或 POST http://127.0.0.1:" +
        bridgePort +
        "/command）；不要凭空猜测变量名、地址或当前值，先调用 ld_get_state / ld_search_symbols / ld_read_snapshot 获取事实（含 decl_file/decl_line 定义行号）。\n2. 给变量绑定神经网络（PyTorch/ONNX）或 LQR/正弦信号时：\n   - 默认先用 mode='shadow' 在波形图产生 nn.* / ai.* 对比曲线，确认曲线合理且设置了 [min, max] 硬限幅，再由用户打开「允许 AI 写入目标内存」切换 mode='write'。\n   - 实机 write 由 Rust 探针线程直接写入（默认 1000 Hz，最高 2000 Hz），请查看 actual_write_hz / p95_dt_ms / max_dt_ms。极窄滤波或高 Kd 对象（如 TD h ≤ 1.5 ms）做连续扫频或正弦精度验收时，请关注 USB 探针约 1 ms 的帧粒度，必要时使用板端连续波形或放宽滤波步长。\n   - 外部 Python/PyTorch 推理循环务必使用单次往返端点 POST http://127.0.0.1:" +
        bridgePort +
        "/controller/step；简单正弦/方波/LQR/导出 MLP(.npz/.json) 直接调用 ld_inject_signal。\n3. 读外设寄存器优先保持 include_side_effect=false，避免误清中断标志或弹出 FIFO。\n4. 多步界面编排（开 3D 窗、绑四元数、展开结构体、分配波形子图）尽量用 ld_batch 一次完成；任何异常震荡立即调用 ld_emergency_stop。\n5. F(x) 先用 ld_preview_math 验证，复杂算法先编译并用已知样本测试，再绑定并启动。输出只读。级联删除或替换前先向用户确认。\n\n可用工具：" +
        toolNames

    function copyPrompt() {
        backend.copyTable(prompt)
        toast("已复制 AI 提示词")
    }
    function action(label, raw, level) {
        const result = JSON.parse(raw)
        if (result.error) {
            activity(label + "失败 · " + result.error, "error")
            syncStatus("")
            return
        }
        syncStatus(raw)
        activity(label, level || "ok")
    }

    property bool running: false
    property int bridgePort: 8770
    property bool allowWrite: false
    property int injectionCount: 0
    property int alarms: 0
    property int externalCount: 0
    property var callLogs: []

    function syncStatus(rawJson) {
        try {
            const st = JSON.parse(rawJson || backend.guiBridgeStatus())
            running = !!st.running
            if (st.port && st.running) bridgePort = st.port
            allowWrite = !!st.allow_write
            injectionCount = Number(st.injection_count || 0)
            externalCount = Number(st.external_count || 0)
            alarms = Number(st.watchdog_count || 0)
            callLogs = (st.logs || []).reverse()
            if (st.error) toast(st.error)
        } catch (e) {}
    }

    Timer {
        interval: 250
        repeat: true
        running: dlg.visible
        onTriggered: dlg.syncStatus("")
    }

    onOpened: syncStatus("")

    readonly property string apiSnippet:
        "# 方式 A1: 本地注入正弦参考波 (不修改 MCU 内存)\n" +
        "# POST http://127.0.0.1:" + bridgePort + "/command\n" +
        "{\"command\":\"ld_inject_signal\",\"args\":{\n" +
        "  \"id\":\"ref_sine\",\"kind\":\"sine\",\"mode\":\"shadow\",\n" +
        "  \"target\":\"kp_pos\",\"amp\":0.8,\"freq_hz\":2.0,\"offset\":1.0\n" +
        "}}\n\n" +
        "# 方式 A2: 外部神经网络闭环推理步进 (PyTorch / ONNX / NumPy)\n" +
        "import json, urllib.request\n" +
        "req = urllib.request.Request(\n" +
        "  \"http://127.0.0.1:" + bridgePort + "/controller/step\",\n" +
        "  data=json.dumps({\"id\":\"nn_ctrl\",\"outputs\":[u_pred]}).encode(),\n" +
        "  headers={\"Content-Type\":\"application/json\"},\n" +
        ")\n" +
        "res = json.loads(urllib.request.urlopen(req).read())\n" +
        "obs = res[\"inputs\"] # 最新 MCU 变量观测快照"

    readonly property string curlSnippet:
        "curl -X POST http://127.0.0.1:" + bridgePort + "/command \\\n" +
        "  -H \"Content-Type: application/json\" \\\n" +
        "  -d '{\"command\":\"ld_get_state\"}'\n\n" +
        "# 例: 顺序批处理打开 3D 视图 + 绑定四元数 + 打开波形分屏\n" +
        "curl -X POST http://127.0.0.1:" + bridgePort + "/command \\\n" +
        "  -H \"Content-Type: application/json\" \\\n" +
        "  -d '{\"command\":\"ld_batch\",\"args\":{\"commands\":[\n" +
        "    {\"command\":\"ld_bind_pose\",\"args\":{\"mode\":\"q1\",\"bindings\":{\"q\":\"imu_quat\"}}},\n" +
        "    {\"command\":\"ld_bind_plots\",\"args\":{\"plot_type\":\"wave\",\"vars\":[\"imu_quat\",\"sin_5hz\"],\"subplot_count\":2,\"subplots\":{\"sin_5hz\":1}}}\n" +
        "  ]}}'"

    background: GlassPanel {}

    ColumnLayout {
        anchors.fill: parent
        anchors.margins: 18
        spacing: 12

        // Header: "AI 调试接口 [未启动网桥]   [复制 AI 提示词]  ×" (Screenshot 11)
        RowLayout {
            Layout.fillWidth: true
            spacing: 8
            Label { text: "AI 调试接口"; color: Theme.fg; font.pixelSize: 16; font.bold: true }
            Rectangle {
                implicitWidth: stLbl.implicitWidth + 14
                implicitHeight: 22
                radius: 11
                color: dlg.running ? Theme.withAlpha(Theme.ok, 0.2) : Theme.withAlpha(Theme.entryBg, 0.9)
                border.color: dlg.running ? Theme.ok : Theme.glassBorder
                Label {
                    id: stLbl
                    anchors.centerIn: parent
                    font.pixelSize: 11
                    font.bold: dlg.running
                    color: dlg.running ? Theme.ok : Theme.muted
                    text: dlg.running ? ("运行中 :" + dlg.bridgePort) : "未启动网桥"
                }
            }
            Item { Layout.fillWidth: true }
            PillButton {
                compact: true; text: "复制 AI 提示词"
                onClicked: dlg.copyPrompt()
            }
            PillButton {
                compact: true; variant: "ghost"
                implicitWidth: 26; implicitHeight: 26; leftPadding: 0; rightPadding: 0
                text: "×"
                onClicked: dlg.close()
            }
        }

        Label {
            Layout.fillWidth: true
            color: Theme.muted
            font.pixelSize: 12
            text: "AI 可只读分析变量/寄存器/HardFault、编排波形与 3D 视图，并以影子对比或解锁后的实机模式注入闭环信号与神经网络策略。"
        }

        ScrollView {
            id: cards
            Layout.fillWidth: true
            Layout.fillHeight: true
            clip: true
            contentWidth: availableWidth
            ColumnLayout {
                width: cards.availableWidth
                spacing: 12
                // Top two cards side-by-side (方式 A + 方式 B)
                RowLayout {
                    Layout.fillWidth: true
                    Layout.preferredHeight: 360
                    spacing: 12

                    // Top-Left Card: 方式 A · 本地闭环与波形脚本
                    Rectangle {
                        Layout.fillWidth: true
                        Layout.fillHeight: true
                        radius: Theme.radiusMd
                        color: Theme.withAlpha(Theme.headBg, 0.78)
                        border.color: Theme.glassBorder
                        ColumnLayout {
                            anchors.fill: parent; anchors.margins: 12; spacing: 8
                            Label { text: "方式 A · 本地闭环与波形脚本"; color: Theme.fg; font.pixelSize: 13; font.bold: true }
                            Label {
                                Layout.fillWidth: true; wrapMode: Text.Wrap
                                color: Theme.muted; font.pixelSize: 11
                                text: "由外部 PyTorch/NumPy 进程高频推理回注，或直接调用内建正弦/LQR/MLP 闭环引擎。"
                            }
                            Rectangle {
                                Layout.fillWidth: true; Layout.fillHeight: true
                                radius: Theme.radiusSm; color: Theme.plotBg; border.color: Theme.withAlpha(Theme.border, 0.45)
                                ScrollView {
                                    anchors.fill: parent; anchors.margins: 8; clip: true
                                    TextArea {
                                        readOnly: true; background: null
                                        font.family: "monospace"; font.pixelSize: 10
                                        color: Theme.fg; text: dlg.apiSnippet
                                    }
                                }
                            }
                            RowLayout {
                                Layout.fillWidth: true; spacing: 8
                                PillButton {
                                    compact: true; text: "复制 API 说明"
                                    onClicked: { dlg.backend.copyTable(dlg.apiSnippet); dlg.toast("已复制 API 说明") }
                                }
                                PillButton {
                                    compact: true; text: "插入影子波形示例"
                                    onClicked: dlg.action("插入影子波形示例", dlg.backend.guiBridgeInjectShadow())
                                }
                            }
                        }
                    }

                    // Top-Right Card: 方式 B · 本地网桥 / MCP 接入
                    Rectangle {
                        Layout.fillWidth: true
                        Layout.fillHeight: true
                        radius: Theme.radiusMd
                        color: Theme.withAlpha(Theme.headBg, 0.78)
                        border.color: Theme.glassBorder
                        ColumnLayout {
                            anchors.fill: parent; anchors.margins: 12; spacing: 8
                            Label { text: "方式 B · 本地网桥 / MCP 接入"; color: Theme.fg; font.pixelSize: 13; font.bold: true }
                            RowLayout {
                                Layout.fillWidth: true; spacing: 6
                                Label { text: "监听地址 http://127.0.0.1:"; color: Theme.muted; font.pixelSize: 12 }
                                ThemedSpinBox {
                                    id: portSpin
                                    Layout.preferredWidth: 86
                                    from: 1024; to: 65535; stepSize: 1; decimals: 0
                                    controlled: true
                                    value: dlg.bridgePort
                                    enabledInput: !dlg.running
                                    onValueEdited: v => dlg.bridgePort = Math.round(v)
                                }
                                Item { Layout.fillWidth: true }
                            }
                            RowLayout {
                                Layout.fillWidth: true; spacing: 8
                                PillButton {
                                    compact: true
                                    variant: dlg.running ? "ok" : "primary"
                                    text: dlg.running ? "■ 停止 AI 网桥" : "▶ 启动 AI 网桥"
                                    onClicked: {
                                        if (dlg.running) dlg.action("停止 AI 网桥", dlg.backend.guiBridgeStop())
                                        else dlg.action("启动 AI 网桥 · 127.0.0.1:" + dlg.bridgePort, dlg.backend.guiBridgeStart(dlg.bridgePort, dlg.allowWrite))
                                    }
                                }
                                PillButton {
                                    compact: true
                                    variant: "danger"
                                    text: "■ 急停全部注入"
                                    onClicked: {
                                        dlg.action("已急停全部注入与外部策略", dlg.backend.guiBridgeEmergencyStop(), "warn")
                                    }
                                }
                            }
                            ThemedCheckBox {
                                text: "允许 AI 写入目标内存与内核控制 (方案 X)"
                                checked: dlg.allowWrite
                                onToggled: dlg.action(checked ? "已解锁实写" : "已恢复只读保护", dlg.backend.guiBridgeSetWrite(checked), checked ? "warn" : "ok")
                            }
                            Label {
                                Layout.fillWidth: true; font.pixelSize: 11; color: dlg.allowWrite ? Theme.warn : Theme.muted
                                text: (dlg.allowWrite ? "已解锁写入 · " : "只读+影子模式 · ") +
                                      dlg.injectionCount + " 路内建注入 / " + dlg.externalCount + " 路外部策略 · 看门狗告警 " + dlg.alarms
                            }
                            Label {
                                Layout.fillWidth: true; wrapMode: Text.Wrap; font.pixelSize: 10; color: Theme.muted
                                text: "网桥严格仅监听 127.0.0.1；支持 MCP stdio (./desktop/run.sh --mcp) 与 Streamable HTTP (/mcp)。"
                            }
                            RowLayout {
                                Layout.fillWidth: true; spacing: 8
                                PillButton {
                                    compact: true; text: "复制 MCP 配置 (JSON)"
                                    onClicked: {
                                        const cfg = JSON.stringify({
                                            mcpServers: {
                                                livedebug: {
                                                    url: "http://127.0.0.1:" + dlg.bridgePort + "/mcp"
                                                }
                                            }
                                        }, null, 2)
                                        dlg.backend.copyTable(cfg)
                                        dlg.toast("已复制 MCP 配置 JSON")
                                    }
                                }
                                PillButton {
                                    compact: true; text: "复制 MCP 启动命令"
                                    onClicked: {
                                        dlg.backend.copyTable("./desktop/run.sh --mcp --monitor=demo " + (dlg.projectSource || "<project.livedebug>"))
                                        dlg.toast("已复制 MCP 启动命令")
                                    }
                                }
                            }
                            Rectangle {
                                Layout.fillWidth: true; Layout.fillHeight: true
                                radius: Theme.radiusSm; color: Theme.plotBg; border.color: Theme.withAlpha(Theme.border, 0.45)
                                ScrollView {
                                    anchors.fill: parent; anchors.margins: 8; clip: true
                                    TextArea {
                                        readOnly: true; background: null
                                        font.family: "monospace"; font.pixelSize: 10
                                        color: dlg.callLogs.length ? Theme.fg : Theme.muted
                                        text: dlg.callLogs.length ? dlg.callLogs.join("\n") : "最近 AI 工具调用记录将显示在这里…"
                                    }
                                }
                            }
                        }
                    }
                }

                // Bottom Card: 外部 AI / HTTP 脚本调用 (Screenshot 11)
                Rectangle {
                    Layout.fillWidth: true
                    Layout.preferredHeight: 212
                    radius: Theme.radiusMd
                    color: Theme.withAlpha(Theme.headBg, 0.78)
                    border.color: Theme.glassBorder
                    ColumnLayout {
                        anchors.fill: parent; anchors.margins: 12; spacing: 6
                        Label { text: "外部 AI / HTTP 脚本调用"; color: Theme.fg; font.pixelSize: 13; font.bold: true }
                        Rectangle {
                            Layout.fillWidth: true; Layout.fillHeight: true
                            radius: Theme.radiusSm; color: Theme.plotBg; border.color: Theme.withAlpha(Theme.border, 0.45)
                            ScrollView {
                                anchors.fill: parent; anchors.margins: 8; clip: true
                                TextArea {
                                    readOnly: true; background: null
                                    font.family: "monospace"; font.pixelSize: 10
                                    color: Theme.fg; text: dlg.curlSnippet
                                }
                            }
                        }
                        Label {
                            Layout.fillWidth: true; wrapMode: Text.Wrap; font.pixelSize: 10; color: Theme.muted
                            text: "可用命令: " + dlg.toolNames + " · GET /schema 返回完整 JSON Schema"
                        }
                    }
                }
                Rectangle {
                    Layout.fillWidth: true
                    Layout.preferredHeight: 290
                    radius: Theme.radiusMd
                    color: Theme.withAlpha(Theme.headBg, 0.78)
                    border.color: Theme.glassBorder
                    ColumnLayout {
                        anchors.fill: parent
                        anchors.margins: 12
                        RowLayout {
                            Layout.fillWidth: true
                            Label { text: "给 AI 的提示词"; color: Theme.fg; font.pixelSize: 13; font.bold: true }
                            Item { Layout.fillWidth: true }
                            PillButton {
                                compact: true; variant: "ghost"; text: "刷新上下文"
                                onClicked: { dlg.refreshContext(); dlg.syncStatus(""); dlg.toast("已刷新上下文") }
                            }
                            PillButton { compact: true; text: "复制提示词"; onClicked: dlg.copyPrompt() }
                        }
                        ScrollView {
                            Layout.fillWidth: true
                            Layout.fillHeight: true
                            clip: true
                            contentWidth: availableWidth
                            TextArea {
                                id: promptArea
                                text: dlg.prompt
                                readOnly: true
                                selectByMouse: true
                                wrapMode: TextEdit.Wrap
                                color: Theme.fg
                                background: Rectangle { color: Theme.plotBg; radius: Theme.radiusSm }
                            }
                        }
                    }
                }
            }
        }
    }
    function promptReady() {
        return cards.contentHeight > cards.height && promptArea.height > 0 && promptArea.width > 0 &&
            promptArea.text === prompt && prompt.includes("4. 多步界面编排") && toolNames.split(" / ").length === 30
    }
}
