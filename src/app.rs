//! The window: bars, panels, shortcuts, undo and saving. Cards are drawn in
//! `canvas`, and clicked paragraphs in `review`.

use crate::audio::{Audio, Sound};
use crate::crash::{self, note};
use crate::fonts::{self, Fonts};
use crate::menu::Do;
use crate::model::{Doc, Group, Id, Mark, Node};
use crate::spell::{self, English, Speller};
use crate::store::{SIZES, Settings, Store, Sync};
use crate::theme::{self, Theme, alpha};
use crate::update::{self, Status, Updates};
use crate::{canvas, review};
use egui::text::{LayoutJob, TextFormat};
use egui::{
    Align2, Color32, Context, Key, KeyboardShortcut, Modifiers, Rect, Sense, Stroke, StrokeKind, Ui, Vec2, vec2,
};
use std::collections::{BTreeSet, HashMap};
use std::ops::Range;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::mpsc;
use std::time::Duration;

const ANIMATION: f64 = 0.30;
const SAVE_AFTER: f64 = 0.7;

pub struct App {
    pub doc: Doc,
    pub name: String,
    pub store: Store,
    pub settings: Settings,
    pub theme: Rc<Theme>,
    themes: Vec<Rc<Theme>>,
    fonts: Fonts,
    font_search: String,
    audio: Option<Audio>,
    /// What was chosen from the menu bar arrives here.
    pub menu: (mpsc::Sender<Do>, mpsc::Receiver<Do>),
    pub grain: egui::TextureHandle,
    pub canvas: canvas::State,
    pub review: review::State,
    /// Where each clicked sentence is on screen, for cards to fly to and from.
    pub sentence_rects: HashMap<Id, Rect>,
    flights: HashMap<Id, Flight>,
    now: f64,
    /// Went back to writing. Done paragraphs stay together, so what is on the
    /// canvas can't always tell.
    writing: bool,
    undo: Vec<Doc>,
    redo: Vec<Doc>,
    rev: u64,
    groups: (u64, Rc<Vec<Group>>),
    dirty_at: Option<f64>,
    settings_dirty: bool,
    saver: Saver,
    /// The `.clck` file this piece belongs to, and how that is going.
    file: Option<PathBuf>,
    sync: Sync,
    /// Say so once the file is saved.
    tell: bool,
    toast: Option<Toast>,
    pub updates: Updates,
    pub speller: Speller,
    /// The word last right-clicked, and its sentence.
    spelled: Option<(Id, spell::Found)>,
    show_shelf: bool,
    show_look: bool,
    show_help: bool,
    find: Find,
    pieces: Vec<(String, String)>,
}

#[derive(Default)]
struct Find {
    open: bool,
    words: String,
    current: usize,
    /// Take the keyboard when next drawn.
    focus: bool,
    matches: Vec<(Id, Range<usize>)>,
    /// The same, by sentence, with the current one flagged.
    lit: HashMap<Id, Vec<(Range<usize>, bool)>>,
    /// The document revision these are for.
    rev: Option<u64>,
}

/// Something on its way to a new place on the canvas.
struct Flight {
    start: f64,
    from: [f32; 2],
    /// Changing between card and sentence, not just being moved aside.
    turn: bool,
}

struct Toast {
    text: String,
    until: f64,
    offer: Option<Offer>,
}

/// The button on a message.
#[derive(Clone, Copy, PartialEq)]
enum Offer {
    Undo,
    Restart,
    Download,
    /// Take the last added word out of the dictionary.
    Forget,
}

impl Offer {
    fn name(self) -> &'static str {
        match self {
            Self::Undo | Self::Forget => "Undo",
            Self::Restart => "Restart now",
            Self::Download => "Download",
        }
    }
}

/// Writes files on another thread, in order, so saving never drops a frame.
struct Saver {
    send: mpsc::Sender<Job>,
    news: mpsc::Receiver<News>,
}

enum News {
    Failed(String),
    /// How saving a piece to its file went.
    File(String, Sync),
}

enum Job {
    Doc(String, Box<Doc>),
    Settings(Settings),
    Flush(mpsc::Sender<()>),
}

/// What was sent to be saved is on the disk before the app is gone.
impl Drop for Saver {
    fn drop(&mut self) {
        self.flush();
    }
}

impl Saver {
    fn start(ctx: Context, store: Store) -> Self {
        let (send, recv) = mpsc::channel();
        let (tell, news) = mpsc::channel();
        std::thread::spawn(move || {
            while let Ok(job) = recv.recv() {
                let result = match job {
                    Job::Doc(name, doc) => {
                        let result = store.save(&name, &doc);
                        let sync = store.sync(&name, &doc);
                        let _ = tell.send(News::File(name, sync));
                        ctx.request_repaint();
                        result
                    }
                    Job::Settings(s) => store.save_settings(&s),
                    Job::Flush(done) => {
                        let _ = done.send(());
                        Ok(())
                    }
                };
                if let Err(e) = result {
                    let _ = tell.send(News::Failed(e.to_string()));
                }
            }
        });
        Self { send, news }
    }

    fn flush(&self) {
        let (done, wait) = mpsc::channel();
        if self.send.send(Job::Flush(done)).is_ok() {
            let _ = wait.recv_timeout(Duration::from_secs(5));
        }
    }
}

fn welcome() -> Doc {
    let mut d = Doc::new("Welcome");
    let first = d.import(
        "Every sentence is its own card. Drag them around until the order feels right. Then click them together.",
        [0.0, 0.0],
        6,
    );
    d.nodes.get_mut(&first[2]).unwrap().color = 1;
    let b = d.add_variant(first[2], 6);
    d.nodes.get_mut(&b).unwrap().text =
        "Not sure how it ends? Give a card two endings, and choose when you read it back.".into();
    d.add("Double-click anywhere to start a sentence. ↩ adds the next one, ⇧↩ tries it another way.", [680.0, 0.0], 3);
    d.tidy(&|_| 116.0);
    d
}

/// A shortcut as the signs on its keys: ⇧⌘↩ on a Mac, Ctrl ⇧ ↩ elsewhere.
pub fn keys(ctx: &Context, m: Modifiers, key: Key) -> String {
    let key = match key {
        Key::Enter => "↩",
        _ => key.symbol_or_name(),
    };
    let mac = ctx.os().is_mac();
    let (command, between) = if mac { ("⌘", "") } else { ("Ctrl", " ") };
    let (command, shift) = (m.command.then_some(command), m.shift.then_some("⇧"));
    let order = if mac { [shift, command] } else { [command, shift] };
    order.into_iter().flatten().chain([key]).collect::<Vec<_>>().join(between)
}

impl App {
    pub fn new(ctx: &Context, store: Store, audio: Option<Audio>) -> Self {
        let settings = store.settings();
        let themes: Vec<Rc<Theme>> = theme::all().into_iter().map(Rc::new).collect();
        let theme = themes.iter().find(|t| t.name == settings.theme).unwrap_or(&themes[0]).clone();
        theme.apply(ctx);
        ctx.set_fonts(fonts::definitions(None));
        let pieces = store.list();
        let opened = settings
            .last_doc
            .iter()
            .chain(pieces.iter().map(|p| &p.0))
            .find_map(|n| store.open(n).ok().map(|d| (n.clone(), d)));
        let first_run = pieces.is_empty();
        let (name, (doc, sync)) = opened.unwrap_or_else(|| {
            (store.fresh_name(), (if first_run { welcome() } else { Doc::new("Untitled") }, Sync::Alone))
        });
        let mut app = Self {
            saver: Saver::start(ctx.clone(), store.clone()),
            file: store.file_of(&name),
            sync: Sync::Alone,
            tell: false,
            grain: theme::grain_texture(ctx),
            fonts: Fonts::start(ctx),
            canvas: canvas::State::default(),
            groups: (u64::MAX, Rc::default()),
            review: Default::default(),
            sentence_rects: HashMap::new(),
            font_search: String::new(),
            flights: HashMap::new(),
            now: 0.0,
            writing: false,
            undo: Vec::new(),
            redo: Vec::new(),
            rev: 0,
            dirty_at: None,
            settings_dirty: false,
            toast: None,
            updates: Updates::default(),
            speller: Speller::new(&store),
            spelled: None,
            show_shelf: false,
            show_look: false,
            show_help: false,
            find: Find::default(),
            doc,
            name,
            store,
            settings,
            theme,
            themes,
            audio,
            menu: mpsc::channel(),
            pieces,
        };
        // Those keys zoom the canvas instead of the buttons.
        ctx.options_mut(|o| o.zoom_with_keyboard = false);
        app.opened(ctx, sync);
        app
    }

    // ---- shared helpers -------------------------------------------------

    pub fn play(&self, s: Sound) {
        if let Some(a) = &self.audio {
            a.play(s, self.settings.volume);
        }
    }

