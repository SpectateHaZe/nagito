//! Hand-painted controls for the launcher and settings views.

use crate::theme::*;
use eframe::egui::{self, pos2, vec2, Align2, Color32, CornerRadius, FontId, Rect, Response, Sense, Stroke, StrokeKind};

fn focus_ring(ui: &egui::Ui, r: &Response, radius: f32) {
    if r.has_focus() {
        ui.painter().rect_stroke(r.rect.expand(2.5), radius + 2.5, Stroke::new(2.0, LAMP), StrokeKind::Outside);
    }
}

/// Full-window dusk gradient with a low streetlamp glow along the bottom edge.
pub fn backdrop(p: &egui::Painter, r: Rect) {
    let mut m = egui::Mesh::default();
    let stops = [(0.0, SKY_TOP), (0.70, SKY_LOW), (1.0, Color32::from_rgb(0x36, 0x27, 0x3D))];
    for (i, (t, c)) in stops.iter().enumerate() {
        let y = r.top() + r.height() * t;
        m.colored_vertex(pos2(r.left(), y), *c);
        m.colored_vertex(pos2(r.right(), y), *c);
        if i > 0 {
            let b = (i as u32) * 2;
            m.add_triangle(b - 2, b - 1, b);
            m.add_triangle(b - 1, b, b + 1);
        }
    }
    p.add(egui::Shape::mesh(m));
}

/// Grouped surface card with 1px hairline border and consistent inner padding.
pub fn card(ui: &mut egui::Ui, add_contents: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::new()
        .fill(CARD.gamma_multiply(0.92))
        .stroke(Stroke::new(1.0, LINE))
        .corner_radius(CornerRadius::same(14))
        .inner_margin(egui::Margin::symmetric(16, 14))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 8.0;
            add_contents(ui);
        });
}

/// Subtle 1px horizontal divider inside a card.
pub fn divider(ui: &mut egui::Ui) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 9.0), Sense::hover());
    ui.painter().line_segment([pos2(r.left(), r.center().y), pos2(r.right(), r.center().y)], Stroke::new(1.0, LINE.gamma_multiply(0.75)));
}

/// Compact pill badge for stream specs, status labels, or keycaps.
pub fn badge(ui: &mut egui::Ui, text: &str, fill: Color32, fg: Color32) {
    let g = ui.painter().layout_no_wrap(text.to_owned(), FontId::proportional(13.0), fg);
    let (r, _) = ui.allocate_exact_size(vec2(g.size().x + 18.0, 26.0), Sense::hover());
    ui.painter().rect_filled(r, 13.0, fill);
    ui.painter().rect_stroke(r, 13.0, Stroke::new(1.0, fg.gamma_multiply(0.22)), StrokeKind::Inside);
    ui.painter().galley(pos2(r.center().x - g.size().x / 2.0, r.center().y - g.size().y / 2.0), g, fg);
}

/// Centered horizontal row of pill badges.
pub fn badge_row(ui: &mut egui::Ui, items: &[(&str, Color32, Color32)]) {
    let gap = 6.0;
    let total: f32 = items
        .iter()
        .map(|(t, _, fg)| ui.painter().layout_no_wrap((*t).to_owned(), FontId::proportional(13.0), *fg).size().x + 18.0)
        .sum::<f32>()
        + gap * items.len().saturating_sub(1) as f32;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        ui.add_space(((ui.available_width() - total) * 0.5).max(0.0));
        for (t, fill, fg) in items {
            badge(ui, t, *fill, *fg);
        }
    });
}

/// Top-level navigation pill switcher (e.g. Play | Settings).
pub fn top_tabs<T: PartialEq + Copy>(ui: &mut egui::Ui, rect: Rect, current: &mut T, options: &[(T, &str)]) {
    let seg = rect.width() / options.len() as f32;
    let idx = options.iter().position(|(v, _)| v == current).unwrap_or(0) as f32;
    let x = ui.ctx().animate_value_with_time(ui.scope_id().with("top_tabs"), idx, 0.14);
    let p = ui.painter();
    p.rect_filled(rect, 18.0, DEEP.gamma_multiply(0.9));
    p.rect_stroke(rect, 18.0, Stroke::new(1.0, LINE), StrokeKind::Inside);
    let pill = Rect::from_min_size(rect.min + vec2(x * seg + 3.0, 3.0), vec2(seg - 6.0, rect.height() - 6.0));
    p.rect_filled(pill, 15.0, PANEL_HI);
    p.rect_stroke(pill, 15.0, Stroke::new(1.0, LINE_HI), StrokeKind::Inside);
    for (i, (value, label)) in options.iter().enumerate() {
        let r = Rect::from_min_size(rect.min + vec2(i as f32 * seg, 0.0), vec2(seg, rect.height()));
        let resp = ui.interact(r, ui.scope_id().with(("top_tab", i)), Sense::click());
        if resp.clicked() {
            *current = *value;
        }
        let color = if *value == *current { PAPER } else if resp.hovered() { PAPER } else { HAZE };
        p.text(r.center(), Align2::CENTER_CENTER, *label, FontId::proportional(14.5), color);
        focus_ring(ui, &resp, 15.0);
    }
}

