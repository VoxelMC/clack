//! The dotted canvas: sentence cards, and paragraphs clicked out of them.

use crate::app::{App, alive};
use crate::audio::Sound;
use crate::fonts;
use crate::layout;
use crate::model::{Doc, GAP_X, Id, Mark, Slab, restack, split_sentences};
use crate::review::{self, Sheet};
use crate::theme::{CARD_HUES, alpha, mix, paint_grain};
use egui::text::{CCursor, CCursorRange};
use egui::{
    Align2, Color32, Context, CursorIcon, Event, Key, Modifiers, MouseWheelSource, MouseWheelUnit, PointerButton, Pos2,
    Rect, Sense, Shape, Stroke, StrokeKind, Ui, Vec2, pos2, vec2,
};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;

pub const PAD: f32 = 14.0;
const HUES: u8 = CARD_HUES as u8;

pub struct State {
    pub pan: Vec2,
    pub zoom: f32,
    pub fit: bool,
    pub heights: HashMap<Id, f32>,
    /// How tall clicked paragraphs are, by first sentence.
    sheet_heights: HashMap<Id, f32>,
    /// The width that these heights are for.
    measured: f32,
    fitted: Option<Fitted>,
    pub rect: Rect,
    selected: BTreeSet<Id>,
    editing: Option<Id>,
    /// Put the keyboard in this card, with the cursor at a character.
    focus: Option<(Id, Option<usize>)>,
    /// The current card has not been changed since it was opened.
    untouched: bool,
    linking: Option<Id>,
    /// Zoom that the mouse wheel still has to do, as a power of e.
    zooming: f32,
    /// The last scroll came from a mouse wheel, not from fingers.
    wheel: bool,
    /// Empty cards linked by hand. They wait for their words.
    placed: BTreeSet<Id>,
    /// Close the open card once this frame is drawn.
    leave: bool,
    /// An empty card went away, so anything worked out from the document is old.
    pub dropped: bool,
    /// Where the selection box began, and what was selected before it.
    marquee: Option<(Pos2, BTreeSet<Id>)>,
    panning: bool,
    glide: Option<Vec2>,
    reveal: Option<Id>,
    /// Somewhere on screen to ease over to.
    show: Option<Rect>,
    /// A sentence to go to, once it is known where it is drawn.
    pub seek: Option<Id>,
    /// Chosen from a paragraph's menu or buttons, by its first sentence.
    pub para: Option<(Id, Para)>,
    /// A sentence in the clicked paragraph last touched.
    pub sheet: Option<Id>,
}

/// The layout from before the width was changed. Trying out widths starts from
/// it each time, so going back to a width brings its layout back.
struct Fitted {
    width: f32,
    pos: BTreeMap<Id, [f32; 2]>,
    heights: HashMap<Id, f32>,
    sheet_heights: HashMap<Id, f32>,
    clicked: BTreeSet<Id>,
    /// Where things went. If they are elsewhere now, this is out of date.
    result: BTreeMap<Id, [f32; 2]>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            pan: vec2(60.0, 60.0),
            zoom: 1.0,
            fit: true,
            heights: HashMap::new(),
            sheet_heights: HashMap::new(),
            measured: 0.0,
            fitted: None,
            rect: Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 700.0)),
            selected: BTreeSet::new(),
            editing: None,
            focus: None,
            untouched: true,
            linking: None,
            zooming: 0.0,
            wheel: false,
            placed: BTreeSet::new(),
            leave: false,
            dropped: false,
            marquee: None,
            panning: false,
            glide: None,
            reveal: None,
            show: None,
            seek: None,
            para: None,
            sheet: None,
        }
    }
}

impl State {
    pub fn to_screen(&self, p: [f32; 2]) -> Pos2 {
        self.rect.min + self.pan + vec2(p[0], p[1]) * self.zoom
    }

    pub fn to_world(&self, p: Pos2) -> [f32; 2] {
        ((p - self.rect.min - self.pan) / self.zoom).into()
    }

    pub fn card_rect(&self, doc: &Doc, id: Id) -> Rect {
        let h = self.heights.get(&id).copied().unwrap_or(80.0);
        Rect::from_min_size(self.to_screen(doc.nodes[&id].pos), vec2(doc.width, h) * self.zoom)
    }

    pub fn current(&self) -> Option<Id> {
        self.editing.or_else(|| self.selected.iter().next().copied())
    }

    /// The paragraph in hand, by one of its sentences.
    pub fn here(&self) -> Option<Id> {
        self.current().or(self.sheet)
    }

    /// Zooms with whatever is at `at` staying there.
    pub fn zoom_to(&mut self, zoom: f32, at: Pos2) {
        let new = zoom.clamp(0.2, 2.5);
        let anchor = at - self.rect.min;
        self.pan = anchor - (anchor - self.pan) * (new / self.zoom);
        self.zoom = new;
        self.glide = None;
    }

    pub fn is_editing(&self) -> bool {
        self.editing.is_some()
    }

    /// No card is open or selected, so keys belong to the sheets.
    pub fn free(&self) -> bool {
        self.editing.is_none() && self.selected.is_empty()
    }

    pub fn pick_sheet(&mut self, id: Id) {
        self.leave = self.editing.is_some();
        self.selected.clear();
        self.sheet = Some(id);
    }

    /// Goes to a sentence, in a card or a clicked paragraph, close enough to read.
    pub fn seek(&mut self, doc: &Doc, id: Id) {
        let Some(n) = doc.nodes.get(&id) else { return };
        if self.zoom < 0.6 {
            self.zoom = 0.9;
            self.pan = self.rect.size() / 2.0 - vec2(n.pos[0] + doc.width / 2.0, n.pos[1]) * self.zoom;
            self.glide = None;
        }
        if doc.clicked.contains(&id) {
            self.pick_sheet(id);
            self.seek = Some(id);
        } else {
            self.select(id);
        }
    }

    pub fn bring(&mut self, r: Rect) {
        self.show = Some(r);
    }

    pub fn select(&mut self, id: Id) {
        self.sheet = None;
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

    /// Leaves the open card. With nothing in it, it goes away, unless it was
    /// linked by hand. Never call this while cards are being drawn: set `leave`.
    /// Goes on writing in the open card, if it's this one, after its text was
    /// changed from outside.
    pub fn back_to(&mut self, id: Id, at: usize) {
        if self.editing == Some(id) {
            self.focus = Some((id, Some(at)));
            self.untouched = true;
        }
    }

    pub fn stop_editing(&mut self, doc: &mut Doc) {
        self.leave = false;
        if let Some(id) = self.editing.take()
            && doc.nodes.get(&id).is_some_and(|n| n.text.trim().is_empty())
            && !self.placed.contains(&id)
        {
            doc.remove(id, false);
            self.selected.remove(&id);
            self.dropped = true;
        }
    }

    /// Leaves an empty card that is not wanted, linked or not.
    fn discard(&mut self, doc: &mut Doc, id: Id) {
        self.placed.remove(&id);
        self.stop_editing(doc);
    }

    pub fn forget_missing(&mut self, doc: &Doc) {
        self.selected = alive(doc, &self.selected).difference(&doc.clicked).copied().collect();
        self.editing = self.editing.filter(|i| doc.nodes.contains_key(i) && !doc.clicked.contains(i));
        self.sheet = self.sheet.filter(|i| doc.nodes.contains_key(i));
        self.linking = None;
    }

    pub fn height(&self, id: Id) -> f32 {
        self.heights.get(&id).copied().unwrap_or(80.0)
    }
}

pub fn show(app: &mut App, ui: &mut Ui) {
    let rect = ui.max_rect();
    app.canvas.rect = rect;
    ui.set_clip_rect(rect);
    app.paint_paper(ui.painter(), rect);

    let bg = ui.interact(rect, ui.scope_id().with("canvas"), Sense::click_and_drag());
    keep_width(app, ui);
    navigate(app, ui, &bg);
    measure(app, ui);
    if std::mem::take(&mut app.canvas.fit) {
        fit(app, ui.ctx());
    }
    glide(app, ui);
    dots(app, ui);

    copy_key(app, ui);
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
        app.play(Sound::Add);
    } else if bg.clicked() {
        app.canvas.stop_editing(&mut app.doc);
        app.canvas.selected.clear();
        app.canvas.sheet = None;
        app.review.selected = None;
        app.touch();
    }

