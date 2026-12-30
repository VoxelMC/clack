//! Colour themes, and the paper grain laid over them.

use egui::{Color32, ColorImage, Context, CornerRadius, Margin, Stroke, TextureHandle, TextureOptions, Visuals};

pub const CARD_HUES: usize = 6;

pub struct Theme {
    pub name: &'static str,
    pub family: &'static str,
    pub dark: bool,
    pub bg: Color32,
    /// Menus, bars and the review page.
    pub panel: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub outline: Color32,
    pub accent: Color32,
    pub green: Color32,
    pub orange: Color32,
    pub red: Color32,
    pub yellow: Color32,
    /// Pastel fills for the sentence cards.
    pub cards: [Color32; CARD_HUES],
}

const fn hex(c: u32) -> Color32 {
    Color32::from_rgb((c >> 16) as u8, (c >> 8) as u8, c as u8)
}

pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let f = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgb(f(a.r(), b.r()), f(a.g(), b.g()), f(a.b(), b.b()))
}

pub fn alpha(c: Color32, a: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), (a * 255.0) as u8)
}

fn luminance(c: Color32) -> f32 {
    let f = |v: u8| {
        let v = v as f32 / 255.0;
        if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    };
    0.2126 * f(c.r()) + 0.7152 * f(c.g()) + 0.0722 * f(c.b())
}

pub fn contrast(a: Color32, b: Color32) -> f32 {
    let (a, b) = (luminance(a) + 0.05, luminance(b) + 0.05);
    a.max(b) / a.min(b)
}

/// Pushes `text` away from `bg` until it reads at `ratio`, keeping its hue.
fn readable(text: Color32, bg: Color32, ratio: f32) -> Color32 {
    let end = if luminance(bg) > 0.18 { Color32::BLACK } else { Color32::WHITE };
    (0..=20).map(|i| mix(text, end, i as f32 / 20.0)).find(|c| contrast(*c, bg) >= ratio).unwrap_or(end)
}

/// bg, panel, text, muted, accent, then red, orange, yellow, green, aqua, blue, purple.
fn build(family: &'static str, name: &'static str, dark: bool, c: [u32; 12]) -> Theme {
    let [bg, panel, text, muted, accent, red, orange, yellow, green, aqua, blue, purple] = c.map(hex);
    let lift = if dark { mix(bg, Color32::WHITE, 0.02) } else { mix(bg, Color32::WHITE, 0.45) };
    let amount = if dark { 0.27 } else { 0.24 };
    let cards = [yellow, green, blue, purple, orange, aqua].map(|h| mix(lift, h, amount));
    let worst = cards
        .iter()
        .chain([&bg, &panel])
        .copied()
        .min_by(|a, b| contrast(text, *a).total_cmp(&contrast(text, *b)))
        .unwrap();
    Theme {
        name,
        family,
        dark,
        bg,
        panel,
        text: readable(text, worst, 6.0),
        muted: readable(readable(muted, bg, 4.5), panel, 4.5),
        outline: if dark { mix(bg, Color32::BLACK, 0.65) } else { mix(text, Color32::BLACK, 0.35) },
        accent,
        green,
        orange,
        red,
        yellow,
        cards,
    }
}

