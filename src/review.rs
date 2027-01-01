//! Paragraphs clicked together: sheets on the canvas to read, flag and
//! highlight.

use crate::app::App;
use crate::fonts;
use crate::model::{Group, Id, Mark, Path};
use crate::theme::{alpha, mix, paint_grain};
use egui::text::{CCursor, LayoutJob, TextFormat};
use egui::{
    Align2, Color32, Context, CursorIcon, Key, Modifiers, PointerButton, Pos2, Rect, Sense, Stroke, StrokeKind, Ui,
    Vec2, pos2, vec2,
};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::ops::Range;
use std::sync::Arc;

/// Space between a sheet's edge and its text.
/// The same as in a card, so that the same words fit on a line.
const PAD: f32 = crate::canvas::PAD;
/// The same for versions, which have a box around them.
const BOXED: f32 = PAD + 6.0;

#[derive(Default)]
pub struct State {
    /// The chosen sentence, as (version, position in it).
    pub selected: Option<(Path, usize)>,
    /// The same sentence by its id, as last drawn.
    chosen: Option<Id>,
    follow: bool,
    /// A highlight being drawn: version, first and latest character.
    drag: Option<(Path, usize, usize)>,
}

impl State {
    /// The chosen sentence.
    pub fn sentence(&self) -> Option<Id> {
        self.selected.as_ref().and(self.chosen)
    }
}

/// A sentence inside a laid-out paragraph.
struct Seg {
    id: Id,
    chars: Range<usize>,
}

struct Block {
    path: Path,
    /// Which version this is, from 1.
    version: usize,
    segs: Vec<Seg>,
    galley: Arc<egui::Galley>,
    /// One of several versions, so it gets a box to tick.
    choice: bool,
    fixed: bool,
    at: Pos2,
}

/// One paragraph laid out at the current zoom.
pub struct Sheet {
    pub root: Id,
    pub nodes: std::collections::BTreeSet<Id>,
    pub rect: Rect,
    number: usize,
    note: Option<String>,
    blocks: Vec<Block>,
}

impl Sheet {
    pub fn slide(&mut self, by: Vec2) {
        self.rect = self.rect.translate(by);
        for b in &mut self.blocks {
            b.at += by;
        }
    }
}

/// Lays a paragraph out where its cards are: from the left edge of a single
/// column, or in the middle of a wide spread of versions.
pub fn lay(app: &App, ctx: &Context, g: &Group, number: usize) -> Option<Sheet> {
    let root = *g.paths.first()?.first()?;
    let z = app.canvas.zoom;
    let w = app.doc.width;
    let (mut left, mut right, mut top) = (f32::INFINITY, f32::NEG_INFINITY, f32::INFINITY);
    for id in &g.nodes {
        let p = app.doc.nodes[id].pos;
        (left, right, top) = (left.min(p[0]), right.max(p[0] + w), top.min(p[1]));
    }
    if right - left > w + 1.0 {
        left = (left + right - w) / 2.0;
    }
    let origin = app.canvas.to_screen([left, top]);

    let choice = g.paths.len() > 1;
    let note = choice.then(|| {
        if g.truncated {
            format!("The first {} of many versions. Unlink a few to choose.", g.paths.len())
        } else {
            "Tick the versions to keep.".into()
        }
    });
    // After the first version, what every version shares goes quiet, so the
    // eye lands on what is different.
    let mut uses: BTreeMap<Id, usize> = BTreeMap::new();
    for id in g.paths.iter().flatten() {
        *uses.entry(*id).or_default() += 1;
    }
    // Versions sit in boxes of their own, a little way in.
    let (side, indent) = if choice { (BOXED, 28.0) } else { (PAD, 0.0) };
    let mut y = origin.y + if choice { 60.0 } else { PAD + 2.0 } * z;
    let mut blocks = Vec::new();
    for (v, path) in g.paths.iter().enumerate() {
        let wrap = w - side * 2.0 - indent;
        let (job, segs) = compose(app, path, wrap, |id| v > 0 && uses[&id] == g.paths.len());
        let galley = ctx.fonts_mut(|f| crate::layout::zoomed(f, job, z));
        let h = galley.size().y;
        let at = pos2(origin.x + (side + indent) * z, y);
        blocks.push(Block { path: path.clone(), version: v + 1, segs, galley, choice, fixed: g.truncated, at });
        y += h + if choice { 34.0 * z } else { 0.0 };
    }
    let bottom = y + if choice { -8.0 } else { PAD + 2.0 } * z;
    let rect = Rect::from_min_max(origin, pos2(origin.x + w * z, bottom));
    Some(Sheet { root, nodes: g.nodes.clone(), rect, number, note, blocks })
}

