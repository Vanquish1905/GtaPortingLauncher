//! PortHub's look: a dark, warm "sunset over the bay" palette.

use egui::{Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Margin, Stroke, TextStyle, Visuals};

pub const BG: Color32 = Color32::from_rgb(13, 11, 20);
pub const PANEL: Color32 = Color32::from_rgb(21, 18, 31);
pub const CARD: Color32 = Color32::from_rgb(29, 25, 42);
pub const CARD_HI: Color32 = Color32::from_rgb(40, 34, 58);
pub const LINE: Color32 = Color32::from_rgb(52, 45, 72);
pub const TEXT: Color32 = Color32::from_rgb(236, 232, 245);
pub const DIM: Color32 = Color32::from_rgb(160, 152, 182);
pub const PINK: Color32 = Color32::from_rgb(255, 62, 138);
pub const ORANGE: Color32 = Color32::from_rgb(255, 140, 66);
pub const PURPLE: Color32 = Color32::from_rgb(140, 82, 255);
pub const TEAL: Color32 = Color32::from_rgb(38, 214, 190);
pub const GREEN: Color32 = Color32::from_rgb(64, 220, 130);
pub const YELLOW: Color32 = Color32::from_rgb(255, 196, 64);
pub const RED: Color32 = Color32::from_rgb(255, 84, 92);

pub fn heading(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("heading".into()))
}

pub fn apply(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    // Windows' own fonts, where they are: crisper than the built-in ones.
    let windows_fonts = std::env::var_os("WINDIR").map(|w| std::path::PathBuf::from(w).join("Fonts"));
    let load = |name: &str| windows_fonts.as_ref().and_then(|d| std::fs::read(d.join(name)).ok());
    let mut heading_family = vec![];
    if let Some(b) = load("bahnschrift.ttf") {
        fonts.font_data.insert("bahn".into(), FontData::from_owned(b).into());
        heading_family.push("bahn".to_string());
    }
    if let Some(b) = load("segoeui.ttf") {
        fonts.font_data.insert("segoe".into(), FontData::from_owned(b).into());
        fonts.families.get_mut(&FontFamily::Proportional).unwrap().insert(0, "segoe".into());
    }
    if let Some(b) = load("seguisb.ttf") {
        fonts.font_data.insert("segoe-sb".into(), FontData::from_owned(b).into());
        if heading_family.is_empty() {
            heading_family.push("segoe-sb".into());
        }
    }
    heading_family.extend(fonts.families[&FontFamily::Proportional].iter().cloned());
    fonts.families.insert(FontFamily::Name("heading".into()), heading_family);
    ctx.set_fonts(fonts);

    ctx.set_theme(egui::ThemePreference::Dark);
    let mut style = (*ctx.global_style()).clone();
    style.text_styles = [
        (TextStyle::Small, FontId::proportional(12.0)),
        (TextStyle::Body, FontId::proportional(14.5)),
        (TextStyle::Button, FontId::proportional(14.5)),
        (TextStyle::Heading, heading(22.0)),
        (TextStyle::Monospace, FontId::monospace(13.0)),
    ]
    .into();
    style.spacing.item_spacing = egui::vec2(10.0, 8.0);
    style.spacing.button_padding = egui::vec2(14.0, 7.0);
    style.spacing.interact_size.y = 30.0;
    style.spacing.window_margin = Margin::same(18);

    let mut v = Visuals::dark();
    v.override_text_color = Some(TEXT);
    v.panel_fill = PANEL;
    v.window_fill = PANEL;
    v.extreme_bg_color = BG;
    v.faint_bg_color = CARD;
    v.hyperlink_color = ORANGE;
    v.selection.bg_fill = PINK.gamma_multiply(0.55);
    v.selection.stroke = Stroke::new(1.0, PINK);
    v.window_corner_radius = CornerRadius::same(14);
    v.window_stroke = Stroke::new(1.0, LINE);
    let r = CornerRadius::same(8);
    for (w, fill, stroke) in [
        (&mut v.widgets.noninteractive, CARD, LINE),
        (&mut v.widgets.inactive, CARD_HI, LINE),
        (&mut v.widgets.hovered, Color32::from_rgb(56, 47, 80), PINK.gamma_multiply(0.7)),
        (&mut v.widgets.active, Color32::from_rgb(70, 58, 100), PINK),
        (&mut v.widgets.open, CARD_HI, LINE),
    ] {
        w.bg_fill = fill;
        w.weak_bg_fill = fill;
        w.bg_stroke = Stroke::new(1.0, stroke);
        w.corner_radius = r;
    }
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0, TEXT);
    v.widgets.inactive.fg_stroke = Stroke::new(1.0, TEXT);
    style.visuals = v;
    ctx.all_styles_mut(|s| *s = style.clone());
}

/// A horizontal colour fade over `rect`.
pub fn gradient(painter: &egui::Painter, rect: egui::Rect, left: Color32, right: Color32) {
    let mut mesh = egui::Mesh::default();
    let i = mesh.vertices.len() as u32;
    for (pos, c) in [(rect.left_top(), left), (rect.right_top(), right), (rect.right_bottom(), right), (rect.left_bottom(), left)] {
        mesh.vertices.push(egui::epaint::Vertex { pos, uv: egui::epaint::WHITE_UV, color: c });
    }
    mesh.indices.extend([i, i + 1, i + 2, i, i + 2, i + 3]);
    painter.add(egui::Shape::mesh(mesh));
}
