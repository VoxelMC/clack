//! Files on disk: one JSON file per piece of writing, plus settings.
//!
//! A piece can also belong to a `.clck` file the user chose. Every change is
//! saved here first and then to that file, and never over somebody else's
//! change to it.

use crate::model::Doc;
use crate::spell::English;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::{fs, io};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub theme: String,
    pub font: String,
    pub font_size: f32,
    /// How many characters fit across a card or a paragraph: the width of a 0
    /// in the writing font, like `ch` in CSS.
    pub ch: f32,
    /// Paragraphs reach both edges.
    pub justify: bool,
    pub grain: f32,
    pub volume: f32,
    pub motion: bool,
    pub spelling: English,
    /// Fetch newer versions of Clack by itself.
    pub updates: bool,
    pub last_doc: Option<String>,
    pub window: [f32; 2],
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: "Cut Paper".into(),
            font: "Lora".into(),
            font_size: 17.0,
            ch: 36.0,
            justify: false,
            grain: 0.6,
            volume: 0.7,
            motion: true,
            spelling: English::here(),
            updates: true,
            last_doc: None,
            window: [1240.0, 800.0],
        }
    }
}

/// The text sizes there are to choose from.
pub const SIZES: std::ops::RangeInclusive<f32> = 10.0..=40.0;

#[derive(Clone, Debug)]
pub struct Store {
    root: PathBuf,
}

impl Store {
    pub fn user() -> Self {
        let root = directories::ProjectDirs::from("io.github", "VoxelMC", "Clack")
            .map_or_else(|| PathBuf::from("Clack"), |d| d.data_dir().to_path_buf());
        Self { root }
    }

    pub fn at(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    pub fn folder(&self) -> &Path {
        &self.root
    }

    pub fn crashes(&self) -> PathBuf {
        self.root.join("crashes")
    }

    fn doc_path(&self, name: &str) -> PathBuf {
        self.root.join("writing").join(format!("{name}.json"))
    }

    pub fn settings(&self) -> Settings {
        let s: Settings = fs::read(self.root.join("settings.json"))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        Settings {
            font_size: s.font_size.clamp(*SIZES.start(), *SIZES.end()),
            ch: s.ch.clamp(20.0, 80.0),
            grain: s.grain.clamp(0.0, 1.0),
            volume: s.volume.clamp(0.0, 1.0),
            ..s
        }
    }

    pub fn save_settings(&self, s: &Settings) -> io::Result<()> {
        write(&self.root.join("settings.json"), &serde_json::to_vec_pretty(s)?)
    }

    /// Words people added to the dictionary, one on each line.
    pub fn words(&self) -> Vec<String> {
        let text = fs::read_to_string(self.root.join("words.txt")).unwrap_or_default();
        text.lines().map(str::trim).filter(|w| !w.is_empty()).map(Into::into).collect()
    }

    pub fn save_words<'a>(&self, words: impl Iterator<Item = &'a String>) -> io::Result<()> {
        let text: String = words.map(|w| format!("{w}\n")).collect();
        write(&self.root.join("words.txt"), text.as_bytes())
    }

    /// Every saved piece as (file name, title), most recently changed first.
    pub fn list(&self) -> Vec<(String, String)> {
        let Ok(dir) = fs::read_dir(self.root.join("writing")) else { return Vec::new() };
        let mut found: Vec<_> = dir
            .flatten()
            .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
            .filter_map(|e| {
                let name = e.path().file_stem()?.to_str()?.to_string();
                let title = self.load(&name).map(|d| d.title).unwrap_or_else(|_| format!("{name} (can't be read)"));
                Some((e.metadata().ok()?.modified().ok()?, name, title))
            })
            .collect();
        found.sort_by_key(|f| std::cmp::Reverse(f.0));
        found.into_iter().map(|f| (f.1, f.2)).collect()
    }

    pub fn load(&self, name: &str) -> io::Result<Doc> {
        read_file(&self.doc_path(name))
    }

    pub fn save(&self, name: &str, doc: &Doc) -> io::Result<()> {
        write(&self.doc_path(name), &serde_json::to_vec_pretty(doc)?)
    }

