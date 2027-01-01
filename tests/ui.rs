//! Drives the real window contents with real key and mouse events.

use clack::app::App;
use clack::audio::{Audio, Sound};
use clack::model::{Doc, Mark};
use clack::store::{Settings, Store};
use egui::{Event, Key, Modifiers, PointerButton, Pos2, pos2, vec2};
use egui_kittest::{Harness, kittest::Queryable};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

fn folder() -> PathBuf {
    static N: AtomicU32 = AtomicU32::new(0);
    let d = std::env::temp_dir().join(format!("clack-ui-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
    let _ = std::fs::remove_dir_all(&d);
    d
}

fn open(store: &Store) -> Harness<'static, App> {
    open_with(store, None)
}

fn open_with(store: &Store, audio: Option<Audio>) -> Harness<'static, App> {
    let store = store.clone();
    let mut h = Harness::builder()
        .with_size(vec2(1240.0, 800.0))
        .with_pixels_per_point(1.5)
        .with_max_steps(400)
        .with_step_dt(1.0 / 60.0)
        .build_eframe(move |cc| App::new(&cc.egui_ctx, store, audio));
    h.run_steps(5);
    h
}

fn with(doc: Doc) -> (Harness<'static, App>, Store) {
    let store = Store::at(folder());
    store.save("a", &doc).unwrap();
    (open(&store), store)
}

fn typed(h: &mut Harness<'_, App>, s: &str) {
    h.event(Event::Text(s.into()));
    h.run_steps(3);
}

fn key(h: &mut Harness<'_, App>, m: Modifiers, k: Key) {
    h.key_press_modifiers(m, k);
    h.run_steps(3);
}