pub fn all() -> Vec<Theme> {
    let ever_dark = |name, bg, panel| {
        build(
            "Everforest",
            name,
            true,
            [
                bg, panel, 0xD3C6AA, 0x9DA9A0, 0xA7C080, 0xE67E80, 0xE69875, 0xDBBC7F, 0xA7C080, 0x83C092, 0x7FBBB3,
                0xD699B6,
            ],
        )
    };
    let ever_light = |name, bg, panel| {
        build(
            "Everforest",
            name,
            false,
            [
                bg, panel, 0x5C6A72, 0x829181, 0x8DA101, 0xF85552, 0xF57D26, 0xDFA000, 0x8DA101, 0x35A77C, 0x3A94C5,
                0xDF69BA,
            ],
        )
    };
    let tokyo = |name, bg, panel| {
        build(
            "Tokyo Night",
            name,
            true,
            [
                bg, panel, 0xC0CAF5, 0x737AA2, 0x7AA2F7, 0xF7768E, 0xFF9E64, 0xE0AF68, 0x9ECE6A, 0x73DACA, 0x7AA2F7,
                0xBB9AF7,
            ],
        )
    };
    let mut paper = build(
        "Cut Paper",
        "Cut Paper",
        false,
        [
            0xF3EBDD, 0xFBF6EC, 0x2E2A27, 0x75695D, 0xD9674A, 0xCF4B45, 0xDD7F35, 0xE7B93C, 0x6E9A5B, 0x4F9E95,
            0x5B86C4, 0x9A78C2,
        ],
    );
    paper.cards = [0xFBE6A6, 0xCFE5C0, 0xC4DDF2, 0xDDD0F0, 0xFBD0BC, 0xC3E6DF].map(hex);
    vec![
        paper,
        build(
            "Cut Paper",
            "Cut Paper Night",
            true,
            [
                0x25222B, 0x2E2A35, 0xEFE6DA, 0xA79DAE, 0xF0A08A, 0xF08A8A, 0xF2AE7E, 0xF0D08A, 0xA9CF9A, 0x93CFC4,
                0x9BBCEB, 0xC4AAEC,
            ],
        ),
        ever_dark("Everforest Dark Hard", 0x272E33, 0x2E383C),
        ever_dark("Everforest Dark Medium", 0x2D353B, 0x343F44),
        ever_dark("Everforest Dark Soft", 0x333C43, 0x3A464C),
        ever_light("Everforest Light Hard", 0xFFFBEF, 0xF8F5E4),
        ever_light("Everforest Light Medium", 0xFDF6E3, 0xF4F0D9),
        ever_light("Everforest Light Soft", 0xF3EAD3, 0xEAE4CA),
        build(
            "Ayu",
            "Ayu Dark",
            true,
            [
                0x0D1017, 0x131721, 0xBFBDB6, 0x6C7380, 0xE6B450, 0xF07178, 0xFF8F40, 0xFFB454, 0xAAD94C, 0x95E6CB,
                0x59C2FF, 0xD2A6FF,
            ],
        ),
        build(
            "Ayu",
            "Ayu Mirage",
            true,
            [
                0x1F2430, 0x242936, 0xCCCAC2, 0x8A919E, 0xFFCC66, 0xF28779, 0xFFAD66, 0xFFD173, 0xD5FF80, 0x95E6CB,
                0x73D0FF, 0xDFBFFF,
            ],
        ),
        build(
            "Ayu",
            "Ayu Light",
            false,
            [
                0xF8F9FA, 0xFFFFFF, 0x5C6166, 0x8A9199, 0xF29718, 0xF07171, 0xFA8D3E, 0xF2AE49, 0x86B300, 0x4CBF99,
                0x399EE6, 0xA37ACC,
            ],
        ),
        tokyo("Tokyo Night", 0x1A1B26, 0x1F2335),
        tokyo("Tokyo Night Storm", 0x24283B, 0x292E42),
        build(
            "Tokyo Night",
            "Tokyo Night Moon",
            true,
            [
                0x222436, 0x2F334D, 0xC8D3F5, 0x828BB8, 0x82AAFF, 0xFF757F, 0xFF966C, 0xFFC777, 0xC3E88D, 0x86E1FC,
                0x82AAFF, 0xC099FF,
            ],
        ),
        build(
            "Tokyo Night",
            "Tokyo Night Day",
            false,
            [
                0xE1E2E7, 0xE9E9ED, 0x3760BF, 0x6172B0, 0x2E7DE9, 0xF52A65, 0xB15C00, 0x8C6C3E, 0x587539, 0x118C74,
                0x2E7DE9, 0x9854F1,
            ],
        ),
    ]
}

impl Theme {
    pub fn card(&self, i: u8) -> Color32 {
        self.cards[i as usize % CARD_HUES]
    }

    /// The bar of a paragraph that is done: as green as its text can bear.
    pub fn done(&self) -> Color32 {
        let most = if self.dark { 34 } else { 50 };
        let shade = |n: u8| mix(self.panel, self.green, f32::from(n) / 100.0);
        (10..=most).rev().step_by(2).map(shade).find(|c| contrast(self.text, *c) >= 4.6).unwrap_or(shade(10))
    }

    pub fn marker(&self) -> Color32 {
        alpha(self.yellow, if self.dark { 0.38 } else { 0.55 })
    }

    pub fn on_accent(&self) -> Color32 {
        let best = |a: Color32, b: Color32| if contrast(a, self.accent) >= contrast(b, self.accent) { a } else { b };
        let ink = best(if self.dark { self.outline } else { self.text }, Color32::WHITE);
        if contrast(ink, self.accent) >= 4.5 { ink } else { best(Color32::BLACK, ink) }
    }

