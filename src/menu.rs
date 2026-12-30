//! What the menu bar offers. On a Mac it is the one at the top of the screen;
//! elsewhere the window's own buttons and keys do the same things.

use crate::canvas::Para;
use egui::{Key, Modifiers};

const CMD: Modifiers = Modifiers::COMMAND;
const SHIFT: Modifiers = CMD.plus(Modifiers::SHIFT);

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Do {
    /// Whatever pressing these keys does, to whatever has the keyboard.
    Press(Modifiers, Key),
    Cut,
    Copy,
    Paste,
    /// Write out as Markdown, or as plain text.
    Export(bool),
    /// Something with the paragraph in hand.
    Para(Para),
    /// Review, or write.
    Review(bool),
    Shelf,
    Keys,
    Crashes,
    /// Look for a newer Clack.
    Update,
}

pub enum Item {
    Line,
    Do(&'static str, Do),
}

impl Item {
    /// The keys to show beside it. A Mac also takes these for itself, so that
    /// the window only hears of them from the menu.
    pub fn keys(&self) -> Option<(Modifiers, Key)> {
        match self {
            Self::Do(_, Do::Press(m, k)) => Some((*m, *k)),
            Self::Do(_, Do::Cut) => Some((CMD, Key::X)),
            Self::Do(_, Do::Copy) => Some((CMD, Key::C)),
            Self::Do(_, Do::Paste) => Some((CMD, Key::V)),
            _ => None,
        }
    }
}

pub const UPDATE: Item = Item::Do("Check for Updates…", Do::Update);
pub const LOOK: Item = Item::Do("Look…", Do::Press(CMD, Key::Comma));

pub const BAR: [(&str, &[Item]); 5] = [
    (
        "File",
        &[
            Item::Do("New Piece", Do::Press(CMD, Key::N)),
            Item::Do("Open…", Do::Press(CMD, Key::O)),
            Item::Line,
            Item::Do("Save", Do::Press(CMD, Key::S)),
            Item::Do("Save As…", Do::Press(SHIFT, Key::S)),
            Item::Line,
            Item::Do("Export as Markdown…", Do::Export(true)),
            Item::Do("Export as Plain Text…", Do::Export(false)),
        ],
    ),
    (
        "Edit",
        &[
            Item::Do("Undo", Do::Press(CMD, Key::Z)),
            Item::Do("Redo", Do::Press(SHIFT, Key::Z)),
            Item::Line,
            Item::Do("Cut", Do::Cut),
            Item::Do("Copy", Do::Copy),
            Item::Do("Paste", Do::Paste),
            Item::Do("Select All", Do::Press(CMD, Key::A)),
            Item::Line,
            Item::Do("Copy All Text", Do::Press(SHIFT, Key::C)),
            Item::Line,
            Item::Do("Find", Do::Press(CMD, Key::F)),
            Item::Do("Find Next", Do::Press(CMD, Key::G)),
            Item::Do("Find Previous", Do::Press(SHIFT, Key::G)),
            Item::Do("Next Thing to Fix", Do::Press(CMD, Key::J)),
        ],
    ),
    (
        "Paragraph",
        &[
            Item::Do("Click or Clack", Do::Press(SHIFT, Key::Enter)),
            Item::Do("Click or Clack Everything", Do::Press(CMD, Key::Enter)),
            Item::Line,
            Item::Do("Mark as Done, or Not", Do::Press(CMD, Key::D)),
            Item::Do("Duplicate", Do::Para(Para::Duplicate)),
            Item::Do("Join to the One Before", Do::Para(Para::Join)),
            Item::Do("Move to the Shelf", Do::Para(Para::Remove)),
            Item::Line,
            Item::Do("Tidy Paragraph", Do::Para(Para::Tidy)),
            Item::Do("Tidy Everything", Do::Press(CMD, Key::L)),
        ],
    ),
    (
        "View",
        &[
            Item::Do("Write", Do::Review(false)),
            Item::Do("Review", Do::Review(true)),
            Item::Line,
            Item::Do("Zoom In", Do::Press(CMD, Key::Equals)),
            Item::Do("Zoom Out", Do::Press(CMD, Key::Minus)),
            Item::Do("Actual Size", Do::Press(CMD, Key::Num0)),
            Item::Do("Show All", Do::Press(CMD, Key::Num9)),
            Item::Line,
            Item::Do("Shelf", Do::Shelf),
        ],
    ),
    ("Help", &[Item::Do("Clack Keys", Do::Keys), Item::Do("Show Crash Files", Do::Crashes)]),
];

/// Puts the menus at the top of the screen, where they stay until Clack quits.
#[cfg(target_os = "macos")]
pub fn install(ctx: &egui::Context, send: std::sync::mpsc::Sender<Do>) -> muda::Result<()> {
    use muda::{AboutMetadata, Menu, MenuEvent, MenuItem, PredefinedMenuItem as Mac, Submenu};

    let mut acts = std::collections::HashMap::new();
    let mut add = |menu: &Submenu, item: &Item| match item {
        Item::Line => menu.append(&Mac::separator()),
        Item::Do(name, act) => {
            let made = MenuItem::new(name, true, item.keys().and_then(shortcut));
            acts.insert(made.id().clone(), *act);
            menu.append(&made)
        }
    };

    let bar = Menu::new();
    let app = Submenu::new("Clack", true);
    bar.append(&app)?;
    let about = AboutMetadata {
        name: Some("Clack".into()),
        version: Some(env!("CARGO_PKG_VERSION").into()),
        ..Default::default()
    };
    app.append(&Mac::about(None, Some(about)))?;
    add(&app, &UPDATE)?;
    app.append(&Mac::separator())?;
    add(&app, &LOOK)?;
    app.append_items(&[
        &Mac::separator(),
        &Mac::services(None),
        &Mac::separator(),
        &Mac::hide(None),
        &Mac::hide_others(None),
        &Mac::show_all(None),
        &Mac::separator(),
        &Mac::quit(None),
    ])?;
    for (name, items) in &BAR {
        let menu = Submenu::new(name, true);
        if *name == "Help" {
            let window = Submenu::new("Window", true);
            bar.append(&window)?;
            window.append_items(&[&Mac::minimize(None), &Mac::maximize(None)])?;
            window.set_as_windows_menu_for_nsapp();
        }
        bar.append(&menu)?;
        for item in *items {
            add(&menu, item)?;
        }
        match *name {
            "File" => menu.append_items(&[&Mac::separator(), &Mac::close_window(None)])?,
            "View" => menu.append_items(&[&Mac::separator(), &Mac::fullscreen(None)])?,
            "Help" => menu.set_as_help_menu_for_nsapp(),
            _ => {}
        }
    }
    bar.init_for_nsapp();

    let ctx = ctx.clone();
    MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |e: MenuEvent| {
        if let Some(act) = acts.get(e.id())
            && !system_takes(*act)
        {
            let _ = send.send(*act);
            ctx.request_repaint();
        }
    })));
    std::mem::forget(bar);
    Ok(())
}

