#!/bin/bash
# Install the pinned binary distribution without trusting a mutable release URL.
set -euo pipefail
cd "$(dirname "$0")/../.."
version=2.11.2
sha=5bf1bedbee125ed4de7fa2499969976ba5bd8e2a5bd0c2e3a6ad8757178ac528
cache="$PWD/target/sparkle-$version"
mkdir -p "$cache"
if [[ ! -f "$cache/dist.tar.xz" ]]; then
    curl -fsSL --retry 3 "https://github.com/sparkle-project/Sparkle/releases/download/$version/Sparkle-$version.tar.xz" -o "$cache/dist.tar.xz.tmp"
    mv "$cache/dist.tar.xz.tmp" "$cache/dist.tar.xz"
fi
echo "$sha  $cache/dist.tar.xz" | shasum -a 256 -c - >&2
sdk=$(mktemp -d "$cache/sdk.XXXXXXXX")
trap 'rm -rf "$sdk"' EXIT
tar xf "$cache/dist.tar.xz" -C "$sdk"
if [[ "$1" = test ]]; then
    shift
    python3 packaging/macos/test-update.py "$sdk/bin/sign_update" "$@"
    exit
fi
if [[ "$1" = feed ]]; then
    # Use an isolated folder so generate_appcast cannot prune older release files.
    tag="$2"
    [[ "$tag" =~ ^macos-v[0-9]+[.][0-9]+[.][0-9]+(-preview[.][1-9][0-9]*)?$ ]]
    mkdir "$sdk/feed" "$sdk/image"
    # Refuse to offer a build that would lose Screen Recording access.
    hdiutil attach -quiet -readonly -nobrowse -mountpoint "$sdk/image" dist/Silicon-macOS-arm64.dmg
    signed=0
    ./packaging/macos/signing.sh verify "$sdk/image/Silicon.app" || signed=$?
    hdiutil detach -quiet "$sdk/image"
    [[ $signed == 0 ]]
    cp dist/Silicon-macOS-arm64.dmg "$sdk/feed/"
    prefix="https://github.com/dormonf/Silicon/releases/download/$tag/"
    "$sdk/bin/generate_appcast" --account com.github.gunter1235.silicon.sparkle \
        --download-url-prefix "$prefix" --maximum-deltas 0 "$sdk/feed"
    "$sdk/bin/sign_update" --account com.github.gunter1235.silicon.sparkle --verify "$sdk/feed/appcast.xml"
    grep -Fq '<sparkle:bundleIdentifier>com.github.gunter1235.silicon</sparkle:bundleIdentifier>' "$sdk/feed/appcast.xml"
    cp "$sdk/feed/appcast.xml" dist/appcast.xml
    exit
fi
if [[ "$1" = sign ]]; then
    shift
    "$sdk/bin/sign_update" --account com.github.gunter1235.silicon.sparkle "$@"
    exit
fi
contents="$1/Contents"
plugin="$contents/PlugIns/SiliconUpdates.bundle/Contents"
mkdir -p "$plugin/MacOS" "$contents/Frameworks"
ditto "$sdk/Sparkle.framework" "$contents/Frameworks/Sparkle.framework"
cp "$sdk/LICENSE" "$contents/Resources/Sparkle-LICENSE.txt"
cat > "$plugin/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
<key>CFBundleIdentifier</key><string>com.github.gunter1235.silicon.updates</string>
<key>CFBundlePackageType</key><string>BNDL</string>
<key>CFBundleExecutable</key><string>SiliconUpdates</string>
<key>NSPrincipalClass</key><string>SiliconUpdates</string>
</dict></plist>
PLIST
xcrun clang -mmacosx-version-min=12.0 -O2 -Wall -Werror -fobjc-arc -bundle src/macos/sparkle.m \
    -F"$sdk" -framework Cocoa -framework Sparkle -Wl,-rpath,@executable_path/../Frameworks \
    -o "$plugin/MacOS/SiliconUpdates"
codesign --force --sign "${SILICON_SIGN_IDENTITY:--}" "$contents/PlugIns/SiliconUpdates.bundle"
