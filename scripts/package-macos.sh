#!/usr/bin/env bash
# 构建 macOS .app 并生成 DMG。
# 用法：package-macos.sh <arch> <rust-target>
#   arch: 产物名里的架构，如 aarch64 / x86_64
#   rust-target: Rust 目标三元组，如 aarch64-apple-darwin
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
arch="${1:?缺少 arch 参数}"
target="${2:?缺少 rust-target 参数}"

version="$(sed -n 's/^version = "\(.*\)"/\1/p' "$root/Cargo.toml" | head -n 1)"
if [ -z "$version" ]; then
  echo "无法从 Cargo.toml 解析版本号" >&2
  exit 1
fi

cargo +1.100.1 build --release -p jvm-cli -p jvm-gpui --target "$target"

bin_dir="$root/target/$target/release"
work="$root/target/package/macos-$arch"
app="$work/JVM Desktop.app"
rm -rf "$work"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"

cp "$bin_dir/jvm-desktop" "$app/Contents/MacOS/jvm-desktop-bin"
cp "$bin_dir/jvm" "$app/Contents/MacOS/jvm"
chmod +x "$app/Contents/MacOS/jvm-desktop-bin" "$app/Contents/MacOS/jvm"

# 原生启动器：Finder 启动时给应用一个可写的数据根（Application Support），
# 再 exec 真正的 GUI。真实二进制与 CLI 放在同一目录，shim 同步可从旁边找到 CLI。
case "$arch" in
  aarch64) cc_arch=arm64 ;;
  x86_64) cc_arch=x86_64 ;;
  *) cc_arch="$arch" ;;
esac
cc -O2 -arch "$cc_arch" -o "$app/Contents/MacOS/JVM Desktop" "$root/packaging/macos/launcher.c"
chmod +x "$app/Contents/MacOS/JVM Desktop"

cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>JVM Desktop</string>
  <key>CFBundleDisplayName</key><string>JVM Desktop</string>
  <key>CFBundleIdentifier</key><string>io.github.jvmdesktop.desktop</string>
  <key>CFBundleVersion</key><string>${version}</string>
  <key>CFBundleShortVersionString</key><string>${version}</string>
  <key>CFBundleExecutable</key><string>JVM Desktop</string>
  <key>CFBundleIconFile</key><string>icon.icns</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>LSMinimumSystemVersion</key><string>11.0</string>
  <key>NSHighResolutionCapable</key><true/>
</dict>
</plist>
PLIST

# 从 256px PNG 生成 icns
iconset="$work/icon.iconset"
mkdir -p "$iconset"
src="$root/crates/jvm-gpui/resources/icon.png"
iconset_sizes=(
  "16 icon_16x16"
  "32 icon_16x16@2x"
  "32 icon_32x32"
  "64 icon_32x32@2x"
  "128 icon_128x128"
  "256 icon_128x128@2x"
  "256 icon_256x256"
  "512 icon_256x256@2x"
  "512 icon_512x512"
  "1024 icon_512x512@2x"
)
for spec in "${iconset_sizes[@]}"; do
  size="${spec% *}"
  name="${spec#* }"
  sips -z "$size" "$size" "$src" --out "$iconset/$name.png" >/dev/null
done
iconutil -c icns "$iconset" -o "$app/Contents/Resources/icon.icns"

# ad-hoc 签名；没有证书时失败不阻塞，用户首次打开需右键 → 打开
codesign --force --deep --sign - "$app" >/dev/null 2>&1 || \
  echo "警告: ad-hoc 签名失败，DMG 将未签名"

dmg_root="$work/dmg"
mkdir -p "$dmg_root"
cp -R "$app" "$dmg_root/"
ln -s /Applications "$dmg_root/Applications"

out="$root/target/package/JVM-Desktop_${version}_macos-${arch}.dmg"
hdiutil create -volname "JVM Desktop" -srcfolder "$dmg_root" -ov -format UDZO "$out" >/dev/null
echo "DMG 已生成: $out"
