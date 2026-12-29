//! Write: sentence cards on a dotted canvas.

use crate::app::{App, alive};
use crate::audio::Sound;
use crate::fonts;
use crate::model::{CARD_W, Doc, GAP_X, Id, Mark, split_sentences};
use crate::theme::{CARD_HUES, alpha};
use egui::text::{CCursor, CCursorRange};
use egui::{
    Align2, Color32, CursorIcon, Event, Key, Modifiers, PointerButton, Pos2, Rect, Sense, Shape, Stroke, StrokeKind,
    Ui, Vec2, pos2, vec2,
};
use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

const PAD: f32 = 14.0;
const HUES: u8 = CARD_HUES as u8;

pub struct State {
    pub pan: Vec2,
    pub zoom: f32,
    pub fit: bool,
    pub heights: HashMap<Id, f32>,
    pub rect: Rect,
    selected: BTreeSet<Id>,
    editing: Option<Id>,
    /// Put the keyboard in this card, with the cursor at a character.
    focus: Option<(Id, Option<usize>)>,
    /// The current card has not been changed since it was opened.
    untouched: bool,
    linking: Option<Id>,
    marquee: Option<Pos2>,
    glide: Option<Vec2>,
    reveal: Option<Id>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            pan: vec2(60.0, 60.0),
            zoom: 1.0,
            fit: true,
            heights: HashMap::new(),
            rect: Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 700.0)),
            selected: BTreeSet::new(),
            editing: None,
            focus: None,
            untouched: true,
            linking: None,
            marquee: None,
            glide: None,
            reveal: None,
        }
    }
}

impl State {
    pub fn to_screen(&self, p: [f32; 2]) -> Pos2 {
        self.rect.min + self.pan + vec2(p[0], p[1]) * self.zoom
    }

    fn to_world(&self, p: Pos2) -> [f32; 2] {
        ((p - self.rect.min - self.pan) / self.zoom).into()
    }

    pub fn card_rect(&self, doc: &Doc, id: Id) -> Rect {
        let h = self.heights.get(&id).copied().unwrap_or(80.0);
        Rect::from_min_size(self.to_screen(doc.nodes[&id].pos), vec2(CARD_W, h) * self.zoom)
    }

    pub fn current(&self) -> Option<Id> {
        self.editing.or_else(|| self.selected.iter().next().copied())
    }

    pub fn select(&mut self, id: Id) {
        self.selected = [id].into();
        self.reveal = Some(id);
    }

    pub fn edit(&mut self, doc: &mut Doc, id: Id, at: Option<usize>) {
        if self.editing != Some(id) {
            self.stop_editing(doc);
        }
        if doc.nodes.contains_key(&id) {
            self.editing = Some(id);
            self.focus = Some((id, at));
            self.untouched = true;
            self.select(id);
        }
    }

    /// Leaves the open card. A card with nothing in it goes away.
    pub fn stop_editing(&mut self, doc: &mut Doc) {
        if let Some(id) = self.editing.take()
            && doc.nodes.get(&id).is_some_and(|n| n.text.trim().is_empty())
        {
            doc.remove(id, false);
            self.selected.remove(&id);
        }
    }

    pub fn forget_missing(&mut self, doc: &Doc) {
        self.selected = alive(doc, &self.selected);
        self.editing = self.editing.filter(|i| doc.nodes.contains_key(i));
        self.linking = None;
    }

    fn height(&self, id: Id) -> f32 {
        self.heights.get(&id).copied().unwrap_or(80.0)
    }
}

