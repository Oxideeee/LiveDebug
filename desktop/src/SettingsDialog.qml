import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import QtQuick.Dialogs as Dialogs
import LiveDebug 1.0

Dialog {
    id: dlg
    title: "界面与系统设置"
    modal: true
    anchors.centerIn: parent
    width: Math.min(720, (parent?.width || 760) - 32)
    height: Math.min(560, (parent?.height || 600) - 32)

    required property QtObject backend
    signal configApplied(var config)

    // Draft state — strictly NOT applied live until user clicks 应用 or 确定 (HANDOVER §2.2)
    property string draftThemeId: Theme.themeId
    property string draftBgImage: Theme.bgImage
    property string draftBgFit: Theme.bgFit
    property real draftBgOpacity: Theme.bgOpacity
    property real draftWinOpacity: Theme.winOpacity
    property bool draftAnimations: Theme.animations
    property int draftSpeedKhz: Number(Theme.config.default_speed_khz || 4000)
    property bool draftAutoReload: !!Theme.config.auto_reload_elf
    property var versionInfo: ({current: "0.1.0", releases_url: ""})

    function loadDraft() {
        draftThemeId = String(Theme.config.theme_id || Theme.themeId)
        draftBgImage = String(Theme.config.bg_image || "")
        draftBgFit = String(Theme.config.bg_fit || "cover")
        draftBgOpacity = Number(Theme.config.bg_opacity ?? 0.32)
        draftWinOpacity = Number(Theme.config.bg_win_opacity ?? 0.92)
        draftAnimations = Theme.config.animations !== false
        draftSpeedKhz = Number(Theme.config.default_speed_khz || 4000)
        draftAutoReload = !!Theme.config.auto_reload_elf
        try { versionInfo = JSON.parse(backend.appVersionInfo()) } catch (e) {}
    }

    function commitDraft() {
        const patch = {
            theme_id: draftThemeId,
            bg_image: draftBgImage,
            bg_fit: draftBgFit,
            bg_opacity: Math.round(draftBgOpacity * 100) / 100,
            bg_win_opacity: Math.round(draftWinOpacity * 100) / 100,
            animations: draftAnimations,
            default_speed_khz: draftSpeedKhz,
            auto_reload_elf: draftAutoReload
        }
        const raw = backend.saveUiConfig(JSON.stringify(patch))
        const parsed = JSON.parse(raw)
        if (parsed.ok) {
            Theme.loadPayload(parsed)
            configApplied(parsed.config)
            return true
        }
        return false
    }

    onOpened: loadDraft()

    background: Rectangle {
        radius: Theme.radiusLg
        color: Theme.glassPopup
        border.width: 1
        border.color: Theme.glassBorder
    }

    header: Rectangle {
        height: 48
        radius: Theme.radiusLg
        color: Theme.withAlpha(Theme.statusBg, 0.95)
        border.width: 0
        RowLayout {
            anchors.fill: parent
            anchors.leftMargin: 18
            anchors.rightMargin: 14
            Label {
                text: "界面与系统设置"
                color: Theme.fg
                font.pixelSize: 15
                font.bold: true
            }
            Item { Layout.fillWidth: true }
            Label {
                text: "仅在点击“应用”或“确定”后生效"
                color: Theme.muted
                font.pixelSize: 12
            }
        }
    }

    Dialogs.FileDialog {
        id: bgPicker
        title: "选择桌面背景图片"
        nameFilters: ["图片 (*.png *.jpg *.jpeg *.webp *.bmp)"]
        onAccepted: dlg.draftBgImage = dlg.backend.localPath(selectedFile)
    }

    contentItem: ColumnLayout {
        spacing: 12
        RowLayout {
            Layout.fillWidth: true
            spacing: 6
            Repeater {
                model: ["外观与主题", "桌面背景", "采集与关于"]
                delegate: PillButton {
                    required property string modelData
                    required property int index
                    text: modelData
                    highlighted: tabStack.currentIndex === index
                    variant: tabStack.currentIndex === index ? "primary" : "tonal"
                    onClicked: tabStack.currentIndex = index
                }
            }
            Item { Layout.fillWidth: true }
        }

        StackLayout {
            id: tabStack
            Layout.fillWidth: true
            Layout.fillHeight: true

            // Tab 0: Material 3 Themes & Motion
            ColumnLayout {
                spacing: 10
                Label {
                    text: "Material Design 3 主题预设（12 套深/浅护眼色板）"
                    color: Theme.muted
                    font.pixelSize: 12
                }
                GridView {
                    Layout.fillWidth: true
                    Layout.fillHeight: true
                    clip: true
                    cellWidth: Math.max(155, Math.floor(width / 4))
                    cellHeight: 68
                    model: Theme.presets
                    ScrollBar.vertical: ScrollBar {}
                    delegate: Item {
                        required property var modelData
                        width: GridView.view.cellWidth
                        height: GridView.view.cellHeight
                        Rectangle {
                            anchors.fill: parent
                            anchors.margins: 4
                            radius: Theme.radiusMd
                            color: modelData.head_bg
                            border.width: dlg.draftThemeId === modelData.theme_id ? 2 : 1
                            border.color: dlg.draftThemeId === modelData.theme_id ? modelData.primary : modelData.border
                            RowLayout {
                                anchors.fill: parent
                                anchors.margins: 8
                                spacing: 8
                                Column {
                                    spacing: 4
                                    Row {
                                        spacing: 4
                                        Rectangle { width: 14; height: 14; radius: 7; color: modelData.primary }
                                        Rectangle { width: 14; height: 14; radius: 7; color: modelData.win_bg; border.color: modelData.border }
                                        Rectangle { width: 14; height: 14; radius: 7; color: modelData.ok }
                                    }
                                    Label {
                                        text: modelData.label || modelData.theme_id
                                        color: modelData.fg
                                        font.pixelSize: 12
                                        font.bold: dlg.draftThemeId === modelData.theme_id
                                    }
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
                RowLayout {
                    Layout.fillWidth: true
                    spacing: 12
                    CheckBox {
                        text: "启用流畅过渡动画"
                        checked: dlg.draftAnimations
                        palette.windowText: Theme.fg
                        onToggled: dlg.draftAnimations = checked
                    }
                    Item { Layout.fillWidth: true }
                    Label { text: "子窗口透明度 " + Math.round(dlg.draftWinOpacity * 100) + "%"; color: Theme.muted }
                    Slider {
                        Layout.preferredWidth: 160
                        from: 0.65; to: 1.0; stepSize: 0.02
                        value: dlg.draftWinOpacity
                        onMoved: dlg.draftWinOpacity = value
                    }
                }
            }

            // Tab 1: Desktop Wallpaper
            ColumnLayout {
                spacing: 12
                Label {
                    text: "自定义工作区桌面壁纸（配合磨砂玻璃子窗口）"
                    color: Theme.muted
                    font.pixelSize: 12
                }
                RowLayout {
                    Layout.fillWidth: true
                    TextField {
                        Layout.fillWidth: true
                        readOnly: true
                        text: dlg.draftBgImage || "未使用自定义壁纸（使用主题渐变桌面）"
                        color: Theme.fg
                        background: Rectangle { radius: Theme.radiusSm; color: Theme.entryBg; border.color: Theme.glassBorder }
                    }
                    PillButton { text: "选择图片…"; onClicked: bgPicker.open() }
                    PillButton { text: "清除"; variant: "ghost"; onClicked: dlg.draftBgImage = "" }
                }
                RowLayout {
                    Layout.fillWidth: true
                    Label { text: "填充方式"; color: Theme.fg }
                    ComboBox {
                        model: ["cover", "contain", "stretch"]
                        currentIndex: Math.max(0, model.indexOf(dlg.draftBgFit))
                        onActivated: i => dlg.draftBgFit = model[i]
                    }
                    Item { Layout.fillWidth: true }
                    Label { text: "壁纸不透明度 " + Math.round(dlg.draftBgOpacity * 100) + "%"; color: Theme.muted }
                    Slider {
                        Layout.preferredWidth: 180
                        from: 0.05; to: 0.90; stepSize: 0.05
                        value: dlg.draftBgOpacity
                        onMoved: dlg.draftBgOpacity = value
                    }
                }
                Item { Layout.fillHeight: true }
            }

            // Tab 2: Acquisition & About
            ColumnLayout {
                spacing: 12
                RowLayout {
                    Layout.fillWidth: true
                    Label { text: "默认 SWD 速率 (kHz)"; color: Theme.fg }
                    ComboBox {
                        model: [1000, 2000, 4000, 8000, 12000]
                        currentIndex: Math.max(0, model.indexOf(dlg.draftSpeedKhz))
                        onActivated: i => dlg.draftSpeedKhz = model[i]
                    }
                    Item { Layout.fillWidth: true }
                }
                CheckBox {
                    text: "默认开启 ELF 文件变更监听与热重载提示"
                    checked: dlg.draftAutoReload
                    palette.windowText: Theme.fg
                    onToggled: dlg.draftAutoReload = checked
                }
                Rectangle {
                    Layout.fillWidth: true
                    implicitHeight: 90
                    radius: Theme.radiusMd
                    color: Theme.withAlpha(Theme.entryBg, 0.7)
                    border.color: Theme.glassBorder
                    ColumnLayout {
                        anchors.fill: parent
                        anchors.margins: 12
                        spacing: 4
                        Label {
                            text: "LiveDebug Desktop (Rust + Qt Quick)  v" + (dlg.versionInfo.current || "0.1.0")
                            color: Theme.fg
                            font.bold: true
                        }
                        Label {
                            text: "原生高速 SWD 采集 · Material 3 工作区 · 14 项 MCP / HTTP 调试接口"
                            color: Theme.muted
                            font.pixelSize: 12
                        }
                        Label {
                            text: dlg.versionInfo.releases_url || "https://github.com/Oxideeee/LiveDebug/releases"
                            color: Theme.accent
                            font.pixelSize: 12
                        }
                    }
                }
                Item { Layout.fillHeight: true }
            }
        }
    }

    footer: Rectangle {
        height: 52
        radius: Theme.radiusLg
        color: Theme.withAlpha(Theme.statusBg, 0.92)
        RowLayout {
            anchors.fill: parent
            anchors.leftMargin: 16
            anchors.rightMargin: 16
            spacing: 8
            Item { Layout.fillWidth: true }
            PillButton { text: "取消"; variant: "ghost"; onClicked: dlg.reject() }
            PillButton { text: "应用"; onClicked: dlg.commitDraft() }
            PillButton {
                text: "确定"
                variant: "primary"
                onClicked: {
                    dlg.commitDraft()
                    dlg.accept()
                }
            }
        }
    }
}