pub fn show(app: &mut App, ui: &mut Ui, sheets: &[Sheet]) {
    let mut rects = std::mem::take(&mut app.sentence_rects);
    rects.clear();
    for s in sheets {
        let (t, _) = app.flight(s.root);
        if s.rect.expand(20.0).intersects(app.canvas.rect) || t < 1.0 {
            ui.scope(|ui| {
                ui.set_opacity(((t - 0.25) / 0.75).clamp(0.0, 1.0));
                sheet(app, ui, s, &mut rects);
            });
        }
    }
    app.sentence_rects = rects;
    if let Some(id) = app.canvas.seek.take() {
        let place = |b: &Block| b.segs.iter().find(|s| s.id == id).map(|s| seg_rect(b, s));
        if let Some(r) = sheets.iter().flat_map(|s| &s.blocks).find_map(place) {
            app.canvas.bring(r);
            ui.ctx().request_repaint();
        }
    }
    if app.canvas.free() {
        keys(app, ui, sheets);
    }
    mark_bar(app, ui, sheets);
}

fn sheet(app: &mut App, ui: &mut Ui, s: &Sheet, rects: &mut HashMap<Id, Rect>) {
    let (th, z) = (app.theme.clone(), app.canvas.zoom);
    let resp = ui.interact(s.rect, egui::Id::unique(("sheet", s.root)), Sense::click_and_drag());
    crate::canvas::hand(ui, &resp);
    if resp.clicked() || resp.drag_started_by(PointerButton::Primary) {
        app.canvas.pick_sheet(s.root);
        app.review.selected = None;
    }
    if resp.drag_started_by(PointerButton::Primary) {
        app.checkpoint();
    }
    if resp.dragged_by(PointerButton::Primary) {
        crate::canvas::shift(app, &s.nodes, resp.drag_delta());
    }
    resp.context_menu(|ui| crate::canvas::paragraph_menu(app, ui, s.root));
    let r = crate::theme::under_bar((9.0 * z).clamp(3.0, 14.0));
    let p = ui.painter().clone();
    let shade = alpha(Color32::BLACK, if th.dark { 0.3 } else { 0.13 });
    p.add(egui::epaint::RectShape::filled(s.rect.translate(vec2(2.0, 4.0) * z), r, shade).with_blur_width(9.0 * z));
    p.rect_filled(s.rect, r, th.panel);
    paint_grain(&p, &app.grain, s.rect, r, app.settings.grain * 0.22);
    let chosen = app.review.selected.is_none() && app.canvas.sheet.is_some_and(|i| s.nodes.contains(&i));
    let edge = if chosen { Stroke::new(2.0, th.accent) } else { Stroke::new(1.0, th.outline) };
    p.rect_stroke(s.rect, r, edge, StrokeKind::Middle);
    if let Some(n) = &s.note {
        p.text(s.rect.min + vec2(PAD, 16.0) * z, Align2::LEFT_TOP, n, fonts::italic(15.0 * z), th.muted);
    }
    for b in &s.blocks {
        block(app, ui, b, s, rects);
    }
}

fn compose(app: &App, path: &Path, wrap: f32, shared: impl Fn(Id) -> bool) -> (LayoutJob, Vec<Seg>) {
    let (th, size) = (&app.theme, app.settings.font_size);
    let mut job = LayoutJob::default();
    job.wrap.max_width = wrap;
    job.justify = app.settings.justify;
    let mut segs: Vec<Seg> = Vec::new();
    let mut n = 0;
    for &id in path {
        let node = &app.doc.nodes[&id];
        if node.text.trim().is_empty() {
            continue;
        }
        if n > 0 {
            job.append(
                " ",
                0.0,
                TextFormat {
                    line_height: Some((size * 1.48).round()),
                    ..TextFormat::simple(fonts::text(size), th.text)
                },
            );
            n += 1;
        }
        let mut node = node.clone();
        let len = node.text.chars().count();
        if let Some((b, a, z)) = &app.review.drag
            && b == path
        {
            let (a, z) = ((*a).min(*z).max(n), (*a).max(*z).min(n + len));
            if a < z {
                node.highlight(a - n..z - n);
            }
        }
        let chosen = app.review.selected.as_ref().is_some_and(|s| s.0 == *path && s.1 == segs.len());
        let back = if chosen { alpha(th.accent, 0.24) } else { Color32::TRANSPARENT };
        app.append_text(&mut job, id, &node, back, shared(id));
        segs.push(Seg { id, chars: n..n + len });
        n += len;
    }
    (job, segs)
}