/// Left-rail navigation item for Settings sections.
pub fn nav_item(ui: &mut egui::Ui, selected: bool, label: &str, badge_text: Option<&str>) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::click());
    let t = ui.ctx().animate_bool_with_time(resp.id, selected, 0.12);
    let p = ui.painter();
    let fill = if selected {
        PANEL_HI
    } else if resp.hovered() {
        PANEL_HI.gamma_multiply(0.55)
    } else {
        Color32::TRANSPARENT
    };
    p.rect_filled(rect, 10.0, fill);
    if t > 0.01 {
        let bar = Rect::from_min_size(rect.min + vec2(0.0, 9.0), vec2(3.5, (rect.height() - 18.0) * t));
        p.rect_filled(bar, 2.0, LAMP);
    }
    let fg = if selected { LAMP } else if resp.hovered() { PAPER } else { PAPER.gamma_multiply(0.85) };
    p.text(pos2(rect.left() + 14.0, rect.center().y), Align2::LEFT_CENTER, label, FontId::proportional(15.0), fg);
    if let Some(b) = badge_text {
        p.text(pos2(rect.right() - 12.0, rect.center().y), Align2::RIGHT_CENTER, b, FontId::proportional(12.5), HAZE);
    }
    focus_ring(ui, &resp, 10.0);
    resp
}

/// Selectable console/source row with live status dot and active amber bar.
pub fn source_row(ui: &mut egui::Ui, selected: bool, title: &str, detail: &str, available: bool, dot: Option<Color32>) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 54.0), Sense::click());
    let t = ui.ctx().animate_bool_with_time(resp.id, selected, 0.14);
    let p = ui.painter();
    let fill = if selected {
        PANEL_HI
    } else if resp.hovered() {
        PANEL_HI.gamma_multiply(0.6)
    } else {
        DEEP.gamma_multiply(0.65)
    };
    p.rect_filled(rect, 11.0, fill);
    let border = if selected {
        LAMP.gamma_multiply(0.55)
    } else if resp.hovered() {
        LINE_HI
    } else {
        LINE.gamma_multiply(0.75)
    };
    p.rect_stroke(rect, 11.0, Stroke::new(1.0, border), StrokeKind::Inside);
    if t > 0.01 {
        let bar = Rect::from_min_size(rect.min + vec2(1.0, 11.0), vec2(3.5, (rect.height() - 22.0) * t));
        p.rect_filled(bar, 2.0, LAMP);
    }
    let color = match (selected, available) {
        (true, _) => LAMP,
        (false, true) => PAPER,
        (false, false) => HAZE,
    };
    p.text(rect.min + vec2(16.0, 8.0), Align2::LEFT_TOP, title, display(22.0), color);
    p.text(rect.min + vec2(16.0, 33.0), Align2::LEFT_TOP, detail, FontId::proportional(13.0), HAZE);
    if let Some(c) = dot {
        p.circle_filled(pos2(rect.right() - 16.0, rect.center().y), 4.5, c);
    }
    focus_ring(ui, &resp, 11.0);
    resp
}

/// Two or more options with an amber pill that slides to the chosen one.
pub fn segmented<T: PartialEq + Copy>(ui: &mut egui::Ui, current: &mut T, options: &[(T, &str)]) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 38.0), Sense::hover());
    let seg = rect.width() / options.len() as f32;
    let idx = options.iter().position(|(v, _)| v == current).unwrap_or(0) as f32;
    let id = ui.scope_id().with(("seg_anim", options.first().map(|(_, l)| *l).unwrap_or("")));
    let x = ui.ctx().animate_value_with_time(id, idx, 0.14);
    let p = ui.painter();
    p.rect_filled(rect, 10.0, DEEP);
    p.rect_stroke(rect, 10.0, Stroke::new(1.0, LINE), StrokeKind::Inside);
    let pill = Rect::from_min_size(rect.min + vec2(x * seg + 3.0, 3.0), vec2(seg - 6.0, rect.height() - 6.0));
    p.rect_filled(pill, 7.5, LAMP);
    for (i, (value, label)) in options.iter().enumerate() {
        let r = Rect::from_min_size(rect.min + vec2(i as f32 * seg, 0.0), vec2(seg, rect.height()));
        let resp = ui.interact(r, ui.scope_id().with(("seg", label)), Sense::click());
        if resp.clicked() {
            *current = *value;
        }
        let color = if *value == *current { DUSK } else if resp.hovered() { PAPER } else { HAZE };
        p.text(r.center(), Align2::CENTER_CENTER, *label, FontId::proportional(14.5), color);
        focus_ring(ui, &resp, 7.5);
    }
}