fn button(h: &mut Harness<'_, App>, pos: Pos2, pressed: bool) {
    h.event(Event::PointerMoved(pos));
    h.event(Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
    h.step();
}

fn click(h: &mut Harness<'_, App>, pos: Pos2) {
    button(h, pos, true);
    button(h, pos, false);
    h.run_steps(2);
}

fn drag(h: &mut Harness<'_, App>, a: Pos2, b: Pos2) {
    h.event(Event::PointerMoved(a));
    h.run_steps(2);
    button(h, a, true);
    for i in 1..=6 {
        h.event(Event::PointerMoved(a + (b - a) * (i as f32 / 6.0)));
        h.step();
    }
    button(h, b, false);
    h.run_steps(3);
}

fn settle(h: &mut Harness<'_, App>) {
    h.run_steps(60);
}

fn shot(h: &mut Harness<'_, App>, name: &str) {
    if let Ok(dir) = std::env::var("CLACK_SHOTS") {
        h.render().unwrap().save(format!("{dir}/{name}.png")).unwrap();
    }
}

fn fan() -> Doc {
    let mut d = Doc::new("City essay");
    let ids = d.import(
        "The city was never quiet. It hummed through the walls at night. By morning, nobody remembered the noise.",
        [0.0, 0.0],
        6,
    );
    let v = d.add_variant(ids[1], 6);
    d.nodes.get_mut(&v).unwrap().text = "Even the parks had a pulse, low and steady, like a machine left on.".into();
    d.link(v, ids[2]);
    let w = d.add_variant(ids[1], 6);
    d.nodes.get_mut(&w).unwrap().text = "Silence was something you had to pay for.".into();
    d.link(w, ids[2]);
    d.tidy(&|_| 110.0);
    let more = d.import("I moved there in the spring. I told everyone it was for work.", [1100.0, 0.0], 6);
    d.nodes.get_mut(&more[1]).unwrap().color = 4;
    d
}

#[test]
fn write_a_paragraph_with_the_keyboard() {
    let (mut h, store) = with(Doc::new("Blank"));
    shot(&mut h, "empty");
    click(&mut h, pos2(400.0, 300.0));
    click(&mut h, pos2(400.0, 300.0));
    typed(&mut h, "First thought.");
    key(&mut h, Modifiers::NONE, Key::Enter);
    typed(&mut h, "Second one.");
    key(&mut h, Modifiers::SHIFT, Key::Enter);
    typed(&mut h, "Another take.");
    assert_eq!(h.state().doc.export(), "First thought. Second one.\n\nFirst thought. Another take.");
    shot(&mut h, "typing");
    // Enter part-way through splits; Backspace in an empty card steps back.
    key(&mut h, Modifiers::NONE, Key::Enter);
    key(&mut h, Modifiers::NONE, Key::Backspace);
    assert_eq!(h.state().doc.nodes.len(), 3);
    typed(&mut h, " Yes.");
    for _ in 0..5 {
        key(&mut h, Modifiers::NONE, Key::ArrowLeft);
    }
    key(&mut h, Modifiers::NONE, Key::Enter);
    assert!(h.state().doc.export().ends_with("First thought. Another take. Yes."));
    assert_eq!(h.state().doc.nodes.len(), 4);
    // It saved itself, without being asked.
    h.run_steps(80);
    std::thread::sleep(std::time::Duration::from_millis(200));
    assert_eq!(store.load("a").unwrap().nodes.len(), 4);
}

#[test]
fn click_untick_clack_and_undo() {
    let (mut h, _) = with(fan());
    settle(&mut h);
    shot(&mut h, "write");
    key(&mut h, Modifiers::COMMAND, Key::Enter);
    h.run_steps(4);
    shot(&mut h, "clicking");
    settle(&mut h);
    assert_eq!(h.state().doc.clicked.len(), 7);
    shot(&mut h, "review");
    let r = h.get_by_label("Keep version 2 of paragraph 1").rect();
    click(&mut h, r.center());
    assert_eq!(h.state().doc.unticked.len(), 1);
    shot(&mut h, "unticked");
    h.get_by_label("Clack now").click();
    h.run_steps(5);
    shot(&mut h, "clacking");
    settle(&mut h);
    let d = &h.state().doc;
    assert_eq!((d.clicked.len(), d.nodes.len(), d.shelf.len()), (0, 6, 1));
    assert_eq!(d.groups()[0].paths.len(), 2);
    shot(&mut h, "after");
    h.get_by_label("Undo").click();
    h.run_steps(3);
    let d = &h.state().doc;
    assert_eq!((d.clicked.len(), d.nodes.len(), d.unticked.len()), (7, 7, 1));
}

#[test]
fn flags_and_highlights_come_back_on_the_cards() {
    let (mut h, _) = with(fan());
    key(&mut h, Modifiers::COMMAND, Key::Enter);
    settle(&mut h);
    key(&mut h, Modifiers::NONE, Key::ArrowRight);
    key(&mut h, Modifiers::NONE, Key::Num1);
    key(&mut h, Modifiers::NONE, Key::ArrowRight);
    key(&mut h, Modifiers::NONE, Key::Num2);
    settle(&mut h);
    shot(&mut h, "marks");
    let marks: Vec<Mark> = h.state().doc.nodes.values().map(|n| n.mark).collect();
    assert_eq!(marks.iter().filter(|m| **m == Mark::Keep).count(), 1);
    assert_eq!(marks.iter().filter(|m| **m == Mark::Rework).count(), 1);
    key(&mut h, Modifiers::NONE, Key::Escape);
    // A rough drag inside the first line lights up whole words.
    let line = h.state().sentence_rects[&1];
    let z = h.state().canvas.zoom;
    drag(&mut h, line.left_center() + vec2(43.0, 0.0) * z, line.left_center() + vec2(102.0, 0.0) * z);
    let n = &h.state().doc.nodes[&1];
    assert_eq!(n.highlights.len(), 1);
    let lit: String = n.text.chars().skip(n.highlights[0].start).take(n.highlights[0].len()).collect();
    assert_eq!(lit, "city was");
    shot(&mut h, "highlight");
    key(&mut h, Modifiers::COMMAND, Key::Enter);
    settle(&mut h);
    shot(&mut h, "marked-cards");
    assert_eq!(h.state().doc.to_fix().len(), 2);
    h.get_by_label("2 to fix").click();
    h.run_steps(3);
    typed(&mut h, " Edited.");
    assert!(h.state().doc.nodes[&1].text.ends_with("quiet. Edited."));
}

#[test]
fn one_paragraph_clicks_and_clacks_by_itself() {
    let (mut h, _) = with(fan());
    settle(&mut h);
    let home = h.state().doc.nodes[&1].pos;
    h.get_by_label("Click paragraph 2").click();
    h.run_steps(5);
    shot(&mut h, "one-clicking");
    settle(&mut h);
    shot(&mut h, "one-clicked");
    // It eased into view, since its far side was off the edge.
    let last = h.state().sentence_rects[&7];
    assert!(last.right() < 1240.0, "{last:?}");
    assert_eq!(h.state().doc.clicked, [6, 7].into());
    // The other one is still cards, and can still be written in.
    let card = h.state().canvas.card_rect(&h.state().doc, 1).center();
    click(&mut h, card);
    typed(&mut h, "Still open. ");
    assert!(h.state().doc.nodes[&1].text.contains("Still open."));
    // The keys act on the paragraph in hand.
    key(&mut h, Modifiers::COMMAND | Modifiers::SHIFT, Key::Enter);
    settle(&mut h);
    assert_eq!(h.state().doc.clicked.len(), 7);
    h.get_by_label("Clack paragraph 2").click();
    settle(&mut h);
    assert_eq!(h.state().doc.clicked, [1, 2, 3, 4, 5].into());
    shot(&mut h, "other-clicked");
    for _ in 0..4 {
        key(&mut h, Modifiers::COMMAND, Key::Z);
    }
    assert!(h.state().doc.clicked.is_empty());
    assert_eq!(h.state().doc.nodes[&1].pos, home);
}

#[test]
fn a_clicked_paragraph_makes_room_and_moves() {
    let mut d = Doc::new("Row");
    for i in 0..4 {
        d.import("One short line. Then another one.", [i as f32 * 340.0, 0.0], 6);
    }
    let (mut h, _) = with(d);
    settle(&mut h);
    key(&mut h, Modifiers::COMMAND, Key::Enter);
    settle(&mut h);
    let mut x: Vec<f32> = (0..4).map(|i| h.state().doc.nodes[&(i * 2 + 1)].pos[0]).collect();
    let wide = h.state().doc.width;
    assert!(x.windows(2).all(|w| w[1] - w[0] > wide + 20.0), "{x:?}");
    // A second round finds the room already there.
    key(&mut h, Modifiers::COMMAND, Key::Enter);
    settle(&mut h);
    key(&mut h, Modifiers::COMMAND, Key::Enter);
    settle(&mut h);
    let again: Vec<f32> = (0..4).map(|i| h.state().doc.nodes[&(i * 2 + 1)].pos[0]).collect();
    assert_eq!(x, again);
    key(&mut h, Modifiers::COMMAND, Key::Num9);
    settle(&mut h);
    shot(&mut h, "row");
    // Its edge is a handle; both sentences travel together.
    let from = h.state().sentence_rects[&1].left_top() - vec2(6.0, 4.0);
    drag(&mut h, from, from + vec2(0.0, 60.0));
    let d = &h.state().doc;
    assert!(d.nodes[&1].pos[1] > 40.0 && d.nodes[&2].pos[1] - d.nodes[&1].pos[1] < 120.0);
    x[0] = d.nodes[&1].pos[0];
    assert!((x[0] - again[0]).abs() < 1.0);
}

#[test]
fn a_paragraph_has_a_menu_and_a_cross() {
    let (mut h, _) = with(fan());
    settle(&mut h);
    h.get_by_label("Remove paragraph 2").click();
    settle(&mut h);
    assert_eq!((h.state().doc.nodes.len(), h.state().doc.shelf.len()), (5, 2));
    h.get_by_label("Shelf (2)").click();
    settle(&mut h);
    shot(&mut h, "shelf");
    h.get_all_by_label("Put all 2 linked back").next().unwrap().click();
    settle(&mut h);
    assert_eq!(h.state().doc.groups().len(), 2);
    h.get_all_by_label("Shelf").next().unwrap().click();
    settle(&mut h);

    // The menu on cards.
    h.get_by_label("More for paragraph 2").click();
    settle(&mut h);
    shot(&mut h, "menu-cards");
    h.get_by_label("Duplicate").click();
    settle(&mut h);
    shot(&mut h, "duplicated");
    assert_eq!((h.state().doc.groups().len(), h.state().doc.nodes.len()), (3, 9));
    h.get_by_label("More for paragraph 3").click();
    settle(&mut h);
    h.get_by_label("Join onto ¶ 2").click();
    settle(&mut h);
    shot(&mut h, "joined");
    let line = "I moved there in the spring. I told everyone it was for work.";
    assert!(h.state().doc.export().ends_with(&format!("{line} {line}")));

    // The same menu on a clicked one, by right-clicking its text.
    h.get_by_label("Click paragraph 2").click();
    settle(&mut h);
    let id = *h.state().doc.clicked.first().unwrap();
    let pos = h.state().sentence_rects[&id].center();
    for pressed in [true, false] {
        h.event(Event::PointerMoved(pos));
        h.event(Event::PointerButton { pos, button: PointerButton::Secondary, pressed, modifiers: Modifiers::NONE });
        h.step();
    }
    settle(&mut h);
    shot(&mut h, "menu-sheet");
    h.get_by_label("Colour 5").click();
    settle(&mut h);
    let d = &h.state().doc;
    assert!(d.clicked.iter().all(|i| d.nodes[i].color == 4) && d.clicked.len() == 4);
    // Delete works on the one in hand.
    key(&mut h, Modifiers::NONE, Key::Delete);
    settle(&mut h);
    assert_eq!((h.state().doc.nodes.len(), h.state().doc.clicked.len()), (5, 0));
    key(&mut h, Modifiers::COMMAND, Key::Z);
    assert_eq!((h.state().doc.nodes.len(), h.state().doc.clicked.len()), (9, 4));
}

#[test]
fn a_piece_saves_to_a_file_and_opens_again() {
    let dir = folder();
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("City essay.clck");
    let (mut h, store) = with(fan());
    settle(&mut h);
    h.get_by_label("Click paragraph 1").click();
    settle(&mut h);
    h.get_by_label("Remove paragraph 2").click();
    settle(&mut h);
    let ctx = h.ctx.clone();
    h.state_mut().save_as(&ctx, &file);
    let saved = h.state().doc.clone();
    let bytes = std::fs::read(&file).unwrap();
    // It opens on another computer, as a piece of its own.
    let (mut other, _) = with(Doc::new("Mine"));
    let ctx = other.ctx.clone();
    other.state_mut().open_file(&ctx, &file);
    settle(&mut other);
    assert_eq!(other.state().doc, saved);
    assert_eq!((saved.clicked.len(), saved.shelf.len()), (5, 2));
    std::thread::sleep(std::time::Duration::from_millis(200));
    assert_eq!(other.state().store.list().len(), 2);
    assert_eq!(std::fs::read(&file).unwrap(), bytes);
    // Something else entirely changes nothing.
    std::fs::write(dir.join("bad.clck"), "{ nope").unwrap();
    let ctx = h.ctx.clone();
    h.state_mut().open_file(&ctx, &dir.join("bad.clck"));
    h.run_steps(3);
    h.get_by_label("That isn't a Clack file, or it's damaged");
    assert_eq!((h.state().doc.clone(), store.list().len()), (saved, 1));
    h.get_by_label("City essay").click();
    settle(&mut h);
    shot(&mut h, "piece-menu");
    h.get_by_label("Show crash files");
}

#[test]
fn left_drag_selects_and_right_drag_pans() {
    let (mut h, _) = with(fan());
    settle(&mut h);
    let card = |h: &Harness<'_, App>, id| h.state().canvas.card_rect(&h.state().doc, id);
    // Around the first paragraph's bottom card, holding the button down.
    let (a, b) = (card(&h, 3).left_top() - vec2(30.0, 12.0), card(&h, 3).right_bottom() + vec2(30.0, 30.0));
    h.event(Event::PointerMoved(a));
    button(&mut h, a, true);
    for i in 1..=5 {
        h.event(Event::PointerMoved(a + (b - a) * (i as f32 / 5.0)));
        h.step();
    }
    shot(&mut h, "marquee");
    button(&mut h, b, false);
    h.run_steps(3);
    let pan = h.state().canvas.pan;
    // The selection moves as one, and nothing else does.
    let was = h.state().doc.clone();
    let at = card(&h, 3).center();
    drag(&mut h, at, at + vec2(0.0, 50.0));
    let moved: Vec<u64> =
        was.nodes.keys().copied().filter(|i| h.state().doc.nodes[i].pos != was.nodes[i].pos).collect();
    assert_eq!((moved, h.state().canvas.pan), (vec![3], pan));

    // The right button pans, even from on top of a card or a paragraph.
    h.get_by_label("Click paragraph 2").click();
    settle(&mut h);
    let on_text = h.state().sentence_rects[&6].center();
    let on_label = h.get_by_label("¶ 2 · 13 words").rect().center();
    for start in [card(&h, 4).center(), on_text, on_label, pos2(600.0, 700.0)] {
        let (was, pan) = (h.state().doc.clone(), h.state().canvas.pan);
        let press = |pos, pressed| Event::PointerButton {
            pos,
            button: PointerButton::Secondary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        let end = start + vec2(40.0, -30.0);
        let moves = [start + vec2(20.0, 10.0), end].map(Event::PointerMoved);
        let first = [Event::PointerMoved(start), press(start, true)];
        for e in first.into_iter().chain(moves).chain([press(end, false)]) {
            h.event(e);
            h.step();
        }
        h.run_steps(5);
        let by = h.state().canvas.pan - pan;
        assert!((by - vec2(40.0, -30.0)).length() < 1.0, "{by:?} from {start:?}");
        assert_eq!(h.state().doc, was);
        assert!(h.query_by_label("Duplicate").is_none() && h.query_by_label("Try it another way").is_none());
        // Back again, so the next one starts in the same place.
        h.state_mut().canvas.pan = pan;
        h.run_steps(2);
    }
}

#[test]
fn find_goes_through_cards_and_paragraphs() {
    let mut d = fan();
    // Far off the edge, and clicked together.
    d.import("Miles away. The last quiet place.", [4000.0, 900.0], 6);
    let far = d.groups().last().unwrap().clone();
    d.click(&far);
    let (mut h, _) = with(d);
    settle(&mut h);
    let before = h.state().doc.clone();
    key(&mut h, Modifiers::COMMAND, Key::F);
    settle(&mut h);
    typed(&mut h, "QUIET");
    settle(&mut h);
    h.get_by_label("1 of 2");
    shot(&mut h, "find");
    let view = h.state().canvas.rect;
    assert!(view.contains_rect(h.state().canvas.card_rect(&h.state().doc, 1)));
    key(&mut h, Modifiers::NONE, Key::Enter);
    settle(&mut h);
    h.get_by_label("2 of 2");
    shot(&mut h, "find-paragraph");
    let hit = h.state().sentence_rects[&9];
    assert!(hit.center().distance(view.center()) < 40.0, "{hit:?}");
    // Round to the start, back again, and keep typing without clicking.
    key(&mut h, Modifiers::NONE, Key::Enter);
    h.get_by_label("1 of 2");
    key(&mut h, Modifiers::SHIFT, Key::Enter);
    h.get_by_label("2 of 2");
    typed(&mut h, " zebra");
    h.get_by_label("No matches");
    key(&mut h, Modifiers::NONE, Key::Enter);
    key(&mut h, Modifiers::NONE, Key::Escape);
    settle(&mut h);
    assert!(!h.state().finding() && h.state().found(1).is_empty());
    assert_eq!(h.state().doc, before);
}

/// One written card, and an empty one just added beside it: (written, empty).
fn with_an_empty_card() -> (Harness<'static, App>, u64, u64) {
    let mut d = Doc::new("Empty");
    let one = d.add("One.", [0.0, 0.0], 0);
    let (mut h, _) = with(d);
    settle(&mut h);
    let at = h.state().canvas.card_rect(&h.state().doc, one).center() + vec2(-330.0, 180.0);
    click(&mut h, at);
    click(&mut h, at);
    let empty = *h.state().doc.nodes.keys().last().unwrap();
    assert_ne!(one, empty);
    (h, one, empty)
}

#[test]
fn an_edge_from_an_empty_card() {
    let (mut h, one, empty) = with_an_empty_card();
    let card = |h: &Harness<'_, App>, id| h.state().canvas.card_rect(&h.state().doc, id);
    let (a, b) = (card(&h, empty).center_bottom(), card(&h, one).center());
    drag(&mut h, a, b);
    settle(&mut h);
    assert_eq!(h.state().doc.links, vec![(empty, one)]);
    // It is still open, so the words can come now.
    typed(&mut h, "Zero.");
    assert_eq!(h.state().doc.export(), "Zero. One.");
}

#[test]
fn an_edge_to_an_empty_card() {
    let (mut h, one, empty) = with_an_empty_card();
    let card = |h: &Harness<'_, App>, id| h.state().canvas.card_rect(&h.state().doc, id);
    let (a, b) = (card(&h, one).center_bottom(), card(&h, empty).center());
    drag(&mut h, a, b);
    settle(&mut h);
    assert_eq!(h.state().doc.links, vec![(one, empty)]);
    typed(&mut h, "Two.");
    assert_eq!(h.state().doc.export(), "One. Two.");
}

#[test]
fn an_edge_from_an_empty_card_to_nowhere() {
    let (mut h, _, empty) = with_an_empty_card();
    let a = h.state().canvas.card_rect(&h.state().doc, empty).center_bottom();
    drag(&mut h, a, a + vec2(60.0, 90.0));
    typed(&mut h, "Later.");
    // Linked by hand, so it stays although it has no words yet.
    assert_eq!((h.state().doc.nodes.len(), h.state().doc.links.len()), (3, 1));
    click(&mut h, pos2(1100.0, 650.0));
    settle(&mut h);
    shot(&mut h, "empty-linked");
    assert!(h.state().doc.nodes.contains_key(&empty));
    // It can still be removed on purpose.
    let at = h.state().canvas.card_rect(&h.state().doc, empty).center();
    click(&mut h, at);
    key(&mut h, Modifiers::NONE, Key::Backspace);
    settle(&mut h);
    assert!(!h.state().doc.nodes.contains_key(&empty));
}

#[test]
fn leaving_an_empty_card_any_way_is_safe() {
    for way in 0..9 {
        let (mut h, _) = with(fan());
        settle(&mut h);
        // An empty card at the end of the first paragraph.
        let end = h.state().canvas.card_rect(&h.state().doc, 3).center();
        click(&mut h, end);
        key(&mut h, Modifiers::COMMAND, Key::ArrowDown);
        key(&mut h, Modifiers::NONE, Key::Enter);
        assert_eq!(h.state().doc.nodes.len(), 8);
        match way {
            0 => h.get_by_label("¶ 2 · 13 words").click(),
            1 => h.get_by_label("Click paragraph 2").click(),
            2 => h.get_by_label("Remove paragraph 1").click(),
            3 => h.get_by_label("More for paragraph 2").click(),
            4 => h.get_by_label("Remove: The city was never quiet.").click(),
            5 => key(&mut h, Modifiers::SHIFT, Key::Tab),
            6 => key(&mut h, Modifiers::COMMAND, Key::F),
            7 => key(&mut h, Modifiers::COMMAND | Modifiers::SHIFT, Key::Enter),
            _ => key(&mut h, Modifiers::COMMAND, Key::Enter),
        }
        settle(&mut h);
        key(&mut h, Modifiers::COMMAND, Key::Enter);
        settle(&mut h);
        key(&mut h, Modifiers::COMMAND, Key::Enter);
        settle(&mut h);
    }
}

#[test]
fn copy_takes_whatever_is_in_hand() {
    let (mut h, _) = with(fan());
    settle(&mut h);
    let copied = |h: &mut Harness<'_, App>| {
        h.event(Event::Copy);
        h.step();
        let out = h.output().platform_output.commands.iter().find_map(|c| match c {
            egui::OutputCommand::CopyText(t) => Some(t.clone()),
            _ => None,
        });
        h.run_steps(2);
        out.unwrap_or_default()
    };
    // An open card, with nothing in it selected, then with some of it.
    let card = h.state().canvas.card_rect(&h.state().doc, 1).center();
    click(&mut h, card);
    assert_eq!(copied(&mut h), "The city was never quiet.");
    key(&mut h, Modifiers::COMMAND, Key::ArrowUp);
    for _ in 0..8 {
        key(&mut h, Modifiers::SHIFT, Key::ArrowRight);
    }
    assert_eq!(copied(&mut h), "The city");
    // A whole paragraph by its bar, as cards and then clicked.
    let line = "I moved there in the spring. I told everyone it was for work.";
    h.get_by_label("¶ 2 · 13 words").click();
    settle(&mut h);
    assert_eq!(copied(&mut h), line);
    h.get_by_label("Click paragraph 2").click();
    settle(&mut h);
    assert_eq!(copied(&mut h), line);
    // One sentence of it.
    // It runs onto a second line, so go by the end of it.
    let at = h.state().sentence_rects[&7].left_bottom() + vec2(12.0, -6.0);
    click(&mut h, at);
    assert_eq!(copied(&mut h), "I told everyone it was for work.");
    // The search box keeps its own copying.
    key(&mut h, Modifiers::COMMAND, Key::F);
    typed(&mut h, "city");
    key(&mut h, Modifiers::COMMAND, Key::A);
    assert_eq!(copied(&mut h), "city");
}

#[test]
fn a_paragraph_can_be_done() {
    let (mut h, _) = with(fan());
    settle(&mut h);
    h.get_by_label("Paragraph 2 is done").click();
    settle(&mut h);
    h.get_by_label("1 of 2 done");
    let total = h.state().doc.words();
    h.get_by_label(&format!("{total} words · 13 happy · {} WIP", total - 13));
    shot(&mut h, "done");
    // Still done once clicked, and the keys work on the one in hand.
    h.get_by_label("Click paragraph 2").click();
    settle(&mut h);
    h.get_by_label("1 of 2 done");
    let card = h.state().canvas.card_rect(&h.state().doc, 1).center();
    click(&mut h, card);
    key(&mut h, Modifiers::COMMAND, Key::D);
    settle(&mut h);
    h.get_by_label("All done");
    h.get_by_label_contains("0 WIP");
    shot(&mut h, "all-done");
    h.get_by_label("Paragraph 1 is done").click();
    settle(&mut h);
    h.get_by_label("1 of 2 done");
    key(&mut h, Modifiers::COMMAND, Key::Z);
    settle(&mut h);
    h.get_by_label("All done");
}

#[test]
fn done_paragraphs_stay_together() {
    let (mut h, _) = with(fan());
    settle(&mut h);
    let label = |h: &mut Harness<'_, App>, l: &str| {
        h.get_by_label(l).click();
        settle(h);
        h.state().doc.clicked.iter().copied().collect::<Vec<_>>()
    };
    label(&mut h, "Paragraph 2 is done");
    assert_eq!(label(&mut h, "Stage: Review").len(), 7);
    // Write breaks up the other one, and so does the big button.
    assert_eq!(label(&mut h, "Stage: Write"), [6, 7]);
    shot(&mut h, "done-stays");
    assert_eq!(label(&mut h, "Click now").len(), 7);
    assert_eq!(label(&mut h, "Clack now"), [6, 7]);
    // Its own button still opens it.
    label(&mut h, "Show all");
    assert!(label(&mut h, "Clack paragraph 2").is_empty());
    // With all of them done nothing moves, but you are back to writing.
    label(&mut h, "Paragraph 1 is done");
    assert_eq!(label(&mut h, "Stage: Review").len(), 7);
    assert_eq!(label(&mut h, "Stage: Write").len(), 7);
    h.get_by_label("Click now");
    assert_eq!(label(&mut h, "Stage: Review").len(), 7);
    h.get_by_label("Clack now");
}

