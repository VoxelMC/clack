//! Keeps Clack up to date. Now and then it asks GitHub for the newest release,
//! fetches it, checks it, and puts it where this copy is. What is running stays
//! as it was until the next start.
//!
//! The system's own `curl` does the asking. It sends nothing about the writing.

use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{OnceLock, mpsc};
use std::time::{Duration, Instant};
use std::{fs, io};

const HOME: &str = "https://github.com/VoxelMC/clack/releases";
const VERSION: &str = env!("CARGO_PKG_VERSION");
const EVERY: Duration = Duration::from_hours(6);
/// Beside the app, so that moving things into place can't stop halfway.
const STAGE: &str = ".clack-update";

/// What a release calls the file for this kind of computer.
const FILE: Option<&str> = if cfg!(target_os = "macos") {
    Some("Clack-mac.zip")
} else if cfg!(all(windows, target_arch = "x86_64")) {
    Some("Clack-windows.exe")
} else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
    Some("Clack-linux")
} else {
    None
};

/// Copies built by hand are left alone. GitHub sets this for the ones it builds.
const ON: bool = option_env!("CLACK_UPDATES").is_some() && FILE.is_some();

#[derive(Clone, Debug, PartialEq)]
pub enum Status {
    /// There is nothing newer.
    Newest,
    /// This version is in place, there, and starts next time.
    Ready(String, PathBuf),
    /// This version is out, but Clack can't replace itself where it is.
    ByHand(String),
    Failed(String),
}

pub struct Updates {
    /// How each check went arrives here.
    pub news: (mpsc::Sender<Status>, mpsc::Receiver<Status>),
    /// The newer version that was found, if any.
    pub found: Option<Status>,
    checked: Option<Instant>,
    busy: bool,
    /// Somebody is waiting to hear how it went.
    asked: bool,
}

impl Default for Updates {
    fn default() -> Self {
        Self { news: mpsc::channel(), found: None, checked: None, busy: false, asked: false }
    }
}

impl Updates {
    /// Checks when it's time to, and returns anything worth saying.
    pub fn poll(&mut self, ctx: &egui::Context, on: bool) -> Option<Status> {
        if ON && on && self.found.is_none() && self.checked.is_none_or(|t| t.elapsed() > EVERY) {
            self.check(ctx);
        }
        let status = self.news.1.try_recv().ok()?;
        self.busy = false;
        let asked = std::mem::take(&mut self.asked);
        if matches!(status, Status::Ready(..) | Status::ByHand(_)) {
            self.found = Some(status.clone());
            return Some(status);
        }
        asked.then_some(status)
    }

    /// Checks because somebody asked. Returns what to say meanwhile.
    pub fn ask(&mut self, ctx: &egui::Context) -> &'static str {
        if !ON {
            return "This copy of Clack was built by hand, so it doesn't update itself";
        }
        self.asked = true;
        self.check(ctx);
        "Looking for a newer Clack…"
    }

    fn check(&mut self, ctx: &egui::Context) {
        if std::mem::replace(&mut self.busy, true) {
            return;
        }
        self.checked = Some(Instant::now());
        let (send, ctx) = (self.news.0.clone(), ctx.clone());
        std::thread::spawn(move || {
            let status = here().and_then(|app| update(HOME, VERSION, &app)).unwrap_or_else(Status::Failed);
            let _ = send.send(status);
            ctx.request_repaint();
        });
    }
}

static NEXT: OnceLock<PathBuf> = OnceLock::new();

/// Start this once Clack has closed.
pub fn restart_as(app: PathBuf) {
    let _ = NEXT.set(app);
}

/// The last thing `main` does, when everything is saved.
pub fn start_next() -> io::Result<()> {
    let Some(app) = NEXT.get() else { return Ok(()) };
    if cfg!(target_os = "macos") {
        Command::new("/usr/bin/open").arg("-n").arg(app).status().map(drop)
    } else {
        Command::new(app).spawn().map(drop)
    }
}

/// Where people can fetch the newest one themselves.
pub fn page() -> String {
    format!("{HOME}/latest")
}

/// What to replace: the program, or on a Mac the whole app around it.
fn here() -> Result<PathBuf, String> {
    let exe = std::env::current_exe().and_then(fs::canonicalize).map_err(|e| e.to_string())?;
    if !cfg!(target_os = "macos") {
        return Ok(exe);
    }
    let app = exe.ancestors().find(|p| p.extension().is_some_and(|x| x == "app"));
    app.map(Path::to_path_buf).ok_or_else(|| "this isn't running as an app".into())
}

/// The `latest.json` in each release.
#[derive(Deserialize)]
struct Latest {
    version: String,
    sha256: BTreeMap<String, String>,
}

