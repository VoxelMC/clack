//! Lora is built in and draws the interface. The writing itself uses `TEXT`,
//! which is Lora or any font installed on the computer. Lora has no signs for
//! keys, so those come from a small cut of Inter.

use egui::{Context, FontData, FontDefinitions, FontFamily, FontId};
use std::sync::{Arc, mpsc};

pub const DEFAULT: &str = "Lora";

pub fn text(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("text".into()))
}

pub fn italic(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("italic".into()))
}

/// The installed fonts, read in the background because there can be thousands.
pub struct Fonts {
    waiting: Option<mpsc::Receiver<fontdb::Database>>,
    db: fontdb::Database,
    pub names: Vec<String>,
}

impl Fonts {
    pub fn start(ctx: &Context) -> Self {
        let (send, recv) = mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let mut db = fontdb::Database::new();
            db.load_system_fonts();
            let _ = send.send(db);
            ctx.request_repaint();
        });
        Self { waiting: Some(recv), db: fontdb::Database::new(), names: vec![DEFAULT.into()] }
    }

    pub fn loading(&self) -> bool {
        self.waiting.is_some()
    }

    /// True once, when the list has just arrived.
    pub fn poll(&mut self) -> bool {
        let Some(db) = self.waiting.as_ref().and_then(|w| w.try_recv().ok()) else { return false };
        self.waiting = None;
        self.db = db;
        let mut names: Vec<String> = self
            .db
            .faces()
            .filter_map(|f| f.families.first().map(|n| n.0.clone()))
            .filter(|n| !n.starts_with('.') && n != DEFAULT)
            .collect();
        names.sort_by_key(|n| n.to_lowercase());
        names.dedup();
        self.names.truncate(1);
        self.names.extend(names);
        true
    }

    /// Uses `name` for the writing. Returns false, and falls back to Lora, if
    /// the font is missing or can't be drawn.
    pub fn apply(&self, ctx: &Context, name: &str) -> bool {
        if name == DEFAULT {
            ctx.set_fonts(definitions(None));
            return true;
        }
        let data = self
            .db
            .query(&fontdb::Query { families: &[fontdb::Family::Name(name)], ..Default::default() })
            .and_then(|id| {
                self.db.with_face_data(id, |bytes, index| FontData { index, ..FontData::from_owned(bytes.to_vec()) })
            });
        let ok = data.as_ref().is_some_and(drawable);
        ctx.set_fonts(definitions(data.filter(|_| ok)));
        ok
    }
}

/// egui panics on a font it can't parse, so try each one out of harm's way.
fn drawable(data: &FontData) -> bool {
    let defs = definitions(Some(data.clone()));
    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
        let ctx = Context::default();
        ctx.set_fonts(defs);
        let mut width = 0.0;
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            let g = ui.painter().layout_no_wrap("Hamburg".into(), text(16.0), egui::Color32::WHITE);
            width = g.size().x;
        });
        out.textures_delta.clear();
        width > 1.0
    }));
    std::panic::set_hook(hook);
    result.unwrap_or(false)
}

pub fn definitions(chosen: Option<FontData>) -> FontDefinitions {
    let mut d = FontDefinitions::default();
    let fallback = d.families[&FontFamily::Proportional].clone();
    let mut add = |name: &str, data: FontData| d.font_data.insert(name.into(), Arc::new(data));
    add("Lora", FontData::from_static(include_bytes!("../assets/Lora.ttf")));
    add("Lora Italic", FontData::from_static(include_bytes!("../assets/Lora-Italic.ttf")));
    add("Keys", FontData::from_static(include_bytes!("../assets/Keys.ttf")));
    let has_chosen = chosen.is_some();
    if let Some(c) = chosen {
        add("chosen", c);
    }
    let family = |first: &[&str]| {
        first.iter().copied().chain(["Keys"]).map(String::from).chain(fallback.clone()).collect::<Vec<_>>()
    };
    let writing: &[&str] = if has_chosen { &["chosen", "Lora"] } else { &["Lora"] };
    d.families.insert(FontFamily::Name("text".into()), family(writing));
    d.families.insert(FontFamily::Name("italic".into()), family(&["Lora Italic", "Lora"]));
    d.families.insert(FontFamily::Proportional, family(&["Lora"]));
    d
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_signs_can_be_drawn() {
        let ctx = Context::default();
        ctx.set_fonts(definitions(None));
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            for font in [FontId::proportional(14.0), text(14.0), italic(14.0)] {
                for c in "⌘⇧⌥⌃↩⌫⇥⎋←→↑↓".chars() {
                    assert!(ui.fonts_mut(|f| f.has_glyph(&font, c)), "{c} in {font:?}");
                }
            }
        });
        out.textures_delta.clear();
    }

    #[test]
    fn broken_fonts_are_refused() {
        assert!(!drawable(&FontData::from_owned(vec![1, 2, 3])));
        assert!(drawable(&FontData::from_static(include_bytes!("../assets/Lora.ttf"))));
    }
}
