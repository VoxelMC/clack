//! Review: the sentences clicked together, to read, flag and highlight.

use crate::app::App;
use crate::canvas::spring;
use crate::fonts;
use crate::model::{Group, Id, Mark, Path};
use crate::theme::{alpha, mix, paint_grain};
use egui::text::{CCursor, LayoutJob, TextFormat};
use egui::{Align2, Color32, CursorIcon, Key, Modifiers, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};
use std::collections::{BTreeMap, HashSet};
use std::ops::Range;
use std::sync::Arc;

#[derive(Default)]
pub struct State {
    /// The chosen sentence, as (block, position in the block).
    selected: Option<(usize, usize)>,
    follow: bool,
    /// A highlight being drawn: block, first and latest character.
    drag: Option<(usize, usize, usize)>,
}

/// A sentence inside a laid-out paragraph.
struct Seg {
    id: Id,
    chars: Range<usize>,
}

struct Block {
    path: Path,
    segs: Vec<Seg>,
    galley: Arc<egui::Galley>,
    /// One of several versions, so it gets a box to tick.
    choice: bool,
    fixed: bool,
    at: Pos2,
}

enum Item {
    Note(String, Pos2),
    Block(usize),
}

pub fn show(app: &mut App, ui: &mut Ui) {
    let area = ui.max_rect();
    ui.set_clip_rect(area);
    app.paint_paper(ui.painter(), area);
    let t = app.progress(ui.ctx());
    let groups = app.groups();
    let mut rects = std::mem::take(&mut app.sentence_rects);
    rects.clear();
    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        ui.set_opacity(((t - 0.25) / 0.75).clamp(0.0, 1.0));
        page(app, ui, &groups, &mut rects);
    });
    app.sentence_rects = rects;
    if t < 1.0 {
        flying_cards(app, ui, t);
    }
}

/// The cards, on their way from the canvas into the paragraph.
fn flying_cards(app: &App, ui: &Ui, t: f32) {
    let mut p = ui.painter().clone();
    p.set_opacity(1.0 - t * t);
    let z = app.canvas.zoom;
    for (id, n) in &app.doc.nodes {
        let Some(to) = app.sentence_rects.get(id) else { continue };
        let from = app.canvas.card_rect(&app.doc, *id);
        let r = from.translate((to.min - from.min) * spring(t));
        app.paint_card(&p, r, app.theme.card(n.color), z, false);
        let g = p.layout_job(app.text_job(n, app.settings.font_size * z, (crate::model::CARD_W - 28.0) * z));
        p.galley(r.min + Vec2::splat(14.0 * z), g, app.theme.text);
    }
}

