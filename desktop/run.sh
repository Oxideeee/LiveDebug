#!/usr/bin/env bash
set -eu
root=$(cd "$(dirname "$0")" && pwd)
export PATH="$HOME/.cargo/bin:$PATH"
# An isolated Qt development overlay can reuse a matching Conda Qt runtime.
if [[ -z ${QMAKE:-} && -x "$HOME/.cache/ldqtdev/lib/qt6/bin/qmake" ]]; then
    export QMAKE="$HOME/.cache/ldqtdev/lib/qt6/bin/qmake"
    runtime="${LIVEDEBUG_QT_RUNTIME:-$HOME/anaconda3}/lib"
    export LD_LIBRARY_PATH="$runtime${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
    export QT_PLUGIN_PATH="$runtime/qt6/plugins"
    export QML_IMPORT_PATH="$runtime/qt6/qml"
fi
features=()
for arg in "$@"; do
    if [[ "$arg" == --swd=* || ( "$arg" == --monitor=*:* && "$arg" != --monitor=jlink:* ) ]]; then features=(--features probe-rs); fi
done
exec cargo run "${features[@]}" --locked --release --manifest-path "$root/Cargo.toml" -- "$@"
