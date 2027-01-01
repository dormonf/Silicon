# Silicon for macOS (Apple Silicon preview)

Build on an Apple Silicon Mac with the Apple command line tools (including Python 3) and stable Rust. Run `./build-macos.sh` and open `target/release/Silicon.app`. The build renders the Windows Silicon design from Icon.ps1 at native Mac icon sizes. The local build is ad hoc signed. macOS may ask for screen recording access again after a rebuild.

The welcome guide shows the capture shortcuts and your save location. Choose **Use This Folder** for the current folder (initially **Pictures/Silicon**) or **Choose Folder…** to change it. Changing folders leaves earlier files in place. Reopen the guide under **Settings → Show Guide**.

Use the camera icon in the menu bar. The default shortcuts use Option and Command with S for a region, W for a window or G for the main display. Change the letters under **Settings → Shortcuts…**. The keys use US keyboard positions.

On first capture, allow screen recording for Silicon and relaunch if prompted. With the default **macOS** region style, the system picker handles interactive selection and Escape.

**Settings → Region style** and the welcome guide offer a **Silicon** style for Capture Region. It dims the screen, follows the pointer with orange guides and shows the size in pixels. Drag to capture, or press Escape, right-click or use a capture shortcut to cancel. A selection stays on the display where it began. Window and full-screen capture are the same in both styles.

Successful captures go to the clipboard and to **Pictures/Silicon** by default, named time-day-month-year, such as `14.36.08-01-01-2027.png`. The menu bar camera shows a checkmark once the file is saved, and a full-screen capture also flashes the main display. The capture sound follows **System Settings → Sound → Play user interface sound effects**. Change the location with **Settings → Choose Folder…**.

Click the menu bar camera to see up to three recent images from your folder, newest first. Drag directly to a website or app that accepts files. Command-click several to drag them together. Double-click to edit that image in Studio. Click a capture action to hide the panel before selection. To include the panel, use the keyboard shortcut while it’s open.

**History** and **Settings** share a window. Switch pages from the left sidebar. Browse older images in History as a list or a grid. In the grid, select several pictures to drag or delete them together. From the list, drag to share or double-click a row to open Studio. Select a tool, drag on the image, then use **Save** to update the same screenshot, **Save Copy** to keep both or **Copy** for the clipboard. Undo still works after saving until you open another image. Dragging a thumbnail shares the file as last saved.

Use the buttons at the top left of Studio to switch between the editor and a grid of pictures. In the grid, select several to drag or delete them together and double-click one to edit it. **History → Open Studio** opens the last view used.

Delete with the trash button, the context menu or the Delete key in History, or with **Delete** in Studio. Files go to Trash. Deleting several asks first.

## Existing screenshot folders

Choose an existing folder in the welcome guide or **Settings → Choose Folder…**. Recents, History and Studio read visible, regular PNG, JPEG (.jpg, .jpeg) and HEIC files directly from that folder, newest modification first. Reinstalling the app does not require an import or a Silicon database. Keep the image folder and select it again if needed. Subfolders, symlinks, hidden files and other formats are skipped. Dragging a photo shares the original file. **Copy** and **Save Copy** in Studio produce an upright sRGB PNG and leave the original unchanged. **Save** is unavailable for photos. Photo metadata such as location is not carried into that PNG. Files from other apps have no Silicon cleanup marker and stay outside automatic cleanup.

## Development checks

- Run `xcrun clang -fobjc-arc -Wall -Werror src/macos/panel_test.m -framework Cocoa -framework Carbon -framework CoreGraphics -framework ImageIO -framework QuartzCore -o /tmp/silicon-panel-test && /tmp/silicon-panel-test` in a Mac desktop session to exercise recent image ordering, drag items, shortcut dispatch, double-click routing and sidebar navigation.

- Run `xcrun clang -fobjc-arc -Wall -Werror src/macos/folder_test.m -framework Cocoa -framework Carbon -framework CoreGraphics -framework ImageIO -framework QuartzCore -o /tmp/silicon-folder-test && /tmp/silicon-folder-test` to check folder selection with isolated preferences.

- Run `cargo test --locked -j 2 -- --test-threads=1 --nocapture` with FFmpeg and FFprobe available.
- Run `target/release/Silicon.app/Contents/MacOS/SiliconStudio --self-test` in a macOS desktop session to exercise Studio with offscreen disposable PNG, JPEG and HEIC images, including rotated, wide color, mislabeled and damaged files.
- Run `target/release/Silicon.app/Contents/MacOS/Silicon --idle-check` for a 130-second idle session with shortcut registration disabled.
- Run `./check-performance.sh` after `./build-macos.sh` to check the release build against the performance budgets. It takes about two minutes. Set `BASELINE_APP` to another Silicon.app to measure it alongside. The **macOS performance** workflow runs the same script on every pull request to main and compares with the base branch. Hosted runners are virtual machines, so record a run on real hardware before each release. Work in rounds: build a version, optimize it, then start new features. History should return under 30 MB after closing. From 30 to 40 MB the check passes but prints **OPTIMIZE**, and from 40 MB it fails. Keep the display unlocked during the check. It times the Silicon region selector from start to first visible frame. The macOS picker does not report its first frame, so that style stays unmeasured.
- Test screen recording permission, cancellation, keyboard conflicts, mixed-scale displays, copy and drag to Finder and a local browser file input interactively. Confirm saved edits transfer and the original remains intact.

