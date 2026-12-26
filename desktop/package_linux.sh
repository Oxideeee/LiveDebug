#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
[[ $(uname -sm) == "Linux x86_64" ]] || { echo "Requires Linux x86_64" >&2; exit 1; }
export PATH="$HOME/.cargo/bin:$PATH"
if [[ -z ${QMAKE:-} && -x "$HOME/.cache/ldqtdev/lib/qt6/bin/qmake" ]]; then
    export QMAKE="$HOME/.cache/ldqtdev/lib/qt6/bin/qmake"
    runtime="${LIVEDEBUG_QT_RUNTIME:-$HOME/anaconda3}/lib"
    export LD_LIBRARY_PATH="$runtime${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
    export QT_PLUGIN_PATH="$runtime/qt6/plugins"
    export QML_IMPORT_PATH="$runtime/qt6/qml"
fi
plugins=${QT_PLUGIN_PATH:-}
plugins=${plugins%%:*}
qml=${QML_IMPORT_PATH:-}
qml=${qml%%:*}
plugins=${plugins:-$("${QMAKE:-qmake6}" -query QT_INSTALL_PLUGINS)}
qml=${qml:-$("${QMAKE:-qmake6}" -query QT_INSTALL_QML)}
cargo build --release --locked --features probe-rs --manifest-path desktop/Cargo.toml --target-dir desktop/target
version=$(awk -F'"' '/^version = / {print $2; exit}' desktop/Cargo.toml)
[[ $version =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]
name="LiveDebug-$version-linux-x86_64"
out="dist/$name"
rm -rf "$out"
mkdir -p "$out"/{bin,lib,plugins,qml,assets}
cp desktop/target/release/livedebug-quick "$out/bin/"
cp assets/icon.{png,svg} "$out/assets/"
cp -r desktop/udev "$out/"
cp LICENSE README{,_zh}.md desktop/install_desktop.py "$out/"
printf '[Paths]\nPrefix=..\nPlugins=plugins\nQmlImports=qml\n' > "$out/bin/qt.conf"

shopt -s nullglob
for plugin in "$plugins"/platforms/libq{xcb,offscreen,wayland*}.so \
              "$plugins"/{xcbglintegrations,wayland*,imageformats,iconengines,tls}/*.so; do
    category=$(basename "$(dirname "$plugin")")
    [[ $plugin != */libqpdf.so ]] || continue
    install -Dm755 "$plugin" "$out/plugins/$category/${plugin##*/}"
done
for platform in xcb offscreen; do
    test -f "$out/plugins/platforms/libq$platform.so"
done

# Copy individual modules, leaving out designer data and unused Controls styles.
for module in QML QtCore QtQml QtQml/{Models,WorkerScript} QtQuick \
              QtQuick/{Controls,Dialogs,Dialogs/quickimpl,Effects,Layouts,Templates,Window} \
              QtQuick/Controls/{impl,Basic,Basic/impl,Fusion,Fusion/impl} Qt/labs/folderlistmodel; do
    src="$qml/$module"
    mkdir -p "$out/qml/$module"
    cp "$src"/{qmldir,*.so,*.qml,*.js} "$out/qml/$module/"
    for subdir in images qml; do
        if [[ -d $src/$subdir ]]; then cp -r "$src/$subdir" "$out/qml/$module/"; fi
    done
done

# ldd includes the transitive closure. Keep the host ABI, display and driver stack.
mapfile -d '' objects < <(find "$out/plugins" "$out/qml" -name '*.so' -print0)
deps=$(ldd "$out/bin/livedebug-quick" "${objects[@]}")
if grep 'not found' <<< "$deps" >&2; then exit 1; fi
while read -r soname path; do
    case "$soname" in
        ld-linux*|libc.so.*|libm.so.*|libpthread.*|libdl.*|librt.*|libresolv.*|libutil.*|libanl.*|\
        libstdc++.*|libgcc_s.*|libGL*|libEGL*|libOpenGL*|libX11*|libxcb.so.*|libdbus-1*|\
        libfontconfig*|libfreetype*|libudev*|libwayland*) continue ;;
    esac
    cp -L "$path" "$out/lib/$soname"
done < <(awk '$2 == "=>" && $3 ~ /^\// && !seen[$1]++ {sub(/ +[(]0x[[:xdigit:]]+[)]$/, ""); print $1, substr($0,index($0,$3))}' <<< "$deps")

cat > "$out/LiveDebug" <<'LAUNCH'
#!/usr/bin/env bash
set -eu
dir=$(cd "$(dirname "$0")" && pwd)
export LD_LIBRARY_PATH="$dir/lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
export QT_PLUGIN_PATH="$dir/plugins"
export QML_IMPORT_PATH="$dir/qml"
exec "$dir/bin/livedebug-quick" "$@"
LAUNCH
cat > "$out/install.sh" <<'INSTALL'
#!/usr/bin/env bash
set -eu
exec python3 "$(dirname "$0")/install_desktop.py" --bundle "$@"
INSTALL
chmod +x "$out"/{LiveDebug,install.sh}
cd dist
tar -czf "$name.tar.gz" "$name"
sha256sum "$name.tar.gz" > "$name.tar.gz.sha256"
du -h "$name.tar.gz"
