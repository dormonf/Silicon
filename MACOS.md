# Silicon for macOS (Apple Silicon preview)

Build on an Apple Silicon Mac with the Apple command line tools (including Python 3) and stable Rust. Run `./build-macos.sh` and open `target/release/Silicon.app`. The build renders the Windows Silicon design from Icon.ps1 at native Mac icon sizes. The local build is ad hoc signed. macOS may ask for screen recording access again after a rebuild.

The welcome guide shows the capture shortcuts and your save location. Choose **Use This Folder** for the current folder (initially **Pictures/Silicon**) or **Choose Folder…** to change it. Changing folders leaves earlier files in place. Reopen the guide under **Settings → Show Guide**.

Use the camera icon in the menu bar. The default shortcuts use Option and Command with S for a region, W for a window or G for the main display. Change the letters under **Settings → Shortcuts…**. The keys use US keyboard positions.

On first capture, allow screen recording for Silicon and relaunch if prompted. With the default **macOS** region style, the system picker handles interactive selection and Escape.

**Settings → Region style** and the welcome guide offer a **Silicon** style for Capture Region. It dims the screen, follows the pointer with orange guides and shows the size in pixels. Drag to capture, or press Escape, right-click or use a capture shortcut to cancel. A selection stays on the display where it began. Window and full-screen capture are the same in both styles.

Successful captures go to the clipboard and to **Pictures/Silicon** by default, named time-day-month-year, such as `14.36.08-01-01-2027.png`. The menu bar camera shows a checkmark once the file is saved, and a full-screen capture also flashes the main display. The capture sound follows **System Settings → Sound → Play user interface sound effects**. Change the location with **Settings → Choose Folder…**.

Click the menu bar camera to see up to three recent images from your folder, newest first. Drag directly to a website or app that accepts files. Command-click several to drag them together. Double-click to edit that image in Studio. Click a capture action to hide the panel before selection. To include the panel, use the keyboard shortcut while it’s open.

**History** and **Settings** share a window. Switch pages from the left sidebar. The buttons at the top right choose a light or dark look, or match the Mac. Studio follows the same choice. Browse older images in History as a list or a grid. In the grid, select several pictures to drag or delete them together. From the list, drag to share or double-click a row to open Studio. Select a tool, drag on the image, then use **Save** to update the same screenshot, **Save Copy** to keep both or **Copy** for the clipboard. Undo still works after saving until you open another image. Dragging a thumbnail shares the file as last saved.

**Select** moves, resizes and changes anything you placed. Drag a shape to move it, or drag one of its round handles to resize it. Double-click text to edit the words. Arrow keys nudge the selection, Delete removes it, **⌘D** duplicates it, and a right-click has more. Right after drawing a shape you can adjust it with the same tool, and holding Command selects with any tool. Hold Shift for squares, circles and straight angles. Undo and Redo cover every change. Shapes become part of the picture once you save and open another image.

**Crop** keeps the part you drag over. Undo brings the rest back until you open another image, or right-click an empty spot and choose **Reset Crop**. Tool shortcuts match Windows: **V** select, **A** arrow, **R** box, **O** circle, **T** text, **N** step, **L** line, **P** pen, **H** highlight, **U** blur, **X** redact, **K** crop.

Pick a color beside the tools for the selection and the next shape, or open the color well for a custom one. Studio remembers it, and highlights keep their own color. With **Text**, click the image, type, and click away when you are done. Return starts a new line and Escape cancels. **Step** places the next number with each click. The size menu sets the height of text and steps, or the thickness of lines, and Studio remembers each. **Blur** softens an area and **Redact** covers it with solid black. Use **Redact** for passwords and other private details, because blurred text can sometimes be recovered. Redacted pixels are not in the saved or copied image. **Save Copy** keeps the original file unredacted, so share the copy.

Use the buttons at the top left of Studio to switch between the editor and a grid of pictures. In the grid, select several to drag or delete them together and double-click one to edit it. **History → Open Studio** opens the last view used.

Delete with the trash button, the context menu or the Delete key in History, or with **Delete** in Studio. Files go to Trash. Deleting several asks first.

## Existing screenshot folders

Choose an existing folder in the welcome guide or **Settings → Choose Folder…**. Recents, History and Studio read visible, regular PNG, JPEG (.jpg, .jpeg) and HEIC files directly from that folder, newest modification first. Reinstalling the app does not require an import or a Silicon database. Keep the image folder and select it again if needed. Subfolders, symlinks, hidden files and other formats are skipped. Dragging a photo shares the original file. **Copy** and **Save Copy** in Studio produce an upright sRGB PNG and leave the original unchanged. **Save** is unavailable for photos. Photo metadata such as location is not carried into that PNG. Files from other apps have no Silicon cleanup marker and stay outside automatic cleanup.

## Development checks

