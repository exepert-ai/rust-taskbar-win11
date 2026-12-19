//! Text inside files, through Windows Search: its index already reads PDFs, Office files and text in the user's folders,
//! so Start asks it for `content:` words instead of keeping an index of its own. The query runs through the index's
//! OLE DB provider as the signed-in user (results are only the user's own files). Blocking: call it off the UI thread.
//!
//! Adapted from rustyfiles' `crates/rf-win/src/wsearch.rs` (MIT, (c) the rustyfiles authors): the OLE DB session, the
//! row bindings and reading `System.ItemUrl` (the real path; `System.ItemPathDisplay` is the shown one, which is not a
//! path on a Windows in another language). The SQL is our own: `CONTAINS(System.Search.Contents, …)` is the same in
//! every language, and the words come from Start's own query language.

use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx};
use windows::Win32::System::Search::{
    DBACCESSOR_ROWDATA, DBBINDING, DBMEMOWNER_CLIENTOWNED, DBPARAMIO_NOTPARAM, DBPART_LENGTH, DBPART_STATUS, DBPART_VALUE, DBSTATUS_S_OK, DBTYPE_FILETIME, DBTYPE_UI8, DBTYPE_WSTR, HACCESSOR, IAccessor, ICommandText,
    IDBCreateCommand, IDBCreateSession, IDBInitialize, IRowset,
};
use windows::core::{GUID, Interface, PCWSTR};

const CLSID_COLLATOR_DSO: GUID = GUID::from_u128(0x9e175b8b_f52a_11d8_b9a5_505054503030);
const DBGUID_DEFAULT: GUID = GUID::from_u128(0xc8b521fb_5cf3_11ce_ade5_00aa0044773d);

/// A file whose text has the words.
#[derive(Clone, Debug, PartialEq)]
pub struct ContentHit {
    pub path: String,
    pub size: u64,
    /// Unix seconds (0: not known).
    pub modified: u64,
}

/// A word made safe inside `'…"word*"…'`: no quotes of either kind.
fn clean(w: &str) -> String {
    w.chars().filter(|c| !matches!(c, '"' | '\'' | '\0')).collect::<String>().trim().to_string()
}

/// The SQL for files whose text has every one of `words` (as word starts), whose name has every one of `name_words`,
/// under one of `within` (absolute folders, any case); the best `max` by Windows' own rank. None: no word to find.
pub fn sql(words: &[String], name_words: &[String], within: &[String], max: usize) -> Option<String> {
    let words: Vec<String> = words.iter().map(|w| clean(w)).filter(|w| !w.is_empty()).collect();
    if words.is_empty() {
        return None;
    }
    let contains = words.iter().map(|w| format!("\"{w}*\"")).collect::<Vec<_>>().join(" AND ");
    let mut s = format!("SELECT TOP {} System.ItemUrl, System.Size, System.DateModified FROM SystemIndex WHERE CONTAINS(System.Search.Contents, '{contains}')", max.clamp(1, 500));
    for n in name_words.iter().map(|w| clean(w)).filter(|w| !w.is_empty()) {
        s += &format!(" AND System.FileName LIKE '%{}%'", n.replace('%', "").replace('_', "[_]"));
    }
    let scopes: Vec<String> = within.iter().map(|w| format!("SCOPE='file:{}'", clean(w).trim_end_matches('\\').replace('\\', "/"))).collect();
    if !scopes.is_empty() {
        s += &format!(" AND ({})", scopes.join(" OR "));
    }
    s += " AND System.ItemType <> 'Directory' ORDER BY System.Search.Rank DESC";
    Some(s)
}

/// The file's real path from the index's `System.ItemUrl` (`file:C:/Users/me/a.txt`, `file://server/share/a.txt`).
pub fn path_of_item_url(url: &str) -> Option<String> {
    let rest = url.strip_prefix("file:")?;
    let path = if let Some(local) = rest.strip_prefix("///") {
        local.replace('/', "\\")
    } else if let Some(unc) = rest.strip_prefix("//") {
        format!(r"\\{}", unc.replace('/', "\\"))
    } else {
        rest.replace('/', "\\")
    };
    (!path.is_empty()).then_some(path)
}