    pub fn groups(&mut self) -> Rc<Vec<Group>> {
        if std::mem::take(&mut self.canvas.dropped) {
            self.touch();
        }
        if self.groups.0 != self.rev {
            self.groups = (self.rev, Rc::new(self.doc.groups()));
        }
        self.groups.1.clone()
    }

    /// Notes that things are elsewhere, though nothing was written.
    pub fn moved(&mut self) {
        self.rev += 1;
        self.flights.clear();
    }

    /// Notes that the document changed.
    pub fn touch(&mut self) {
        self.rev += 1;
        // Keep an earlier deadline, or steady typing would put saving off for ever.
        self.dirty_at.get_or_insert(f64::INFINITY);
    }

    /// Call before a change that undo should be able to take back.
    pub fn checkpoint(&mut self) {
        self.undo.push(self.doc.clone());
        if self.undo.len() > 200 {
            self.undo.remove(0);
        }
        self.redo.clear();
        self.touch();
    }

    pub fn say(&mut self, ctx: &Context, text: impl Into<String>, undo: bool) {
        let until = ctx.input(|i| i.time) + if undo { 8.0 } else { 3.5 };
        self.toast = Some(Toast { text: text.into(), until, offer: undo.then_some(Offer::Undo) });
    }

    pub fn step_history(&mut self, back: bool) {
        note(if back { "Undo" } else { "Redo" });
        let (from, to) = if back { (&mut self.undo, &mut self.redo) } else { (&mut self.redo, &mut self.undo) };
        let Some(doc) = from.pop() else { return };
        to.push(self.doc.clone());
        self.doc = doc;
        self.writing = false;
        self.flights.clear();
        self.canvas.forget_missing(&self.doc);
        self.review = Default::default();
        self.touch();
    }

    /// How far through its click or clack a sentence is, from 0 to 1, and how
    /// far on screen it still is from its place.
    pub fn flight(&self, id: Id) -> (f32, Vec2) {
        let (Some(f), Some(n)) = (self.flights.get(&id), self.doc.nodes.get(&id)) else { return (1.0, Vec2::ZERO) };
        let t = ((self.now - f.start) / ANIMATION).clamp(0.0, 1.0) as f32;
        let left = (self.canvas.to_screen(f.from) - self.canvas.to_screen(n.pos)) * (1.0 - canvas::spring(t));
        (if f.turn { t } else { 1.0 }, left)
    }

    /// Where a sentence that is clicking or clacking set off from.
    pub fn flight_from(&self, id: Id) -> Option<[f32; 2]> {
        self.flights.get(&id).filter(|f| f.turn).map(|f| f.from)
    }

    fn fly(&mut self, ctx: &Context) {
        self.now = ctx.input(|i| i.time);
        self.flights.retain(|_, f| self.now - f.start < ANIMATION);
        if !self.flights.is_empty() {
            ctx.request_repaint();
        }
    }

    /// Nothing is left to click together.
    fn reviewing(&mut self) -> bool {
        let groups = self.groups();
        !self.writing && !self.doc.clicked.is_empty() && self.doc.in_text(&groups).all(|g| self.doc.is_clicked(g))
    }

    /// Clicks (`on`) or clacks the paragraph that holds a sentence, or all.
    /// Clacking all leaves the ones that are done together.
    pub fn turn(&mut self, ctx: &Context, which: Option<Id>, on: bool) {
        let (word, n) = (if on { "Click" } else { "Clack" }, self.doc.nodes.len());
        note(
            which.map_or(format!("{word} all, {n} sentences"), |id| format!("{word} paragraph of {id}, {n} sentences")),
        );
        if on || which.is_none() {
            self.writing = !on;
        }
        self.canvas.stop_editing(&mut self.doc);
        self.touch();
        let groups = self.groups();
        if groups.is_empty() && on {
            return self.say(ctx, "Nothing to click together yet. Write a sentence first.", false);
        }
        let chosen: Vec<Group> = match which {
            Some(id) => groups.iter().filter(|g| g.nodes.contains(&id)).cloned().collect(),
            None => self.doc.in_text(&groups).cloned().collect(),
        };
        let stays = |g: &Group| self.doc.is_clicked(g) == on || which.is_none() && !on && self.doc.is_done(g);
        let chosen: Vec<Group> = chosen.into_iter().filter(|g| !stays(g)).collect();
        if chosen.is_empty() {
            return;
        }
        self.checkpoint();
        let bodies = canvas::bodies(self, ctx);
        let before: HashMap<Id, [f32; 2]> = self.doc.nodes.iter().map(|(id, n)| (*id, n.pos)).collect();
        let mut from = before.clone();
        let mut changed = BTreeSet::new();
        let mut shelved = 0;
        for g in &chosen {
            changed.extend(&g.nodes);
            if on {
                self.doc.click(g);
            } else {
                for id in &g.nodes {
                    if let Some(r) = self.sentence_rects.get(id) {
                        from.insert(*id, self.canvas.to_world(r.min));
                    }
                }
                shelved += self.doc.clack(g);
            }
        }
        if shelved > 0 {
            let s = if shelved == 1 { "sentence" } else { "sentences" };
            self.say(ctx, format!("{shelved} {s} moved to the shelf"), true);
        }
        self.review = Default::default();
        self.canvas.forget_missing(&self.doc);
        self.touch();
        canvas::make_room(self, ctx, &changed, &bodies);
        if let Some(id) = which.filter(|i| self.doc.nodes.contains_key(i)) {
            self.canvas.pick_sheet(id);
            canvas::bring_paragraph(self, ctx, id);
        }

        let start = ctx.input(|i| i.time);
        self.flights.clear();
        if self.settings.motion {
            for (id, n) in &self.doc.nodes {
                let turn = changed.contains(id);
                if let Some(&from) = from.get(id).filter(|f| turn || **f != n.pos) {
                    self.flights.insert(*id, Flight { start, from, turn });
                }
            }
        }
        self.now = start;
        self.play(if on { Sound::Click } else { Sound::Clack });
    }

    /// Changes the layout as one undoable step: whatever ends up in the way of
    /// the sentences `change` returns moves over, and everything glides there.
    pub fn rearrange(&mut self, ctx: &Context, change: impl FnOnce(&mut Doc) -> BTreeSet<Id>) {
        self.checkpoint();
        let bodies = canvas::bodies(self, ctx);
        let before: HashMap<Id, [f32; 2]> = self.doc.nodes.iter().map(|(id, n)| (*id, n.pos)).collect();
        let changed = change(&mut self.doc);
        self.review = Default::default();
        self.canvas.forget_missing(&self.doc);
        self.touch();
        canvas::make_room(self, ctx, &changed, &bodies);
        self.flights.clear();
        self.now = ctx.input(|i| i.time);
        if self.settings.motion {
            for (id, n) in &self.doc.nodes {
                if let Some(&from) = before.get(id).filter(|p| **p != n.pos) {
                    self.flights.insert(*id, Flight { start: self.now, from, turn: false });
                }
            }
        }
    }

    pub fn finding(&self) -> bool {
        self.find.open
    }

    /// The parts of a sentence that Find has matched.
    pub fn found(&self, id: Id) -> &[(Range<usize>, bool)] {
        self.find.lit.get(&id).map_or(&[], Vec::as_slice)
    }

    fn open_find(&mut self) {
        note("Find");
        self.find.open = true;
        self.find.focus = true;
        self.find.rev = None;
    }

    fn close_find(&mut self) {
        self.find.open = false;
        self.find.matches.clear();
        self.find.lit.clear();
    }

    /// Brings the matches up to date with the writing and the words.
    fn refresh_find(&mut self) {
        if !self.find.open || self.find.rev == Some(self.rev) {
            return;
        }
        let f = &mut self.find;
        f.rev = Some(self.rev);
        f.matches = self.doc.find(&f.words);
        f.current = f.current.min(f.matches.len().saturating_sub(1));
        f.lit.clear();
        for (i, (id, r)) in f.matches.iter().enumerate() {
            f.lit.entry(*id).or_default().push((r.clone(), i == f.current));
        }
    }

    /// Goes to a match, counting `by` from the current one and round the ends.
    fn go_find(&mut self, by: isize) {
        self.canvas.stop_editing(&mut self.doc);
        self.touch();
        self.refresh_find();
        let n = self.find.matches.len();
        if n == 0 {
            return;
        }
        self.find.current = (self.find.current as isize + by).rem_euclid(n as isize) as usize;
        self.find.rev = None;
        self.refresh_find();
        let id = self.find.matches[self.find.current].0;
        self.review.selected = None;
        self.canvas.seek(&self.doc, id);
    }