/// The box around a sentence that may start and end mid-line.
fn seg_rect(b: &Block, s: &Seg) -> Rect {
    let a = b.galley.pos_from_cursor(CCursor::new(s.chars.start));
    let z = b.galley.pos_from_cursor(CCursor::new(s.chars.end));
    let r = if (a.top() - z.top()).abs() < 2.0 {
        a.union(z)
    } else {
        Rect::from_min_max(pos2(0.0, a.top()), pos2(b.galley.size().x, z.bottom()))
            .with_min_x(if z.top() - a.top() < a.height() * 1.6 { 0.0 } else { a.left().min(40.0) })
    };
    r.translate(b.at.to_vec2())
}

fn block(app: &mut App, ui: &mut Ui, b: &Block, sheet: &Sheet, rects: &mut HashMap<Id, Rect>) {
    let (th, z) = (app.theme.clone(), app.canvas.zoom);
    let side = if b.choice { BOXED } else { PAD } * z;
    let (left, right) = (sheet.rect.left() + side, sheet.rect.right() - side);
    let text = Rect::from_min_max(b.at, pos2(right, b.at.y + b.galley.size().y));
    let ticked = !app.doc.unticked.contains(&b.path);
    if b.choice {
        let frame = Rect::from_x_y_ranges(left..=right, text.y_range()).expand2(vec2(11.0, 11.0) * z);
        let fill = if ticked { mix(th.panel, th.accent, 0.05) } else { Color32::TRANSPARENT };
        let line = Stroke::new(1.0, alpha(th.outline, if ticked { 0.9 } else { 0.35 }));
        ui.painter().rect(frame, 7.0 * z, fill, line, StrokeKind::Middle);
        let square = Rect::from_min_size(pos2(left, text.top() + 4.0 * z), Vec2::splat(18.0 * z));
        let r = ui.interact(
            square.expand(8.0 * z),
            egui::Id::unique(("tick", &b.path)),
            if b.fixed { Sense::hover() } else { Sense::click() },
        );
        r.widget_info(|| {
            let label = format!("Keep version {} of paragraph {}", b.version, sheet.number);
            egui::WidgetInfo::selected(egui::Role::CheckBox, !b.fixed, ticked, label)
        });
        let fill = if ticked { th.accent } else { th.panel };
        ui.painter().rect(square, 5.0 * z, fill, Stroke::new(1.0, th.outline), StrokeKind::Middle);
        if ticked {
            let c = square.center();
            let line = vec![c + vec2(-4.5, 0.0) * z, c + vec2(-1.2, 3.8) * z, c + vec2(5.0, -4.2) * z];
            ui.painter().line(line, Stroke::new(2.0 * z.max(0.6), th.on_accent()));
        }
        if r.on_hover_cursor(CursorIcon::PointingHand).clicked() {
            app.checkpoint();
            app.canvas.pick_sheet(sheet.root);
            if ticked {
                app.doc.unticked.insert(b.path.clone());
            } else {
                app.doc.unticked.remove(&b.path);
            }
            app.play(crate::audio::Sound::Tick);
        }
    }
    for s in &b.segs {
        rects.entry(s.id).or_insert_with(|| seg_rect(b, s));
    }

    let resp = ui
        .interact(text, egui::Id::unique(("text", &b.path)), Sense::click_and_drag())
        .on_hover_cursor(CursorIcon::Text);
    if resp.secondary_clicked() {
        app.forget_word();
        let c = resp.interact_pointer_pos().map(|q| b.galley.cursor_from_pos(q - b.at).index.0);
        if let Some((c, s)) = c.and_then(|c| Some((c, b.segs.iter().find(|s| s.chars.start <= c && c <= s.chars.end)?)))
        {
            app.point_at_word(s.id, c - s.chars.start);
        }
    }
    resp.context_menu(|ui| {
        app.spelling_menu(ui);
        crate::canvas::paragraph_menu(app, ui, sheet.root);
    });
    let whole: String = b.galley.job.text.clone();
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, whole.clone()));
    let mut p = ui.painter().clone();
    p.multiply_opacity(if ticked { 1.0 } else { 0.45 });
    p.galley(b.at, b.galley.clone(), th.text);
    for s in &b.segs {
        app.paint_spelling(&p, b.at, &b.galley, s.id, s.chars.start, None);
    }

    let char_at = |q: Pos2| b.galley.cursor_from_pos(q - b.at).index.0;
    if resp.drag_started_by(PointerButton::Primary)
        && let Some(q) = ui.input(|i| i.pointer.press_origin())
    {
        app.canvas.pick_sheet(sheet.root);
        app.review.drag = Some((b.path.clone(), char_at(q), char_at(q)));
        app.review.selected = None;
    }
    if let (Some(q), Some(d)) = (resp.interact_pointer_pos(), app.review.drag.as_mut().filter(|d| d.0 == b.path)) {
        d.2 = char_at(q);
    }
    if resp.drag_stopped()
        && let Some((_, a, z)) = app.review.drag.take()
    {
        highlight(app, b, &whole, a.min(z)..a.max(z));
    }
    if let Some(q) = resp.interact_pointer_pos() {
        let c = char_at(q);
        if resp.double_clicked() {
            app.review.selected = None;
            highlight(app, b, &whole, c..c + 1);
        } else if resp.clicked() {
            app.canvas.pick_sheet(sheet.root);
            let hit = b.segs.iter().position(|s| s.chars.contains(&c) || s.chars.end == c);
            let hit = hit.map(|s| (b.path.clone(), s));
            app.review.selected = if hit == app.review.selected { None } else { hit };
        }
    }
}