// One row: the path (value, length, status), the size, the modified time.
const PATH_CHARS: usize = 1024;
const OFF_PATH: usize = 0;
const OFF_PATH_LEN: usize = PATH_CHARS * 2;
const OFF_PATH_ST: usize = OFF_PATH_LEN + 8;
const OFF_SIZE: usize = OFF_PATH_ST + 8;
const OFF_SIZE_ST: usize = OFF_SIZE + 8;
const OFF_MOD: usize = OFF_SIZE_ST + 8;
const OFF_MOD_ST: usize = OFF_MOD + 8;
const ROW: usize = OFF_MOD_ST + 8;

fn binding(ordinal: usize, ty: u16, value: usize, len: Option<usize>, status: usize, max: usize) -> DBBINDING {
    DBBINDING {
        iOrdinal: ordinal,
        obValue: value,
        obLength: len.unwrap_or(0),
        obStatus: status,
        dwPart: (DBPART_VALUE.0 | DBPART_STATUS.0 | if len.is_some() { DBPART_LENGTH.0 } else { 0 }) as u32,
        dwMemOwner: DBMEMOWNER_CLIENTOWNED.0 as u32,
        eParamIO: DBPARAMIO_NOTPARAM.0 as u32,
        cbMaxLen: max,
        wType: ty,
        ..Default::default()
    }
}

fn rd<T: Copy>(buf: &[u8], off: usize) -> T {
    // SAFETY: every offset read is inside the ROW-sized buffer the bindings above describe
    unsafe { std::ptr::read_unaligned(buf.as_ptr().add(off) as *const T) }
}

fn parse_row(buf: &[u8]) -> Option<ContentHit> {
    let ok = |st: usize| rd::<u32>(buf, st) == DBSTATUS_S_OK.0 as u32;
    if !ok(OFF_PATH_ST) {
        return None;
    }
    let bytes = rd::<usize>(buf, OFF_PATH_LEN).min(PATH_CHARS * 2 - 2);
    let units: Vec<u16> = (0..bytes / 2).map(|i| rd::<u16>(buf, OFF_PATH + i * 2)).collect();
    let path = path_of_item_url(&String::from_utf16_lossy(&units))?;
    let size = if ok(OFF_SIZE_ST) { rd::<u64>(buf, OFF_SIZE) } else { 0 };
    let modified = if ok(OFF_MOD_ST) { winrust_common::mft::unix_of_filetime(rd::<u64>(buf, OFF_MOD)) } else { 0 };
    Some(ContentHit { path, size, modified })
}

