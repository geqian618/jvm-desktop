#!/usr/bin/env bash
# 构建 Linux .deb 与 AppImage。
# AppImage 需要 appimagetool：APPIMAGETOOL 指向可执行文件（CI 下载的 AppImage）。
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
version="$(sed -n 's/^version = "\(.*\)"/\1/p' "$root/Cargo.toml" | head -n 1)"
if [ -z "$version" ]; then
  echo "无法从 Cargo.toml 解析版本号" >&2
  exit 1
fi

cargo +1.100.1 build --release -p jvm-cli -p jvm-gpui
bin_dir="$root/target/release"
icon="$root/crates/jvm-gpui/resources/icon.png"
pkgroot="$root/target/package/jvm-desktop-deb"
appdir="$root/target/package/JVM Desktop.AppDir"
rm -rf "$pkgroot" "$appdir"

# ---------- .deb ----------
mkdir -p \
  "$pkgroot/DEBIAN" \
  "$pkgroot/usr/lib/jvm-desktop" \
  "$pkgroot/usr/bin" \
  "$pkgroot/usr/share/applications" \
  "$pkgroot/usr/share/icons/hicolor/256x256/apps"
cp "$bin_dir/jvm" "$pkgroot/usr/lib/jvm-desktop/jvm"
cp "$bin_dir/jvm-desktop" "$pkgroot/usr/lib/jvm-desktop/jvm-desktop-bin"
chmod +x "$pkgroot/usr/lib/jvm-desktop/jvm" "$pkgroot/usr/lib/jvm-desktop/jvm-desktop-bin"

cat > "$pkgroot/usr/bin/jvm-desktop" <<'WRAPPER'
#!/bin/sh
if [ -z "${JVM_HOME:-}" ]; then
  JVM_HOME="${XDG_DATA_HOME:-$HOME/.local/share}/jvm-desktop"
  export JVM_HOME
fi
exec /usr/lib/jvm-desktop/jvm-desktop-bin "$@"
WRAPPER
cat > "$pkgroot/usr/bin/jvm" <<'WRAPPER'
#!/bin/sh
if [ -z "${JVM_HOME:-}" ]; then
  JVM_HOME="${XDG_DATA_HOME:-$HOME/.local/share}/jvm-desktop"
  export JVM_HOME
fi
exec /usr/lib/jvm-desktop/jvm "$@"
WRAPPER
chmod +x "$pkgroot/usr/bin/jvm-desktop" "$pkgroot/usr/bin/jvm"

cp "$icon" "$pkgroot/usr/share/icons/hicolor/256x256/apps/jvm-desktop.png"
cat > "$pkgroot/usr/share/applications/jvm-desktop.desktop" <<'DESKTOP'
[Desktop Entry]
Type=Application
Name=JVM Desktop
Comment=JDK version manager
Exec=jvm-desktop
Icon=jvm-desktop
Terminal=false
Categories=Development;
DESKTOP

cat > "$pkgroot/DEBIAN/control" <<CONTROL
Package: jvm-desktop
Version: ${version}
Section: devel
Priority: optional
Architecture: amd64
Maintainer: JVM Desktop contributors
Depends: libc6, libgcc-s1, libfontconfig1, libfreetype6, libx11-6, libxcb1, libxcb-render0, libxcb-shape0, libxcb-xfixes0, libwayland-client0, libwayland-cursor0, libwayland-egl1, libxkbcommon0, libxkbcommon-x11-0, libgl1, libegl1, libvulkan1
Description: JVM Desktop
 A JDK version manager with a native GUI and CLI.
CONTROL
chmod 0644 "$pkgroot/DEBIAN/control"

deb="$root/target/package/jvm-desktop_${version}_amd64.deb"
dpkg-deb --build --root-owner-group "$pkgroot" "$deb" >/dev/null
echo "DEB 已生成: $deb"

# ---------- AppImage ----------
mkdir -p \
  "$appdir/usr/bin" \
  "$appdir/usr/lib/jvm-desktop" \
  "$appdir/usr/share/applications" \
  "$appdir/usr/share/icons/hicolor/256x256/apps"
cp "$bin_dir/jvm" "$appdir/usr/lib/jvm-desktop/jvm"
cp "$bin_dir/jvm-desktop" "$appdir/usr/lib/jvm-desktop/jvm-desktop-bin"
chmod +x "$appdir/usr/lib/jvm-desktop/jvm" "$appdir/usr/lib/jvm-desktop/jvm-desktop-bin"

cp "$icon" "$appdir/jvm-desktop.png"
cp "$icon" "$appdir/usr/share/icons/hicolor/256x256/apps/jvm-desktop.png"
cat > "$appdir/jvm-desktop.desktop" <<'DESKTOP'
[Desktop Entry]
Type=Application
Name=JVM Desktop
Comment=JDK version manager
Exec=jvm-desktop
Icon=jvm-desktop
Terminal=false
Categories=Development;
DESKTOP
cp "$appdir/jvm-desktop.desktop" "$appdir/usr/share/applications/jvm-desktop.desktop"

cat > "$appdir/AppRun" <<'APPRUN'
#!/bin/sh
set -e
here="$(dirname "$(readlink -f "$0")")"
if [ -z "${JVM_HOME:-}" ]; then
  JVM_HOME="${XDG_DATA_HOME:-$HOME/.local/share}/jvm-desktop"
  export JVM_HOME
fi
exec "$here/usr/lib/jvm-desktop/jvm-desktop-bin" "$@"
APPRUN
chmod +x "$appdir/AppRun"
# 桌面入口里的 Exec 指向 AppRun，便于 AppImage 集成到菜单
ln -sf ../../AppRun "$appdir/usr/bin/jvm-desktop"

appimagetool="${APPIMAGETOOL:-appimagetool}"
tool_path="$(command -v "$appimagetool" 2>/dev/null || true)"
if [ -z "$tool_path" ]; then
  tool_path="$appimagetool"
fi
if [ ! -e "$tool_path" ]; then
  echo "未找到 appimagetool: $appimagetool（可用 APPIMAGETOOL 指定）" >&2
  exit 1
fi

appimage_args=()
case "$tool_path" in
  *.AppImage)
    appimage_args+=(--appimage-extract-and-run)
    ;;
  *)
    if file "$tool_path" | grep -qi "appimage"; then
      appimage_args+=(--appimage-extract-and-run)
    fi
    ;;
esac

out="$root/target/package/JVM-Desktop_${version}_linux-x64.AppImage"
ARCH=x86_64 "$tool_path" "${appimage_args[@]}" --no-appstream "$appdir" "$out"
echo "AppImage 已生成: $out"
