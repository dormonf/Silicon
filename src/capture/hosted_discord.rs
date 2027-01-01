//! Signed-out Discord on a fresh GitHub runner. No interaction with the form.
use super::{draw::View, gdi::Surface, regions::Hover, *};
use std::{
    env,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread::sleep,
    time::{Duration, Instant},
};
use windows::{
    core::Interface,
    Win32::{
        Foundation::HWND as ComWindow,
        System::{Com::*, Variant::VARIANT},
        UI::Accessibility::*,
    },
};
use windows_sys::Win32::{
    Foundation::CloseHandle,
    System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION,
    },
};

fn discord(path: &Path) -> bool {
    path.file_name()
        .and_then(|s| s.to_str())
        .is_some_and(|s| s.eq_ignore_ascii_case("Discord.exe"))
}

// The installer may start the single instance itself, and the updater may
// relaunch it from a newer version directory. Check the actual window owner.
fn owner(hwnd: HWND) -> Option<u32> {
    unsafe {
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return None;
        }
        let mut path = [0u16; 1024];
        let mut len = path.len() as u32;
        let ok = QueryFullProcessImageNameW(process, 0, path.as_mut_ptr(), &mut len);
        CloseHandle(process);
        (ok != 0 && discord(Path::new(&String::from_utf16_lossy(&path[..len as usize]))))
            .then_some(pid)
    }
}

// Independent reference geometry from the visible Edit controls. The Boolean
// password marker distinguishes the sign-in form from unrelated text boxes.
// Never request a name, value, text pattern, screenshot file or focus change.
unsafe fn edits(
    api: &IUIAutomation,
    hwnd: HWND,
    outer: Rect,
) -> windows::core::Result<Vec<(Rect, bool)>> {
    let root = api.ElementFromHandle(ComWindow(hwnd))?;
    let condition = api.CreatePropertyCondition(
        UIA_ControlTypePropertyId,
        &VARIANT::from(UIA_EditControlTypeId.0),
    )?;
    let cache = api.CreateCacheRequest()?;
    cache.SetTreeScope(TreeScope_Element)?;
    cache.AddProperty(UIA_BoundingRectanglePropertyId)?;
    cache.AddProperty(UIA_IsOffscreenPropertyId)?;
    cache.AddProperty(UIA_IsPasswordPropertyId)?;
    let found = root.FindAllBuildCache(TreeScope_Descendants, &condition, &cache)?;
    let mut fields = Vec::new();
    for i in 0..found.Length()?.min(16) {
        let e = found.GetElement(i)?;
        if e.CachedIsOffscreen()?.as_bool() {
            continue;
        }
        let r = e.CachedBoundingRectangle()?;
        let rect = Rect::new(r.left, r.top, r.right - r.left, r.bottom - r.top);
        if rect.w >= 100 && rect.h >= 15 && outer.covers(rect) {
            fields.push((rect, e.CachedIsPassword()?.as_bool()));
        }
    }
    fields.sort_by_key(|(r, _)| r.y);
    Ok(fields)
}

fn verify(
    targets: &Targets,
    root: HWND,
    outer: Rect,
    surface: &Surface,
    field: Rect,
    label: &str,
    web: bool,
) -> bool {
    let point = POINT {
        x: field.x + field.w / 2,
        y: field.y + field.h / 2,
    };
    if targets.window_at(point) != Some((root, outer))
        || unsafe { GetAncestor(WindowFromPoint(point), GA_ROOT) } != root
    {
        println!("Discord.exe {label} obscured at ({}, {})", point.x, point.y);
        return false;
    }
    let view = View {
        screen: outer,
        display: monitor_at(point),
        selected: Rect::default(),
        point,
        dpi: dpi_at(point),
        zoom: 9,
        cursor: false,
        color: false,
        rgb: false,
        help: true,
        dragging: false,
        scrollable: false,
        mode: "REGION",
        position: None,
    };
    let mut hover = Hover::default();
    let initial = hover.select(targets, surface, view, false, false);
    sleep(Duration::from_millis(550));
    hover.poll(view);
    let (area, role) = hover.select(targets, surface, view, false, false);
    if web {
        // In a real browser the viewport stays the default. Reach the
        // individual fields through the same Tab cycle as the overlay.
        if role != "PAGE" || !area.covers(field) || area.y <= outer.y + 28 {
            println!("Discord web invalid viewport {role} {area:?}, field={field:?}");
            return false;
        }
        for _ in 0..72 {
            hover.cycle(false);
            let (r, kind) = hover.select(targets, surface, view, false, false);
            if r == area {
                break;
            }
            if kind == "EDITOR" && r == field {
                println!("PASS Discord web {label} viewport={area:?} Tab={kind} {r:?}");
                return true;
            }
        }
        println!(
            "Discord web {label} missing from Tab, expected {field:?}, UIA={:?}",
            hover.uia_hits()
        );
        return false;
    }
    let matched = role == "EDITOR"
        && area.contains(point)
        && area.x.abs_diff(field.x) <= 2
        && area.y.abs_diff(field.y) <= 2
        && area.right().abs_diff(field.right()) <= 2
        && area.bottom().abs_diff(field.bottom()) <= 2;
    println!("Discord.exe field={label} expected={field:?} initial={initial:?} default={role} {area:?} pass={matched}");
    if !matched {
        println!("Discord.exe UIA hits={:?}", hover.uia_hits());
    }
    matched
}

struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() };
    }
}

#[test]
#[ignore = "requires an opted-in GitHub-hosted Windows desktop with signed-out Discord"]
fn desktop_windows() {
    exercise(false, true);
}

#[test]
#[ignore = "requires the hosted Discord desktop form to be available"]
fn signed_out_fields() {
    exercise(false, false);
}

#[test]
#[ignore = "requires an opted-in GitHub-hosted Windows desktop with Edge"]
fn signed_out_web() {
    exercise(true, false);
}

// A new client first displays its standalone updater. Limit this check to
// small, non-editable windows. Compare known public status strings in memory
// and only emit a fixed category, never provider text.
unsafe fn startup_status(api: &IUIAutomation, root: HWND) -> Option<&'static str> {
    let node = api.ElementFromHandle(ComWindow(root)).ok()?;
    let condition = api
        .CreatePropertyCondition(
            UIA_ControlTypePropertyId,
            &VARIANT::from(UIA_TextControlTypeId.0),
        )
        .ok()?;
    let items = node.FindAll(TreeScope_Descendants, &condition).ok()?;
    for i in 0..items.Length().ok()?.min(12) {
        let label = items
            .GetElement(i)
            .ok()?
            .CurrentName()
            .ok()?
            .to_string()
            .to_lowercase();
        for term in [
            "update failed",
            "retrying",
            "checking for updates",
            "downloading",
            "installing",
            "starting",
            "connecting",
        ] {
            if label.contains(term) {
                return Some(term);
            }
        }
    }
    None
}

// In the hosted image a native dialog can obscure the updater. Never print
// provider text (including profile paths), only known diagnostic categories.
unsafe fn dialog_diagnostics(api: &IUIAutomation, root: HWND) -> Vec<&'static str> {
    let Ok(node) = api.ElementFromHandle(ComWindow(root)) else {
        return vec![];
    };
    let mut content = node.CurrentName().unwrap_or_default().to_string();
    if let Ok(test) = api.CreatePropertyCondition(
        UIA_ControlTypePropertyId,
        &VARIANT::from(UIA_TextControlTypeId.0),
    ) {
        if let Ok(items) = node.FindAll(TreeScope_Descendants, &test) {
            for i in 0..items.Length().unwrap_or(0).min(16) {
                if let Ok(item) = items.GetElement(i) {
                    content.push(' ');
                    content.push_str(&item.CurrentName().unwrap_or_default().to_string());
                }
            }
        }
    }
    let content = content.to_lowercase();
    [
        "javascript",
        "inconsistentinstallerstate",
        "currently running",
        "uncaught exception",
        "fatal",
        "error",
        "module",
        "dll",
        "not found",
        "cannot find",
        "missing",
        "media foundation",
        "mfplat",
        "mf.dll",
        "vcruntime",
        "windows server",
        "not supported",
        "unsupported",
        "version",
        "access is denied",
        "permission",
        "failed",
        "crash",
        "administrator",
        "network",
        "certificate",
        "connection",
        "proxy",
        "download",
        "update",
        "install",
        "discord",
        "corrupt",
        "bad image",
        "redistributable",
        "firewall",
        "log file",
        "entry point",
        "quit",
        "relaunch",
        "restart",
        "runtime",
        "gpu",
        "graphics",
        "driver",
        "avx",
        "sse",
        "cpu",
        "processor",
        "operating system",
        "x64",
        "64-bit",
        "debugger",
        "procedure",
        "memory",
        "disk",
        "blocked",
        "0xc000",
        "0x8007",
        "api-ms-win",
        "kernel32",
        "directx",
        "dxgi",
        "audio",
        "msvcp",
        "winhttp",
        "webview",
        "oauth",
        "timed out",
        "failed to load",
        "welcome back",
        "welcome to discord",
        "verify",
        "sign in",
        "log in",
        "login",
        "register",
        "qr code",
        "email",
        "password",
        "open discord",
        "get started",
        "checking",
        "loading",
        "connecting",
        "access denied",
        "cloudflare",
        "forbidden",
        "rate limit",
        "browser",
        "crashed",
        "reload",
        "retry",
        "something",
        "try again",
        "authentication",
    ]
    .into_iter()
    .filter(|term| content.contains(*term))
    .collect()
}

