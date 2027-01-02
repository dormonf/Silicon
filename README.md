# Silicon

Capture a region, window or display, annotate it in Studio, then paste the image or drag the file into another app. Screenshots stay in a folder you choose.

| Platform | Download | Guide |
| --- | --- | --- |
| Windows x64 | [Installer (.msi)](https://github.com/dormonf/Silicon/releases/latest/download/Silicon-Windows-x64.msi) · [Portable ZIP](https://github.com/dormonf/Silicon/releases/latest/download/Silicon-Windows-x64.zip) | [Windows setup](#windows) |
| macOS · Apple Silicon | [Download disk image (.dmg)](https://github.com/dormonf/Silicon/releases/download/macos-v1.1.13-preview.1/Silicon-macOS-arm64.dmg) | [Mac preview setup](#macos) |

## macOS

**Apple Silicon preview 1.1.13** · [Release notes and SHA-256 checksum](https://github.com/dormonf/Silicon/releases/tag/macos-v1.1.13-preview.1)

Requires a Mac with an M-series chip. The build targets macOS 11 or later. Intel Macs are unsupported.

> [!IMPORTANT]
> This preview is self-signed and has not been notarized by Apple. macOS may block the first launch. If you trust the download and see an unverified developer warning, follow [Apple’s instructions for opening an app](https://support.apple.com/en-us/102445). Do not override a malware or damaged-app warning.

1. Open **Silicon-macOS-arm64.dmg** and drag **Silicon** onto **Applications**.
2. Eject the disk image. Open **Silicon** from **Applications** and choose a screenshot folder. The default is **Pictures/Silicon**.
3. Click the camera in the menu bar or press **⌥⌘S** (Option–Command–S). When prompted, allow Silicon in **Privacy & Security → Screen & System Audio Recording** (called **Screen Recording** on older systems). Quit and reopen Silicon if asked.
4. Press **⌥⌘S** again and drag over a region. Silicon saves a PNG and copies it to the clipboard. Use **⌥⌘W** for a window or **⌥⌘G** for the main display.

Click the camera to drag one of your three latest screenshots into an upload field. Double-click a thumbnail to open it in Studio. Add arrows, lines, shapes, pen strokes, highlights, text or numbered steps, and move or change them afterwards. You can also crop the image, and blur or redact part of it. **Save Copy** keeps the original. Open **History** to browse PNG, JPEG and HEIC images in your screenshot folder. In grid view, drag from the blank margins to select multiple images, then drag them into another app. Choose **Settings** to change shortcuts, region style, folders and cleanup.

### Mac updates

**Upgrading from 1.1.6 or earlier?** [Download 1.1.13](https://github.com/dormonf/Silicon/releases/download/macos-v1.1.13-preview.1/Silicon-macOS-arm64.dmg) and install it manually once. Save edits, quit Studio and Silicon, then drag Silicon into Applications and choose **Replace**.

On macOS 12 or later, open **Settings → Mac updates → Updates…** to choose manual checks, daily notifications, or automatic downloads that install when you quit Silicon. Sparkle verifies the signed feed and download. Click **Update** in the History or Settings sidebar to check now. On macOS 11, use **Update** to find the latest Mac download and install it manually.

**Updating from 1.1.7 or earlier?** macOS will ask for screen recording access one more time. Take a capture and follow the prompt. From 1.1.8 every release uses the same signing certificate, so later updates are designed to keep the access.

If capture fails after an update even though Silicon is listed in Screen Recording, choose **Settings → Check Access… → Repair Access…**. Confirm the reset, grant access again and reopen Silicon if prompted. Only Silicon’s Screen Recording permission is reset.

See the [Mac guide](MACOS.md) for permissions, cleanup and building from source. Recording and OCR are available on Windows.

## Windows

**[Download the Windows x64 installer](https://github.com/dormonf/Silicon/releases/latest/download/Silicon-Windows-x64.msi)** · [ZIP](https://github.com/dormonf/Silicon/releases/latest/download/Silicon-Windows-x64.zip) · [Release notes and checksums](https://github.com/dormonf/Silicon/releases/latest)

Run the MSI and open **Silicon** from Start. For the ZIP, extract all files together and launch **Silicon.exe**. Studio needs a graphics driver with OpenGL 2.0 or newer. These packages are unsigned. Silicon leaves other capture tools running.

**Start Silicon with Windows** is on by default for your Windows account. The installer registers it during setup. The ZIP registers it when you first start Silicon. At sign-in Silicon runs quietly in the tray. To opt out, clear **Settings → Workspace → Start Silicon with Windows** and choose **Save settings**. This is independent of the **Start minimized** option. Windows can also block startup under **Apps → Startup**.

The MSI removes its own sign-in command on uninstall. Before moving or deleting a ZIP copy, turn off **Start Silicon with Windows**. After moving, you can turn it back on from the new location.

On a new profile, press **Ctrl+Alt+S** to capture a region. The first launch offers to review shortcuts from Screenpresso, ShareX and Greenshot in standard local folders. Select **Review shortcuts** to read a configuration, check the actions to copy and choose **Import selected**. You can also keep the defaults and return to **Settings → Shortcuts → Import shortcuts** later. Unsupported actions, including numeric ShareX job IDs, are skipped. Only shortcuts are copied. If another tool still holds a key, exit that tool or reassign the shortcut.

**After setup, Silicon starts in the system tray.** Your capture shortcuts work immediately. Click the tray icon or open Silicon again to see your library. To open the library on every normal launch, clear **Settings → Workspace → Start minimized to the system tray** and save. An explicit `--workspace` command always opens the library. The `--tray` command always starts quietly.

New installations save to **Pictures\\Silicon** and reuse any existing Silicon profile. Right-click the tray icon and choose **Quit Silicon** to exit. Uninstall through Windows Settings or delete the extracted ZIP folder. Captures, settings and projects are preserved.

On Windows, Silicon also records video. Both the tray app and the on-demand Studio application are written in Rust. The interface uses white, charcoal and orange. Windows supplies accessibility, OCR, speech and sharing services. Recording and conversion use the external FFmpeg tools.

### Automatic updates

**Upgrading from 1.0.0?** Quit Silicon once and run the [latest MSI](https://github.com/dormonf/Silicon/releases/latest/download/Silicon-Windows-x64.msi). For a portable copy, replace the four application files using the [latest ZIP](https://github.com/dormonf/Silicon/releases/latest/download/Silicon-Windows-x64.zip). Keep using the same installation type.

**Already using 1.1.0 through 1.1.2?** Choose **Settings → Updates → Check for updates** once to get the new startup check immediately, or wait for your existing daily check.

Starting with 1.1.3, the public Windows x64 app checks GitHub in the background when the tray starts, including at Windows sign-in. It checks again once a day while running. Opening Studio or taking a screenshot with an existing tray does not trigger another check.

No login, scheduled task or separate updater installation is needed. Silicon downloads a signed description of the current release, verifies it with the built-in public key, then checks the SHA-256 digest of the matching package. The updater sends no screenshots, preferences or shortcuts. Windows may still display an unknown-publisher warning during manual installation.

- Leave Silicon in the tray and close the workspace, pinned images, editors and settings when convenient. Automatic installation waits for Studio to close, captures to finish and at least ten seconds without keyboard or mouse input. The tray restarts on its own.
- Under **Settings → Updates**, choose **Check for updates** to install an available update when Silicon is free. To opt out of background checks, clear **Keep Silicon up to date automatically** and save. Manual checks still work.
- The MSI updates through Windows Installer. Portable copies need a writable local folder with both executables together. If a download fails, Silicon retries later. Check **Settings → Updates** for the latest status.

### Select regions across applications

Press your capture shortcut and move over the area you want. The outline previews exactly what a click will capture. Hold the pointer briefly to let the app report nested regions. The lens shows the type of target and how many choices are available. The workspace stays visible during screenshots. Move it aside if you want to capture what's behind it.

| Pointer location | Expected selection |
| --- | --- |
| Window title bar | The entire window |
| Top edge of a display | That display |
| File manager | Navigation tree, file list, preview pane or toolbar |
| Code editor or chat client | Editor, conversation, file tree, terminal or docked pane |
| Document, image or spreadsheet | Document area, media, grid, toolbar or other visible section |
| Browser content | The visible webpage, including its own navigation and scrollbar, with browser tabs and the address bar outside the selection |
| Custom-drawn interface | A pane bounded by strong horizontal or vertical dividers, when present |

- **Click** to capture the highlighted rectangle. **Drag** to draw a custom rectangle.
- **Tab** cycles through available regions. **Shift+Tab** cycles backward. Small icons, individual controls and rows may be available this way. A deliberate pointer movement resumes automatic selection.
- When Windows reports a vertically scrollable area, an **orange down arrow** can appear on the selection. Click the arrow to start a scrolling capture. A click elsewhere on the outline captures only the visible area. The arrow is absent when selecting a recording, OCR area or manual stitching region.
- Hold **Shift** to target the window or **Ctrl** to target the display. The top edge also selects the display.
- Use the mouse wheel to zoom the lens. Arrows move the pointer one physical pixel. Shift with arrows moves ten. **M** toggles the pointer, **H** toggles hints and **Esc** cancels. In color mode, **H** changes HEX or RGB.

Silicon combines native Windows child rectangles, UI Automation roles, scrollability and measured edges in the frozen image. It checks the owning application's executable name on browser-like windows so that desktop apps using Chromium can retain their pane behavior. It does not request page text, field contents or URLs. No browser extension is required. Some apps provide little structure. Ambiguous layouts can fall back to the window. Inspect the outline or drag manually in those cases.

The hover and click behavior follows Screenpresso's [all-in-one capture instructions](https://www.screenpresso.com/docs/ScreenpressoHelp.pdf#page=15) and its [description of title-bar selection](https://www.screenpresso.com/releases/screenpresso-2-1-10/). Silicon uses its own hit testing and ranking. The references describe the interaction without publishing the underlying algorithm.

### Shortcuts in the optional F24 migration profile

These bindings apply to the original migration build. The public installer and ZIP start with only **Ctrl+Alt+S** assigned to Region or window. The same binding stops a recording.

| Shortcut | Action |
| --- | --- |
| F24 | Region, webpage or window |
| Shift + Print Screen | Previous capture rectangle |
| Win + Ctrl + Print Screen | Workspace |
| Win + Shift + Print Screen | Manual vertical stitching |
| Ctrl + Shift + Print Screen | Choose a recording area |
| Ctrl + Print Screen | Record the previous area, or select one on first use |
| F24 during recording | Stop and save |

Open Silicon from Start or left-click its tray icon. Right-click the icon for commands. Closing the workspace exits that window and leaves the tray running. **Quit Silicon** releases shortcuts. Settings supports 19 action bindings. Click to record a shortcut or enter a combination. Backspace clears a binding. Conflicts with Windows or other apps appear in the workspace.

### Profile and storage

An upgrade reuses `%LOCALAPPDATA%\Silicon\Settings.xml`. Existing captures stay in Pictures\Screenpresso. The reviewed profile saves timestamped PNGs and copies to the clipboard, with no sound, editor popup or mouse pointer. The workspace opens at 670 × 480 where the saved position is visible. The default export location is Downloads. No capture is shared automatically. The app can also import supported preferences from the previous profile on first use. Account credentials and vendor licenses are outside the import.

A new capture receives a unique name. The last selection and video region are separate. Editable projects retain the original image and layers privately under `%LOCALAPPDATA%\Silicon\Edits`. Older Silicon projects can be read when their saved image matches. Recycling the image may leave the project and its original pixels in this folder. Keep it private.

### Workspace and editing

- Double-click to open an image or video. Search by name with **Ctrl+F**. Use Ctrl or Shift to select several captures. The library shows 120 items per page. Sort by date, name or size. **F** toggles a favorite. **F5** refreshes.
- Use **Ctrl+C** for a picture, **Ctrl+Shift+C** for files, **Ctrl+V** to paste and **Ctrl+O** to import. Drag files in or out. Use the Library menu to change folders. Removing a library entry leaves its files intact.
- **Space** pins an image above other windows. Drag to move, use the wheel to resize, or right-click to close. **F2** renames a file. Delete asks before moving files to the Windows Recycle Bin.
- Use **V** to select annotations. Draw lines, arrows, shapes, callouts, text, freehand strokes, steps, highlights, focus areas, magnifiers and watermarks. Use **Ctrl+Z** and **Ctrl+Y** to undo and redo, **Ctrl+S** to save, and **Ctrl+Enter** to save, copy and close. Frame controls add padding, a background, corners, border or shadow.
- Use solid **Redact** for confidential details. Windows OCR can suggest private text regions. Review the entire image before sharing. OCR can miss sensitive text. Share only flattened copies. The Share command opens the Windows chooser.
- Use the **•••** menu for OCR, QR and barcode recognition, file actions, printing and guide creation. Arrange selected images, enter captions and export HTML, Word, PDF or animated GIF. GIF frames contain the images alone. PDF uses a built-in Latin font with limited caption length and replaces unsupported characters. Use HTML or DOCX for long or multilingual text.

### Scrolling and media

For automatic scrolling, select just the scrolling content. Avoid animated overlays and fixed toolbars. Keep the target unobstructed. Use Esc or the floating control to finish. For manual or horizontal capture, scroll down or right with overlap, press **F8** or **Add frame**, then finish. If seams repeat or alignment fails, try shorter steps.

Choose audio inputs, camera and frame rate under **Settings → Recording**, then save recording settings. System audio, microphone and camera start disabled in the reviewed profile. The floating timer shows active inputs and provides pause and stop controls. The video editor supports playback, trim, append, mute, speed, crop, resize, frame export, GIF, SRT captions and fixed privacy masks. A private-text scan reads one selected frame. Fixed masks apply to the first clip. Review moving details and appended clips separately.

Video requires local FFmpeg and FFprobe. Camera, sound devices, Windows speech recognizers and OCR language packs depend on the machine. Android capture requires ADB on PATH and an already authorized device. Silicon uses visible SDR pixels. HDR precision and protected surfaces are unsupported. The application has its own project format and does not provide Screenpresso Cloud, proprietary .presso layers or vendor publishing connectors.

### Build, Cloud checks and recovery

The default local migration build does not contact the update channel. See [publishing updates](.github/UPDATES.md) for the release workflow and signing instructions.

The tray executable is **Silicon.exe**. The second Rust binary, **SiliconStudio.exe**, is packaged as **Silicon.Studio.exe** to preserve the existing launcher and rollback behavior. The tray starts it only when needed. There is no C# application, WPF runtime or ZXing DLL dependency. PowerShell scripts handle building, packaging and per-user installation.

Build on Windows x64 with current stable Rust MSVC, Visual Studio C++ build tools and the Windows SDK. Use `.\Build.ps1 -Online` for the first dependency download and `.\Build.ps1` for subsequent offline builds. The native package goes into `bin\Silicon-Rust`. Adding `-Test` runs synthetic checks. See [Cloud instructions](CLOUD-TESTS.md) for Linux and Windows CI. `.\CloudKit.ps1` produces a source-only ZIP. Add `-OfflineKit -Fetch` to bundle offline Linux dependencies.

The separate `.\Install.ps1 -DryRun` preflight checks the expected per-user startup state, installation paths and F24 profile. An actual install verifies the new process and F24 before updating startup. Finish recordings and close editors first. Use **Restore Stillroom** or **Restore Screenpresso** in Start to roll back after installation. The original applications remain installed. They share the capture directory and may have different retention policies.

The Windows tray accepts `--tray`, `--workspace`, `--region`, `--repeat`, `--monitor`, `--all`, `--window`, `--delay`, `--scroll`, `--manual`, `--horizontal`, `--ocr`, `--barcode`, `--color`, `--video`, `--record`, `--pin`, `--editor`, `--settings`, `--android` and `--quit`.
