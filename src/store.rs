//! Files on disk: one JSON file per piece of writing, plus settings.

use crate::model::Doc;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::{fs, io};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub theme: String,
    pub font: String,
    pub font_size: f32,
    pub grain: f32,
    pub volume: f32,
    pub motion: bool,
    pub last_doc: Option<String>,
    pub window: [f32; 2],
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: "Cut Paper".into(),
            font: "Lora".into(),
            font_size: 17.0,
            grain: 0.6,
            volume: 0.7,
            motion: true,
            last_doc: None,
            window: [1240.0, 800.0],
        }
    }
}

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
            font_size: s.font_size.clamp(12.0, 28.0),
            grain: s.grain.clamp(0.0, 1.0),
            volume: s.volume.clamp(0.0, 1.0),
            ..s
        }
    }

    pub fn save_settings(&self, s: &Settings) -> io::Result<()> {
        write(&self.root.join("settings.json"), &serde_json::to_vec_pretty(s)?)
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

    /// Moves a piece out of the list. The file stays in the "deleted" folder.
    pub fn retire(&self, name: &str) -> io::Result<()> {
        let to = self.root.join("deleted");
        fs::create_dir_all(&to)?;
        fs::rename(self.doc_path(name), to.join(format!("{name}-{}.json", stamp())))
    }

    pub fn fresh_name(&self) -> String {
        let base = stamp();
        (0..).map(|i| format!("{}", base + i)).find(|n| !self.doc_path(n).exists()).unwrap()
    }
}

/// Reads a piece from anywhere, such as a `.clack` file someone sent.
pub fn read_file(path: &Path) -> io::Result<Doc> {
    let mut doc: Doc = serde_json::from_slice(&fs::read(path)?)?;
    doc.repair();
    Ok(doc)
}

/// Writes a whole piece to a file the user chose. Straight to that path, since
/// a temporary file beside it could need permission, or clash with theirs.
pub fn save_file(path: &Path, doc: &Doc) -> io::Result<()> {
    fs::write(path, serde_json::to_vec_pretty(doc)?)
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
}
