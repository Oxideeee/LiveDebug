use std::{env, path::PathBuf, process::Command};

fn query(key: &str) -> PathBuf {
    let result = Command::new(env::var("QMAKE").unwrap_or_else(|_| "qmake6".into()))
        .args(["-query", key])
        .output()
        .expect("Set QMAKE to Qt 6 qmake");
    assert!(result.status.success(), "qmake query failed: {key}");
    String::from_utf8(result.stdout).unwrap().trim().into()
}

fn main() {
    println!("cargo:rerun-if-env-changed=QMAKE");
    for file in [
        "src/main.rs",
        "src/view.cpp",
        "src/view.h",
        "src/desktop.qrc",
        "src/Theme.qml",
        "src/PillButton.qml",
        "src/ThemedCheckBox.qml",
        "src/ThemedComboBox.qml",
        "src/ThemedTextField.qml",
        "src/ThemedSpinBox.qml",
        "src/ThemedSlider.qml",
        "src/ThemedColorDialog.qml",
        "src/GlassPanel.qml",
        "src/PopupMotion.qml",
        "src/AuraBackdrop.qml",
        "src/ThemedMenu.qml",
        "src/ThemedMenuItem.qml",
        "src/ThemedMenuSeparator.qml",
        "src/ThemedFileDialog.qml",
        "src/TargetPopover.qml",
        "src/HistoryDialog.qml",
        "src/AnalysisDialog.qml",
        "src/MathView.qml",
        "src/BlackBox.qml",
        "src/ExperimentDesk.qml",
        "src/ExperimentDiff.qml",
        "src/LabView.qml",
        "src/IdentifyView.qml",
        "src/LabPlot.qml",
        "src/ResponseView.qml",
        "src/TuningPanel.qml",
        "src/ExperimentPlot.qml",
        "src/AnalysisTools.qml",
        "src/TopSnapBar.qml",
        "src/SettingsDialog.qml",
        "src/UpdateDialog.qml",
        "src/TreeListView.qml",
        "src/HudCapsule.qml",
        "src/SymbolPaletteDialog.qml",
        "src/OpenProject.qml",
        "src/Project.qml",
        "src/RecordButton.qml",
        "src/SvdView.qml",
        "src/MemView.qml",
        "src/RttView.qml",
        "src/ReplayBar.qml",
        "src/LogDrawer.qml",
        "src/XyView.qml",
        "src/FftView.qml",
        "src/PoseView.qml",
        "src/WaveView.qml",
        "src/WorkspacePanel.qml",
        "src/PoseDialog.qml",
        "src/FitDialog.qml",
        "src/FaultDialog.qml",
        "src/AiBridgeDialog.qml",
    ] {
        println!("cargo:rerun-if-changed={file}");
    }
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let include = query("QT_INSTALL_HEADERS");
    let moc = query("QT_HOST_LIBEXECS").join("moc");
    assert!(Command::new(moc)
        .arg("src/view.cpp")
        .arg("-o")
        .arg(out.join("view.moc"))
        .status()
        .unwrap()
        .success());
    let resources = out.join("desktop_resources.cpp");
    assert!(Command::new(query("QT_HOST_LIBEXECS").join("rcc"))
        .args(["-name", "desktop", "src/desktop.qrc", "-o"])
        .arg(&resources)
        .status()
        .unwrap()
        .success());
    let mut build = cxx_build::bridge("src/main.rs");
    if env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        build
            .flag("/utf-8")
            .flag("/bigobj")
            .flag("/permissive-")
            .flag("/Zc:__cplusplus");
    }
    build
        .std("c++17")
        .include(out)
        .include(&include)
        .file(resources)
        .file("src/view.cpp");
    println!(
        "cargo:rustc-link-search=native={}",
        query("QT_INSTALL_LIBS").display()
    );
    for module in ["Quick", "Qml", "Gui", "Concurrent", "Core"] {
        build.include(include.join(format!("Qt{module}")));
        println!("cargo:rustc-link-lib=Qt6{module}");
    }
    build.compile("quick_view");
}
