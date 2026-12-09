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

/// A vertical colour fade over `rect` through evenly spaced `stops`.
pub fn vgradient(painter: &egui::Painter, rect: egui::Rect, stops: &[Color32]) {
    let mut mesh = egui::Mesh::default();
    let n = stops.len().max(2) - 1;
    for (k, c) in stops.iter().enumerate() {
        let y = rect.top() + rect.height() * k as f32 / n as f32;
        for x in [rect.left(), rect.right()] {
            mesh.vertices.push(egui::epaint::Vertex { pos: egui::pos2(x, y), uv: egui::epaint::WHITE_UV, color: *c });
        }
    }
    for k in 0..n as u32 {
        let i = k * 2;
        mesh.indices.extend([i, i + 1, i + 3, i, i + 3, i + 2]);
    }
    painter.add(egui::Shape::mesh(mesh));
}

fn lerp_stops(stops: &[Color32], t: f32) -> Color32 {
    let n = (stops.len() - 1) as f32;
    let t = t.clamp(0.0, 1.0) * n;
    let k = (t.floor() as usize).min(stops.len() - 2);
    stops[k].lerp_to_gamma(stops[k + 1], t - k as f32)
}

/// The skies a scene can have, picked from the project's name.
const SKIES: &[[Color32; 4]] = &[
    // Vice City sunset.
    [Color32::from_rgb(38, 18, 74), Color32::from_rgb(150, 36, 120), Color32::from_rgb(255, 82, 120), Color32::from_rgb(255, 160, 80)],
    // Dusk over the keys.
    [Color32::from_rgb(16, 22, 66), Color32::from_rgb(84, 40, 140), Color32::from_rgb(220, 70, 150), Color32::from_rgb(255, 130, 110)],
    // Golden hour.
    [Color32::from_rgb(60, 24, 80), Color32::from_rgb(200, 60, 90), Color32::from_rgb(255, 120, 70), Color32::from_rgb(255, 200, 100)],
    // Neon night.
    [Color32::from_rgb(10, 10, 36), Color32::from_rgb(40, 20, 90), Color32::from_rgb(130, 40, 160), Color32::from_rgb(40, 200, 200)],
];

fn hash(s: &str) -> u32 {
    s.bytes().fold(2166136261u32, |h, b| (h ^ b as u32).wrapping_mul(16777619))
}