// Diagnose a fresh Discord profile without logging names, values or images.
unsafe fn desktop_roles(api: &IUIAutomation, root: HWND) -> windows::core::Result<()> {
    let node = api.ElementFromHandle(ComWindow(root))?;
    let request = api.CreateCacheRequest()?;
    request.SetTreeScope(TreeScope_Element)?;
    request.AddProperty(UIA_ControlTypePropertyId)?;
    request.AddProperty(UIA_BoundingRectanglePropertyId)?;
    request.AddProperty(UIA_IsOffscreenPropertyId)?;
    let items =
        node.FindAllBuildCache(TreeScope_Descendants, &api.CreateTrueCondition()?, &request)?;
    let mut roles = std::collections::BTreeMap::new();
    for index in 0..items.Length()?.min(128) {
        let item = items.GetElement(index)?;
        let role = item.CachedControlType()?;
        *roles.entry(role.0).or_insert(0u32) += 1;
        if role == UIA_EditControlTypeId
            || role == UIA_DocumentControlTypeId
            || role == UIA_ButtonControlTypeId
        {
            let b = item.CachedBoundingRectangle()?;
            println!(
                "Discord role={} bounds={:?} offscreen={}",
                role.0,
                (b.left, b.top, b.right, b.bottom),
                item.CachedIsOffscreen()?.as_bool()
            );
        }
    }
    println!(
        "Discord main roles={roles:?} categories={:?}",
        dialog_diagnostics(api, root)
    );
    Ok(())
}

// For a renderer with no accessible descendants, check only public startup
// labels in memory. Neither the pixels nor recognized text leave the process.
fn painted_status(mut surface: Surface, area: Rect) -> windows::core::Result<()> {
    use windows::{
        Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap},
        Media::Ocr::OcrEngine,
        Storage::Streams::DataWriter,
    };
    let Ok(mut frame) = surface.frame(area, area) else {
        return Ok(());
    };
    for px in frame.bgra.chunks_exact_mut(4) {
        px[3] = 255;
    }
    let engine = OcrEngine::TryCreateFromUserProfileLanguages()?;
    let bytes = DataWriter::new()?;
    bytes.WriteBytes(&frame.bgra)?;
    let bitmap = SoftwareBitmap::CreateCopyFromBuffer(
        &bytes.DetachBuffer()?,
        BitmapPixelFormat::Bgra8,
        area.w,
        area.h,
    )?;
    let result = engine.RecognizeAsync(&bitmap)?.get()?;
    let text = result.Text()?.to_string().to_lowercase();
    let tags: Vec<_> = [
        "welcome",
        "log in",
        "login",
        "sign in",
        "get started",
        "password",
        "qr code",
        "email",
        "register",
        "checking",
        "connecting",
        "update",
        "loading",
        "discord",
        "failed",
        "error",
        "crash",
        "bad gateway",
        "browser",
        "network",
        "limited",
        "blocked",
        "forbidden",
        "access denied",
        "reload",
        "unexpected",
        "something",
        "verify",
        "try again",
        "cloudflare",
        "captcha",
        "region",
        "country",
        "proxy",
        "launch",
        "unable",
        "unsupported",
        "server",
    ]
    .into_iter()
    .filter(|term| text.contains(*term))
    .collect();
    println!("Discord painted startup labels={tags:?}");
    Ok(())
}