pub fn show(app: &mut App, ui: &mut Ui) {
    let rect = ui.max_rect();
    app.canvas.rect = rect;
    ui.set_clip_rect(rect);
    app.paint_paper(ui.painter(), rect);

    let bg = ui.interact(rect, ui.scope_id().with("canvas"), Sense::click_and_drag());
    navigate(app, ui, &bg);
    measure(app, ui);
    if std::mem::take(&mut app.canvas.fit) {
        fit(app);
    }
    glide(app, ui);
    dots(app, ui);

    if app.canvas.editing.is_some() {
        editing_keys(app, ui);
    } else if !ui.ctx().egui_wants_keyboard_input() {
        canvas_keys(app, ui);
    }
    if bg.double_clicked()
        && let Some(p) = bg.interact_pointer_pos()
    {
        app.canvas.stop_editing(&mut app.doc);
        app.checkpoint();
        let at = app.canvas.to_world(p);
        let color = app.groups().len() as u8 % HUES;
        let id = app.doc.add("", [at[0] - 20.0, at[1] - 24.0], color);
        app.canvas.edit(&mut app.doc, id, None);
    } else if bg.clicked() {
        app.canvas.stop_editing(&mut app.doc);
        app.canvas.selected.clear();
        app.touch();
    }

    measure(app, ui);
    let t = app.progress(ui.ctx());
    links(app, ui, t);
    labels(app, ui, t);
    cards(app, ui, t);
    marquee(app, ui, &bg);

    if app.doc.nodes.is_empty() {
        let p = ui.painter();
        p.text(
            rect.center() - vec2(0.0, 14.0),
            Align2::CENTER_CENTER,
            "Start with any sentence.",
            fonts::italic(26.0),
            app.theme.text,
        );
        let hint = "Double-click to write one, or paste something in to break it apart.";
        p.text(
            rect.center() + vec2(0.0, 20.0),
            Align2::CENTER_CENTER,
            hint,
            egui::FontId::proportional(15.0),
            app.theme.muted,
        );
    }
}

fn navigate(app: &mut App, ui: &Ui, bg: &egui::Response) {
    let shift = ui.input(|i| i.modifiers.shift);
    let c = &mut app.canvas;
    if bg.drag_started_by(PointerButton::Primary) && shift {
        c.marquee = bg.interact_pointer_pos();
    }
    if bg.dragged() && c.marquee.is_none() {
        c.pan += bg.drag_delta();
        c.glide = None;
        ui.set_cursor_icon(CursorIcon::Grabbing);
    }
    if ui.rect_contains_pointer(c.rect) {
        let (scroll, zoom, at) = ui.input(|i| (i.smooth_scroll_delta(), i.zoom_delta(), i.pointer.hover_pos()));
        if zoom != 1.0
            && let Some(at) = at
        {
            let new = (c.zoom * zoom).clamp(0.2, 2.5);
            let anchor = at - c.rect.min;
            c.pan = anchor - (anchor - c.pan) * (new / c.zoom);
            c.zoom = new;
            c.glide = None;
        } else if scroll != Vec2::ZERO {
            c.pan += scroll;
            c.glide = None;
        }
    }
}

fn fit(app: &mut App) {
    let c = &mut app.canvas;
    let mut all = Rect::NOTHING;
    for (id, n) in &app.doc.nodes {
        all = all.union(Rect::from_min_size(Pos2::from(n.pos), vec2(CARD_W, c.height(*id))));
    }
    if all.is_positive() {
        let room = c.rect.size() - vec2(120.0, 110.0);
        c.zoom = (room.x / all.width()).min(room.y / all.height()).clamp(0.2, 1.0);
        c.pan = c.rect.size() / 2.0 - all.center().to_vec2() * c.zoom;
        c.glide = None;
        c.reveal = None;
    }
}

/// Eases the view over when the card in hand is off the edge.
fn glide(app: &mut App, ui: &Ui) {
    let motion = app.settings.motion;
    let c = &mut app.canvas;
    if let Some(id) = c.reveal.take()
        && app.doc.nodes.contains_key(&id)
    {
        let r = c.card_rect(&app.doc, id);
        let safe = c.rect.shrink2(vec2(24.0, 40.0));
        let push = |lo: f32, hi: f32, a: f32, b: f32| {
            if a < lo {
                lo - a
            } else if b > hi {
                (hi - b).max(lo - a)
            } else {
                0.0
            }
        };
        let d = vec2(
            push(safe.left(), safe.right(), r.left(), r.right()),
            push(safe.top(), safe.bottom(), r.top(), r.bottom()),
        );
        if d != Vec2::ZERO {
            c.glide = Some(c.pan + d);
        }
    }
    if let Some(to) = c.glide {
        let k = if motion { 1.0 - (-18.0 * ui.input(|i| i.stable_dt.min(0.05))).exp() } else { 1.0 };
        c.pan += (to - c.pan) * k;
        if (to - c.pan).length() < 0.5 {
            c.pan = to;
            c.glide = None;
        }
        ui.ctx().request_repaint();
    }
}

