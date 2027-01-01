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

fn startup_snap(targets: &Targets, root: HWND, outer: Rect) -> bool {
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
    println!("PASS Discord desktop startup window {outer:?} first={first:?} default={pick:?} Shift={whole:?}");
    true
}

fn report_readiness(ready: bool) {
    use std::io::Write;
    let path = env::var_os("GITHUB_OUTPUT").expect("runner step outputs");
    let mut step = std::fs::OpenOptions::new().append(true).open(path).unwrap();
    writeln!(step, "form_ready={ready}").unwrap();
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
    let mut saw_form_window = false;
    let mut updater_polls = 0;
    let mut last = String::new();
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(if startup_only { 125 } else { 40 }) {
        let targets = Targets::collect(screen);
        let mut state = "no visible app window".to_owned();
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
            let fields = match unsafe { edits(&api, root, outer) } {
                Ok(fields) => fields,
                Err(e) => {
                    state = format!("pid={pid} window={outer:?} UIA HRESULT={:?}", e.code());
                    continue;
                }
            };
            state = format!("pid={pid} window={outer:?} edit bounds and password flags={fields:?}");
            if !web
                && fields.is_empty()
                && (190..=440).contains(&outer.w)
                && (210..=480).contains(&outer.h)
            {
                if !startup {
                    startup = startup_snap(&targets, root, outer);
                }
                if let Some(status) = unsafe { startup_status(&api, root) } {
                    state.push_str(&format!(" startup={status}"));
                    if matches!(
                        status,
                        "update failed" | "retrying" | "checking for updates"
                    ) {
                        updater_polls += 1;
                    }
                }
            } else if outer.w > 440 || !fields.is_empty() {
                saw_form_window = true;
            }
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
                if !startup && !startup_snap(&targets, root, outer) {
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
            } else if let Some(update) = env::var_os("SILICON_DISCORD_LAUNCHER") {
                // Use the same installed Squirrel launcher as the Windows shortcut.
                let path = PathBuf::from(update);
                app = Command::new(&path);
                app.current_dir(path.parent().unwrap())
                    .args(["--processStart", "Discord.exe"]);
            } else {
                app.current_dir(exe.parent().unwrap());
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
        if state != last {
            println!("Discord.exe +{}s {state}", start.elapsed().as_secs());
            last = state;
        }
        sleep(Duration::from_millis(1000));
    }
    // Only the dedicated startup test may report an unavailable form. The
    // separate signed_out_fields check is strict, with no success-on-timeout.
    if startup_only
        && startup
        && !saw_form_window
        && updater_polls >= 30
        && ["checking for updates", "update failed", "retrying"]
            .iter()
            .any(|&s| last.ends_with(s))
    {
        println!("::warning::SKIP Discord desktop form. Still in updater after {updater_polls} checks. Only desktop startup snapping verified.");
        report_readiness(false);
        return;
    }
    panic!("Discord signed-out form not verified: {last}");
}
