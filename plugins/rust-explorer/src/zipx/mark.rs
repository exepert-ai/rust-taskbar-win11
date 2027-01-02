//! The mark Windows gives a downloaded file (its `Zone.Identifier` stream): SmartScreen, Office and the "Open file" warning go by
//! it. What comes out of a downloaded archive gets it too, with the archive as its origin, as in Explorer. (From WinRust 226a1207.)
use std::{ffi::OsString, fs, io::Read, path::Path};

fn stream(file: &Path) -> OsString {
    let mut s = file.as_os_str().to_owned();
    s.push(":Zone.Identifier");
    s
}

/// What the files from `archive` get; None: it is from this PC, the local network or a trusted site. Its own mark can hold the
/// whole link it was downloaded from: like Explorer, pass on the zone only.
pub(crate) fn of(archive: &Path) -> Option<String> {
    let mut text = Vec::new();
    fs::File::open(stream(archive)).ok()?.take(1 << 16).read_to_end(&mut text).ok()?;
    let zone = String::from_utf8_lossy(&text).lines().find_map(|l| {
        let (key, value) = l.split_once('=')?;
        key.trim().eq_ignore_ascii_case("ZoneId").then(|| value.trim().parse::<u32>().ok())?
    })?;
    matches!(zone, 3 | 4).then(|| format!("[ZoneTransfer]\r\nZoneId={zone}\r\nReferrerUrl={}\r\n", archive.display()))
}

/// Not every disk can hold a mark (FAT, some network drives): the file is there without it then.
pub(crate) fn put(file: &Path, mark: &str) {
    let _ = fs::write(stream(file), mark);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::zipx::{Writer, extract, extract_some, prepare, set_mtime};
    use std::{path::PathBuf, time::{Duration, SystemTime}};

    struct Dir(PathBuf);
    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn dir(tag: &str) -> Dir {
        let d = std::env::temp_dir().join(format!("rx-mark-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        Dir(d)
    }

    fn mark(p: &Path) -> Option<String> {
        fs::read_to_string(stream(p)).ok()
    }

    #[test]
    fn files_from_a_downloaded_archive_are_marked_too() {
        let d = dir("zip");
        let (src, zip) = (d.0.join("src"), d.0.join("загрузка.zip"));
        fs::write(&src, "data").unwrap();
        let time = SystemTime::UNIX_EPOCH + Duration::from_secs(1_600_000_000);
        set_mtime(&src, time);
        let mut w = Writer::new(fs::File::create(&zip).unwrap());
        for n in ["setup.exe", "docs/readme.txt"] {
            w.add_prepared(prepare(n.into(), &src).unwrap()).unwrap();
        }
        w.finish().unwrap();

        extract(&zip, &d.0.join("local"), |_| {}, |_| true).unwrap();
        assert_eq!(mark(&d.0.join("local/setup.exe")), None);

        fs::write(stream(&zip), "[ZoneTransfer]\r\nZoneId=3\r\nHostUrl=https://example.com/?key=1\r\n").unwrap();
        let want = format!("[ZoneTransfer]\r\nZoneId=3\r\nReferrerUrl={}\r\n", zip.display());
        extract(&zip, &d.0.join("all"), |_| {}, |_| true).unwrap();
        for f in ["all/setup.exe", "all/docs/readme.txt"] {
            let f = d.0.join(f);
            assert_eq!(mark(&f).as_deref(), Some(&*want));
            assert_eq!((fs::read(&f).unwrap(), fs::metadata(&f).unwrap().modified().unwrap()), (b"data".to_vec(), time));
        }
        assert_eq!(mark(&d.0.join("all/docs")), None);
        // opened or copied out of the archive's own view
        extract_some(&zip, &["docs/readme.txt".into()], &d.0.join("one")).unwrap();
        assert_eq!(mark(&d.0.join("one/readme.txt")), Some(want));
    }

    #[test]
    fn only_the_internet_and_blocked_sites_leave_a_mark() {
        let d = dir("zones");
        let zip = d.0.join("a.zip");
        fs::write(&zip, "").unwrap();
        for (text, zone) in [("[ZoneTransfer]\nzoneid = 3", Some("ZoneId=3")), ("[ZoneTransfer]\r\nZoneId=4\r\n", Some("ZoneId=4")), ("[ZoneTransfer]\r\nZoneId=2\r\n", None),
            ("[ZoneTransfer]\r\nHostUrl=https://x/?ZoneId=3\r\n", None), ("", None)] {
            fs::write(stream(&zip), text).unwrap();
            assert_eq!(of(&zip).as_deref().and_then(|m| m.lines().nth(1)), zone, "{text:?}");
        }
    }
}
