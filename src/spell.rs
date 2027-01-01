//! Spelling. Every dictionary is inside Clack, so nothing is looked up
//! anywhere else, and words people add are kept in a file of their own.

use crate::store::Store;
use serde::{Deserialize, Serialize};
use spellbook::Dictionary;
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::ops::Range;
use std::rc::Rc;
use std::sync::mpsc;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum English {
    Off,
    American,
    Canadian,
    British,
}

impl English {
    pub const ALL: [Self; 4] = [Self::Off, Self::American, Self::Canadian, Self::British];

    pub fn name(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::American => "American",
            Self::Canadian => "Canadian",
            Self::British => "British",
        }
    }

    /// The one this computer is set to. Off if it is set to another language.
    pub fn here() -> Self {
        sys_locale::get_locale().map_or(Self::American, |l| Self::of(&l))
    }

    fn of(locale: &str) -> Self {
        let mut parts = locale.split(['-', '_', '.']);
        match (parts.next().unwrap_or_default(), parts.next().unwrap_or_default()) {
            ("en", "CA") => Self::Canadian,
            ("en", "GB" | "AU" | "NZ" | "IE" | "ZA" | "IN") => Self::British,
            ("en" | "C" | "POSIX" | "", _) => Self::American,
            _ => Self::Off,
        }
    }

    fn load(self) -> Option<Dictionary> {
        let words = match self {
            Self::Off => return None,
            Self::American => include_str!("../assets/words/US.dic"),
            Self::Canadian => include_str!("../assets/words/CA.dic"),
            Self::British => include_str!("../assets/words/GB.dic"),
        };
        Dictionary::new(include_str!("../assets/words/en.aff"), words).ok()
    }
}

/// A word that was right-clicked.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub chars: Range<usize>,
    pub word: String,
    /// What it might have been.
    pub ideas: Vec<String>,
    /// It is right, but only because somebody added it.
    pub own: bool,
}

type Places = Rc<Vec<Range<usize>>>;

pub struct Speller {
    english: English,
    dictionary: Option<Dictionary>,
    coming: Option<mpsc::Receiver<Option<Dictionary>>>,
    /// Added by hand: in lower case, and as it was written.
    own: BTreeMap<String, String>,
    /// What is misspelled in the texts seen lately.
    seen: RefCell<HashMap<String, Places>>,
}

impl Speller {
    pub fn new(store: &Store) -> Self {
        let own = store.words().into_iter().map(|w| (w.to_lowercase(), w)).collect();
        Self { english: English::Off, dictionary: None, coming: None, own, seen: RefCell::default() }
    }

    /// Call every frame. A dictionary takes a moment to read, so it is read on
    /// the side.
    pub fn poll(&mut self, ctx: &egui::Context, english: English) {
        if english != self.english {
            self.english = english;
            self.dictionary = None;
            self.seen.borrow_mut().clear();
            let (send, coming) = mpsc::channel();
            self.coming = Some(coming);
            let ctx = ctx.clone();
            std::thread::spawn(move || {
                let _ = send.send(english.load());
                ctx.request_repaint();
            });
        }
        if let Some(d) = self.coming.as_ref().and_then(|c| c.try_recv().ok()) {
            self.dictionary = d;
            self.coming = None;
        }
    }

    pub fn ready(&self) -> bool {
        self.dictionary.is_some()
    }

    /// Where the misspelled words are, in characters.
    pub fn wrong(&self, text: &str) -> Places {
        let Some(d) = &self.dictionary else { return Places::default() };
        let mut seen = self.seen.borrow_mut();
        if let Some(found) = seen.get(text) {
            return found.clone();
        }
        // Each letter typed makes another text.
        if seen.len() > 5000 {
            seen.clear();
        }
        let wrong = words(text).into_iter().filter(|(_, w)| !self.owns(w) && !right(d, w)).map(|(r, _)| r);
        let found = Rc::new(wrong.collect());
        seen.insert(text.into(), Rc::clone(&found));
        found
    }

