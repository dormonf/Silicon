#!/bin/sh
set -eu
cd "$(dirname "$0")"
export MACOSX_DEPLOYMENT_TARGET=11.0
cargo build --release --locked
dir="${CARGO_TARGET_DIR:-target}/release"
app="$dir/Silicon.app"
mkdir -p "$app/Contents/MacOS"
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
<key>CFBundleName</key><string>Silicon</string>
<key>CFBundleIdentifier</key><string>com.github.gunter1235.silicon</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleVersion</key><string>1</string>
<key>LSMinimumSystemVersion</key><string>11.0</string>
<key>LSUIElement</key><true/>
<key>NSHighResolutionCapable</key><true/>
</dict></plist>
PLIST
codesign --force --sign "${SILICON_SIGN_IDENTITY:--}" "$app/Contents/MacOS/SiliconStudio"
codesign --force --sign "${SILICON_SIGN_IDENTITY:--}" "$app"
codesign --verify --strict --deep "$app"
echo "$app"
