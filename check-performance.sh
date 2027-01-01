#!/bin/bash
# Check a release Silicon.app against the macOS performance budgets. No capture, shortcuts or
# personal files are used. Usage: ./check-performance.sh [path/to/Silicon.app]
set -euo pipefail
cd "$(dirname "$0")"
app="${1:-${CARGO_TARGET_DIR:-target}/release/Silicon.app}"
baseline="${BASELINE_APP:-}"
for bundle in "$app" ${baseline:+"$baseline"}; do
    [[ -x "$bundle/Contents/MacOS/Silicon" ]] || { echo "No app at $bundle. Run ./build-macos.sh first." >&2; exit 2; }
done
work=$(mktemp -d "${TMPDIR:-/tmp}/silicon-perf.XXXXXXXX")
pids=()
cleanup() {
    for pid in ${pids[@]+"${pids[@]}"}; do kill "$pid" 2>/dev/null || true; done
    rm -rf "$work"
}
trap cleanup EXIT
rustc --edition 2021 -O perf/macos/health.rs -o "$work/health"
xcrun clang -O2 -fobjc-arc -Wall -Werror perf/macos/browse.m -framework Cocoa -framework Carbon \
    -framework CoreGraphics -framework ImageIO -framework QuartzCore -o "$work/browse"
xcrun clang -O2 -fobjc-arc -Wall -Werror perf/macos/overlay.m -framework Cocoa \
    -framework QuartzCore -o "$work/overlay"
mkdir "$work/photos"
"$work/browse" --prepare "$work/photos" > "$work/browse.txt"

"$app/Contents/MacOS/Silicon" --idle-check & pid=$!
pids+=("$pid")
if [[ -n "$baseline" ]]; then
    "$baseline/Contents/MacOS/Silicon" --idle-check & base=$!
    pids+=("$base")
fi
# Let the menu app settle for 60 seconds. Browsing is measured in its own process meanwhile.
settled=$((SECONDS + 60))
failed=0
"$work/browse" "$work/photos" >> "$work/browse.txt" || failed=1
drawn=0
"$work/overlay" > "$work/overlay-ms.txt" || drawn=$?
if [[ $drawn == 0 ]]; then
    "$work/health" latency "$work/overlay-ms.txt" > "$work/overlay.txt" 2>&1 || failed=1
elif [[ $drawn == 3 ]]; then
    echo "UNMEASURED: the display is locked or asleep. Unlock it and run the check again." > "$work/overlay.txt"
    failed=1
else
    echo "UNMEASURED: no display refresh was reported" > "$work/overlay.txt"
    failed=1
fi
sleep $((settled > SECONDS ? settled - SECONDS : 0))
if [[ -n "$baseline" ]]; then
    "$work/health" idle "$base" > "$work/base.txt" 2>&1 & measuring=$!
fi
"$work/health" idle "$pid" > "$work/idle.txt" 2>&1 || failed=1
[[ -z "$baseline" ]] || wait "$measuring" || true
studio="PASS: Studio did not start"
if pgrep -P "$pid" >/dev/null; then
    studio="FAIL: the idle menu app started another process"
    failed=1
fi
{
    echo "## macOS performance"
    echo
    echo "$(sysctl -n machdep.cpu.brand_string), macOS $(sw_vers -productVersion), $(git rev-parse --short HEAD 2>/dev/null || echo unknown)$(git diff --quiet HEAD 2>/dev/null || echo ' with local changes')"
    echo
    echo '```'
    echo "Idle menu app (limits: 30 MB, 0.5% CPU)"
    cat "$work/idle.txt"
    if [[ -n "$baseline" ]]; then
        echo
        echo "Baseline idle, for comparison only"
        cat "$work/base.txt"
    fi
    echo
    echo "Browsing 12 MP photos in History"
    cat "$work/browse.txt"
    echo
    echo "$studio"
    echo
    echo "Silicon region selector, start to first visible frame (limit 100 ms)"
    cat "$work/overlay.txt"
    echo
    echo "UNMEASURED: first frame of the macOS region picker, and shortcut delivery by macOS"
    echo '```'
} | tee -a "${GITHUB_STEP_SUMMARY:-/dev/null}"
exit "$failed"
