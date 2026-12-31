//! First-frame snapping against real child HWNDs. The selector sees only this
//! fixture, and WM_PRINT renders it into memory without copying the desktop.
use super::{draw::View, gdi::Surface, regions::Hover, *};
use std::ptr::null;
use windows_sys::{
    core::{w, PCWSTR},
    Win32::{
        System::LibraryLoader::GetModuleHandleW,
        UI::Controls::{
            InitCommonControlsEx, CCS_NOPARENTALIGN, CCS_NORESIZE, ICC_BAR_CLASSES,
            ICC_TREEVIEW_CLASSES, INITCOMMONCONTROLSEX, TOOLBARCLASSNAMEW, TVIF_TEXT,
            TVINSERTSTRUCTW, TVINSERTSTRUCTW_0, TVITEMW, TVI_LAST, TVI_ROOT, TVM_INSERTITEMW,
            WC_TREEVIEWW,
        },
    },
};

const CLASS: PCWSTR = w!("Silicon.HostedControls");

struct Fixture(HWND);

impl Fixture {
    fn new() -> Self {
        unsafe {
            let controls = INITCOMMONCONTROLSEX {
                dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32,
                dwICC: ICC_BAR_CLASSES | ICC_TREEVIEW_CLASSES,
            };
            assert_ne!(InitCommonControlsEx(&controls), 0, "InitCommonControlsEx");
            let class = WNDCLASSW {
                lpfnWndProc: Some(DefWindowProcW),
                hInstance: GetModuleHandleW(null()),
                lpszClassName: CLASS,
                ..Default::default()
            };
            assert_ne!(
                RegisterClassW(&class),
                0,
                "{}",
                gdi::win_error("RegisterClassW")
            );
            let root = CreateWindowExW(
                WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
                CLASS,
                w!("Silicon test workspace"),
                WS_OVERLAPPEDWINDOW,
                24,
                24,
                720,
                512,
                null_mut(),
                null_mut(),
                class.hInstance,
                null(),
            );
            assert!(
                !root.is_null(),
                "{}",
                gdi::win_error("Create fixture window")
            );
            ShowWindow(root, SW_SHOWNOACTIVATE);
            Self(root)
        }
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        unsafe {
            DestroyWindow(self.0); // Also destroys all descendants.
            UnregisterClassW(CLASS, GetModuleHandleW(null()));
        }
    }
}

fn child(parent: HWND, class: PCWSTR, r: Rect, style: u32) -> HWND {
    let hwnd = unsafe {
        CreateWindowExW(
            0,
            class,
            w!(""),
            WS_CHILD | WS_VISIBLE | style,
            r.x,
            r.y,
            r.w,
            r.h,
            parent,
            null_mut(),
            GetModuleHandleW(null()),
            null(),
        )
    };
    assert!(
        !hwnd.is_null(),
        "child at {r:?}: {}",
        gdi::win_error("CreateWindowExW")
    );
    hwnd
}

fn bounds(hwnd: HWND) -> Rect {
    let mut r = RECT::default();
    assert_ne!(unsafe { GetWindowRect(hwnd, &mut r) }, 0, "GetWindowRect");
    Rect::from_win(r)
}

fn center(r: Rect) -> POINT {
    POINT {
        x: r.x + r.w / 2,
        y: r.y + r.h / 2,
    }
}

fn populate(tree: HWND, list: HWND) {
    for i in 0..100 {
        let mut name: Vec<_> = format!("Fixture {i:03}\0").encode_utf16().collect();
        let node = TVINSERTSTRUCTW {
            hParent: TVI_ROOT,
            hInsertAfter: TVI_LAST,
            Anonymous: TVINSERTSTRUCTW_0 {
                item: TVITEMW {
                    mask: TVIF_TEXT,
                    pszText: name.as_mut_ptr(),
                    ..Default::default()
                },
            },
        };
        // Both messages copy the text synchronously into the target control.
        unsafe {
            assert_ne!(
                SendMessageW(tree, TVM_INSERTITEMW, 0, &node as *const _ as LPARAM),
                0,
                "tree row {i}"
            );
            assert_eq!(
                SendMessageW(list, LB_ADDSTRING, 0, name.as_ptr() as LPARAM),
                i,
                "list row {i}"
            );
        }
    }
}

