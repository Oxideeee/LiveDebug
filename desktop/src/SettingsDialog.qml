import QtQuick
import QtQuick.Effects
import QtQuick.Controls
import QtQuick.Layouts
import LiveDebug 1.0

// Settings stay local until commitDraft succeeds.
Dialog {
    enter: PopupMotion { }
    exit: PopupMotion { closing: true }
    id: dlg
    title: "设置"
    modal: true
    anchors.centerIn: parent
    width: Math.min(720, (parent?.width || 720) - 32)
    height: Math.min(640, (parent?.height || 620) - 32)
    padding: 0
    header: Item { visible: false; height: 0 }
    footer: Item { visible: false; height: 0 }

    signal activity(string message, string level)
    required property QtObject backend
    signal configApplied(var config)
    property alias currentTabIndex: tabStack.currentIndex

    // Draft state — NOT applied live until user clicks 应用 (HANDOVER §2.2 & exerciseTheme)
    property var draftComponents: Theme.componentKeys(Theme.config)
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

    function loadDraft(c = Theme.config) {
        themeError = ""
        draftComponents = Theme.componentKeys(c)
        draftCustom = (c.custom_themes || []).slice()
        draftContrast = c.ui_contrast ?? 100
        draftGlass = c.glass_opacity ?? 92
        draftPanelAnimMs = c.panel_anim_ms ?? 240
        draftThemeId = String(c.theme_id || "dark")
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
        draftWinOpacity = c.win_opacity ?? 1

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
            add_components: draftComponents,
            theme_id: draftThemeId,
            custom_themes: draftCustom,
            ui_contrast: draftContrast,
            glass_opacity: draftGlass,
            panel_anim_ms: draftPanelAnimMs,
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
        themeError = parsed.error || "保存失败"
        return false
    }

    onAboutToShow: loadDraft()

    property var draftCustom: []
    property int draftContrast: 100
    property int draftGlass: 92
    property int draftPanelAnimMs: 240
    property string themeError: ""
    readonly property var choices: Theme.presets.filter(p => p.builtin).concat(draftCustom)
    readonly property var current: choices.find(p => p.theme_id === draftThemeId) || choices[0]
    function nextId() {
        let n = 1
        while (choices.some(p => p.theme_id === "custom-" + n)) ++n
        return "custom-" + n
    }
    function themeSeeds(p) {
        const keys = ["theme_id","label","theme","win_bg","plot_bg","head_bg","fg","primary","primary_container"]
        const result = {builtin: false}
        for (const key of keys) result[key] = p[key]
        return result
    }
    function putTheme(p) {
        p = themeSeeds(p)
        const next = draftCustom.slice()
        const i = next.findIndex(t => t.theme_id === p.theme_id)
        if (i < 0) next.push(p)
        else next[i] = p
        draftCustom = next
        draftThemeId = p.theme_id
        themeError = ""
        Qt.callLater(revealSelection)
    }
    function revealSelection() {
        if (!visible || !appearance.visible) return
        const card = cards.itemAt(choices.findIndex(p => p.theme_id === draftThemeId))
        if (!card) return
        const view = appearance.contentItem
        const top = card.y + themeGrid.y
        if (top < view.contentY) view.contentY = Math.max(0, top - 8)
        else if (top + card.height > view.contentY + view.height)
            view.contentY = top + card.height - view.height + 8
    }
    function removeTheme(id) {
        if (draftThemeId === id) draftThemeId = "dark"
        draftCustom = draftCustom.filter(p => p.theme_id !== id)
    }
    function auditAppearance(name) {
        if (name === "12_settings_motion") {
            const view = appearance.contentItem
            view.contentY = Math.max(0, view.contentHeight - view.height)
        } else if (name === "12_settings_editor") {
            editTheme(current, "copy")
        } else if (name === "12_settings_picker") {
            seedPicker.key = "primary"
            seedPicker.selectedColor = editor.seed.primary
            seedPicker.open()
        } else {
            seedPicker.close()
            editor.close()
            appearance.contentItem.contentY = 0
        }
    }
    function editTheme(p, action) {
        editor.seed = Object.assign({}, p, {
            builtin: false, theme_id: action === "edit" ? p.theme_id : nextId()
        })
        editorName.text = action === "new" ? "" : action === "edit" ? p.label : p.label.slice(0,44) + " 副本"
        editor.open()
    }
    ThemedFileDialog {
        id: themeFile
        property var exporting: null
        backend: dlg.backend
        rememberKey: "project"
        title: exporting ? "导出主题" : "导入主题"
        saveMode: !!exporting
        defaultSuffix: "json"
        defaultName: exporting ? exporting.theme_id + ".json" : ""
        filterItems: [{label: "主题 (*.json)", exts: "json"}]
        onFileAccepted: path => {
            const result = exporting ? dlg.backend.saveTextFile(path, JSON.stringify(dlg.themeSeeds(exporting),null,2))
                                     : dlg.backend.importTheme(path)
            if (result.startsWith("ERROR:")) { dlg.themeError = result.slice(6); return }
            dlg.themeError = ""
            if (!exporting) dlg.putTheme(Object.assign(JSON.parse(result), {theme_id: dlg.nextId()}))
        }
    }
    component Orbs: Row {
        id: orbs
        required property var paletteData
        spacing: -5
        Repeater {
            model: 2
            Rectangle {
                required property int index
                width: 36; height: 36; radius: 18
                border.color: Theme.withAlpha(orbs.paletteData.fg || Theme.fg,0.2)
                gradient: Gradient {
                    GradientStop { position: 0; color: index ? (orbs.paletteData.primary || Theme.primary) : (orbs.paletteData.head_bg || Theme.headBg) }
                    GradientStop { position: 1; color: index ? (orbs.paletteData.primary_container || Theme.primaryContainer) : (orbs.paletteData.win_bg || Theme.winBg) }
                }
            }
        }
    }
    Dialog {
        id: editor
        parent: Overlay.overlay
        anchors.centerIn: parent
        modal: true
        focus: true
        padding: 20
        width: Math.min(476,(parent?.width || 508)-32)
        header: null
        footer: null
        enter: PopupMotion {}
        exit: PopupMotion { closing: true }
        background: GlassPanel { underlay: true }
        property var seed: dlg.current || ({})
        function change(key, v) {
            const next = Object.assign({}, seed)
            next[key] = v
            seed = next
        }
        contentItem: ColumnLayout {
            spacing: 14
            Label { text: "自定义主题"; color: Theme.fg; font.bold: true; font.pixelSize: 16 }
            RowLayout {
                ThemedTextField { id: editorName; Layout.fillWidth: true; placeholderText: "主题名称"; maximumLength: 48 }
                ThemedComboBox {
                    Layout.preferredWidth: 104
                    model: ["深色","浅色"]
                    currentIndex: editor.seed.theme === "light" ? 1 : 0
                    onActivated: i => editor.change("theme", i ? "light" : "dark")
                }
            }
            GridLayout {
                columns: 2
                rowSpacing: 8; columnSpacing: 8
                Layout.fillWidth: true
                Repeater {
                    model: [["win_bg","桌面底色"],["plot_bg","画布背景"],["head_bg","面板表面"],
                            ["fg","文字颜色"],["primary","强调主色"],["primary_container","柔和容器色"]]
                    Rectangle {
                        required property var modelData
                        Layout.fillWidth: true
                        implicitHeight: 44
                        radius: 12; color: Theme.entryBg
                        RowLayout {
                            anchors.fill: parent; anchors.margins: 9
                            Rectangle { implicitWidth: 24; implicitHeight: 24; radius: 8; color: editor.seed[modelData[0]] || "transparent"; border.color: Theme.border }
                            Label { text: modelData[1]; color: Theme.fg; font.pixelSize: 12 }
                            Item { Layout.fillWidth: true }
                            Label { text: editor.seed[modelData[0]] || ""; color: Theme.muted; font.pixelSize: 11 }
                        }
                        MouseArea {
                            anchors.fill: parent; cursorShape: Qt.PointingHandCursor
                            onClicked: {
                                seedPicker.key = modelData[0]
                                seedPicker.selectedColor = editor.seed[seedPicker.key]
                                seedPicker.open()
                            }
                        }
                    }
                }
            }
            Item {
                Layout.fillWidth: true; implicitHeight: 110
                AuraBackdrop {
                    anchors.fill: parent
                    baseColor: editor.seed.win_bg || Theme.winBg
                    accent: editor.seed.primary || Theme.primary
                    container: editor.seed.primary_container || Theme.primaryContainer
                    dark: editor.seed.theme !== "light"
                    contrast: dlg.draftContrast/100
                }
                Rectangle {
                    anchors.fill: parent; anchors.margins: 16
                    radius: 14; color: Theme.withAlpha(editor.seed.head_bg || Theme.headBg, dlg.draftGlass/100)
                    RowLayout {
                        anchors.fill: parent; anchors.margins: 14
                        Orbs { paletteData: editor.seed }
                        Label {
                            Layout.fillWidth: true; elide: Text.ElideRight
                            text: editorName.text || "主题预览"; textFormat: Text.PlainText
                            color: editor.seed.fg || Theme.fg
                        }
                        Rectangle {
                            implicitWidth: 64; implicitHeight: 30; radius: 15
                            color: editor.seed.primary || Theme.primary
                            Label { anchors.centerIn: parent; text: "采集"; color: editor.seed.theme === "dark" ? "#0A101C" : "white" }
                        }
                    }
                }
            }
            RowLayout {
                Item { Layout.fillWidth: true }
                PillButton { text: "取消"; variant: "ghost"; onClicked: editor.reject() }
                PillButton {
                    text: "保存"; variant: "primary"; enabled: !!editorName.text.trim()
                    onClicked: {
                        dlg.putTheme(Object.assign({}, editor.seed, { label: editorName.text.trim() }))
                        editor.accept()
                    }
                }
            }
        }
    }
    ThemedColorDialog {
        id: seedPicker
        property string key
        onAccepted: editor.change(key, selectedColor.toString())
    }

    component Section: Label {
        Layout.topMargin: 8
        color: Theme.fg; font.pixelSize: 15; font.bold: true
    }
    component SettingSlider: RowLayout {
        required property string caption
        required property int minimum
        required property int maximum
        required property int currentValue
        required property int initial
        property string suffix: "%"
        signal changed(int n)
        Layout.fillWidth: true
        Label { Layout.preferredWidth: 110; text: caption; color: Theme.fg; font.pixelSize: 13 }
        ThemedSlider {
            Layout.fillWidth: true
            from: minimum; to: maximum; stepSize: 1; value: currentValue
            onMoved: parent.changed(Math.round(value))
        }
        Rectangle {
            implicitWidth: 66; implicitHeight: 26; radius: 9; color: Theme.subtleTint
            Label { anchors.centerIn: parent; text: currentValue + suffix; color: Theme.primary; font.pixelSize: 12 }
        }
        PillButton { compact: true; variant: "ghost"; text: "↺"; Accessible.name: "重置" + caption; onClicked: parent.changed(initial) }
    }

    background: GlassPanel {}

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
            Label { text: "外观 · 采集 · 组件"; color: Theme.muted; font.pixelSize: 12 }
            Item { Layout.fillWidth: true }
            PillButton {
                compact: true; variant: "ghost"
                implicitWidth: 26; implicitHeight: 26; leftPadding: 0; rightPadding: 0
                text: "×"
                onClicked: dlg.reject()
            }
        }

        // Settings tabs
        RowLayout {
            Layout.fillWidth: true
            spacing: 6
            Repeater {
                model: ["主题与外观", "桌面背景", "采集与存储", "添加组件"]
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

            onCurrentIndexChanged: tabFade.restart()
            NumberAnimation {
                id: tabFade
                target: tabStack; property: "opacity"; from: 0.45; to: 1
                duration: Theme.microAnimMs; easing.type: Easing.OutCubic
            }
            ScrollView {
                id: appearance
                clip: true
                contentWidth: availableWidth
                ColumnLayout {
                    width: appearance.availableWidth - 12
                    spacing: 10
                    RowLayout {
                        Layout.fillWidth: true
                        Section { text: "主题" }
                        Item { Layout.fillWidth: true }
                        PillButton { compact: true; text: "创建主题"; onClicked: dlg.editTheme(dlg.current, "new") }
                        PillButton { compact: true; text: "+ 导入主题"; onClicked: { themeFile.exporting = null; themeFile.open() } }
                    }
                    GridLayout {
                        id: themeGrid
                        Layout.fillWidth: true
                        columns: 3; columnSpacing: 10; rowSpacing: 10
                        Repeater {
                            id: cards
                            model: dlg.choices
                            delegate: Rectangle {
                                id: card
                                required property var modelData
                                readonly property bool selected: dlg.draftThemeId === modelData.theme_id
                                Layout.fillWidth: true; Layout.preferredWidth: 1
                                implicitHeight: 86
                                radius: 14
                                color: selected ? Theme.subtleTint : hover.hovered ? Theme.hover : Theme.glassCard
                                border.width: selected ? 2 : 1
                                border.color: selected ? Theme.primary : Theme.glassBorder
                                Behavior on color { ColorAnimation { duration: Theme.microAnimMs } }
                                HoverHandler { id: hover }
                                MouseArea {
                                    anchors.fill: parent; cursorShape: Qt.PointingHandCursor
                                    onClicked: dlg.draftThemeId = card.modelData.theme_id
                                }
                                Orbs { anchors.horizontalCenter: parent.horizontalCenter; y: 12; paletteData: card.modelData }
                                RowLayout {
                                    anchors { left: parent.left; right: parent.right; bottom: parent.bottom; leftMargin: 12; rightMargin: 6; bottomMargin: 5 }
                                    spacing: 1
                                    Label {
                                        Layout.fillWidth: true; elide: Text.ElideRight
                                        textFormat: Text.PlainText; font.pixelSize: 12
                                        text: card.modelData.label
                                        color: card.selected ? Theme.primary : Theme.fg
                                    }
                                    Repeater {
                                        model: card.modelData.builtin ? 1 : 4
                                        PillButton {
                                            required property int index
                                            compact: true; variant: "ghost"
                                            implicitWidth: 24; implicitHeight: 26
                                            leftPadding: 0; rightPadding: 0
                                            text: ["⧉","✎","⇩","×"][index]
                                            Accessible.name: ["复制","编辑","导出 JSON","删除"][index]
                                            onClicked: {
                                                const p = card.modelData
                                                if (index < 2) dlg.editTheme(p, index ? "edit" : "copy")
                                                else if (index === 2) { themeFile.exporting = p; themeFile.open() }
                                                else dlg.removeTheme(p.theme_id)
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                    Section { text: "界面" }
                    SettingSlider {
                        caption: "对比度"; minimum: 80; maximum: 140; initial: 100
                        currentValue: dlg.draftContrast; onChanged: n => dlg.draftContrast = n
                    }
                    SettingSlider {
                        caption: "毛玻璃不透明度"; minimum: 45; maximum: 100; initial: 92
                        currentValue: dlg.draftGlass; onChanged: n => dlg.draftGlass = n
                    }
                    Section { text: "面板动画" }
                    ThemedCheckBox {
                        text: "启用界面平滑动效"
                        checked: dlg.draftAnimations
                        onToggled: dlg.draftAnimations = checked
                    }
                    RowLayout {
                        Layout.fillWidth: true; spacing: 14
                        Rectangle {
                            implicitWidth: 110; implicitHeight: 64; radius: 10
                            color: Theme.entryBg; border.color: Theme.glassBorder
                            Rectangle { x: 9; y: 9; width: 60; height: 5; radius: 2; color: Theme.muted }
                            Rectangle { x: 9; y: 21; width: 92; height: 34; radius: 6; color: Theme.winBg }
                            Rectangle {
                                anchors.right: parent.right; anchors.rightMargin: 9
                                y: 21; height: 34; radius: 6; color: Theme.primary
                                property bool expanded: true
                                width: expanded ? 35 : 5
                                Behavior on width { NumberAnimation { duration: dlg.draftAnimations ? dlg.draftPanelAnimMs : 0; easing.type: Easing.OutCubic } }
                                Timer {
                                    interval: dlg.draftPanelAnimMs + 650; repeat: true
                                    running: dlg.visible && appearance.visible && dlg.draftAnimations && dlg.draftPanelAnimMs > 0
                                    onTriggered: parent.expanded = !parent.expanded
                                    onRunningChanged: if (!running) parent.expanded = true
                                }
                            }
                        }
                        SettingSlider {
                            caption: "面板动画速度"; minimum: 0; maximum: 600; initial: 240; suffix: " ms"
                            currentValue: dlg.draftPanelAnimMs; onChanged: n => dlg.draftPanelAnimMs = n
                        }
                    }
                    Section { text: "字体排版" }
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
                    // 字号 (pt): 界面 10 | 日志 8
                    RowLayout {
                        Layout.fillWidth: true; spacing: 8
                        Label { Layout.preferredWidth: 56; text: "字号 (pt)"; color: Theme.muted; font.pixelSize: 12 }
                        Label { text: "界面"; color: Theme.muted; font.pixelSize: 12 }
                        ThemedSpinBox {
                            controlled: true
                            Layout.preferredWidth: 84; from: 8; to: 18; stepSize: 1; decimals: 0
                            value: dlg.draftUiFontSize
                            onValueEdited: v => dlg.draftUiFontSize = Math.round(v)
                        }
                        Label { text: "日志"; color: Theme.muted; font.pixelSize: 12 }
                        ThemedSpinBox {
                            controlled: true
                            Layout.preferredWidth: 84; from: 7; to: 16; stepSize: 1; decimals: 0
                            value: dlg.draftLogFontSize
                            onValueEdited: v => dlg.draftLogFontSize = Math.round(v)
                        }
                        Item { Layout.fillWidth: true }
                    }

                    Rectangle {
                        Layout.fillWidth: true; implicitHeight: 92; radius: 12
                        color: Theme.isDark ? Theme.plotBg : "#151B29"
                        Column {
                            x: 18; anchors.verticalCenter: parent.verticalCenter; spacing: 5
                            Label { text: "LiveDebug   变量采集"; font.family: dlg.draftUiFont; font.pointSize: dlg.draftUiFontSize; color: "#E6EAF4" }
                            Label { text: "0x20000000   •   float   12.500"; font.family: dlg.draftUiFont; font.pointSize: dlg.draftLogFontSize; color: "#A8BDD9" }
                        }
                        Rectangle {
                            anchors.right: parent.right; anchors.rightMargin: 16; anchors.verticalCenter: parent.verticalCenter
                            width: 62; height: 26; radius: 9; color: Theme.primary
                            Label { anchors.centerIn: parent; text: "LIVE"; color: Theme.primaryText; font.bold: true }
                        }
                    }
                    Section { text: "默认波形" }
                    // 默认波形 + 线宽
                    RowLayout {
                        Layout.fillWidth: true; spacing: 8
                        Label { Layout.preferredWidth: 56; text: "样式"; color: Theme.muted; font.pixelSize: 12 }
                        ThemedComboBox {
                            Layout.fillWidth: true
                            model: ["散点", "折线", "阶跃"]
                            currentIndex: Math.max(0, model.indexOf(dlg.draftWaveStyle))
                            onActivated: i => dlg.draftWaveStyle = model[i]
                        }
                        Label { text: "线宽"; color: Theme.muted; font.pixelSize: 12 }
                        ThemedSpinBox {
                            controlled: true
                            Layout.preferredWidth: 96; from: 0.5; to: 4.0; stepSize: 0.25; decimals: 2; suffix: " px"
                            value: dlg.draftWaveLineWidth
                            onValueEdited: v => dlg.draftWaveLineWidth = v
                        }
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
                    AuraBackdrop {
                        anchors.fill: parent
                        visible: !dlg.draftBgImage
                        baseColor: dlg.current?.win_bg || Theme.winBg
                        accent: dlg.current?.primary || Theme.primary
                        container: dlg.current?.primary_container || Theme.primaryContainer
                        dark: dlg.current?.theme !== "light"
                        contrast: dlg.draftContrast/100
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
                    ThemedSpinBox { controlled: true; Layout.preferredWidth: 82; from: 0; to: 40; stepSize: 1; decimals: 0; suffix: " px"; value: dlg.draftBgBlur; onValueEdited: v => dlg.draftBgBlur = Math.round(v) }
                }
                RowLayout {
                    Layout.fillWidth: true; spacing: 8
                    Label { Layout.preferredWidth: 68; text: "图片透明度"; color: Theme.muted; font.pixelSize: 12 }
                    ThemedSlider { Layout.fillWidth: true; from: 0; to: 100; stepSize: 1; value: Math.round(dlg.draftBgOpacity * 100); onMoved: dlg.draftBgOpacity = value / 100.0 }
                    ThemedSpinBox { controlled: true; Layout.preferredWidth: 82; from: 0; to: 100; stepSize: 5; decimals: 0; suffix: "%"; value: Math.round(dlg.draftBgOpacity * 100); onValueEdited: v => dlg.draftBgOpacity = v / 100.0 }
                }
                RowLayout {
                    Layout.fillWidth: true; spacing: 8
                    Label { Layout.preferredWidth: 68; text: "遮罩浓度"; color: Theme.muted; font.pixelSize: 12 }
                    ThemedSlider { Layout.fillWidth: true; from: 0; to: 85; stepSize: 1; value: Math.round(dlg.draftBgDim * 100); onMoved: dlg.draftBgDim = value / 100.0 }
                    ThemedSpinBox { controlled: true; Layout.preferredWidth: 82; from: 0; to: 85; stepSize: 5; decimals: 0; suffix: "%"; value: Math.round(dlg.draftBgDim * 100); onValueEdited: v => dlg.draftBgDim = v / 100.0 }
                }
                RowLayout {
                    Layout.fillWidth: true; spacing: 8
                    Label { Layout.preferredWidth: 68; text: "窗口不透明度"; color: Theme.muted; font.pixelSize: 12 }
                    ThemedSlider { Layout.fillWidth: true; from: 60; to: 100; stepSize: 1; value: Math.round(dlg.draftWinOpacity * 100); onMoved: dlg.draftWinOpacity = value / 100.0 }
                    ThemedSpinBox { controlled: true; Layout.preferredWidth: 82; from: 60; to: 100; stepSize: 2; decimals: 0; suffix: "%"; value: Math.round(dlg.draftWinOpacity * 100); onValueEdited: v => dlg.draftWinOpacity = v / 100.0 }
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
                            controlled: true
                            Layout.fillWidth: true; from: 100; to: 50000; stepSize: 500; decimals: 0; suffix: " kHz"
                            value: dlg.draftSpeedKhz
                            onValueEdited: v => dlg.draftSpeedKhz = Math.round(v)
                        }
                    }
                    RowLayout {
                        Layout.fillWidth: true; spacing: 10
                        Label { Layout.preferredWidth: 92; text: "默认采样周期"; color: Theme.muted; font.pixelSize: 12 }
                        ThemedSpinBox {
                            controlled: true
                            Layout.fillWidth: true; from: 0.10; to: 5000; stepSize: 0.5; decimals: 2; suffix: " ms"
                            value: dlg.draftPollMs
                            onValueEdited: v => dlg.draftPollMs = v
                        }
                        Label { text: "≈"; color: Theme.muted }
                        ThemedSpinBox {
                            controlled: true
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
                        ThemedSpinBox { controlled: true; Layout.fillWidth: true; from: 10; to: 2000; stepSize: 50; decimals: 0; suffix: " Hz"; value: dlg.draftWaveMaxHz; onValueEdited: v => dlg.draftWaveMaxHz = Math.round(v) }
                    }
                    RowLayout {
                        Layout.fillWidth: true; spacing: 10
                        Label { Layout.preferredWidth: 92; text: "精确缓存时长"; color: Theme.muted; font.pixelSize: 12 }
                        ThemedSpinBox { controlled: true; Layout.fillWidth: true; from: 10; to: 3600; stepSize: 30; decimals: 0; suffix: " s"; value: dlg.draftExactCacheS; onValueEdited: v => dlg.draftExactCacheS = Math.round(v) }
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
                        ThemedSpinBox { controlled: true; Layout.fillWidth: true; from: 3; to: 15; stepSize: 1; decimals: 0; suffix: " 位"; value: dlg.draftCsvDecimals; onValueEdited: v => dlg.draftCsvDecimals = Math.round(v) }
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
            ScrollView {
                clip: true
                contentWidth: availableWidth
                ColumnLayout {
                    width: parent.width
                    spacing: 12
                    RowLayout {
                        Layout.fillWidth: true
                        Label {
                            Layout.fillWidth: true
                            text: "勾选要在顶栏「＋」中显示的组件"
                            color: Theme.muted; font.pixelSize: 12
                        }
                        PillButton {
                            compact: true; variant: "ghost"; text: "全选"
                            onClicked: dlg.draftComponents = Theme.componentItems.map(item => item.key)
                        }
                        PillButton {
                            compact: true; variant: "ghost"; text: "仅默认项"
                            onClicked: dlg.draftComponents = Theme.componentKeys({})
                        }
                    }
                    Repeater {
                        model: Theme.componentGroups
                        delegate: ColumnLayout {
                            required property var modelData
                            id: group
                            Layout.fillWidth: true
                            spacing: 5
                            Label {
                                text: group.modelData.title
                                color: Theme.primary; font.pixelSize: 12; font.bold: true
                            }
                            GridLayout {
                                Layout.fillWidth: true
                                columns: width >= 560 ? 3 : 2
                                uniformCellWidths: true
                                columnSpacing: 8; rowSpacing: 3
                                Repeater {
                                    model: group.modelData.items
                                    delegate: ThemedCheckBox {
                                        required property var modelData
                                        objectName: "component_" + modelData.key
                                        Layout.fillWidth: true
                                        text: modelData.label
                                        checked: dlg.draftComponents.includes(modelData.key)
                                        onToggled: {
                                            const key = modelData.key
                                            dlg.draftComponents = checked ? dlg.draftComponents.concat([key])
                                                : dlg.draftComponents.filter(k => k !== key)
                                        }
                                    }
                                }
                            }
                        }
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
                onClicked: dlg.loadDraft({custom_themes: dlg.draftCustom})
            }
            Label {
                Layout.fillWidth: true; elide: Text.ElideRight; color: Theme.danger
                text: dlg.themeError; textFormat: Text.PlainText
            }
            PillButton { compact: true; variant: "ghost"; text: "关闭"; onClicked: dlg.reject() }
            PillButton {
                compact: true; variant: "primary"; text: "应用"
                onClicked: {
                    if (dlg.commitDraft()) dlg.accept()
                }
            }
        }
    }
}
