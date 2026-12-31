//! Bounded, read-only UI Automation queries. Request geometry, role, visibility
//! and scroll support only. No element text, URLs or field values are requested.
use super::Rect;
use crate::snap::{self, Kind, Region};
use std::{
    sync::{
        mpsc::{self, Receiver, Sender, SyncSender, TrySendError},
        Arc, Mutex, Weak,
    },
    time::{Duration, Instant},
};
use windows::{
    core::Interface,
    Win32::{Foundation::HWND, System::Com::*, UI::Accessibility::*},
};

const BUDGET: Duration = Duration::from_millis(480);
const MAX_NODES: usize = 560;
const MAX_BRANCHES: usize = 40;
const MAX_DEPTH: u8 = 21;
const MAX_WRAPPERS: u8 = 5;
static WORKER: Mutex<Option<SyncSender<Job>>> = Mutex::new(None);

struct Job {
    root: usize,
    point: (i32, i32),
    outer: Rect,
    browser: bool,
    expires: Instant,
    owner: Weak<()>,
    reply: Sender<Vec<Region>>,
}

impl Job {
    // A replaced hover drops its Probe. The old COM operation may finish, but
    // it must not start a second call into an app the pointer has already left.
    fn live(&self) -> bool {
        self.owner.strong_count() != 0 && Instant::now() < self.expires
    }
}

pub(super) struct Probe {
    rx: Receiver<Vec<Region>>,
    expires: Instant,
    _owner: Arc<()>,
}

impl Probe {
    pub fn start(root: usize, outer: Rect, point: (i32, i32), browser: bool) -> Option<Self> {
        let (reply, rx) = mpsc::channel();
        let expires = Instant::now() + BUDGET;
        let probe = Self {
            rx,
            expires,
            _owner: Arc::new(()),
        };
        let mut job = Job {
            root,
            outer,
            point,
            browser,
            expires,
            owner: Arc::downgrade(&probe._owner),
            reply,
        };
        let mut slot = WORKER.try_lock().ok()?;
        if let Some(queue) = slot.as_ref() {
            match queue.try_send(job) {
                Ok(()) => return Some(probe),
                Err(TrySendError::Full(_)) => return None,
                Err(TrySendError::Disconnected(j)) => job = j,
            }
        }
        let (tx, requests) = mpsc::sync_channel(1);
        std::thread::Builder::new()
            .name("Silicon region discovery".into())
            .spawn(move || worker(requests))
            .ok()?;
        tx.try_send(job).ok()?;
        *slot = Some(tx);
        Some(probe)
    }

    pub fn poll(&self) -> (Option<Vec<Region>>, bool) {
        // Deliver geometry published within budget even if the timer fires
        // after the deadline while another provider call is still pending.
        let mut result = None;
        loop {
            match self.rx.try_recv() {
                Ok(regions) => result = Some(regions),
                Err(mpsc::TryRecvError::Empty) => return (result, Instant::now() >= self.expires),
                Err(mpsc::TryRecvError::Disconnected) => return (result, true),
            }
        }
    }
}

fn worker(requests: Receiver<Job>) {
    unsafe {
        if CoInitializeEx(None, COINIT_MULTITHREADED).is_err() {
            return;
        }
        // Retire the COM apartment after each burst of activity. Only one
        // bounded queue exists, even if a third-party provider is unresponsive.
        if let Ok(client) = Client::open() {
            while let Ok(job) = requests.recv_timeout(Duration::from_secs(3)) {
                if job.live() {
                    client.query(job);
                }
            }
        }
        CoUninitialize();
    }
}

struct Client {
    api: IUIAutomation,
    cache: IUIAutomationCacheRequest,
    any: IUIAutomationCondition,
    walker: IUIAutomationTreeWalker,
}

struct Branch {
    node: IUIAutomationElement,
    bounds: Rect,
    depth: u8,
    empty: u8,
    in_document: bool,
    collection: bool,
}

fn collection(role: UIA_CONTROLTYPE_ID) -> bool {
    [
        UIA_TreeControlTypeId,
        UIA_ListControlTypeId,
        UIA_TableControlTypeId,
        UIA_DataGridControlTypeId,
    ]
    .contains(&role)
}