#[test]
fn the_cross_removes_a_card() {
    let (mut h, _) = with(fan());
    settle(&mut h);
    let at = h.get_by_label("Remove: By morning, nobody remembered the noise.").rect().center();
    click(&mut h, at);
    settle(&mut h);
    shot(&mut h, "removed");
    let d = &h.state().doc;
    assert_eq!((d.nodes.len(), d.shelf.len()), (6, 1));
    h.get_by_label("Undo").click();
    h.run_steps(3);
    assert_eq!(h.state().doc.nodes.len(), 7);
    // Also while the card is open, and in the middle of a paragraph.
    let card = h.state().canvas.card_rect(&h.state().doc, 2).center();
    click(&mut h, card);
    h.get_by_label("Remove: It hummed through the walls at night.").click();
    h.run_steps(3);
    assert!(h.state().doc.links.contains(&(1, 3)) && !h.state().doc.nodes.contains_key(&2));
}

#[test]
fn drag_cards_and_draw_links() {
    let mut d = Doc::new("Links");
    d.add("One.", [0.0, 0.0], 0);
    d.add("Two.", [400.0, 200.0], 1);
    let (mut h, _) = with(d);
    settle(&mut h);
    let a = h.state().canvas.card_rect(&h.state().doc, 1);
    let b = h.state().canvas.card_rect(&h.state().doc, 2);
    drag(&mut h, a.center_bottom(), b.center());
    assert_eq!(h.state().doc.links, vec![(1, 2)]);
    let before = h.state().doc.nodes[&2].pos;
    drag(&mut h, b.center(), b.center() + vec2(60.0, 40.0));
    let after = h.state().doc.nodes[&2].pos;
    assert!(
        (after[0] - before[0] - 60.0).abs() < 1.5 && (after[1] - before[1] - 40.0).abs() < 1.5,
        "{before:?} {after:?}"
    );
    key(&mut h, Modifiers::COMMAND, Key::Z);
    assert_eq!(h.state().doc.nodes[&2].pos, before);
    // Let go over nothing: a new linked card is waiting for words.
    drag(&mut h, b.center_bottom(), b.center_bottom() + vec2(-60.0, 90.0));
    typed(&mut h, "Three.");
    assert_eq!(h.state().doc.export(), "One. Two. Three.");
}