    measure(app, ui);
    let sheets = sheets(app, ui.ctx());
    app.canvas.sheet_heights = sheets.iter().map(|s| (s.root, s.rect.height() / app.canvas.zoom)).collect();
    links(app, ui, &sheets);
    bars(app, ui, &sheets);
    review::show(app, ui, &sheets);
    cards(app, ui, &sheets);
    flying(app, ui);
    marquee(app, ui, &bg);
    if app.canvas.panning && ui.input(|i| i.pointer.is_decidedly_dragging()) {
        ui.set_cursor_icon(CursorIcon::Grabbing);
    }
    if let Some((root, what)) = app.canvas.para.take() {
        whole(app, ui.ctx(), root, what);
    }
    if app.canvas.leave {
        app.canvas.stop_editing(&mut app.doc);
        ui.ctx().request_repaint();
    }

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

/// Takes in what the mouse wheel did. Each notch is a clear step, however
/// little or much the system makes of it.
fn turn_wheel(c: &mut State, ui: &Ui) {
    const NOTCH: f32 = 0.15;
    // A Mac calls a slow notch a tenth of a line. Elsewhere, small steps are
    // from wheels that turn smoothly.
    let least = if ui.ctx().os().is_mac() { 1.0 } else { 0.0 };
    ui.input(|i| {
        for e in &i.events {
            let Event::MouseWheel { unit, delta, source, modifiers, .. } = e else { continue };
            c.wheel = match source {
                MouseWheelSource::Wheel => true,
                MouseWheelSource::Trackpad | MouseWheelSource::Momentum => false,
                MouseWheelSource::Unknown => *unit != MouseWheelUnit::Point,
            };
            // With Command it zooms already, and with Shift it goes sideways.
            if c.wheel && delta.y != 0.0 && !modifiers.command && !modifiers.shift {
                c.zooming += delta.y.signum() * delta.y.abs().clamp(least, 3.0) * NOTCH;
            }
        }
    });
}

fn navigate(app: &mut App, ui: &Ui, bg: &egui::Response) {
    if bg.drag_started_by(PointerButton::Primary)
        && let Some(from) = ui.input(|i| i.pointer.press_origin())
    {
        app.canvas.stop_editing(&mut app.doc);
        app.touch();
        app.canvas.sheet = None;
        app.review.selected = None;
        let keep = if ui.input(|i| i.modifiers.shift) { app.canvas.selected.clone() } else { BTreeSet::new() };
        app.canvas.marquee = Some((from, keep));
    }
    // The right button pans from anywhere, cards included. A press that stays
    // put is still a click, which opens a menu. Leave the menus' own alone.
    let grips = [PointerButton::Secondary, PointerButton::Middle];
    let (pressed, held, moving, at, by) = ui.input(|i| {
        let p = &i.pointer;
        let pressed = grips.iter().any(|b| p.button_pressed(*b));
        let held = grips.iter().any(|b| p.button_down(*b));
        (pressed, held, p.is_decidedly_dragging(), p.interact_pos(), p.delta())
    });
    let c = &mut app.canvas;
    if pressed {
        c.panning = at.is_some_and(|p| c.rect.contains(p) && ui.ctx().layer_id_at(p) == Some(ui.layer_id()));
    }
    c.panning &= held;
    if c.panning && moving {
        c.pan += by;
        c.glide = None;
    }
    if ui.rect_contains_pointer(c.rect) {
        let (mut scroll, mut zoom, at) = ui.input(|i| (i.smooth_scroll_delta(), i.zoom_delta(), i.pointer.hover_pos()));
        turn_wheel(c, ui);
        if c.wheel {
            // Only sideways is left to move by: Shift, or a wheel that tilts.
            scroll.y = 0.0;
        }
        if c.zooming != 0.0 {
            let dt = ui.input(|i| i.stable_dt).min(0.05);
            let part = if app.settings.motion && c.zooming.abs() > 0.004 { 1.0 - (-18.0 * dt).exp() } else { 1.0 };
            let step = c.zooming * part;
            c.zooming -= step;
            zoom *= step.exp();
            ui.ctx().request_repaint();
        }
        if zoom != 1.0
            && let Some(at) = at
        {
            c.zoom_to(c.zoom * zoom, at);
        } else if scroll != Vec2::ZERO {
            c.pan += scroll;
            c.glide = None;
        }
    } else {
        c.zooming = 0.0;
    }
}

/// Every clicked paragraph, laid out where it is drawn right now.
fn sheets(app: &mut App, ctx: &Context) -> Vec<Sheet> {
    let groups = app.groups();
    let shown = groups.iter().filter(|g| !g.loose || app.doc.is_clicked(g)).enumerate();
    let mut all: Vec<Sheet> =
        shown.filter(|(_, g)| app.doc.is_clicked(g)).filter_map(|(i, g)| review::lay(app, ctx, g, i + 1)).collect();
    // Gliding out of another paragraph's way.
    for s in &mut all {
        if app.flight_from(s.root).is_none() {
            s.slide(app.flight(s.root).1);
        }
    }
    // The one in hand goes on top.
    all.sort_by_key(|s| app.canvas.sheet.is_some_and(|i| s.nodes.contains(&i)));
    all
}

/// How tall the bar on top of a paragraph is.
const BAR_H: f32 = 29.0;

/// What a paragraph covers on the canvas, in canvas units.
pub struct Body {
    nodes: BTreeSet<Id>,
    rects: Vec<Rect>,
}

impl Body {
    fn all(&self) -> Rect {
        self.rects.iter().fold(Rect::NOTHING, |a, r| a.union(*r))
    }

    fn hits(&self, o: &Body) -> bool {
        self.rects.iter().any(|a| o.rects.iter().any(|b| a.expand(26.0).intersects(*b)))
    }