- Run `xcrun clang -fobjc-arc -Wall -Werror src/macos/panel_test.m -framework Cocoa -framework Carbon -framework CoreGraphics -framework ImageIO -framework QuartzCore -o /tmp/silicon-panel-test && /tmp/silicon-panel-test` in a Mac desktop session to exercise recent image ordering, drag items, shortcut dispatch, double-click routing and sidebar navigation.

- Run `xcrun clang -fobjc-arc -Wall -Werror src/macos/folder_test.m -framework Cocoa -framework Carbon -framework CoreGraphics -framework ImageIO -framework QuartzCore -o /tmp/silicon-folder-test && /tmp/silicon-folder-test` to check folder selection with isolated preferences, cleanup eligibility and which files a folder lists.

- Run `cargo test --locked -j 2 -- --test-threads=1 --nocapture` with FFmpeg and FFprobe available.
- Run `target/release/Silicon.app/Contents/MacOS/SiliconStudio --self-test` in a macOS desktop session to exercise Studio with offscreen disposable PNG, JPEG and HEIC images, including rotated, wide color, mislabeled and damaged files.
- Run `target/release/Silicon.app/Contents/MacOS/Silicon --idle-check` for a 130-second idle session with shortcut registration disabled.
- Run `./check-performance.sh` after `./build-macos.sh` to check the release build against the performance budgets. It takes about two minutes. Set `BASELINE_APP` to another Silicon.app, and `BASELINE_SOURCE` to its source checkout, to measure them alongside. The **macOS performance** workflow runs the same script on every pull request to main and compares with the base branch. Hosted runners are virtual machines, so record a run on real hardware before each release. Work in rounds: build a version, optimize it, then start new features. History is browsed with 300 and 10,000 photos. 95% of rows and grid pictures must each be built in under 16 ms, and the slowest in under 33 ms. History should return under 30 MB after closing. From 30 to 40 MB the check passes but prints **OPTIMIZE**, and from 40 MB it fails. Memory after browsing 10,000 photos is reported but has no limit yet. Keep the display unlocked during the check. It times the Silicon region selector from start to first visible frame, with a 100 ms limit on the median of five cold starts and on the 95th percentile of 30 warm ones. The macOS picker does not report its first frame, so that style stays unmeasured.
- Test screen recording permission, cancellation, keyboard conflicts, mixed-scale displays, copy and drag to Finder and a local browser file input interactively. Confirm saved edits transfer and the original remains intact.

The menu uses AppKit and Carbon hotkeys. Rust invokes the system screencapture tool and renders the saved shapes through Silicon's existing Studio code. The macOS region style uses the system picker. The Silicon style draws its own selector and passes the chosen rectangle to the same tool. Neither has the Windows app's smart region snapping.

## Automatic cleanup

Use **Settings → Cleanup…** in the camera menu. **Keep forever** is the default. Select 7, 14, 30, 90 or a custom whole number of days (1–36,500). Saving a shorter interval can immediately move eligible files to Trash. The same setting follows the active folder. Silicon checks at launch, when settings or folders change, after Studio exits and daily while running.

Only original PNG captures marked by this version of Silicon are eligible. Use **Pin** in Studio to keep one indefinitely. Unpinning restores the original age. Saving edits to a capture keeps its pin and restarts its age. Edited copies, unmarked files, earlier screenshots and files whose identity or modification metadata changed are excluded. On filesystems without extended attributes, captures are kept. Silicon never empties Trash.

**Delete All…** in the same window moves every PNG, JPEG and HEIC directly in the current folder to Trash after you confirm, including edited copies and images from other apps. Pinned captures and subfolders stay.

## Mac versions and updates