#[test]
fn paste_breaks_text_into_cards() {
    let (mut h, _) = with(Doc::new("Paste"));
    h.event(Event::Paste("One here. Two here.\n\nNew para. With more. And more.".into()));
    settle(&mut h);
    shot(&mut h, "paste");
    let d = &h.state().doc;
    assert_eq!((d.nodes.len(), d.groups().len()), (5, 2));
    assert_eq!(d.export(), "One here. Two here.\n\nNew para. With more. And more.");
    key(&mut h, Modifiers::COMMAND, Key::Z);
    assert!(h.state().doc.nodes.is_empty());
}

#[test]
fn panels_and_themes() {
    let (mut h, _) = with(fan());
    h.get_by_label("Look").click();
    settle(&mut h);
    shot(&mut h, "look");
    h.get_by_label("Everforest Light Hard").click();
    settle(&mut h);
    assert_eq!(h.state().theme.name, "Everforest Light Hard");
    h.get_all_by_label("Look").next().unwrap().click();
    h.get_by_label("Keys").click();
    settle(&mut h);
    shot(&mut h, "keys");
    h.ctx.set_os(egui::os::OperatingSystem::Mac);
    settle(&mut h);
    h.get_by_label("⇧⌘↩");
    shot(&mut h, "keys-mac");
}

#[test]
fn every_theme_draws() {
    let (h, store) = with(fan());
    drop(h);
    for t in clack::theme::all() {
        store.save_settings(&Settings { theme: t.name.into(), ..Default::default() }).unwrap();
        if std::env::var("CLACK_SHOTS").is_ok() {
            let mut h = open(&store);
            settle(&mut h);
            shot(&mut h, &format!("theme-{}", t.name.replace(' ', "-")));
        }
    }
}

#[test]
fn steady_typing_still_saves() {
    let (mut h, store) = with(Doc::new("Busy"));
    click(&mut h, pos2(400.0, 300.0));
    click(&mut h, pos2(400.0, 300.0));
    for _ in 0..40 {
        typed(&mut h, "ha ");
    }
    std::thread::sleep(std::time::Duration::from_millis(200));
    assert!(store.load("a").unwrap().words() > 10);
}

#[test]
fn first_run_welcomes() {
    let mut h = open(&Store::at(folder()));
    settle(&mut h);
    shot(&mut h, "welcome");
    assert!(h.state().doc.nodes.len() > 3);
}

/// Frame time with far more writing than anyone would put on one canvas.
#[test]
#[ignore = "a measurement; run it in release"]
fn frame_time() {
    let mut d = Doc::new("Big");
    let para = "This is a sentence of quite ordinary length for a report. ".repeat(10);
    d.import(&vec![para; 50].join("\n\n"), [0.0, 0.0], 6);
    let (mut h, _) = with(d);
    settle(&mut h);
    for stage in ["write", "review"] {
        let start = std::time::Instant::now();
        for i in 0..200 {
            h.event(Event::PointerMoved(pos2(300.0 + i as f32, 300.0)));
            h.step();
        }
        println!("{stage}: {:.2} ms a frame, 500 sentences", start.elapsed().as_secs_f64() * 5.0);
        key(&mut h, Modifiers::COMMAND, Key::Enter);
        settle(&mut h);
    }
}

/// Uses the app at random. `CLACK_MONKEY=first..last` picks the seeds.
#[test]
fn nothing_random_crashes_it() {
    let seeds = std::env::var("CLACK_MONKEY").unwrap_or_else(|_| "1..5".into());
    let (a, z) = seeds.split_once("..").unwrap();
    for seed in a.parse::<u64>().unwrap()..z.parse::<u64>().unwrap() {
        let mut state = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
        let mut roll = move |n: u64| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state >> 11) % n
        };
        let (mut h, _) = with(fan());
        h.state_mut().settings.justify = seed % 2 == 1;
        h.run_steps(5);
        for step in 0..250 {
            // Mostly on cards and their buttons. Never the title menu, which
            // opens real file windows.
            let ids: Vec<u64> = h.state().doc.nodes.keys().copied().collect();
            let mut spot = || {
                let any = pos2(20.0 + roll(1200) as f32, 60.0 + roll(735) as f32);
                if ids.is_empty() || roll(3) == 0 {
                    return any;
                }
                let r = h.state().canvas.card_rect(&h.state().doc, ids[roll(ids.len() as u64) as usize]);
                let p = match roll(6) {
                    0 | 1 => r.center_bottom(),
                    2 => r.right_top() + vec2(-10.0, 10.0),
                    3 => r.left_top() + vec2(20.0 + roll(260) as f32, -14.0),
                    _ => r.center(),
                };
                if p.x > 10.0 && p.x < 1230.0 && p.y > 60.0 && p.y < 795.0 { p } else { any }
            };
            let (p, q) = (spot(), spot());
            let what = roll(16);
            let trace = format!("seed {seed}, step {step}, action {what}, {p:?} to {q:?}");
            let done = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| match what {
                0 | 1 => click(&mut h, p),
                2 => {
                    click(&mut h, p);
                    click(&mut h, p);
                }
                3..=5 => drag(&mut h, p, q),
                6 => {
                    for pressed in [true, false] {
                        let (button, modifiers) = (PointerButton::Secondary, Modifiers::NONE);
                        h.event(Event::PointerMoved(p));
                        h.event(Event::PointerButton { pos: p, button, pressed, modifiers });
                        h.step();
                    }
                }
                7 | 8 => typed(&mut h, ["Hm. ", "é", "the ", "Two. Three."][roll(4) as usize]),
                14 => {
                    use egui::{MouseWheelSource::Wheel, MouseWheelUnit::Line, TouchPhase::Move};
                    let (delta, modifiers) = (vec2(0.0, roll(9) as f32 - 4.0), Modifiers::NONE);
                    h.event(Event::PointerMoved(p));
                    h.event(Event::MouseWheel { unit: Line, delta, phase: Move, source: Wheel, modifiers });
                }
                15 => h.state_mut().settings.ch = 20.0 + roll(61) as f32,
                9 => h.event(Event::Paste("A b. C d.\n\nE f.".into())),
                10 | 11 => {
                    let k =
                        [Key::Enter, Key::Backspace, Key::Delete, Key::Tab, Key::Escape, Key::ArrowRight, Key::Num2];
                    let m = if roll(3) == 0 { Modifiers::SHIFT } else { Modifiers::NONE };
                    key(&mut h, m, k[roll(7) as usize]);
                }
                _ => {
                    let k = [Key::Enter, Key::Z, Key::Y, Key::L, Key::J, Key::F, Key::A, Key::Num9, Key::G, Key::D];
                    let m = if roll(3) == 0 { Modifiers::SHIFT } else { Modifiers::NONE };
                    key(&mut h, Modifiers::COMMAND | m, k[roll(10) as usize]);
                }
            }));
            assert!(done.is_ok(), "{trace}");
            h.run_steps(roll(4) as usize);
        }
    }
}