    fn slide(&mut self, by: Vec2) {
        for r in &mut self.rects {
            *r = r.translate(by);
        }
    }
}

pub fn bodies(app: &mut App, ctx: &Context) -> Vec<Body> {
    let groups = app.groups();
    let c = &app.canvas;
    let world = |r: Rect| Rect::from_min_max(c.to_world(r.min).into(), c.to_world(r.max).into());
    let body = |g: &crate::model::Group| {
        let mut rects: Vec<Rect> = if app.doc.is_clicked(g) {
            review::lay(app, ctx, g, 0).map(|s| world(s.rect)).into_iter().collect()
        } else {
            g.nodes.iter().map(|id| world(c.card_rect(&app.doc, *id))).collect()
        };
        if let Some(top) = rects.iter_mut().min_by(|a, b| a.top().total_cmp(&b.top()))
            && !g.loose
        {
            top.min.y -= BAR_H;
        }
        Body { nodes: g.nodes.clone(), rects }
    };
    groups.iter().map(body).collect()
}

/// Eases the view over to all of one paragraph.
pub fn bring_paragraph(app: &mut App, ctx: &Context, id: Id) {
    if let Some(b) = bodies(app, ctx).iter().find(|b| b.nodes.contains(&id)) {
        let r = b.all();
        let c = &mut app.canvas;
        c.show = Some(Rect::from_min_max(c.to_screen(r.min.into()), c.to_screen(r.max.into())));
    }
}

/// A place to the right of everything, level with the top.
fn beside(app: &mut App, ctx: &Context) -> [f32; 2] {
    let right = bodies(app, ctx).iter().map(|b| b.all().right()).fold(f32::NEG_INFINITY, f32::max);
    let top = app.doc.nodes.values().map(|n| n.pos[1]).fold(f32::INFINITY, f32::min);
    if right.is_finite() { [right + GAP_X * 1.6, top] } else { [0.0, 0.0] }
}

/// Paragraphs change size when they click or clack. Moves the others out of
/// the way, leaving alone whatever wasn't touched.
/// What was side by side stays side by side, and what was stacked stays stacked.
pub fn make_room(app: &mut App, ctx: &Context, changed: &BTreeSet<Id>, before: &[Body]) {
    let middle = app.canvas.to_world(app.canvas.rect.center()).into();
    let is_changed = |b: &Body| b.nodes.iter().any(|n| changed.contains(n));
    let mut rest = bodies(app, ctx);
    let far = |b: &Body, from: Pos2| b.all().distance_to_pos(from);
    // Whatever changed nearest the middle of the view stays put.
    let Some(first) = (0..rest.len())
        .filter(|&i| is_changed(&rest[i]))
        .min_by(|&a, &b| far(&rest[a], middle).total_cmp(&far(&rest[b], middle)))
    else {
        return;
    };
    let anchor = rest.remove(first);
    let from = anchor.all().center();
    rest.sort_by(|a, b| far(a, from).total_cmp(&far(b, from)));
    let was = |b: &Body| before.iter().find(|o| !o.nodes.is_disjoint(&b.nodes)).unwrap_or(b).all();
    let mut placed = vec![(anchor, true)];
    for mut b in rest {
        let mut moved = is_changed(&b);
        let (mut total, mut way) = (Vec2::ZERO, None);
        // Always the same way, so it can't bounce between two neighbours.
        while let Some((pusher, _)) = placed.iter().find(|(p, m)| (*m || moved) && p.hits(&b)) {
            let (p, r) = (pusher.all().expand(GAP_X), b.all());
            let way = *way.get_or_insert_with(|| {
                let (p, r) = (was(pusher), was(&b));
                let apart = |a: egui::Rangef, b: egui::Rangef| (a.min - b.max).max(b.min - a.max);
                let stacked = apart(p.y_range(), r.y_range()) > apart(p.x_range(), r.x_range());
                let d = r.center() - p.center();
                if stacked { vec2(0.0, 1f32.copysign(d.y)) } else { vec2(1f32.copysign(d.x), 0.0) }
            });
            let by = vec2(
                if way.x > 0.0 { p.right() - r.left() } else { p.left() - r.right() },
                if way.y > 0.0 { p.bottom() - r.top() } else { p.top() - r.bottom() },
            ) * way.abs();
            b.slide(by);
            total += by;
            moved = true;
        }
        for id in b.nodes.iter().filter(|_| total != Vec2::ZERO) {
            let n = app.doc.nodes.get_mut(id).unwrap();
            n.pos = [n.pos[0] + total.x, n.pos[1] + total.y];
        }
        placed.push((b, moved));
    }
    app.touch();
}

fn fit(app: &mut App, ctx: &Context) {
    let mut all = bodies(app, ctx).iter().fold(Rect::NOTHING, |a, b| a.union(b.all()));
    let c = &mut app.canvas;
    for (id, n) in app.doc.nodes.iter().filter(|(id, _)| !app.doc.clicked.contains(id)) {
        all = all.union(Rect::from_min_size(Pos2::from(n.pos), vec2(app.doc.width, c.height(*id))));
    }
    if all.is_positive() {
        let room = c.rect.size() - vec2(120.0, 90.0);
        c.zoom = (room.x / all.width()).min(room.y / all.height()).clamp(0.2, 1.0);
        c.pan = c.rect.size() / 2.0 - all.center().to_vec2() * c.zoom;
        c.glide = None;
        c.reveal = None;
    }
}

/// Eases the view over when the card in hand is off the edge.
fn glide(app: &mut App, ui: &Ui) {
    let motion = app.settings.motion;
    // Keep clear of the find bar.
    let finding = app.finding();
    let top = if finding { 96.0 } else { 40.0 };
    let c = &mut app.canvas;
    let card = c.reveal.take().filter(|id| app.doc.nodes.contains_key(id)).map(|id| c.card_rect(&app.doc, id));
    if let Some(r) = c.show.take().or(card) {
        let mut safe = c.rect.shrink2(vec2(24.0, 40.0));
        safe.min.y = c.rect.top() + top;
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
            // Something found a long way off belongs in the middle, not the corner.
            c.glide = Some(c.pan + if finding { c.rect.center() - r.center() } else { d });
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
    let job = app.text_job(id, &app.doc.nodes[&id]);
    ui.fonts_mut(|f| layout::zoomed(f, job, z))
}

fn measure(app: &mut App, ui: &Ui) {
    let line = (app.settings.font_size * 1.48).round();
    let tall = |id: &Id, n| ui.fonts_mut(|f| layout::height(f, app.text_job(*id, n))).max(line) + 2.0 * PAD;
    let heights = app.doc.nodes.iter().map(|(id, n)| (*id, tall(id, n))).collect();
    app.canvas.heights = heights;
    app.canvas.measured = app.doc.width;
}

/// Makes cards and paragraphs as wide as the settings say, which also follows
/// the font and its size. Everything keeps its place next to everything else.
fn keep_width(app: &mut App, ui: &Ui) {
    let ctx = ui.ctx();
    let zero = ctx.fonts_mut(|f| f.glyph_width(&fonts::text(app.settings.font_size), '0'));
    let width = (zero * app.settings.ch + 2.0 * PAD).round();
    if zero <= 0.0 || (app.doc.width - width).abs() < 0.5 {
        return;
    }
    let place = |d: &Doc| -> BTreeMap<Id, [f32; 2]> { d.nodes.iter().map(|(id, n)| (*id, n.pos)).collect() };
    let sheet_heights = |app: &mut App| -> HashMap<Id, f32> {
        let (groups, z) = (app.groups(), app.canvas.zoom);
        let clicked = groups.iter().filter(|g| app.doc.is_clicked(g));
        clicked.filter_map(|g| review::lay(app, ctx, g, 0)).map(|s| (s.root, s.rect.height() / z)).collect()
    };
    let now = place(&app.doc);
    let base = match app.canvas.fitted.take() {
        Some(f) if f.result == now && f.clicked == app.doc.clicked => f,
        _ => {
            if app.canvas.measured != app.doc.width {
                measure(app, ui);
                app.canvas.sheet_heights = sheet_heights(app);
            }
            Fitted {
                width: app.doc.width,
                pos: now,
                heights: app.canvas.heights.clone(),
                sheet_heights: app.canvas.sheet_heights.clone(),
                clicked: app.doc.clicked.clone(),
                result: BTreeMap::new(),
            }
        }
    };
    // Keep looking at the same part.
    let middle = app.canvas.to_world(app.canvas.rect.center())[0];
    let along = (middle - app.doc.left()) / app.doc.width;
    for (id, n) in &mut app.doc.nodes {
        n.pos = base.pos[id];
    }
    app.doc.width = base.width;
    app.doc.set_width(width);
    app.canvas.pan.x -= (app.doc.left() + along * width - middle) * app.canvas.zoom;
    app.canvas.glide = None;
    app.moved();
    measure(app, ui);
    let sheets = sheet_heights(app);
    app.canvas.sheet_heights.clone_from(&sheets);

    // Lines break elsewhere now, so everything is a different height. Hidden
    // cards line up among themselves, for when their paragraph is clacked.
    let groups = app.groups();
    let (doc, tall) = (&app.doc, &app.canvas.heights);
    let card = |id: Id, after: BTreeSet<usize>| Slab {
        top: doc.nodes[&id].pos[1],
        was: base.heights.get(&id).copied().unwrap_or(tall[&id]),
        now: tall[&id],
        left: doc.nodes[&id].pos[0],
        right: doc.nodes[&id].pos[0] + width,
        after,
    };
    let stack = |ids: &[Id]| -> Vec<Slab> {
        let at: HashMap<Id, usize> = ids.iter().enumerate().map(|(i, id)| (*id, i)).collect();
        let mut after = vec![BTreeSet::new(); ids.len()];
        for (a, b) in &doc.links {
            if let (Some(a), Some(b)) = (at.get(a), at.get(b)) {
                after[*b].insert(*a);
            }
        }
        ids.iter().zip(after).map(|(id, a)| card(*id, a)).collect()
    };
    let loose: Vec<Id> = doc.nodes.keys().copied().filter(|id| !doc.clicked.contains(id)).collect();
    let mut slabs = stack(&loose);
    let clicked: Vec<_> = groups.iter().filter(|g| doc.is_clicked(g)).collect();
    for g in &clicked {
        let root = g.paths[0][0];
        let edge = |i: usize| g.nodes.iter().map(move |id| doc.nodes[id].pos[i]);
        let (left, right) = (edge(0).fold(f32::INFINITY, f32::min), edge(0).fold(f32::NEG_INFINITY, f32::max));
        let left = (left + right) / 2.0;
        let now = sheets.get(&root).copied().unwrap_or(80.0);
        slabs.push(Slab {
            top: edge(1).fold(f32::INFINITY, f32::min),
            was: base.sheet_heights.get(&root).copied().unwrap_or(now),
            now,
            left,
            right: left + width,
            after: BTreeSet::new(),
        });
    }
    let tops = restack(&slabs);
    let mut go: Vec<(Id, f32)> = loose.iter().copied().zip(tops.iter().copied()).collect();
    for (g, top) in clicked.iter().zip(&tops[loose.len()..]) {
        let ids: Vec<Id> = g.nodes.iter().copied().collect();
        let inside = restack(&stack(&ids));
        let first = inside.iter().copied().fold(f32::INFINITY, f32::min);
        go.extend(ids.into_iter().zip(inside.into_iter().map(|y| y - first + top)));
    }
    for (id, y) in go {
        app.doc.nodes.get_mut(&id).unwrap().pos[1] = y;
    }
    app.moved();
    app.canvas.fitted = Some(Fitted { result: place(&app.doc), ..base });
}

/// Where a card is drawn: its place, or on its way there.
fn drawn_rect(app: &App, id: Id) -> Rect {
    app.canvas.card_rect(&app.doc, id).translate(app.flight(id).1)
}

/// Cards on their way into a paragraph.
fn flying(app: &App, ui: &Ui) {
    let z = app.canvas.zoom;
    for id in &app.doc.clicked {
        let (t, _) = app.flight(*id);
        let (Some(from), Some(to), Some(n)) = (app.flight_from(*id), app.sentence_rects.get(id), app.doc.nodes.get(id))
        else {
            continue;
        };
        let mut p = ui.painter().clone();
        p.set_opacity(1.0 - t * t);
        let at = app.canvas.to_screen(from);
        let r = Rect::from_min_size(at + (to.min - at) * spring(t), vec2(app.doc.width, app.canvas.height(*id)) * z);
        app.paint_card(&p, r, app.theme.card(n.color), z, false, false);
        p.galley(r.min + Vec2::splat(PAD * z), galley(app, ui, *id), app.theme.text);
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

fn along(c: &[Pos2; 4], t: f32) -> Pos2 {
    let u = 1.0 - t;
    let k = [u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t];
    c.iter().zip(k).fold(Pos2::ZERO, |p, (c, k)| p + c.to_vec2() * k)
}

/// Every so often along a link, close enough together to find cards by.
fn steps(path: &[[Pos2; 4]]) -> impl Iterator<Item = Pos2> + '_ {
    path.iter().flat_map(|c| (1..20).map(|i| along(c, i as f32 / 20.0)))
}

/// The way from the bottom of one card to the top of another. When cards in
/// between would hide it, it goes down beside them, on the nearer clear side.
fn route(a: Pos2, b: Pos2, cards: &[Rect], z: f32) -> Vec<[Pos2; 4]> {
    // Brushing past a corner is fine.
    const HIDDEN: usize = 3;
    let straight = vec![curve(a, b)];
    let hidden = |path: &[[Pos2; 4]]| steps(path).filter(|p| cards.iter().any(|r| r.contains(*p))).count();
    let mut best = (hidden(&straight), straight);
    if b.y <= a.y || best.0 < HIDDEN {
        return best.1;
    }
    let mut way = best.1.clone();
    let mut dodge = BTreeSet::new();
    for _ in 0..4 {
        for p in steps(&way) {
            dodge.extend((0..cards.len()).filter(|&i| cards[i].contains(p)));
        }
        let all = dodge.iter().fold(Rect::NOTHING, |all, &i| all.union(cards[i]));
        // Going around more cards takes it further out, so that two links
        // beside the same card stay apart.
        let gap = (16.0 + 7.0 * (dodge.len() - 1).min(3) as f32) * z;
        let (top, bottom) = (all.top().clamp(a.y, b.y), all.bottom().clamp(a.y, b.y));
        let ease = |a: Pos2, b: Pos2| {
            let bend = vec2(0.0, (b.y - a.y) * 0.5);
            [a, a + bend, b - bend, b]
        };
        let beside = |x: f32| {
            let (p, q) = (pos2(x, top), pos2(x, bottom));
            let path = vec![ease(a, p), [p, p.lerp(q, 1.0 / 3.0), p.lerp(q, 2.0 / 3.0), q], ease(q, b)];
            (hidden(&path), (x - a.x).abs() + (x - b.x).abs(), path)
        };
        let (right, left) = (beside(all.right() + gap), beside(all.left() - gap));
        // A little in favour of the right, so that it doesn't flicker between.
        let (n, _, path) = if (left.0, left.1 + 2.0) < (right.0, right.1) { left } else { right };
        way = path.clone();
        if n < best.0 {
            best = (n, path);
        }
        if n < HIDDEN {
            break;
        }
    }
    best.1
}

fn wire(ui: &Ui, path: &[[Pos2; 4]], stroke: Stroke) {
    for &c in path {
        ui.painter().add(egui::epaint::CubicBezierShape::from_points_stroke(c, false, Color32::TRANSPARENT, stroke));
    }
    let Some(tip) = path.last().map(|c| c[3]) else { return };
    let s = 4.0 + stroke.width;
    ui.painter().add(Shape::convex_polygon(
        vec![tip, tip + vec2(-s, -s * 1.3), tip + vec2(s, -s * 1.3)],
        stroke.color,
        Stroke::NONE,
    ));
}

fn links(app: &mut App, ui: &mut Ui, sheets: &[Sheet]) {
    let mut cut = None;
    let th = app.theme.clone();
    let pointer = ui.input(|i| i.pointer.hover_pos());
    let cards = app.doc.nodes.keys().filter(|id| !app.doc.clicked.contains(id)).map(|id| (*id, drawn_rect(app, *id)));
    let solid: Vec<(Id, Rect)> = cards.chain(sheets.iter().map(|s| (s.root, s.rect))).collect();
    for &(a, b) in &app.doc.links {
        let (Some(_), Some(_)) = (app.doc.nodes.get(&a), app.doc.nodes.get(&b)) else { continue };
        if app.doc.clicked.contains(&a) {
            continue;
        }
        let color = alpha(
            crate::theme::mix(th.outline, th.text, if th.dark { 0.6 } else { 0.0 }),
            0.75 * app.flight(a).0.min(app.flight(b).0),
        );
        let (from, to) = (drawn_rect(app, a).center_bottom(), drawn_rect(app, b).center_top());
        let near = Rect::from_two_pos(from, to).expand2(vec2(app.doc.width * app.canvas.zoom * 2.0, 60.0));
        if !near.intersects(app.canvas.rect) {
            continue;
        }
        let around: Vec<Rect> =
            solid.iter().filter(|(id, r)| *id != a && *id != b && r.intersects(near)).map(|(_, r)| *r).collect();
        let path = route(from, to, &around, app.canvas.zoom);
        wire(ui, &path, Stroke::new(1.4, color));
        let mid = along(&path[path.len() / 2], 0.5);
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

/// The bar on top of each paragraph: its number, versions and words, then
/// buttons to click or clack it, open its menu, or remove it. Drag it to move
/// the lot.
fn bars(app: &mut App, ui: &mut Ui, sheets: &[Sheet]) {
    let groups = app.groups();
    let th = app.theme.clone();
    let z = app.canvas.zoom;
    for (i, g) in groups.iter().filter(|g| !g.loose || app.doc.is_clicked(g)).cloned().enumerate().collect::<Vec<_>>() {
        let n = i + 1;
        let Some(&root) = g.paths.first().and_then(|p| p.first()) else { continue };
        if !app.doc.nodes.contains_key(&root) {
            continue;
        }
        let sheet = sheets.iter().find(|s| s.root == root);
        let r = sheet.map_or_else(|| drawn_rect(app, root), |s| s.rect);
        let bar = Rect::from_min_max(r.left_top() - vec2(0.0, BAR_H * z), r.right_top());
        if !bar.expand(10.0).intersects(app.canvas.rect) {
            continue;
        }
        let versions = match g.paths.len() {
            1 => String::new(),
            _ if g.truncated => format!(" · {}+ versions", g.paths.len()),
            v => format!(" · {v} versions"),
        };
        let words = match app.doc.words_in(&g) {
            (1, 1) => " · 1 word".into(),
            (a, b) if a == b => format!(" · {a} words"),
            (a, b) => format!(" · {a}–{b} words"),
        };
        let full = format!("¶ {n}{versions}{words}");

        let resp = ui.interact(bar, ui.scope_id().with(("para", root)), Sense::click_and_drag());
        resp.context_menu(|ui| paragraph_menu(app, ui, root));
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, full.clone()));
        hand(ui, &resp);
        if resp.drag_started_by(PointerButton::Primary) {
            app.checkpoint();
        }
        if resp.drag_started_by(PointerButton::Primary) || resp.clicked() {
            app.canvas.para = Some((root, Para::Pick));
        }
        if resp.dragged_by(PointerButton::Primary) {
            shift(app, &g.nodes, resp.drag_delta());
        }

        // Rounded like whatever it sits on, and tinted with its colour.
        let p = ui.painter().clone();
        let round = if sheet.is_some() { (9.0 * z).clamp(3.0, 14.0) } else { (7.0 * z).clamp(2.0, 12.0) };
        let round = egui::CornerRadius { sw: Default::default(), se: Default::default(), ..round.into() };
        let done = app.doc.is_done(&g);
        let fill = if done {
            th.done()
        } else {
            mix(th.panel, th.card(app.doc.nodes[&root].color), if resp.hovered() { 0.75 } else { 0.5 })
        };
        let shade = alpha(Color32::BLACK, if th.dark { 0.30 } else { 0.13 });
        let shadow = bar.translate(vec2(1.5, 3.0) * z);
        p.add(egui::epaint::RectShape::filled(shadow, round, shade).with_blur_width(5.0 * z));
        p.rect_filled(bar, round, fill);
        paint_grain(&p, &app.grain, bar, round, app.settings.grain * 0.35);
        p.rect_stroke(bar, round, Stroke::new(1.0, th.outline), StrokeKind::Middle);

        // Buttons from the right, as many as there is room to use.
        let size = 14.0 * z;
        let quiet = if done { th.text } else { mix(th.muted, th.text, 0.45) };
        let mut right = bar.right() - 5.0 * z;
        if z > 0.4 {
            for (i, name) in ["Remove", "More for"].into_iter().enumerate() {
                let r = Rect::from_center_size(pos2(right - 10.0 * z, bar.center().y), Vec2::splat(20.0 * z));
                right = r.left() - 2.0 * z;
                let b = ui.interact(r, ui.scope_id().with((name, root)), Sense::click());
                b.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{name} paragraph {n}")));
                let hot = b.hovered();
                if hot {
                    let fill = if i == 0 { th.red } else { th.panel };
                    p.rect(r, 5.0 * z, fill, Stroke::new(1.0, th.outline), StrokeKind::Middle);
                }
                let b = b.on_hover_cursor(CursorIcon::PointingHand);
                if i == 0 {
                    cross(&p, r.center(), size * 0.24, if hot { on_red(&th) } else { quiet });
                    if b.on_hover_text("Move the paragraph to the shelf").clicked() {
                        app.canvas.para = Some((root, Para::Remove));
                    }
                } else {
                    for dx in [-0.27, 0.0, 0.27] {
                        let ink = if hot { th.text } else { quiet };
                        p.circle_filled(r.center() + vec2(dx * size, 0.0), size * 0.085, ink);
                    }
                    egui::Popup::menu(&b).show(|ui| paragraph_menu(app, ui, root));
                }
            }
            let word = if sheet.is_some() { "Clack" } else { "Click" };
            let gal = p.layout_no_wrap(word.into(), egui::FontId::proportional(size * 0.9), th.text);
            let wide = gal.size().x + 14.0 * z;
            let pill =
                Rect::from_min_size(pos2(right - 2.0 * z - wide, bar.center().y - 10.0 * z), vec2(wide, 20.0 * z));
            right = pill.left();
            let b = ui.interact(pill, ui.scope_id().with(("turn", root)), Sense::click());
            b.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{word} paragraph {n}")));
            let (fill, ink) = if b.hovered() { (th.accent, th.on_accent()) } else { (th.panel, th.text) };
            p.rect(pill, 5.0 * z, fill, Stroke::new(1.0, th.outline), StrokeKind::Middle);
            p.galley_with_override_text_color(pill.center() - gal.size() / 2.0, gal, ink);
            if b.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                app.canvas.para = Some((root, Para::Turn));
            }
        }

        // The longest description that fits.
        let mut left = bar.left() + 10.0 * z;
        if z > 0.4 {
            let at = pos2(left + 6.5 * z, bar.center().y);
            let b = ui.interact(
                Rect::from_center_size(at, Vec2::splat(21.0 * z)),
                ui.scope_id().with(("done", root)),
                Sense::click(),
            );
            b.widget_info(|| {
                egui::WidgetInfo::selected(egui::Role::CheckBox, true, done, format!("Paragraph {n} is done"))
            });
            let fill = if done { th.green } else { th.panel };
            let edge = if b.hovered() { Stroke::new(1.8, th.text) } else { Stroke::new(1.0, th.outline) };
            p.circle(at, 7.0 * z, fill, edge);
            if done || b.hovered() {
                let ink = if !done {
                    quiet
                } else if crate::theme::contrast(Color32::BLACK, th.green) > 5.0 {
                    Color32::BLACK
                } else {
                    Color32::WHITE
                };
                let tick = vec![at + vec2(-3.2, 0.2) * z, at + vec2(-0.9, 2.7) * z, at + vec2(3.4, -2.7) * z];
                p.line(tick, Stroke::new(1.6 * z.max(0.6), ink));
            }
            let hint = if done { "Not done after all" } else { "Mark as done" };
            if b.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(hint).clicked() {
                app.canvas.para = Some((root, Para::Done));
            }
            left = at.x + 13.0 * z;
        }
        let color = if resp.hovered() { th.text } else { quiet };
        for text in [full, format!("¶ {n}{words}"), format!("¶ {n}")] {
            let gal = p.layout_no_wrap(text, fonts::italic(size.max(8.5)), color);
            if gal.size().x <= right - left - 4.0 * z {
                p.galley(pos2(left, bar.center().y - gal.size().y / 2.0), gal, color);
                break;
            }
        }
    }
}

pub fn on_red(th: &crate::theme::Theme) -> Color32 {
    if crate::theme::contrast(Color32::BLACK, th.red) > 5.0 { Color32::BLACK } else { Color32::WHITE }
}

pub fn cross(p: &egui::Painter, at: Pos2, x: f32, ink: Color32) {
    let line = Stroke::new((x * 0.42).max(1.0), ink);
    p.line_segment([at - vec2(x, x), at + vec2(x, x)], line);
    p.line_segment([at - vec2(x, -x), at + vec2(x, -x)], line);
}

/// Things to do with a whole paragraph.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Para {
    Pick,
    Turn,
    Done,
    Copy,
    Duplicate,
    Join,
    Color(u8),
    TickAll,
    Unmark,
    Tidy,
    Unlink,
    Remove,
}

pub fn paragraph_menu(app: &mut App, ui: &mut Ui, root: Id) {
    let groups = app.groups();
    let shown: Vec<_> = groups.iter().filter(|g| !g.loose || app.doc.is_clicked(g)).collect();
    let Some(i) = shown.iter().position(|g| g.nodes.contains(&root)) else { return ui.close() };
    let g = shown[i];
    let clicked = app.doc.is_clicked(g);
    let mut pick = None;
    ui.set_min_width(190.0);
    let hue = app.doc.nodes[&root].color % HUES;
    let one = g.nodes.iter().all(|n| app.doc.nodes[n].color % HUES == hue);
    pick = swatches(ui, &app.theme, one.then_some(hue)).map(Para::Color).or(pick);
    let marked = |id: &Id| app.doc.nodes[id].mark != Mark::None || !app.doc.nodes[id].highlights.is_empty();
    let many = g.nodes.len() > 1;
    let join = if i > 0 { format!("Join onto ¶ {i}") } else { String::new() };
    for (on, text, what) in [
        (true, if clicked { "Clack it apart" } else { "Click it together" }, Para::Turn),
        (true, if app.doc.is_done(g) { "Not done after all" } else { "Mark as done" }, Para::Done),
        (true, "Copy its text", Para::Copy),
        (true, "Duplicate", Para::Duplicate),
        (i > 0, join.as_str(), Para::Join),
        (g.paths.iter().any(|p| app.doc.unticked.contains(p)), "Tick every version", Para::TickAll),
        (g.nodes.iter().any(marked), "Clear all its marks", Para::Unmark),
        (many && !clicked, "Tidy its cards", Para::Tidy),
        (many, "Unlink its sentences", Para::Unlink),
    ] {
        if on && ui.button(text).clicked() {
            pick = Some(what);
        }
    }
    ui.separator();
    if ui.button("Move to the shelf").clicked() {
        pick = Some(Para::Remove);
    }
    if let Some(what) = pick {
        app.canvas.para = Some((root, what));
        ui.close();
    }
}

fn swatches(ui: &mut Ui, th: &crate::theme::Theme, now: Option<u8>) -> Option<u8> {
    let mut pick = None;
    ui.horizontal(|ui| {
        for i in 0..HUES {
            let (r, c) = ui.allocate_exact_size(Vec2::splat(20.0), Sense::click());
            c.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Colour {}", i + 1)));
            let edge = if now == Some(i) { Stroke::new(2.0, th.accent) } else { Stroke::new(1.0, th.outline) };
            ui.painter().rect(r.shrink(1.0), 4.0, th.card(i), edge, StrokeKind::Middle);
            if c.clicked() {
                pick = Some(i);
            }
        }
    });
    pick
}

fn whole(app: &mut App, ctx: &Context, root: Id, what: Para) {
    crate::crash::note(format!("Paragraph {root}: {what:?}"));
    app.canvas.stop_editing(&mut app.doc);
    app.touch();
    let groups = app.groups();
    let shown: Vec<_> = groups.iter().filter(|g| !g.loose || app.doc.is_clicked(g)).cloned().collect();
    let Some(i) = shown.iter().position(|g| g.nodes.contains(&root)) else { return };
    let g = &shown[i];
    let heights = app.canvas.heights.clone();
    let height = |id: Id| heights.get(&id).copied().unwrap_or(80.0);
    match what {
        Para::Pick => {
            app.review.selected = None;
            if app.doc.is_clicked(g) {
                app.canvas.pick_sheet(root);
            } else {
                app.canvas.sheet = None;
                app.canvas.selected = g.nodes.clone();
            }
        }
        Para::Turn => {
            let on = !app.doc.is_clicked(g);
            app.turn(ctx, Some(root), on);
        }
        Para::Done => {
            let done = !app.doc.is_done(g);
            app.checkpoint();
            app.doc.set_done(g, done);
            app.play(Sound::Tick);
        }
        Para::Copy => {
            ctx.copy_text(app.doc.text_of(g));
            app.say(ctx, format!("Copied ¶ {}", i + 1), false);
        }
        Para::Duplicate => {
            let wide = bodies(app, ctx).iter().find(|b| b.nodes == g.nodes).map_or(app.doc.width, |b| b.all().width());
            let mut new = BTreeSet::new();
            app.rearrange(ctx, |doc| {
                new = doc.duplicate(g, wide + GAP_X * 1.6);
                new.clone()
            });
            app.play(Sound::Add);
            if let Some(&id) = new.first() {
                if app.doc.clicked.contains(&id) {
                    app.canvas.pick_sheet(id);
                } else {
                    app.canvas.sheet = None;
                    app.canvas.selected = new;
                }
                bring_paragraph(app, ctx, id);
            }
        }
        Para::Join => {
            let Some(first) = i.checked_sub(1).map(|i| &shown[i]) else { return };
            app.rearrange(ctx, |doc| {
                doc.join(first, g, &height);
                first.nodes.union(&g.nodes).copied().collect()
            });
            bring_paragraph(app, ctx, root);
            app.play(Sound::Tick);
        }
        Para::Color(c) => {
            app.checkpoint();
            for id in &g.nodes {
                app.doc.nodes.get_mut(id).unwrap().color = c;
            }
        }
        Para::TickAll => {
            app.checkpoint();
            app.doc.unticked.retain(|p| !g.paths.contains(p));
        }
        Para::Unmark => {
            app.checkpoint();
            for id in &g.nodes {
                let n = app.doc.nodes.get_mut(id).unwrap();
                n.mark = Mark::None;
                n.highlights.clear();
            }
        }
        Para::Tidy => {
            app.rearrange(ctx, |doc| {
                doc.tidy_group(g, &height);
                g.nodes.clone()
            });
            app.play(Sound::File);
        }
        Para::Unlink => {
            app.rearrange(ctx, |doc| {
                doc.unlink_all(g);
                g.nodes.clone()
            });
            app.say(ctx, format!("Unlinked {} sentences", g.nodes.len()), true);
        }
        Para::Remove => {
            app.checkpoint();
            app.doc.remove_group(g);
            app.play(Sound::Remove);
            app.canvas.forget_missing(&app.doc);
            app.review.selected = None;
            app.say(ctx, format!("Moved ¶ {} to the shelf", i + 1), true);
        }
    }
    app.touch();
}

/// An open hand over something that can be moved, closed once it is held.
pub fn hand(ui: &Ui, resp: &egui::Response) {
    let held = resp.is_pointer_button_down_on() && ui.input(|i| i.pointer.primary_down());
    if held || resp.dragged_by(PointerButton::Primary) {
        ui.set_cursor_icon(CursorIcon::Grabbing);
    } else if resp.hovered() {
        ui.set_cursor_icon(CursorIcon::Grab);
    }
}

pub fn shift(app: &mut App, ids: &BTreeSet<Id>, by: Vec2) {
    let by = by / app.canvas.zoom;
    for id in ids {
        if let Some(n) = app.doc.nodes.get_mut(id) {
            n.pos = [n.pos[0] + by.x, n.pos[1] + by.y];
        }
    }
    app.touch();
}

#[derive(Debug)]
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
    Refuse,
}