fn number(version: &str) -> Option<[u32; 3]> {
    let parts: Vec<u32> = version.split('.').map(|n| n.parse().ok()).collect::<Option<_>>()?;
    parts.try_into().ok()
}

fn update(home: &str, version: &str, app: &Path) -> Result<Status, String> {
    let file = FILE.ok_or("there are no builds for this kind of computer")?;
    let stage = app.with_file_name(STAGE);
    // Left from last time. Windows can't delete a program while it runs.
    let _ = fs::remove_dir_all(&stage);

    let latest = curl(&format!("{home}/latest/download/latest.json"), 30, None)?;
    let latest: Latest = serde_json::from_slice(&latest).map_err(|e| e.to_string())?;
    let new = number(&latest.version).ok_or("the newest version has no proper number")?;
    if number(version).is_none_or(|now| new <= now) {
        return Ok(Status::Newest);
    }
    let sum = latest.sha256.get(file).ok_or("the newest version isn't out for this kind of computer")?;
    if fs::create_dir(&stage).is_err() {
        return Ok(Status::ByHand(latest.version));
    }
    let result = (|| {
        let got = stage.join(file);
        curl(&format!("{home}/download/v{}/{file}", latest.version), 1800, Some(&got))?;
        let bytes = fs::read(&got).map_err(|e| e.to_string())?;
        let real: String = Sha256::digest(&bytes).iter().map(|b| format!("{b:02x}")).collect();
        if !real.eq_ignore_ascii_case(sum) {
            return Err("the download was damaged".into());
        }
        let new = unpack(&got, &stage)?;
        Ok(match swap(&new, app, &stage.join("old")) {
            Ok(()) => Status::Ready(latest.version, app.into()),
            Err(_) => Status::ByHand(latest.version),
        })
    })();
    // Never while the only copy is in there.
    if app.exists() {
        let _ = fs::remove_dir_all(&stage);
    }
    result
}

/// Puts `new` where `app` is, or leaves everything as it was.
fn swap(new: &Path, app: &Path, old: &Path) -> io::Result<()> {
    fs::rename(app, old)?;
    fs::rename(new, app).inspect_err(|_| {
        let _ = fs::rename(old, app);
    })
}

#[cfg(target_os = "macos")]
fn unpack(got: &Path, stage: &Path) -> Result<PathBuf, String> {
    run(Command::new("/usr/bin/ditto").args(["-x", "-k"]).arg(got).arg(stage))?;
    let app = stage.join("Clack.app");
    run(Command::new("/usr/bin/codesign").args(["--verify", "--strict"]).arg(&app))?;
    Ok(app)
}

#[cfg(not(target_os = "macos"))]
fn unpack(got: &Path, _: &Path) -> Result<PathBuf, String> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(got, fs::Permissions::from_mode(0o755)).map_err(|e| e.to_string())?;
    }
    Ok(got.into())
}

/// Fetches into a file, or returns what it fetched.
fn curl(url: &str, seconds: u32, to: Option<&Path>) -> Result<Vec<u8>, String> {
    // By its full path, so that nothing lying beside Clack can pose as it.
    let program = if cfg!(target_os = "macos") {
        PathBuf::from("/usr/bin/curl")
    } else if cfg!(windows) {
        let root = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
        Path::new(&root).join(r"System32\curl.exe")
    } else {
        PathBuf::from("curl")
    };
    let only = if cfg!(test) { "=http" } else { "=https" };
    let mut c = Command::new(program);
    // -q leaves out anyone's own curl settings.
    c.args(["-q", "--fail", "--silent", "--show-error", "--location", "--connect-timeout", "15"]);
    c.args(["--proto", only, "--proto-redir", only, "--max-time", &seconds.to_string()]);
    if let Some(to) = to {
        c.arg("--output").arg(to);
    }
    run(c.arg(url))
}