    pub fn apply(&self, ctx: &Context) {
        let mut v = if self.dark { Visuals::dark() } else { Visuals::light() };
        let line = Stroke::new(1.0, self.outline);
        let r = CornerRadius::same(6);
        v.override_text_color = Some(self.text);
        v.weak_text_color = Some(self.muted);
        v.panel_fill = self.panel;
        v.window_fill = self.panel;
        v.window_stroke = line;
        v.window_corner_radius = CornerRadius::same(8);
        v.menu_corner_radius = CornerRadius::same(8);
        v.extreme_bg_color = mix(self.panel, self.bg, 0.6);
        v.faint_bg_color = mix(self.panel, self.text, 0.04);
        v.hyperlink_color = self.accent;
        v.selection.bg_fill = alpha(self.accent, 0.35);
        v.selection.stroke = Stroke::new(1.0, self.text);
        v.text_cursor.stroke = Stroke::new(2.0, self.accent);
        let shadow = alpha(Color32::BLACK, if self.dark { 0.35 } else { 0.14 });
        v.popup_shadow = egui::Shadow { offset: [2, 4], blur: 12, spread: 0, color: shadow };
        v.window_shadow = v.popup_shadow;
        v.interact_cursor = Some(egui::CursorIcon::PointingHand);
        let soft = mix(self.panel, self.text, 0.07);
        let warm = mix(self.panel, self.accent, 0.22);
        for (w, fill) in [
            (&mut v.widgets.noninteractive, self.panel),
            (&mut v.widgets.inactive, soft),
            (&mut v.widgets.hovered, warm),
            (&mut v.widgets.active, warm),
            (&mut v.widgets.open, warm),
        ] {
            w.bg_fill = fill;
            w.weak_bg_fill = fill;
            w.bg_stroke = line;
            w.fg_stroke = Stroke::new(1.0, self.text);
            w.corner_radius = r;
            w.expansion = 0.0;
        }
        v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, alpha(self.outline, 0.35));
        let dark = self.dark;
        ctx.set_theme(if dark { egui::Theme::Dark } else { egui::Theme::Light });
        ctx.all_styles_mut(|s| {
            s.visuals = v.clone();
            s.spacing.button_padding = egui::vec2(10.0, 5.0);
            s.spacing.item_spacing = egui::vec2(8.0, 7.0);
            s.spacing.menu_margin = Margin::same(10);
            s.spacing.window_margin = Margin::same(14);
            s.interaction.selectable_labels = false;
            use egui::{FontFamily::Proportional, FontId, TextStyle::*};
            s.text_styles.insert(Body, FontId::new(15.0, Proportional));
            s.text_styles.insert(Button, FontId::new(15.0, Proportional));
            s.text_styles.insert(Small, FontId::new(12.5, Proportional));
            s.text_styles.insert(Heading, FontId::new(20.0, Proportional));
        });
    }
}

const GRAIN: usize = 256;

/// Tiling noise: fine speckle with a little fibre in it. Made of translucent
/// black and white dots, so one texture works over every colour.
pub fn grain_texture(ctx: &Context) -> TextureHandle {
    let mut seed = 0x9E37_79B9_7F4A_7C15u64;
    let mut rnd = || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed >> 40) as f32 / (1u64 << 24) as f32
    };
    let raw: Vec<f32> = (0..GRAIN * GRAIN).map(|_| rnd() + rnd() + rnd() - 1.5).collect();
    let at = |x: usize, y: usize| raw[(y % GRAIN) * GRAIN + x % GRAIN];
    let pixels = (0..GRAIN * GRAIN)
        .map(|i| {
            let (x, y) = (i % GRAIN, i / GRAIN);
            let soft = (at(x, y) + at(x + 1, y) + at(x, y + 1) + at(x + 1, y + 1)) / 4.0;
            let fibre = (0..5).map(|k| at(x + k + 97, y + 31)).sum::<f32>() / 5.0;
            let v = at(x, y) * 0.95 + soft * 0.25 + fibre * 0.22;
            let a = (v.abs() * 92.0).min(120.0) as u8;
            if v > 0.0 { Color32::from_white_alpha(a) } else { Color32::from_black_alpha(a) }
        })
        .collect();
    let image = ColorImage::new([GRAIN, GRAIN], pixels);
    ctx.load_texture("grain", image, TextureOptions::LINEAR_REPEAT)
}

/// Lays grain over a shape that has already been painted.
/// The corners of something with a bar on top of it: square where they meet.
pub fn under_bar(radius: f32) -> egui::CornerRadius {
    egui::CornerRadius { nw: Default::default(), ne: Default::default(), ..radius.into() }
}

pub fn paint_grain(
    p: &egui::Painter,
    tex: &TextureHandle,
    rect: egui::Rect,
    radius: impl Into<egui::CornerRadius>,
    strength: f32,
) {
    if strength <= 0.0 {
        return;
    }
    // Fine enough to read as paper: two texels to a point on a sharp screen,
    // and never finer than the pixels that have to show it.
    let density = p.pixels_per_point().clamp(1.0, 2.0);
    let uv = egui::Rect::from_min_size(egui::Pos2::ZERO, rect.size() * density / GRAIN as f32);
    let tint = Color32::from_white_alpha((strength * 255.0) as u8);
    p.add(egui::epaint::RectShape::filled(rect, radius, tint).with_texture(tex.id(), uv));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_is_readable_everywhere() {
        for t in all() {
            assert!(contrast(t.text, t.done()) >= 4.5, "{} done {}", t.name, contrast(t.text, t.done()));
            for c in t.cards.iter().chain([&t.bg, &t.panel]) {
                assert!(contrast(t.text, *c) >= 5.9, "{} {:?} {}", t.name, c, contrast(t.text, *c));
            }
            for c in [t.bg, t.panel] {
                assert!(contrast(t.muted, c) >= 4.4, "{} muted {}", t.name, contrast(t.muted, c));
            }
            assert!(contrast(t.on_accent(), t.accent) >= 4.5, "{} accent", t.name);
        }
    }

    #[test]
    fn every_asked_for_variant_is_there() {
        let count = |f: &str| all().iter().filter(|t| t.family == f).count();
        assert_eq!((count("Everforest"), count("Ayu"), count("Tokyo Night")), (6, 3, 4));
    }
}