#[test]
fn the_bar_moves_the_whole_tree() {
    let (mut h, _) = with(fan());
    settle(&mut h);
    let by = vec2(60.0, 90.0);
    for clicked in [false, true] {
        if clicked {
            h.get_by_label("Click paragraph 1").click();
            settle(&mut h);
        }
        let tree = h.state_mut().groups()[0].nodes.clone();
        assert!(tree.len() > 3);
        let was = h.state().doc.clone();
        let bar = h.get_by_label_contains("¶ 1 ·").rect();
        let at = bar.left_center() + vec2(bar.width() * 0.45, 0.0);
        drag(&mut h, at, at + by);
        settle(&mut h);
        let zoom = h.state().canvas.zoom;
        for (id, n) in &was.nodes {
            let now = h.state().doc.nodes[id].pos;
            let gone = vec2(now[0] - n.pos[0], now[1] - n.pos[1]) * zoom;
            let want = if tree.contains(id) { by } else { vec2(0.0, 0.0) };
            assert!((gone - want).length() < 2.0, "card {id} moved {gone:?}, not {want:?} (clicked: {clicked})");
        }
    }
}

#[test]
fn a_hand_shows_what_can_be_moved() {
    use egui::CursorIcon::{Default, Grab, Grabbing, PointingHand, Text};
    let (mut h, _) = with(fan());
    settle(&mut h);
    let at = |h: &mut Harness<'_, App>, p: Pos2| {
        h.event(Event::PointerMoved(p));
        h.run_steps(3);
        h.output().platform_output.cursor_icon
    };
    let card = h.state().canvas.card_rect(&h.state().doc, 1);
    let bar = h.get_by_label_contains("¶ 1 ·").rect();
    let bar = bar.left_center() + vec2(bar.width() * 0.45, 0.0);
    assert_eq!(at(&mut h, pos2(600.0, 720.0)), Default);
    for p in [card.center(), bar] {
        assert_eq!(at(&mut h, p), Grab);
        button(&mut h, p, true);
        assert_eq!(at(&mut h, p), Grabbing);
        assert_eq!(at(&mut h, p + vec2(30.0, 0.0)), Grabbing);
        assert_eq!(at(&mut h, p), Grabbing);
        button(&mut h, p, false);
        assert_eq!(at(&mut h, p), Grab);
    }
    let cross = h.get_by_label("Remove: The city was never quiet.").rect().center();
    assert_eq!(at(&mut h, cross), PointingHand);
    // Once it is open, its words are for selecting.
    click(&mut h, card.center());
    assert_eq!(at(&mut h, card.center()), Text);
    key(&mut h, Modifiers::NONE, Key::Escape);
    // A clicked paragraph moves by its edge.
    h.get_by_label("Click paragraph 2").click();
    settle(&mut h);
    let text = h.state().sentence_rects[&6];
    assert_eq!(at(&mut h, text.center()), Text);
    assert_eq!(at(&mut h, text.left_top() - vec2(4.0, 5.0)), Grab);
}

#[test]
fn the_title_can_be_typed() {
    let (mut h, _) = with(fan());
    settle(&mut h);
    // With a card picked, so keys that go astray would show.
    let card = h.state().canvas.card_rect(&h.state().doc, 1).center();
    click(&mut h, card);
    key(&mut h, Modifiers::NONE, Key::Escape);
    let nodes = h.state().doc.nodes.clone();
    h.get_by_label("City essay").click();
    settle(&mut h);
    let field = h.get_by_role(egui::Role::TextInput).rect().center();
    click(&mut h, field);
    settle(&mut h);
    h.get_by_label_contains("New piece");
    key(&mut h, Modifiers::COMMAND, Key::A);
    key(&mut h, Modifiers::NONE, Key::Backspace);
    typed(&mut h, "Night");
    typed(&mut h, " shift");
    assert_eq!(h.state().doc.title, "Night shift");
    assert_eq!(h.state().doc.nodes, nodes);
    shot(&mut h, "title");
    // Return is done with it, and so is a click anywhere else.
    key(&mut h, Modifiers::NONE, Key::Enter);
    settle(&mut h);
    assert!(h.query_by_label_contains("New piece").is_none());
    h.get_by_label("Night shift").click();
    settle(&mut h);
    click(&mut h, pos2(600.0, 700.0));
    settle(&mut h);
    assert!(h.query_by_label_contains("New piece").is_none());
}

#[test]
fn a_file_is_worked_in_like_a_project() {
    let dir = folder();
    std::fs::create_dir_all(&dir).unwrap();
    let (file, moved) = (dir.join("Night.clck"), dir.join("Moved.clck"));
    let read = |p: &PathBuf| serde_json::from_slice::<Doc>(&std::fs::read(p).unwrap()).unwrap();
    // Long enough to save by itself, on its own thread.
    let wait = |h: &mut Harness<'_, App>| {
        h.run_steps(60);
        std::thread::sleep(std::time::Duration::from_millis(150));
        h.run_steps(3);
    };
    let write = |h: &mut Harness<'_, App>, s: &str| {
        let card = h.state().canvas.card_rect(&h.state().doc, 1).center();
        click(h, card);
        key(h, Modifiers::COMMAND, Key::End);
        typed(h, s);
    };
    let mut d = Doc::new("Untitled");
    d.add("One.", [0.0, 0.0], 0);
    let (mut h, store) = with(d);
    settle(&mut h);
    let ctx = h.ctx.clone();
    h.state_mut().save_as(&ctx, &file);
    h.run_steps(3);
    assert_eq!(h.state().doc.title, "Night");
    // It saves by itself, and at once with the keys, without closing the card.
    write(&mut h, " Two.");
    wait(&mut h);
    assert_eq!(read(&file).nodes[&1].text, "One. Two.");
    typed(&mut h, " Three.");
    key(&mut h, Modifiers::COMMAND, Key::S);
    wait(&mut h);
    h.get_by_label("Saved Night.clck");
    assert!(h.state().canvas.is_editing());
    assert_eq!(read(&file), h.state().doc);
    key(&mut h, Modifiers::NONE, Key::Escape);
    h.get_by_label("Night").click();
    settle(&mut h);
    h.get_by_label("Saves to Night.clck");
    shot(&mut h, "file-menu");
    click(&mut h, pos2(600.0, 700.0));
    // Opening it again is the same piece, and so is starting Clack again.
    h.state_mut().open_file(&ctx, &file);
    settle(&mut h);
    assert_eq!(store.list().len(), 1);
    drop(h);
    let mut h = open(&store);
    settle(&mut h);
    write(&mut h, " Four.");
    wait(&mut h);
    assert_eq!(read(&file).nodes[&1].text, "One. Two. Three. Four.");
    // Moved away, it isn't made again, and the work is kept.
    std::fs::rename(&file, &moved).unwrap();
    typed(&mut h, " Five.");
    wait(&mut h);
    h.get_by_label_contains("Night.clck has moved or been deleted");
    shot(&mut h, "file-moved");
    assert!(!file.exists());
    assert!(store.list().len() == 1 && store.load("a").unwrap().nodes[&1].text.ends_with("Five."));
    assert!(read(&moved).nodes[&1].text.ends_with("Four."));
}

#[test]
fn the_wheel_zooms_and_fingers_move() {
    use egui::{MouseWheelSource as By, MouseWheelUnit as Unit, TouchPhase};
    let (mut h, _) = with(fan());
    settle(&mut h);
    let at = h.state().canvas.card_rect(&h.state().doc, 3).center();
    h.event(Event::PointerMoved(at));
    h.run_steps(2);
    // How much closer it got, and how far what was under the pointer moved.
    let turn = |h: &mut Harness<'_, App>, unit, source, delta, modifiers| {
        let (zoom, under) = (h.state().canvas.zoom, h.state().canvas.to_world(at));
        for phase in [TouchPhase::Start, TouchPhase::Move, TouchPhase::End] {
            if source == By::Trackpad || phase == TouchPhase::Move {
                let delta = if phase == TouchPhase::Move { delta } else { vec2(0.0, 0.0) };
                h.event(Event::MouseWheel { unit, delta, phase, source, modifiers });
                h.step();
            }
        }
        settle(h);
        (h.state().canvas.zoom / zoom, h.state().canvas.to_screen(under) - at)
    };
    let none = Modifiers::NONE;
    let still = |v: egui::Vec2| v.length() < 0.5;
    let (closer, moved) = turn(&mut h, Unit::Line, By::Wheel, vec2(0.0, 1.0), none);
    assert!((closer - 1.16).abs() < 0.01 && still(moved), "{closer} {moved:?}");
    let (closer, moved) = turn(&mut h, Unit::Line, By::Unknown, vec2(0.0, -1.0), none);
    assert!((closer - 0.86).abs() < 0.01 && still(moved), "{closer} {moved:?}");
    // Fingers on a trackpad move it, and so does Shift with the wheel.
    let (closer, moved) = turn(&mut h, Unit::Point, By::Trackpad, vec2(12.0, 30.0), none);
    assert!(closer == 1.0 && still(moved - vec2(12.0, 30.0)), "{closer} {moved:?}");
    let (closer, moved) = turn(&mut h, Unit::Line, By::Wheel, vec2(0.0, 1.0), Modifiers::SHIFT);
    assert!(closer == 1.0 && moved.x > 10.0 && moved.y.abs() < 0.5, "{closer} {moved:?}");
    // A Mac makes little of a slow notch and a lot of a fast one.
    h.ctx.set_os(egui::os::OperatingSystem::Mac);
    let (closer, _) = turn(&mut h, Unit::Line, By::Wheel, vec2(0.0, 0.1), none);
    assert!((closer - 1.16).abs() < 0.01, "{closer}");
    let (closer, _) = turn(&mut h, Unit::Line, By::Wheel, vec2(0.0, -40.0), none);
    assert!((closer - 0.64).abs() < 0.01, "{closer}");
}

