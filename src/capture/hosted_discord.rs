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
fn signed_out_fields() {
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
    let exe =
        PathBuf::from(env::var_os("SILICON_DISCORD_EXE").expect("missing SILICON_DISCORD_EXE"));
    assert!(
        exe.is_absolute() && discord(&exe),
        "expected full path to Discord.exe"
    );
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
    let mut launched = false;
    let mut attempts = 0;
    let mut last = String::new();
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(90) {
        let targets = Targets::collect(screen);
        let mut state = "no visible Discord.exe window".to_owned();
        let mut visible = false;
        for &(root, outer) in &targets.windows {
            let Some(pid) = owner(root) else { continue };
            visible = true;
            let fields = match unsafe { edits(&api, root, outer) } {
                Ok(fields) => fields,
                Err(e) => {
                    state = format!("pid={pid} window={outer:?} UIA HRESULT={:?}", e.code());
                    continue;
                }
            };
            state = format!("pid={pid} window={outer:?} edit bounds and password flags={fields:?}");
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
            println!("Discord.exe {state}");
            let surface = Surface::freeze(outer).expect("cannot freeze the signed-out window");
            let email = verify(&targets, root, outer, &surface, pair[0].0, "identifier");
            let password = verify(&targets, root, outer, &surface, pair[1].0, "password");
            if email && password {
                return;
            }
            attempts += 1;
            assert!(
                attempts < 5,
                "Discord.exe default field snap mismatch: {state}"
            );
        }
        if !visible && !launched && exe.is_file() {
            let child = Command::new(&exe)
                .arg("--force-renderer-accessibility")
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .expect("could not launch Discord.exe");
            println!("Discord.exe launcher pid={}", child.id());
            launched = true;
        }
        if state != last {
            println!("Discord.exe +{}s {state}", start.elapsed().as_secs());
            last = state;
        }
        sleep(Duration::from_millis(1000));
    }
    panic!("Discord.exe signed-out form not verified after 90s: {last}");
}