fn run(c: &mut Command) -> Result<Vec<u8>, String> {
    #[cfg(windows)]
    {
        // No console window.
        std::os::windows::process::CommandExt::creation_flags(c, 0x0800_0000);
    }
    let out = c.output().map_err(|e| format!("{}: {e}", c.get_program().display()))?;
    if out.status.success() {
        return Ok(out.stdout);
    }
    let said = String::from_utf8_lossy(&out.stderr);
    Err(said.lines().next().map_or_else(|| out.status.to_string(), str::to_string))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    /// Serves these paths until the test ends, and nothing else.
    fn serve(pages: Vec<(String, Vec<u8>)>) -> String {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let home = format!("http://{}", l.local_addr().unwrap());
        std::thread::spawn(move || {
            for mut s in l.incoming().flatten() {
                let (mut asked, mut buf) = (Vec::new(), [0; 1024]);
                while !asked.ends_with(b"\r\n\r\n") {
                    match s.read(&mut buf) {
                        Ok(n) if n > 0 => asked.extend(&buf[..n]),
                        _ => break,
                    }
                }
                let asked = String::from_utf8_lossy(&asked).to_string();
                let path = asked.split(' ').nth(1).unwrap_or_default();
                let page = pages.iter().find(|p| p.0 == path);
                let (code, body) = page.map_or(("404 Not Found", &[][..]), |p| ("200 OK", &p.1));
                let head = format!("HTTP/1.1 {code}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
                let _ = s.write_all(head.as_bytes()).and_then(|()| s.write_all(body));
            }
        });
        home
    }

    fn release(version: &str, file: &[u8], sum: Option<&str>) -> String {
        let name = FILE.unwrap();
        let real: String = Sha256::digest(file).iter().map(|b| format!("{b:02x}")).collect();
        let latest = format!(r#"{{"version":"{version}","sha256":{{"{name}":"{}"}}}}"#, sum.unwrap_or(&real));
        serve(vec![
            ("/latest/download/latest.json".into(), latest.into()),
            (format!("/download/v{version}/{name}"), file.into()),
        ])
    }

    fn folder(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("clack-update-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        fs::canonicalize(d).unwrap()
    }

    /// Something installed, a newer one as a release has it, and a way to tell
    /// which one is there.
    #[cfg(not(target_os = "macos"))]
    fn copies(d: &Path) -> (PathBuf, Vec<u8>, impl Fn() -> String) {
        let app = d.join("clack");
        fs::write(&app, "old").unwrap();
        let there = app.clone();
        (app, b"new".into(), move || fs::read_to_string(&there).unwrap())
    }

    #[cfg(target_os = "macos")]
    fn copies(d: &Path) -> (PathBuf, Vec<u8>, impl Fn() -> String) {
        let make = |app: &Path, what: &str| {
            fs::create_dir_all(app.join("Contents/MacOS")).unwrap();
            fs::create_dir_all(app.join("Contents/Resources")).unwrap();
            fs::copy(std::env::current_exe().unwrap(), app.join("Contents/MacOS/clack")).unwrap();
            fs::copy("packaging/Info.plist", app.join("Contents/Info.plist")).unwrap();
            fs::write(app.join("Contents/Resources/which"), what).unwrap();
            run(Command::new("codesign").args(["--force", "--sign", "-"]).arg(app)).unwrap();
        };
        let (app, made, zip) = (d.join("Clack.app"), d.join("made/Clack.app"), d.join("new.zip"));
        make(&app, "old");
        make(&made, "new");
        run(Command::new("ditto").args(["-c", "-k", "--keepParent"]).arg(&made).arg(&zip)).unwrap();
        let there = app.join("Contents/Resources/which");
        (app, fs::read(zip).unwrap(), move || fs::read_to_string(&there).unwrap())
    }

    #[test]
    fn versions() {
        assert!(number("0.10.0") > number("0.9.9"));
        for bad in ["", "1.2", "1.2.3.4", "1.2.x", "../../1"] {
            assert_eq!(number(bad), None);
        }
    }

    #[test]
    fn a_newer_one_takes_its_place() {
        let d = folder("swap");
        let (app, new, which) = copies(&d);
        let ready = Status::Ready("0.10.0".into(), app.clone());
        assert_eq!(update(&release("0.10.0", &new, None), "0.9.0", &app), Ok(ready));
        assert_eq!(which(), "new");
        assert!(!d.join(STAGE).exists());
        #[cfg(target_os = "linux")]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(fs::metadata(&app).unwrap().permissions().mode() & 0o777, 0o755);
        }
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn anything_wrong_leaves_it_alone() {
        let d = folder("wrong");
        let (app, new, which) = copies(&d);
        for same in ["0.9.0", "0.8.9"] {
            assert_eq!(update(&release(same, &new, None), "0.9.0", &app), Ok(Status::Newest));
        }
        let damaged = release("1.0.0", &new, Some("00"));
        assert_eq!(update(&damaged, "0.9.0", &app), Err("the download was damaged".into()));
        assert!(update(&serve(vec![]), "0.9.0", &app).unwrap_err().contains("404"));
        assert!(update(&release("../1.0.0", &new, None), "0.9.0", &app).is_err());
        // Nowhere to put it: something is in the way that can't be cleared.
        fs::write(d.join(STAGE), "").unwrap();
        assert_eq!(update(&release("1.0.0", &new, None), "0.9.0", &app), Ok(Status::ByHand("1.0.0".into())));
        assert_eq!(which(), "old");
        // A swap that fails halfway goes back.
        assert!(swap(&d.join("nothing"), &app, &d.join("old")).is_err());
        assert_eq!(which(), "old");
        fs::remove_dir_all(&d).unwrap();
    }
}