    /// The word at a character, if there is something to say about it.
    pub fn at(&self, text: &str, char: usize) -> Option<Found> {
        let d = self.dictionary.as_ref()?;
        let (chars, word) = words(text).into_iter().find(|(r, _)| r.start <= char && char <= r.end)?;
        let own = self.owns(&word);
        if !own && right(d, &word) {
            return None;
        }
        let mut ideas = Vec::new();
        if !own {
            d.suggest(&word, &mut ideas);
            ideas.truncate(5);
            if text.chars().skip(chars.start).take(chars.len()).any(|c| c == '’') {
                ideas.iter_mut().for_each(|i| *i = i.replace('\'', "’"));
            }
        }
        Some(Found { chars, word: bare(&word).into(), ideas, own })
    }

    fn owns(&self, word: &str) -> bool {
        let word = word.to_lowercase();
        self.own.contains_key(&word) || self.own.contains_key(bare(&word))
    }

    /// Adds a word to the person's own, or takes it out again.
    pub fn set_own(&mut self, store: &Store, word: &str, add: bool) -> std::io::Result<()> {
        if add {
            self.own.insert(word.to_lowercase(), word.into());
        } else {
            self.own.remove(&word.to_lowercase());
        }
        self.seen.borrow_mut().clear();
        store.save_words(self.own.values())
    }
}

/// Without a possessive ending.
fn bare(word: &str) -> &str {
    word.strip_suffix("'s").or_else(|| word.strip_suffix("'S")).unwrap_or(word)
}

fn right(d: &Dictionary, word: &str) -> bool {
    if d.check(word) || d.check(bare(word)) {
        return true;
    }
    // The dictionaries have café as cafe.
    let plain: String = word.chars().map(plain).collect();
    plain != word && (d.check(&plain) || d.check(bare(&plain)))
}

fn plain(c: char) -> char {
    match c {
        'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' => 'a',
        'ç' => 'c',
        'è' | 'é' | 'ê' | 'ë' => 'e',
        'ì' | 'í' | 'î' | 'ï' => 'i',
        'ñ' => 'n',
        'ò' | 'ó' | 'ô' | 'õ' | 'ö' => 'o',
        'ù' | 'ú' | 'û' | 'ü' => 'u',
        'À' | 'Á' | 'Â' | 'Ä' => 'A',
        'É' | 'È' | 'Ê' => 'E',
        'Ö' => 'O',
        'Ü' => 'U',
        c => c,
    }
}

/// The words worth checking. Leaves out addresses, tags, initials, names like
/// iPhone, anything with a number in it, and other alphabets.
fn words(text: &str) -> Vec<(Range<usize>, String)> {
    let c: Vec<char> = text.chars().collect();
    let mut found = Vec::new();
    for (start, piece) in runs(&c, 0, |c| !c.is_whitespace()) {
        let dotted = piece.windows(3).any(|w| w[0].is_alphanumeric() && w[1] == '.' && w[2].is_lowercase());
        if dotted
            || piece.iter().any(|c| matches!(c, '@' | '#' | '_' | '\\' | '/') && piece.len() > 1 && *c != '/')
            || piece.windows(3).any(|w| w == [':', '/', '/'])
        {
            continue;
        }
        for (at, w) in runs(piece, start, |c| c.is_alphanumeric() || matches!(c, '\'' | '’')) {
            let quote = |c: &&char| matches!(c, '\'' | '’');
            let (skip, drop) = (w.iter().take_while(quote).count(), w.iter().rev().take_while(quote).count());
            if skip + drop + 1 >= w.len() {
                continue;
            }
            let w = &w[skip..w.len() - drop];
            let odd = w.iter().any(|c| c.is_numeric() || *c > '\u{24f}' && *c != '’');
            let inner = w.windows(2).any(|p| p[0].is_lowercase() && p[1].is_uppercase());
            let initials = w.iter().filter(|c| c.is_uppercase()).count() > 1;
            if !(odd || inner || initials) {
                let word = w.iter().map(|c| if *c == '’' { '\'' } else { *c }).collect();
                found.push((at + skip..at + skip + w.len(), word));
            }
        }
    }
    found
}