    fn find_bar(&mut self, ctx: &Context) {
        let field = egui::Id::unique("find");
        if ctx.memory(|m| m.has_focus(field)) {
            let hit = |m, k| ctx.input_mut(|i| i.consume_key(m, k));
            if hit(Modifiers::SHIFT, Key::Enter) {
                self.go_find(-1);
            } else if hit(Modifiers::NONE, Key::Enter) {
                self.go_find(1);
            }
        }
        egui::Area::new(egui::Id::unique("find bar"))
            .order(egui::Order::Foreground)
            .anchor(Align2::CENTER_TOP, [0.0, 58.0])
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style()).inner_margin(8).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let edit = egui::TextEdit::singleline(&mut self.find.words)
                            .id(field)
                            .hint_text("Find in this piece")
                            .desired_width(210.0)
                            .show(ui);
                        if std::mem::take(&mut self.find.focus) {
                            edit.response.response.request_focus();
                            let mut s = edit.state;
                            let end = egui::text::CCursor::new(self.find.words.chars().count());
                            let all = egui::text::CCursorRange::two(egui::text::CCursor::new(0), end);
                            s.cursor.set_char_range(Some(all));
                            egui::TextEdit::store_state(ctx, field, s);
                        }
                        if edit.response.response.changed() {
                            self.find.current = 0;
                            self.find.rev = None;
                            self.go_find(0);
                        }
                        let n = self.find.matches.len();
                        let count = match n {
                            _ if self.find.words.trim().is_empty() => String::new(),
                            0 => "No matches".into(),
                            _ => format!("{} of {n}", self.find.current + 1),
                        };
                        ui.add_sized(
                            [78.0, 20.0],
                            egui::Label::new(egui::RichText::new(count).color(self.theme.muted)),
                        );
                        if ui.add_enabled(n > 0, egui::Button::new("‹")).on_hover_text("Previous").clicked() {
                            self.go_find(-1);
                        }
                        if ui.add_enabled(n > 0, egui::Button::new("›")).on_hover_text("Next").clicked() {
                            self.go_find(1);
                        }
                        if close_button(ui, &self.theme, "Find").clicked() {
                            self.close_find();
                        }
                    });
                });
            });
    }

    fn turn_all(&mut self, ctx: &Context) {
        let on = !self.reviewing();
        self.turn(ctx, None, on);
    }

    /// Does something with the paragraph in hand.
    fn para_here(&mut self, ctx: &Context, what: canvas::Para) {
        let groups = self.groups();
        let here = self.canvas.here();
        let g = here.and_then(|id| groups.iter().find(|g| g.nodes.contains(&id)));
        match (here, g) {
            (Some(id), Some(g)) if !g.loose || self.doc.is_clicked(g) => {
                self.canvas.para = Some((id, what));
            }
            (Some(_), _) => self.say(ctx, "Link it to another sentence first", false),
            _ => self.say(ctx, "Choose a paragraph first", false),
        }
    }

    /// Clicks or clacks only the paragraph in hand.
    fn turn_here(&mut self, ctx: &Context) {
        match self.canvas.here() {
            Some(id) => self.turn(ctx, Some(id), !self.doc.clicked.contains(&id)),
            None => self.say(ctx, "Choose a paragraph first", false),
        }
    }

    /// Text with its highlights and mark drawn in, before any zoom.
    pub fn text_job(&self, id: Id, n: &Node) -> LayoutJob {
        let mut job = LayoutJob::default();
        job.wrap.max_width = self.doc.width - 2.0 * canvas::PAD;
        self.append_text(&mut job, id, n, Color32::TRANSPARENT, false);
        job
    }

    pub fn append_text(&self, job: &mut LayoutJob, id: Id, n: &Node, background: Color32, quiet: bool) {
        let (t, size) = (&self.theme, self.settings.font_size);
        let base = TextFormat {
            font_id: fonts::text(size),
            line_height: Some((size * 1.48).round()),
            color: if quiet || n.mark == Mark::Cut { t.muted } else { t.text },
            background,
            underline: match n.mark {
                Mark::Keep => Stroke::new((size / 11.0).max(1.0), t.green),
                Mark::Rework => Stroke::new((size / 11.0).max(1.0), t.orange),
                _ => Stroke::NONE,
            },
            strikethrough: if n.mark == Mark::Cut { Stroke::new((size / 13.0).max(1.0), t.red) } else { Stroke::NONE },
            ..Default::default()
        };
        if n.text.is_empty() {
            job.append("", 0.0, base);
            return;
        }
        let found = self.found(id);
        let len = n.text.chars().count();
        let mut cuts: Vec<usize> =
            n.highlights.iter().chain(found.iter().map(|f| &f.0)).flat_map(|r| [r.start, r.end]).collect();
        cuts.extend([0, len]);
        cuts.retain(|c| *c <= len);
        cuts.sort_unstable();
        cuts.dedup();
        let at = |c| crate::model::byte_at(&n.text, c);
        for w in cuts.windows(2) {
            let mut look = base.clone();
            if n.highlights.iter().any(|h| h.contains(&w[0])) {
                look.background = t.marker();
            }
            if let Some((_, current)) = found.iter().find(|f| f.0.contains(&w[0])) {
                look.background = if *current { t.accent } else { alpha(t.accent, 0.34) };
                look.color = if *current { t.on_accent() } else { t.text };
            }
            job.append(&n.text[at(w[0])..at(w[1])], 0.0, look);
        }
    }

    // ---- spelling -----------------------------------------------------------

    /// Draws a wavy line under each misspelled word of a sentence, which starts
    /// at character `from` of what is drawn. Leaves out the word that ends at
    /// `typing`, since it may not be finished.
    pub fn paint_spelling(
        &self,
        p: &egui::Painter,
        at: egui::Pos2,
        g: &egui::Galley,
        id: Id,
        from: usize,
        typing: Option<usize>,
    ) {
        let Some(n) = self.doc.nodes.get(&id).filter(|n| n.mark != Mark::Cut) else { return };
        let z = self.canvas.zoom;
        if z < 0.45 {
            return;
        }
        for w in self.speller.wrong(&n.text).iter().filter(|w| typing != Some(w.end)) {
            wavy(p, at, g, w.start + from..w.end + from, Stroke::new((1.3 * z).max(1.0), self.theme.red), z);
        }
    }

    /// Remembers the word that was right-clicked, for the menu that opens.
    pub fn point_at_word(&mut self, id: Id, char: usize) {
        let text = self.doc.nodes.get(&id).map_or("", |n| &n.text);
        self.spelled = self.speller.at(text, char).map(|f| (id, f));
    }

    pub fn forget_word(&mut self) {
        self.spelled = None;
    }

    /// The top of the menu, for a word that was right-clicked.
    pub fn spelling_menu(&mut self, ui: &mut Ui) {
        let Some((id, f)) = self.spelled.clone() else { return };
        let ctx = ui.ctx().clone();
        if f.own {
            if ui.button(format!("Take “{}” out of your dictionary", f.word)).clicked() {
                self.set_own_word(&ctx, &f.word, false);
                ui.close();
            }
            ui.separator();
            return;
        }
        for idea in &f.ideas {
            if ui.button(egui::RichText::new(idea).strong()).clicked() {
                self.respell(id, &f, idea);
                ui.close();
            }
        }
        if f.ideas.is_empty() {
            ui.label(egui::RichText::new("No suggestions").color(self.theme.muted));
        }
        if ui.button(format!("Add “{}” to your dictionary", f.word)).clicked() {
            self.set_own_word(&ctx, &f.word, true);
            ui.close();
        }
        ui.separator();
    }

    fn respell(&mut self, id: Id, f: &spell::Found, to: &str) {
        // The sentence may have changed while the menu was open.
        let Some(n) = self.doc.nodes.get(&id) else { return };
        if self.speller.at(&n.text, f.chars.start).is_none_or(|now| now.chars != f.chars || now.word != f.word) {
            return;
        }
        note("Respell");
        let at = |c| crate::model::byte_at(&n.text, c);
        let text = format!("{}{to}{}", &n.text[..at(f.chars.start)], &n.text[at(f.chars.end)..]);
        self.checkpoint();
        self.doc.nodes.get_mut(&id).unwrap().set_text(text);
        self.canvas.back_to(id, f.chars.start + to.chars().count());
    }

    fn set_own_word(&mut self, ctx: &Context, word: &str, add: bool) {
        match self.speller.set_own(&self.store, word, add) {
            Err(e) => self.say(ctx, format!("Couldn't save your dictionary: {e}"), false),
            Ok(()) if add => {
                self.say(ctx, format!("Added “{word}”"), true);
                self.toast.as_mut().unwrap().offer = Some(Offer::Forget);
            }
            Ok(()) => self.say(ctx, format!("“{word}” is out of your dictionary"), false),
        }
    }

    /// `barred` cards have their paragraph's bar on top.
    pub fn paint_card(&self, p: &egui::Painter, rect: Rect, fill: Color32, zoom: f32, selected: bool, barred: bool) {
        let t = &self.theme;
        let r = (7.0 * zoom).clamp(2.0, 12.0);
        let r = if barred { theme::under_bar(r) } else { r.into() };
        let shade = alpha(Color32::BLACK, if t.dark { 0.30 } else { 0.13 });
        let shadow = rect.translate(vec2(1.5, 3.0) * zoom);
        p.add(egui::epaint::RectShape::filled(shadow, r, shade).with_blur_width(5.0 * zoom));
        p.rect_filled(rect, r, fill);
        theme::paint_grain(p, &self.grain, rect, r, self.settings.grain * if t.dark { 0.42 } else { 0.55 });
        let line = if selected { Stroke::new(2.0, t.accent) } else { Stroke::new(1.0, t.outline) };
        p.rect_stroke(rect, r, line, if selected { StrokeKind::Outside } else { StrokeKind::Middle });
    }

    pub fn paint_paper(&self, p: &egui::Painter, rect: Rect) {
        p.rect_filled(rect, 0.0, self.theme.bg);
        theme::paint_grain(p, &self.grain, rect, 0.0, self.settings.grain * if self.theme.dark { 0.24 } else { 0.30 });
    }

    // ---- files ------------------------------------------------------------

    fn save_now(&mut self) {
        if self.dirty_at.take().is_some() {
            let _ = self.saver.send.send(Job::Doc(self.name.clone(), Box::new(self.doc.clone())));
        }
        if std::mem::take(&mut self.settings_dirty) {
            let _ = self.saver.send.send(Job::Settings(self.settings.clone()));
        }
    }

    fn autosave(&mut self, ctx: &Context) {
        let now = ctx.input(|i| i.time);
        if self.dirty_at == Some(f64::INFINITY) {
            self.dirty_at = Some(now + SAVE_AFTER);
        }
        let left = !ctx.input(|i| i.focused);
        match self.dirty_at {
            Some(at) if now >= at || left => self.save_now(),
            Some(at) => ctx.request_repaint_after(Duration::from_secs_f64(at - now)),
            None if self.settings_dirty && !ctx.input(|i| i.pointer.any_down()) => self.save_now(),
            None => {}
        }
        while let Ok(news) = self.saver.news.try_recv() {
            match news {
                News::Failed(e) => {
                    // Keep trying: the work on screen is the only copy.
                    self.dirty_at = Some(now + 5.0);
                    self.say(ctx, format!("Couldn't save: {e}"), false);
                }
                News::File(name, sync) if name == self.name => {
                    let tell = std::mem::take(&mut self.tell);
                    if sync == Sync::Saved {
                        if tell {
                            self.say(ctx, format!("Saved {}", self.file_name()), false);
                        }
                    } else if sync != self.sync || tell {
                        self.warn(ctx, &sync);
                    }
                    self.sync = sync;
                }
                News::File(..) => {}
            }
        }
    }

    fn file_name(&self) -> String {
        let name = self.file.as_ref().and_then(|p| p.file_name());
        name.map_or_else(|| "the file".into(), |n| n.to_string_lossy().into_owned())
    }

    /// Says why the file isn't being saved to. The piece itself still is.
    fn warn(&mut self, ctx: &Context, sync: &Sync) {
        let (file, key) = (self.file_name(), keys(ctx, Modifiers::COMMAND, Key::S));
        let what = match sync {
            Sync::Alone | Sync::Saved => return,
            Sync::Missing => format!("{file} has moved or been deleted"),
            Sync::Changed => format!("Something else changed {file}, so it was left alone"),
            Sync::Failed(e) => format!("Couldn't save to {file}: {e}"),
        };
        note("The file can't be saved to");
        self.say(ctx, format!("{what}. Your work is safe in Clack. {key} picks where to save it."), false);
        if let Some(t) = &mut self.toast {
            t.until += 6.0;
        }
    }

    /// After opening a piece: says anything there is to say about its file.
    fn opened(&mut self, ctx: &Context, sync: Sync) {
        self.file = self.store.file_of(&self.name);
        if sync == Sync::Changed {
            // Both versions are kept, so all is well from here on.
            let what =
                format!("{} was changed somewhere else too. Your version is beside it in the menu.", self.file_name());
            self.say(ctx, what, false);
            self.sync = Sync::Saved;
        } else {
            self.warn(ctx, &sync);
            self.sync = sync;
        }
        self.tell = false;
    }

    fn open(&mut self, ctx: &Context, name: String, doc: Option<Doc>) {
        note("Open a piece");
        self.canvas.stop_editing(&mut self.doc);
        self.save_now();
        self.saver.flush();
        let (doc, sync) = match doc.map_or_else(|| self.store.open(&name), |d| Ok((d, Sync::Alone))) {
            Ok(found) => found,
            Err(e) => return self.say(ctx, format!("Couldn't open that one: {e}"), false),
        };
        self.doc = doc;
        self.writing = false;
        self.settings.last_doc = Some(name.clone());
        self.settings_dirty = true;
        self.name = name;
        self.undo.clear();
        self.redo.clear();
        self.canvas = canvas::State::default();
        self.review = Default::default();
        self.flights.clear();
        self.rev += 1;
        self.pieces = self.store.list();
        self.opened(ctx, sync);
    }

    fn new_piece(&mut self, ctx: &Context) {
        let name = self.store.fresh_name();
        self.open(ctx, name, Some(Doc::new("Untitled")));
        self.touch();
    }

    /// The title, without what file names can't hold.
    fn file_title(&self) -> String {
        self.doc.title.chars().map(|c| if r#"/\:*?"<>|"#.contains(c) { '-' } else { c }).collect()
    }

    fn export(&mut self, ctx: &Context, markdown: bool) {
        self.canvas.stop_editing(&mut self.doc);
        let ext = if markdown { "md" } else { "txt" };
        let clean = self.file_title();
        let body = self.doc.export();
        let text = if markdown { format!("# {}\n\n{body}\n", self.doc.title) } else { format!("{body}\n") };
        let ask = rfd::FileDialog::new().set_file_name(format!("{clean}.{ext}"));
        let Some(path) = self.file_window(|| ask.save_file()) else { return };
        match std::fs::write(&path, text) {
            Ok(()) => self.say(ctx, format!("Saved {}", path.file_name().unwrap_or_default().to_string_lossy()), false),
            Err(e) => self.say(ctx, format!("Couldn't export: {e}"), false),
        }
    }

    /// Saves everything, not just the text, to a file: cards, links, marks and
    /// the shelf. From then on the piece belongs to that file.
    pub fn save_as(&mut self, ctx: &Context, path: &std::path::Path) {
        note("Save as");
        if matches!(self.doc.title.trim(), "" | "Untitled")
            && let Some(stem) = path.file_stem()
        {
            self.doc.title = stem.to_string_lossy().into_owned();
            self.touch();
        }
        self.save_now();
        self.saver.flush();
        match self.store.save_as(&self.name, path, &self.doc) {
            Ok(()) => {
                // Anything the saver said was about the file before this one.
                while self.saver.news.try_recv().is_ok() {}
                (self.file, self.sync, self.tell) = (Some(path.into()), Sync::Saved, false);
                self.say(ctx, format!("Saved {}. Changes now save to it by themselves.", self.file_name()), false);
            }
            Err(e) => self.say(ctx, format!("Couldn't save there: {e}"), false),
        }
    }

    /// Opens a file to work in. Changes go back to it.
    pub fn open_file(&mut self, ctx: &Context, path: &std::path::Path) {
        note("Open a file");
        self.save_now();
        self.saver.flush();
        match self.store.take_in(path) {
            Ok(name) => {
                self.open(ctx, name, None);
                self.canvas.fit = true;
                if self.toast.is_none() {
                    self.say(ctx, format!("Opened {}", self.file_name()), false);
                }
            }
            Err(e) if matches!(e.kind(), std::io::ErrorKind::InvalidData | std::io::ErrorKind::UnexpectedEof) => {
                self.say(ctx, "That isn't a Clack file, or it's damaged", false)
            }
            Err(e) => self.say(ctx, format!("Couldn't open that file: {e}"), false),
        }
    }

    /// Saves to the piece's own file, or asks for one if it has none to use.
    fn save(&mut self, ctx: &Context) {
        if self.file.is_none() || self.sync.stuck() {
            return self.ask_save_as(ctx);
        }
        note("Save");
        self.tell = true;
        self.touch();
        self.save_now();
    }

    fn ask_save_as(&mut self, ctx: &Context) {
        let mut ask = rfd::FileDialog::new().add_filter("Clack", &["clck"]);
        if let Some(dir) = self.file.as_ref().and_then(|p| p.parent()).filter(|d| d.is_dir()) {
            ask = ask.set_directory(dir);
        }
        let ask = ask.set_file_name(format!("{}.clck", self.file_title()));
        if let Some(path) = self.file_window(|| ask.save_file()) {
            self.save_as(ctx, &path);
        }
    }

    fn ask_open_file(&mut self, ctx: &Context) {
        let ask = rfd::FileDialog::new().add_filter("Clack", &["clck", "clack"]);
        if let Some(path) = self.file_window(|| ask.pick_file()) {
            self.open_file(ctx, &path);
        }
    }

    fn copy_all(&mut self, ctx: &Context) {
        self.canvas.stop_editing(&mut self.doc);
        ctx.copy_text(self.doc.export());
        self.say(ctx, "Copied the text", false);
    }

    fn next_fix(&mut self, ctx: &Context) {
        let list = self.doc.to_fix();
        let current = self.canvas.current();
        let next = current.and_then(|c| list.iter().position(|i| *i == c)).map_or(0, |i| (i + 1) % list.len());
        if let Some(&id) = list.get(next) {
            if self.doc.clicked.contains(&id) {
                self.turn(ctx, Some(id), false);
            }
            self.canvas.edit(&mut self.doc, id, None);
        }
    }

    // ---- interface ----------------------------------------------------------

    fn shortcuts(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let cmd = Modifiers::COMMAND;
        let shift = cmd | Modifiers::SHIFT;
        let hit = |m, k| ctx.input_mut(|i| i.consume_shortcut(&KeyboardShortcut::new(m, k)));
        if hit(shift, Key::Enter) {
            self.turn_here(&ctx);
        } else if hit(cmd, Key::Enter) {
            self.turn_all(&ctx);
        }
        if hit(cmd, Key::D) {
            self.para_here(&ctx, canvas::Para::Done);
        }
        if hit(cmd, Key::J) {
            self.next_fix(&ctx);
        }
        if hit(cmd, Key::N) {
            self.new_piece(&ctx);
        }
        if hit(shift, Key::S) {
            self.ask_save_as(&ctx);
        } else if hit(cmd, Key::S) {
            self.save(&ctx);
        }
        if hit(cmd, Key::O) {
            self.ask_open_file(&ctx);
        }
        // Escape has already taken the keyboard from the search box by now. An
        // open card gets it first.
        if self.find.open && !self.canvas.is_editing() && hit(Modifiers::NONE, Key::Escape) {
            self.close_find();
        }
        if hit(cmd, Key::F) {
            self.open_find();
        }
        let back = hit(shift, Key::G);
        if back || hit(cmd, Key::G) {
            if self.find.open {
                self.go_find(if back { -1 } else { 1 });
            } else {
                self.open_find();
            }
        }
        if hit(shift, Key::C) {
            self.copy_all(&ctx);
        }
        // While typing, undo belongs to the text field.
        if !ctx.egui_wants_keyboard_input() {
            if hit(shift, Key::Z) || hit(cmd, Key::Y) {
                self.step_history(false);
            } else if hit(cmd, Key::Z) {
                self.step_history(true);
            }
        }
        if hit(cmd, Key::L) {
            self.tidy(&ctx);
        }
        if hit(cmd, Key::Num9) {
            self.canvas.fit = true;
        }
        let zoom = self.canvas.zoom;
        for (key, to) in
            [(Key::Equals, zoom * 1.2), (Key::Plus, zoom * 1.2), (Key::Minus, zoom / 1.2), (Key::Num0, 1.0)]
        {
            if hit(cmd, key) {
                self.canvas.zoom_to(to, self.canvas.rect.center());
            }
        }
        if hit(cmd, Key::Comma) {
            self.show_look ^= true;
        }
    }

    /// Does what was chosen from the menu bar.
    fn menus(&mut self, ctx: &Context) {
        let chosen: Vec<Do> = self.menu.1.try_iter().collect();
        for act in chosen {
            note(format!("Menu: {act:?}"));
            match act {
                Do::Press(modifiers, key) => ctx.input_mut(|i| {
                    i.events.push(egui::Event::Key {
                        key,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers,
                    });
                }),
                Do::Cut => ctx.send_viewport_cmd(egui::ViewportCommand::RequestCut),
                Do::Copy => ctx.send_viewport_cmd(egui::ViewportCommand::RequestCopy),
                Do::Paste => ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaste),
                Do::Export(markdown) => self.export(ctx, markdown),
                Do::Para(what) => self.para_here(ctx, what),
                Do::Review(on) => self.turn(ctx, None, on),
                Do::Shelf => self.show_shelf ^= true,
                Do::Keys => self.show_help ^= true,
                Do::Crashes => self.show_crashes(ctx),
                Do::Update => self.look_for_update(ctx),
            }
        }
    }

    /// Waits for one of the system's file windows. Menu keys pressed meanwhile
    /// were not meant for the canvas.
    fn file_window(&self, ask: impl FnOnce() -> Option<PathBuf>) -> Option<PathBuf> {
        let path = ask();
        self.menu.1.try_iter().for_each(drop);
        path
    }

    fn updates(&mut self, ctx: &Context) {
        if let Some(status) = self.updates.poll(ctx, self.settings.updates) {
            note(match &status {
                Status::Newest => "Update: none".into(),
                Status::Ready(v, _) => format!("Update: {v} is in place"),
                Status::ByHand(v) => format!("Update: {v} is out, but can't go here"),
                Status::Failed(_) => "Update: failed".to_string(),
            });
            self.say_update(ctx, &status);
        }
    }

    fn say_update(&mut self, ctx: &Context, status: &Status) {
        let (text, offer) = match status {
            Status::Newest => (format!("Clack {} is the newest there is", env!("CARGO_PKG_VERSION")), None),
            Status::Ready(v, _) => (format!("Clack {v} is ready for next time"), Some(Offer::Restart)),
            Status::ByHand(v) => (format!("Clack {v} is out"), Some(Offer::Download)),
            Status::Failed(e) => (format!("Couldn't look for a newer Clack: {e}"), None),
        };
        let until = ctx.input(|i| i.time) + if offer.is_some() { 12.0 } else { 5.0 };
        self.toast = Some(Toast { text, until, offer });
    }

    fn look_for_update(&mut self, ctx: &Context) {
        if let Some(found) = self.updates.found.clone() {
            return self.say_update(ctx, &found);
        }
        let text = self.updates.ask(ctx);
        self.say(ctx, text, false);
    }

    fn take_offer(&mut self, ctx: &Context, offer: Offer) {
        match offer {
            Offer::Undo => self.step_history(true),
            Offer::Forget => {
                if let Some((_, f)) = self.spelled.clone() {
                    self.set_own_word(ctx, &f.word, false);
                }
            }
            Offer::Restart => {
                if let Some(Status::Ready(_, app)) = &self.updates.found {
                    update::restart_as(app.clone());
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
            Offer::Download => {
                if let Err(e) = crash::open(update::page().as_ref()) {
                    self.say(ctx, format!("Couldn't open {}: {e}", update::page()), false);
                }
            }
        }
    }

    fn show_crashes(&mut self, ctx: &Context) {
        if let Err(e) = crash::open_folder(&self.store.crashes()) {
            self.say(ctx, format!("Couldn't open {}: {e}", self.store.crashes().display()), false);
        }
    }

    /// Lines everything up in columns. It all glides there.
    fn tidy(&mut self, ctx: &Context) {
        note("Tidy");
        self.checkpoint();
        // From where things are drawn, in case some are still on their way.
        let zoom = self.canvas.zoom;
        let from = self.places(ctx, |app, id| app.flight(id).1 / zoom);
        // The view stays as it is, and so does the card or paragraph in hand,
        // or else the one nearest the middle, so nobody loses their place.
        let view = self.canvas.rect;
        let seen = |id: &Id| {
            let at = self.canvas.to_screen(from[id]);
            Rect::from_min_size(at, vec2(self.doc.width, self.canvas.height(*id)) * zoom)
        };
        let shown = |id: &Id| self.doc.nodes.contains_key(id) && seen(id).intersects(view);
        let far = |id: &Id| seen(id).distance_to_pos(view.center());
        let near = self.doc.nodes.keys().copied().filter(shown).min_by(|a, b| far(a).total_cmp(&far(b)));
        let anchor = self.canvas.here().filter(shown).or(near);

        let heights = self.canvas.heights.clone();
        self.doc.tidy(&|id| heights.get(&id).copied().unwrap_or(80.0));
        self.touch();
        let mut to = self.places(ctx, |_, _| Vec2::ZERO);
        if let Some(id) = anchor {
            let by = [from[&id][0] - to[&id][0], from[&id][1] - to[&id][1]];
            for p in self.doc.nodes.values_mut().map(|n| &mut n.pos).chain(to.values_mut()) {
                *p = [p[0] + by[0], p[1] + by[1]];
            }
            self.touch();
        }

        let apart = |id: &Id| (from[id][0] - to[id][0]).abs().max((from[id][1] - to[id][1]).abs());
        if self.doc.nodes.keys().any(|id| apart(id) > 0.01) {
            self.play(Sound::File);
        }
        self.flights.clear();
        self.now = ctx.input(|i| i.time);
        if self.settings.motion {
            for (id, n) in &self.doc.nodes {
                let by = [from[id][0] - to[id][0], from[id][1] - to[id][1]];
                if by[0].abs().max(by[1].abs()) > 0.01 {
                    let from = [n.pos[0] + by[0], n.pos[1] + by[1]];
                    self.flights.insert(*id, Flight { start: self.now, from, turn: false });
                }
            }
        }
        ctx.request_repaint();
    }

    /// The top left of every card, or of the clicked paragraph it is in.
    fn places(&mut self, ctx: &Context, off: impl Fn(&App, Id) -> Vec2) -> HashMap<Id, [f32; 2]> {
        let mut all: HashMap<Id, [f32; 2]> = self.doc.nodes.iter().map(|(id, n)| (*id, n.pos)).collect();
        for g in self.groups().iter().filter(|g| self.doc.is_clicked(g)) {
            if let Some(s) = crate::review::lay(self, ctx, g, 0) {
                let at = self.canvas.to_world(s.rect.min + off(self, s.root) * self.canvas.zoom);
                all.extend(g.nodes.iter().map(|id| (*id, at)));
            }
        }
        for (id, p) in all.iter_mut().filter(|(id, _)| !self.doc.clicked.contains(id)) {
            let by = off(self, *id);
            *p = [p[0] + by.x, p[1] + by.y];
        }
        all
    }

    fn top_bar(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let bar = ui.max_rect();
        ui.horizontal_centered(|ui| {
            let shown: String = self.doc.title.chars().take(28).collect();
            // Clicks inside are for typing the title. Buttons close it themselves.
            let stay =
                egui::containers::menu::MenuConfig::new().close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
            let menu = egui::containers::menu::MenuButton::new(shown).config(stay);
            if menu.ui(ui, |ui| self.piece_menu(ui)).0.clicked() {
                self.pieces = self.store.list();
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.selectable_label(self.show_help, "Keys").clicked() {
                    self.show_help ^= true;
                }
                if ui.selectable_label(self.show_look, "Look").clicked() {
                    self.show_look ^= true;
                }
                if ui.selectable_label(self.find.open, "Find").clicked() {
                    if self.find.open {
                        self.close_find();
                    } else {
                        self.open_find();
                    }
                }
                let n = self.doc.shelf.len();
                let label = if n == 0 { "Shelf".into() } else { format!("Shelf ({n})") };
                if ui.selectable_label(self.show_shelf, label).clicked() {
                    self.show_shelf ^= true;
                }
            });
        });
        self.stage_strip(ui, &ctx, bar);
    }

    /// Where you are, and the way to the other one.
    fn stage_strip(&mut self, ui: &mut Ui, ctx: &Context, bar: Rect) {
        let t = self.theme.clone();
        let now = usize::from(self.reviewing());
        let (step, h) = (84.0, 28.0);
        let strip = Rect::from_center_size(bar.center(), vec2(step * 2.0, h));
        let p = ui.painter().clone();
        p.rect(strip, 8.0, theme::mix(t.panel, t.bg, 0.6), Stroke::new(1.0, t.outline), StrokeKind::Middle);
        let x = ctx.animate_value_with_time(
            egui::Id::unique("stage"),
            now as f32,
            if self.settings.motion { 0.12 } else { 0.0 },
        );
        let pill = Rect::from_min_size(strip.min + vec2(x * step, 0.0), vec2(step, h)).shrink(3.0);
        p.rect(pill, 6.0, t.accent, Stroke::new(1.0, t.outline), StrokeKind::Middle);
        for (i, label) in ["Write", "Review"].into_iter().enumerate() {
            let r = Rect::from_min_size(strip.min + vec2(i as f32 * step, 0.0), vec2(step, h));
            let resp = ui
                .interact(r, egui::Id::unique(("stage", i)), Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Stage: {label}")));
            let color = if i == now {
                t.on_accent()
            } else if resp.hovered() {
                t.text
            } else {
                t.muted
            };
            p.text(r.center(), Align2::CENTER_CENTER, label, egui::FontId::proportional(14.0), color);
            let hint = ["Break up every paragraph that isn't done", "Click every paragraph together"][i];
            if resp.on_hover_text(hint).clicked() {
                self.turn(ctx, None, i == 1);
            }
        }
    }

    fn piece_menu(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        ui.set_width(260.0);
        ui.label(egui::RichText::new("Title").small().color(self.theme.muted));
        let edge = egui::Frame::new()
            .fill(self.theme.bg)
            .stroke(Stroke::new(1.0, self.theme.outline))
            .corner_radius(5.0)
            .inner_margin(egui::Margin::symmetric(8, 5));
        let title = egui::TextEdit::singleline(&mut self.doc.title).desired_width(f32::INFINITY).frame(edge);
        let title = ui.add(title);
        if title.changed() {
            self.touch();
        }
        if title.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
            ui.close();
        }
        let (k, shifted) =
            (|k| keys(&ctx, Modifiers::COMMAND, k), keys(&ctx, Modifiers::COMMAND | Modifiers::SHIFT, Key::S));
        let where_to = match &self.file {
            Some(_) if self.sync.stuck() => format!("Not saving to {}", self.file_name()),
            Some(_) => format!("Saves to {}", self.file_name()),
            None => "Kept in Clack. Save it to make it a file.".into(),
        };
        let line = ui.label(egui::RichText::new(where_to).small().color(self.theme.muted));
        if let Some(path) = &self.file {
            line.on_hover_text(path.display().to_string());
        }
        ui.add_space(4.0);
        if ui.add(egui::Button::new("New piece").shortcut_text(k(Key::N))).clicked() {
            self.new_piece(&ctx);
            ui.close();
        }
        if ui.add(egui::Button::new("Open a file…").shortcut_text(k(Key::O))).clicked() {
            ui.close();
            self.ask_open_file(&ctx);
        }
        let save = if self.file.is_some() && !self.sync.stuck() { "Save" } else { "Save…" };
        let about = "One .clck file with everything: cards, links, marks and the shelf";
        if ui.add(egui::Button::new(save).shortcut_text(k(Key::S))).on_hover_text(about).clicked() {
            ui.close();
            self.save(&ctx);
        }
        if self.file.is_some()
            && ui
                .add(egui::Button::new("Save as…").shortcut_text(shifted))
                .on_hover_text("Carry on in a new file, and leave this one as it is")
                .clicked()
        {
            ui.close();
            self.ask_save_as(&ctx);
        }
        ui.separator();
        if ui.button("Copy all text").clicked() {
            self.copy_all(&ctx);
            ui.close();
        }
        if ui.button("Export as Markdown…").clicked() {
            ui.close();
            self.export(&ctx, true);
        }
        if ui.button("Export as plain text…").clicked() {
            ui.close();
            self.export(&ctx, false);
        }
        ui.separator();
        ui.label(egui::RichText::new("Your writing").small().color(self.theme.muted));
        let mut open = None;
        egui::ScrollArea::vertical().max_height(240.0).show(ui, |ui| {
            for (name, title) in &self.pieces {
                let title = if *name == self.name { &self.doc.title } else { title };
                if ui.selectable_label(*name == self.name, title).clicked() {
                    open = Some(name.clone());
                }
            }
        });
        if let Some(name) = open {
            if name != self.name {
                self.open(&ctx, name, None);
            }
            ui.close();
        }
        ui.separator();
        let update = match &self.updates.found {
            Some(Status::Ready(v, _)) => format!("Restart to get Clack {v}"),
            Some(Status::ByHand(v)) => format!("Download Clack {v}"),
            _ => "Check for updates".into(),
        };
        if ui.button(update).on_hover_text(concat!("This is Clack ", env!("CARGO_PKG_VERSION"))).clicked() {
            ui.close();
            match &self.updates.found {
                Some(Status::Ready(..)) => self.take_offer(&ctx, Offer::Restart),
                Some(Status::ByHand(_)) => self.take_offer(&ctx, Offer::Download),
                _ => self.look_for_update(&ctx),
            }
        }
        if ui.button("Show crash files").on_hover_text("Saved here if Clack ever closes by itself").clicked() {
            self.show_crashes(&ctx);
            ui.close();
        }
        if ui
            .button(if self.file.is_some() { "Take off this list" } else { "Delete this piece" })
            .on_hover_text(if self.file.is_some() {
                "The file you saved stays where it is."
            } else {
                "It moves to a \"deleted\" folder beside your writing."
            })
            .clicked()
        {
            self.save_now();
            self.saver.flush();
            let old = self.name.clone();
            if let Err(e) = self.store.retire(&old)
                && e.kind() != std::io::ErrorKind::NotFound
            {
                self.say(&ctx, format!("Couldn't delete: {e}"), false);
            } else {
                match self.store.list().into_iter().find(|p| self.store.load(&p.0).is_ok()) {
                    Some(p) => self.open(&ctx, p.0, None),
                    None => self.new_piece(&ctx),
                }
                self.say(&ctx, format!("Moved to {}", self.store.folder().join("deleted").display()), false);
            }
            ui.close();
        }
    }

    fn bottom_bar(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let bar = ui.max_rect();
        let writing = !self.reviewing();
        ui.horizontal_centered(|ui| {
            let groups = self.groups();
            let words = self.doc.words();
            let mut text = format!("{words} {}", if words == 1 { "word" } else { "words" });
            if words > 0 {
                let happy = self.doc.happy_words(&groups);
                text += &format!(" · {happy} happy · {} WIP", words - happy);
            }
            ui.label(egui::RichText::new(text).color(self.theme.muted))
                .on_hover_text("Happy words are in paragraphs you marked as done. The rest are work in progress.");
            let done = self.doc.in_text(&groups).filter(|g| self.doc.is_done(g)).count();
            if done > 0 {
                let all = self.doc.in_text(&groups).count();
                let text = if done == all { "All done".into() } else { format!("{done} of {all} done") };
                ui.label(egui::RichText::new(text).color(self.theme.text));
            }
            let fix = self.doc.to_fix().len();
            if fix > 0 && ui.button(format!("{fix} to fix")).on_hover_text("Go to the next one").clicked() {
                self.next_fix(&ctx);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Tidy").on_hover_text("Line the paragraphs up in columns").clicked() {
                    self.tidy(&ctx);
                }
                if ui.button("Show all").clicked() {
                    self.canvas.fit = true;
                }
                if !writing
                    && ui
                        .button("Copy text")
                        .on_hover_text("Ticked versions, without the sentences you marked cut")
                        .clicked()
                {
                    self.copy_all(&ctx);
                }
            });
        });
        let t = self.theme.clone();
        let base = Rect::from_center_size(bar.center(), vec2(176.0, 34.0));
        let resp =
            ui.interact(base, egui::Id::unique("go"), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
        let word = if writing { "Click" } else { "Clack" };
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{word} now")));
        let down = if resp.is_pointer_button_down_on() { 2.0 } else { 0.0 };
        let p = ui.painter();
        p.rect_filled(base.translate(vec2(0.0, 3.0)), 8.0, t.outline);
        let r = base.translate(vec2(0.0, down));
        let fill = if resp.hovered() { theme::mix(t.accent, Color32::WHITE, 0.12) } else { t.accent };
        p.rect_filled(r, 8.0, fill);
        theme::paint_grain(p, &self.grain, r, 8.0, self.settings.grain * 0.5);
        p.rect_stroke(r, 8.0, Stroke::new(1.0, t.outline), StrokeKind::Middle);
        let keys = keys(&ctx, Modifiers::COMMAND, Key::Enter);
        let mut job = LayoutJob::default();
        let ink = t.on_accent();
        job.append(word, 0.0, TextFormat::simple(egui::FontId::proportional(17.0), ink));
        job.append(
            &keys,
            10.0,
            TextFormat { valign: egui::Align::Center, ..TextFormat::simple(egui::FontId::proportional(12.0), ink) },
        );
        let g = p.layout_job(job);
        p.galley(r.center() - g.size() / 2.0, g, ink);
        if resp.clicked() {
            self.turn_all(&ctx);
        }
    }

    fn look_window(&mut self, ctx: &Context) {
        let mut open = self.show_look;
        let themes = self.themes.clone();
        panel(ctx, &self.theme.clone(), "Look", &mut open, 290.0, |ui| {
            // Shorter lists in a short window, so that the sliders still fit.
            let tall = ctx.content_rect().height();
            ui.label("Theme");
            egui::ScrollArea::vertical().id_salt("themes").max_height((tall - 626.0).clamp(84.0, 232.0)).show(
                ui,
                |ui| {
                    ui.spacing_mut().item_spacing.y = 3.0;
                    for t in &themes {
                        let on = t.name == self.theme.name;
                        let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::click());
                        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, t.name));
                        let edge =
                            if on { Stroke::new(2.0, self.theme.accent) } else { Stroke::new(1.0, self.theme.outline) };
                        ui.painter().rect(r.shrink(2.0), 6.0, t.bg, edge, StrokeKind::Middle);
                        ui.painter().text(
                            r.left_center() + vec2(12.0, 0.0),
                            Align2::LEFT_CENTER,
                            t.name,
                            egui::FontId::proportional(14.0),
                            t.text,
                        );
                        for (i, c) in [t.cards[0], t.cards[1], t.cards[2], t.accent].into_iter().enumerate() {
                            let at = r.right_center() - vec2(14.0 + (3 - i) as f32 * 15.0, 0.0);
                            ui.painter().circle(at, 5.5, c, Stroke::new(1.0, t.outline));
                        }
                        if resp.clicked() && !on {
                            self.theme = t.clone();
                            self.settings.theme = t.name.into();
                            self.settings_dirty = true;
                            t.apply(ctx);
                        }
                    }
                },
            );
            ui.separator();
            ui.label(format!("Font: {}", self.settings.font));
            let hint = if self.fonts.loading() { "Finding your fonts…" } else { "Search your fonts" };
            ui.add(egui::TextEdit::singleline(&mut self.font_search).hint_text(hint).desired_width(f32::INFINITY));
            let find = self.font_search.to_lowercase();
            let names: Vec<String> =
                self.fonts.names.iter().filter(|n| n.to_lowercase().contains(&find)).cloned().collect();
            let mut pick = None;
            egui::ScrollArea::vertical()
                .id_salt("fonts")
                .max_height((tall - 738.0).clamp(56.0, 120.0))
                .auto_shrink([false, true])
                .show_rows(ui, 24.0, names.len(), |ui, rows| {
                    for n in &names[rows] {
                        if ui.selectable_label(*n == self.settings.font, n).clicked() {
                            pick = Some(n.clone());
                        }
                    }
                });
            if let Some(n) = pick {
                if self.fonts.apply(ctx, &n) {
                    self.settings.font = n;
                } else {
                    self.settings.font = fonts::DEFAULT.into();
                    self.say(ctx, format!("{n} can't be drawn here, so this is Lora"), false);
                }
                self.settings_dirty = true;
            }
            ui.separator();
            let s = &mut self.settings;
            let mut changed = false;
            egui::Grid::new("sliders").num_columns(2).show(ui, |ui| {
                ui.label("Width").on_hover_text("How many characters fit across a card or a paragraph");
                changed |= ui
                    .add(
                        egui::Slider::new(&mut s.ch, 20.0..=80.0)
                            .step_by(1.0)
                            .suffix(" ch")
                            .update_while_editing(false),
                    )
                    .changed();
                ui.end_row();
                // Drag for a size, or click the number and type one.
                ui.label("Text size");
                let size = egui::Slider::new(&mut s.font_size, SIZES)
                    .step_by(0.5)
                    .suffix(" pt")
                    .custom_formatter(|n, _| n.to_string());
                changed |= ui.add(size.update_while_editing(false)).changed();
                ui.end_row();
                for (label, value, range) in [("Grain", &mut s.grain, 0.0..=1.0), ("Sound", &mut s.volume, 0.0..=1.0)] {
                    ui.label(label);
                    let r = ui.add(egui::Slider::new(value, range).show_value(false));
                    changed |= r.changed();
                    if label == "Sound"
                        && (r.drag_stopped() || r.clicked())
                        && let Some(a) = &self.audio
                    {
                        a.play(Sound::Click, *value);
                    }
                    ui.end_row();
                }
            });
            ui.horizontal(|ui| {
                ui.label("Spelling").on_hover_text("Right-click an underlined word for suggestions, or to add it");
                let now = egui::ComboBox::from_id_salt("spelling").selected_text(s.spelling.name());
                now.show_ui(ui, |ui| {
                    for e in English::ALL {
                        changed |= ui.selectable_value(&mut s.spelling, e, e.name()).changed();
                    }
                });
            });
            changed |= ui.checkbox(&mut s.justify, "Justify paragraphs").changed();
            changed |= ui.checkbox(&mut s.motion, "Animate click, clack and tidy").changed();
            changed |= ui
                .checkbox(&mut s.updates, "Keep Clack up to date")
                .on_hover_text("Fetches new versions from GitHub. Nothing you write is ever sent.")
                .changed();
            self.settings_dirty |= changed;
        });
        self.show_look = open;
    }

    fn shelf_window(&mut self, ctx: &Context) {
        let mut open = self.show_shelf;
        panel(ctx, &self.theme.clone(), "Shelf", &mut open, 300.0, |ui| {
            if self.doc.shelf.is_empty() {
                ui.label(
                    egui::RichText::new("Deleted sentences and the versions you don't keep wait here.")
                        .color(self.theme.muted),
                );
                return;
            }
            let mut back = None;
            let mut whole = None;
            let linked: HashMap<Id, usize> =
                self.doc.shelf_groups().iter().flat_map(|g| g.iter().map(|id| (*id, g.len()))).collect();
            egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
                for (i, s) in self.doc.shelf.iter().enumerate().rev() {
                    egui::Frame::new()
                        .fill(self.theme.card(s.node.color))
                        .stroke(Stroke::new(1.0, self.theme.outline))
                        .corner_radius(6)
                        .inner_margin(10)
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.label(egui::RichText::new(&s.node.text).font(fonts::text(14.0)));
                            ui.horizontal(|ui| {
                                if ui.button("Put back").clicked() {
                                    back = Some(i);
                                }
                                let with = linked[&s.id];
                                if with > 1 && ui.button(format!("Put all {with} linked back")).clicked() {
                                    whole = Some(s.id);
                                }
                            });
                        });
                }
            });
            ui.separator();
            ui.horizontal(|ui| {
                if ui.button("Put all back").clicked() {
                    self.checkpoint();
                    if !self.doc.shelf.is_empty() {
                        self.play(Sound::Add);
                    }
                    while self.doc.unshelve(0).is_some() {}
                }
                if ui.button("Empty shelf").clicked() {
                    self.checkpoint();
                    if !self.doc.shelf.is_empty() {
                        self.play(Sound::Remove);
                    }
                    self.doc.shelf.clear();
                    self.say(ctx, "Shelf emptied", true);
                }
            });
            if let Some(id) = whole {
                self.checkpoint();
                self.doc.unshelve_with(id);
                self.play(Sound::Add);
                if !self.doc.clicked.contains(&id) {
                    self.canvas.select(id);
                }
            }
            if let Some(i) = back {
                self.checkpoint();
                if let Some(id) = self.doc.unshelve(i) {
                    self.canvas.select(id);
                    self.play(Sound::Add);
                }
            }
        });
        self.show_shelf = open;
    }

    fn help_window(&mut self, ctx: &Context) {
        let mut open = self.show_help;
        panel(ctx, &self.theme.clone(), "Keys", &mut open, 350.0, |ui| {
            let c = |k| keys(ctx, Modifiers::COMMAND, k);
            let rows: Vec<(&str, String)> = vec![
                ("Click or clack everything", c(Key::Enter)),
                ("Click or clack this paragraph", keys(ctx, Modifiers::COMMAND | Modifiers::SHIFT, Key::Enter)),
                ("Mark this paragraph as done", c(Key::D)),
                ("New sentence", "Double-click".into()),
                ("Next sentence, or split at the cursor", "↩".into()),
                ("Try it another way", "⇧↩".into()),
                ("Start a new paragraph", "↩ on an empty card".into()),
                ("Move along the chain", "⇥, ⇧⇥".into()),
                ("Link", "Drag the dot under a card".into()),
                ("Unlink", "Click the middle of a line".into()),
                ("Move a whole paragraph", "Drag the bar on top".into()),
                ("Copy a card, sentence or paragraph", c(Key::C)),
                ("Remove a sentence or paragraph", "Click its ×, or ⌫".into()),
                ("More for a card or paragraph", "Right-click, or its … button".into()),
                ("Select several", "Drag, or ⇧ and click".into()),
                ("Move around", "Right-drag, or two fingers".into()),
                ("Zoom", format!("Mouse wheel, pinch, {}, {}", c(Key::Equals), c(Key::Minus))),
                ("Find, next, previous", format!("{}, ↩, ⇧↩", c(Key::F))),
                ("Next thing to fix", c(Key::J)),
                ("Save, open a file", format!("{}, {}", c(Key::S), c(Key::O))),
                ("Tidy, show all", format!("{}, {}", c(Key::L), c(Key::Num9))),
                ("In a paragraph: highlight", "Drag, or double-click".into()),
                ("In a paragraph: keep, rework, cut, clear", "1, 2, 3, 0".into()),
                ("In a paragraph: move between sentences", "← ↑ ↓ →".into()),
            ];
            egui::Grid::new("keys").num_columns(2).spacing([18.0, 7.0]).show(ui, |ui| {
                for (what, key) in rows {
                    ui.label(egui::RichText::new(what).size(13.5));
                    ui.label(egui::RichText::new(key).size(13.5).color(self.theme.muted));
                    ui.end_row();
                }
            });
        });
        self.show_help = open;
    }

    fn toast(&mut self, ctx: &Context) {
        let now = ctx.input(|i| i.time);
        let Some(t) = self.toast.as_ref().filter(|t| t.until > now) else {
            self.toast = None;
            return;
        };
        ctx.request_repaint_after(Duration::from_secs_f64(t.until - now));
        let (text, offer) = (t.text.clone(), t.offer);
        let mut taken = None;
        egui::Area::new(egui::Id::unique("toast"))
            .order(egui::Order::Foreground)
            .anchor(Align2::CENTER_BOTTOM, [0.0, -72.0])
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(text);
                        taken = offer.filter(|o| ui.button(o.name()).clicked());
                    });
                });
            });
        if let Some(offer) = taken {
            self.toast = None;
            self.take_offer(ctx, offer);
        }
    }
}