/// Setting toggle row with optional descriptive subtitle and full-row hover feedback.
pub fn toggle_row(ui: &mut egui::Ui, on: &mut bool, label: &str, subtitle: Option<&str>) {
    let h = if subtitle.is_some() { 48.0 } else { 34.0 };
    let (rect, mut resp) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    let t = ui.ctx().animate_bool_with_time(resp.id, *on, 0.12);
    let p = ui.painter();
    if resp.hovered() {
        p.rect_filled(rect.expand2(vec2(6.0, 1.0)), 8.0, PANEL_HI.gamma_multiply(0.45));
    }
    if let Some(sub) = subtitle {
        p.text(pos2(rect.left(), rect.top() + 5.0), Align2::LEFT_TOP, label, FontId::proportional(15.0), PAPER);
        p.text(pos2(rect.left(), rect.top() + 26.0), Align2::LEFT_TOP, sub, FontId::proportional(13.0), HAZE);
    } else {
        p.text(pos2(rect.left(), rect.center().y), Align2::LEFT_CENTER, label, FontId::proportional(15.0), PAPER);
    }
    let track = Rect::from_center_size(pos2(rect.right() - 22.0, rect.center().y), vec2(42.0, 24.0));
    p.rect_filled(track, 12.0, lerp_color(LINE, LAMP, t));
    let knob_x = egui::lerp(track.left() + 12.0..=track.right() - 12.0, t);
    p.circle_filled(pos2(knob_x, track.center().y), 8.5, if *on { DUSK } else { PAPER });
    focus_ring(ui, &resp, 8.0);
}

pub fn start_button(ui: &mut egui::Ui, enabled: bool, label: &str) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 52.0), Sense::click());
    let p = ui.painter();
    let fill = match (enabled, resp.hovered()) {
        (false, _) => LINE.gamma_multiply(0.85),
        (true, true) => LAMP_HI,
        (true, false) => LAMP,
    };
    p.rect_filled(rect, CornerRadius::same(12), fill);
    if !enabled {
        p.rect_stroke(rect, 12.0, Stroke::new(1.0, LINE_HI.gamma_multiply(0.6)), StrokeKind::Inside);
    }
    let ink = if enabled { DUSK } else { HAZE };
    p.text(pos2(rect.left() + 18.0, rect.center().y), Align2::LEFT_CENTER, label, display(24.0), ink);
    if enabled {
        let key = Rect::from_center_size(pos2(rect.right() - 38.0, rect.center().y), vec2(54.0, 26.0));
        p.rect_filled(key, 6.0, ink.gamma_multiply(0.12));
        p.rect_stroke(key, 6.0, Stroke::new(1.2, ink.gamma_multiply(0.45)), StrokeKind::Inside);
        p.text(key.center(), Align2::CENTER_CENTER, "Enter", FontId::proportional(13.0), ink);
    }
    focus_ring(ui, &resp, 12.0);
    if enabled { resp } else { resp.on_hover_text("Pick a working source first") }
}

pub fn status_chip(ui: &egui::Ui, right_center: egui::Pos2, text: &str, ok: bool) {
    let font = FontId::proportional(14.0);
    let galley = ui.painter().layout_no_wrap(text.to_owned(), font, PAPER);
    let w = galley.size().x + 40.0;
    let r = Rect::from_center_size(pos2(right_center.x - w / 2.0, right_center.y), vec2(w, 34.0));
    let p = ui.painter();
    p.rect_filled(r, 17.0, CARD.gamma_multiply(0.95));
    p.rect_stroke(r, 17.0, Stroke::new(1.0, LINE), StrokeKind::Inside);
    p.circle_filled(pos2(r.left() + 16.0, r.center().y), 4.5, if ok { SIGNAL } else { FLARE });
    p.galley(pos2(r.left() + 28.0, r.center().y - galley.size().y / 2.0), galley, PAPER);
}

fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t) as u8;
    Color32::from_rgb(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()))
}
