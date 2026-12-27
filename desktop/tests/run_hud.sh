#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
# Mirror the application's C++ registrations for the isolated Qt Quick test.
temp=$(mktemp -d)
trap 'rm -rf "$temp"' EXIT
mkdir "$temp/LiveDebug"
{
    echo 'module LiveDebug'
    for src in src/*.qml; do
        type=$(basename "$src" .qml)
        cp "$src" "$temp/LiveDebug/"
        if [[ $type == Theme ]]; then printf 'singleton '; fi
        echo "$type 1.0 $type.qml"
    done
    echo "PoseGeometry 1.0 PoseGeometry.qml"
    echo "LabCurve 1.0 LabCurve.qml"
    echo "Wave 1.0 Wave.qml"
} > "$temp/LiveDebug/qmldir"
echo "import QtQuick; Item { property int uploads: 0; function load(graph,lo,hi,log,colors,shade) { uploads++ } }" > "$temp/LiveDebug/LabCurve.qml"
echo "import QtQuick; Item {}" > "$temp/LiveDebug/PoseGeometry.qml"
cat > "$temp/LiveDebug/Wave.qml" <<'QML'
import QtQuick
Item {
    function setStyle(style) {}
    function setLineWidth(width) {}
    function attach(recording, tint) {}
    function selectAxis(channel, zoom, pan, range) {}
}
QML
export QT_QPA_PLATFORM=${QT_QPA_PLATFORM:-offscreen}
export QT_QUICK_BACKEND=${QT_QUICK_BACKEND:-software}
runner=${QMLTESTRUNNER:-}
if [[ -z $runner ]]; then
    for dir in "${LIVEDEBUG_QT_RUNTIME:-$HOME/anaconda3}/lib/qt6/bin" /usr/lib/qt6/bin; do
        if [[ -x "$dir/qmltestrunner" ]]; then runner="$dir/qmltestrunner"; break; fi
    done
fi
timeout 45 "${runner:-qmltestrunner}" -import "$temp" -input tests "$@"
