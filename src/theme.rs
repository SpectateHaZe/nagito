//! Night-drive palette: dusk sky, sodium streetlamp amber, and signal colors reserved for live health.

use eframe::egui::{self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Stroke};
use std::sync::Arc;

pub const DUSK: Color32 = Color32::from_rgb(0x1E, 0x1C, 0x30);
pub const CARD: Color32 = Color32::from_rgb(0x22, 0x20, 0x37);
pub const PANEL: Color32 = Color32::from_rgb(0x28, 0x26, 0x40);
pub const PANEL_HI: Color32 = Color32::from_rgb(0x33, 0x30, 0x52);
pub const LINE: Color32 = Color32::from_rgb(0x3B, 0x38, 0x58);
pub const LINE_HI: Color32 = Color32::from_rgb(0x52, 0x4E, 0x76);
pub const LAMP: Color32 = Color32::from_rgb(0xF2, 0xA5, 0x41);
pub const LAMP_HI: Color32 = Color32::from_rgb(0xF7, 0xB9, 0x62);
pub const LAMP_DIM: Color32 = Color32::from_rgba_premultiplied(0x28, 0x1B, 0x0B, 0x2A);
pub const DEEP: Color32 = Color32::from_rgb(0x14, 0x13, 0x24);
pub const SKY_TOP: Color32 = Color32::from_rgb(0x16, 0x15, 0x28);
pub const SKY_LOW: Color32 = Color32::from_rgb(0x24, 0x1F, 0x3D);
pub const SIGNAL: Color32 = Color32::from_rgb(0x7F, 0xD1, 0xC7);
pub const SIGNAL_DIM: Color32 = Color32::from_rgba_premultiplied(0x13, 0x20, 0x1E, 0x26);
pub const FLARE: Color32 = Color32::from_rgb(0xE5, 0x73, 0x7A);
pub const FLARE_DIM: Color32 = Color32::from_rgba_premultiplied(0x24, 0x12, 0x13, 0x28);
pub const PAPER: Color32 = Color32::from_rgb(0xEE, 0xE7, 0xDA);
pub const HAZE: Color32 = Color32::from_rgb(0x9C, 0x98, 0xB6);

pub fn display(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("display".into()))
}

pub fn install(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let add = |f: &mut FontDefinitions, name: &str, bytes: &'static [u8]| {
        f.font_data.insert(name.into(), Arc::new(FontData::from_static(bytes)));
    };
    add(&mut fonts, "barlow", include_bytes!("../assets/fonts/Barlow-Medium.ttf"));
    add(&mut fonts, "barlow-condensed", include_bytes!("../assets/fonts/BarlowCondensed-Bold.ttf"));
    fonts.families.get_mut(&FontFamily::Proportional).unwrap().insert(0, "barlow".into());
    fonts.families.insert(FontFamily::Name("display".into()), vec!["barlow-condensed".into(), "barlow".into()]);
    ctx.set_fonts(fonts);

    ctx.set_theme(egui::Theme::Dark);
    ctx.all_styles_mut(|s| {
        s.text_styles.insert(egui::TextStyle::Body, FontId::proportional(15.0));
        s.text_styles.insert(egui::TextStyle::Button, FontId::proportional(14.5));
        s.text_styles.insert(egui::TextStyle::Small, FontId::proportional(13.0));
        s.spacing.button_padding = egui::vec2(12.0, 6.0);
        s.spacing.interact_size.y = 32.0;
        s.spacing.combo_height = 240.0;
        s.spacing.scroll = egui::style::ScrollStyle::floating();

        let v = &mut s.visuals;
        *v = egui::Visuals::dark();
        v.panel_fill = DUSK;
        v.window_fill = PANEL;
        v.window_stroke = Stroke::new(1.0, LINE);
        v.window_corner_radius = CornerRadius::same(12);
        v.menu_corner_radius = CornerRadius::same(10);
        v.extreme_bg_color = DEEP;
        for w in [&mut v.widgets.noninteractive, &mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open] {
            w.fg_stroke.color = PAPER;
            w.corner_radius = CornerRadius::same(8);
        }
        v.selection.bg_fill = LAMP;
        v.selection.stroke = Stroke::new(1.0, DUSK);
        v.widgets.noninteractive.bg_fill = CARD;
        v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, LINE);
        v.widgets.inactive.weak_bg_fill = PANEL;
        v.widgets.inactive.bg_fill = DEEP;
        v.widgets.inactive.bg_stroke = Stroke::new(1.0, LINE);
        v.widgets.hovered.weak_bg_fill = PANEL_HI;
        v.widgets.hovered.bg_fill = PANEL_HI;
        v.widgets.hovered.bg_stroke = Stroke::new(1.0, LINE_HI);
        v.widgets.active.weak_bg_fill = PANEL_HI;
        v.widgets.active.bg_fill = PANEL_HI;
        v.widgets.active.bg_stroke = Stroke::new(1.0, LAMP);
        v.widgets.open.weak_bg_fill = PANEL_HI;
        v.widgets.open.bg_fill = PANEL_HI;
        v.widgets.open.bg_stroke = Stroke::new(1.0, LAMP);
        v.slider_trailing_fill = true;
    });
}
