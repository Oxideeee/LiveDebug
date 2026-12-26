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

mode=probe-rs
features=(--features probe-rs)
if [[ ${LIVEDEBUG_NO_PROBE_RS:-0} == 1 ]]; then
    mode=default
    features=()
fi

binary="$root/target/release/livedebug-quick"
stamp="$root/target/.run_features"
if [[ ${LIVEDEBUG_REBUILD:-0} != 1 && -x $binary && -f $stamp &&
      $(<"$stamp") == "$mode $(stat -c %i "$binary")" &&
      $binary -nt $root/Cargo.toml && $binary -nt $root/Cargo.lock &&
      $binary -nt $root/build.rs ]] &&
      [[ -z $(find "$root/src" -type f -newer "$binary" -print -quit) ]]; then
    exec "$binary" "$@"
fi

cargo build --release --locked "${features[@]}" --manifest-path "$root/Cargo.toml" --target-dir "$root/target"
printf '%s %s\n' "$mode" "$(stat -c %i "$binary")" > "$stamp"
exec "$binary" "$@"