/// The stretches of characters that pass, and where each one starts.
fn runs(c: &[char], from: usize, pass: impl Fn(char) -> bool) -> Vec<(usize, &[char])> {
    let mut at = from;
    let mut out = Vec::new();
    for part in c.chunk_by(|a, b| pass(*a) == pass(*b)) {
        if pass(part[0]) {
            out.push((at, part));
        }
        at += part.len();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn speller(english: English) -> Speller {
        let store = Store::at(std::env::temp_dir().join(format!("clack-no-words-{}", std::process::id())));
        Speller { english, dictionary: english.load(), ..Speller::new(&store) }
    }

    fn wrong(s: &Speller, text: &str) -> Vec<String> {
        let c: Vec<char> = text.chars().collect();
        s.wrong(text).iter().map(|r| c[r.clone()].iter().collect()).collect()
    }

    #[test]
    fn finds_what_is_wrong_and_only_that() {
        let s = speller(English::American);
        assert_eq!(wrong(&s, "Teh “quikc” brown fox’s definately-red tail."), ["Teh", "quikc", "definately"]);
        for fine in [
            "It’s the café’s naïve résumé, isn’t it? 'Quoted' words don't count.",
            "Write to someone@exmaple.com or see https://exmaple.com/thnig and exmaple.com.",
            "NASA’s iPhone has 3rd-party DNA and mRNA, #hashtagz, x, and/or snake_caze.",
            "Это по-русски. 日本語。",
            "",
        ] {
            assert_eq!(wrong(&s, fine), [""; 0], "{fine}");
        }
    }

    #[test]
    fn each_english_has_its_own_spelling() {
        let (us, ca, gb) = (speller(English::American), speller(English::Canadian), speller(English::British));
        let text = "The colour and color of the centre, organize, organise.";
        assert_eq!(wrong(&us, text), ["colour", "centre", "organise"]);
        assert_eq!(wrong(&ca, text), ["color", "organise"]);
        assert_eq!(wrong(&gb, text), ["color", "organize"]);
        for (l, e) in [
            ("en-CA", English::Canadian),
            ("en_AU.UTF-8", English::British),
            ("C", English::American),
            ("en-US", English::American),
            ("fr-CA", English::Off),
        ] {
            assert_eq!(English::of(l), e);
        }
    }

    #[test]
    fn ideas_and_words_of_your_own() {
        let dir = std::env::temp_dir().join(format!("clack-words-{}", std::process::id()));
        let store = Store::at(&dir);
        let mut s = speller(English::American);
        let f = s.at("I recieve it", 4).unwrap();
        assert_eq!((f.chars, f.ideas[0].as_str(), f.own), (2..9, "receive", false));
        assert_eq!(s.at("I dont’t", 4).map(|f| f.ideas.iter().any(|i| i.contains('\''))), Some(false));
        assert_eq!(s.at("I receive it", 4), None);

        let text = "Zorblax met zorblax’s ZORBLAX";
        let f = s.at(text, 14).unwrap();
        assert_eq!((f.word.as_str(), s.wrong(text).len()), ("zorblax", 2));
        s.set_own(&store, &f.word, true).unwrap();
        assert_eq!(s.wrong(text).len(), 0);
        assert!(s.at(text, 0).unwrap().own);
        assert_eq!(store.words(), ["zorblax"]);
        assert!(Speller::new(&store).owns("Zorblax"));
        s.set_own(&store, "Zorblax", false).unwrap();
        assert_eq!((s.wrong(text).len(), store.words().len()), (2, 0));
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// `cargo test --release --lib spelling_speed -- --ignored --nocapture`
    #[test]
    #[ignore = "a measurement"]
    fn spelling_speed() {
        let t = std::time::Instant::now();
        let s = speller(English::American);
        println!("load {:?}", t.elapsed());
        let text = "The quick brown fox jumps over the lazy dog and keeps on running home ";
        let many: Vec<String> = (0..500).map(|i| format!("{text}{i}")).collect();
        for what in ["first", "again"] {
            let t = std::time::Instant::now();
            many.iter().for_each(|m| drop(s.wrong(m)));
            println!("500 sentences, {what}: {:?}", t.elapsed());
        }
        for w in ["recieve", "definately", "zorblaxian", "antidisestablishmentarianisn"] {
            let t = std::time::Instant::now();
            let f = s.at(w, 1).unwrap();
            println!("{w}: {:?} in {:?}", f.ideas, t.elapsed());
        }
    }
}