fn page(app: &mut App, ui: &mut Ui, groups: &[Group], rects: &mut std::collections::HashMap<Id, Rect>) {
    let th = app.theme.clone();
    let full = ui.available_width();
    let size = app.settings.font_size * 1.12;
    let width = (size * 37.0).min(full - 150.0);
    let origin = ui.cursor().min;
    let left = origin.x + (full - width) / 2.0;
    let top = origin.y + 34.0;
    let mut y = top + 34.0;

    let mut blocks: Vec<Block> = Vec::new();
    let mut items = Vec::new();
    let all_loose = groups.iter().all(|g| g.loose);
    let note = |items: &mut Vec<Item>, y: &mut f32, s: String| {
        items.push(Item::Note(s, pos2(left, *y)));
        *y += 28.0;
    };
    let mut number = 0;
    for g in groups.iter().filter(|g| !g.loose || all_loose) {
        number += 1;
        let choice = g.paths.len() > 1;
        if choice {
            let s = if g.truncated {
                format!(
                    "Paragraph {number}: the first {} versions of many. Unlink a few to choose between them.",
                    g.paths.len()
                )
            } else {
                format!("Paragraph {number} has {} versions. Tick the ones to keep.", g.paths.len())
            };
            note(&mut items, &mut y, s);
        }
        // After the first version, what every version shares goes quiet, so the
        // eye lands on what is different.
        let mut uses: BTreeMap<Id, usize> = BTreeMap::new();
        for id in g.paths.iter().flatten() {
            *uses.entry(*id).or_default() += 1;
        }
        for (v, path) in g.paths.iter().enumerate() {
            let indent = if choice { 40.0 } else { 0.0 };
            let (job, segs) =
                compose(app, path, blocks.len(), size, width - indent, |id| v > 0 && uses[&id] == g.paths.len());
            let galley = ui.painter().layout_job(job);
            let h = galley.size().y;
            let at = pos2(left + indent, y + if choice { 12.0 } else { 0.0 });
            items.push(Item::Block(blocks.len()));
            blocks.push(Block { path: path.clone(), segs, galley, choice, fixed: g.truncated, at });
            y += h + if choice { 36.0 } else { size * 1.1 };
        }
        y += if choice { size * 0.6 } else { 0.0 };
    }
    let loose = groups.iter().filter(|g| g.loose).count();
    if loose > 0 && !all_loose {
        y += 6.0;
        let s = if loose == 1 { "1 loose sentence is".into() } else { format!("{loose} loose sentences are") };
        note(&mut items, &mut y, format!("{s} still on the canvas, not in the text."));
    }

    let sheet = Rect::from_min_max(pos2(left - 46.0, top), pos2(left + width + 46.0, y + 16.0));
    ui.allocate_rect(Rect::from_min_max(origin, pos2(origin.x + full, sheet.bottom() + 90.0)), Sense::hover());
    let p = ui.painter().clone();
    let shade = alpha(Color32::BLACK, if th.dark { 0.3 } else { 0.12 });
    p.add(egui::epaint::RectShape::filled(sheet.translate(vec2(2.0, 5.0)), 10.0, shade).with_blur_width(12.0));
    p.rect_filled(sheet, 10.0, th.panel);
    paint_grain(&p, &app.grain, sheet, 10.0, app.settings.grain * 0.22);
    p.rect_stroke(sheet, 10.0, Stroke::new(1.0, th.outline), StrokeKind::Middle);

    keys(app, ui, &blocks);
    for item in items {
        match item {
            Item::Note(s, at) => {
                p.text(at, Align2::LEFT_TOP, s, fonts::italic(15.5), th.muted);
            }
            Item::Block(i) => block(app, ui, &blocks[i], i, left, width, rects),
        }
    }
    mark_bar(app, ui, &blocks);
}