fn dots(app: &App, ui: &Ui) {
    let c = &app.canvas;
    let mut step = 26.0 * c.zoom;
    while step < 18.0 {
        step *= 2.0;
    }
    let half = (0.95 * c.zoom.sqrt()).clamp(0.75, 1.4);
    let color = alpha(app.theme.text, if app.theme.dark { 0.20 } else { 0.27 });
    let mut mesh = egui::Mesh::default();
    let first = vec2(c.pan.x.rem_euclid(step), c.pan.y.rem_euclid(step));
    let (cols, rows) = ((c.rect.width() / step) as usize + 1, (c.rect.height() / step) as usize + 1);
    mesh.reserve_vertices(cols * rows * 4);
    mesh.reserve_triangles(cols * rows * 2);
    for y in 0..rows {
        for x in 0..cols {
            let at = c.rect.min + first + vec2(x as f32, y as f32) * step;
            mesh.add_colored_rect(Rect::from_center_size(at, Vec2::splat(half * 2.0)), color);
        }
    }
    ui.painter().add(Shape::mesh(mesh));
}

fn galley(app: &App, ui: &Ui, id: Id) -> Arc<egui::Galley> {
    let z = app.canvas.zoom;
    let job = app.text_job(&app.doc.nodes[&id], app.settings.font_size * z, (CARD_W - 2.0 * PAD) * z);
    ui.painter().layout_job(job)
}

fn measure(app: &mut App, ui: &Ui) {
    let z = app.canvas.zoom;
    let line = (app.settings.font_size * z * 1.48).round();
    let heights =
        app.doc.nodes.keys().map(|&id| (id, galley(app, ui, id).size().y.max(line) / z + 2.0 * PAD)).collect();
    app.canvas.heights = heights;
}

/// Where a card is drawn: its place, or on its way there from the paragraph.
fn drawn_rect(app: &App, id: Id, t: f32) -> Rect {
    let home = app.canvas.card_rect(&app.doc, id);
    match app.sentence_rects.get(&id) {
        Some(from) if t < 1.0 => home.translate((from.min - home.min) * (1.0 - spring(t))),
        _ => home,
    }
}

/// Fast out, a little past, then settles.
pub fn spring(t: f32) -> f32 {
    let u = t - 1.0;
    1.0 + 2.2 * u * u * u + 1.2 * u * u
}

fn curve(a: Pos2, b: Pos2) -> [Pos2; 4] {
    let bend = ((b.y - a.y).abs() * 0.5).clamp(18.0, 90.0) + if b.y < a.y { 40.0 } else { 0.0 };
    [a, a + vec2(0.0, bend), b - vec2(0.0, bend), b]
}

fn wire(ui: &Ui, pts: [Pos2; 4], stroke: Stroke) {
    ui.painter().add(egui::epaint::CubicBezierShape::from_points_stroke(pts, false, Color32::TRANSPARENT, stroke));
    let tip = pts[3];
    let s = 4.0 + stroke.width;
    ui.painter().add(Shape::convex_polygon(
        vec![tip, tip + vec2(-s, -s * 1.3), tip + vec2(s, -s * 1.3)],
        stroke.color,
        Stroke::NONE,
    ));
}

fn links(app: &mut App, ui: &mut Ui, t: f32) {
    let mut cut = None;
    let th = app.theme.clone();
    let pointer = ui.input(|i| i.pointer.hover_pos());
    let color = alpha(crate::theme::mix(th.outline, th.text, if th.dark { 0.6 } else { 0.0 }), 0.75 * t);
    for &(a, b) in &app.doc.links {
        let (Some(_), Some(_)) = (app.doc.nodes.get(&a), app.doc.nodes.get(&b)) else { continue };
        let pts = curve(drawn_rect(app, a, t).center_bottom(), drawn_rect(app, b, t).center_top());
        if !Rect::from_points(&pts).expand(8.0).intersects(app.canvas.rect) {
            continue;
        }
        wire(ui, pts, Stroke::new(1.4, color));
        let mid = pos2(
            (pts[0].x + 3.0 * pts[1].x + 3.0 * pts[2].x + pts[3].x) / 8.0,
            (pts[0].y + 3.0 * pts[1].y + 3.0 * pts[2].y + pts[3].y) / 8.0,
        );
        let r = ui.interact(
            Rect::from_center_size(mid, Vec2::splat(20.0)),
            ui.scope_id().with(("link", a, b)),
            Sense::click(),
        );
        if r.hovered() || pointer.is_some_and(|p| p.distance(mid) < 34.0) && app.canvas.linking.is_none() {
            let hot = r.hovered();
            let s = if hot { 8.0 } else { 5.0 };
            ui.painter().circle(mid, s, if hot { th.red } else { th.panel }, Stroke::new(1.0, th.outline));
            if hot {
                let x = 3.0;
                let ink = Stroke::new(1.6, if th.dark { th.outline } else { Color32::WHITE });
                ui.painter().line_segment([mid - vec2(x, x), mid + vec2(x, x)], ink);
                ui.painter().line_segment([mid - vec2(x, -x), mid + vec2(x, -x)], ink);
            }
        }
        if r.on_hover_cursor(CursorIcon::PointingHand).clicked() {
            cut = Some((a, b));
        }
    }
    if let Some((a, b)) = cut {
        app.checkpoint();
        app.doc.unlink(a, b);
        app.play(Sound::Tick);
    }
}