fn classify(role: UIA_CONTROLTYPE_ID, bounds: Rect, scroll: bool, dpi: i32) -> Kind {
    if role == UIA_TitleBarControlTypeId {
        Kind::Title
    } else if role == UIA_DocumentControlTypeId {
        Kind::Document
    } else if role == UIA_EditControlTypeId {
        Kind::Editor
    } else if role == UIA_ImageControlTypeId {
        if bounds.w >= 64 * dpi / 96 && bounds.h >= 40 * dpi / 96 {
            Kind::Media
        } else {
            Kind::Item
        }
    } else if [
        UIA_ToolBarControlTypeId,
        UIA_MenuBarControlTypeId,
        UIA_AppBarControlTypeId,
        UIA_StatusBarControlTypeId,
        UIA_HeaderControlTypeId,
    ]
    .contains(&role)
    {
        Kind::Toolbar
    } else if collection(role) || scroll {
        Kind::Scroll
    } else if [
        UIA_TextControlTypeId,
        UIA_DataItemControlTypeId,
        UIA_ListItemControlTypeId,
        UIA_TreeItemControlTypeId,
        UIA_ThumbControlTypeId,
        UIA_ToolTipControlTypeId,
        UIA_SeparatorControlTypeId,
        UIA_ProgressBarControlTypeId,
    ]
    .contains(&role)
    {
        Kind::Item
    } else if [
        UIA_PaneControlTypeId,
        UIA_GroupControlTypeId,
        UIA_CustomControlTypeId,
        UIA_WindowControlTypeId,
        UIA_TabControlTypeId,
        UIA_MenuControlTypeId,
        UIA_CalendarControlTypeId,
    ]
    .contains(&role)
    {
        Kind::Panel
    } else {
        Kind::Control
    }
}

fn terminal(role: UIA_CONTROLTYPE_ID) -> bool {
    [
        UIA_TextControlTypeId,
        UIA_ImageControlTypeId,
        UIA_EditControlTypeId,
        UIA_ButtonControlTypeId,
        UIA_ThumbControlTypeId,
        UIA_ScrollBarControlTypeId,
        UIA_SeparatorControlTypeId,
        UIA_TitleBarControlTypeId,
        UIA_ProgressBarControlTypeId,
        UIA_HyperlinkControlTypeId,
    ]
    .contains(&role)
}

// Cache only one layer of ordinary children, then inspect both ends of large
// arrays and sample the interior. This preserves late siblings such as a
// bottom status pane without iterating an entire long document.
fn indices(count: i32) -> impl Iterator<Item = i32> {
    let take = count.clamp(0, 160);
    (0..take).map(move |i| {
        if count <= take || i < 24 {
            i
        } else if i < 48 {
            count - 1 - (i - 24)
        } else {
            24 + ((i - 48) as i64 * i64::from(count - 48) / i64::from(take - 48)) as i32
        }
    })
}

enum Bounds {
    Hidden,
    Wrapper,
    Visible(Rect),
}

fn bounds(raw: Option<Rect>, offscreen: bool, parent: Rect) -> Bounds {
    if offscreen {
        return Bounds::Hidden;
    }
    let Some(rect) = raw.filter(|r| r.w > 0 && r.h > 0) else {
        return Bounds::Wrapper;
    };
    snap::clip(rect, parent)
        .map(Bounds::Visible)
        .unwrap_or(Bounds::Hidden)
}

unsafe fn cached_bool(node: &IUIAutomationElement, property: UIA_PROPERTY_ID) -> bool {
    node.GetCachedPropertyValueEx(property, true)
        .ok()
        .is_some_and(|value| bool::try_from(&value).unwrap_or(false))
}

struct Walk<'a> {
    job: &'a Job,
    dpi: i32,
    pending: Vec<Branch>,
    hits: Vec<Region>,
    scanned: usize,
    published: usize,
}