The menu uses AppKit and Carbon hotkeys. Rust invokes the system screencapture tool and renders the saved shapes through Silicon's existing Studio code. The macOS region style uses the system picker. The Silicon style draws its own selector and passes the chosen rectangle to the same tool. Neither has the Windows app's smart region snapping.

## Automatic cleanup

Use **Settings → Cleanup…** in the camera menu. **Keep forever** is the default. Select 7, 14, 30, 90 or a custom whole number of days (1–36,500). Saving a shorter interval can immediately move eligible files to Trash. The same setting follows the active folder. Silicon checks at launch, when settings or folders change, after Studio exits and daily while running.

Only original PNG captures marked by this version of Silicon are eligible. Use **Pin** in Studio to keep one indefinitely. Unpinning restores the original age. Saving edits to a capture keeps its pin and restarts its age. Edited copies, unmarked files, earlier screenshots and files whose identity or modification metadata changed are excluded. On filesystems without extended attributes, captures are kept. Silicon never empties Trash.

**Delete All…** in the same window moves every PNG, JPEG and HEIC directly in the current folder to Trash after you confirm, including edited copies and images from other apps. Pinned captures and subfolders stay.

## Mac versions and updates

Choose **Update** at the bottom of the History or Settings sidebar. Silicon checks the 100 most recent GitHub releases only when asked. It looks for a published `macos-vX.Y.Z` or `macos-vX.Y.Z-preview.N` with an uploaded `Silicon-macOS-arm64.dmg`. The highest version wins, with a final release taking precedence over previews of the same version. Windows tags are ignored.

Choose **Download DMG** to open the download in your browser. Save edits, quit Studio and Silicon, then drag Silicon to Applications and replace the old copy. Keep your screenshot folder and preferences. Ad hoc builds may require Screen Recording approval again.

| Mac version | Build | Changes |
| --- | --- | --- |
| 1.1.6-preview.1 | 2 | JPEG and HEIC, History and Studio grids, selection and deletion, save in place, capture feedback, region styles and manual update checks |
| 1.1.5-preview.1 | 1.1.5 | First Apple Silicon preview with capture, editing, sharing and cleanup |

Before publishing a Mac build, increment `build`, set `version` and `tag` in `build-macos.sh`, and add a row here. Use the exact `SiliconReleaseTag` from the packaged Info.plist for GitHub. Publish a new tag for every update. Existing builds without the button require a manual download first.

## Local build permissions

Use **Settings → Check Access…** to check the running copy. If macOS lists an enabled older build, quit Silicon, remove just its stale entry from Screen & System Audio Recording, add the current app and reopen it. The optional launch argument `--request-screen-access` asks macOS for access without taking a screenshot.

Local builds default to ad hoc signing. For repeat development builds, set `SILICON_SIGN_IDENTITY` to the same installed Apple development signing identity before running `./build-macos.sh`.

## Build a preview disk image

On an Apple Silicon Mac with the build tools above, use a Python virtual environment for the packager. People installing the finished DMG do not need Python, Rust or Homebrew.

```sh
python3 -m venv build/venv-dmg
. build/venv-dmg/bin/activate
python3 -m pip install dmgbuild==1.6.5
./package-macos.sh
```

The script builds in a temporary directory, renders standard and Retina Finder artwork, creates a compressed read-only disk image and checks the Applications link. It copies the app out to a temporary location, verifies both signatures, rejects binaries containing your home directory path and runs the offscreen Studio fixture before writing the DMG and its SHA-256 file to `dist/`. Run it in a logged-in desktop session.

For preview releases, create a separate GitHub prerelease from the tested commit with a tag matching the packaged `SiliconReleaseTag`. Attach both files, verify their published hashes and update the versioned Mac links in README.md. Leave Windows Latest and its signed update manifest untouched. Do not mark a Mac-only release as Latest.

The default build is ad hoc signed. A production release needs [Developer ID signing and notarization](https://developer.apple.com/documentation/security/notarizing-macos-software-before-distribution), including the hardened runtime, a trusted timestamp and verification of the stapled ticket. The preview script does not perform these steps.