Choose **Update** at the bottom of History or Settings to check now. On macOS 12 and later, [Sparkle](https://sparkle-project.org/) asks whether to check for updates automatically. Change this under **Settings → Mac updates → Updates…**. Choose manual checks, hourly checks with a notice, or hourly checks with background downloads and installation when you quit. When an update is waiting, the menu bar camera gets a dot and its menu shows an **Install** button, so you do not have to quit first. Close Studio and finish any capture first. macOS may require authorization to replace the app.

The app reads a signed [Mac feed](packaging/macos/appcast.xml) over HTTPS from GitHub. It includes previews. Windows uses a separate update channel. On macOS 11, Silicon retains the manual GitHub release checker. Users upgrading from 1.1.6 or earlier must replace the app manually once to get Sparkle.

| Mac version | Build | Changes |
| --- | --- | --- |
| 1.1.14-preview.1 | 10 | Light, dark and system theme switch |
| 1.1.13-preview.1 | 9 | Move, resize and edit shapes in Studio, redo, and line, pen, highlight and crop |
| 1.1.12-preview.1 | 8 | Text and numbered steps in Studio |
| 1.1.11-preview.1 | 7 | Hourly update checks, and a menu bar dot and Install button when one is waiting |
| 1.1.10-preview.1 | 6 | Shape colors, Blur and Redact in Studio |
| 1.1.9-preview.1 | 5 | About half the memory kept after browsing folders of thousands of images, and faster listing |
| 1.1.8-preview.1 | 4 | Same signing certificate on every release so Screen Recording access can carry over, and a prompt to renew access after an update |
| 1.1.7-preview.1 | 3 | Signed Sparkle updates on macOS 12 or later and a Screen Recording repair option |
| 1.1.6-preview.1 | 2 | JPEG and HEIC, History and Studio grids, selection and deletion, save in place, capture feedback, region styles and manual update checks |
| 1.1.5-preview.1 | 1.1.5 | First Apple Silicon preview with capture, editing, sharing and cleanup |

Before publishing a Mac build, increment `build`, set `version` and `tag` in `build-macos.sh`, and add a row here. Use the exact `SiliconReleaseTag` from the packaged Info.plist for GitHub. Publish a new tag for every update. Existing builds without the button require a manual download first.

## Local build permissions

Use **Settings → Check Access…** to check the running copy. If access is missing but macOS still lists an older build, choose **Repair Access…** and confirm. This resets only Silicon’s Screen Recording entry and asks macOS for access. Approve it in System Settings and reopen Silicon if prompted. If the reset fails, remove just Silicon from the list and reopen it. Updates never reset permissions automatically. If access is missing after an update, the first capture offers the same repair. The optional launch argument `--request-screen-access` asks macOS for access without taking a screenshot.

Local builds default to ad hoc signing. For repeat development builds, set `SILICON_SIGN_IDENTITY` to the same installed Apple development signing identity before running `./build-macos.sh`.

## Release signing identity

macOS saves a Screen Recording grant together with the app's code signing requirement. An ad hoc signature is tied to one exact build, so every update looked like a different app. From 1.1.8, public builds are signed with one free, self-signed certificate. Its requirement names the bundle ID and the certificate, which stay the same between builds. Moving from 1.1.7 or earlier to 1.1.8 still needs one last approval.

This does not replace Developer ID. Gatekeeper still treats the app as coming from an unidentified developer, and macOS can ask people to reconfirm screen recording on its own schedule.

- `packaging/macos/signing.crt` is the public certificate. The private key stays in the publisher's login Keychain as **Silicon for macOS**. Export a backup from Keychain Access and keep it outside the repository. Losing the key means everyone has to approve access again.
- `./packaging/macos/signing.sh create` made the certificate once. It refuses to replace an existing one.
- `./packaging/macos/signing.sh verify path/to/Silicon.app` checks that a build keeps existing grants. `package-macos.sh` and the feed command both run it and stop on a mismatch.
- To make a local disk image without the release key, set `SILICON_SIGN_IDENTITY=-`. Do not publish it.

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

`build-macos.sh` is ad hoc signed by default. Notarized distribution needs [Developer ID signing and notarization](https://developer.apple.com/documentation/security/notarizing-macos-software-before-distribution), including the hardened runtime, a trusted timestamp and verification of the stapled ticket. The preview script does not perform these steps.

## Sparkle packaging and validation

The build fetches the pinned Sparkle archive from the official GitHub release and checks its SHA-256 before extraction. The updater is a separate AppKit plug-in. Studio does not link Sparkle. Only the public Ed25519 key goes in the app. The publisher keeps the private key in the login Keychain under account `com.github.gunter1235.silicon.sparkle`. No signing credentials are needed to build or run tests. Back up the signing key securely outside the repo. Without it, existing ad hoc installs would require manual migration to a new key.

After `./build-macos.sh`, run `./packaging/macos/sparkle.sh test` on a Mac with OpenSSL 3 on PATH. Optionally pass an older Sparkle-enabled Silicon.app as the second argument after `test`. The fixture re-signs disposable copies with unique identifiers, generates a temporary update key and signing certificates in throwaway keychains and serves a signed DMG over loopback. It covers moving from ad hoc to certificate signing and updating between two certificate-signed builds, and checks that the second keeps the signing requirement behind a Screen Recording grant. It also checks replacement on quit, saved preferences, Studio startup and rejection of altered feeds and downloads. It does not reset permissions.

### Publishing a Mac update

1. Increment the numeric bundle build for every release. Build and verify the DMG. Check that its release tag matches the intended GitHub prerelease.
2. On the publishing Mac, run `./packaging/macos/sparkle.sh feed macos-v1.1.7-preview.1` with the actual tag. Sparkle generates and verifies `dist/appcast.xml` from the single DMG. Its signing tools may ask for Keychain access. Never put the private key into the repository or workflow logs.
3. Publish the tested DMG and checksum to the matching GitHub prerelease with `--latest=false`. Verify the uploaded bytes before offering them through Sparkle.
4. Copy `dist/appcast.xml` unchanged to `packaging/macos/appcast.xml`. Confirm the build, bundle ID and download URL. Submit the signed feed via PR. Merging makes the new version discoverable through the raw GitHub URL. Do not edit a signed XML file by hand. No separate server or GitHub token is required for clients.
