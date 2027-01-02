# Silicon

The tray or menu bar application and Studio are two binaries in one Cargo package, for Windows and macOS. The portable selection logic is in `src/snap.rs` and `src/snap/`. Windows capture, Win32 geometry and UI Automation live under `src/capture/`.

The macOS app is under `src/macos/`: AppKit in Objective-C for the interface, with Rust for capture and rendering. Its Studio shares `src/studio/editor/document.rs` and `render.rs` with Windows, so check both platforms when changing those files. Read [MACOS.md](MACOS.md) before building, testing or releasing it.

## Releases

- Windows and macOS versions are independent. Windows uses the version in `Cargo.toml` and `vX.Y.Z` tags. macOS uses `build-macos.sh` and `macos-v` tags.
- Never mark a macOS release as Latest. The Windows updater reads Latest.
- Do not edit `packaging/macos/appcast.xml` by hand. It is signed.
- Do not replace `packaging/macos/signing.crt`. People would lose their Screen Recording access on the next update.

## Testing away from the user's desktop

- In Codex Cloud, work from the repository root. Use stable Rust with a system linker and FFmpeg plus FFprobe. During setup, fetch the locked dependencies for the Cloud host with `cargo fetch --locked --target "$(rustc -vV | sed -n 's/^host: //p')"`.
- For a quick check use `cargo test --locked --bin Silicon snap:: -- --nocapture`. Run both binaries' suites with `cargo test --locked -j 2 -- --test-threads=1 --nocapture`. Report skipped media cases.
- Use [the hosted workflow](CLOUD-TESTS.md) for Windows desktop validation. Distinguish real application results from generated layouts. Use disposable fixtures and keep captured pixels out of logs.
- Keep the user's active desktop free during testing. Leave the installed app, startup, hotkeys and user profile unchanged unless a deployment is requested.

## Testing on macOS

- Run the Rust suites above, the panel and folder fixtures in [MACOS.md](MACOS.md), and `SiliconStudio --self-test` from the built app. None of them capture the screen or use personal files.
- Run `./check-performance.sh` for changes that affect speed or memory, with the display unlocked.
- Do not reset Screen Recording access or replace the installed app unless asked.
