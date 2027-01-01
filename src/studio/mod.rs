use crate::{
    capture::{self, Rect},
    output, prefs,
    profile::{self, Profile},
};
use eframe::egui::{self, Color32, RichText, Vec2, ViewportCommand as V};
use image::RgbaImage;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{
    fs,
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::Command,
    ptr::null_mut,
    time::Duration,
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, HANDLE, HWND, WAIT_OBJECT_0},
    System::Threading::*,
    UI::WindowsAndMessaging::*,
};
mod recognition;
use recognition::{barcode, ocr, ocr_boxes};
mod controls;
mod editor;
mod import;
mod media;
mod settings;
mod welcome;
mod workspace;
const ORANGE: Color32 = Color32::from_rgb(255, 100, 13);
const INK: Color32 = Color32::from_rgb(24, 27, 32);
const PAPER: Color32 = Color32::from_rgb(242, 244, 247);
const MUTED: Color32 = Color32::from_rgb(84, 95, 114);
fn data_dir() -> PathBuf {
    profile::data_dir().expect("Silicon profile unavailable")
}
fn folder() -> PathBuf {
    Profile::load(&data_dir())
        .map(|p| p.folder)
        .unwrap_or_else(|_| data_dir().join("Captures"))
}
fn xml() -> String {
    fs::read_to_string(data_dir().join("Settings.xml")).unwrap_or_default()
}
fn wide(v: &str) -> Vec<u16> {
    v.encode_utf16().chain(Some(0)).collect()
}
fn event_name(id: &str) -> Vec<u16> {
    wide(&format!(r"Local\Silicon.Studio.1.{id}"))
}
struct Event(HANDLE);
impl Event {
    fn new(id: &str, flag: bool) -> Self {
        Self(unsafe {
            CreateEventW(
                std::ptr::null(),
                flag as i32,
                flag as i32,
                event_name(id).as_ptr(),
            )
        })
    }
    fn fired(&self) -> bool {
        unsafe { !self.0.is_null() && WaitForSingleObject(self.0, 0) == WAIT_OBJECT_0 }
    }
}
impl Drop for Event {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                CloseHandle(self.0);
            }
        }
    }
}
fn signal(id: &str) -> bool {
    let h = Event(unsafe {
        OpenEventW(
            EVENT_MODIFY_STATE,
            0,
            event_name(&format!("Main{id}")).as_ptr(),
        )
    });
    unsafe { !h.0.is_null() && SetEvent(h.0) != 0 }
}
fn send_to_host(id: u32) {
    unsafe {
        let host = FindWindowW(wide("Silicon.Capture.Host.v1").as_ptr(), std::ptr::null());
        if !host.is_null() {
            PostMessageW(host, WM_APP + id, 0, 0);
        }
    }
}
fn launch(action: &str, path: Option<&Path>) -> Result<(), String> {
    if path.is_none() && matches!(action, "workspace" | "settings") && signal(action) {
        return Ok(());
    }
    let mut cmd = Command::new(std::env::current_exe().map_err(err)?);
    cmd.arg(format!("--{action}"));
    if let Some(path) = path {
        cmd.arg(path);
    }
    cmd.spawn().map_err(err)?;
    Ok(())
}
fn command(action: &str) -> Result<(), String> {
    Command::new(
        std::env::current_exe()
            .map_err(err)?
            .with_file_name("Silicon.exe"),
    )
    .arg(format!("--{action}"))
    .spawn()
    .map_err(err)?;
    Ok(())
}
fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}
fn copy_image(image: &RgbaImage) -> Result<(), String> {
    arboard::Clipboard::new()
        .map_err(err)?
        .set_image(arboard::ImageData {
            width: image.width() as usize,
            height: image.height() as usize,
            bytes: std::borrow::Cow::Borrowed(image.as_raw()),
        })
        .map_err(err)
}
fn copy_text(s: &str) -> Result<(), String> {
    arboard::Clipboard::new()
        .map_err(err)?
        .set_text(s)
        .map_err(err)
}
fn save_image(image: &RgbaImage) -> Result<PathBuf, String> {
    let p = Profile::load(&data_dir())?;
    let file = output::save(
        &p.folder,
        &output::LocalTime::now().file_name(&p.pattern)?,
        "png",
        &crate::guide::raster_for_studio(image)?,
    )?;
    output::mark_owned(&data_dir(), &file)?;
    signal("saved");
    Ok(file)
}
fn image_file(p: &Path) -> bool {
    matches!(
        ext(p).as_str(),
        "png" | "jpg" | "jpeg" | "bmp" | "gif" | "tiff" | "tif" | "webp"
    )
}
fn video_file(p: &Path) -> bool {
    matches!(
        ext(p).as_str(),
        "mp4" | "avi" | "mkv" | "mov" | "webm" | "m4v" | "wmv"
    )
}
fn ext(p: &Path) -> String {
    p.extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase()
}
fn last_image() -> Result<PathBuf, String> {
    fs::read_dir(folder())
        .map_err(err)?
        .flatten()
        .filter(|f| image_file(&f.path()))
        .max_by_key(|f| f.metadata().and_then(|m| m.modified()).ok())
        .map(|f| f.path())
        .ok_or_else(|| "Capture an image first.".into())
}
fn back_to_rgba(mut f: capture::Frame) -> Result<RgbaImage, String> {
    for px in f.bgra.chunks_exact_mut(4) {
        px.swap(0, 2);
        px[3] = 255
    }
    RgbaImage::from_raw(f.rect.w as u32, f.rect.h as u32, f.bgra)
        .ok_or_else(|| "Could not read selection.".into())
}
fn texture(ctx: &egui::Context, name: &str, im: &RgbaImage) -> egui::TextureHandle {
    ctx.load_texture(
        name,
        egui::ColorImage::from_rgba_unmultiplied([im.width() as _, im.height() as _], im.as_raw()),
        egui::TextureOptions::LINEAR,
    )
}
fn skin(ctx: &egui::Context) {
    use windows_sys::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};
    let mut contrast = HIGHCONTRASTW {
        cbSize: std::mem::size_of::<HIGHCONTRASTW>() as u32,
        ..Default::default()
    };
    let mut motion = 1i32;
    unsafe {
        SystemParametersInfoW(
            SPI_GETHIGHCONTRAST,
            contrast.cbSize,
            (&mut contrast as *mut HIGHCONTRASTW).cast(),
            0,
        );
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            (&mut motion as *mut i32).cast(),
            0,
        );
    }
    let strong_edges = contrast.dwFlags & HCF_HIGHCONTRASTON != 0;
    apply_skin(ctx, strong_edges, motion != 0);
}
fn apply_skin(ctx: &egui::Context, strong_edges: bool, motion: bool) {
    // Apply both styles so late system-theme events cannot reset the toolbar.
    ctx.set_theme(egui::Theme::Light);
    ctx.all_styles_mut(|s| {
        s.visuals = egui::Visuals::light();
        s.visuals.window_fill = Color32::WHITE;
        s.visuals.panel_fill = Color32::WHITE;
        s.visuals.extreme_bg_color = Color32::WHITE;
        s.visuals.widgets.noninteractive.fg_stroke.color = INK;
        s.visuals.widgets.inactive.fg_stroke.color = INK;
        s.visuals.widgets.inactive.weak_bg_fill = PAPER;
        let border = egui::Stroke::new(1., if strong_edges { INK } else { controls::LINE });
        s.visuals.widgets.noninteractive.bg_stroke = border;
        s.visuals.widgets.inactive.bg_stroke = border;
        s.visuals.widgets.hovered.bg_stroke =
            egui::Stroke::new(1., if strong_edges { INK } else { MUTED });
        s.visuals.widgets.active.bg_stroke = egui::Stroke::new(1.5, INK);
        s.visuals.widgets.hovered.fg_stroke.color = INK;
        s.visuals.widgets.active.fg_stroke.color = INK;
        s.visuals.widgets.open.fg_stroke.color = INK;
        s.visuals.window_stroke = border;
        s.visuals.window_corner_radius = 8.into();
        s.visuals.menu_corner_radius = 7.into();
        let widgets = &mut s.visuals.widgets;
        for w in [
            &mut widgets.active,
            &mut widgets.inactive,
            &mut widgets.hovered,
            &mut widgets.open,
        ] {
            w.corner_radius = 5.into();
            w.expansion = 0.;
        }
        s.visuals.widgets.hovered.weak_bg_fill = Color32::from_rgb(255, 235, 218);
        s.visuals.widgets.active.weak_bg_fill = Color32::from_rgb(255, 214, 188);
        s.visuals.selection.bg_fill = Color32::from_rgb(255, 196, 150);
        s.visuals.selection.stroke = egui::Stroke::new(1., INK);
        s.spacing.interact_size.y = 28.;
        s.spacing.button_padding = Vec2::new(9., 5.);
        s.spacing.item_spacing = Vec2::new(7., 6.);
        s.animation_time = if !motion || strong_edges { 0. } else { 0.095 };
        s.text_styles
            .insert(egui::TextStyle::Heading, semibold(22.));
        s.text_styles
            .insert(egui::TextStyle::Body, egui::FontId::proportional(14.));
        s.text_styles
            .insert(egui::TextStyle::Button, egui::FontId::proportional(14.));
    });
    // Use the installed UI font for the Windows glyph set and a CJK fallback
    // when present. Font files remain on the PC.
    let mut f = egui::FontDefinitions::default();
    for (name, file) in [
        ("Segoe", r"C:\Windows\Fonts\segoeui.ttf"),
        ("Symbols", r"C:\Windows\Fonts\seguisym.ttf"),
        ("CJK", r"C:\Windows\Fonts\msyh.ttc"),
    ] {
        if let Ok(bytes) = fs::read(file) {
            f.font_data
                .insert(name.into(), egui::FontData::from_owned(bytes).into());
            let family = f.families.get_mut(&egui::FontFamily::Proportional).unwrap();
            if name == "Segoe" {
                family.insert(0, name.into())
            } else {
                family.push(name.into())
            }
        }
    }
    // Keep the complete fallback chain for missing weights, localized names and symbols.
    for (name, path) in [
        ("Silicon Semibold", r"C:\Windows\Fonts\seguisb.ttf"),
        ("Silicon Wordmark", r"C:\Windows\Fonts\segoeuiz.ttf"),
    ] {
        let mut faces = f.families[&egui::FontFamily::Proportional].clone();
        if let Ok(bytes) = fs::read(path) {
            f.font_data
                .insert(name.into(), egui::FontData::from_owned(bytes).into());
            faces.insert(0, name.into());
        }
        f.families
            .insert(egui::FontFamily::Name(name.into()), faces);
    }
    ctx.set_fonts(f)
}
fn semibold(size: f32) -> egui::FontId {
    egui::FontId::new(size, egui::FontFamily::Name("Silicon Semibold".into()))
}