/// "¶ 2 · 3 versions" above each paragraph. Dragging it moves the lot.
fn labels(app: &mut App, ui: &mut Ui, t: f32) {
    let groups = app.groups();
    let mut n = 0;
    for g in groups.iter().filter(|g| !g.loose) {
        n += 1;
        let Some(&root) = g.paths.first().and_then(|p| p.first()) else { continue };
        if !app.doc.nodes.contains_key(&root) {
            continue;
        }
        let r = drawn_rect(app, root, t);
        let text = match g.paths.len() {
            1 => format!("¶ {n}"),
            _ if g.truncated => format!("¶ {n} · more than {} versions", g.paths.len()),
            v => format!("¶ {n} · {v} versions"),
        };
        let size = (14.0 * app.canvas.zoom).clamp(10.0, 18.0);
        let gal = ui.painter().layout_no_wrap(text, fonts::italic(size), app.theme.muted);
        let at = r.left_top() - vec2(-2.0, gal.size().y + 5.0);
        let resp = ui.interact(
            Rect::from_min_size(at, gal.size()).expand(4.0),
            ui.scope_id().with(("para", root)),
            Sense::drag(),
        );
        let resp = resp.on_hover_cursor(CursorIcon::Grab);
        let color = if resp.hovered() { app.theme.text } else { app.theme.muted };
        ui.painter().galley_with_override_text_color(at, gal, color);
        if resp.drag_started() {
            app.checkpoint();
            app.canvas.selected = g.nodes.clone();
        }
        if resp.dragged() {
            shift(app, &g.nodes, resp.drag_delta());
        }
    }
}

fn shift(app: &mut App, ids: &BTreeSet<Id>, by: Vec2) {
    let by = by / app.canvas.zoom;
    for id in ids {
        if let Some(n) = app.doc.nodes.get_mut(id) {
            n.pos = [n.pos[0] + by.x, n.pos[1] + by.y];
        }
    }
    app.touch();
}

enum Act {
    Edit(Id, usize),
    Toggle(Id),
    Link(Id, Pos2),
    Next(Id),
    Color(Id, u8),
    Done(Id),
    Solo(Id),
    Variant(Id),
    Delete(Id),
}

