//! Small stroke icons drawn at the current display scale. Avoid symbol font
//! substitutions in the workspace toolbar on different Windows versions.
use super::{semibold, INK, ORANGE};
use eframe::egui;
use egui::{pos2, vec2, Color32, Painter, Pos2, Response, Sense, Stroke, StrokeKind, Ui};

pub(super) const LINE: Color32 = Color32::from_rgb(208, 214, 222);
#[derive(Clone, Copy)]
pub(super) enum Icon {
    Capture,
    Record,
    Settings,
    Edit,
    Share,
    Copy,
    Search,
    Folder,
}

pub(super) fn icon(p: &Painter, at: Pos2, kind: Icon, color: Color32) {
    let s = Stroke::new(1.6, color);
    let point = |x, y| at + vec2(x, y);
    let line = |x1, y1, x2, y2| p.line_segment([point(x1, y1), point(x2, y2)], s);
    let rect = |x1, y1, x2, y2| egui::Rect::from_min_max(point(x1, y1), point(x2, y2));
    let outline = |r| p.rect_stroke(r, 2., s, StrokeKind::Middle);
    match kind {
        Icon::Capture => {
            for x in [-1., 1.] {
                for y in [-1., 1.] {
                    line(x * 3., y * 7., x * 7., y * 7.);
                    line(x * 7., y * 7., x * 7., y * 3.);
                }
            }
            line(-3., 0., 3., 0.);
            line(0., -3., 0., 3.);
        }
        Icon::Record => {
            p.circle_stroke(at, 7., s);
            p.circle_filled(at, 3.6, ORANGE);
        }
        Icon::Settings => {
            p.circle_stroke(at, 6., s);
            p.circle_stroke(at, 2.3, s);
            for i in 0..8 {
                let v = egui::Vec2::angled(i as f32 * std::f32::consts::FRAC_PI_4);
                p.line_segment([at + v * 5.8, at + v * 8.], Stroke::new(2.7, color));
            }
        }
        Icon::Edit => {
            p.add(egui::Shape::closed_line(
                vec![
                    point(-7., 7.),
                    point(-6., 3.),
                    point(4., -7.),
                    point(7., -4.),
                    point(-3., 6.),
                ],
                s,
            ));
            line(1.5, -4.5, 4.5, -1.5);
        }
        Icon::Share => {
            p.add(egui::Shape::line(
                vec![
                    point(7., 0.),
                    point(7., 7.),
                    point(-7., 7.),
                    point(-7., -6.),
                    point(0., -6.),
                ],
                s,
            ));
            line(-1., 1., 7., -7.);
            line(2., -7., 7., -7.);
            line(7., -7., 7., -2.);
        }
        Icon::Copy => {
            outline(rect(-3., -3., 7., 7.));
            p.add(egui::Shape::line(
                vec![point(-6.5, 3.), point(-6.5, -6.5), point(3., -6.5)],
                s,
            ));
        }
        Icon::Search => {
            p.circle_stroke(point(-1.5, -1.5), 5.4, s);
            line(2.5, 2.5, 7., 7.);
        }
        Icon::Folder => {
            p.add(egui::Shape::closed_line(
                vec![
                    point(-8., 6.),
                    point(-8., -6.),
                    point(-2., -6.),
                    point(0., -4.),
                    point(8., -4.),
                    point(8., 6.),
                ],
                s,
            ));
            line(-8., -1., 8., -1.);
        }
    }
}

pub(super) fn toolbar(ui: &mut Ui, kind: Icon, title: &str, shortcut: Option<&str>) -> Response {
    let settings = matches!(kind, Icon::Settings);
    let primary = matches!(kind, Icon::Capture);
    let dark = matches!(kind, Icon::Record | Icon::Settings | Icon::Edit);
    let (normal, hot, fg) = if primary {
        (ORANGE, Color32::from_rgb(255, 133, 54), INK)
    } else if dark {
        (
            Color32::from_rgb(47, 53, 62),
            Color32::from_rgb(68, 77, 90),
            Color32::WHITE,
        )
    } else {
        (Color32::WHITE, Color32::from_rgb(237, 241, 246), INK)
    };
    let label = ui
        .painter()
        .layout_no_wrap(title.to_owned(), semibold(14.), fg);
    let hint = shortcut
        .filter(|k| !k.is_empty())
        .map(|k| ui.painter().layout_no_wrap(k.to_owned(), semibold(12.), fg));
    let width = if settings {
        36.
    } else {
        48. + label.size().x + hint.as_ref().map_or(0., |h| 24. + h.size().x)
    };
    let (r, resp) = ui.allocate_exact_size(vec2(width, 36.), Sense::click());
    resp.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), title)
    });
    let hover = resp.hovered() || resp.has_focus();
    let t =
        ui.ctx()
            .animate_bool_with_time(resp.id.with("hover"), hover, ui.style().animation_time);
    let fill = if resp.is_pointer_button_down_on() {
        hot.gamma_multiply(0.9)
    } else {
        normal.lerp_to_gamma(hot, t)
    };
    let p = ui.painter();
    p.rect_filled(r, 5., fill);
    if !primary {
        let edge = if dark {
            Color32::from_white_alpha(36)
        } else {
            LINE
        };
        p.rect_stroke(r, 5., Stroke::new(1., edge), StrokeKind::Inside);
    }
    if resp.has_focus() {
        p.rect_stroke(r.shrink(2.), 3., Stroke::new(1.5, fg), StrokeKind::Inside);
    }
    let y = r.center().y;
    icon(
        p,
        pos2(r.left() + if settings { 18. } else { 20. }, y),
        kind,
        fg,
    );
    if !settings {
        p.galley(pos2(r.left() + 36., y - label.size().y / 2.), label, fg);
    }
    if let Some(h) = hint {
        let x = r.right() - h.size().x - 12.;
        p.line_segment(
            [pos2(x - 11., y - 8.), pos2(x - 11., y + 8.)],
            Stroke::new(1., Color32::from_black_alpha(58)),
        );
        p.galley(pos2(x, y - h.size().y / 2.), h, fg);
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

pub(super) fn action(ui: &mut Ui, label: &str, key: &str) -> bool {
    let button = egui::Button::new(label).shortcut_text(key).frame(false);
    ui.add(button).clicked()
}