/// A painted bay at sunset: sky, striped sun, skyline, palms and water,
/// with rounded corners against `bg`.
pub fn scene(painter: &egui::Painter, rect: egui::Rect, seed: &str, bg: Color32, radius: f32) {
    use egui::{Shape, pos2, vec2};
    let h = hash(seed);
    let sky = SKIES[(h % SKIES.len() as u32) as usize];
    let horizon = rect.top() + rect.height() * 0.66;
    let sky_rect = egui::Rect::from_min_max(rect.min, pos2(rect.right(), horizon));
    vgradient(painter, sky_rect, &sky);

    // The sun, cut by bands of sky in its lower half.
    let sun_x = rect.left() + rect.width() * (0.62 + (h >> 8) as f32 % 20.0 / 100.0);
    let sun_r = rect.height() * 0.34;
    let sun_c = pos2(sun_x, horizon - sun_r * 0.72);
    let sun_clip = painter.with_clip_rect(sky_rect.intersect(painter.clip_rect()));
    let steps = 90;
    for k in 0..steps {
        // Horizontal slices, warm yellow at the top fading to pink.
        let y0 = sun_c.y - sun_r + 2.0 * sun_r * k as f32 / steps as f32;
        let y1 = sun_c.y - sun_r + 2.0 * sun_r * (k + 1) as f32 / steps as f32;
        let ym = (y0 + y1) / 2.0 - sun_c.y;
        let half = (sun_r * sun_r - ym * ym).max(0.0).sqrt();
        let t = k as f32 / steps as f32;
        let c = Color32::from_rgb(255, 230, 120).lerp_to_gamma(Color32::from_rgb(255, 70, 140), t);
        sun_clip.rect_filled(egui::Rect::from_min_max(pos2(sun_c.x - half, y0), pos2(sun_c.x + half, y1 + 0.5)), 0.0, c);
    }
    for k in 0..6 {
        let y = sun_c.y + sun_r * (0.12 + k as f32 * 0.14);
        let th = 1.5 + k as f32 * 1.6;
        let c = lerp_stops(&sky, (y - rect.top()) / (horizon - rect.top())).lerp_to_gamma(sky[1], 0.55);
        sun_clip.rect_filled(egui::Rect::from_min_max(pos2(sun_c.x - sun_r - 2.0, y), pos2(sun_c.x + sun_r + 2.0, y + th)), 0.0, c);
    }
    // A soft glow around it.
    for k in 1..6 {
        let a = 18 - k * 3;
        sun_clip.circle_filled(sun_c, sun_r + k as f32 * 9.0, Color32::from_rgba_unmultiplied(255, 120, 140, a as u8));
    }

    // Skyline along the horizon.
    let dark = Color32::from_rgb(22, 10, 38);
    let mut x = rect.left();
    let mut r = h;
    let mut next = || {
        r ^= r << 13;
        r ^= r >> 17;
        r ^= r << 5;
        r
    };
    while x < rect.right() {
        let w = 14.0 + (next() % 30) as f32;
        let tall = if (x - sun_x).abs() < sun_r * 1.4 { 0.5 } else { 1.0 };
        let bh = (8.0 + (next() % 46) as f32) * tall * rect.height() / 300.0;
        let b = egui::Rect::from_min_max(pos2(x, horizon - bh), pos2(x + w, horizon + 1.0));
        painter.rect_filled(b, 0.0, dark.lerp_to_gamma(sky[1], 0.18));
        // A few lit windows.
        if bh > 18.0 {
            for wy in (0..((bh - 8.0) / 7.0) as i32).step_by(1) {
                if next() % 5 == 0 {
                    let wx = x + 3.0 + (next() % (w as u32 - 5).max(1)) as f32;
                    painter.rect_filled(
                        egui::Rect::from_min_size(pos2(wx, horizon - bh + 4.0 + wy as f32 * 7.0), vec2(2.0, 2.5)),
                        0.0,
                        Color32::from_rgba_unmultiplied(255, 200, 120, 150),
                    );
                }
            }
        }
        x += w + (next() % 6) as f32;
    }

    // Water, with the sun's reflection.
    let water = egui::Rect::from_min_max(pos2(rect.left(), horizon), rect.max);
    vgradient(painter, water, &[sky[1].lerp_to_gamma(dark, 0.45), Color32::from_rgb(14, 10, 28), bg]);
    for k in 0..9 {
        let y = horizon + 5.0 + k as f32 * k as f32 * 1.4 + k as f32 * 3.0;
        if y > rect.bottom() - 4.0 {
            break;
        }
        let w = sun_r * (1.1 - k as f32 * 0.09) * if k % 2 == 0 { 1.0 } else { 0.7 };
        let a = 200 - k * 20;
        painter.line_segment(
            [pos2(sun_x - w, y), pos2(sun_x + w, y)],
            Stroke::new(1.6, Color32::from_rgba_unmultiplied(255, 140, 150, a as u8)),
        );
    }

    // Palms on the right, leaning in.
    let palm = Color32::from_rgb(12, 6, 22);
    let base_y = rect.bottom() + 6.0;
    for (k, (fx, tall, lean)) in [(0.91, 0.97, -0.10), (0.985, 0.80, -0.03), (0.50, 0.55, 0.05)].iter().enumerate() {
        if k == 2 && h.is_multiple_of(3) {
            continue;
        }
        let bx = rect.left() + rect.width() * fx;
        let top = pos2(bx + rect.height() * lean * 1.4, rect.bottom() - rect.height() * tall);
        let ctrl = pos2(bx + rect.height() * lean * 0.2, base_y - rect.height() * tall * 0.5);
        let n = 16;
        let pts: Vec<egui::Pos2> = (0..=n)
            .map(|i| {
                let t = i as f32 / n as f32;
                let a = pos2(bx, base_y);
                let u = 1.0 - t;
                pos2(u * u * a.x + 2.0 * u * t * ctrl.x + t * t * top.x, u * u * a.y + 2.0 * u * t * ctrl.y + t * t * top.y)
            })
            .collect();
        for i in 0..n {
            let wdt = 9.0 - 5.0 * i as f32 / n as f32;
            painter.line_segment([pts[i], pts[i + 1]], Stroke::new(wdt * rect.height() / 300.0, palm));
        }
        // Fronds: drooping arcs from the crown.
        for f in 0..8 {
            let ang = -std::f32::consts::PI * (0.08 + 0.84 * f as f32 / 7.0);
            let len = rect.height() * (0.20 + 0.05 * ((f * 7 + k) % 3) as f32);
            let dir = vec2(ang.cos(), ang.sin());
            let m = 10;
            let mut prev = top;
            for j in 1..=m {
                let t = j as f32 / m as f32;
                // Out along the frond, sagging more towards its tip.
                let p = top + dir * len * t + vec2(0.0, len * 0.55 * t * t);
                let wdt = (5.0 * (1.0 - t) + 1.0) * rect.height() / 300.0;
                painter.line_segment([prev, p], Stroke::new(wdt, palm));
                // Leaflets.
                if j % 2 == 0 && j < m {
                    let side = vec2(-dir.y, dir.x) * 7.0 * (1.0 - t) * rect.height() / 300.0;
                    painter.line_segment([p, p + side + vec2(0.0, 6.0)], Stroke::new(1.5, palm));
                    painter.line_segment([p, p - side + vec2(0.0, 6.0)], Stroke::new(1.5, palm));
                }
                prev = p;
            }
        }
        painter.add(Shape::circle_filled(top, 4.0 * rect.height() / 300.0, palm));
    }

    // Shade on the left, so text reads well over the scene.
    let shade = egui::Rect::from_min_max(rect.min, pos2(rect.left() + rect.width() * 0.62, rect.bottom()));
    gradient(painter, shade, Color32::from_rgba_unmultiplied(8, 4, 16, 200), Color32::from_rgba_unmultiplied(8, 4, 16, 0));

    // Round the corners off against the page.
    let t = radius * 0.6;
    painter.rect_stroke(rect.expand(t / 2.0), CornerRadius::same((radius + t / 2.0) as u8), Stroke::new(t, bg), egui::StrokeKind::Middle);
}