/// In a window of the system's own, such as the one that asks where to save,
/// these are for the text field there.
#[cfg(target_os = "macos")]
fn system_takes(act: Do) -> bool {
    use objc2::{MainThreadMarker, sel};
    let name = match act {
        Do::Cut => sel!(cut:),
        Do::Copy => sel!(copy:),
        Do::Paste => sel!(paste:),
        Do::Press(CMD, Key::A) => sel!(selectAll:),
        _ => return false,
    };
    let Some(here) = MainThreadMarker::new() else { return false };
    // Safe: these take only the sender, which may be nothing.
    unsafe { objc2_app_kit::NSApplication::sharedApplication(here).sendAction_to_from(name, None, None) }
}

#[cfg(target_os = "macos")]
fn shortcut((m, k): (Modifiers, Key)) -> Option<muda::accelerator::Accelerator> {
    use muda::accelerator::{Accelerator, Code, Modifiers as Held};
    let code = match k {
        Key::Enter => Code::Enter,
        Key::Comma => Code::Comma,
        Key::Equals => Code::Equal,
        Key::Minus => Code::Minus,
        Key::Num0 => Code::Digit0,
        Key::Num9 => Code::Digit9,
        letter => format!("Key{}", letter.name()).parse().ok()?,
    };
    Some(Accelerator::new(if m.shift { Held::META | Held::SHIFT } else { Held::META }, code))
}