/// Files whose text has `words` (see `sql`), best first. Err: Windows Search is off or failed (the reason, for a dim line).
pub fn content_search(words: &[String], name_words: &[String], within: &[String], max: usize, cancelled: &dyn Fn() -> bool) -> Result<Vec<ContentHit>, String> {
    let Some(sql) = sql(words, name_words, within, max) else { return Ok(Vec::new()) };
    let mut out = Vec::new();
    let mut run = || -> windows::core::Result<()> {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED); // a worker thread: its own apartment (S_FALSE when it has one)
            let init: IDBInitialize = CoCreateInstance(&CLSID_COLLATOR_DSO, None, CLSCTX_INPROC_SERVER)?;
            init.Initialize()?;
            let session: IDBCreateCommand = init.cast::<IDBCreateSession>()?.CreateSession(None, &IDBCreateCommand::IID)?.cast()?;
            let cmd: ICommandText = session.CreateCommand(None, &ICommandText::IID)?.cast()?;
            let wsql: Vec<u16> = sql.encode_utf16().chain([0]).collect();
            cmd.SetCommandText(&DBGUID_DEFAULT, PCWSTR(wsql.as_ptr()))?;
            let mut unk: Option<windows::core::IUnknown> = None;
            cmd.Execute(None, &IRowset::IID, None, None, Some(&mut unk))?;
            let Some(unk) = unk else { return Ok(()) };
            let rowset: IRowset = unk.cast()?;
            let accessor: IAccessor = rowset.cast()?;
            let bindings = [
                binding(1, DBTYPE_WSTR.0 as u16, OFF_PATH, Some(OFF_PATH_LEN), OFF_PATH_ST, PATH_CHARS * 2),
                binding(2, DBTYPE_UI8.0 as u16, OFF_SIZE, None, OFF_SIZE_ST, 8),
                binding(3, DBTYPE_FILETIME.0 as u16, OFF_MOD, None, OFF_MOD_ST, 8),
            ];
            let mut hacc = HACCESSOR::default();
            accessor.CreateAccessor(DBACCESSOR_ROWDATA.0 as u32, bindings.len(), bindings.as_ptr(), ROW, &mut hacc, None)?;
            let mut buf = vec![0u8; ROW];
            const CHUNK: usize = 64;
            let mut hrows = [0usize; CHUNK];
            loop {
                if cancelled() {
                    break;
                }
                // the provider fills the array *prghRows points to
                let mut arg: [*mut usize; CHUNK] = [std::ptr::null_mut(); CHUNK];
                arg[0] = hrows.as_mut_ptr();
                let mut got = 0usize;
                let r = rowset.GetNextRows(0, 0, &mut got, &mut arg);
                if got == 0 {
                    break;
                }
                for &h in hrows.iter().take(got) {
                    buf.fill(0);
                    if rowset.GetData(h, hacc, buf.as_mut_ptr() as *mut _).is_ok() {
                        out.extend(parse_row(&buf));
                    }
                }
                let _ = rowset.ReleaseRows(got, hrows.as_ptr(), std::ptr::null(), std::ptr::null_mut(), std::ptr::null_mut());
                if r.is_err() || out.len() >= max {
                    break;
                }
            }
            let _ = accessor.ReleaseAccessor(hacc, None);
        }
        Ok(())
    };
    run().map_err(|e| format!("Windows Search: {}", e.message()))?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn the_sql_asks_for_every_word_in_the_text() {
        let s = sql(&w(&["akmal", "ic"]), &[], &[], 30).unwrap();
        assert!(s.starts_with("SELECT TOP 30 System.ItemUrl"));
        assert!(s.contains(r#"CONTAINS(System.Search.Contents, '"akmal*" AND "ic*"')"#), "{s}");
        assert!(s.ends_with("ORDER BY System.Search.Rank DESC"));
        assert!(sql(&[], &w(&["x"]), &[], 30).is_none(), "nothing to find in the text");
    }

    #[test]
    fn quotes_cannot_break_out_and_scopes_are_urls() {
        let s = sql(&w(&["it's", "\"x\""]), &w(&["inv_oice"]), &w(&[r"C:\Users\Admin\Downloads\"]), 9).unwrap();
        assert!(s.contains(r#"'"its*" AND "x*"'"#), "{s}");
        assert!(s.contains("System.FileName LIKE '%inv[_]oice%'"), "{s}");
        assert!(s.contains("SCOPE='file:C:/Users/Admin/Downloads'"), "{s}");
    }

    #[test]
    fn item_urls_become_real_paths() {
        assert_eq!(path_of_item_url("file:C:/Users/x/Masaüstü/a b.txt").as_deref(), Some(r"C:\Users\x\Masaüstü\a b.txt"));
        assert_eq!(path_of_item_url("file:///C:/x.txt").as_deref(), Some(r"C:\x.txt"));
        assert_eq!(path_of_item_url("file://nas/share/x.txt").as_deref(), Some(r"\\nas\share\x.txt"));
        assert_eq!(path_of_item_url("mapi://something"), None);
    }

    // cargo test -p topbar wsearch_live -- --ignored --nocapture (asks this PC's Windows Search)
    #[test]
    #[ignore]
    fn wsearch_live() {
        let t = std::time::Instant::now();
        let hits = content_search(&w(&["akmal"]), &[], &[], 10, &|| false);
        eprintln!("{:?} in {:?}", hits, t.elapsed());
        assert!(hits.is_ok());
    }
}