/// Cards, and sheets for clicked paragraphs, as they are drawn. None may touch.
fn boxes(h: &mut Harness<'_, App>) -> Vec<egui::Rect> {
    let ctx = h.ctx.clone();
    let app = h.state_mut();
    let groups = app.groups();
    let sheets = groups.iter().filter(|g| app.doc.is_clicked(g));
    let mut all: Vec<egui::Rect> = sheets.map(|g| clack::review::lay(app, &ctx, g, 0).unwrap().rect).collect();
    let cards = app.doc.nodes.keys().filter(|id| !app.doc.clicked.contains(id));
    all.extend(cards.map(|id| app.canvas.card_rect(&app.doc, *id)));
    for (i, a) in all.iter().enumerate() {
        for b in &all[i + 1..] {
            assert!(!a.shrink(0.5).intersects(b.shrink(0.5)), "{a:?} {b:?}");
        }
    }
    all
}

#[test]
fn one_width_for_cards_and_paragraphs() {
    let mut d = fan();
    // One right under the versions, which has to make way for them.
    d.import(
        "Right underneath. As close as can be. And a third line that goes on for longer than the rest.",
        [324.0, 480.0],
        6,
    );
    let (mut h, store) = with(d);
    settle(&mut h);
    h.get_by_label("Click paragraph 1").click();
    settle(&mut h);
    let same = |h: &mut Harness<'_, App>| {
        let all = boxes(h);
        let wide = all[0].width();
        assert!(all.iter().all(|r| (r.width() - wide).abs() < 0.1), "{all:?}");
        wide / h.state().canvas.zoom
    };
    let first = same(&mut h);
    let was = h.state().doc.clone();
    let set = |h: &mut Harness<'_, App>, ch: f32| {
        h.state_mut().settings.ch = ch;
        h.run_steps(3);
        same(h)
    };
    let narrow = set(&mut h, 20.0);
    shot(&mut h, "narrow");
    let wide = set(&mut h, 80.0);
    shot(&mut h, "wide");
    // In step with the number, but for the margins.
    assert!(((wide - 28.0) / (narrow - 28.0) - 4.0).abs() < 0.03, "{narrow} {wide}");
    for ch in [33.0, 61.0, 27.0, 44.0] {
        set(&mut h, ch);
    }
    // Back at the first width, everything is back where it was.
    assert!((set(&mut h, 36.0) - first).abs() < 0.01);
    assert_eq!(h.state().doc, was);
    // Bigger text takes the width with it. What was hidden comes back in order.
    h.state_mut().settings.font_size = 26.0;
    h.run_steps(3);
    assert!(same(&mut h) > first * 1.4);
    set(&mut h, 22.0);
    h.get_by_label("Show all").click();
    settle(&mut h);
    h.get_by_label("Clack paragraph 1").click();
    settle(&mut h);
    same(&mut h);
    shot(&mut h, "narrow-clacked");
    // A piece laid out at one width opens at another.
    let laid = h.state().doc.clone();
    drop(h);
    store.save("a", &laid).unwrap();
    store.save_settings(&Settings { ch: 70.0, ..Default::default() }).unwrap();
    let mut h = open(&store);
    settle(&mut h);
    assert!(same(&mut h) > laid.width * 1.5);
}

#[test]
fn panels_close_with_a_cross() {
    let (mut h, _) = with(fan());
    settle(&mut h);
    for name in ["Look", "Shelf", "Keys", "Find"] {
        h.get_all_by_label(name).next().unwrap().click();
        settle(&mut h);
        let label = format!("Close {name}");
        let at = h.get_by_label(&label).rect().center();
        h.event(Event::PointerMoved(at));
        h.run_steps(40);
        assert_eq!(h.output().platform_output.cursor_icon, egui::CursorIcon::PointingHand, "{name}");
        shot(&mut h, &format!("close-{name}"));
        click(&mut h, at);
        settle(&mut h);
        assert!(h.query_by_label(&label).is_none(), "{name}");
    }
    // Every other button has the hand too.
    let tidy = h.get_by_label("Tidy").rect().center();
    h.event(Event::PointerMoved(tidy));
    h.run_steps(3);
    assert_eq!(h.output().platform_output.cursor_icon, egui::CursorIcon::PointingHand);
}

#[test]
fn tidy_glides_and_leaves_the_view_alone() {
    let mut d = fan();
    // Knocked about, with a paragraph far off to the side.
    for (id, by) in [(2, [90.0, 260.0]), (3, [-210.0, 70.0]), (4, [40.0, -90.0]), (6, [260.0, 300.0])] {
        let p = &mut d.nodes.get_mut(&id).unwrap().pos;
        *p = [p[0] + by[0], p[1] + by[1]];
    }
    let (mut h, _) = with(d);
    settle(&mut h);
    let look = |h: &Harness<'_, App>| (h.state().canvas.zoom, h.state().canvas.pan);
    let place = |h: &Harness<'_, App>, id: u64| h.state().doc.nodes[&id].pos;
    // Closer in than showing everything.
    h.state_mut().canvas.zoom = 0.9;
    let card = h.state().canvas.card_rect(&h.state().doc, 3).center();
    let middle = h.state().canvas.rect.center();
    h.state_mut().canvas.pan += middle - card;
    h.run_steps(3);
    let (view, was) = (look(&h), h.state().doc.clone());
    shot(&mut h, "tidy-before");
    h.get_by_label("Tidy").click();
    h.run_steps(2);
    // On the way: still about where they were, not there already.
    let off = h.state().flight(2).1.length();
    assert!(off > 20.0, "{off}");
    h.run_steps(4);
    shot(&mut h, "tidy-going");
    let later = h.state().flight(2).1.length();
    assert!(later < off && later > 0.0, "{off} {later}");
    settle(&mut h);
    shot(&mut h, "tidy-after");
    assert_eq!(h.state().flight(2).1, egui::Vec2::ZERO);
    assert_eq!(look(&h), view);
    // What was in the middle has not moved, and the rest lined up around it.
    let near = |a: [f32; 2], b: [f32; 2]| (a[0] - b[0]).abs() < 0.1 && (a[1] - b[1]).abs() < 0.1;
    assert!(near(place(&h, 3), was.nodes[&3].pos));
    assert!(!near(place(&h, 2), was.nodes[&2].pos));
    boxes(&mut h);
    // Tidying what is tidy does nothing.
    let tidied = h.state().doc.nodes.clone();
    key(&mut h, Modifiers::COMMAND, Key::L);
    settle(&mut h);
    assert!(tidied.iter().all(|(id, n)| near(place(&h, *id), n.pos)));
    key(&mut h, Modifiers::COMMAND, Key::Z);
    key(&mut h, Modifiers::COMMAND, Key::Z);
    assert_eq!(h.state().doc.nodes, was.nodes);

    // A clicked paragraph sets off from where it is, and one in hand stays.
    h.get_by_label("Show all").click();
    settle(&mut h);
    shot(&mut h, "tidy-all");
    h.get_by_label("Click paragraph 1").click();
    settle(&mut h);
    let view = look(&h);
    let sheet = h.state().sentence_rects[&1].left_top();
    let far = h.state().canvas.card_rect(&h.state().doc, 7).left_top();
    key(&mut h, Modifiers::COMMAND, Key::L);
    settle(&mut h);
    assert_eq!(look(&h), view);
    assert!(h.state().sentence_rects[&1].left_top().distance(sheet) < 0.5);
    assert!(h.state().canvas.card_rect(&h.state().doc, 7).left_top().distance(far) > 5.0);
    key(&mut h, Modifiers::COMMAND, Key::Z);
    settle(&mut h);
    let card = h.state().canvas.card_rect(&h.state().doc, 7).center();
    click(&mut h, card);
    key(&mut h, Modifiers::NONE, Key::Escape);
    click(&mut h, card);
    key(&mut h, Modifiers::NONE, Key::Escape);
    assert_eq!(h.state().canvas.here(), Some(7));
    let sheet = h.state().sentence_rects[&1].left_top();
    h.get_by_label("Tidy").click();
    h.step();
    h.step();
    let first = h.state().sentence_rects[&1].left_top();
    settle(&mut h);
    let end = h.state().sentence_rects[&1].left_top();
    assert!(sheet.distance(end) > 5.0);
    assert!(first.distance(sheet) < first.distance(end), "{sheet:?} {first:?} {end:?}");

    // Without animation it is just there.
    key(&mut h, Modifiers::COMMAND, Key::Z);
    h.state_mut().settings.motion = false;
    h.get_by_label("Tidy").click();
    h.run_steps(2);
    assert_eq!(h.state().flight(6).1, egui::Vec2::ZERO);
}

#[test]
fn a_link_shows_beside_the_card_in_between() {
    let mut d = Doc::new("Skip");
    let ids = d.import("First of all. Then this comes next. After that, a third. Last of all.", [0.0, 0.0], 6);
    d.link(ids[0], ids[2]);
    d.link(ids[0], ids[3]);
    d.tidy(&|_| 50.0);
    let (mut h, _) = with(d);
    settle(&mut h);
    shot(&mut h, "around");
    // The middle of the link is out in the open, where it can be cut.
    let r = h.state().canvas.card_rect(&h.state().doc, ids[1]);
    let at = r.right_center() + vec2(16.0, 0.0) * h.state().canvas.zoom;
    h.event(Event::PointerMoved(at));
    h.run_steps(3);
    shot(&mut h, "around-hover");
    click(&mut h, at);
    assert!(!h.state().doc.links.contains(&(ids[0], ids[2])));
    assert_eq!(h.state().doc.links.len(), 4);
}