fn cards(app: &mut App, ui: &mut Ui, sheets: &[Sheet]) {
    let mut order: Vec<Id> = app.doc.nodes.keys().copied().filter(|i| !app.doc.clicked.contains(i)).collect();
    order.sort_by_key(|id| (app.canvas.editing == Some(*id), app.canvas.selected.contains(id)));
    let (th, z) = (app.theme.clone(), app.canvas.zoom);
    let pointer = ui.input(|i| i.pointer.hover_pos());
    let target = app.canvas.linking.and_then(|from| {
        let p = pointer?;
        order.iter().rev().copied().find(|&id| id != from && app.canvas.card_rect(&app.doc, id).expand(6.0).contains(p))
    });
    let mut act = None;
    let groups = app.groups();
    let barred: BTreeSet<Id> =
        groups.iter().filter(|g| !g.loose).filter_map(|g| Some(*g.paths.first()?.first()?)).collect();

    for id in order {
        let r = drawn_rect(app, id);
        let t = app.flight(id).0;
        if !r.expand(20.0).intersects(app.canvas.rect) && app.canvas.editing != Some(id) {
            continue;
        }
        let resp = ui.interact(r, ui.scope_id().with(("card", id)), Sense::click_and_drag());
        hand(ui, &resp);
        let node = app.doc.nodes[&id].clone();
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Group, true, format!("Card: {}", node.text)));
        let gal = galley(app, ui, id);
        let inner = Rect::from_min_size(r.min + Vec2::splat(PAD * z), r.size() - Vec2::splat(2.0 * PAD * z));

        if resp.drag_started_by(PointerButton::Primary) {
            app.checkpoint();
            app.canvas.sheet = None;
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
        let word_at = |p: Pos2| gal.cursor_from_pos(p - inner.min).index.0;
        if resp.secondary_clicked()
            && let Some(p) = resp.interact_pointer_pos()
        {
            app.point_at_word(id, word_at(p));
        }
        resp.context_menu(|ui| act = card_menu(app, ui, id).or(act.take()));

        let mut p = ui.painter().clone();
        p.set_opacity((0.25 + t * 1.5).min(1.0));
        let selected = app.canvas.selected.contains(&id) || target == Some(id);
        app.paint_card(&p, r, th.card(node.color), z, selected, barred.contains(&id));
        if app.canvas.editing == Some(id) {
            let resp = editor(app, ui, id, inner);
            if resp.secondary_clicked()
                && let Some(p) = resp.interact_pointer_pos()
            {
                app.point_at_word(id, word_at(p));
            }
            resp.context_menu(|ui| act = card_menu(app, ui, id).or(act.take()));
        } else {
            p.galley(inner.min, gal.clone(), th.text);
            app.paint_spelling(&p, inner.min, &gal, id, 0, None);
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
            let tr = Rect::from_min_size(r.right_bottom() - vec2(size.x + 10.0 * z, size.y / 2.0), size);
            let c = ui.interact(tr, ui.scope_id().with(("tag", id)), Sense::click());
            p.rect(tr, 5.0 * z, color, Stroke::new(1.0, th.outline), StrokeKind::Middle);
            p.galley(tr.center() - g.size() / 2.0, g, ink);
            if c.on_hover_cursor(CursorIcon::PointingHand).on_hover_text("Done? Click to clear").clicked() {
                act = Some(Act::Done(id));
            }
        }

        // The little cross in the corner. Too small to hit when zoomed far out.
        if z > 0.4 {
            let at = r.right_top() + vec2(-10.5, 10.5) * z;
            let c = ui.interact(
                Rect::from_center_size(at, Vec2::splat((20.0 * z).max(14.0))),
                ui.scope_id().with(("remove", id)),
                Sense::click(),
            );
            c.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Remove: {}", node.text)));
            let ink = if c.hovered() {
                p.circle(at, 9.0 * z, th.red, Stroke::new(1.0, th.outline));
                on_red(&th)
            } else {
                alpha(th.text, if pointer.is_some_and(|q| r.contains(q)) { 0.8 } else { 0.4 })
            };
            cross(&p, at, 3.4 * z, ink);
            if c.on_hover_cursor(CursorIcon::PointingHand).on_hover_text("Move to the shelf").clicked() {
                act = Some(Act::Delete(id));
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
            let hot = c.hovered() || c.dragged_by(PointerButton::Primary);
            if hot || pointer.is_some_and(|q| r.expand(16.0).contains(q)) {
                p.circle(
                    r.center_bottom(),
                    if hot { 7.5 } else { 5.5 },
                    if hot { th.accent } else { th.panel },
                    Stroke::new(1.0, th.outline),
                );
            }
            if c.drag_started_by(PointerButton::Primary) {
                app.canvas.linking = Some(id);
            }
            if let Some(q) = c.interact_pointer_pos().or(pointer) {
                if c.dragged_by(PointerButton::Primary) {
                    let end = target.map_or(q, |t| app.canvas.card_rect(&app.doc, t).center_top());
                    wire(ui, &[curve(r.center_bottom(), end)], Stroke::new(2.0, th.accent));
                }
                if c.drag_stopped_by(PointerButton::Primary) {
                    let blocked = target.is_none() && sheets.iter().any(|s| s.rect.contains(q));
                    act = Some(if blocked { Act::Refuse } else { Act::Link(id, q) });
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

fn card_menu(app: &mut App, ui: &mut Ui, id: Id) -> Option<Act> {
    let node = app.doc.nodes.get(&id)?.clone();
    ui.set_min_width(170.0);
    app.spelling_menu(ui);
    let mut act = swatches(ui, &app.theme, Some(node.color % HUES)).map(|i| Act::Color(id, i));
    let marked = node.mark != Mark::None || !node.highlights.is_empty();
    let alone = app.doc.parents(id).is_empty() && app.doc.children(id).is_empty();
    for (on, text, what) in [
        (true, "Add the next sentence", Act::Next(id)),
        (true, "Try it another way", Act::Variant(id)),
        (marked, "Clear its marks", Act::Done(id)),
        (alone, if node.solo { "Leave out of the text" } else { "Use as its own paragraph" }, Act::Solo(id)),
        (true, "Move to the shelf", Act::Delete(id)),
    ] {
        if on && ui.button(text).clicked() {
            act = Some(what);
        }
    }
    if act.is_some() {
        ui.close();
    }
    act
}

fn perform(app: &mut App, ui: &Ui, act: Act, target: Option<Id>) {
    crate::crash::note(format!("Card: {act:?}, target {target:?}"));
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
            let empty = |app: &App, id: Id| app.doc.nodes.get(&id).is_some_and(|n| n.text.trim().is_empty());
            if empty(app, from) {
                app.canvas.placed.insert(from);
            }
            if let Some(to) = target {
                if app.doc.link(from, to) {
                    app.play(Sound::Tick);
                } else if app.doc.reaches(to, from) {
                    app.say(ui.ctx(), "That would go round in a circle", false);
                }
                if empty(app, to) {
                    app.canvas.placed.insert(to);
                }
                // Go on writing in the empty one, if either is.
                match [to, from].into_iter().find(|id| empty(app, *id)) {
                    Some(id) => app.canvas.edit(&mut app.doc, id, None),
                    None => app.canvas.stop_editing(&mut app.doc),
                }
            } else if let Some(color) = app.doc.nodes.get(&from).map(|n| n.color) {
                let w = app.canvas.to_world(at);
                let left = w[0] - app.doc.width / 2.0;
                let id = app.doc.add("", [left, w[1]], color);
                app.doc.link(from, id);
                app.canvas.edit(&mut app.doc, id, None);
                app.play(Sound::Add);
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
            app.play(Sound::Add);
        }
        Act::Variant(id) => {
            app.checkpoint();
            let v = app.doc.add_variant(id, HUES);
            app.canvas.edit(&mut app.doc, v, None);
            app.play(Sound::Add);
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
            // A blank card is already gone, with nothing to bring back.
            if app.doc.nodes.contains_key(&id) {
                app.checkpoint();
                let empty = app.doc.nodes[&id].text.trim().is_empty();
                app.doc.remove(id, true);
                app.say(ui.ctx(), if empty { "Removed" } else { "Moved to the shelf" }, true);
            }
            app.play(Sound::Remove);
        }
        Act::Refuse => {
            app.canvas.linking = None;
            app.say(ui.ctx(), "Clack that paragraph first, then link to its cards", false);
        }
    }
    app.canvas.forget_missing(&app.doc);
    app.touch();
}

fn edit_id(id: Id) -> egui::Id {
    egui::Id::unique(("sentence", id))
}

fn editor(app: &mut App, ui: &mut Ui, id: Id, at: Rect) -> egui::Response {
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
    let z = app.canvas.zoom;
    let size = app.settings.font_size * z;
    let shared: &App = app;
    let mut layouter = |ui: &Ui, buf: &dyn egui::TextBuffer, _: f32| {
        let mut n = before.clone();
        n.set_text(buf.as_str().into());
        ui.fonts_mut(|f| layout::zoomed(f, shared.text_job(id, &n), z))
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
        // Escape too, or the card would lose the keyboard and yet stay open.
        .event_filter(egui::EventFilter { tab: true, horizontal_arrows: true, vertical_arrows: true, escape: true })
        .hint_text(hint)
        .layouter(&mut layouter)
        .show(&mut child);
    let typing = out.cursor_range.and_then(|c| c.single()).map(|c| c.index.0);
    app.paint_spelling(ui.painter(), out.galley_pos, &out.galley, id, 0, typing);
    if out.response.response.changed() && text != before.text {
        if std::mem::take(&mut app.canvas.untouched) {
            app.checkpoint();
        }
        app.doc.nodes.get_mut(&id).unwrap().set_text(text);
        app.canvas.reveal = Some(id);
        app.touch();
    }
    out.response.response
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
            app.play(Sound::Add);
        }
    } else if hit(Modifiers::NONE, Key::Enter) {
        app.checkpoint();
        if blank {
            new_paragraph(app, ui.ctx(), id);
        } else {
            let at = cursor(ui, id).map_or(len, |c| c.end);
            let new = if at == 0 { app.doc.insert_after(id, "", h) } else { app.doc.split(id, at, h) };
            app.canvas.edit(&mut app.doc, new, Some(0));
            app.play(Sound::Add);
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
        app.canvas.discard(&mut app.doc, id);
        app.play(Sound::Remove);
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
            if last != id {
                app.play(Sound::Add);
            }
        }
        app.touch();
    }
}

/// Enter on an empty card closes this paragraph and opens the next column.
fn new_paragraph(app: &mut App, ctx: &Context, id: Id) {
    let old = app.doc.nodes[&id].clone();
    let group = app.doc.groups().into_iter().find(|g| g.nodes.contains(&id)).map(|g| g.nodes).unwrap_or_default();
    if group.len() < 2 {
        return;
    }
    let top = group.iter().map(|i| app.doc.nodes[i].pos[1]).fold(f32::INFINITY, f32::min);
    app.canvas.discard(&mut app.doc, id);
    app.touch();
    let x = beside(app, ctx)[0];
    let new = app.doc.add("", [x, top], (old.color + 1) % HUES);
    app.canvas.edit(&mut app.doc, new, None);
    app.play(Sound::Add);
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
    crate::crash::note(format!("Pasted {} characters", text.chars().count()));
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
    app.play(Sound::Add);
    app.touch();
}

/// Copies whatever is in hand: the open card, the selected cards, the chosen
/// sentence, or a whole clicked paragraph.
fn copy_key(app: &mut App, ui: &Ui) {
    if !ui.input(|i| i.events.contains(&Event::Copy)) {
        return;
    }
    let typing = app.canvas.editing.filter(|id| app.canvas.focus.is_some() || ui.memory(|m| m.has_focus(edit_id(*id))));
    // The search box and the title copy for themselves, and so does an open
    // card with some of its words selected.
    if typing.is_none() && ui.ctx().egui_wants_keyboard_input()
        || typing.is_some_and(|id| cursor(ui, id).is_some_and(|c| !c.is_empty()))
    {
        return;
    }
    let groups = app.groups();
    let wanted: BTreeSet<Id> = match (app.canvas.editing, app.review.sentence()) {
        (Some(id), _) => [id].into(),
        (None, _) if !app.canvas.selected.is_empty() => app.canvas.selected.clone(),
        (None, Some(id)) => [id].into(),
        _ => BTreeSet::new(),
    };
    let text = if let (true, Some(id)) = (wanted.is_empty(), app.canvas.sheet) {
        groups.iter().find(|g| g.nodes.contains(&id) && app.doc.is_clicked(g)).map(|g| app.doc.text_of(g))
    } else {
        let order = app.doc.reading_order().into_iter().filter(|id| wanted.contains(id));
        Some(order.map(|id| app.doc.nodes[&id].text.trim().to_string()).collect::<Vec<_>>().join(" "))
    };
    if let Some(text) = text.filter(|t| !t.is_empty()) {
        ui.input_mut(|i| i.events.retain(|e| *e != Event::Copy));
        ui.ctx().copy_text(text);
        app.say(ui.ctx(), "Copied", false);
    }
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
            app.play(Sound::Remove);
            if n > 1 {
                app.say(ui.ctx(), format!("{n} sentences moved to the shelf"), true);
            }
        } else if hit(Modifiers::NONE, Key::Enter) {
            let id = *app.canvas.selected.iter().next().unwrap();
            app.canvas.edit(&mut app.doc, id, None);
        } else if hit(Modifiers::NONE, Key::Escape) {
            app.canvas.selected.clear();
        }
    }
    if hit(Modifiers::COMMAND, Key::A) {
        app.canvas.selected = app.doc.nodes.keys().copied().filter(|i| !app.doc.clicked.contains(i)).collect();
    }
    if let Some(text) = take_paste(ui, |s| !s.trim().is_empty()) {
        app.checkpoint();
        let at = beside(app, ui.ctx());
        paste(app, ui, &text, at);
    }
}

fn marquee(app: &mut App, ui: &Ui, bg: &egui::Response) {
    let Some((from, keep)) = app.canvas.marquee.clone() else { return };
    let Some(to) = ui.input(|i| i.pointer.latest_pos()) else { return };
    let r = Rect::from_two_pos(from, to);
    let t = &app.theme;
    ui.painter().rect(r, 3.0, alpha(t.accent, 0.12), Stroke::new(1.0, t.accent), StrokeKind::Middle);
    let caught = |i: &Id| !app.doc.clicked.contains(i) && app.canvas.card_rect(&app.doc, *i).intersects(r);
    app.canvas.selected = app.doc.nodes.keys().copied().filter(caught).chain(keep).collect();
    if bg.drag_stopped() || !ui.input(|i| i.pointer.any_down()) {
        app.canvas.marquee = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn card(x: f32, y: f32) -> Rect {
        Rect::from_min_size(pos2(x, y), vec2(280.0, 50.0))
    }

    fn clear(path: &[[Pos2; 4]], cards: &[Rect]) -> bool {
        steps(path).all(|p| cards.iter().all(|r| !r.contains(p)))
    }

    #[test]
    fn links_go_around_cards() {
        // One under another, as Tidy leaves them.
        let c: Vec<Rect> = (0..5).map(|i| card(0.0, i as f32 * 84.0)).collect();
        let go = |a: usize, b: usize, more: &[Rect]| {
            let rest: Vec<Rect> =
                (0..5).filter(|i| *i != a && *i != b).map(|i| c[i]).chain(more.iter().copied()).collect();
            let path = route(c[a].center_bottom(), c[b].center_top(), &rest, 1.0);
            assert!(clear(&path, &rest), "{a} to {b}: {path:?}");
            assert_eq!((path[0][0], path.last().unwrap()[3]), (c[a].center_bottom(), c[b].center_top()));
            path
        };
        // Nothing in the way, so nothing changes.
        assert_eq!(go(0, 1, &[]).len(), 1);
        // Further out for more cards, so these two can be told apart.
        let (one, two) = (go(0, 2, &[]), go(0, 3, &[]));
        assert!(one[1][0].x > 280.0 && two[1][0].x > one[1][0].x + 5.0);
        // The other side when that one is taken.
        assert!(go(0, 2, &[card(290.0, 84.0)])[1][0].x < 0.0);
        // Out past the neighbours when both are.
        go(0, 2, &[card(290.0, 84.0), card(-290.0, 84.0)]);
        go(0, 4, &[card(324.0, 100.0)]);
    }
}