    /// Which pieces belong to a file, by name.
    fn files(&self) -> BTreeMap<String, Linked> {
        let found = fs::read(self.root.join("files.json")).ok();
        found.and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    fn set_files(&self, files: &BTreeMap<String, Linked>) -> io::Result<()> {
        write(&self.root.join("files.json"), &serde_json::to_vec_pretty(files)?)
    }

    /// The file a piece belongs to.
    pub fn file_of(&self, name: &str) -> Option<PathBuf> {
        self.files().remove(name).map(|f| f.path)
    }

    /// The piece that belongs to a file.
    pub fn piece_for(&self, path: &Path) -> Option<String> {
        let real = |p: &Path| fs::canonicalize(p).unwrap_or_else(|_| p.into());
        let path = real(path);
        self.files().into_iter().find(|f| real(&f.1.path) == path && self.doc_path(&f.0).exists()).map(|f| f.0)
    }

    /// Writes a piece to a file, whatever is there, and makes it the piece's own.
    pub fn save_as(&self, name: &str, path: &Path, doc: &Doc) -> io::Result<()> {
        self.save(name, doc)?;
        let bytes = serde_json::to_vec_pretty(doc)?;
        write_there(path, &bytes)?;
        let other = self.piece_for(path);
        let mut files = self.files();
        if let Some(other) = other {
            files.remove(&other);
        }
        files.insert(name.into(), Linked { path: path.into(), seen: mark(&bytes), behind: false });
        self.set_files(&files)
    }

    /// Takes in a file as a piece of its own, and returns the piece's name. A
    /// file that was opened before is still the same piece.
    pub fn take_in(&self, path: &Path) -> io::Result<String> {
        if let Some(name) = self.piece_for(path) {
            return Ok(name);
        }
        let bytes = fs::read(path)?;
        let doc = parse(&bytes)?;
        let name = self.fresh_name();
        self.save(&name, &doc)?;
        let mut files = self.files();
        files.insert(name.clone(), Linked { path: path.into(), seen: mark(&bytes), behind: false });
        self.set_files(&files)?;
        Ok(name)
    }

    /// Brings a piece's file up to date with the piece.
    pub fn sync(&self, name: &str, doc: &Doc) -> Sync {
        let mut files = self.files();
        let Some(f) = files.get_mut(name) else { return Sync::Alone };
        let was = f.clone();
        let found = fs::read(&f.path);
        let result = match (found, serde_json::to_vec_pretty(doc)) {
            (Err(e), _) if e.kind() == io::ErrorKind::NotFound => Sync::Missing,
            (Err(e), _) => Sync::Failed(e.to_string()),
            (_, Err(e)) => Sync::Failed(e.to_string()),
            (Ok(there), Ok(bytes)) if there == bytes => {
                f.seen = mark(&bytes);
                Sync::Saved
            }
            (Ok(there), _) if mark(&there) != f.seen => Sync::Changed,
            (Ok(_), Ok(bytes)) => match write_there(&f.path, &bytes) {
                Ok(()) => {
                    f.seen = mark(&bytes);
                    Sync::Saved
                }
                Err(e) => Sync::Failed(e.to_string()),
            },
        };
        f.behind = result != Sync::Saved;
        if *f != was
            && let Err(e) = self.set_files(&files)
        {
            return Sync::Failed(e.to_string());
        }
        result
    }

    /// Loads a piece, with anything its file gained elsewhere. If both have
    /// changed, the one from here is kept as another piece.
    pub fn open(&self, name: &str) -> io::Result<(Doc, Sync)> {
        let here = self.load(name);
        let mut files = self.files();
        let Some(f) = files.get_mut(name) else { return Ok((here?, Sync::Alone)) };
        let bytes = match fs::read(&f.path) {
            Ok(b) => b,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok((here?, Sync::Missing)),
            Err(e) => return Ok((here?, Sync::Failed(e.to_string()))),
        };
        let same = mark(&bytes) == f.seen;
        let there = match parse(&bytes) {
            Ok(d) => d,
            Err(e) => return Ok((here?, Sync::Failed(e.to_string()))),
        };
        let mut result = Sync::Saved;
        if let Ok(here) = here {
            if same || here == there {
                return Ok((here, Sync::Saved));
            }
            if f.behind {
                let title = format!("{} (from this computer)", here.title);
                self.save(&self.fresh_name(), &Doc { title, ..here })?;
                result = Sync::Changed;
            }
        }
        self.save(name, &there)?;
        (f.seen, f.behind) = (mark(&bytes), false);
        self.set_files(&files)?;
        Ok((there, result))
    }

    /// Moves a piece out of the list. A file it belongs to is not touched. The file stays in the "deleted" folder.
    pub fn retire(&self, name: &str) -> io::Result<()> {
        let to = self.root.join("deleted");
        fs::create_dir_all(&to)?;
        fs::rename(self.doc_path(name), to.join(format!("{name}-{}.json", stamp())))?;
        let mut files = self.files();
        if files.remove(name).is_some() { self.set_files(&files) } else { Ok(()) }
    }

    pub fn fresh_name(&self) -> String {
        let base = stamp();
        (0..).map(|i| format!("{}", base + i)).find(|n| !self.doc_path(n).exists()).unwrap()
    }
}

/// The file a piece belongs to.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Linked {
    path: PathBuf,
    /// A mark of what was in the file when it was last read or written here.
    seen: u64,
    /// The piece has changes that could not be written to the file.
    #[serde(default)]
    behind: bool,
}