fn startup_snap(targets: &Targets, root: HWND, outer: Rect, label: &str) -> bool {
    let point = POINT {
        x: outer.x + outer.w / 2,
        y: outer.y + outer.h / 2,
    };
    if targets.window_at(point) != Some((root, outer)) {
        return false;
    }
    let Ok(surface) = Surface::freeze(outer) else {
        return false;
    };
    let view = View {
        screen: outer,
        display: monitor_at(point),
        point,
        dpi: dpi_at(point),
        selected: Rect::default(),
        cursor: false,
        color: false,
        rgb: false,
        help: false,
        dragging: false,
        scrollable: false,
        zoom: 9,
        mode: "REGION",
        position: None,
    };
    let mut hover = Hover::default();
    let first = hover.select(targets, &surface, view, false, false);
    sleep(Duration::from_millis(550));
    if window_bounds(root, targets.screen) != Some(outer) {
        return false;
    }
    hover.poll(view);
    let pick = hover.select(targets, &surface, view, false, false);
    let whole = hover.select(targets, &surface, view, true, false);
    assert_eq!(whole, (outer, "WINDOW"), "Discord startup Shift");
    assert!(outer.covers(pick.0) && pick.0.contains(point));
    assert!(outer.covers(first.0) && first.0.contains(point));
    assert!(!hover.scroll_target(whole.0));
    println!(
        "PASS Discord desktop {label} {outer:?} first={first:?} default={pick:?} Shift={whole:?}"
    );
    true
}

fn report_readiness(ready: bool) {
    use std::io::Write;
    let path = env::var_os("GITHUB_OUTPUT").expect("runner step outputs");
    let mut step = std::fs::OpenOptions::new().append(true).open(path).unwrap();
    writeln!(step, "form_ready={ready}").unwrap();
}

#[derive(Debug, Default)]
struct UpdaterEvidence {
    first: Option<Duration>,
    samples: u32,
    span: Duration,
    latest_is_updater: bool,
    saw_form: bool,
}

impl UpdaterEvidence {
    fn observe(&mut self, elapsed: Duration, updating: bool, form: bool) {
        self.saw_form |= form;
        self.latest_is_updater = updating;
        if updating {
            self.samples += 1;
            self.span = elapsed - *self.first.get_or_insert(elapsed);
        }
    }

    fn unavailable(&self) -> bool {
        !self.saw_form
            && self.latest_is_updater
            && self.samples >= 10
            && self.span >= Duration::from_secs(90)
    }
}

#[test]
fn updater_requires_sustained_evidence_and_never_overrides_a_form() {
    let mut evidence = UpdaterEvidence::default();
    for n in 0..10 {
        evidence.observe(Duration::from_secs(n), true, false);
    }
    assert!(!evidence.unavailable());
    evidence.observe(Duration::from_secs(100), true, false);
    assert!(evidence.unavailable());
    evidence.observe(Duration::from_secs(105), false, false);
    assert!(!evidence.unavailable());
    evidence.observe(Duration::from_secs(110), true, true);
    evidence.observe(Duration::from_secs(120), true, false);
    assert!(!evidence.unavailable());
}