impl Walk<'_> {
    fn active(&self) -> bool {
        self.scanned < MAX_NODES && self.hits.len() < 72 && self.job.live()
    }

    fn add(&mut self, rect: Rect, kind: Kind) {
        let region = Region::new(rect, kind);
        if !self.hits.contains(&region) {
            self.hits.push(region);
        }
    }

    fn publish(&mut self) {
        if self.hits.len() != self.published && self.job.live() {
            self.published = self.hits.len();
            let _ = self.job.reply.send(self.hits.clone());
        }
    }

    unsafe fn inspect(&mut self, parent: &Branch, node: IUIAutomationElement) {
        self.scanned += 1;
        let offscreen = node.CachedIsOffscreen().ok().is_some_and(|f| f.as_bool());
        let rect = node.CachedBoundingRectangle().ok().and_then(|r| {
            Some(Rect {
                x: r.left,
                y: r.top,
                w: r.right.checked_sub(r.left)?,
                h: r.bottom.checked_sub(r.top)?,
            })
        });
        let role = node.CachedControlType().unwrap_or(UIA_CustomControlTypeId);
        let (rect, empty) = match bounds(rect, offscreen, parent.bounds) {
            Bounds::Hidden => return,
            Bounds::Wrapper => {
                // Chromium and XAML put real panes inside structural nodes
                // whose provider reports no rectangle. Inherit the clip only.
                if parent.empty >= MAX_WRAPPERS || terminal(role) {
                    return;
                }
                (parent.bounds, parent.empty + 1)
            }
            Bounds::Visible(rect) => {
                let hit = snap::contains(rect, self.job.point);
                let frame = self.job.browser
                    && !parent.in_document
                    && [
                        UIA_DocumentControlTypeId,
                        UIA_ToolBarControlTypeId,
                        UIA_MenuBarControlTypeId,
                    ]
                    .contains(&role);
                if !hit && !frame {
                    return;
                }
                let vertical = cached_bool(&node, UIA_ScrollVerticallyScrollablePropertyId);
                let scroll = vertical || cached_bool(&node, UIA_IsScrollPatternAvailablePropertyId);
                let mut kind = classify(role, rect, scroll, self.dpi);
                if self.job.browser && parent.in_document && kind == Kind::Toolbar {
                    // A website's own navigation must never trim the viewport.
                    kind = Kind::Panel;
                }
                self.add(rect, kind);
                // Scroll-pattern support alone also includes horizontal-only
                // controls and short lists. Only an affirmative vertical
                // property enables the one-click scrolling action.
                if vertical {
                    self.add(rect, Kind::Scrollable);
                }
                if !hit || terminal(role) {
                    return;
                }
                (rect, 0)
            }
        };
        if parent.depth + 1 < MAX_DEPTH && self.pending.len() < 64 {
            self.pending.push(Branch {
                node,
                bounds: rect,
                empty,
                depth: parent.depth + 1,
                in_document: parent.in_document || role == UIA_DocumentControlTypeId,
                collection: collection(role),
            });
        }
    }
}