/// Highlights whole words, so a quick, rough drag is good enough.
fn highlight(app: &mut App, b: &Block, whole: &str, r: Range<usize>) {
    let c: Vec<char> = whole.chars().collect();
    let word = |i: usize| c.get(i).is_some_and(|c| c.is_alphanumeric() || matches!(c, '\'' | '’' | '-'));
    let (mut a, mut z) = (r.start.min(c.len()), r.end.min(c.len()));
    while a < z && c[a].is_whitespace() {
        a += 1;
    }
    while z > a && c[z - 1].is_whitespace() {
        z -= 1;
    }
    if a >= z {
        return;
    }
    while a > 0 && word(a) && word(a - 1) {
        a -= 1;
    }
    while z < c.len() && word(z - 1) && word(z) {
        z += 1;
    }
    app.checkpoint();
    // Across several sentences, only clear if every part was already lit.
    let parts: Vec<(Id, Range<usize>)> = b
        .segs
        .iter()
        .map(|s| (s.id, a.max(s.chars.start)..z.min(s.chars.end), s.chars.start))
        .filter(|(_, r, _)| r.start < r.end)
        .map(|(id, r, o)| (id, r.start - o..r.end - o))
        .collect();
    let lit = |app: &App, (id, r): &(Id, Range<usize>)| {
        app.doc.nodes[id].highlights.iter().any(|h| h.start <= r.start && h.end >= r.end)
    };
    let clear = parts.iter().all(|p| lit(app, p));
    for p in &parts {
        if clear || !lit(app, p) {
            app.doc.nodes.get_mut(&p.0).unwrap().toggle_highlight(p.1.clone());
        }
    }
    app.touch();
}

fn set_mark(app: &mut App, id: Id, m: Mark) {
    app.checkpoint();
    let n = app.doc.nodes.get_mut(&id).unwrap();
    n.mark = if n.mark == m { Mark::None } else { m };
}

fn clear(app: &mut App, id: Id) {
    app.checkpoint();
    let n = app.doc.nodes.get_mut(&id).unwrap();
    n.mark = Mark::None;
    n.highlights.clear();
}

