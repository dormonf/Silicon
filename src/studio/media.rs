//! Screen recording, non-destructive movie editing and local media export.
mod audio;
mod edit;
mod encode;
mod preview;
mod process;
mod record;
mod settings;

use crate::capture::Rect;
use eframe::egui::{self, Color32, RichText};
pub use settings::recording_settings;
use std::path::{Path, PathBuf};

const INK: Color32 = Color32::from_rgb(24, 27, 32);
const ORANGE: Color32 = Color32::from_rgb(255, 100, 13);
const STEEL: Color32 = Color32::from_rgb(93, 101, 111);
const CLOUD: Color32 = Color32::from_rgb(239, 242, 244);

fn primary(label: &str) -> egui::Button<'_> {
    egui::Button::new(RichText::new(label).strong().color(INK))
        .fill(ORANGE)
        .stroke(egui::Stroke::NONE)
}

fn time(seconds: f64) -> String {
    let s = seconds.max(0.) as u64;
    format!("{:02}:{:02}:{:02}", s / 3600, (s / 60) % 60, s % 60)
}

pub enum Media {
    Recorder(Box<record::Recorder>),
    Editor(Box<edit::Editor>),
}

impl Media {
    pub fn open(path: &Path) -> Result<Self, String> {
        Ok(Self::Editor(Box::new(edit::Editor::new(path)?)))
    }
    pub fn record(rect: Rect, folder: PathBuf) -> Result<Self, String> {
        Ok(Self::Recorder(Box::new(record::Recorder::new(
            rect, folder,
        )?)))
    }
    pub fn ui(&mut self, ctx: &egui::Context) -> bool {
        match self {
            Self::Recorder(rec) => rec.ui(ctx),
            Self::Editor(editor) => editor.ui(ctx),
        }
    }
    pub fn stop(&mut self) {
        if let Self::Recorder(rec) = self {
            rec.stop();
        }
    }
    pub fn is_recording(&self) -> bool {
        matches!(self, Self::Recorder(rec) if rec.active())
    }
    pub fn saved_path(&self) -> Option<&Path> {
        match self {
            Self::Recorder(rec) => rec.saved.as_deref(),
            Self::Editor(editor) => editor.saved.as_deref(),
        }
    }
    pub fn can_close(&mut self) -> bool {
        match self {
            Self::Recorder(rec) => {
                rec.stop();
                !rec.active()
            }
            Self::Editor(editor) => editor.can_close(),
        }
    }
}
