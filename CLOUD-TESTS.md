# Silicon remote tests

## Hosted Windows and Linux checks

Open [Silicon snapping checks](https://github.com/dormonf/Silicon/actions/workflows/silicon-checks.yml) and choose **Run workflow** on the branch being tested. The default runs both platforms. The equivalent command is

```sh
gh workflow run silicon-checks.yml -R dormonf/Silicon --ref main -f desktop=true -f platform=all
```

The Windows job exercises the Rust hover selector against real Win32 child windows, then opens generated local fixtures in Notepad, Chrome and Edge where installed. It compares the selected area with native editor bounds or measured webpage pixels, checks accessibility roles, and probes the title or toolbar separately. Check the **Live application snapping** log for each PASS, FAIL or SKIP. The tests are ignored by ordinary Cargo runs and require an opted-in GitHub-hosted Windows desktop. They send no simulated input and upload no screenshots. Only geometry and test diagnostics appear in the logs.

Use `platform=windows` or `platform=linux` to repeat just one job. Set `desktop=false` to omit the interactive Windows cases. This manual workflow consumes GitHub Actions minutes only when dispatched. It never deploys, installs Silicon or changes startup or hotkeys.

### Extended hosted checks

Set the workflow's `apps` input to select extra live applications. It defaults to `all`. Select `none` to keep only the core checks. Both paths run on disposable GitHub-hosted Windows sessions. All interactive tests require `desktop=true`.

| Value | What the Windows job checks |
| --- | --- |
| `explorer` | A generated folder in File Explorer. Compare the navigation tree, name and metadata columns, scroll indicators, Tab cycling and caption to actual Windows bounds. |
| `workspace` | Both File Explorer and VS Code. |
| `code` | A fresh VS Code profile with generated files. Compare the text editor and Explorer sidebar to independently measured paint, including the first preview. |
| `sheets` | Launch a generated worksheet in LibreOffice Calc and, when present, Excel desktop. Compare the filled cells and toolbar with the selections. Missing desktop Excel is logged separately. |
| `webexcel` | Open Microsoft's public Financial Sample workbook in Excel for the web inside a clean Edge profile. Verify worksheet rows, page bounds and exclusion of browser controls. This tests the web viewport, not the native Excel grid. |
| `discord` | Complete Discord's normal first launch and require the actual desktop sign-in fields. Also check the web form and its Tab cycle. No sign-in or typing. Private conversations and channels are outside this test. |
| `excel` | Require Microsoft-signed desktop Excel in viewer mode. Open a generated .xlsx, check the native XLMAIN window, compare filled cells with the selected grid and test the toolbar and Shift. Requires the Office agreement option below. |
| `native` | Require both desktop Excel and the signed-out desktop Discord form. The checks fail if either desktop app is unavailable. |
| `online` | Run both the Excel web and Discord checks. |

The `excel` and `native` choices require an operator who accepts Microsoft's Office terms to explicitly enable `accept_office_terms` for that dispatch. Only these two choices can install Office. The workflow uses the [Office Deployment Tool](https://www.microsoft.com/en-us/download/details.aspx?id=49117) and [Microsoft's read-only viewer mode](https://learn.microsoft.com/en-us/microsoft-365-apps/licensing-activation/overview-viewer-mode). It launches Excel with a local file, observes the visible window and closes the disposable process. It does not use Office COM automation, enter credentials or edit a document in Excel. Neither the default run nor the Calc test accepts Office terms.

In the broader `all` and `online` runs, an independently verified Discord startup window that never reaches sign-in can still produce an explicit skip. In targeted `discord` and `native` runs an unavailable form fails the job.

The expanded job downloads the selected applications from their vendors and verifies Windows signatures before launching them. It uses no personal profile, uploads no screenshots and stores no installer on a developer machine. A failed download or missing reference geometry fails the relevant check. The job continues with the remaining apps to preserve diagnostics. VS Code and Discord are current stable builds, so check the recorded versions when comparing runs.

## Instructions for the Cloud session

Use the repository root or extract the source archive. Use recent stable Rust with Cargo and a system linker. The Windows build used Rust 1.95. For complete movie coverage, provide FFmpeg and FFprobe on PATH with the H.264, AAC, GIF and PNG codecs available. The tests generate temporary source images, XML, video and audio fixtures. No private screenshots are required.

In a Codex Cloud checkout or **Silicon-Rust-Source.zip** with access to the crates in Cargo.lock, use

```sh
cargo test --locked -j 2 -- --test-threads=1 --nocapture
```

With **Silicon-Cloud-Tests.zip**, keep the hidden portable/.cargo directory and run the following in Linux. This second bundle carries the first archive's exact Rust sources plus a platform-specific Cargo manifest and vendored sources. It needs no registry connection.

```sh
cd portable
cargo test --locked --offline -j 2 -- --test-threads=1 --nocapture
```

Report the results for both Silicon and SiliconStudio. Include any skipped media coverage. A missing FFmpeg installation causes the generated movie check to print a diagnostic and return early. The benchmark printed by the image test is useful only in an optimized build. Add `--release` before the double dash for performance work. Timings cover encoding and clipboard preparation, excluding disk writes and Windows capture.

## What the portable tests cover

- Cross-application selection, including file manager panes, spreadsheet grids, office ribbons, media, editor splits, terminals, chat windows, custom title bars, embedded renderers, browser split views, scrollbar matching, nested controls and Tab cycling. Pixel fixtures include painted dividers, repeating grids, text, noisy images, high DPI and negative coordinates.
- Screenshot encoders, pixel layout, output naming, collision handling, profile import, key validation and retained XML settings.
- Vertical and horizontal stitching, fixed headers, rejection of ambiguous overlap and size limits.
- Editor geometry, project reopening, masks, image effects, clipping and frames. Guide exports include HTML, DOCX, PDF and GIF.
- Media processing and filter placement, synthetic frame export, clip trimming, masking, speed, sound handling, GIF conversion, appending and cancellation.

## Windows verification

Windows-only hooks, pixel capture, accessibility calls, OCR, speech, microphone, webcam, actual clipboard and shell integration cannot be verified by a Linux pass. On a disposable Windows runner with the Windows SDK, MSVC build tools and Rust installed, use `.\Build.ps1 -Online -Test`. This compiles both programs and exercises synthetic Windows checks. The included GitHub Actions workflow uses a manual trigger. It does not publish or install the app.

Extended manual acceptance requires a separate Windows desktop. When available, open a browser with several tabs and a visible favorites bar. With the pointer over the webpage, invoke Region or window. The default outline should include site navigation and the scrollbar while excluding the browser's tabs, address field, bookmarks and frame. Use Tab and Shift+Tab to cycle the detected regions. Repeat with the favorites bar hidden, a vertical tab strip, docked tools and a second monitor at a different scale. Try Shift for a whole window, Ctrl for a display, drag for a custom area and Esc to cancel. Verify returned pixels against the preview. Confirm recording, pause, resume and F24 stop on a generated test scene before switching startup.

For a targeted Linux check, run `cargo test --locked --bin Silicon snap:: -- --nocapture` in the selected working directory. Add `--offline` for the bundled copy. These synthetic cases test the rectangle selection logic. They do not run Windows UI Automation.

On the separate Windows desktop, also compare the file tree, list and preview in Explorer, a split code editor and terminal, a spreadsheet grid, a document ribbon and a chat conversation. Confirm the title bar selects the whole window, moving after Tab restores hover selection, and the selected region never changes between press and release. On an area confirmed to scroll, compare the normal click with the orange arrow. Only the latter should scroll. Verify the arrow is absent while selecting video and OCR regions. Check the saved image contains no overlay graphics.

No automatic installation, startup modification, repository creation or upload occurs in these steps. The separately invoked installer targets the reviewed Windows profile and should stay off CI.
