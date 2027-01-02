#!/bin/bash
# Check a release Silicon.app against the macOS performance budgets. No capture, shortcuts or
# personal files are used. Usage: ./check-performance.sh [path/to/Silicon.app]
set -euo pipefail
cd "$(dirname "$0")"
app="${1:-${CARGO_TARGET_DIR:-target}/release/Silicon.app}"
baseline="${BASELINE_APP:-}"
# A source checkout to browse with the same workload, for comparison only.
baseline_source="${BASELINE_SOURCE:-}"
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
browser() {
    xcrun clang -O2 -fobjc-arc -Wall -Werror "$1" -framework Cocoa -framework Carbon \
        -framework CoreGraphics -framework ImageIO -framework QuartzCore -o "$2"
}
browser perf/macos/browse.m "$work/browse"
if [[ -n "$baseline_source" ]]; then
    # Today's workload with the baseline's app code.
    mkdir -p "$work/old/perf/macos"
    cp perf/macos/browse.m "$work/old/perf/macos/"
    ln -s "$(cd "$baseline_source" && pwd)/src" "$work/old/src"
    browser "$work/old/perf/macos/browse.m" "$work/browse-base" ||
        echo "UNMEASURED: the baseline does not build with this workload" > "$work/browse-base.txt"
fi
xcrun clang -O2 -fobjc-arc -Wall -Werror perf/macos/overlay.m -framework Cocoa \
    -framework QuartzCore -o "$work/overlay"
mkdir "$work/photos" "$work/many"
"$work/browse" --prepare "$work/photos" 300 > "$work/browse.txt"
"$work/browse" --prepare "$work/many" 10000 > /dev/null

"$app/Contents/MacOS/Silicon" --idle-check & pid=$!
pids+=("$pid")
if [[ -n "$baseline" ]]; then
    "$baseline/Contents/MacOS/Silicon" --idle-check & base=$!
    pids+=("$base")
fi
# Let the menu app settle for 60 seconds. Browsing is measured in its own process meanwhile.
settled=$((SECONDS + 60))
failed=0
for folder in photos many; do
    "$work/browse" "$work/$folder" >> "$work/browse.txt" || failed=1
    if [[ -x "$work/browse-base" ]]; then
        "$work/browse-base" "$work/$folder" >> "$work/browse-base.txt" 2>&1 || true
    fi
done
drawn=0
"$work/overlay" > "$work/overlay-ms.txt" || drawn=$?
for _ in 1 2 3 4; do
    [[ $drawn != 0 ]] || "$work/overlay" 1 >> "$work/cold-ms.txt" || drawn=$?
done
if [[ $drawn == 0 ]]; then
    "$work/health" latency "$work/overlay-ms.txt" "$work/cold-ms.txt" > "$work/overlay.txt" 2>&1 || failed=1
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
    if [[ -n "$baseline_source" ]]; then
        echo
        echo "Baseline browsing on this machine, for comparison only"
        cat "$work/browse-base.txt"
    fi
    echo
    echo "$studio"
    echo
    echo "Silicon region selector, start to first visible frame (limit 100 ms for the cold median and warm p95)"
    cat "$work/overlay.txt"
    echo
    echo "UNMEASURED: first frame of the macOS region picker, and shortcut delivery by macOS"
    echo '```'
} | tee -a "${GITHUB_STEP_SUMMARY:-/dev/null}"
exit "$failed"
