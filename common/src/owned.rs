//! Uninstalling from a Program Files folder. It can be older than WinRust or hold the user's own files, so only the files
//! WinRust puts there go, and the folder only when nothing else is left in it. (After WinRust b6d32d58.)
use std::{fs, io::ErrorKind, os::windows::fs::MetadataExt, path::Path, thread, time::Duration};

/// `name` is `own` (`?` = any one letter or digit: `serve-?.log`), or what an update left of it (`x.exe.new`, `x.exe.old`,
/// `x.exe.old1767312000`: see the installer's update/swap.rs).
fn ours(name: &str, own: &str) -> bool {
    let name = name.to_ascii_lowercase();
    let mut rest = name.chars();
    for c in own.chars() {
        match rest.next() {
            Some(n) if n == c || (c == '?' && n.is_ascii_alphanumeric()) => {}
            _ => return false,
        }
    }
    match rest.as_str() {
        "" => true,
        ".new" | ".old" => own.ends_with(".exe"),
        r => own.ends_with(".exe") && r.strip_prefix(".old").is_some_and(|t| t.bytes().all(|b| b.is_ascii_digit())),
    }
}

/// Windows or an antivirus can hold the file of a program that was just ended for a few seconds (#422).
fn remove_file(path: &Path) -> Result<(), String> {
    let mut tries = 0;
    loop {
        match fs::remove_file(path) {
            Ok(()) => return Ok(()),
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(()),
            Err(e) if tries < 30 && matches!(e.raw_os_error(), Some(5 | 32)) => thread::sleep(Duration::from_millis(200)),
            Err(e) => return Err(format!("{}: {e}", path.display())),
        }
        tries += 1;
    }
}

/// Deletes the files `own` names (lower case) from `dir`, then `dir` itself if it is empty. Subfolders and other files stay,
/// and a folder that is really a link to another place is left alone. Everything deletable goes even when one file is held;
/// that one is the error.
pub fn remove(dir: &Path, own: &[&str]) -> Result<(), String> {
    const REPARSE_POINT: u32 = 0x400;
    let err = |e: std::io::Error| format!("{}: {e}", dir.display());
    match fs::symlink_metadata(dir) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(err(e)),
        Ok(m) if !m.is_dir() || m.file_attributes() & REPARSE_POINT != 0 => return Err(err(ErrorKind::NotADirectory.into())),
        Ok(_) => {}
    }
    let mut failed = vec![];
    for e in fs::read_dir(dir).map_err(err)?.flatten() {
        let mine = e.file_name().to_str().is_some_and(|n| own.iter().any(|o| ours(n, o)));
        if mine && e.file_type().is_ok_and(|t| !t.is_dir()) {
            failed.extend(remove_file(&e.path()).err());
        }
    }
    if !failed.is_empty() {
        return Err(failed.join("; "));
    }
    match fs::remove_dir(dir) {
        Err(e) if !matches!(e.kind(), ErrorKind::NotFound | ErrorKind::DirectoryNotEmpty) => Err(err(e)),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("winrust-owned-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir(&d).unwrap();
        d
    }

    #[test]
    fn knows_its_own_files_and_what_updates_leave() {
        for n in ["rs.exe", "RS.EXE", "rs.exe.new", "rs.exe.old", "rs.exe.old1767312000"] {
            assert!(ours(n, "rs.exe"), "{n}");
        }
        for n in ["rs.exe.old.notes", "rs.exe.bak", "my rs.exe", "rs.ex", "rs.exe2"] {
            assert!(!ours(n, "rs.exe"), "{n}");
        }
        assert!(ours("serve-C.log", "serve-?.log") && !ours("serve-.log", "serve-?.log") && !ours("serve-C.log.old", "serve-?.log"));
    }

    #[test]
    fn other_files_and_folders_stay() {
        let d = dir("mixed");
        for f in ["app.exe", "app.exe.old", "app.cfg", "notes.txt"] {
            fs::write(d.join(f), "x").unwrap();
        }
        fs::create_dir(d.join("documents")).unwrap();
        fs::write(d.join("documents/app.exe"), "x").unwrap();
        remove(&d, &["app.exe", "app.cfg"]).unwrap();
        let mut left: Vec<String> = fs::read_dir(&d).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        left.sort();
        assert_eq!(left, ["documents", "notes.txt"]);
        assert!(d.join("documents/app.exe").is_file());
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn an_emptied_folder_goes_and_a_repeat_is_fine() {
        let d = dir("empty");
        fs::write(d.join("app.exe"), "x").unwrap();
        remove(&d, &["app.exe"]).unwrap();
        assert!(!d.exists());
        remove(&d, &["app.exe"]).unwrap();
    }

    #[test]
    fn waits_for_a_file_that_is_still_held() {
        use std::os::windows::fs::OpenOptionsExt;
        let d = dir("busy");
        fs::write(d.join("app.exe"), "x").unwrap();
        let held = fs::OpenOptions::new().read(true).share_mode(0).open(d.join("app.exe")).unwrap();
        let t = thread::spawn(move || {
            thread::sleep(Duration::from_millis(300));
            drop(held);
        });
        remove(&d, &["app.exe"]).unwrap();
        t.join().unwrap();
        assert!(!d.exists());
    }
}