fn cards(app: &mut App, ui: &mut Ui, t: f32) {
    let mut order: Vec<Id> = app.doc.nodes.keys().copied().collect();
    order.sort_by_key(|id| (app.canvas.editing == Some(*id), app.canvas.selected.contains(id)));
    let (th, z) = (app.theme.clone(), app.canvas.zoom);
    let pointer = ui.input(|i| i.pointer.hover_pos());
    let target = app.canvas.linking.and_then(|from| {
        let p = pointer?;
        order.iter().rev().copied().find(|&id| id != from && app.canvas.card_rect(&app.doc, id).expand(6.0).contains(p))
    });
    let mut act = None;

    for id in order {
        let r = drawn_rect(app, id, t);
        if !r.expand(20.0).intersects(app.canvas.rect) && app.canvas.editing != Some(id) {
            continue;
        }
        let resp = ui.interact(r, ui.scope_id().with(("card", id)), Sense::click_and_drag());
        let node = app.doc.nodes[&id].clone();
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Group, true, format!("Card: {}", node.text)));
        let gal = galley(app, ui, id);
        let inner = Rect::from_min_size(r.min + Vec2::splat(PAD * z), r.size() - Vec2::splat(2.0 * PAD * z));

        if resp.drag_started_by(PointerButton::Primary) {
            app.checkpoint();
            if !app.canvas.selected.contains(&id) {
                app.canvas.selected = [id].into();
            }
        }
        if resp.dragged_by(PointerButton::Primary) {
            shift(app, &app.canvas.selected.clone(), resp.drag_delta());
        }
        if resp.clicked() {
            act = Some(if ui.input(|i| i.modifiers.shift) {
                Act::Toggle(id)
            } else {
                let at = resp.interact_pointer_pos().map_or(usize::MAX, |p| gal.cursor_from_pos(p - inner.min).index.0);
                Act::Edit(id, at)
            });
        }
        resp.context_menu(|ui| {
            ui.set_min_width(170.0);
            ui.horizontal(|ui| {
                for i in 0..HUES {
                    let (r, c) = ui.allocate_exact_size(Vec2::splat(20.0), Sense::click());
                    let edge =
                        if node.color % HUES == i { Stroke::new(2.0, th.accent) } else { Stroke::new(1.0, th.outline) };
                    ui.painter().rect(r.shrink(1.0), 4.0, th.card(i), edge, StrokeKind::Middle);
                    if c.clicked() {
                        act = Some(Act::Color(id, i));
                        ui.close();
                    }
                }
            });
            let mut item = |ui: &mut Ui, on: bool, text: &str, a: Act| {
                if on && ui.button(text).clicked() {
                    act = Some(a);
                    ui.close();
                }
            };
            item(ui, true, "Add the next sentence", Act::Next(id));
            item(ui, true, "Try it another way", Act::Variant(id));
            item(ui, node.mark != Mark::None || !node.highlights.is_empty(), "Clear its marks", Act::Done(id));
            let alone = app.doc.parents(id).is_empty() && app.doc.children(id).is_empty();
            item(
                ui,
                alone,
                if node.solo { "Leave out of the text" } else { "Use as its own paragraph" },
                Act::Solo(id),
            );
            item(ui, true, "Move to the shelf", Act::Delete(id));
        });

        let mut p = ui.painter().clone();
        p.set_opacity((0.25 + t * 1.5).min(1.0));
        let selected = app.canvas.selected.contains(&id) || target == Some(id);
        app.paint_card(&p, r, th.card(node.color), z, selected);
        if app.canvas.editing == Some(id) {
            editor(app, ui, id, inner);
        } else {
            p.galley(inner.min, gal, th.text);
        }

        // What review said about this sentence. Clicking it off means done.
        let tag = match node.mark {
            Mark::Keep => Some(("keep", th.green)),
            Mark::Rework => Some(("rework", th.orange)),
            Mark::Cut => Some(("cut", th.red)),
            Mark::None if !node.highlights.is_empty() => Some(("look again", th.yellow)),
            Mark::None => None,
        };
        if let Some((word, color)) = tag {
            let ink = if crate::theme::contrast(Color32::BLACK, color) > 5.0 { Color32::BLACK } else { Color32::WHITE };
            let g = p.layout_no_wrap(word.into(), egui::FontId::proportional((12.0 * z).max(8.0)), ink);
            let size = g.size() + vec2(14.0, 4.0) * z;
            let tr = Rect::from_min_size(r.right_top() - vec2(size.x + 10.0 * z, size.y / 2.0), size);
            let c = ui.interact(tr, ui.scope_id().with(("tag", id)), Sense::click());
            p.rect(tr, 5.0 * z, color, Stroke::new(1.0, th.outline), StrokeKind::Middle);
            p.galley(tr.center() - g.size() / 2.0, g, ink);
            if c.on_hover_cursor(CursorIcon::PointingHand).on_hover_text("Done? Click to clear").clicked() {
                act = Some(Act::Done(id));
            }
        }

        // The dot underneath: drag it to link, click it to add what's next.
        // It always listens, so a quick flick away from it still counts.
        if app.canvas.linking.is_none_or(|l| l == id) {
            let c = ui.interact(
                Rect::from_center_size(r.center_bottom(), Vec2::splat(24.0)),
                ui.scope_id().with(("port", id)),
                Sense::click_and_drag(),
            );
            c.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Link from this card"));
            let hot = c.hovered() || c.dragged();
            if hot || pointer.is_some_and(|q| r.expand(16.0).contains(q)) {
                p.circle(
                    r.center_bottom(),
                    if hot { 7.5 } else { 5.5 },
                    if hot { th.accent } else { th.panel },
                    Stroke::new(1.0, th.outline),
                );
            }
            if c.drag_started() {
                app.canvas.stop_editing(&mut app.doc);
                app.canvas.linking = Some(id);
            }
            if let Some(q) = c.interact_pointer_pos().or(pointer) {
                if c.dragged() {
                    let end = target.map_or(q, |t| app.canvas.card_rect(&app.doc, t).center_top());
                    wire(ui, curve(r.center_bottom(), end), Stroke::new(2.0, th.accent));
                }
                if c.drag_stopped() {
                    act = Some(Act::Link(id, q));
                }
            }
            if c.on_hover_cursor(CursorIcon::Crosshair).clicked() {
                act = Some(Act::Next(id));
            }
        }
    }
    if let Some(a) = act {
        perform(app, ui, a, target);
    }
}