/// A wavy line under some characters, on whichever lines they are.
fn wavy(p: &egui::Painter, at: egui::Pos2, g: &egui::Galley, chars: Range<usize>, pen: Stroke, z: f32) {
    let mut n = 0;
    for r in &g.rows {
        let here = chars.start.max(n)..chars.end.min(n + r.glyphs.len());
        if here.start < here.end {
            let (a, b) = (&r.glyphs[here.start - n], &r.glyphs[here.end - 1 - n]);
            let from = at + r.pos.to_vec2() + vec2(a.pos.x, a.pos.y + 3.2 * z);
            let wide = b.max_x() - a.pos.x;
            let steps = (wide / (2.2 * z)).round().max(2.0) as usize;
            let dot = |i| from + vec2(wide * i as f32 / steps as f32, if i % 2 == 0 { 0.9 } else { -0.9 } * z);
            p.line((0..=steps).map(dot).collect(), pen);
        }
        n += r.glyphs.len() + usize::from(r.ends_with_newline);
    }
}

/// A small window that opens under the top-right buttons.
fn panel(ctx: &Context, th: &Theme, title: &str, open: &mut bool, width: f32, add: impl FnOnce(&mut Ui)) {
    if !*open {
        return;
    }
    egui::Window::new(title).title_bar(false).resizable(false).anchor(Align2::RIGHT_TOP, [-14.0, 62.0]).show(
        ctx,
        |ui| {
            ui.set_width(width);
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(title).size(19.0));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if close_button(ui, th, title).clicked() {
                        *open = false;
                    }
                });
            });
            ui.separator();
            add(ui);
        },
    );
}