fn exercise(web: bool, startup_only: bool) {
    for (key, value) in [
        ("GITHUB_ACTIONS", "true"),
        ("RUNNER_OS", "Windows"),
        ("RUNNER_ENVIRONMENT", "github-hosted"),
        ("SILICON_HOSTED_UI", "1"),
    ] {
        assert_eq!(
            env::var(key).as_deref(),
            Ok(value),
            "requires {key}={value}"
        );
    }
    let exe = if web {
        ["ProgramFiles(x86)", "ProgramFiles"]
            .into_iter()
            .filter_map(env::var_os)
            .map(|p| PathBuf::from(p).join("Microsoft/Edge/Application/msedge.exe"))
            .find(|p| p.is_file())
            .expect("Edge required")
    } else {
        let p =
            PathBuf::from(env::var_os("SILICON_DISCORD_EXE").expect("missing SILICON_DISCORD_EXE"));
        assert!(
            p.is_absolute() && discord(&p),
            "expected full path to Discord.exe"
        );
        p
    };
    unsafe {
        SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        CoInitializeEx(None, COINIT_MULTITHREADED)
            .ok()
            .expect("COM initialization failed");
    }
    let _apartment = Apartment;
    let api: IUIAutomation =
        unsafe { CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER) }.unwrap();
    if let Ok(timed) = api.cast::<IUIAutomation2>() {
        unsafe {
            let _ = timed.SetConnectionTimeout(1000);
            let _ = timed.SetTransactionTimeout(1500);
        }
    }
    let screen = desktop();
    assert!(screen.valid(), "no Windows desktop");
    let mut launcher: Option<std::process::Child> = None;
    let mut finished = false;
    let mut attempts = 0;
    let mut startup = false;
    let mut checked_dialog = None;
    let mut inspected_at = 0;
    let mut raised = false;
    let mut main_verified = false;
    let mut evidence = UpdaterEvidence::default();
    let mut last = String::new();
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(if startup_only { 125 } else { 40 }) {
        let targets = Targets::collect(screen);
        let mut windows = Vec::new();
        let mut updating = false;
        let mut covering_dialog = None;
        let mut form = false;
        let mut visible = false;
        for &(root, outer) in &targets.windows {
            let pid = if web {
                let mut pid = 0;
                unsafe { GetWindowThreadProcessId(root, &mut pid) };
                if !launcher.as_ref().is_some_and(|c| c.id() == pid) {
                    continue;
                }
                pid
            } else {
                let Some(id) = owner(root) else {
                    continue;
                };
                id
            };
            visible = true;
            // Electron can own auxiliary windows. A wide helper alone is
            // not a sign-in form. An exposed main window still blocks a
            // skip even when its UIA provider has failed or has no edits.
            let center = POINT {
                x: outer.x + outer.w / 2,
                y: outer.y + outer.h / 2,
            };
            let exposed = targets.window_at(center) == Some((root, outer));
            let tool = unsafe { GetWindowLongW(root, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW != 0 };
            let main = outer.w > 440
                && outer.h >= 240
                && !tool
                && (exposed || unsafe { GetForegroundWindow() == root });
            form |= main;
            let fields = match unsafe { edits(&api, root, outer) } {
                Ok(fields) => fields,
                Err(e) => {
                    windows.push(format!(
                        "pid={pid} window={outer:?} main={main} UIA HRESULT={:?}",
                        e.code()
                    ));
                    continue;
                }
            };
            form |= !fields.is_empty();
            let class = window_class(root);
            if startup_only && outer.w > 440 && outer.h >= 240 && !tool {
                if !exposed && !raised {
                    if let Some((cover, bounds)) = targets.window_at(center) {
                        println!(
                            "Discord main window covered by {} {bounds:?}",
                            window_class(cover)
                        );
                    }
                    // Raise only the verified application on the disposable
                    // desktop. Do not dismiss prompts or synthesize input.
                    unsafe {
                        BringWindowToTop(root);
                        SetForegroundWindow(root);
                    }
                    raised = true;
                    continue;
                }
                let elapsed = start.elapsed().as_secs();
                if elapsed >= inspected_at + 12 && inspected_at < 42 {
                    if let Err(e) = unsafe { desktop_roles(&api, root) } {
                        println!("Discord main UIA status {:?}", e.code());
                    }
                    if exposed && fields.is_empty() {
                        if let Ok(surface) = Surface::freeze(outer) {
                            if let Err(e) = painted_status(surface, outer) {
                                println!("Discord startup labels unavailable {:?}", e.code());
                            }
                        }
                    }
                    inspected_at = elapsed;
                }
                if !main_verified && exposed && elapsed >= 14 {
                    main_verified = startup_snap(&targets, root, outer, "main window");
                }
            }
            let mut state = format!("pid={pid} window={outer:?} class={class} main={main} exposed={exposed} edit bounds and password flags={fields:?}");
            if startup_only && exposed && fields.is_empty() && !main && outer.w > 440 {
                if checked_dialog != Some(root) {
                    let categories = unsafe { dialog_diagnostics(&api, root) };
                    println!("Discord startup dialog class={class} categories={categories:?}");
                    if startup_snap(&targets, root, outer, "startup dialog") {
                        checked_dialog = Some(root);
                    }
                }
                if checked_dialog == Some(root) && class == "#32770" {
                    covering_dialog = Some((pid, outer));
                }
            }
            if !web
                && fields.is_empty()
                && (190..=440).contains(&outer.w)
                && (210..=480).contains(&outer.h)
            {
                if !startup {
                    startup = startup_snap(&targets, root, outer, "startup window");
                }
                if let Some(status) = unsafe { startup_status(&api, root) } {
                    state.push_str(&format!(" startup={status}"));
                    // EnumWindows lists the foremost dialog before its owner.
                    // Only accept an obstruction we independently snapped in
                    // the very same process and which covers the splash.
                    let blocked = covering_dialog
                        .is_some_and(|(id, rect)| id == pid && rect.contains(center));
                    if (exposed || blocked)
                        && matches!(
                            status,
                            "update failed" | "retrying" | "checking for updates"
                        )
                    {
                        updating = true;
                    }
                }
            }
            windows.push(state.clone());
            let Some(pair) = fields.windows(2).find(|pair| {
                let [(email, false), (password, true)] = *pair else {
                    return false;
                };
                // A reveal button may consume the right end of the second row.
                email.x.abs_diff(password.x) <= 8
                    && email.w.abs_diff(password.w) <= (email.w / 4) as u32
                    && email.bottom() <= password.y
                    && password.y - email.bottom() <= email.h * 5
            }) else {
                continue;
            };
            if startup_only {
                if !startup && !startup_snap(&targets, root, outer, "main window") {
                    continue;
                }
                report_readiness(true);
                return;
            }
            println!("Discord.exe {state}");
            let surface = Surface::freeze(outer).expect("cannot freeze the signed-out window");
            let email = verify(
                &targets,
                root,
                outer,
                &surface,
                pair[0].0,
                "identifier",
                web,
            );
            let password = verify(&targets, root, outer, &surface, pair[1].0, "password", web);
            if email && password {
                if web {
                    if let Some(child) = launcher.as_mut() {
                        let _ = child.kill();
                        let _ = child.wait();
                    }
                }
                println!(
                    "PASS Discord {} signed-out fields",
                    if web { "web" } else { "desktop" }
                );
                return;
            }
            attempts += 1;
            assert!(
                attempts < 5,
                "Discord.exe default field snap mismatch: {state}"
            );
        }
        if !visible && launcher.is_none() && exe.is_file() {
            let mut app = Command::new(&exe);
            if web {
                let profile =
                    PathBuf::from(env::var_os("RUNNER_TEMP").unwrap()).join("Silicon-Discord-Edge");
                app.arg(format!("--user-data-dir={}", profile.display()))
                    .args([
                        "--no-first-run",
                        "--disable-sync",
                        "--no-default-browser-check",
                        "--disable-features=msEdgeFirstRunExperience",
                        "--new-window",
                        "--start-maximized",
                        "--force-renderer-accessibility",
                        "https://discord.com/login",
                    ]);
            } else {
                app.current_dir(exe.parent().unwrap());
                // The silent installer exits without Squirrel's normal
                // first launch. Complete it once on the clean runner only.
                if startup_only && env::var("SILICON_DISCORD_FIRST_RUN").as_deref() == Ok("1") {
                    app.arg("--squirrel-firstrun");
                    println!("Discord post-install first launch");
                }
                app.arg("--force-renderer-accessibility=complete");
            }
            let child = app
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .expect("could not launch Discord.exe");
            println!(
                "{} launcher pid={}",
                if web { "Edge" } else { "Discord" },
                child.id()
            );
            launcher = Some(child);
        }
        if !finished {
            if let Some(status) = launcher.as_mut().and_then(|p| p.try_wait().ok()).flatten() {
                println!("Launcher exited after {:?}: {status}", start.elapsed());
                finished = true;
            }
        }
        if startup_only {
            evidence.observe(start.elapsed(), updating, form);
        }
        let state = if windows.is_empty() {
            "no visible app window".to_owned()
        } else {
            windows.join(" | ")
        };
        if state != last {
            println!("Discord.exe +{}s {state}", start.elapsed().as_secs());
            last = state;
        }
        sleep(Duration::from_millis(1000));
    }
    // Only the dedicated startup test may report an unavailable form. The
    // separate signed_out_fields check is strict, with no success-on-timeout.
    println!(
        "Discord startup splash verified={startup} dialog verified={} evidence={evidence:?}",
        checked_dialog.is_some()
    );
    if startup_only && (startup || checked_dialog.is_some()) && evidence.unavailable() {
        println!("::warning::SKIP Discord desktop form. Still in updater after {} checks. Only desktop startup snapping verified.", evidence.samples);
        report_readiness(false);
        return;
    }
    panic!("Discord signed-out form not verified: {last}");
}