fn compose(
    app: &App,
    path: &Path,
    index: usize,
    size: f32,
    wrap: f32,
    shared: impl Fn(Id) -> bool,
) -> (LayoutJob, Vec<Seg>) {
    let th = &app.theme;
    let mut job = LayoutJob::default();
    job.wrap.max_width = wrap;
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
        if let Some((b, a, z)) = app.review.drag
            && b == index
        {
            let (a, z) = (a.min(z).max(n), a.max(z).min(n + len));
            if a < z {
                node.highlight(a - n..z - n);
            }
        }
        let chosen = app.review.selected == Some((index, segs.len()));
        let back = if chosen { alpha(th.accent, 0.24) } else { Color32::TRANSPARENT };
        app.append_text(&mut job, &node, size, back, shared(id));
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

fn block(
    app: &mut App,
    ui: &mut Ui,
    b: &Block,
    i: usize,
    left: f32,
    width: f32,
    rects: &mut std::collections::HashMap<Id, Rect>,
) {
    let th = app.theme.clone();
    let text = Rect::from_min_size(b.at, vec2(width - (b.at.x - left), b.galley.size().y));
    let ticked = !app.doc.unticked.contains(&b.path);
    if b.choice {
        let frame =
            Rect::from_min_max(pos2(left - 14.0, text.top() - 11.0), pos2(left + width + 14.0, text.bottom() + 11.0));
        let fill = if ticked { mix(th.panel, th.accent, 0.05) } else { Color32::TRANSPARENT };
        ui.painter().rect(
            frame,
            8.0,
            fill,
            Stroke::new(1.0, alpha(th.outline, if ticked { 0.9 } else { 0.35 })),
            StrokeKind::Middle,
        );
        let square = Rect::from_min_size(pos2(left, text.top() + 4.0), Vec2::splat(19.0));
        let r = ui.interact(
            square.expand(9.0),
            ui.scope_id().with(("tick", i)),
            if b.fixed { Sense::hover() } else { Sense::click() },
        );
        r.widget_info(|| {
            egui::WidgetInfo::selected(egui::Role::CheckBox, !b.fixed, ticked, format!("Keep version {}", i + 1))
        });
        ui.painter().rect(
            square,
            5.0,
            if ticked { th.accent } else { th.panel },
            Stroke::new(1.0, th.outline),
            StrokeKind::Middle,
        );
        if ticked {
            let c = square.center();
            let line = vec![c + vec2(-4.5, 0.0), c + vec2(-1.2, 3.8), c + vec2(5.0, -4.2)];
            ui.painter().line(line, Stroke::new(2.0, th.on_accent()));
        }
        if r.on_hover_cursor(CursorIcon::PointingHand).clicked() {
            if ticked {
                app.doc.unticked.insert(b.path.clone());
            } else {
                app.doc.unticked.remove(&b.path);
            }
            app.play(crate::audio::Sound::Tick);
            app.touch();
        }
    }
    for s in &b.segs {
        rects.entry(s.id).or_insert_with(|| seg_rect(b, s));
    }

    let resp =
        ui.interact(text, ui.scope_id().with(("text", i)), Sense::click_and_drag()).on_hover_cursor(CursorIcon::Text);
    let whole: String = b.galley.job.text.clone();
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, whole.clone()));
    let mut p = ui.painter().clone();
    p.multiply_opacity(if ticked { 1.0 } else { 0.45 });
    p.galley(b.at, b.galley.clone(), th.text);

    let char_at = |q: Pos2| b.galley.cursor_from_pos(q - b.at).index.0;
    if resp.drag_started()
        && let Some(q) = ui.input(|i| i.pointer.press_origin())
    {
        app.review.drag = Some((i, char_at(q), char_at(q)));
        app.review.selected = None;
    }
    if let (Some(q), Some(d)) = (resp.interact_pointer_pos(), app.review.drag.as_mut().filter(|d| d.0 == i)) {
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
            let hit = b.segs.iter().position(|s| s.chars.contains(&c) || s.chars.end == c).map(|s| (i, s));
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

fn keys(app: &mut App, ui: &Ui, blocks: &[Block]) {
    if ui.ctx().egui_wants_keyboard_input() {
        return;
    }
    // Stop once at each sentence, even one that several versions share.
    let mut seen = HashSet::new();
    let mut stops = Vec::new();
    for (i, b) in blocks.iter().enumerate() {
        stops.extend(b.segs.iter().enumerate().filter(|(_, s)| seen.insert(s.id)).map(|(j, _)| (i, j)));
    }
    let hit = |k| ui.input_mut(|i| i.consume_key(Modifiers::NONE, k));
    let id_of = |s: (usize, usize)| blocks.get(s.0).and_then(|b| b.segs.get(s.1)).map(|s| s.id);
    let current = app.review.selected.and_then(id_of);
    let place = stops.iter().position(|s| id_of(*s) == current && current.is_some());
    let to = if hit(Key::ArrowRight) || hit(Key::ArrowDown) {
        Some(place.map_or(0, |p| (p + 1).min(stops.len().saturating_sub(1))))
    } else if hit(Key::ArrowLeft) || hit(Key::ArrowUp) {
        Some(place.map_or(0, |p| p.saturating_sub(1)))
    } else {
        None
    };
    if let Some(s) = to.and_then(|i| stops.get(i)) {
        app.review.selected = Some(*s);
        app.review.follow = true;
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

/// Keep, rework, cut: under the chosen sentence.
fn mark_bar(app: &mut App, ui: &Ui, blocks: &[Block]) {
    let Some((b, s)) = app.review.selected else { return };
    let Some(seg) = blocks.get(b).and_then(|b| b.segs.get(s)) else {
        app.review.selected = None;
        return;
    };
    let r = seg_rect(&blocks[b], seg);
    if std::mem::take(&mut app.review.follow) {
        ui.scroll_to_rect(r.expand(70.0), None);
    }
    if !r.intersects(ui.clip_rect()) {
        return;
    }
    // Below the whole paragraph, so it never covers what you are reading.
    let block = &blocks[b];
    let under = block.at.y + block.galley.size().y + if block.choice { 15.0 } else { 6.0 };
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
