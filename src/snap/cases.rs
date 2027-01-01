//! Generated application layouts. These checks exercise the same target order
//! as the Windows overlay and do not depend on which apps the user has open.
use super::*;

fn r(x: i32, y: i32, w: i32, h: i32) -> Rect {
    Rect { x, y, w, h }
}
fn hit(kind: Kind, rect: Rect) -> Region {
    Region::new(rect, kind)
}
fn app(point: (i32, i32)) -> Context {
    Context {
        window: r(0, 0, 1400, 900),
        client: r(4, 32, 1392, 864),
        display: r(0, 0, 1920, 1080),
        point,
        browser: false,
        scrollbar: 17,
        dpi: 96,
        divider: None,
    }
}

#[test]
fn caption_and_custom_title_prefer_window_even_over_controls() {
    let mut c = app((1010, 20));
    assert_eq!(choices(&c, &[])[0], hit(Kind::Window, c.window));
    c.client = c.window;
    let top = [
        hit(Kind::Title, r(0, 0, 1400, 38)),
        hit(Kind::Control, r(980, 3, 83, 32)),
        hit(Kind::Toolbar, r(0, 0, 1400, 60)),
    ];
    let list = choices(&c, &top);
    assert_eq!(list[0], hit(Kind::Window, c.window));
    assert!(list.contains(&top[2]));
    c.point = (1010, 49);
    assert_eq!(choices(&c, &top)[0], top[2]);
}

#[test]
fn explorer_picks_the_hovered_pane_instead_of_a_folder_label() {
    let nav = hit(Kind::Scroll, r(4, 108, 255, 770));
    let files = hit(Kind::Scroll, r(259, 108, 723, 770));
    let preview = hit(Kind::Panel, r(982, 108, 414, 770));
    let row = hit(Kind::Item, r(269, 350, 691, 24));
    let icon = hit(Kind::Media, r(272, 352, 20, 20));
    let toolbar = hit(Kind::Toolbar, r(4, 32, 1392, 76));
    let targets = [
        nav,
        files,
        preview,
        row,
        icon,
        toolbar,
        hit(Kind::Control, r(89, 42, 28, 25)),
    ];
    for (p, expected) in [
        ((70, 366), nav),
        ((276, 361), files),
        ((1350, 500), preview),
        ((100, 54), toolbar),
    ] {
        let list = choices(&app(p), &targets);
        assert_eq!(list[0], expected);
        assert!(list.iter().all(|s| contains(s.rect, p)));
    }
    let list = choices(&app((276, 361)), &targets);
    assert!(list.contains(&row) && list.contains(&icon));
    assert!(!list.contains(&preview));
}

#[test]
fn collection_metadata_edit_yields_to_the_file_list_and_stays_on_tab() {
    let c = app((602, 422));
    let files = r(290, 206, 624, 432);
    let list = hit(Kind::Scroll, files);
    let row = hit(Kind::Item, r(304, 405, 598, 24));
    let column = hit(Kind::Editor, r(562, 408, 144, 19));
    let candidates = [
        hit(Kind::Panel, files),
        list,
        hit(Kind::Scrollable, files),
        row,
        column,
    ];
    let choices_at_row = choices(&c, &candidates);
    assert_eq!(choices_at_row[0], list);
    assert!(choices_at_row.contains(&column));
    assert!(scroll_target(choices_at_row[0].rect, &candidates, 17));
    assert_eq!(choices(&c, &[list, column])[0], column);
    assert_eq!(choices(&c, &[row, column])[0], column);
    let editor = hit(Kind::Editor, r(310, 215, 575, 381));
    assert_eq!(choices(&c, &[list, row, editor])[0], editor);
}

#[test]
fn chromium_desktop_windows_choose_ide_editor_terminal_and_chat_panes() {
    assert!(browser_executable(r"C:\Browser\CHROME.EXE"));
    for process in [
        "Code.exe",
        "Slack.exe",
        "Discord.exe",
        "Teams.exe",
        "msedgewebview2.exe",
    ] {
        assert!(!browser_executable(process));
    }
    let mut c = app((350, 432));
    let files = hit(Kind::Scroll, r(4, 74, 226, 790));
    let left = hit(Kind::Editor, r(230, 74, 569, 570));
    let right = hit(Kind::Editor, r(799, 74, 597, 570));
    let terminal = hit(Kind::Panel, r(230, 644, 1166, 220));
    let root = hit(Kind::Renderer, r(4, 72, 1392, 824));
    let targets = [
        root,
        files,
        left,
        right,
        terminal,
        hit(Kind::Item, r(242, 424, 556, 23)),
    ];
    for (p, want) in [
        ((288, 430), left),
        ((900, 90), right),
        ((101, 100), files),
        ((530, 733), terminal),
    ] {
        c.point = p;
        let list = choices(&c, &targets);
        assert_eq!(list[0], want);
        assert!(!list.iter().any(|h| h.kind == Kind::Page));
    }
    let chat = hit(Kind::Scroll, r(295, 100, 1101, 650));
    c.point = (601, 306);
    let list = choices(&c, &[root, chat, hit(Kind::Item, r(580, 296, 300, 34))]);
    assert_eq!(list[0], chat);
}