#[test]
fn zooming_only_changes_the_size() {
    let mut d = fan();
    let long = "A much longer sentence, with enough words in it to run over several lines, some of which nearly \
        fill the width, and one-unreasonably-long-word-that-has-to-break-somewhere-in-the-middle-of-itself, for luck.";
    let ids = d.import(&format!("{long} {long}"), [0.0, 500.0], 6);
    d.nodes.get_mut(&ids[0]).unwrap().highlight(20..90);
    d.nodes.get_mut(&ids[1]).unwrap().mark = Mark::Cut;
    let (mut h, _) = with(d);
    settle(&mut h);
    h.get_by_label("Click paragraph 1").click();
    settle(&mut h);
    let all = boxes(&mut h).len();
    let shape = |h: &mut Harness<'_, App>| {
        let z = h.state().canvas.zoom;
        let sizes: Vec<egui::Vec2> = boxes(h).iter().map(|r| r.size() / z).collect();
        let ctx = h.ctx.clone();
        let app = h.state();
        let lines: Vec<Vec<String>> = (app.doc.nodes.iter())
            .map(|(id, n)| {
                let job = app.text_job(*id, n);
                let wrap = job.wrap.max_width * z;
                let g = ctx.fonts_mut(|f| clack::layout::zoomed(f, job, z));
                assert_eq!(g.job.text, n.text);
                // Still inside the card, or as good as.
                assert!(g.size().x < wrap + 4.0, "{z}: {} {wrap}", g.size().x);
                // Every place in the text can still be pointed at.
                for i in (0..n.text.chars().count()).step_by(7) {
                    let r = g.pos_from_cursor(egui::text::CCursor::new(i));
                    let near = g.cursor_from_pos(r.center().to_vec2() + vec2(0.5, 0.0)).index.0;
                    assert!(near.abs_diff(i) <= 1, "{z}: {i} {near}");
                }
                g.rows.iter().map(|r| r.glyphs.iter().map(|g| g.chr).collect()).collect()
            })
            .collect();
        (sizes, lines)
    };
    h.state_mut().canvas.zoom = 1.0;
    h.run_steps(3);
    let (sizes, lines) = shape(&mut h);
    assert!(lines.iter().any(|l| l.len() > 5));
    for i in 0..90 {
        h.state_mut().canvas.zoom = 0.3 * 1.027f32.powi(i);
        h.run_steps(2);
        let now = shape(&mut h);
        assert_eq!(now.1, lines);
        assert_eq!(now.0.len(), all);
        assert!(now.0.iter().zip(&sizes).all(|(a, b)| (*a - *b).length() < 0.05), "{:?} {sizes:?}", now.0);
    }
    for (z, name) in [(0.6, "zoom-out"), (1.0, "zoom-one"), (1.37, "zoom-in")] {
        h.state_mut().canvas.zoom = z;
        h.state_mut().canvas.pan = vec2(40.0, 60.0) - vec2(0.0, 480.0) * z;
        h.run_steps(2);
        shot(&mut h, name);
    }
    // An open card breaks in the same places too.
    h.get_by_label("Clack paragraph 1").click();
    settle(&mut h);
    let at = h.state().canvas.card_rect(&h.state().doc, ids[0]).center();
    click(&mut h, at);
    h.run_steps(3);
    assert!(h.state().canvas.is_editing());
    shot(&mut h, "zoom-editing");
    // Typing lands where the click was, on a line further down.
    typed(&mut h, "XYZ");
    let at = h.state().doc.nodes[&ids[0]].text.find("XYZ").unwrap();
    assert!((60..160).contains(&at), "{at}");
}

#[test]
fn cards_sound_when_made_and_removed() {
    let store = Store::at(folder());
    store.save("a", &Doc::new("Blank")).unwrap();
    let (audio, heard) = Audio::silent();
    let mut h = open_with(&store, Some(audio));
    let heard = || heard.try_iter().map(|(s, _)| s).collect::<Vec<_>>();
    click(&mut h, pos2(400.0, 300.0));
    click(&mut h, pos2(400.0, 300.0));
    assert_eq!(heard(), [Sound::Add]);
    typed(&mut h, "First thought.");
    assert_eq!(heard(), []);
    key(&mut h, Modifiers::NONE, Key::Enter);
    assert_eq!(heard(), [Sound::Add]);
    // Backspace in the empty card takes it away.
    key(&mut h, Modifiers::NONE, Key::Backspace);
    assert_eq!(heard(), [Sound::Remove]);
    // An empty card left behind goes without a fuss.
    key(&mut h, Modifiers::SHIFT, Key::Enter);
    assert_eq!(heard(), [Sound::Add]);
    key(&mut h, Modifiers::NONE, Key::Escape);
    assert_eq!((heard(), h.state().doc.nodes.len()), (vec![], 1));
    // Several at once make one sound.
    h.event(Event::Paste("One here. Two here. Three here.".into()));
    h.run_steps(3);
    assert_eq!((heard(), h.state().doc.nodes.len()), (vec![Sound::Add], 4));
    key(&mut h, Modifiers::COMMAND, Key::A);
    key(&mut h, Modifiers::NONE, Key::Delete);
    assert_eq!((heard(), h.state().doc.nodes.len()), (vec![Sound::Remove], 0));
}

#[test]
fn justified_paragraphs_reach_both_edges() {
    let mut d = Doc::new("Edges");
    let ids = d.import(
        "The city was never quiet, and it hummed through the walls at night. By morning nobody remembered the \
         noise, or would admit to it. I moved there in the spring and told everyone it was for work.",
        [0.0, 0.0],
        6,
    );
    d.nodes.get_mut(&ids[0]).unwrap().highlight(4..40);
    d.nodes.get_mut(&ids[1]).unwrap().mark = Mark::Cut;
    let (mut h, store) = with(d);
    settle(&mut h);
    h.get_by_label("Click paragraph 1").click();
    settle(&mut h);
    let before = boxes(&mut h);
    shot(&mut h, "ragged");
    h.get_by_label("Look").click();
    h.run_steps(5);
    h.get_by_label("Justify paragraphs").click();
    settle(&mut h);
    shot(&mut h, "justified-look");
    h.get_all_by_label("Look").next().unwrap().click();
    settle(&mut h);
    assert!(h.state().settings.justify);
    // The lines are the same ones, so the box is too.
    assert_eq!(boxes(&mut h), before);
    shot(&mut h, "justified");
    drop(h);
    assert!(open(&store).state().settings.justify);

    // Straight on both sides at any zoom, with only the spaces wider.
    let ctx = with(Doc::new("Plain")).0.ctx.clone();
    let text = "Some words of quite different lengths, enough of them to run on over several lines.\nThen a \
                break,  and extraordinarily-uninterruptible-hyphenated-words-too-long-to-fit-anywhere to end with.";
    for z in [0.37, 0.8, 1.0, 1.3, 2.4] {
        let lay = |justify| {
            let look = egui::TextFormat::simple(egui::FontId::proportional(17.0), egui::Color32::BLACK);
            let mut job = egui::text::LayoutJob::single_section(text.into(), look);
            job.wrap.max_width = 210.0;
            job.justify = justify;
            ctx.fonts_mut(|f| clack::layout::zoomed(f, job, z))
        };
        let (plain, full) = (lay(false), lay(true));
        assert_eq!((full.job.text.as_str(), full.rows.len()), (text, plain.rows.len()));
        for (i, (a, b)) in plain.rows.iter().zip(&full.rows).enumerate() {
            let line = |r: &egui::epaint::text::PlacedRow| r.glyphs.iter().map(|g| g.chr).collect::<String>();
            assert_eq!((line(a), a.pos), (line(b), b.pos));
            let end =
                |r: &egui::epaint::text::PlacedRow| r.glyphs.iter().rfind(|g| !g.chr.is_whitespace()).unwrap().max_x();
            if b.ends_with_newline || i + 1 == full.rows.len() || !line(b).trim().contains(' ') {
                assert!((end(a) - end(b)).abs() < 1.5, "{z}: {} {} {:?}", end(a), end(b), line(b));
            } else {
                assert!((end(b) - 210.0 * z).abs() < 1.5, "{z}: {} in {:?}", end(b), line(b));
            }
            for (p, q) in b.glyphs.windows(2).map(|w| (&w[0], &w[1])).filter(|w| !w.0.chr.is_whitespace()) {
                assert!(q.pos.x - p.max_x() < 1.1, "{z}: letters apart in {:?}", line(b));
            }
        }
    }
}

#[test]
fn text_size_can_be_typed() {
    let (mut h, store) = with(fan());
    h.get_by_label("Look").click();
    settle(&mut h);
    let number = h.get_all_by_role(egui::Role::SpinButton).nth(1).unwrap().rect().center();
    click(&mut h, number);
    key(&mut h, Modifiers::COMMAND, Key::A);
    typed(&mut h, "22.5");
    assert_eq!(h.state().settings.font_size, 17.0);
    key(&mut h, Modifiers::NONE, Key::Enter);
    assert_eq!(h.state().settings.font_size, 22.5);
    shot(&mut h, "size-typed");
    // Out of range lands on the nearest size there is.
    click(&mut h, number);
    key(&mut h, Modifiers::COMMAND, Key::A);
    typed(&mut h, "900");
    key(&mut h, Modifiers::NONE, Key::Enter);
    assert_eq!(h.state().settings.font_size, 40.0);
    // And it is still that size next time.
    settle(&mut h);
    drop(h);
    assert_eq!(open(&store).state().settings.font_size, 40.0);
}

