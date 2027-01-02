#!/bin/bash
# Build an Apple Silicon preview with the release certificate. Publishing is a separate step.
# Set SILICON_SIGN_IDENTITY=- for a local ad hoc image. Never publish one: it loses permissions.
set -euo pipefail
cd "$(dirname "$0")"
command -v dmgbuild >/dev/null || { echo "Install dmgbuild as described in MACOS.md" >&2; exit 1; }
[[ "$(uname -m)" == arm64 ]] || { echo "Use an Apple Silicon Mac" >&2; exit 1; }
export SILICON_SIGN_IDENTITY="${SILICON_SIGN_IDENTITY:-$(./packaging/macos/signing.sh identity)}"
work=$(mktemp -d "${TMPDIR:-/tmp}/silicon-dmg.XXXXXXXX")
mount="$work/mounted"
cleanup() {
    if mount | grep -Fq " on $mount ("; then
        hdiutil detach "$mount" || return
    fi
    rm -rf "$work"
}
trap cleanup EXIT
export CARGO_TARGET_DIR="$work/target"
# Keep the builder's home directory out of panic locations in the public binaries.
export RUSTFLAGS="${RUSTFLAGS:-} --remap-path-prefix=$HOME=/build"
./build-macos.sh
app="$CARGO_TARGET_DIR/release/Silicon.app"
for binary in Silicon SiliconStudio; do
    [[ "$(lipo -archs "$app/Contents/MacOS/$binary")" == arm64 ]]
done
if grep -raFq "$HOME" "$app"; then
    echo "The app contains paths from $HOME" >&2
    exit 1
fi
test -s "$app/Contents/Resources/THIRD-PARTY-NOTICES.txt"
xcrun clang -Wall -Werror -fobjc-arc packaging/macos/background.m -framework Cocoa -o "$work/render"
"$work/render" "$work"
name=Silicon-macOS-arm64.dmg
dmgbuild -s packaging/macos/layout.py -D app="$app" -D background="$work/background.png" Silicon "$work/$name"
hdiutil verify "$work/$name"
mkdir "$mount"
hdiutil attach -quiet -readonly -nobrowse -mountpoint "$mount" "$work/$name"
[[ "$(readlink "$mount/Applications")" == /Applications ]]
test -s "$mount/.DS_Store"
test -s "$mount/.background.tiff"
ditto "$mount/Silicon.app" "$work/Silicon.app"
codesign --verify --deep --strict "$work/Silicon.app"
if [[ "$SILICON_SIGN_IDENTITY" == - ]]; then
    echo "WARNING: ad hoc signed. Do not publish this image." >&2
else
    ./packaging/macos/signing.sh verify "$work/Silicon.app"
fi
"$work/Silicon.app/Contents/MacOS/SiliconStudio" --self-test
hdiutil detach "$mount"
mkdir -p dist
mv "$work/$name" "dist/$name"
cd dist
shasum -a 256 "$name" > "$name.sha256"
shasum -a 256 -c "$name.sha256"