#[test]
fn browser_split_documents_follow_pointer_and_leave_sidebar_out() {
    let mut c = app((320, 602));
    c.browser = true;
    let nav = hit(Kind::Panel, r(4, 125, 185, 771));
    let a = hit(Kind::Document, r(189, 125, 735, 771));
    let b = hit(Kind::Document, r(924, 125, 472, 771));
    let hits = [a, b, nav, hit(Kind::Toolbar, r(4, 42, 1392, 83))];
    assert_eq!(choices(&c, &hits)[0], hit(Kind::Page, a.rect));
    c.point = (1001, 602);
    assert_eq!(choices(&c, &hits)[0], hit(Kind::Page, b.rect));
    c.point = (127, 311);
    assert_eq!(choices(&c, &hits)[0], nav);
    c.point = (307, 75);
    assert_eq!(choices(&c, &hits)[0].kind, Kind::Toolbar);
}

#[test]
fn office_grid_and_document_are_independent_of_ribbons_and_status_bars() {
    let ribbon = hit(Kind::Toolbar, r(4, 32, 1392, 110));
    let sheet = hit(Kind::Scroll, r(4, 142, 1392, 698));
    let row = hit(Kind::Item, r(202, 222, 150, 24));
    let tabs = hit(Kind::Toolbar, r(4, 840, 1392, 56));
    let targets = [ribbon, sheet, row, tabs];
    assert_eq!(choices(&app((225, 235)), &targets)[0], sheet);
    assert_eq!(choices(&app((405, 75)), &targets)[0], ribbon);
    assert_eq!(choices(&app((675, 867)), &targets)[0], tabs);
    let document = hit(Kind::Document, r(290, 144, 832, 694));
    let media = hit(Kind::Media, r(363, 400, 560, 256));
    assert_eq!(choices(&app((401, 357)), &[document, media])[0], document);
    assert_eq!(choices(&app((401, 451)), &[document, media])[0], media);
}

#[test]
fn scrollbar_requires_positive_evidence_for_the_selected_pane() {
    let content = r(203, 140, 690, 640);
    let scroll = hit(Kind::Scroll, content);
    let marker = hit(Kind::Scrollable, content);
    assert!(!scroll_target(content, &[scroll], 17));
    assert!(scroll_target(r(203, 140, 707, 640), &[marker], 17));
    assert!(!scroll_target(r(203, 140, 901, 640), &[marker], 17));
    assert!(!scroll_target(r(904, 140, 690, 640), &[marker], 17));
    let list = choices(&app((405, 210)), &[marker, scroll]);
    assert_eq!(list[0], scroll);
    assert!(!list.iter().any(|h| h.kind == Kind::Scrollable));
}

#[test]
fn visual_fallback_never_displaces_a_precise_editor_and_tab_is_reversible() {
    let c = app((560, 285));
    let visual = hit(Kind::Visual, r(200, 99, 1196, 797));
    let editor = hit(Kind::Editor, r(210, 120, 1150, 670));
    assert_eq!(choices(&c, &[visual])[0], visual);
    let list = choices(&c, &[visual, editor, editor]);
    assert_eq!(list[0], editor);
    assert_eq!(list.iter().filter(|r| r.rect == editor.rect).count(), 1);
    for s in &list {
        let next = cycle(&list, s.rect, false).unwrap();
        assert_eq!(cycle(&list, next.rect, true), Some(*s));
    }
    assert!(near((-1520, 11), (-1512, 12), 192));
    assert!(!near((-1520, 11), (-1460, 12), 192));
}

#[test]
fn child_window_roles_do_not_depend_on_browser_class_names() {
    assert_eq!(native_kind("Scintilla", true), Kind::Editor);
    assert_eq!(native_kind("RichEdit50W", true), Kind::Editor);
    assert_eq!(native_kind("SysTreeView32", false), Kind::Scroll);
    assert_eq!(native_kind("SysListView32", false), Kind::Scroll);
    assert_eq!(native_kind("ToolbarWindow32", false), Kind::Toolbar);
    assert_eq!(native_kind("Static", false), Kind::Item);
    assert_eq!(native_kind("CustomControl", false), Kind::Panel);
    assert_eq!(native_kind("Anything", true), Kind::Scroll);
}