fn perform(app: &mut App, ui: &Ui, act: Act, target: Option<Id>) {
    match act {
        Act::Edit(id, at) => app.canvas.edit(&mut app.doc, id, Some(at)),
        Act::Toggle(id) => {
            app.canvas.stop_editing(&mut app.doc);
            if !app.canvas.selected.remove(&id) {
                app.canvas.selected.insert(id);
            }
        }
        Act::Link(from, at) => {
            app.canvas.linking = None;
            app.checkpoint();
            if let Some(to) = target {
                if app.doc.link(from, to) {
                    app.play(Sound::Tick);
                } else if app.doc.reaches(to, from) {
                    app.say(ui.ctx(), "That would go round in a circle", false);
                }
            } else {
                let w = app.canvas.to_world(at);
                let color = app.doc.nodes[&from].color;
                let id = app.doc.add("", [w[0] - CARD_W / 2.0, w[1]], color);
                app.doc.link(from, id);
                app.canvas.edit(&mut app.doc, id, None);
            }
        }
        Act::Next(id) => {
            app.checkpoint();
            let kids = app.doc.children(id);
            let new = match kids.last() {
                Some(&k) => {
                    let v = app.doc.add_variant(k, HUES);
                    // Only branch from the card that was clicked.
                    app.doc.links.retain(|l| l.1 != v || l.0 == id);
                    v
                }
                None => app.doc.insert_after(id, "", app.canvas.height(id)),
            };
            app.canvas.edit(&mut app.doc, new, None);
        }
        Act::Variant(id) => {
            app.checkpoint();
            let v = app.doc.add_variant(id, HUES);
            app.canvas.edit(&mut app.doc, v, None);
        }
        Act::Color(id, c) => {
            app.checkpoint();
            let ids = if app.canvas.selected.contains(&id) { app.canvas.selected.clone() } else { [id].into() };
            for i in ids {
                app.doc.nodes.get_mut(&i).unwrap().color = c;
            }
        }
        Act::Done(id) => {
            app.checkpoint();
            let n = app.doc.nodes.get_mut(&id).unwrap();
            n.mark = Mark::None;
            n.highlights.clear();
        }
        Act::Solo(id) => {
            app.checkpoint();
            app.doc.nodes.get_mut(&id).unwrap().solo ^= true;
        }
        Act::Delete(id) => {
            app.canvas.stop_editing(&mut app.doc);
            app.checkpoint();
            app.doc.remove(id, true);
        }
    }
    app.canvas.forget_missing(&app.doc);
    app.touch();
}

fn edit_id(id: Id) -> egui::Id {
    egui::Id::unique(("sentence", id))
}

fn editor(app: &mut App, ui: &mut Ui, id: Id, at: Rect) {
    let eid = edit_id(id);
    let before = app.doc.nodes[&id].clone();
    let mut text = before.text.clone();
    // A click takes the keyboard away from everything it didn't land on, in the
    // same frame. This card was opened by that click, so wait until it's over.
    let clicking = ui.input(|i| i.pointer.any_pressed() || i.pointer.any_released());
    if clicking {
        ui.ctx().request_repaint();
    }
    if let Some((_, cursor)) = app.canvas.focus.take_if(|f| f.0 == id && !clicking) {
        let len = text.chars().count();
        let mut s = egui::TextEdit::load_state(ui.ctx(), eid).unwrap_or_default();
        s.cursor.set_char_range(Some(CCursorRange::one(CCursor::new(cursor.unwrap_or(len).min(len)))));
        egui::TextEdit::store_state(ui.ctx(), eid, s);
        ui.memory_mut(|m| m.request_focus(eid));
    }
    let size = app.settings.font_size * app.canvas.zoom;
    let shared: &App = app;
    let mut layouter = |ui: &Ui, buf: &dyn egui::TextBuffer, wrap: f32| {
        let mut n = before.clone();
        n.set_text(buf.as_str().into());
        ui.fonts_mut(|f| f.layout_job(shared.text_job(&n, size, wrap)))
    };
    let hint = egui::RichText::new("Say it however it comes out").font(fonts::italic(size)).color(shared.theme.muted);
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(at));
    let out = egui::TextEdit::multiline(&mut text)
        .id(eid)
        .frame(egui::Frame::NONE)
        .margin(egui::Margin::ZERO)
        .desired_width(at.width())
        .desired_rows(1)
        .return_key(None)
        .lock_focus(true)
        .hint_text(hint)
        .layouter(&mut layouter)
        .show(&mut child);
    if out.response.response.changed() && text != before.text {
        if std::mem::take(&mut app.canvas.untouched) {
            app.checkpoint();
        }
        app.doc.nodes.get_mut(&id).unwrap().set_text(text);
        app.canvas.reveal = Some(id);
        app.touch();
    }
}

