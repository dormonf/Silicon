# Silicon

The Windows tray application and Studio are Rust binaries in one Cargo package. The portable selection logic is in `src/snap.rs` and `src/snap/`. Windows capture, Win32 geometry and UI Automation live under `src/capture/`.

## Testing away from the user's desktop

- In Codex Cloud, work from the repository root. Use stable Rust with a system linker and FFmpeg plus FFprobe. During setup, fetch the locked dependencies for the Cloud host with `cargo fetch --locked --target "$(rustc -vV | sed -n 's/^host: //p')"`.
- For a quick check use `cargo test --locked --bin Silicon snap:: -- --nocapture`. Run both binaries' suites with `cargo test --locked -j 2 -- --test-threads=1 --nocapture`. Report skipped media cases.
- Use [the hosted workflow](CLOUD-TESTS.md) for Windows desktop validation. Distinguish real application results from generated layouts. Use disposable fixtures and keep captured pixels out of logs.
- Keep the user's active desktop free during testing. Leave the installed app, startup, hotkeys and user profile unchanged unless a deployment is requested.
