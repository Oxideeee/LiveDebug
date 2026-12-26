import QtQuick
import QtQuick.Effects
import QtQuick.Controls
import QtQuick.Layouts
import LiveDebug 1.0

// 1:1 replica of Python live_debug/qt_dialogs.py::SettingsDialog (Screenshots 12, 13, 14)
Dialog {
    id: dlg
    title: "设置"
    modal: true
    anchors.centerIn: parent
    width: Math.min(620, (parent?.width || 720) - 32)
    height: Math.min(548, (parent?.height || 620) - 32)
    padding: 0
    header: Item { visible: false; height: 0 }
    footer: Item { visible: false; height: 0 }

    signal activity(string message, string level)
    required property QtObject backend
    signal configApplied(var config)
    property alias currentTabIndex: tabStack.currentIndex

    // Draft state — NOT applied live until user clicks 应用 (HANDOVER §2.2 & exerciseTheme)
    property string draftThemeId: Theme.themeId
    property string draftUiFont: String(Theme.config.ui_font || "Noto Sans CJK SC")
    property int draftUiFontSize: Number(Theme.config.ui_font_size || 10)
    property int draftLogFontSize: Number(Theme.config.log_font_size || 8)
    property string draftWaveStyle: String(Theme.config.wave_style || "散点")
    property real draftWaveLineWidth: Number(Theme.config.wave_line_width ?? 1.0)
    property bool draftAnimations: Theme.animations

    property string draftBgImage: Theme.bgImage
    property string draftBgFit: Theme.bgFit
    property int draftBgBlur: Number(Theme.config.bg_blur ?? 0)
    property real draftBgOpacity: Number(Theme.config.bg_opacity ?? 0.85)
    property real draftBgDim: Number(Theme.config.bg_dim ?? 0.25)
    property real draftWinOpacity: Theme.winOpacity

    property int draftSpeedKhz: Number(Theme.config.default_speed_khz || 4000)
    property real draftPollMs: Number(Theme.config.default_poll_ms ?? 0.5)
    property bool draftPreferHss: Theme.config.prefer_hss !== false
    property bool draftAdaptivePace: Theme.config.adaptive_poll_pace !== false
    property bool draftAutoReload: Theme.config.auto_reload_elf !== false
    property int draftWaveMaxHz: Number(Theme.config.wave_max_hz || 1000)
    property int draftExactCacheS: Number(Theme.config.exact_cache_s || 300)
    property bool draftArchiveCompress: !!Theme.config.archive_compress
    property string draftCsvMode: String(Theme.config.csv_mode || "等间隔重采样 (Ozone)")
    property int draftCsvDecimals: Number(Theme.config.csv_decimals || 9)
    property bool draftAutoCheckUpdate: Theme.config.auto_check_update !== false
    property bool syncingRate: false
    property string updateHint: ""
    property bool updatesEnabled: true
    property bool checkedOnce: false
    signal updateAvailable(var info)

    function checkForUpdates(manual) {
        if (!updatesEnabled || checkPoll.running) return
        checkedOnce = true
        if (manual) updateHint = ""
        handleCheck(JSON.parse(backend.startUpdateCheck(manual, Theme.config.skipped_update_version || "")))
    }

    function handleCheck(info) {
        checkPoll.running = info.state === "running"
        if (checkPoll.running) return
        activity(info.state === "error" ? "检查更新失败 · " + info.error :
            info.has_update ? "发现新版本 v" + info.latest : "已是最新版本 v" + info.current,
            info.state === "error" ? "error" : "ok")
        if (info.state === "error") {
            if (info.manual) updateHint = "检查更新失败：" + info.error
        } else if (info.has_update && !info.skipped) {
            updateAvailable(info)
        } else if (info.manual) {
            updateHint = "当前已是最新版本 v" + info.current
        }
    }

    Timer {
        id: checkPoll
        repeat: true
        interval: 100
        onTriggered: dlg.handleCheck(JSON.parse(dlg.backend.pollUpdateCheck()))
    }

    readonly property var fontChoices: [
        "Noto Sans CJK SC", "Microsoft YaHei", "PingFang SC",
        "Inter", "Segoe UI", "Ubuntu", "DejaVu Sans", "Monospace"
    ]
    readonly property var fitKeys: ["cover", "contain", "stretch"]
    readonly property var fitLabels: ["填充裁切 (Cover)", "完整适配 (Contain)", "拉伸填充 (Stretch)"]

    function loadDraft() {
        const c = Theme.config || ({})
        draftThemeId = String(c.theme_id || Theme.themeId)
        draftUiFont = String(c.ui_font || "Noto Sans CJK SC")
        draftUiFontSize = Number(c.ui_font_size || 10)
        draftLogFontSize = Number(c.log_font_size || 8)
        draftWaveStyle = String(c.wave_style || "散点")
        draftWaveLineWidth = Number(c.wave_line_width ?? 1.0)
        draftAnimations = c.animations !== false

        draftBgImage = String(c.bg_image || "")
        draftBgFit = String(c.bg_fit || "cover")
        draftBgBlur = Number(c.bg_blur ?? 0)
        draftBgOpacity = Number(c.bg_opacity ?? 0.85)
        draftBgDim = Number(c.bg_dim ?? 0.25)
        draftWinOpacity = Theme.winOpacity

        draftSpeedKhz = Number(c.default_speed_khz || 4000)
        draftPollMs = Number(c.default_poll_ms ?? 0.5)
        draftPreferHss = c.prefer_hss !== false
        draftAdaptivePace = c.adaptive_poll_pace !== false
        draftAutoReload = c.auto_reload_elf !== false
        draftWaveMaxHz = Number(c.wave_max_hz || 1000)
        draftExactCacheS = Number(c.exact_cache_s || 300)
        draftArchiveCompress = !!c.archive_compress
        draftCsvMode = String(c.csv_mode || "等间隔重采样 (Ozone)")
        draftCsvDecimals = Number(c.csv_decimals || 9)
        draftAutoCheckUpdate = c.auto_check_update !== false
        updateHint = ""
    }

    function commitDraft() {
        const patch = {
            theme_id: draftThemeId,
            ui_font: draftUiFont,
            ui_font_size: draftUiFontSize,
            log_font_size: draftLogFontSize,
            wave_style: draftWaveStyle,
            wave_line_width: Math.round(draftWaveLineWidth * 100) / 100,
            animations: draftAnimations,
            bg_image: draftBgImage,
            bg_fit: draftBgFit,
            bg_blur: draftBgBlur,
            bg_opacity: Math.round(draftBgOpacity * 100) / 100,
            bg_dim: Math.round(draftBgDim * 100) / 100,
            win_opacity: Math.round(draftWinOpacity * 100) / 100,
            default_speed_khz: draftSpeedKhz,
            default_poll_ms: Math.round(draftPollMs * 100) / 100,
            prefer_hss: draftPreferHss,
            adaptive_poll_pace: draftAdaptivePace,
            auto_reload_elf: draftAutoReload,
            wave_max_hz: draftWaveMaxHz,
            exact_cache_s: draftExactCacheS,
            archive_compress: draftArchiveCompress,
            csv_mode: draftCsvMode,
            csv_decimals: draftCsvDecimals,
            auto_check_update: draftAutoCheckUpdate
        }
        const parsed = JSON.parse(backend.saveUiConfig(JSON.stringify(patch)))
        if (parsed.ok) {
            Theme.loadPayload(parsed)
            backend.setPreferHss(parsed.config.prefer_hss !== false)
            configApplied(parsed.config)
            return true
        }
        return false
    }

    function splitThemeName(label) {
        const parts = String(label || "").split("·")
        return [parts[0]?.trim() || label, parts[1]?.trim() || ""]
    }

    onOpened: loadDraft()

    background: Rectangle {
        radius: Theme.radiusLg
        color: Theme.winBg
        border.width: 1
        border.color: Theme.glassBorder
    }

    ThemedFileDialog {
        id: bgPicker
        rememberKey: "bg"
        backend: dlg.backend
        title: "选择桌面背景图片"
        filterItems: [{label: "图像文件 (*.png *.jpg *.jpeg *.webp *.bmp)", exts: "png,jpg,jpeg,webp,bmp"}, {label: "所有文件 (*)", exts: ""}]
        onFileAccepted: p => dlg.draftBgImage = p
    }

    contentItem: ColumnLayout {
        anchors.fill: parent
        anchors.margins: 18
        spacing: 12

        // Header: "设置   主题 · 外观 · 背景 · 采集   ×" (Screenshots 12, 13, 14)
        RowLayout {
            Layout.fillWidth: true
            spacing: 8
            Label { text: "设置"; color: Theme.fg; font.pixelSize: 16; font.bold: true }
            Label { text: "主题 · 外观 · 背景 · 采集"; color: Theme.muted; font.pixelSize: 12 }
            Item { Layout.fillWidth: true }
            PillButton {
                compact: true; variant: "ghost"
                implicitWidth: 26; implicitHeight: 26; leftPadding: 0; rightPadding: 0
                text: "×"
                onClicked: dlg.reject()
            }
        }

        // 3 pill tabs
        RowLayout {
            Layout.fillWidth: true
            spacing: 6
            Repeater {
                model: ["主题与外观", "桌面背景", "采集与存储"]
                delegate: PillButton {
                    required property string modelData
                    required property int index
                    compact: true
                    text: modelData
                    highlighted: tabStack.currentIndex === index
                    variant: tabStack.currentIndex === index ? "tonal" : "ghost"
                    onClicked: tabStack.currentIndex = index
                }
            }
            Item { Layout.fillWidth: true }
        }

        StackLayout {
            id: tabStack
            Layout.fillWidth: true
            Layout.fillHeight: true

            // Tab 0: 主题与外观 (Screenshot 12)
            ColumnLayout {
                spacing: 10
                RowLayout {
                    Layout.fillWidth: true
                    Label { text: "配色主题"; color: Theme.fg; font.pixelSize: 12; font.bold: true }
                    Item { Layout.fillWidth: true }
                    Label { text: "UI 精选搭配"; color: Theme.muted; font.pixelSize: 11 }
                }

                // 3x4 theme grid (matching Screenshot 12)
                GridLayout {
                    Layout.fillWidth: true
                    columns: 3
                    columnSpacing: 8
                    rowSpacing: 8
                    Repeater {
                        model: Theme.presets
                        delegate: Rectangle {
                            required property var modelData
                            readonly property bool active: dlg.draftThemeId === modelData.theme_id
                            readonly property var names: dlg.splitThemeName(modelData.label)
                            Layout.fillWidth: true
                            implicitHeight: 46
                            radius: 10
                            color: modelData.head_bg
                            border.width: active ? 2 : 1
                            border.color: active ? modelData.primary : modelData.border

                            RowLayout {
                                anchors { fill: parent; leftMargin: 10; rightMargin: 8 }
                                spacing: 8
                                // Dual overlapping dots matching Python ThemeCard
                                Item {
                                    width: 24; height: 14
                                    Rectangle { x: 0; y: 1; width: 12; height: 12; radius: 6; color: modelData.win_bg; border.color: modelData.border }
                                    Rectangle { x: 9; y: 1; width: 12; height: 12; radius: 6; color: modelData.primary }
                                }
                                Column {
                                    Layout.fillWidth: true
                                    spacing: 1
                                    Label { text: names[0]; color: modelData.fg; font.pixelSize: 12; font.bold: active; elide: Text.ElideRight }
                                    Label { text: names[1] || modelData.theme_id; color: modelData.muted; font.pixelSize: 10; elide: Text.ElideRight }
                                }
                                Rectangle {
                                    visible: active
                                    width: 6; height: 6; radius: 3
                                    color: modelData.primary
                                }
                            }
                            MouseArea {
                                anchors.fill: parent
                                cursorShape: Qt.PointingHandCursor
                                onClicked: dlg.draftThemeId = modelData.theme_id
                            }
                        }
                    }
                }

                // 字体 + live preview
                RowLayout {
                    Layout.fillWidth: true; spacing: 10
                    Label { Layout.preferredWidth: 56; text: "字体"; color: Theme.muted; font.pixelSize: 12 }
                    ThemedComboBox {
                        Layout.fillWidth: true
                        model: dlg.fontChoices
                        currentIndex: Math.max(0, dlg.fontChoices.indexOf(dlg.draftUiFont))
                        onActivated: i => dlg.draftUiFont = dlg.fontChoices[i]
                    }
                }
                RowLayout {
                    Layout.fillWidth: true; spacing: 10
                    Item { Layout.preferredWidth: 56; height: 1 }
                    Label {
                        text: "Aa 123 中文 0x20000000"
                        font.family: dlg.draftUiFont
                        font.pixelSize: Math.max(11, dlg.draftUiFontSize + 2)
                        color: Theme.fg
                    }
                }

                // 字号 (pt): 界面 10 | 日志 8
                RowLayout {
                    Layout.fillWidth: true; spacing: 8
                    Label { Layout.preferredWidth: 56; text: "字号 (pt)"; color: Theme.muted; font.pixelSize: 12 }
                    Label { text: "界面"; color: Theme.muted; font.pixelSize: 12 }
                    ThemedSpinBox {
                        Layout.preferredWidth: 84; from: 8; to: 18; stepSize: 1; decimals: 0
                        value: dlg.draftUiFontSize
                        onValueEdited: v => dlg.draftUiFontSize = Math.round(v)
                    }
                    Label { text: "日志"; color: Theme.muted; font.pixelSize: 12 }
                    ThemedSpinBox {
                        Layout.preferredWidth: 84; from: 7; to: 16; stepSize: 1; decimals: 0
                        value: dlg.draftLogFontSize
                        onValueEdited: v => dlg.draftLogFontSize = Math.round(v)
                    }
                    Item { Layout.fillWidth: true }
                }

                // 默认波形 + 线宽
                RowLayout {
                    Layout.fillWidth: true; spacing: 8
                    Label { Layout.preferredWidth: 56; text: "默认波形"; color: Theme.muted; font.pixelSize: 12 }
                    ThemedComboBox {
                        Layout.fillWidth: true
                        model: ["散点", "折线", "阶跃"]
                        currentIndex: Math.max(0, model.indexOf(dlg.draftWaveStyle))
                        onActivated: i => dlg.draftWaveStyle = model[i]
                    }
                    Label { text: "线宽"; color: Theme.muted; font.pixelSize: 12 }
                    ThemedSpinBox {
                        Layout.preferredWidth: 96; from: 0.5; to: 4.0; stepSize: 0.25; decimals: 2; suffix: " px"
                        value: dlg.draftWaveLineWidth
                        onValueEdited: v => dlg.draftWaveLineWidth = v
                    }
                }

                RowLayout {
                    Layout.fillWidth: true; spacing: 10
                    Item { Layout.preferredWidth: 56; height: 1 }
                    ThemedCheckBox {
                        text: "启用界面平滑动效"
                        checked: dlg.draftAnimations
                        onToggled: dlg.draftAnimations = checked
                    }
                }
            }

            // Tab 1: 桌面背景 (Screenshot 13)
            ColumnLayout {
                spacing: 12
                // Top live preview banner
                Rectangle {
                    Layout.fillWidth: true
                    implicitHeight: 92
                    radius: Theme.radiusMd
                    color: Theme.winBg
                    border.color: Theme.glassBorder
                    clip: true
                    Canvas {
                        id: previewAura
                        anchors.fill: parent
                        visible: dlg.draftBgImage.length === 0
                        onVisibleChanged: if (visible) requestPaint()
                        onPaint: {
                            const c = getContext("2d")
                            c.fillStyle = Theme.winBg; c.fillRect(0, 0, width, height)
                            const g = c.createRadialGradient(width*0.5, height*0.5, 0, width*0.5, height*0.5, width*0.55)
                            g.addColorStop(0.0, Theme.withAlpha(Theme.primaryContainer, 0.5))
                            g.addColorStop(1.0, "transparent")
                            c.fillStyle = g; c.fillRect(0, 0, width, height)
                        }
                    }
                    Image {
                        anchors.fill: parent
                        visible: dlg.draftBgImage.length > 0
                        source: dlg.draftBgImage ? dlg.backend.localFile(dlg.draftBgImage) : ""
                        opacity: dlg.draftBgOpacity
                        layer.enabled: visible && dlg.draftBgBlur > 0
                        layer.effect: MultiEffect {
                            blurEnabled: true
                            blurMax: 64
                            blur: Math.min(1.0, dlg.draftBgBlur / 40.0)
                        }
                        fillMode: dlg.draftBgFit === "contain" ? Image.PreserveAspectFit : dlg.draftBgFit === "stretch" ? Image.Stretch : Image.PreserveAspectCrop
                    }
                    Rectangle {
                        anchors.fill: parent
                        color: Theme.withAlpha("#000000", dlg.draftBgDim)
                        visible: dlg.draftBgImage.length > 0
                    }
                }

                RowLayout {
                    Layout.fillWidth: true; spacing: 8
                    Label { Layout.preferredWidth: 68; text: "背景图片"; color: Theme.muted; font.pixelSize: 12 }
                    ThemedTextField {
                        Layout.fillWidth: true; readOnly: true
                        text: dlg.draftBgImage || "默认内置背景 (Gemini 柔光渐变)"
                    }
                    PillButton { compact: true; variant: "primary"; text: "导入图片…"; onClicked: bgPicker.open() }
                    PillButton { compact: true; variant: "ghost"; text: "清除图片"; onClicked: dlg.draftBgImage = "" }
                }

                RowLayout {
                    Layout.fillWidth: true; spacing: 8
                    Label { Layout.preferredWidth: 68; text: "铺放方式"; color: Theme.muted; font.pixelSize: 12 }
                    ThemedComboBox {
                        Layout.fillWidth: true
                        model: dlg.fitLabels
                        currentIndex: Math.max(0, dlg.fitKeys.indexOf(dlg.draftBgFit))
                        onActivated: i => dlg.draftBgFit = dlg.fitKeys[i]
                    }
                }

                // 4 slider + spinbox rows (背景模糊 / 图片透明度 / 遮罩浓度 / 窗口不透明度)
                RowLayout {
                    Layout.fillWidth: true; spacing: 8
                    Label { Layout.preferredWidth: 68; text: "背景模糊"; color: Theme.muted; font.pixelSize: 12 }
                    ThemedSlider { Layout.fillWidth: true; from: 0; to: 40; stepSize: 1; value: dlg.draftBgBlur; onMoved: dlg.draftBgBlur = Math.round(value) }
                    ThemedSpinBox { Layout.preferredWidth: 82; from: 0; to: 40; stepSize: 1; decimals: 0; suffix: " px"; value: dlg.draftBgBlur; onValueEdited: v => dlg.draftBgBlur = Math.round(v) }
                }
                RowLayout {
                    Layout.fillWidth: true; spacing: 8
                    Label { Layout.preferredWidth: 68; text: "图片透明度"; color: Theme.muted; font.pixelSize: 12 }
                    ThemedSlider { Layout.fillWidth: true; from: 0; to: 100; stepSize: 1; value: Math.round(dlg.draftBgOpacity * 100); onMoved: dlg.draftBgOpacity = value / 100.0 }
                    ThemedSpinBox { Layout.preferredWidth: 82; from: 0; to: 100; stepSize: 5; decimals: 0; suffix: "%"; value: Math.round(dlg.draftBgOpacity * 100); onValueEdited: v => dlg.draftBgOpacity = v / 100.0 }
                }
                RowLayout {
                    Layout.fillWidth: true; spacing: 8
                    Label { Layout.preferredWidth: 68; text: "遮罩浓度"; color: Theme.muted; font.pixelSize: 12 }
                    ThemedSlider { Layout.fillWidth: true; from: 0; to: 85; stepSize: 1; value: Math.round(dlg.draftBgDim * 100); onMoved: dlg.draftBgDim = value / 100.0 }
                    ThemedSpinBox { Layout.preferredWidth: 82; from: 0; to: 85; stepSize: 5; decimals: 0; suffix: "%"; value: Math.round(dlg.draftBgDim * 100); onValueEdited: v => dlg.draftBgDim = v / 100.0 }
                }
                RowLayout {
                    Layout.fillWidth: true; spacing: 8
                    Label { Layout.preferredWidth: 68; text: "窗口不透明度"; color: Theme.muted; font.pixelSize: 12 }
                    ThemedSlider { Layout.fillWidth: true; from: 60; to: 100; stepSize: 1; value: Math.round(dlg.draftWinOpacity * 100); onMoved: dlg.draftWinOpacity = value / 100.0 }
                    ThemedSpinBox { Layout.preferredWidth: 82; from: 60; to: 100; stepSize: 2; decimals: 0; suffix: "%"; value: Math.round(dlg.draftWinOpacity * 100); onValueEdited: v => dlg.draftWinOpacity = v / 100.0 }
                }
                Item { Layout.fillHeight: true }
            }

            // Tab 2: 采集与存储 (Screenshot 14)
            ScrollView {
                clip: true
                contentWidth: availableWidth
                ColumnLayout {
                    width: parent.width
                    spacing: 9

                    RowLayout {
                        Layout.fillWidth: true; spacing: 10
                        Label { Layout.preferredWidth: 92; text: "默认 SWD 时钟"; color: Theme.muted; font.pixelSize: 12 }
                        ThemedSpinBox {
                            Layout.fillWidth: true; from: 100; to: 50000; stepSize: 500; decimals: 0; suffix: " kHz"
                            value: dlg.draftSpeedKhz
                            onValueEdited: v => dlg.draftSpeedKhz = Math.round(v)
                        }
                    }
                    RowLayout {
                        Layout.fillWidth: true; spacing: 10
                        Label { Layout.preferredWidth: 92; text: "默认采样周期"; color: Theme.muted; font.pixelSize: 12 }
                        ThemedSpinBox {
                            Layout.fillWidth: true; from: 0.10; to: 5000; stepSize: 0.5; decimals: 2; suffix: " ms"
                            value: dlg.draftPollMs
                            onValueEdited: v => dlg.draftPollMs = v
                        }
                        Label { text: "≈"; color: Theme.muted }
                        ThemedSpinBox {
                            Layout.fillWidth: true; from: 0.2; to: 10000; stepSize: 50; decimals: 1; suffix: " Hz"
                            value: 1000.0 / Math.max(0.10, dlg.draftPollMs)
                            onValueEdited: v => dlg.draftPollMs = Math.max(0.10, Math.min(5000.0, 1000.0 / Math.max(0.2, v)))
                        }
                    }
                    RowLayout {
                        Layout.fillWidth: true; spacing: 10
                        Item { Layout.preferredWidth: 92; height: 1 }
                        ColumnLayout {
                            spacing: 6
                            ThemedCheckBox { text: "优先使用 J-Link HSS 硬件高速采样 (支持探针自动开启)"; checked: dlg.draftPreferHss; onToggled: dlg.draftPreferHss = checked }
                            ThemedCheckBox { text: "SWD 超限时自动按探针极速采样 (不报跳拍)"; checked: dlg.draftAdaptivePace; onToggled: dlg.draftAdaptivePace = checked }
                            ThemedCheckBox { text: "监听当前 ELF 变更并自动热重载符号与地址"; checked: dlg.draftAutoReload; onToggled: dlg.draftAutoReload = checked }
                        }
                    }
                    RowLayout {
                        Layout.fillWidth: true; spacing: 10
                        Label { Layout.preferredWidth: 92; text: "波形刷新上限"; color: Theme.muted; font.pixelSize: 12 }
                        ThemedSpinBox { Layout.fillWidth: true; from: 10; to: 2000; stepSize: 50; decimals: 0; suffix: " Hz"; value: dlg.draftWaveMaxHz; onValueEdited: v => dlg.draftWaveMaxHz = Math.round(v) }
                    }
                    RowLayout {
                        Layout.fillWidth: true; spacing: 10
                        Label { Layout.preferredWidth: 92; text: "精确缓存时长"; color: Theme.muted; font.pixelSize: 12 }
                        ThemedSpinBox { Layout.fillWidth: true; from: 10; to: 3600; stepSize: 30; decimals: 0; suffix: " s"; value: dlg.draftExactCacheS; onValueEdited: v => dlg.draftExactCacheS = Math.round(v) }
                    }
                    RowLayout {
                        Layout.fillWidth: true; spacing: 10
                        Item { Layout.preferredWidth: 92; height: 1 }
                        ThemedCheckBox { text: "开启归档压缩 (长时采集降内存)"; checked: dlg.draftArchiveCompress; onToggled: dlg.draftArchiveCompress = checked }
                    }
                    RowLayout {
                        Layout.fillWidth: true; spacing: 10
                        Label { Layout.preferredWidth: 92; text: "CSV 导出模式"; color: Theme.muted; font.pixelSize: 12 }
                        ThemedComboBox {
                            Layout.fillWidth: true
                            model: ["等间隔重采样 (Ozone)", "原始采样时间戳"]
                            currentIndex: dlg.draftCsvMode === "raw" ? 1 : Math.max(0, model.indexOf(dlg.draftCsvMode))
                            onActivated: i => dlg.draftCsvMode = model[i]
                        }
                    }
                    RowLayout {
                        Layout.fillWidth: true; spacing: 10
                        Label { Layout.preferredWidth: 92; text: "CSV 小数精度"; color: Theme.muted; font.pixelSize: 12 }
                        ThemedSpinBox { Layout.fillWidth: true; from: 3; to: 15; stepSize: 1; decimals: 0; suffix: " 位"; value: dlg.draftCsvDecimals; onValueEdited: v => dlg.draftCsvDecimals = Math.round(v) }
                    }
                    RowLayout {
                        Layout.fillWidth: true; spacing: 10
                        Label { Layout.preferredWidth: 92; text: "版本更新"; color: Theme.muted; font.pixelSize: 12 }
                        ThemedCheckBox { Layout.fillWidth: true; text: "启动时自动检查最新版本"; checked: dlg.draftAutoCheckUpdate; onToggled: dlg.draftAutoCheckUpdate = checked }
                        PillButton {
                            compact: true; variant: "ghost"
                            enabled: dlg.updatesEnabled && !checkPoll.running
                            text: checkPoll.running ? "正在检查更新…" : "立即检查更新"
                            onClicked: dlg.checkForUpdates(true)
                        }
                    }
                    Label {
                        visible: dlg.updateHint.length > 0
                        Layout.fillWidth: true
                        wrapMode: Text.Wrap
                        textFormat: Text.PlainText
                        text: dlg.updateHint
                        color: Theme.accent
                        font.pixelSize: 11
                    }
                }
            }
        }

        // Footer: "恢复默认" ... "关闭"  [应用] (Screenshots 12, 13, 14)
        RowLayout {
            Layout.fillWidth: true
            spacing: 8
            PillButton {
                compact: true; variant: "ghost"; text: "恢复默认"
                onClicked: {
                    const parsed = JSON.parse(dlg.backend.resetUiConfig())
                    if (parsed.ok) {
                        Theme.loadPayload(parsed)
                        dlg.loadDraft()
                        dlg.backend.setPreferHss(parsed.config.prefer_hss !== false)
                        dlg.configApplied(parsed.config)
                    }
                }
            }
            Item { Layout.fillWidth: true }
            PillButton { compact: true; variant: "ghost"; text: "关闭"; onClicked: dlg.reject() }
            PillButton {
                compact: true; variant: "primary"; text: "应用"
                onClicked: {
                    dlg.commitDraft()
                    dlg.accept()
                }
            }
        }
    }
}