#[test]
#[ignore = "requires an opted-in GitHub-hosted Windows desktop"]
fn native_panes_and_scroll_indicators() {
    for (name, expected) in [
        ("GITHUB_ACTIONS", "true"),
        ("RUNNER_OS", "Windows"),
        ("RUNNER_ENVIRONMENT", "github-hosted"),
        ("SILICON_HOSTED_UI", "1"),
    ] {
        assert_eq!(
            std::env::var(name).as_deref(),
            Ok(expected),
            "refusing UI test without {name}={expected}"
        );
    }

    let fixture = Fixture::new();
    let root = fixture.0;
    let bar = child(
        root,
        TOOLBARCLASSNAMEW,
        Rect::new(8, 8, 664, 44),
        (CCS_NOPARENTALIGN | CCS_NORESIZE) as u32,
    );
    let button = child(bar, w!("BUTTON"), Rect::new(8, 6, 100, 32), 0);
    let tree = child(root, WC_TREEVIEWW, Rect::new(8, 60, 176, 360), 0);
    let list = child(
        root,
        w!("LISTBOX"),
        Rect::new(192, 60, 200, 360),
        WS_VSCROLL | LBS_NOINTEGRALHEIGHT as u32,
    );
    populate(tree, list);
    let panel = child(root, CLASS, Rect::new(400, 60, 272, 360), 0);
    let edit = |y| {
        child(
            panel,
            w!("EDIT"),
            Rect::new(8, y, 256, 164),
            ES_MULTILINE as u32,
        )
    };
    let upper = edit(8);
    let lower = edit(188);

    unsafe {
        UpdateWindow(root);
        UpdateWindow(tree);
        UpdateWindow(list);
    }
    let screen = bounds(root);
    let display = monitor_at(center(screen));
    let outer = window_bounds(root, display).expect("fixture is not visible on the hosted desktop");
    let targets = Targets {
        screen,
        windows: vec![(root, outer)],
    };
    let frozen = Surface::new(screen.w, screen.h).expect("allocate fixture surface");
    unsafe {
        // The custom panel has no background brush. Initialize its gaps too.
        assert_ne!(
            PatBlt(frozen.dc, 0, 0, screen.w, screen.h, WHITENESS),
            0,
            "clear fixture surface"
        );
        let flags = PRF_NONCLIENT | PRF_CLIENT | PRF_ERASEBKGND | PRF_CHILDREN;
        SendMessageW(root, WM_PRINT, frozen.dc as WPARAM, flags as LPARAM);
        assert_ne!(GdiFlush(), 0, "flush fixture painting");
    }
    let mut view = View {
        screen,
        display,
        point: center(screen),
        dpi: dpi_at(center(screen)),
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
    eprintln!(
        "Native fixture screen={screen:?} display={display:?} outer={outer:?} dpi={}",
        view.dpi
    );
    // Do not poll asynchronous UIA results. The initial native answer must
    // stand on its own while an accessibility provider is still responding.
    let mut hover = Hover::default();
    let select =
        |hover: &mut Hover, view: View| hover.select(&targets, &frozen, view, false, false);
    for (case, hit, target, mode, scrollable) in [
        ("folder tree", tree, tree, "SCROLL", true),
        ("file list", list, list, "SCROLL", true),
        ("toolbar over button", button, bar, "TOOLBAR", false),
        ("upper editor", upper, upper, "EDITOR", false),
        ("lower editor", lower, lower, "EDITOR", false),
        ("custom split gutter", panel, panel, "PANEL", false),
    ] {
        view.point = center(bounds(hit));
        let expected = bounds(target);
        let actual = select(&mut hover, view);
        eprintln!(
            "{case}: {} at ({}, {}) expected={expected:?} selected={actual:?}",
            window_class(hit),
            view.point.x,
            view.point.y
        );
        assert_eq!(actual, (expected, mode), "{case}: initial selection");
        view.selected = actual.0;
        view.scrollable = hover.scroll_target(view.selected);
        if view.scrollable != scrollable {
            let mut info = SCROLLINFO {
                cbSize: size_of::<SCROLLINFO>() as u32,
                fMask: SIF_RANGE | SIF_PAGE,
                ..Default::default()
            };
            let style = unsafe { GetWindowLongW(target, GWL_STYLE) } as u32;
            let read = unsafe { GetScrollInfo(target, SB_VERT, &mut info) };
            panic!(
                "{case}: expected scrollable={scrollable}, style={style:#x} GetScrollInfo={read} range={}..={} page={}",
                info.nMin, info.nMax, info.nPage
            );
        }
        assert_eq!(
            view.scroll_button().is_some(),
            scrollable,
            "{case}: orange arrow"
        );
        if let Some(arrow) = view.scroll_button() {
            assert!(
                expected.covers(arrow),
                "{case}: arrow {arrow:?} outside target"
            );
            assert!(
                !hover.scroll_target(outer),
                "{case}: scroll leaked to the window"
            );
        }
    }

    view.point = center(bounds(upper));
    select(&mut hover, view);
    hover.cycle(false);
    assert_eq!(
        select(&mut hover, view),
        (bounds(panel), "PANEL"),
        "Tab to editor parent"
    );
    hover.cycle(true);
    assert_eq!(
        hover.select(&targets, &frozen, view, true, false),
        (bounds(upper), "EDITOR"),
        "Shift+Tab back to editor"
    );
    hover.cycle(false);
    assert_eq!(select(&mut hover, view).0, bounds(panel));
    view.point = center(bounds(lower));
    assert_eq!(
        select(&mut hover, view),
        (bounds(lower), "EDITOR"),
        "moving across split resets Tab"
    );
    assert_eq!(
        hover.select(&targets, &frozen, view, true, false),
        (outer, "WINDOW"),
        "Shift"
    );
    assert_eq!(
        hover.select(&targets, &frozen, view, false, true),
        (display, "DISPLAY"),
        "Ctrl"
    );

    let mut origin = POINT::default();
    assert_ne!(
        unsafe { ClientToScreen(root, &mut origin) },
        0,
        "client origin"
    );
    assert!(origin.y > outer.y, "fixture has no native caption");
    view.point.y = (outer.y + origin.y) / 2;
    assert_eq!(select(&mut hover, view), (outer, "WINDOW"), "title bar");
}