#[test]
fn the_menu_bar_does_what_it_says() {
    use clack::menu::{BAR, Do, Item, LOOK, UPDATE};
    let all: Vec<&Item> = BAR.iter().flat_map(|(_, items)| items.iter()).chain([&LOOK, &UPDATE]).collect();
    // No two share their keys.
    let keys: Vec<_> = all.iter().filter_map(|i| i.keys()).map(|k| format!("{k:?}")).collect();
    assert_eq!(keys.iter().collect::<std::collections::BTreeSet<_>>().len(), keys.len());

    let (mut h, _) = with(fan());
    settle(&mut h);
    let pick = |h: &mut Harness<'_, App>, name: &str| {
        let act = all.iter().find_map(|i| match i {
            Item::Do(n, act) if *n == name => Some(*act),
            _ => None,
        });
        h.state().menu.0.send(act.unwrap()).unwrap();
        settle(h);
    };
    let zoom = h.state().canvas.zoom;
    pick(&mut h, "Zoom In");
    assert!((h.state().canvas.zoom / zoom - 1.2).abs() < 0.01);
    pick(&mut h, "Zoom Out");
    assert!((h.state().canvas.zoom / zoom - 1.0).abs() < 0.01);
    pick(&mut h, "Actual Size");
    assert_eq!((h.state().canvas.zoom, h.ctx.zoom_factor()), (1.0, 1.0));
    pick(&mut h, "Show All");
    assert!((h.state().canvas.zoom - zoom).abs() < 0.01);

    pick(&mut h, "Review");
    assert_eq!(h.state().doc.clicked.len(), h.state().doc.nodes.len());
    pick(&mut h, "Write");
    assert!(h.state().doc.clicked.is_empty());

    // With nothing in hand there is nothing to do, and it says so.
    let was = h.state().doc.nodes.len();
    pick(&mut h, "Move to the Shelf");
    assert_eq!(h.state().doc.nodes.len(), was);
    let card = h.state().canvas.card_rect(&h.state().doc, 6).center();
    click(&mut h, card);
    pick(&mut h, "Duplicate");
    assert_eq!(h.state().doc.nodes.len(), was + 2);
    pick(&mut h, "Undo");
    assert_eq!(h.state().doc.nodes.len(), was);
    pick(&mut h, "Redo");
    assert_eq!(h.state().doc.nodes.len(), was + 2);
    let card = h.state().canvas.card_rect(&h.state().doc, 6).center();
    click(&mut h, card);
    pick(&mut h, "Move to the Shelf");
    assert_eq!((h.state().doc.nodes.len(), h.state().doc.shelf.len()), (was, 2));

    // Undo and Select All go to an open card's own text first.
    let card = h.state().canvas.card_rect(&h.state().doc, 1).center();
    click(&mut h, card);
    let first = h.state().doc.nodes[&1].text.clone();
    pick(&mut h, "Select All");
    typed(&mut h, "Gone.");
    assert_eq!(h.state().doc.nodes[&1].text, "Gone.");
    pick(&mut h, "Undo");
    assert_eq!(h.state().doc.nodes[&1].text, first);

    // Everything else at least does no harm, but for what opens a window of
    // the system's.
    for i in &all {
        if let Item::Do(name, act) = i
            && !matches!(act, Do::Export(_) | Do::Crashes)
            && !["Open…", "Save", "Save As…"].contains(name)
        {
            pick(&mut h, name);
        }
    }
}

#[test]
fn a_newer_clack_is_offered_once() {
    use clack::update::Status;
    let (mut h, _) = with(fan());
    settle(&mut h);
    let tell = |h: &mut Harness<'_, App>, s: Status| {
        h.state().updates.news.0.send(s).unwrap();
        h.run_steps(3);
    };
    // Nobody asked, so there is nothing to say.
    tell(&mut h, Status::Newest);
    tell(&mut h, Status::Failed("offline".into()));
    assert!(h.query_by_label_contains("newest").is_none() && h.query_by_label_contains("offline").is_none());

    tell(&mut h, Status::Ready("9.0.0".into(), "/nowhere/clack".into()));
    assert!(h.query_by_label("Restart now").is_some());
    shot(&mut h, "update-ready");
    h.run_steps(60 * 13);
    assert!(h.query_by_label("Restart now").is_none());

    // It stays in the title menu, and restarting closes the window.
    h.get_by_label("City essay").click();
    h.run_steps(5);
    shot(&mut h, "update-menu");
    h.get_by_label("Restart to get Clack 9.0.0").click();
    h.run_steps(1);
    let closes = |h: &Harness<'_, App>| {
        h.output().viewport_output.values().any(|v| v.commands.contains(&egui::ViewportCommand::Close))
    };
    let mut closed = closes(&h);
    for _ in 0..3 {
        h.step();
        closed |= closes(&h);
    }
    assert!(closed);

    let (mut h, _) = with(fan());
    tell(&mut h, Status::ByHand("9.0.0".into()));
    assert!(h.query_by_label("Download").is_some());
}

fn right_click(h: &mut Harness<'_, App>, pos: Pos2) {
    h.event(Event::PointerMoved(pos));
    h.step();
    for pressed in [true, false] {
        h.event(Event::PointerButton { pos, button: PointerButton::Secondary, pressed, modifiers: Modifiers::NONE });
        h.step();
    }
    h.run_steps(5);
}

fn spelling(h: &mut Harness<'_, App>) {
    for _ in 0..500 {
        if h.state().speller.ready() {
            return h.run_steps(3);
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
        h.step();
    }
    panic!("no dictionary");
}

#[test]
fn misspelled_words_can_be_put_right() {
    let mut d = Doc::new("Spelling");
    d.import("I recieve letters. Zorblax writes definately the most of them, and I keep evry one.", [0.0, 0.0], 6);
    let n = d.nodes.get_mut(&1).unwrap();
    n.highlight(10..17);
    n.mark = Mark::Keep;
    let (mut h, store) = with(d);
    spelling(&mut h);
    settle(&mut h);
    h.state_mut().canvas.zoom = 1.0;
    h.run_steps(3);
    shot(&mut h, "spelling-cards");
    // Just inside the start of a card's second word.
    let word = |h: &Harness<'_, App>, id| h.state().canvas.card_rect(&h.state().doc, id).min + vec2(34.0, 24.0);

    // From the menu of a closed card. Marks stay with their words.
    let at = word(&h, 1);
    right_click(&mut h, at);
    shot(&mut h, "spelling-menu");
    h.get_by_label("receive").click();
    h.run_steps(5);
    let n = h.state().doc.nodes[&1].clone();
    assert_eq!((n.text.as_str(), n.mark), ("I receive letters.", Mark::Keep));
    assert_eq!((n.highlights.len(), n.highlights[0].clone()), (1, 10..17));
    key(&mut h, Modifiers::COMMAND, Key::Z);
    assert_eq!(h.state().doc.nodes[&1].text, "I recieve letters.");

    // While it's open, after which writing goes on from there.
    click(&mut h, at);
    settle(&mut h);
    shot(&mut h, "spelling-open");
    right_click(&mut h, at);
    h.get_by_label("receive").click();
    settle(&mut h);
    typed(&mut h, "d");
    assert_eq!(h.state().doc.nodes[&1].text, "I received letters.");
    key(&mut h, Modifiers::NONE, Key::Escape);

    // In a clicked paragraph, and into the dictionary.
    key(&mut h, Modifiers::COMMAND, Key::Enter);
    settle(&mut h);
    shot(&mut h, "spelling-paragraph");
    let r = h.state().sentence_rects[&2];
    let text = h.state().doc.nodes[&2].text.clone();
    let wrong = |h: &Harness<'_, App>| h.state().speller.wrong(&text).len();
    assert_eq!(wrong(&h), 3);
    // The name starts the sentence, mid-line or on a line of its own.
    let places = (0..12).flat_map(|y| (0..40).map(move |x| r.min + vec2(x as f32 * 9.0, 6.0 + y as f32 * 9.0)));
    let name = places.into_iter().find(|p| {
        right_click(&mut h, *p);
        let hit = h.query_by_label("Add “Zorblax” to your dictionary").is_some();
        if !hit {
            key(&mut h, Modifiers::NONE, Key::Escape);
        }
        hit
    });
    h.get_by_label("Add “Zorblax” to your dictionary").click();
    h.run_steps(3);
    assert_eq!((wrong(&h), store.words()), (2, vec!["Zorblax".to_string()]));
    h.get_by_label("Undo").click();
    h.run_steps(3);
    assert_eq!((wrong(&h), store.words().len()), (3, 0));
    assert_eq!(h.state().doc.nodes[&2].text, text);
    right_click(&mut h, name.unwrap());
    h.get_by_label("Add “Zorblax” to your dictionary").click();
    settle(&mut h);
    right_click(&mut h, name.unwrap());
    h.get_by_label("Take “Zorblax” out of your dictionary").click();
    h.run_steps(3);
    assert_eq!(wrong(&h), 3);

    h.state_mut().settings.spelling = clack::spell::English::Off;
    h.run_steps(3);
    assert!(!h.state().speller.ready() && wrong(&h) == 0);
}