impl Client {
    unsafe fn open() -> windows::core::Result<Self> {
        let api: IUIAutomation = CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER)?;
        if let Ok(timed) = api.cast::<IUIAutomation2>() {
            let _ = timed.SetConnectionTimeout(150);
            let _ = timed.SetTransactionTimeout(175);
        }
        let cache = api.CreateCacheRequest()?;
        cache.SetTreeScope(TreeScope_Element)?;
        for property in [
            UIA_BoundingRectanglePropertyId,
            UIA_ControlTypePropertyId,
            UIA_IsOffscreenPropertyId,
            UIA_IsScrollPatternAvailablePropertyId,
            UIA_ScrollVerticallyScrollablePropertyId,
        ] {
            cache.AddProperty(property)?;
        }
        let any = api.CreateTrueCondition()?;
        let walker = api.RawViewWalker()?;
        Ok(Self {
            api,
            cache,
            any,
            walker,
        })
    }

    // A virtualized list may contain millions of descendants or providers
    // that materialize every row on FindAll. Keep the list selectable first,
    // then bound the row lookup independently from the rest of the walk.
    unsafe fn rows(&self, parent: &Branch, walk: &mut Walk<'_>) {
        let deadline = Instant::now() + Duration::from_millis(42);
        for forward in [true, false] {
            let mut current = None;
            for _ in 0..12 {
                if !walk.active() || Instant::now() >= deadline {
                    return;
                }
                let next = match (&current, forward) {
                    (None, true) => self
                        .walker
                        .GetFirstChildElementBuildCache(&parent.node, &self.cache),
                    (None, false) => self
                        .walker
                        .GetLastChildElementBuildCache(&parent.node, &self.cache),
                    (Some(prev), true) => self
                        .walker
                        .GetNextSiblingElementBuildCache(prev, &self.cache),
                    (Some(prev), false) => self
                        .walker
                        .GetPreviousSiblingElementBuildCache(prev, &self.cache),
                };
                let Ok(child) = next else { return };
                if !walk.active() {
                    return;
                }
                current = Some(child.clone());
                let before = walk.hits.len();
                walk.inspect(parent, child);
                if walk.hits.len() > before {
                    walk.publish();
                    return;
                }
            }
        }
    }

    unsafe fn query(&self, job: Job) {
        // Starting from the target HWND excludes our own frozen overlay.
        // Never do an unrestricted descendant search for the first document.
        // A webview in a different split pane may precede the pointed page.
        let hwnd = HWND(job.root as *mut _);
        let Ok(root) = self.api.ElementFromHandleBuildCache(hwnd, &self.cache) else {
            return;
        };
        if !job.live() {
            return;
        }
        let dpi = windows_sys::Win32::UI::HiDpi::GetDpiForWindow(job.root as *mut _).clamp(96, 384)
            as i32;
        let role = root.CachedControlType().unwrap_or(UIA_WindowControlTypeId);
        let mut walk = Walk {
            job: &job,
            dpi,
            pending: vec![],
            hits: vec![],
            scanned: 0,
            published: 0,
        };
        let root_rect = root
            .CachedBoundingRectangle()
            .ok()
            .and_then(|r| {
                snap::clip(
                    Rect {
                        x: r.left,
                        y: r.top,
                        w: r.right.checked_sub(r.left)?,
                        h: r.bottom.checked_sub(r.top)?,
                    },
                    job.outer,
                )
            })
            .unwrap_or(job.outer);
        let vertical = cached_bool(&root, UIA_ScrollVerticallyScrollablePropertyId);
        if vertical || collection(role) || role == UIA_DocumentControlTypeId {
            walk.add(root_rect, classify(role, root_rect, vertical, dpi));
            if vertical {
                walk.add(root_rect, Kind::Scrollable)
            }
            walk.publish();
        }
        walk.pending.push(Branch {
            node: root,
            bounds: job.outer,
            depth: 0,
            empty: 0,
            in_document: role == UIA_DocumentControlTypeId,
            collection: collection(role),
        });
        for _ in 0..MAX_BRANCHES {
            if !walk.active() {
                break;
            }
            // Visit visible matching branches before empty wrappers. Batch
            // geometry by one level so that slow providers cannot hold back
            // an already discovered pane, title bar, toolbar or document.
            let Some((index, _)) = walk.pending.iter().enumerate().min_by_key(|(_, b)| {
                (
                    b.empty > 0,
                    b.depth,
                    i64::from(b.bounds.w) * i64::from(b.bounds.h),
                )
            }) else {
                break;
            };
            let parent = walk.pending.swap_remove(index);
            if parent.collection {
                self.rows(&parent, &mut walk);
                continue;
            }
            let Ok(children) =
                parent
                    .node
                    .FindAllBuildCache(TreeScope_Children, &self.any, &self.cache)
            else {
                continue;
            };
            if !walk.active() {
                break;
            }
            for index in indices(children.Length().unwrap_or(0)) {
                if !walk.active() {
                    break;
                }
                if let Ok(child) = children.GetElement(index) {
                    walk.inspect(&parent, child);
                }
            }
            walk.publish();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn rect(w: i32, h: i32) -> Rect {
        Rect {
            x: -900,
            y: 20,
            w,
            h,
        }
    }

    #[test]
    fn empty_group_is_transparent_but_offscreen_or_disjoint_content_is_not() {
        let parent = rect(540, 380);
        assert!(matches!(bounds(None, false, parent), Bounds::Wrapper));
        assert!(matches!(
            bounds(Some(rect(0, 0)), false, parent),
            Bounds::Wrapper
        ));
        assert!(matches!(bounds(None, true, parent), Bounds::Hidden));
        assert!(matches!(
            bounds(Some(Rect { x: 10, ..parent }), false, parent),
            Bounds::Hidden
        ));
        assert!(matches!(bounds(Some(rect(900,400)),false,parent),Bounds::Visible(r) if r==parent));
    }
    #[test]
    fn roles_distinguish_content_containers_controls_and_icons() {
        let pane = rect(320, 160);
        for (role, expected) in [
            (UIA_TitleBarControlTypeId, Kind::Title),
            (UIA_ToolBarControlTypeId, Kind::Toolbar),
            (UIA_ListControlTypeId, Kind::Scroll),
            (UIA_DataGridControlTypeId, Kind::Scroll),
            (UIA_ListItemControlTypeId, Kind::Item),
            (UIA_TextControlTypeId, Kind::Item),
            (UIA_ButtonControlTypeId, Kind::Control),
            (UIA_HyperlinkControlTypeId, Kind::Control),
            (UIA_DocumentControlTypeId, Kind::Document),
            (UIA_ImageControlTypeId, Kind::Media),
            (UIA_EditControlTypeId, Kind::Editor),
            (UIA_CustomControlTypeId, Kind::Panel),
        ] {
            assert_eq!(classify(role, pane, false, 144), expected);
        }
        assert_eq!(
            classify(UIA_ImageControlTypeId, rect(72, 72), false, 192),
            Kind::Item
        );
        assert_eq!(
            classify(UIA_GroupControlTypeId, pane, true, 96),
            Kind::Scroll
        );
        assert_eq!(
            classify(UIA_DocumentControlTypeId, pane, true, 96),
            Kind::Document
        );
    }
    #[test]
    fn long_sibling_arrays_are_bounded_and_include_last_panes() {
        for count in [0, 1, 159, 160, 161, 3000, i32::MAX] {
            let mut ids: Vec<_> = indices(count).collect();
            assert!(ids.len() <= 160 && ids.iter().all(|&i| i >= 0 && i < count));
            ids.sort_unstable();
            ids.dedup();
            assert_eq!(ids.len(), count.min(160) as usize);
            if count > 0 {
                assert_eq!(ids.last(), Some(&(count - 1)));
            }
        }
    }
}