fn keys(app: &mut App, ui: &Ui, sheets: &[Sheet]) {
    if sheets.is_empty() || ui.ctx().egui_wants_keyboard_input() {
        return;
    }
    // Stop once at each sentence, even one that several versions share.
    let mut seen = HashSet::new();
    let mut stops = Vec::new();
    for (sheet, b) in sheets.iter().flat_map(|s| s.blocks.iter().map(move |b| (s, b))) {
        stops.extend(b.segs.iter().enumerate().filter(|(_, s)| seen.insert(s.id)).map(|(j, s)| (sheet, b, j, s.id)));
    }
    let hit = |k| ui.input_mut(|i| i.consume_key(Modifiers::NONE, k));
    let current = chosen(app, sheets).map(|(b, s)| b.segs[s].id);
    // With nothing chosen yet, start in the paragraph last clicked.
    let first = stops.iter().position(|s| app.canvas.sheet.is_some_and(|i| s.0.nodes.contains(&i))).unwrap_or(0);
    let place = stops.iter().position(|s| Some(s.3) == current);
    let to = if hit(Key::ArrowRight) || hit(Key::ArrowDown) {
        Some(place.map_or(first, |p| (p + 1).min(stops.len().saturating_sub(1))))
    } else if hit(Key::ArrowLeft) || hit(Key::ArrowUp) {
        Some(place.map_or(first, |p| p.saturating_sub(1)))
    } else {
        None
    };
    if let Some((sheet, b, j, _)) = to.and_then(|i| stops.get(i)) {
        app.canvas.pick_sheet(sheet.root);
        app.review.selected = Some((b.path.clone(), *j));
        app.review.follow = true;
    }
    if app.review.selected.is_none()
        && let Some(id) = app.canvas.sheet.filter(|i| app.doc.clicked.contains(i))
        && (hit(Key::Delete) || hit(Key::Backspace))
    {
        app.canvas.para = Some((id, crate::canvas::Para::Remove));
    }
    if hit(Key::Escape) {
        app.review.selected = None;
    }
    if let Some(id) = current {
        for (k, m) in [(Key::Num1, Mark::Keep), (Key::Num2, Mark::Rework), (Key::Num3, Mark::Cut)] {
            if hit(k) {
                set_mark(app, id, m);
            }
        }
        if hit(Key::Num0) {
            clear(app, id);
        }
    }
}

fn chosen<'a>(app: &App, sheets: &'a [Sheet]) -> Option<(&'a Block, usize)> {
    let (path, s) = app.review.selected.as_ref()?;
    let b = sheets.iter().flat_map(|s| &s.blocks).find(|b| b.path == *path)?;
    (*s < b.segs.len()).then_some((b, *s))
}

/// Keep, rework, cut: under the chosen sentence.
fn mark_bar(app: &mut App, ui: &Ui, sheets: &[Sheet]) {
    let Some((block, s)) = chosen(app, sheets) else {
        app.review.selected = None;
        app.review.chosen = None;
        return;
    };
    let seg = &block.segs[s];
    app.review.chosen = Some(seg.id);
    let r = seg_rect(block, seg);
    if std::mem::take(&mut app.review.follow) {
        app.canvas.bring(r.expand(30.0));
    }
    if !r.intersects(ui.clip_rect()) {
        return;
    }
    // Below the whole paragraph, so it never covers what you are reading.
    let under = block.at.y + block.galley.size().y + if block.choice { 15.0 } else { 8.0 } * app.canvas.zoom;
    let th = app.theme.clone();
    let id = seg.id;
    let node = &app.doc.nodes[&id];
    let (mark, marked) = (node.mark, node.mark != Mark::None || !node.highlights.is_empty());
    egui::Area::new(egui::Id::unique("marks"))
        .order(egui::Order::Foreground)
        .fixed_pos(pos2(r.left(), under))
        .constrain_to(app.canvas.rect)
        .show(ui.ctx(), |ui| {
            egui::Frame::popup(ui.style()).inner_margin(6).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 5.0;
                    for (word, m, c) in [
                        ("Keep", Mark::Keep, th.green),
                        ("Rework", Mark::Rework, th.orange),
                        ("Cut", Mark::Cut, th.red),
                    ] {
                        let fill = mix(th.panel, c, if mark == m { 0.55 } else { 0.18 });
                        if ui.add(egui::Button::new(word).fill(fill)).clicked() {
                            set_mark(app, id, m);
                        }
                    }
                    if marked && ui.button("Clear").clicked() {
                        clear(app, id);
                    }
                });
            });
        });
}