/// A cross that lights up under the mouse.
fn close_button(ui: &mut Ui, th: &Theme, what: &str) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(Vec2::splat(26.0), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Close {what}")));
    let hot = resp.hovered() || resp.has_focus();
    if hot {
        let r = if resp.is_pointer_button_down_on() { r.shrink(1.0) } else { r };
        ui.painter().rect(r, 6.0, th.red, Stroke::new(1.0, th.outline), StrokeKind::Inside);
    }
    canvas::cross(ui.painter(), r.center(), 4.6, if hot { canvas::on_red(th) } else { th.text });
    resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text("Close")
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if self.fonts.poll()
            && self.settings.font != fonts::DEFAULT
            && !self.fonts.apply(&ctx, &self.settings.font.clone())
        {
            let missing = std::mem::replace(&mut self.settings.font, fonts::DEFAULT.into());
            self.say(&ctx, format!("{missing} isn't installed here, so this is Lora"), false);
        }
        self.speller.poll(&ctx, self.settings.spelling);
        self.fly(&ctx);
        self.menus(&ctx);
        self.shortcuts(ui);
        self.refresh_find();
        let size: Vec2 = ctx.content_rect().size();
        if (size - Vec2::from(self.settings.window)).length() > 1.0 && size.x > 100.0 {
            self.settings.window = size.into();
            self.settings_dirty = true;
        }
        let bar = egui::Frame::new().fill(self.theme.panel).inner_margin(egui::Margin::symmetric(14, 0));
        let edge = Stroke::new(1.0, self.theme.outline);
        let top = egui::Panel::top("top")
            .exact_size(48.0)
            .frame(bar)
            .show_separator_line(false)
            .show(ui, |ui| self.top_bar(ui));
        let low = egui::Panel::bottom("bottom")
            .exact_size(56.0)
            .frame(bar)
            .show_separator_line(false)
            .show(ui, |ui| self.bottom_bar(ui));
        egui::CentralPanel::no_frame().show(ui, |ui| canvas::show(self, ui));
        let p = ui.painter();
        p.hline(top.response.rect.x_range(), top.response.rect.bottom(), edge);
        p.hline(low.response.rect.x_range(), low.response.rect.top(), edge);
        if self.find.open {
            self.find_bar(&ctx);
        }
        if self.show_look {
            self.look_window(&ctx);
        }
        if self.show_shelf {
            self.shelf_window(&ctx);
        }
        if self.show_help {
            self.help_window(&ctx);
        }
        self.updates(&ctx);
        self.toast(&ctx);
        self.autosave(&ctx);
    }

    fn on_exit(&mut self) {
        self.canvas.stop_editing(&mut self.doc);
        self.settings.last_doc = Some(self.name.clone());
        self.settings_dirty = true;
        self.save_now();
        self.saver.flush();
    }
}

/// Ids that are still in the document.
pub fn alive(doc: &Doc, ids: &BTreeSet<Id>) -> BTreeSet<Id> {
    ids.iter().copied().filter(|i| doc.nodes.contains_key(i)).collect()
}
