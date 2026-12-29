//! Drives the real window contents with real key and mouse events.

use clack::app::App;
use clack::model::{Doc, Mark, Stage};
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
    let store = store.clone();
    let mut h = Harness::builder()
        .with_size(vec2(1240.0, 800.0))
        .with_pixels_per_point(1.5)
        .with_max_steps(400)
        .with_step_dt(1.0 / 60.0)
        .build_eframe(move |cc| App::new(&cc.egui_ctx, store, None));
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
    assert_eq!(h.state().doc.stage, Stage::Review);
    shot(&mut h, "review");
    let r = h.get_by_label("Keep version 2").rect();
    click(&mut h, r.center());
    assert_eq!(h.state().doc.unticked.len(), 1);
    shot(&mut h, "unticked");
    h.get_by_label("Clack now").click();
    h.run_steps(5);
    shot(&mut h, "clacking");
    settle(&mut h);
    let d = &h.state().doc;
    assert_eq!((d.stage, d.nodes.len(), d.shelf.len()), (Stage::Write, 6, 1));
    assert_eq!(d.groups()[0].paths.len(), 2);
    shot(&mut h, "after");
    h.get_by_label("Undo").click();
    h.run_steps(3);
    let d = &h.state().doc;
    assert_eq!((d.stage, d.nodes.len(), d.unticked.len()), (Stage::Review, 7, 1));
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
    drag(&mut h, line.left_center() + vec2(46.0, 0.0), line.left_center() + vec2(110.0, 0.0));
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