fn cursor(ui: &Ui, id: Id) -> Option<std::ops::Range<usize>> {
    let r = egui::TextEdit::load_state(ui.ctx(), edit_id(id))?.cursor.char_range()?.as_sorted_char_range();
    Some(r.start.0..r.end.0)
}

fn editing_keys(app: &mut App, ui: &Ui) {
    let Some(id) = app.canvas.editing else { return };
    // A menu or search box may have the keyboard while a card is still open.
    if app.canvas.focus.is_none() && !ui.memory(|m| m.has_focus(edit_id(id))) {
        return;
    }
    let hit = |m, k| ui.input_mut(|i| i.consume_key(m, k));
    let text = app.doc.nodes[&id].text.clone();
    let (blank, len) = (text.trim().is_empty(), text.chars().count());
    let h = app.canvas.height(id);
    if hit(Modifiers::SHIFT, Key::Enter) {
        if !blank {
            app.checkpoint();
            let v = app.doc.add_variant(id, HUES);
            app.canvas.edit(&mut app.doc, v, None);
        }
    } else if hit(Modifiers::NONE, Key::Enter) {
        app.checkpoint();
        if blank {
            new_paragraph(app, id);
        } else {
            let at = cursor(ui, id).map_or(len, |c| c.end);
            let new = if at == 0 { app.doc.insert_after(id, "", h) } else { app.doc.split(id, at, h) };
            app.canvas.edit(&mut app.doc, new, Some(0));
        }
    } else if hit(Modifiers::SHIFT, Key::Tab) {
        if let Some(&p) = app.doc.parents(id).first() {
            app.canvas.edit(&mut app.doc, p, None);
        }
    } else if hit(Modifiers::NONE, Key::Tab) {
        if let Some(&c) = app.doc.children(id).first() {
            app.canvas.edit(&mut app.doc, c, None);
        }
    } else if hit(Modifiers::NONE, Key::Escape) {
        app.canvas.stop_editing(&mut app.doc);
        ui.memory_mut(|m| m.surrender_focus(edit_id(id)));
        app.touch();
    } else if text.is_empty() && hit(Modifiers::NONE, Key::Backspace) {
        let parent = app.doc.parents(id).first().copied();
        app.canvas.stop_editing(&mut app.doc);
        if let Some(p) = parent {
            app.canvas.edit(&mut app.doc, p, None);
        }
        app.touch();
    } else if let Some(pasted) = take_paste(ui, |s| s.trim().contains('\n') || split_sentences(s).len() > 1) {
        app.checkpoint();
        if blank && app.doc.parents(id).is_empty() && app.doc.children(id).is_empty() {
            let pos = app.doc.nodes[&id].pos;
            app.canvas.stop_editing(&mut app.doc);
            paste(app, ui, &pasted, pos);
        } else {
            let c = cursor(ui, id).unwrap_or(len..len);
            let b = |i| crate::model::byte_at(&text, i);
            let flat = pasted.split_whitespace().collect::<Vec<_>>().join(" ");
            let all = split_sentences(&format!("{}{flat}{}", &text[..b(c.start)], &text[b(c.end)..]));
            app.doc.nodes.get_mut(&id).unwrap().set_text(all.first().cloned().unwrap_or_default());
            let mut last = id;
            for s in &all[1.min(all.len())..] {
                last = app.doc.insert_after(last, s, 90.0);
            }
            app.canvas.edit(&mut app.doc, last, None);
        }
        app.touch();
    }
}

