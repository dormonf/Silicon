#!/bin/sh
set -eu
cd "$(dirname "$0")"
export MACOSX_DEPLOYMENT_TARGET=11.0
cargo build --release --locked
dir="${CARGO_TARGET_DIR:-target}/release"
version=$(awk -F'"' '/^version = / {print $2; exit}' Cargo.toml)
app="$dir/Silicon.app"
icons="$dir/Silicon.iconset"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources" "$icons"
xcrun clang -fobjc-arc -Wall -Werror src/macos/icon.m -framework Cocoa -o "$dir/silicon-icon"
"$dir/silicon-icon" "$icons"
iconutil -c icns "$icons" -o "$app/Contents/Resources/Silicon.icns"
python3 packaging/macos/notices.py "$app/Contents/Resources/THIRD-PARTY-NOTICES.txt"
# Replace by rename so an open editor can finish using its original executable.
for binary in Silicon SiliconStudio; do
    destination="$app/Contents/MacOS/$binary"
    cp "$dir/$binary" "$destination.new"
    mv -f "$destination.new" "$destination"
done
cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
<key>CFBundleExecutable</key><string>Silicon</string>
<key>CFBundleIconFile</key><string>Silicon.icns</string>
<key>CFBundleName</key><string>Silicon</string>
<key>CFBundleIdentifier</key><string>com.github.gunter1235.silicon</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleShortVersionString</key><string>$version</string>
<key>CFBundleVersion</key><string>$version</string>
<key>LSMinimumSystemVersion</key><string>11.0</string>
<key>LSUIElement</key><true/>
<key>NSHighResolutionCapable</key><true/>
</dict></plist>
PLIST
codesign --force --sign "${SILICON_SIGN_IDENTITY:--}" "$app/Contents/MacOS/SiliconStudio"
codesign --force --sign "${SILICON_SIGN_IDENTITY:--}" "$app"
codesign --verify --strict --deep "$app"
echo "$app"
