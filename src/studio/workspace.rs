use super::*;
use egui::{Align, Align2, FontId, Key, Layout, Sense, Stroke};
use std::{
    collections::{HashMap, HashSet},
    sync::mpsc,
    time::{Instant, SystemTime},
};
use windows_sys::Win32::UI::Shell::ShellExecuteW;
const PAGE: usize = 120;
struct Card {
    path: PathBuf,
    name: String,
    stamp: SystemTime,
    bytes: u64,
    video: bool,
}
#[derive(Default)]
struct Guide {
    steps: Vec<crate::guide::Step>,
    title: String,
    ms: u32,
}
struct Thumbs {
    tx: mpsc::Sender<(u64, PathBuf)>,
    rx: mpsc::Receiver<(u64, PathBuf, Option<RgbaImage>)>,
    cache: HashMap<PathBuf, Option<egui::TextureHandle>>,
    generation: u64,
}
impl Thumbs {
    fn new() -> Self {
        let (tx, jobs) = mpsc::channel::<(u64, PathBuf)>();
        let (send, rx) = mpsc::sync_channel(8);
        std::thread::spawn(move || {
            while let Ok((version, path)) = jobs.recv() {
                let pixels = if video_file(&path) {
                    Command::new("ffmpeg.exe")
                        .creation_flags(0x08000000)
                        .args(["-nostdin", "-loglevel", "error", "-ss", "0", "-i"])
                        .arg(&path)
                        .args([
                            "-frames:v",
                            "1",
                            "-vf",
                            "scale=300:180:force_original_aspect_ratio=decrease",
                            "-f",
                            "image2pipe",
                            "-vcodec",
                            "png",
                            "pipe:1",
                        ])
                        .output()
                        .ok()
                        .and_then(|out| image::load_from_memory(&out.stdout).ok())
                        .map(|im| im.into_rgba8())
                } else {
                    image::ImageReader::open(&path)
                        .ok()
                        .and_then(|mut reader| {
                            let mut limits = image::Limits::default();
                            limits.max_alloc = Some(310 << 20);
                            reader.limits(limits);
                            reader.decode().ok()
                        })
                        .map(|im| im.thumbnail(320, 220).into_rgba8())
                };
                if send.send((version, path, pixels)).is_err() {
                    break;
                }
            }
        });
        Self {
            tx,
            rx,
            cache: HashMap::new(),
            generation: 0,
        }
    }
    fn clear(&mut self) {
        self.generation += 1;
        self.cache.clear()
    }
    fn poll(&mut self, ctx: &egui::Context) {
        while let Ok((g, p, im)) = self.rx.try_recv() {
            if g == self.generation {
                let t = im.map(|im| texture(ctx, &p.to_string_lossy(), &im));
                self.cache.insert(p, t);
            }
        }
    }
    fn get(&mut self, path: &Path) -> Option<&egui::TextureHandle> {
        self.cache
            .entry(path.to_owned())
            .or_insert_with(|| {
                let _ = self.tx.send((self.generation, path.to_owned()));
                None
            })
            .as_ref()
    }
}
pub struct Library {
    root: PathBuf,
    roots: Vec<String>,
    cards: Vec<Card>,
    selected: Vec<PathBuf>,
    stars: HashSet<PathBuf>,
    anchor: Option<PathBuf>,
    query: String,
    kind: usize,
    order: usize,
    page: usize,
    status: String,
    thumbs: Thumbs,
    last_scan: Instant,
    watch: bool,
    rename: Option<(PathBuf, String)>,
    guide: Option<Guide>,
    delete: bool,
    share: Option<recognition::Share>,
    hwnd: HWND,
    geom: Option<[i32; 4]>,
    key: String,
}
impl Library {
    pub fn new() -> Result<Self, String> {
        let p = Profile::load(&data_dir())?;
        let doc = xml();
        let stars = fs::read_to_string(data_dir().join("Stars.txt"))
            .unwrap_or_default()
            .lines()
            .map(PathBuf::from)
            .collect();
        let mut s = Self {
            root: p.folder,
            roots: prefs::strings(&doc, "Workspaces"),
            cards: vec![],
            selected: vec![],
            stars,
            anchor: None,
            query: String::new(),
            kind: 0,
            order: 0,
            page: 0,
            status: String::new(),
            thumbs: Thumbs::new(),
            last_scan: Instant::now(),
            watch: prefs::get(&doc, "Watch") == "true",
            rename: None,
            guide: None,
            delete: false,
            share: None,
            hwnd: null_mut(),
            geom: None,
            key: p.keys[0].clone(),
        };
        if let Ok(states) = fs::read_to_string(data_dir().join("ready.txt")) {
            s.status = states
                .lines()
                .filter(|l| l.starts_with("Unavailable:"))
                .collect::<Vec<_>>()
                .join(" · ")
        }
        s.refresh();
        Ok(s)
    }
    pub fn reload_settings(&mut self, ctx: &egui::Context) {
        let doc = xml();
        if let Ok(p) = Profile::parse(&doc) {
            if p.folder != self.root {
                self.selected.clear();
                self.page = 0;
            }
            self.root = p.folder;
            self.key = p.keys[0].clone();
            self.roots = prefs::strings(&doc, "Workspaces");
            self.watch = prefs::get(&doc, "Watch") == "true";
            ctx.send_viewport_cmd(V::WindowLevel(if prefs::get(&doc, "OnTop") == "true" {
                egui::WindowLevel::AlwaysOnTop
            } else {
                egui::WindowLevel::Normal
            }));
        }
        self.refresh();
    }
    pub fn refresh(&mut self) {
        self.last_scan = Instant::now();
        let mut cards = Vec::new();
        let dir = match fs::read_dir(&self.root) {
            Ok(d) => d,
            Err(e) => {
                self.cards.clear();
                self.selected.clear();
                self.status = e.to_string();
                return;
            }
        };
        for file in dir.flatten() {
            let path = file.path();
            let video = video_file(&path);
            if !video && !image_file(&path) {
                continue;
            }
            let Ok(info) = file.metadata() else { continue };
            if !info.is_file() {
                continue;
            }
            cards.push(Card {
                path,
                name: file.file_name().to_string_lossy().into_owned(),
                stamp: info.modified().unwrap_or(SystemTime::UNIX_EPOCH),
                bytes: info.len(),
                video,
            });
        }
        match self.order {
            1 => cards.sort_by_key(|a| a.stamp),
            2 => cards.sort_by_key(|a| a.name.to_lowercase()),
            3 => cards.sort_by_key(|a| std::cmp::Reverse(a.bytes)),
            _ => cards.sort_by_key(|a| std::cmp::Reverse(a.stamp)),
        }
        if self.cards.len() != cards.len()
            || !self
                .cards
                .iter()
                .zip(&cards)
                .all(|(a, b)| a.path == b.path && a.stamp == b.stamp && a.bytes == b.bytes)
        {
            self.thumbs.clear()
        }
        self.cards = cards;
        self.selected
            .retain(|p| self.cards.iter().any(|c| &c.path == p));
        if self.selected.is_empty() {
            if let Some(item) = self.cards.first() {
                self.selected.push(item.path.clone());
            }
        }
    }
    fn choose(&mut self, root: PathBuf) -> Result<(), String> {
        if !root.is_dir() {
            return Err("This folder is unavailable.".into());
        }
        let mut p = Profile::load(&data_dir())?;
        p.folder = root.clone();
        let doc = prefs::encode(xml(), &p)?;
        prefs::replace(&data_dir(), &doc)?;
        self.roots = prefs::strings(&doc, "Workspaces");
        self.root = root;
        self.selected.clear();
        self.page = 0;
        self.query.clear();
        self.kind = 0;
        self.refresh();
        Ok(())
    }
    fn star(&mut self) -> Result<(), String> {
        for path in &self.selected {
            if !self.stars.remove(path) {
                self.stars.insert(path.clone());
            }
        }
        self.save_stars()
    }
    fn save_stars(&self) -> Result<(), String> {
        fs::write(
            data_dir().join("Stars.txt"),
            self.stars
                .iter()
                .map(|p| p.to_string_lossy())
                .collect::<Vec<_>>()
                .join("\r\n"),
        )
        .map_err(err)
    }
    fn import(&mut self, paths: Vec<PathBuf>) -> Result<(), String> {
        let mut files = vec![];
        for from in paths {
            if !(image_file(&from) || video_file(&from)) || !from.is_file() {
                continue;
            }
            if from.parent() == Some(self.root.as_path()) {
                files.push(from);
                continue;
            }
            let stem = from.file_stem().unwrap_or_default().to_string_lossy();
            for n in 0..10000 {
                let dest = self.root.join(format!(
                    "{stem}{}.{}",
                    if n > 0 {
                        format!("_{n:02}")
                    } else {
                        String::new()
                    },
                    ext(&from)
                ));
                let mut input = fs::File::open(&from).map_err(err)?;
                let mut out = match fs::File::create_new(&dest) {
                    Ok(f) => f,
                    Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                    Err(e) => return Err(err(e)),
                };
                if let Err(e) = std::io::copy(&mut input, &mut out) {
                    drop(out);
                    let _ = fs::remove_file(&dest);
                    return Err(err(e));
                }
                files.push(dest);
                break;
            }
        }
        if files.is_empty() {
            return Err("Choose supported image or video files.".into());
        }
        self.selected = files;
        self.page = 0;
        self.query.clear();
        self.kind = 0;
        self.refresh();
        Ok(())
    }
    fn act(&mut self, what: &str) -> Result<(), String> {
        self.status.clear();
        match what {
            "open" => {
                if let Some(paths) = rfd::FileDialog::new()
                    .add_filter(
                        "Captures",
                        &[
                            "png", "jpg", "jpeg", "tif", "tiff", "bmp", "webp", "gif", "mp4",
                            "avi", "mov", "webm", "mkv",
                        ],
                    )
                    .pick_files()
                {
                    self.import(paths)?
                }
                return Ok(());
            }
            "paste" => {
                let mut c = arboard::Clipboard::new().map_err(err)?;
                if let Ok(files) = c.get().file_list() {
                    return self.import(files);
                }
                let im = c.get_image().map_err(err)?;
                let img =
                    RgbaImage::from_raw(im.width as u32, im.height as u32, im.bytes.into_owned())
                        .ok_or("Invalid clipboard image")?;
                self.selected = vec![save_image(&img)?];
                self.refresh();
                return Ok(());
            }
            "folder" => {
                Command::new("explorer.exe")
                    .arg(&self.root)
                    .spawn()
                    .map_err(err)?;
                return Ok(());
            }
            "refresh" => {
                self.refresh();
                return Ok(());
            }
            _ => (),
        }
        let path = self
            .selected
            .first()
            .ok_or("Select a capture first.")?
            .clone();
        match what {
            "editor" | "pin" | "ocr" | "barcode" => {
                if what != "editor" && video_file(&path) {
                    return Err("Choose an image for this action.".into());
                }
                launch(what, Some(&path))?
            }
            "drag" => drag(self.hwnd, &self.selected).map_err(err)?,
            "share" => {
                self.share = None;
                self.share = Some(recognition::share(self.hwnd, &self.selected).map_err(err)?)
            }
            "star" => self.star()?,
            "copy" if self.selected.len() == 1 && !video_file(&path) => {
                copy_image(&image::open(path).map_err(err)?.into_rgba8())?;
                self.status = "Image copied".into()
            }
            "files" | "copy" => {
                arboard::Clipboard::new()
                    .map_err(err)?
                    .set()
                    .file_list(&self.selected)
                    .map_err(err)?;
                self.status = format!("Copied {} file(s)", self.selected.len())
            }
            "path" => {
                copy_text(
                    &self
                        .selected
                        .iter()
                        .map(|p| p.to_string_lossy())
                        .collect::<Vec<_>>()
                        .join("\r\n"),
                )?;
                self.status = "Path copied".into()
            }
            "delete" => self.delete = true,
            "rename" => {
                self.rename = Some((
                    path.clone(),
                    path.file_stem()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned(),
                ))
            }
            "print" => unsafe {
                if ShellExecuteW(
                    self.hwnd,
                    wide("print").as_ptr(),
                    wide(&path.to_string_lossy()).as_ptr(),
                    std::ptr::null(),
                    std::ptr::null(),
                    SW_SHOWNORMAL,
                ) as isize
                    <= 32
                {
                    return Err("Windows could not open the print handler.".into());
                }
            },
            "guide" => {
                let steps: Vec<_> = self
                    .selected
                    .iter()
                    .filter(|p| image_file(p))
                    .map(|p| (p.clone(), String::new()))
                    .collect();
                if steps.is_empty() {
                    return Err("Select images for a guide.".into());
                }
                self.guide = Some(Guide {
                    steps,
                    title: "Capture guide".into(),
                    ms: 1250,
                })
            }
            _ => (),
        }
        Ok(())
    }
    fn handle(&mut self, what: &str) {
        if let Err(e) = self.act(what) {
            self.status = e
        }
    }
    fn header(&mut self, ctx: &egui::Context) {
        let mut action = None;
        let mut pick = None;
        let mut unpin = None;
        egui::TopBottomPanel::top("brand")
            .frame(
                egui::Frame::new()
                    .fill(INK)
                    .inner_margin(egui::Margin::symmetric(16, 11)),
            )
            .show(ctx, |ui| {
                ui.set_height(36.);
                ui.horizontal_centered(|ui| {
                    brand(ui);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new("⚙").size(19.).color(Color32::WHITE),
                                )
                                .fill(Color32::from_rgb(50, 56, 67))
                                .min_size(Vec2::new(35., 33.)),
                            )
                            .on_hover_text("Settings")
                            .clicked()
                        {
                            action = Some("settings")
                        }
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new("●  Record").strong().color(Color32::WHITE),
                                )
                                .fill(Color32::from_rgb(50, 56, 67))
                                .min_size(Vec2::new(89., 33.)),
                            )
                            .clicked()
                        {
                            action = Some("record")
                        }
                        ui.menu_button(
                            RichText::new("▾").size(18.).strong().color(ORANGE),
                            |ui| {
                                ui.set_min_width(238.);
                                for i in [
                                    0usize, 3, 10, 11, 2, 12, 99, 5, 16, 17, 99, 8, 9, 13, 18, 99,
                                    7, 6,
                                ] {
                                    if i == 99 {
                                        ui.separator();
                                        continue;
                                    }
                                    let (id, label) = profile::COMMANDS[i];
                                    if ui.button(label).clicked() {
                                        action = Some(id);
                                        ui.close_menu()
                                    }
                                }
                            },
                        )
                        .response
                        .on_hover_text("More capture modes");
                        if ui
                            .add(
                                orange("Capture")
                                    .shortcut_text(
                                        RichText::new(&self.key).monospace().size(12.).color(INK),
                                    )
                                    .min_size(Vec2::new(138., 34.)),
                            )
                            .on_hover_text("Select a region or click the highlighted page")
                            .clicked()
                        {
                            action = Some("region")
                        }
                    });
                });
            });
        if let Some(a) = action {
            if let Err(e) = command(a) {
                self.status = e
            }
        }
        egui::TopBottomPanel::top("options")
            .frame(
                egui::Frame::new()
                    .fill(Color32::WHITE)
                    .inner_margin(egui::Margin::symmetric(16, 9)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.menu_button(RichText::new("Library   ▾").strong(), |ui| {
                        for r in &self.roots {
                            ui.horizontal(|ui| {
                                let current = Path::new(r) == self.root;
                                if ui.selectable_label(current, r).clicked() {
                                    pick = Some(PathBuf::from(r));
                                    ui.close_menu()
                                }
                                if !current
                                    && ui
                                        .small_button("×")
                                        .on_hover_text("Remove from list")
                                        .clicked()
                                {
                                    unpin = Some(r.clone());
                                    ui.close_menu()
                                }
                            });
                        }
                        ui.separator();
                        if ui.button("Add folder…").clicked() {
                            pick = rfd::FileDialog::new().pick_folder();
                            ui.close_menu()
                        }
                        if ui.button("Show in Explorer").clicked() {
                            self.handle("folder");
                            ui.close_menu()
                        }
                        if ui.button("Import files…      Ctrl+O").clicked() {
                            self.handle("open");
                            ui.close_menu()
                        }
                        if ui.button("Paste                  Ctrl+V").clicked() {
                            self.handle("paste");
                            ui.close_menu()
                        }
                    })
                    .response
                    .on_hover_text(self.root.to_string_lossy());
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.menu_button("Sort  ▾", |ui| {
                            for (i, s) in ["Newest first", "Oldest first", "Name", "Largest first"]
                                .iter()
                                .enumerate()
                            {
                                if ui.selectable_value(&mut self.order, i, *s).changed() {
                                    self.page = 0;
                                    self.refresh();
                                    ui.close_menu()
                                }
                            }
                        });
                        let kinds = ["All types", "Images", "Videos", "Favorites"];
                        egui::ComboBox::from_id_salt("kind")
                            .width(95.)
                            .selected_text(kinds[self.kind])
                            .show_ui(ui, |ui| {
                                for (i, s) in kinds.iter().enumerate() {
                                    if ui.selectable_value(&mut self.kind, i, *s).changed() {
                                        self.page = 0;
                                        self.selected.clear()
                                    }
                                }
                            });
                        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                            let response = ui.add(
                                egui::TextEdit::singleline(&mut self.query)
                                    .hint_text("Find captures")
                                    .desired_width(ui.available_width().min(320.))
                                    .margin(egui::Margin::symmetric(8, 5)),
                            );
                            if response.changed() {
                                self.page = 0;
                                self.selected.clear()
                            }
                            if ui.input(|i| i.modifiers.command && i.key_pressed(Key::F)) {
                                response.request_focus()
                            }
                        });
                    });
                });
            });
        if let Some(r) = unpin {
            self.roots.retain(|v| v != &r);
            let mut doc = xml();
            prefs::set_strings(&mut doc, "Workspaces", &self.roots);
            if let Err(e) = prefs::replace(&data_dir(), &doc) {
                self.status = e
            }
        }
        if let Some(p) = pick {
            if let Err(e) = self.choose(p) {
                self.status = e
            }
        }
    }
    fn grid(&mut self, ctx: &egui::Context, ids: &[usize]) {
        let mut open = None;
        let mut event = None;
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(PAPER).inner_margin(12))
            .show(ctx, |ui| {
                if ids.is_empty() {
                    ui.vertical_centered(|ui| {
                        ui.add_space(((ui.available_height() - 162.) / 2.).max(4.));
                        let empty = self.query.is_empty() && self.kind == 0;
                        if empty && ui.available_height() > 150. {
                            let (icon, _) =
                                ui.allocate_exact_size(Vec2::new(62., 42.), Sense::hover());
                            let painter = ui.painter();
                            for (x, y) in [(-1., -1.), (1., -1.), (-1., 1.), (1., 1.)] {
                                let pt = icon.center() + Vec2::new(x * 25., y * 17.);
                                painter.line_segment(
                                    [pt, pt - Vec2::new(x * 10., 0.)],
                                    Stroke::new(2.5, INK),
                                );
                                painter.line_segment(
                                    [pt, pt - Vec2::new(0., y * 10.)],
                                    Stroke::new(2.5, INK),
                                );
                            }
                            let pt = icon.center();
                            painter.line_segment(
                                [pt - Vec2::new(7., 0.), pt + Vec2::new(7., 0.)],
                                Stroke::new(2.5, ORANGE),
                            );
                            painter.line_segment(
                                [pt - Vec2::new(0., 7.), pt + Vec2::new(0., 7.)],
                                Stroke::new(2.5, ORANGE),
                            );
                            ui.add_space(4.);
                        }
                        ui.label(
                            RichText::new(if empty {
                                "Ready to capture"
                            } else {
                                "No matching captures"
                            })
                            .size(22.)
                            .strong()
                            .color(INK),
                        );
                        if empty {
                            ui.colored_label(
                                MUTED,
                                format!(
                                    "Press {} to capture a region or drag files here.",
                                    self.key
                                ),
                            );
                            ui.add_space(6.);
                            if ui
                                .add(
                                    egui::Button::new("Import files…")
                                        .fill(Color32::WHITE)
                                        .stroke(Stroke::new(1., Color32::from_rgb(202, 210, 221)))
                                        .min_size(Vec2::new(112., 30.)),
                                )
                                .clicked()
                            {
                                event = Some("open")
                            }
                        } else {
                            ui.colored_label(MUTED, "Try a different name or file type.");
                            if ui.button("Clear filters").clicked() {
                                self.query.clear();
                                self.kind = 0;
                                self.page = 0;
                            }
                        }
                    });
                    return;
                }
                egui::ScrollArea::vertical()
                    .id_salt("gallery")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        let width = (ui.available_width() - 10.).max(300.);
                        let cols = ((width + 8.) / 146.).floor().max(2.) as usize;
                        let w = (width + 8.) / cols as f32 - 8.;
                        let h = w * 0.55 + 31.;
                        let page = ids
                            .iter()
                            .skip(self.page * PAGE)
                            .take(PAGE)
                            .copied()
                            .collect::<Vec<_>>();
                        for row in page.chunks(cols) {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 8.;
                                for &id in row {
                                    let item = &self.cards[id];
                                    let path = item.path.clone();
                                    let is_selected = self.selected.contains(&path);
                                    let (r, response) = ui.allocate_exact_size(
                                        Vec2::new(w, h),
                                        Sense::click_and_drag(),
                                    );
                                    if !ui.is_rect_visible(r) {
                                        continue;
                                    }
                                    let p = ui.painter();
                                    p.rect_filled(r, 5., Color32::WHITE);
                                    let photo = egui::Rect::from_min_max(
                                        r.min + Vec2::splat(4.),
                                        r.max - Vec2::new(4., 29.),
                                    );
                                    p.rect_filled(photo, 2., Color32::from_rgb(228, 232, 238));
                                    if let Some(t) = self.thumbs.get(&path) {
                                        let size = t.size_vec2();
                                        let scale =
                                            (photo.width() / size.x).min(photo.height() / size.y);
                                        p.image(
                                            t.id(),
                                            egui::Rect::from_center_size(
                                                photo.center(),
                                                size * scale,
                                            ),
                                            egui::Rect::from_min_max(
                                                egui::Pos2::ZERO,
                                                egui::pos2(1., 1.),
                                            ),
                                            Color32::WHITE,
                                        );
                                    } else {
                                        p.text(
                                            photo.center(),
                                            Align2::CENTER_CENTER,
                                            if item.video { "▶" } else { "• • •" },
                                            FontId::proportional(14.),
                                            MUTED,
                                        );
                                    }
                                    let stroke = if is_selected {
                                        Stroke::new(2., ORANGE)
                                    } else if response.hovered() {
                                        Stroke::new(1.5, MUTED)
                                    } else {
                                        Stroke::new(1., Color32::from_rgb(211, 218, 228))
                                    };
                                    p.rect_stroke(r, 5., stroke, egui::StrokeKind::Inside);
                                    if is_selected {
                                        p.rect_filled(
                                            egui::Rect::from_min_size(r.min, Vec2::splat(22.)),
                                            3.,
                                            ORANGE,
                                        );
                                        p.text(
                                            r.min + Vec2::splat(11.),
                                            Align2::CENTER_CENTER,
                                            "✓",
                                            FontId::proportional(15.),
                                            INK,
                                        );
                                    }
                                    if self.stars.contains(&path) {
                                        p.text(
                                            photo.right_top() + Vec2::new(-4., 3.),
                                            Align2::RIGHT_TOP,
                                            "★",
                                            FontId::proportional(18.),
                                            ORANGE,
                                        );
                                    }
                                    let base =
                                        path.file_stem().unwrap_or_default().to_string_lossy();
                                    let mut name = egui::text::LayoutJob::simple_singleline(
                                        base.into_owned(),
                                        FontId::proportional(13.),
                                        INK,
                                    );
                                    name.wrap =
                                        egui::text::TextWrapping::truncate_at_width(w - 52.);
                                    let label = p.layout_job(name);
                                    p.galley(
                                        r.left_bottom() + Vec2::new(8., -15. - label.size().y / 2.),
                                        label,
                                        INK,
                                    );
                                    p.text(
                                        r.right_bottom() - Vec2::new(7., 15.),
                                        Align2::RIGHT_CENTER,
                                        ext(&path).to_uppercase(),
                                        FontId::proportional(11.),
                                        MUTED,
                                    );
                                    if response.double_clicked() {
                                        open = Some(path.clone())
                                    }
                                    if response.clicked()
                                        || response.secondary_clicked() && !is_selected
                                    {
                                        let m = ui.input(|i| i.modifiers);
                                        if m.shift {
                                            let a = ids.iter().position(|&x| {
                                                Some(&self.cards[x].path) == self.anchor.as_ref()
                                            });
                                            let b = ids.iter().position(|&x| x == id);
                                            if let (Some(a), Some(b)) = (a, b) {
                                                self.selected = ids[a.min(b)..=a.max(b)]
                                                    .iter()
                                                    .map(|&x| self.cards[x].path.clone())
                                                    .collect()
                                            } else {
                                                self.selected = vec![path.clone()]
                                            }
                                        } else if m.command {
                                            if is_selected {
                                                self.selected.retain(|p| p != &path)
                                            } else {
                                                self.selected.push(path.clone())
                                            }
                                            self.anchor = Some(path.clone())
                                        } else {
                                            self.selected = vec![path.clone()];
                                            self.anchor = Some(path.clone())
                                        }
                                    }
                                    if response.drag_started() {
                                        if !is_selected {
                                            self.selected = vec![path.clone()]
                                        };
                                        event = Some("drag")
                                    }
                                    response.context_menu(|ui| {
                                        for (id, label) in [
                                            ("editor", "Edit"),
                                            ("pin", "Pin on top"),
                                            ("copy", "Copy"),
                                            ("files", "Copy files"),
                                            ("star", "Toggle favorite"),
                                            ("rename", "Rename"),
                                            ("ocr", "Recognize text"),
                                            ("barcode", "Read code"),
                                            ("share", "Share…"),
                                            ("delete", "Move to Recycle Bin…"),
                                        ] {
                                            if ui.button(label).clicked() {
                                                event = Some(id);
                                                ui.close_menu()
                                            }
                                        }
                                    });
                                    response.on_hover_text(format!(
                                        "{}\n{:.1} KB",
                                        item.name,
                                        item.bytes as f32 / 1024.
                                    ));
                                }
                            });
                        }
                    });
            });
        if let Some(p) = open {
            self.selected = vec![p];
            self.handle("editor")
        }
        if let Some(a) = event {
            self.handle(a)
        }
    }
    fn footer(&mut self, ctx: &egui::Context, total: usize) {
        let mut what = None;
        egui::TopBottomPanel::bottom("actions")
            .frame(egui::Frame::new().fill(Color32::WHITE).inner_margin(12))
            .show(ctx, |ui| {
                if !self.status.is_empty() {
                    ui.horizontal(|ui| {
                        if ui.small_button("×").clicked() {
                            self.status.clear()
                        }
                        ui.label(RichText::new(&self.status).size(12.).color(MUTED));
                    });
                }
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(if !self.selected.is_empty() {
                            format!("{} selected", self.selected.len())
                        } else if total == 1 {
                            "1 capture".into()
                        } else {
                            format!("{total} captures")
                        })
                        .color(MUTED),
                    );
                    if total > PAGE {
                        if ui
                            .add_enabled(self.page > 0, egui::Button::new("‹"))
                            .clicked()
                        {
                            self.page -= 1;
                            self.thumbs.clear()
                        }
                        ui.label(format!("{}/{}", self.page + 1, total.div_ceil(PAGE)));
                        if ui
                            .add_enabled((self.page + 1) * PAGE < total, egui::Button::new("›"))
                            .clicked()
                        {
                            self.page += 1;
                            self.thumbs.clear()
                        }
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.menu_button("•••", |ui| {
                            for (id, label) in [
                                ("pin", "Pin on top               Space"),
                                ("star", "Toggle favorite              F"),
                                ("ocr", "Recognize text"),
                                ("barcode", "Read QR or barcode"),
                                ("guide", "Create guide or GIF…"),
                                ("files", "Copy files       Ctrl+Shift+C"),
                                ("path", "Copy path"),
                                ("rename", "Rename                         F2"),
                                ("print", "Print…"),
                                ("delete", "Move to Recycle Bin…"),
                            ] {
                                if ui.button(label).clicked() {
                                    what = Some(id);
                                    ui.close_menu()
                                }
                            }
                        });
                        ui.add_enabled_ui(!self.selected.is_empty(), |ui| {
                            if ui.button("↗   Share").clicked() {
                                what = Some("share")
                            }
                            if ui.button("▣   Copy").clicked() {
                                what = Some("copy")
                            }
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new("✎    Edit").color(Color32::WHITE).strong(),
                                    )
                                    .fill(INK)
                                    .min_size(Vec2::new(74., 30.)),
                                )
                                .clicked()
                            {
                                what = Some("editor")
                            }
                        });
                    });
                });
            });
        if let Some(a) = what {
            self.handle(a)
        }
    }
    fn dialogs(&mut self, ctx: &egui::Context) {
        if self.delete {
            egui::Modal::new(egui::Id::new("recycle")).show(ctx, |ui| {
                ui.set_min_width(320.);
                ui.heading("Move to Recycle Bin?");
                ui.label(format!(
                    "{} selected file(s). Private editing projects are kept.",
                    self.selected.len()
                ));
                ui.horizontal(|ui| {
                    if ui.button("Cancel").clicked() {
                        self.delete = false
                    }
                    if ui.add(orange("Move to Recycle Bin")).clicked() {
                        self.delete = false;
                        if let Err(e) = trash::delete_all(&self.selected) {
                            self.status = err(e)
                        }
                        self.refresh();
                    }
                });
            });
        }
        if let Some((p, mut name)) = self.rename.take() {
            let mut leave = false;
            egui::Modal::new(egui::Id::new("rename")).show(ctx, |ui| {
                ui.heading("Rename capture");
                ui.text_edit_singleline(&mut name);
                ui.horizontal(|ui| {
                    if ui.button("Cancel").clicked() {
                        leave = true
                    }
                    if ui.add(orange("Rename")).clicked() || ui.input(|i| i.key_pressed(Key::Enter))
                    {
                        leave = true;
                        if name.trim().is_empty()
                            || name.trim().ends_with('.')
                            || name.contains(['\\', '/', ':', '*', '?', '"', '<', '>', '|'])
                        {
                            self.status =
                                "Enter a file name without path separators or special characters."
                                    .into();
                            return;
                        }
                        let new = p.with_file_name(format!("{}.{}", name.trim(), ext(&p)));
                        if new.exists() {
                            self.status = "A file with that name already exists.".into();
                            return;
                        }
                        if let Err(e) = fs::rename(&p, &new) {
                            self.status = err(e);
                            return;
                        }
                        if let Err(e) = editor::renamed(&p, &new) {
                            self.status = e
                        }
                        if self.stars.remove(&p) {
                            self.stars.insert(new.clone());
                            let _ = self.save_stars();
                        }
                        self.selected = vec![new];
                        self.refresh()
                    }
                });
            });
            if !leave {
                self.rename = Some((p, name))
            }
        }
        if let Some(mut guide) = self.guide.take() {
            let mut done = false;
            let mut export = None;
            egui::Modal::new(egui::Id::new("guide")).show(ctx, |ui| {
                ui.set_width((ctx.screen_rect().width() - 70.).clamp(400., 690.));
                ui.heading("Create a guide");
                ui.horizontal(|ui| {
                    ui.label("Title");
                    ui.text_edit_singleline(&mut guide.title);
                });
                let mut swap = None;
                let mut remove = None;
                egui::ScrollArea::vertical()
                    .max_height(ctx.screen_rect().height() * 0.42)
                    .show(ui, |ui| {
                        let n = guide.steps.len();
                        for (i, (f, caption)) in guide.steps.iter_mut().enumerate() {
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(format!("{:02}", i + 1)).color(MUTED).strong(),
                                );
                                if let Some(t) = self.thumbs.get(f) {
                                    ui.add(
                                        egui::Image::new(t).fit_to_exact_size(Vec2::new(76., 48.)),
                                    )
                                    .on_hover_text(f.to_string_lossy());
                                }
                                ui.add(
                                    egui::TextEdit::singleline(caption)
                                        .desired_width((ui.available_width() - 120.).max(100.))
                                        .hint_text("Step caption"),
                                );
                                if ui.add_enabled(i > 0, egui::Button::new("↑")).clicked() {
                                    swap = Some((i, i - 1))
                                }
                                if ui.add_enabled(i + 1 < n, egui::Button::new("↓")).clicked() {
                                    swap = Some((i, i + 1))
                                }
                                if ui.add_enabled(n > 1, egui::Button::new("×")).clicked() {
                                    remove = Some(i)
                                }
                            });
                        }
                    });
                if let Some((a, b)) = swap {
                    guide.steps.swap(a, b)
                }
                if let Some(i) = remove {
                    guide.steps.remove(i);
                }
                ui.separator();
                ui.horizontal(|ui| {
                    ui.label("GIF frame");
                    ui.add(
                        egui::DragValue::new(&mut guide.ms)
                            .range(80..=30000)
                            .suffix(" ms"),
                    );
                    ui.label("Captions appear in documents.");
                });
                ui.horizontal(|ui| {
                    if ui.button("Cancel").clicked() {
                        done = true
                    }
                    for f in ["pdf", "docx", "html", "gif"] {
                        if ui.add(orange(&f.to_uppercase())).clicked() {
                            export = Some(f)
                        }
                    }
                });
            });
            if let Some(fmt) = export {
                if let Some(mut path) = rfd::FileDialog::new()
                    .set_directory(prefs::get(&xml(), "SaveAsFolder"))
                    .add_filter(fmt, &[fmt])
                    .set_file_name(format!("Guide.{fmt}"))
                    .save_file()
                {
                    if path.extension().is_none() {
                        path.set_extension(fmt);
                    }
                    self.status =
                        match crate::guide::generate(&guide.steps, &guide.title, fmt, guide.ms)
                            .map_err(err)
                            .and_then(|bytes| fs::write(&path, bytes).map_err(err))
                        {
                            Ok(_) => {
                                done = true;
                                format!("Saved {}", path.display())
                            }
                            Err(e) => e,
                        };
                    if !done {
                        let _ = rfd::MessageDialog::new()
                            .set_title("Guide export")
                            .set_description(&self.status)
                            .show();
                    }
                }
            }
            if !done {
                self.guide = Some(guide)
            }
        }
    }
    pub fn ui(&mut self, ctx: &egui::Context, hwnd: HWND) -> bool {
        self.hwnd = hwnd;
        self.thumbs.poll(ctx);
        if self.watch && self.last_scan.elapsed() > Duration::from_secs(2) {
            self.refresh()
        }
        if let Some(r) = ctx.input(|i| i.viewport().outer_rect) {
            let size = ctx.screen_rect().size();
            if r.min.is_finite() && size.x >= 630. && size.y >= 380. && r.left() > -30000. {
                self.geom = Some([
                    r.left() as i32,
                    r.top() as i32,
                    size.x as i32,
                    size.y as i32,
                ])
            }
        }
        if self.rename.is_none() && !self.delete && self.guide.is_none() {
            let dropped = ctx.input(|i| {
                i.raw
                    .dropped_files
                    .iter()
                    .filter_map(|f| f.path.clone())
                    .collect::<Vec<_>>()
            });
            if !dropped.is_empty() {
                if let Err(e) = self.import(dropped) {
                    self.status = e
                }
            }
            if !ctx.wants_keyboard_input() {
                let what = ctx.input(|i| {
                    let k = |key| i.key_pressed(key);
                    if i.modifiers.command && k(Key::O) {
                        Some("open")
                    } else if i.modifiers.command && k(Key::C)
                        || i.events.iter().any(|e| matches!(e, egui::Event::Copy))
                    {
                        Some(if i.modifiers.shift { "files" } else { "copy" })
                    } else if i.modifiers.command && k(Key::V)
                        || i.events.iter().any(|e| matches!(e, egui::Event::Paste(_)))
                    {
                        Some("paste")
                    } else if k(Key::F5) {
                        Some("refresh")
                    } else if k(Key::F2) {
                        Some("rename")
                    } else if k(Key::Delete) {
                        Some("delete")
                    } else if k(Key::Space) {
                        Some("pin")
                    } else if k(Key::F) && !i.modifiers.command {
                        Some("star")
                    } else if k(Key::Enter) {
                        Some("editor")
                    } else {
                        None
                    }
                });
                if let Some(a) = what {
                    self.handle(a)
                }
            }
        }
        self.header(ctx);
        let q = self.query.trim().to_lowercase();
        let ids: Vec<_> = self
            .cards
            .iter()
            .enumerate()
            .filter(|(_, item)| {
                (q.is_empty() || item.name.to_lowercase().contains(&q))
                    && match self.kind {
                        1 => !item.video,
                        2 => item.video,
                        3 => self.stars.contains(&item.path),
                        _ => true,
                    }
            })
            .map(|(i, _)| i)
            .collect();
        self.page = self.page.min(ids.len().saturating_sub(1) / PAGE);
        self.selected
            .retain(|p| ids.iter().any(|&i| &self.cards[i].path == p));
        if self.selected.is_empty() && !ids.is_empty() {
            self.selected
                .push(self.cards[ids[self.page * PAGE]].path.clone())
        }
        self.footer(ctx, ids.len());
        self.grid(ctx, &ids);
        self.dialogs(ctx);
        false
    }
}
impl Drop for Library {
    fn drop(&mut self) {
        if let Some(geom) = self.geom {
            let mut doc = xml();
            let old = doc.clone();
            for (tag, v) in ["Left", "Top", "Width", "Height"].iter().zip(geom) {
                prefs::set(&mut doc, tag, &v.to_string())
            }
            if doc != old {
                let _ = prefs::replace(&data_dir(), &doc);
            }
        }
    }
}
fn drag(hwnd: HWND, paths: &[PathBuf]) -> windows::core::Result<()> {
    use windows::{
        core::PCWSTR,
        Win32::{
            Foundation::HWND as Window,
            System::{
                Com::{CoTaskMemFree, IDataObject},
                Ole::DROPEFFECT_COPY,
            },
            UI::Shell::*,
        },
    };
    struct Ids(Vec<*const Common::ITEMIDLIST>);
    impl Drop for Ids {
        fn drop(&mut self) {
            for &id in &self.0 {
                unsafe { CoTaskMemFree(Some(id.cast())) }
            }
        }
    }
    let mut ids = Ids(Vec::new());
    unsafe {
        for path in paths {
            let mut id = null_mut();
            SHParseDisplayName(
                PCWSTR(wide(&path.to_string_lossy()).as_ptr()),
                None,
                &mut id,
                0,
                None,
            )?;
            ids.0.push(id)
        }
        let files = SHCreateShellItemArrayFromIDLists(&ids.0)?;
        let data: IDataObject = files.BindToHandler(None, &BHID_DataObject)?;
        SHDoDragDrop(Some(Window(hwnd)), &data, None, DROPEFFECT_COPY)?;
    }
    Ok(())
}