/// How a piece and its file stand.
#[derive(Clone, Debug, PartialEq)]
pub enum Sync {
    /// It has no file.
    Alone,
    Saved,
    /// The file isn't where it was.
    Missing,
    /// Something else changed the file.
    Changed,
    Failed(String),
}

impl Sync {
    /// The file could not be saved to.
    pub fn stuck(&self) -> bool {
        !matches!(self, Sync::Alone | Sync::Saved)
    }
}

/// Tells one version of a file from another (FNV-1a).
fn mark(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3))
}

fn parse(bytes: &[u8]) -> io::Result<Doc> {
    let mut doc: Doc = serde_json::from_slice(bytes)?;
    doc.repair();
    Ok(doc)
}

fn read_file(path: &Path) -> io::Result<Doc> {
    parse(&fs::read(path)?)
}

/// Writes a file the user chose. Straight to that path, since a temporary file
/// beside it could need permission, or clash with theirs. If this is cut short,
/// the piece itself is still whole.
fn write_there(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut f = fs::File::create(path)?;
    io::Write::write_all(&mut f, bytes)?;
    f.sync_all()
}

fn stamp() -> u128 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis())
}

/// Writes beside the target and swaps it in, so a crash can't leave half a file.
fn write(path: &Path, bytes: &[u8]) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("tmp");
    let mut f = fs::File::create(&tmp)?;
    io::Write::write_all(&mut f, bytes)?;
    f.sync_all()?;
    fs::rename(tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_and_damaged_files() {
        let dir = std::env::temp_dir().join(format!("clack-store-{}", stamp()));
        let s = Store::at(&dir);
        let mut d = Doc::new("Essay");
        d.import("One. Two.", [0.0, 0.0], 6);
        s.save("a", &d).unwrap();
        assert_eq!(s.load("a").unwrap(), d);
        fs::write(s.doc_path("b"), "{ nope").unwrap();
        assert!(s.load("b").is_err());
        assert_eq!(s.list().len(), 2);
        s.retire("a").unwrap();
        assert_eq!(s.list().len(), 1);
        assert_eq!(fs::read_dir(dir.join("deleted")).unwrap().count(), 1);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_piece_and_its_file() {
        let dir = std::env::temp_dir().join(format!("clack-files-{}", stamp()));
        let s = Store::at(dir.join("store"));
        let (one, two) = (dir.join("one.clck"), dir.join("two.clck"));
        let doc = |t: &str| Doc::new(t);
        s.save("a", &doc("A")).unwrap();
        assert_eq!(s.sync("a", &doc("A")), Sync::Alone);
        s.save_as("a", &one, &doc("A")).unwrap();
        assert_eq!((s.file_of("a"), s.take_in(&one).unwrap()), (Some(one.clone()), "a".into()));

        // Changes go to the file, and changes to the file come in.
        let edit = |t: &str| {
            s.save("a", &doc(t)).unwrap();
            s.sync("a", &doc(t))
        };
        assert_eq!(edit("A2"), Sync::Saved);
        assert_eq!(read_file(&one).unwrap(), doc("A2"));
        fs::write(&one, serde_json::to_vec(&doc("Theirs")).unwrap()).unwrap();
        assert_eq!(s.open("a").unwrap(), (doc("Theirs"), Sync::Saved));
        assert_eq!(s.list().len(), 1);

        // When both changed, nothing is written over and both are kept.
        fs::write(&one, serde_json::to_vec(&doc("Theirs 2")).unwrap()).unwrap();
        assert_eq!(edit("Mine"), Sync::Changed);
        assert_eq!(read_file(&one).unwrap(), doc("Theirs 2"));
        assert_eq!(s.open("a").unwrap(), (doc("Theirs 2"), Sync::Changed));
        assert!(s.list().iter().any(|p| p.1 == "Mine (from this computer)"));
        assert_eq!(edit("Theirs 3"), Sync::Saved);

        // A file that moved is not made again. It catches up once it's back.
        fs::rename(&one, &two).unwrap();
        assert_eq!(edit("Away"), Sync::Missing);
        assert!(!one.exists());
        assert_eq!(s.open("a").unwrap(), (doc("Away"), Sync::Missing));
        fs::rename(&two, &one).unwrap();
        assert_eq!(edit("Away"), Sync::Saved);

        // A damaged file doesn't take the piece with it.
        fs::write(&one, "{ nope").unwrap();
        assert_eq!(edit("Whole"), Sync::Changed);
        assert!(matches!(s.open("a").unwrap(), (d, Sync::Failed(_)) if d == doc("Whole")));

        // Saving over another piece's file takes it from that piece, and
        // deleting a piece leaves its file.
        s.save_as("b", &one, &doc("B")).unwrap();
        assert_eq!((s.file_of("a"), s.file_of("b")), (None, Some(one.clone())));
        s.retire("b").unwrap();
        assert_eq!((s.file_of("b"), read_file(&one).unwrap()), (None, doc("B")));
        fs::remove_dir_all(dir).unwrap();
    }
}