#[cfg(test)]
#[test]
fn compact_toolbar_supports_scaled_text_contrast_and_keyboard_focus() {
    use controls::{toolbar, Icon};
    for (scale, contrast, motion) in [(1., false, true), (1.5, true, true), (1.5, false, false)] {
        let ctx = egui::Context::default();
        apply_skin(&ctx, contrast, motion);
        let mut input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                Vec2::new(640., 100.),
            )),
            ..Default::default()
        };
        input
            .viewports
            .get_mut(&egui::ViewportId::ROOT)
            .unwrap()
            .native_pixels_per_point = Some(scale);
        let mut tabbed = false;
        for step in 0..3 {
            if step == 1 {
                input.events.push(egui::Event::Key {
                    key: egui::Key::Tab,
                    physical_key: Some(egui::Key::Tab),
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                });
            }
            let _ = ctx.run(input.clone(), |ctx| {
                assert_eq!(ctx.pixels_per_point(), scale);
                assert_eq!(ctx.style().animation_time == 0., contrast || !motion);
                if contrast {
                    assert_eq!(ctx.style().visuals.widgets.inactive.bg_stroke.color, INK);
                }
                egui::CentralPanel::default().show(ctx, |ui| {
                    let right = ui.max_rect().right();
                    ui.horizontal(|ui| {
                        brand(ui);
                        let capture = toolbar(ui, Icon::Capture, "Capture", Some("Ctrl+Alt+S"));
                        ui.add_space(36.);
                        let record = toolbar(ui, Icon::Record, "Record", None);
                        let settings = toolbar(ui, Icon::Settings, "Settings", None);
                        assert!(
                            settings.rect.right() <= right
                                && record.rect.left() > capture.rect.right()
                        );
                        tabbed |= capture.has_focus() || record.has_focus() || settings.has_focus();
                    });
                });
            });
            input.events.clear();
        }
        assert!(tabbed);
    }
}
fn orange(text: &str) -> egui::Button<'_> {
    egui::Button::new(RichText::new(text).font(semibold(14.)).color(INK))
        .fill(ORANGE)
        .min_size(Vec2::new(0., 32.))
        .corner_radius(5)
}
fn brand(ui: &mut egui::Ui) {
    let (r, _) = ui.allocate_exact_size(Vec2::new(146., 36.), egui::Sense::hover());
    let p = ui.painter();
    // The same crop corners and diagonal cut as Silicon.ico.
    let a = r.left_center();
    for sign in [-1., 1.] {
        let c = a + Vec2::new(15. + sign * 12., sign * 12.);
        let stroke = egui::Stroke::new(4., Color32::WHITE);
        p.line_segment(
            [c - Vec2::new(sign * 10., 0.), c + Vec2::new(sign * 2., 0.)],
            stroke,
        );
        p.line_segment([c, c - Vec2::new(0., sign * 10.)], stroke);
    }
    p.add(egui::Shape::convex_polygon(
        [(17., -14.), (25., -14.), (12., 14.), (4., 14.)]
            .into_iter()
            .map(|(x, y)| a + Vec2::new(x, y))
            .collect(),
        ORANGE,
        egui::Stroke::NONE,
    ));
    p.text(
        a + Vec2::new(40., -1.),
        egui::Align2::LEFT_CENTER,
        "SILICON",
        egui::FontId::new(24., egui::FontFamily::Name("Silicon Wordmark".into())),
        Color32::WHITE,
    );
}
fn android() -> Result<(), String> {
    use std::process::Stdio;
    let mut child = Command::new("adb.exe")
        .args(["exec-out", "screencap", "-p"])
        .creation_flags(0x08000000)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|_| {
            "Install Android platform tools and connect an authorized device.".to_string()
        })?;
    let stdout = child.stdout.take().unwrap();
    let reader = std::thread::spawn(move || {
        use std::io::Read;
        let mut bytes = Vec::new();
        stdout.take(96 << 20).read_to_end(&mut bytes).map(|_| bytes)
    });
    for _ in 0..300 {
        if let Some(status) = child.try_wait().map_err(err)? {
            if !status.success() {
                return Err("ADB failed. Connect one authorized device.".into());
            }
            let bytes = reader
                .join()
                .map_err(|_| "Could not read Android image.")?
                .map_err(err)?;
            let im = image::load_from_memory_with_format(&bytes, image::ImageFormat::Png)
                .map_err(err)?
                .to_rgba8();
            save_image(&im)?;
            if Profile::load(&data_dir())?.clipboard {
                copy_image(&im)?
            }
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let _ = child.kill();
    let _ = child.wait();
    Err("The Android device did not respond.".into())
}
enum Mode {
    Workspace(workspace::Library),
    Editor(editor::Editor),
    Media(media::Media),
    Settings(settings::Settings),
    Pin(RgbaImage, Option<egui::TextureHandle>),
    Text(String, String),
}
struct Studio {
    mode: Mode,
    welcome: Option<welcome::Picker>,
    flag: Option<Event>,
    action: Option<Event>,
    hide: Option<Event>,
    saved: Option<Event>,
    stop: Option<Event>,
    quit: Option<Event>,
    closing: bool,
    hwnd: HWND,
}
impl eframe::App for Studio {
    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        if self.hwnd.is_null() {
            if let Ok(wh) = frame.window_handle() {
                if let RawWindowHandle::Win32(h) = wh.as_raw() {
                    self.hwnd = h.hwnd.get() as HWND;
                    if self.stop.is_some() {
                        unsafe {
                            SetWindowDisplayAffinity(self.hwnd, WDA_EXCLUDEFROMCAPTURE);
                        }
                    }
                }
            }
        }
        let check = |e: &Option<Event>| e.as_ref().is_some_and(Event::fired);
        if check(&self.action) {
            ctx.send_viewport_cmd(V::Minimized(false));
            ctx.send_viewport_cmd(V::Focus);
        }
        if check(&self.hide) || check(&self.quit) {
            // A hidden GL window can stop receiving the repaint needed for
            // an egui close. Leave it visible until Windows processes Close.
            self.closing = true;
            if self.hwnd.is_null() || unsafe { PostMessageW(self.hwnd, WM_CLOSE, 0, 0) } == 0 {
                ctx.send_viewport_cmd(V::Close);
            }
            return;
        }
        if !self.closing && ctx.input(|i| i.viewport().close_requested()) {
            let ok = match &mut self.mode {
                Mode::Editor(e) => e.can_close(),
                Mode::Media(m) => m.can_close(),
                _ => true,
            };
            if !ok {
                ctx.send_viewport_cmd(V::CancelClose)
            }
        }
        if self.action.is_some() || self.stop.is_some() {
            ctx.request_repaint_after(Duration::from_millis(85));
        }
        if let Some(picker) = &mut self.welcome {
            if let Some(choice) = picker.ui(ctx, true) {
                match welcome::finish(choice) {
                    Ok(()) => {
                        self.welcome = None;
                        send_to_host(63);
                        if let Mode::Workspace(w) = &mut self.mode {
                            w.reload_settings(ctx);
                        }
                        ctx.request_repaint();
                    }
                    Err(e) => picker.error = e,
                }
            }
            return;
        }
        let close = match &mut self.mode {
            Mode::Workspace(w) => {
                if check(&self.saved) {
                    w.reload_settings(ctx)
                }
                w.ui(ctx, self.hwnd)
            }
            Mode::Editor(e) => e.ui(ctx),
            Mode::Settings(s) => s.ui(ctx),
            Mode::Media(m) => {
                if check(&self.stop) {
                    m.stop()
                }
                let close = m.ui(ctx);
                if self.stop.is_some() && !m.is_recording() {
                    self.stop = None;
                    self.flag = None;
                    signal("saved");
                }
                close
            }
            Mode::Pin(im, tex) => {
                let t = tex.get_or_insert_with(|| texture(ctx, "pin", im));
                let mut end = false;
                egui::CentralPanel::default()
                    .frame(egui::Frame::NONE.fill(INK))
                    .show(ctx, |ui| {
                        let size = ui.available_size();
                        let response = ui.add(
                            egui::Image::new(&*t)
                                .fit_to_exact_size(size)
                                .sense(egui::Sense::click_and_drag()),
                        );
                        if response.drag_started() {
                            ctx.send_viewport_cmd(V::StartDrag)
                        }
                        let scroll = ui.input(|i| i.raw_scroll_delta.y);
                        if scroll != 0. {
                            ctx.send_viewport_cmd(V::InnerSize(
                                size * (scroll * 0.001).exp().clamp(0.7, 1.4),
                            ))
                        }
                        end = response.secondary_clicked()
                            || ui.input(|i| i.key_pressed(egui::Key::Escape));
                    });
                end
            }
            Mode::Text(result, status) => {
                let mut done = false;
                egui::CentralPanel::default()
                    .frame(egui::Frame::new().inner_margin(18).fill(Color32::WHITE))
                    .show(ctx, |ui| {
                        ui.heading("Recognized text");
                        ui.label("Review the text before pasting it elsewhere.");
                        egui::ScrollArea::vertical()
                            .max_height((ui.available_height() - 54.).max(60.))
                            .show(ui, |ui| {
                                ui.add(
                                    egui::TextEdit::multiline(result)
                                        .desired_width(f32::INFINITY)
                                        .desired_rows(10),
                                );
                            });
                        ui.horizontal(|ui| {
                            if ui.add(orange("Copy text")).clicked() {
                                *status = copy_text(result)
                                    .map(|_| "Copied".to_string())
                                    .unwrap_or_else(|e| e)
                            }
                            if ui.button("Close").clicked() {
                                done = true
                            }
                            ui.label(status.as_str());
                        });
                    });
                done
            }
        };
        if close {
            self.closing = true;
            ctx.send_viewport_cmd(V::Close)
        }
    }
}
impl Drop for Studio {
    fn drop(&mut self) {
        if matches!(self.mode, Mode::Settings(_)) {
            self.flag = None;
            send_to_host(63);
        }
        if matches!(
            self.mode,
            Mode::Editor(_) | Mode::Media(_) | Mode::Settings(_)
        ) {
            signal("saved");
        }
    }
}
fn video_region(repeat: bool) -> Result<Option<Rect>, String> {
    let path = data_dir().join("VideoRegion.txt");
    if repeat {
        let coords: Vec<i32> = fs::read_to_string(&path)
            .unwrap_or_default()
            .split_whitespace()
            .filter_map(|v| v.parse().ok())
            .collect();
        let old = prefs::get(&xml(), "LastVideo");
        let num = |k| prefs::get(&old, k).parse().unwrap_or(0);
        let r = if let &[x, y, w, h] = coords.as_slice() {
            Rect { x, y, w, h }
        } else {
            Rect {
                x: num("X"),
                y: num("Y"),
                w: num("Width"),
                h: num("Height"),
            }
        };
        if r.w > 4 && r.h > 4 && capture::visible(r) {
            return Ok(Some(r));
        }
    }
    let Some(s) = capture::pick(false, false)? else {
        return Ok(None);
    };
    let r = s.frame.rect;
    fs::write(path, format!("{} {} {} {}", r.x, r.y, r.w, r.h)).map_err(err)?;
    Ok(Some(r))
}
pub fn run() -> Result<(), String> {
    // This includes pins, recognition and media windows without a workspace.
    let _active_studio = Event::new("Active", true);
    let action = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "--workspace".into());
    let arg = action.trim_start_matches('-');
    let path = std::env::args_os().nth(2).map(PathBuf::from);
    let dir = profile::data_dir()?;
    if !dir.join("Settings.xml").exists() {
        let home = PathBuf::from(std::env::var_os("USERPROFILE").ok_or("Missing user profile")?);
        #[cfg(not(feature = "distribution"))]
        let legacy = std::env::var_os("APPDATA")
            .and_then(|d| {
                fs::read_to_string(PathBuf::from(d).join(r"Learnpulse\Screenpresso\settings.xml"))
                    .ok()
            })
            .unwrap_or_default();
        #[cfg(not(feature = "distribution"))]
        let initial = prefs::fresh(&home, &legacy)?;
        #[cfg(feature = "distribution")]
        let initial = prefs::distribution(&home)?;
        #[cfg(feature = "distribution")]
        fs::create_dir_all(Profile::parse(&initial)?.folder)
            .map_err(|e| format!("Could not create the Silicon capture folder. {e}"))?;
        prefs::replace(&dir, &initial)?;
    }
    if arg == "init" {
        return Ok(());
    }
    if matches!(arg, "workspace" | "settings") && signal(arg) {
        return Ok(());
    }
    if arg == "android" {
        android()?;
        if signal("workspace") {
            return Ok(());
        }
    }
    let mut vp = egui::ViewportBuilder::default();
    let mut size = [1120., 745.];
    let title;
    let mut flag = None;
    let mut focus = None;
    let mut hide = None;
    let mut saved = None;
    let mut stop = None;
    let mut quit = None;
    let mode = match arg {
        "settings" => {
            title = "Silicon   /   Settings";
            size = [740., 585.];
            vp = vp.with_min_inner_size([590., 400.]);
            flag = Some(Event::new("Settings", true));
            focus = Some(Event::new("Mainsettings", false));
            Mode::Settings(settings::Settings::new()?)
        }
        "editor" | "pin" => {
            let file = match path {
                Some(f) => f,
                None => last_image()?,
            };
            if arg == "pin" {
                title = "Silicon   /   Pin";
                let im = image::open(file).map_err(err)?.to_rgba8();
                let scale = (700. / im.width() as f32)
                    .min(550. / im.height() as f32)
                    .min(1.);
                size = [
                    (scale * im.width() as f32).max(4.),
                    (scale * im.height() as f32).max(4.),
                ];
                vp = vp
                    .with_decorations(false)
                    .with_always_on_top()
                    .with_resizable(false);
                Mode::Pin(im, None)
            } else {
                vp = vp.with_min_inner_size([800., 520.]);
                flag = Some(Event::new("Editing", true));
                if let Some(pos) = settings::editor_origin(&prefs::get(&xml(), "EditorDisplay")) {
                    vp = vp.with_position(pos);
                }
                if video_file(&file) {
                    title = "Silicon   /   Video";
                    Mode::Media(media::Media::open(&file)?)
                } else {
                    title = "Silicon   /   Editor";
                    Mode::Editor(editor::Editor::open(&file)?)
                }
            }
        }
        "record" | "video" => {
            if signal("record") {
                return Ok(());
            }
            let Some(rect) = video_region(arg == "video")? else {
                return Ok(());
            };
            title = "Silicon   /   Recording";
            size = [488., 112.];
            vp = vp.with_always_on_top().with_resizable(false);
            stop = Some(Event::new("Mainrecord", false));
            flag = Some(Event::new("Recording", true));
            Mode::Media(media::Media::record(rect, folder())?)
        }
        "ocr" | "barcode" => {
            let im = if let Some(p) = path {
                image::open(p).map_err(err)?.to_rgba8()
            } else {
                let Some(s) = capture::pick(false, false)? else {
                    return Ok(());
                };
                back_to_rgba(s.frame)?
            };
            let text = if arg == "ocr" {
                ocr(&im)?
            } else {
                barcode(&im)?
            };
            if prefs::get(&xml(), "CopyTextImmediately") == "true" {
                return copy_text(&text);
            }
            size = [620., 385.];
            title = "Silicon   /   Text";
            Mode::Text(text, String::new())
        }
        "workspace" | "android" => {
            title = "Silicon";
            let doc = xml();
            let value = |key: &str, default: f32| {
                prefs::get(&doc, key)
                    .parse::<f32>()
                    .ok()
                    .filter(|n| n.is_finite())
                    .unwrap_or(default)
            };
            size = [
                value("Width", 670.).clamp(640., 2800.),
                value("Height", 480.).clamp(400., 1800.),
            ];
            let (x, y) = (value("Left", f32::NAN), value("Top", f32::NAN));
            if x.is_finite()
                && y.is_finite()
                && capture::visible(Rect {
                    x: x as i32,
                    y: y as i32,
                    w: 80,
                    h: 50,
                })
            {
                vp = vp.with_position([x, y]);
            }
            vp = vp.with_min_inner_size([640., 400.]);
            if prefs::get(&doc, "OnTop") == "true" {
                vp = vp.with_always_on_top()
            }
            flag = Some(Event::new("Workspace", true));
            focus = Some(Event::new("Mainworkspace", false));
            hide = Some(Event::new("Mainhide", false));
            quit = Some(Event::new("Mainquit", false));
            saved = Some(Event::new("Mainsaved", false));
            Mode::Workspace(workspace::Library::new()?)
        }
        _ => return Err("Unknown Silicon Studio command.".into()),
    };
    if let Ok(icon) = image::load_from_memory_with_format(
        include_bytes!("../../assets/Silicon.ico"),
        image::ImageFormat::Ico,
    ) {
        vp = vp.with_icon(egui::IconData {
            width: icon.width(),
            height: icon.height(),
            rgba: icon.into_rgba8().into_raw(),
        });
    }
    let opts = eframe::NativeOptions {
        viewport: vp.with_inner_size(size).with_title(title),
        persist_window: false,
        ..Default::default()
    };
    let welcome = (matches!(&mode, Mode::Workspace(_))
        && prefs::get(&xml(), "WelcomePending") == "true")
        .then(welcome::Picker::new);
    eframe::run_native(
        title,
        opts,
        Box::new(move |cc| {
            skin(&cc.egui_ctx);
            Ok(Box::new(Studio {
                mode,
                welcome,
                flag,
                action: focus,
                hide,
                saved,
                stop,
                quit,
                closing: false,
                hwnd: null_mut(),
            }))
        }),
    )
    .map_err(err)
}
