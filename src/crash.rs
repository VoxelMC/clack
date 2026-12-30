//! Crash files: what went wrong, where, and what was happening just before.
//! They stay on this computer and never hold any of the writing.

use std::backtrace::Backtrace;
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Instant, SystemTime, UNIX_EPOCH};
use std::{fs, io};

const ACTIONS: usize = 30;
const FILES: usize = 20;

static FOLDER: OnceLock<PathBuf> = OnceLock::new();
static STARTED: OnceLock<Instant> = OnceLock::new();
static TRAIL: Mutex<VecDeque<String>> = Mutex::new(VecDeque::new());

/// From here on, a panic on any thread leaves a file in this folder.
pub fn install(folder: PathBuf) {
    let _ = FOLDER.set(folder);
    STARTED.get_or_init(Instant::now);
    let usual = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let said = info.payload();
        let said = said.downcast_ref::<String>().map(String::as_str).or(said.downcast_ref::<&str>().copied());
        let at = info.location().map_or("unknown".into(), |l| format!("{}:{}", l.file(), l.line()));
        let thread = std::thread::current().name().unwrap_or("unnamed").to_string();
        report(&format!("{}\nAt: {at}\nThread: {thread}", redact(said.unwrap_or("no message"))));
        usual(info);
    }));
}

/// Remembers an action for the next crash file. Never pass in any writing.
pub fn note(what: impl Into<String>) {
    let at = STARTED.get_or_init(Instant::now).elapsed().as_secs_f32();
    if let Ok(mut t) = TRAIL.lock() {
        if t.len() == ACTIONS {
            t.pop_front();
        }
        t.push_back(format!("{at:8.1}s  {}", what.into()));
    }
}

/// Writes a crash file. Does nothing before `install`.
pub fn report(problem: &str) -> Option<PathBuf> {
    let folder = FOLDER.get()?;
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    let up = STARTED.get().map_or(0.0, |s| s.elapsed().as_secs_f32());
    // The crash may have happened while this was held, so don't wait for it.
    let trail = TRAIL.try_lock().map(|t| t.iter().cloned().collect::<Vec<_>>().join("\n")).unwrap_or_default();
    let text = format!(
        "Clack {} crash\n\nProblem: {problem}\nWhen: {} UTC, {up:.1}s after opening\nSystem: {} {}\n\n\
         Just before:\n{trail}\n\nBacktrace:\n{}\n",
        env!("CARGO_PKG_VERSION"),
        utc(now.as_secs(), ':'),
        std::env::consts::OS,
        std::env::consts::ARCH,
        Backtrace::force_capture(),
    );
    fs::create_dir_all(folder).ok()?;
    let name = format!("crash {}-{:03}.txt", utc(now.as_secs(), '-'), now.subsec_millis());
    let path = folder.join(name);
    fs::write(&path, text).ok()?;
    prune(folder);
    Some(path)
}

/// Panic messages quote the text they choked on, and that could be a sentence.
fn redact(s: &str) -> String {
    let mut s = s.to_string();
    for q in ['`', '"'] {
        if let Some(a) = s.find(q) {
            let z = s.rfind(q).filter(|z| *z > a).map_or(s.len(), |z| z + 1);
            s.replace_range(a..z, "[hidden]");
        }
    }
    s
}

/// Keeps the newest files. Their names sort by date.
fn prune(folder: &Path) {
    let Ok(dir) = fs::read_dir(folder) else { return };
    let ours = |p: &PathBuf| {
        p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("crash ") && n.ends_with(".txt"))
    };
    let mut files: Vec<PathBuf> = dir.flatten().map(|e| e.path()).filter(ours).collect();
    files.sort();
    for old in files.iter().rev().skip(FILES) {
        let _ = fs::remove_file(old);
    }
}

fn utc(secs: u64, colon: char) -> String {
    let (days, s) = ((secs / 86400) as i64, secs % 86400);
    // Days to a date, counting years from March so that leap days come last.
    let z = days + 719_468;
    let era = z / 146_097;
    let doe = z % 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    let day = doy - (153 * mp + 2) / 5 + 1;
    format!("{year}-{month:02}-{day:02} {:02}{colon}{:02}{colon}{:02}", s / 3600, s / 60 % 60, s % 60)
}

/// Shows a folder in Finder, Explorer or the file manager.
pub fn open_folder(folder: &Path) -> io::Result<()> {
    fs::create_dir_all(folder)?;
    open(folder.as_os_str())
}

/// Opens a folder or a web page with whatever the system uses for it.
pub fn open(what: &std::ffi::OsStr) -> io::Result<()> {
    let program = if cfg!(target_os = "macos") {
        "open"
    } else if cfg!(windows) {
        "explorer"
    } else {
        "xdg-open"
    };
    let mut child = std::process::Command::new(program).arg(what).spawn()?;
    std::thread::spawn(move || child.wait());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates() {
        assert_eq!(utc(0, ':'), "1970-01-01 00:00:00");
        assert_eq!(utc(951_782_400, ':'), "2000-02-29 00:00:00");
        assert_eq!(utc(1_798_761_599, '-'), "2026-12-31 23-59-59");
    }

    #[test]
    fn writing_is_hidden() {
        let s = redact("byte index 2 is not a char boundary; it is inside 'é' (bytes 1..3) of `My ` secret`");
        assert!(!s.contains("secret") && s.starts_with("byte index 2"));
        assert!(!redact("called unwrap on an Err: \"private").contains("private"));
        assert_eq!(redact("index out of bounds: the len is 3"), "index out of bounds: the len is 3");
    }
}
