//! Its own file, and so its own process, because the panic hook is global.

use clack::crash;

#[test]
fn a_crash_leaves_a_file() {
    let dir = std::env::temp_dir().join(format!("clack-crash-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    crash::install(dir.clone());
    crash::note("Clicked paragraph 2");
    let text = String::from("né secret words");
    let died = std::thread::Builder::new().name("window".into()).spawn(move || text[..2].len()).unwrap().join();
    assert!(died.is_err());
    let files: Vec<_> = std::fs::read_dir(&dir).unwrap().flatten().collect();
    assert_eq!(files.len(), 1);
    let s = std::fs::read_to_string(files[0].path()).unwrap();
    println!("{s}");
    for part in ["Problem: ", "tests/crash.rs:", "Thread: window", "Clicked paragraph 2", "a_crash_leaves_a_file"] {
        assert!(s.replace('\\', "/").contains(part), "{part} is missing from {s}");
    }
    assert!(!s.contains("secret"));
    // Only the newest are kept, and other files are left alone.
    std::fs::write(dir.join("notes.txt"), "mine").unwrap();
    for i in 0..25 {
        std::fs::write(dir.join(format!("crash 2001-01-01 00-00-{i:02}-000.txt")), "old").unwrap();
    }
    let newest = crash::report("Again").unwrap();
    assert!(newest.exists() && dir.join("notes.txt").exists());
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 21);
    std::fs::remove_dir_all(dir).unwrap();
}