/// Enter on an empty card closes this paragraph and opens the next column.
fn new_paragraph(app: &mut App, id: Id) {
    let old = app.doc.nodes[&id].clone();
    let group = app.doc.groups().into_iter().find(|g| g.nodes.contains(&id)).map(|g| g.nodes).unwrap_or_default();
    if group.len() < 2 {
        return;
    }
    let top = group.iter().map(|i| app.doc.nodes[i].pos[1]).fold(f32::INFINITY, f32::min);
    app.canvas.stop_editing(&mut app.doc);
    let right = app.doc.nodes.values().map(|n| n.pos[0]).fold(old.pos[0], f32::max);
    let new = app.doc.add("", [right + CARD_W + GAP_X * 1.6, top], (old.color + 1) % HUES);
    app.canvas.edit(&mut app.doc, new, None);
}

fn take_paste(ui: &Ui, want: impl Fn(&str) -> bool) -> Option<String> {
    ui.input_mut(|i| {
        let at = i.events.iter().position(|e| matches!(e, Event::Paste(s) if want(s)))?;
        match i.events.remove(at) {
            Event::Paste(s) => Some(s),
            _ => None,
        }
    })
}

fn paste(app: &mut App, ui: &Ui, text: &str, at: [f32; 2]) {
    let ids = app.doc.import(text, at, HUES);
    app.canvas.selected = ids.iter().copied().collect();
    // The guessed heights are close; the measured ones line up properly.
    measure(app, ui);
    let mut y = at[1];
    let mut x = f32::NAN;
    for id in &ids {
        let h = app.canvas.height(*id);
        let n = app.doc.nodes.get_mut(id).unwrap();
        if n.pos[0] != x {
            (x, y) = (n.pos[0], at[1]);
        }
        n.pos[1] = y;
        y += h + crate::model::GAP_Y;
    }
    app.canvas.fit = ids.len() > 1;
    app.play(Sound::Tick);
    app.touch();
}

fn canvas_keys(app: &mut App, ui: &Ui) {
    let hit = |m, k| ui.input_mut(|i| i.consume_key(m, k));
    if !app.canvas.selected.is_empty() {
        if hit(Modifiers::NONE, Key::Delete) || hit(Modifiers::NONE, Key::Backspace) {
            app.checkpoint();
            let n = app.canvas.selected.len();
            for id in std::mem::take(&mut app.canvas.selected) {
                app.doc.remove(id, true);
            }
            if n > 1 {
                app.say(ui.ctx(), format!("{n} sentences moved to the shelf"), true);
            }
        } else if hit(Modifiers::NONE, Key::Enter) {
            let id = *app.canvas.selected.iter().next().unwrap();
            app.canvas.edit(&mut app.doc, id, None);
        } else if hit(Modifiers::NONE, Key::Escape) {
            app.canvas.selected.clear();
        } else if ui.input(|i| i.events.contains(&Event::Copy)) {
            let ids = &app.canvas.selected;
            let mut all: Vec<Id> = Vec::new();
            for id in app.doc.groups().iter().flat_map(|g| g.paths.iter().flatten()) {
                if ids.contains(id) && !all.contains(id) {
                    all.push(*id);
                }
            }
            let text: Vec<&str> = all.iter().map(|i| app.doc.nodes[i].text.trim()).collect();
            ui.ctx().copy_text(text.join(" "));
        }
    }
    if hit(Modifiers::COMMAND, Key::A) {
        app.canvas.selected = app.doc.nodes.keys().copied().collect();
    }
    if let Some(text) = take_paste(ui, |s| !s.trim().is_empty()) {
        app.checkpoint();
        let right = app.doc.nodes.values().map(|n| n.pos[0] + CARD_W + GAP_X * 1.6).fold(f32::NEG_INFINITY, f32::max);
        let top = app.doc.nodes.values().map(|n| n.pos[1]).fold(f32::INFINITY, f32::min);
        paste(app, ui, &text, if right.is_finite() { [right, top] } else { [0.0, 0.0] });
    }
}

fn marquee(app: &mut App, ui: &Ui, bg: &egui::Response) {
    let Some(from) = app.canvas.marquee else { return };
    let Some(to) = ui.input(|i| i.pointer.latest_pos()) else { return };
    let r = Rect::from_two_pos(from, to);
    let t = &app.theme;
    ui.painter().rect(r, 3.0, alpha(t.accent, 0.12), Stroke::new(1.0, t.accent), StrokeKind::Middle);
    app.canvas.selected =
        app.doc.nodes.keys().copied().filter(|&i| app.canvas.card_rect(&app.doc, i).intersects(r)).collect();
    if bg.drag_stopped() || !ui.input(|i| i.pointer.any_down()) {
        app.canvas.marquee = None;
    }
}
