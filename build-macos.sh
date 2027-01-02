#!/bin/sh
set -eu
cd "$(dirname "$0")"
export MACOSX_DEPLOYMENT_TARGET=11.0
cargo build --release --locked
dir="${CARGO_TARGET_DIR:-target}/release"
# Mac releases are independent of the Windows Cargo version. See MACOS.md.
version=1.1.14
build=10
tag="macos-v$version-preview.1"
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
<key>CFBundleVersion</key><string>$build</string>
<key>SiliconReleaseTag</key><string>$tag</string>
<key>SUFeedURL</key><string>https://raw.githubusercontent.com/dormonf/Silicon/main/packaging/macos/appcast.xml</string>
<key>SUPublicEDKey</key><string>Dn24U9wDbxkg80uFE63/5J42p03qNKKp6GY/e47daoQ=</string>
<key>SUAutomaticallyUpdate</key><false/>
<key>SUScheduledCheckInterval</key><integer>3600</integer>
<key>SUVerifyUpdateBeforeExtraction</key><true/>
<key>SURequireSignedFeed</key><true/>
<key>SURequireFeedBundleIdentifier</key><true/>
<key>SUSignedFeedFailureExpirationInterval</key><integer>0</integer>
<key>SUAllowsPackageUpdates</key><false/>
<key>LSMinimumSystemVersion</key><string>11.0</string>
<key>LSUIElement</key><true/>
<key>NSHighResolutionCapable</key><true/>
</dict></plist>
PLIST
./packaging/macos/sparkle.sh "$app"
codesign --force --sign "${SILICON_SIGN_IDENTITY:--}" "$app/Contents/MacOS/SiliconStudio"
codesign --force --sign "${SILICON_SIGN_IDENTITY:--}" "$app"
codesign --verify --strict --deep "$app"
echo "$app"
