pragma Singleton
import QtQuick

QtObject {
    id: theme

    property var presets: []
    property var config: ({
        theme_id: "dark",
        bg_image: "",
        bg_fit: "cover",
        bg_blur: 0,
        bg_opacity: 0.85,
        bg_dim: 0.25,
        win_opacity: 1.0,
        recent_svds: [],
        animations: true,
        ui_font: "Noto Sans CJK SC",
        ui_font_size: 10,
        log_font_size: 8,
        wave_style: "散点",
        wave_line_width: 1.0,
        default_speed_khz: 4000,
        default_poll_ms: 0.5,
        prefer_hss: true,
        adaptive_poll_pace: true,
        auto_reload_elf: true,
        wave_max_hz: 1000,
        wave_quality_marks: false,
        exact_cache_s: 300,
        archive_compress: false,
        csv_mode: "等间隔重采样 (Ozone)",
        csv_decimals: 9,
        auto_check_update: true,
        workspace_presets: ({}),
        hud_x: 16,
        hud_y: 16,
        hud_collapsed: true
    })

    // Material Design 3 Tonal Palette (default: 深邃暮蓝 Dark)
    property string themeId: "dark"
    property bool isDark: true
    property color winBg: "#10131A"
    property color fg: "#E6EAF4"
    property color entryBg: "#23293A"
    property color plotBg: "#131722"
    property color plotFg: "#E6EAF4"
    property color grid: "#212737"
    property color btnBg: "#2B3348"
    property color btnActive: "#36405A"
    property color accent: "#8AB4F8"
    property color primary: "#8AB4F8"
    property color primaryActive: "#A6C6FA"
    property color primaryText: "#062B66"
    property color primaryContainer: "#264170"
    property color containerText: "#DCE8FF"
    property color headBg: "#191E2B"
    property color sideBg: "#191E2B"
    property color tabBg: "#23293A"
    property color selBg: "#264170"
    property color statusBg: "#161B26"
    property color hover: "#2E364B"
    property color muted: "#A4AEC4"
    property color border: "#3E4761"
    property color ok: "#7AD49B"
    property color warn: "#FAD46B"
    property color danger: "#F29D9A"
    property color axis: "#8792AA"

    // Surface / glass / motion tokens
    property string bgImage: ""
    property string bgFit: "cover"
    property real bgOpacity: 0.85
    property real bgDim: 0.25
    property int bgBlur: 0
    property string csvMode: "等间隔重采样 (Ozone)"
    property int csvDecimals: 9
    property var recentSvds: []
    property real winOpacity: 1.0
    property bool animations: true
    property string uiFont: "Noto Sans CJK SC"
    property int uiFontSize: 10
    property int logFontSize: 8
    property string defaultWaveStyle: "散点"
    property real waveLineWidth: 1.0
    readonly property real uiContrast: Math.max(80, Math.min(140, config.ui_contrast ?? 100)) / 100
    readonly property real glassOpacity: Math.max(45, Math.min(100, config.glass_opacity ?? 92)) / 100
    readonly property int panelAnimMs: config.panel_anim_ms ?? 240
    readonly property int animMs: animations ? Math.max(0, Math.min(600, panelAnimMs)) : 0
    readonly property int microAnimMs: animations ? Math.min(140, Math.round(animMs * 0.6)) : 0
    readonly property int radiusSm: 8
    readonly property int radiusMd: 12
    readonly property int radiusLg: 16
    readonly property int radiusPill: 18

    function withAlpha(c, a) {
        const q = Qt.color(c)
        return Qt.rgba(q.r, q.g, q.b, Math.max(0, Math.min(1, a)))
    }
    function mix(a, b, t) {
        const u = Qt.color(a), v = Qt.color(b)
        return Qt.rgba(u.r+(v.r-u.r)*t, u.g+(v.g-u.g)*t, u.b+(v.b-u.b)*t, 1)
    }
    function contrastColor(c) {
        return uiContrast < 1 ? mix(c, headBg, 1-uiContrast) : mix(c, fg, (uiContrast-1)*0.65)
    }
    readonly property real surfaceAlpha: glassOpacity * (bgImage.length ? winOpacity : 1)
    readonly property color glassSurface: withAlpha(headBg, surfaceAlpha)
    readonly property color glassTopBar: withAlpha(statusBg, surfaceAlpha)
    readonly property color glassCard: withAlpha(mix(headBg, fg, 0.04*uiContrast), surfaceAlpha)
    readonly property color glassPopup: withAlpha(headBg, glassOpacity)
    readonly property color glassBorder: withAlpha(border, (isDark ? 0.72 : 0.85)*uiContrast)
    readonly property color subtleTint: withAlpha(primary, isDark ? 0.14 : 0.12)

    function loadPayload(payload) {
        if (!payload) return
        if (payload.presets && payload.presets.length) presets = payload.presets
        if (payload.config) applyConfig(payload.config)
    }

    function lastDir(kind) {
        return config["last_dir_" + kind] || config.last_dir || ""
    }
    function rememberDir(kind, filePath, backend) {
        const path = filePath.replace(/\\/g, "/")
        const i = path.lastIndexOf("/")
        if (i < 0) return
        const dir = i === 2 && path[1] === ":" ? path.slice(0, 3) : path.slice(0, i) || "/"
        const key = kind ? "last_dir_" + kind : "last_dir"
        if (config[key] === dir && config.last_dir === dir) return
        const patch = {last_dir: dir}
        patch[key] = dir
        const saved = JSON.parse(backend.saveUiConfig(JSON.stringify(patch)))
        if (saved.ok) config = Object.assign({}, config, patch)
    }

    function applyConfig(cfg) {
        if (!cfg) return
        config = Object.assign({}, config, cfg)
        bgImage = String(config.bg_image || "")
        bgFit = String(config.bg_fit || "cover")
        bgOpacity = Number(config.bg_opacity ?? 0.85)
        bgDim = Number(config.bg_dim ?? 0.25)
        bgBlur = Math.max(0, Math.min(40, Number(config.bg_blur ?? 0)))
        winOpacity = Number(cfg.win_opacity ?? cfg.bg_win_opacity ?? winOpacity)
        csvMode = String(config.csv_mode || "等间隔重采样 (Ozone)")
        csvDecimals = Math.max(3, Math.min(15, Number(config.csv_decimals ?? 9)))
        recentSvds = Array.isArray(config.recent_svds) ? config.recent_svds : []
        animations = config.animations !== false
        uiFont = String(config.ui_font ?? "Noto Sans CJK SC")
        uiFontSize = Math.max(8, Math.min(18, Number(config.ui_font_size || 10)))
        logFontSize = Math.max(7, Math.min(16, Number(config.log_font_size || 8)))
        defaultWaveStyle = String(config.wave_style || "散点")
        waveLineWidth = Math.max(0.5, Math.min(4.0, Number(config.wave_line_width ?? 1.0)))
        applyPreset(String(config.theme_id || "dark"))
    }

    function applyPreset(id) {
        const p = (presets || []).find(x => x.theme_id === id) || (presets || [])[0]
        if (!p) return
        themeId = p.theme_id
        isDark = p.theme !== "light"
        winBg = p.win_bg
        fg = p.fg
        entryBg = p.entry_bg
        plotBg = p.plot_bg
        plotFg = p.plot_fg
        grid = p.grid
        btnBg = p.btn_bg
        btnActive = p.btn_active
        accent = p.accent
        primary = p.primary
        primaryActive = p.primary_active
        primaryText = p.on_primary
        primaryContainer = p.primary_container
        containerText = p.on_primary_container
        headBg = p.head_bg
        sideBg = p.side_bg
        tabBg = p.tab_bg
        selBg = p.sel_bg
        statusBg = p.status_bg
        hover = p.hover
        muted = contrastColor(p.muted)
        border = contrastColor(p.border)
        ok = p.ok
        warn = p.warn
        danger = p.danger
        axis = p.axis
    }
}
