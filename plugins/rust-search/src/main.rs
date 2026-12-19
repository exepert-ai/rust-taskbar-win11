// rs [-d X] <term>...   search file names on an NTFS volume (reads the MFT; needs an admin shell).
// rs [-d X] --serve     keep the index in memory, follow the USN journal, answer queries over a named pipe.
// With a server running, `rs <term>` answers in milliseconds; without one it scans the volume itself.
// rs --install / --uninstall   (admin) run the server at every boot as a SYSTEM scheduled task.
// rs [-d X] --bench [query]   scan once, then time queries (and say how much the index holds).
// What can be typed: common/src/query.rs (words, "phrases", ext:, kind:, size:, dm:, in:, folder\name...).
use std::{
    collections::{HashMap, HashSet},
    env,
    fs::{self, File},
    io::{BufWriter, Read, Write},
    mem::{ManuallyDrop, size_of},
    os::windows::io::FromRawHandle,
    path::PathBuf,
    ptr,
    sync::{Arc, Mutex, RwLock},
    thread,
    time::{Duration, Instant},
};
mod common;
mod index;
use common::*;
use index::{Answer, F_DIR, F_HIDDEN, F_REPARSE, Index, REC_MASK, search_or_loosen};
use winrust_common::{
    mft,
    query::{self, Now, Query},
    search::{Exclude, REQUEST_MAX, ask_excluding, excludes, parse_excludes},
};
use windows_sys::Win32::{
    Foundation::*,
    Security::{Authorization::ConvertStringSecurityDescriptorToSecurityDescriptorW, SECURITY_ATTRIBUTES},
    Storage::FileSystem::*,
    System::{IO::DeviceIoControl, Ioctl::*, Pipes::*},
};

/// Rows a plain (v1) request gets back.
const SHOW: usize = 100;

fn open_volume(drive: char) -> Result<HANDLE, String> {
    let path: Vec<u16> = format!("\\\\.\\{drive}:").encode_utf16().chain([0]).collect();
    let h = unsafe {
        CreateFileW(path.as_ptr(), GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE, ptr::null(), OPEN_EXISTING, 0, ptr::null_mut())
    };
    if h == INVALID_HANDLE_VALUE {
        return Err(format!(
            "cannot open {drive}: (error {}). Run from an elevated (admin) shell; volume must be NTFS.",
            unsafe { GetLastError() }
        ));
    }
    Ok(h)
}

/// One USN_RECORD_V2: the file, its folder, why it was written, its attributes, when (unix seconds) and its name.
struct UsnRec {
    frn: u64,
    parent: u64,
    reason: u32,
    attrs: u32,
    time: u64,
    name: String,
}

/// The flags a slot keeps, from file attributes.
fn flags_of(attrs: u32, dir: bool) -> u32 {
    let mut f = 0;
    if dir || attrs & FILE_ATTRIBUTE_DIRECTORY != 0 {
        f |= F_DIR;
    }
    if attrs & (FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM) != 0 {
        f |= F_HIDDEN;
    }
    if attrs & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        f |= F_REPARSE;
    }
    f
}

/// Calls f for each USN_RECORD_V2 in an ioctl reply (its first 8 bytes are the next cursor).
fn records(b: &[u8], mut f: impl FnMut(UsnRec)) {
    let mut off = 8;
    while off + 60 <= b.len() {
        let r = &b[off..];
        let len = u32::from_le_bytes(r[0..4].try_into().unwrap()) as usize;
        if len == 0 || len > r.len() || u16::from_le_bytes(r[4..6].try_into().unwrap()) != 2 {
            break; // only V2 (NTFS)
        }
        let u64_at = |o: usize| u64::from_le_bytes(r[o..o + 8].try_into().unwrap());
        let nlen = u16::from_le_bytes(r[56..58].try_into().unwrap()) as usize;
        let noff = u16::from_le_bytes(r[58..60].try_into().unwrap()) as usize;
        let Some(raw) = r.get(noff..noff + nlen) else { break };
        let name: Vec<u16> = raw.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        f(UsnRec {
            frn: u64_at(8),
            parent: u64_at(16),
            reason: u32::from_le_bytes(r[40..44].try_into().unwrap()),
            attrs: u32::from_le_bytes(r[52..56].try_into().unwrap()),
            time: mft::unix_of_filetime(u64_at(32)),
            name: String::from_utf16_lossy(&name),
        });
        off += len;
    }
}

/// The old way: the names the journal lists for every file (no size or date), when the MFT cannot be read itself.
fn scan_enum(h: HANDLE) -> Result<Index, String> {
    let mut idx = Index::new();
    let mut med = MFT_ENUM_DATA_V0 { StartFileReferenceNumber: 0, LowUsn: 0, HighUsn: i64::MAX };
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let mut n = 0u32;
        let ok = unsafe {
            DeviceIoControl(h, FSCTL_ENUM_USN_DATA, &med as *const _ as _, size_of::<MFT_ENUM_DATA_V0>() as u32, buf.as_mut_ptr() as _, buf.len() as u32, &mut n, ptr::null_mut())
        };
        if ok == 0 {
            let e = unsafe { GetLastError() };
            return if e == ERROR_HANDLE_EOF {
                idx.shrink();
                Ok(idx)
            } else {
                Err(format!("FSCTL_ENUM_USN_DATA failed (error {e})"))
            };
        }
        let b = &buf[..n as usize];
        med.StartFileReferenceNumber = u64::from_le_bytes(b[..8].try_into().unwrap());
        records(b, |r| idx.put(r.frn, r.parent, &r.name, flags_of(r.attrs, false)));
    }
}

/// Every record of the MFT read straight from the disk: names, folders, sizes, dates and attributes. Records are
/// parsed on all cores, a chunk at a time, and added in order (an extension record adds what its base lacks).
/// What the last MFT scan saw (for --bench): records read, in use, extension records, named slots, refused names.
static SCAN_STATS: Mutex<[u64; 5]> = Mutex::new([0; 5]);

fn scan_mft(h: HANDLE) -> Result<Index, String> {
    let mut idx = Index::new();
    let mut st = [0u64; 5];
    let threads = thread::available_parallelism().map_or(1, |n| n.get()).min(8);
    mft::read_chunks(h, 16 << 20, |first, buf, rs| {
        let per = (buf.len() / rs).div_ceil(threads).max(1) * rs;
        let parts: Vec<Vec<(u32, mft::Meta)>> = thread::scope(|s| {
            let jobs: Vec<_> = buf
                .chunks_mut(per)
                .enumerate()
                .map(|(ci, part)| {
                    s.spawn(move || {
                        let base = first + (ci * per / rs) as u32;
                        part.chunks_exact_mut(rs).enumerate().filter_map(|(i, r)| Some((base + i as u32, mft::parse_meta(r, false)?))).collect::<Vec<_>>()
                    })
                })
                .collect();
            jobs.into_iter().map(|j| j.join().unwrap_or_default()).collect()
        });
        st[0] += (buf.len() / rs) as u64;
        for (rec, m) in parts.into_iter().flatten() {
            st[1] += 1;
            st[2] += (m.base != 0) as u64;
            let target = if m.base == 0 { rec } else { m.base };
            if m.base == 0 {
                // the base record knows the date, the attributes and whether it is a folder
                idx.meta(target, None, m.modified, Some(flags_of(m.attrs, m.dir)));
            }
            if let Some(name) = &m.name {
                if idx.get(target).is_none() {
                    let f = idx.flags(target); // what the base record already set, whichever came first
                    idx.put(target as u64, m.parent as u64, name, f);
                    if idx.get(target).is_none() {
                        st[4] += 1;
                    }
                }
            }
            if m.size.is_some() {
                idx.meta(target, m.size, None, None);
            }
        }
    })?;
    st[3] = idx.len() as u64;
    *SCAN_STATS.lock().unwrap() = st;
    idx.shrink();
    Ok(idx)
}

/// The volume's index: from the MFT itself, or the old way when that fails (then without sizes and dates).
fn scan(h: HANDLE) -> Result<Index, String> {
    match scan_mft(h) {
        Ok(idx) if idx.len() > 0 => Ok(idx),
        Ok(_) => scan_enum(h),
        Err(e) => {
            eprintln!("reading the MFT failed ({e}); listing names without sizes and dates");
            scan_enum(h)
        }
    }
}

fn journal(h: HANDLE) -> Result<USN_JOURNAL_DATA_V0, String> {
    let mut j: USN_JOURNAL_DATA_V0 = unsafe { std::mem::zeroed() };
    let mut n = 0u32;
    let query = |j: &mut USN_JOURNAL_DATA_V0, n: &mut u32| unsafe {
        DeviceIoControl(h, FSCTL_QUERY_USN_JOURNAL, ptr::null(), 0, j as *mut _ as _, size_of::<USN_JOURNAL_DATA_V0>() as u32, n, ptr::null_mut()) != 0
    };
    if query(&mut j, &mut n) {
        return Ok(j);
    }
    let err = unsafe { GetLastError() };
    if err != ERROR_JOURNAL_NOT_ACTIVE {
        return Err(format!("USN journal not available (error {err})"));
    }
    // A drive nobody asked for one yet (a games or data disk) has none and the search used to give up on it. Made with
    // Windows' own default size (32 MB, grown 8 MB at a time), as its indexer would; nothing else on the drive changes.
    let create = CREATE_USN_JOURNAL_DATA { MaximumSize: 32 << 20, AllocationDelta: 8 << 20 };
    let made = unsafe { DeviceIoControl(h, FSCTL_CREATE_USN_JOURNAL, &create as *const _ as _, size_of::<CREATE_USN_JOURNAL_DATA>() as u32, ptr::null_mut(), 0, &mut n, ptr::null_mut()) != 0 };
    if !made || !query(&mut j, &mut n) {
        return Err(format!("USN journal not available and could not be made (error {})", unsafe { GetLastError() }));
    }
    Ok(j)
}

/// The live index plus the journal position it is consistent with. Index and position change together under one
/// write lock, so a snapshot taken under the read lock can always be resumed from `usn`; searches share the read lock.
struct Shared {
    idx: Index,
    jid: u64,
    usn: i64,
    dirty: bool, // changed since the last snapshot
}

/// Why the journal is read: names come and go, and a file's data or attributes change (its size and date then).
const NAME_REASONS: u32 = USN_REASON_FILE_CREATE | USN_REASON_FILE_DELETE | USN_REASON_RENAME_NEW_NAME;
const DATA_REASONS: u32 = USN_REASON_DATA_OVERWRITE | USN_REASON_DATA_EXTEND | USN_REASON_DATA_TRUNCATION | USN_REASON_BASIC_INFO_CHANGE;

/// Applies journal changes to the shared index. Returns only when the journal can no longer be followed.
fn tail(drive: char, sh: &RwLock<Shared>) {
    let h = match open_volume(drive) {
        Ok(h) => h,
        Err(e) => return eprintln!("{e}"),
    };
    let rs = mft::record_size(h).unwrap_or(1024);
    let mut buf = vec![0u8; 1 << 16];
    let (jid, mut usn) = {
        let g = sh.read().unwrap();
        (g.jid, g.usn)
    };
    // files whose data changed: their size is read again from their record, at most once a second
    let (mut pending, mut last) = (HashSet::new(), Instant::now());
    loop {
        let rd = READ_USN_JOURNAL_DATA_V0 { StartUsn: usn, ReasonMask: NAME_REASONS | DATA_REASONS, ReturnOnlyOnClose: 0, Timeout: 1, BytesToWaitFor: 1, UsnJournalID: jid };
        let mut n = 0u32;
        let ok = unsafe {
            DeviceIoControl(h, FSCTL_READ_USN_JOURNAL, &rd as *const _ as _, size_of::<READ_USN_JOURNAL_DATA_V0>() as u32, buf.as_mut_ptr() as _, buf.len() as u32, &mut n, ptr::null_mut())
        };
        if ok == 0 {
            eprintln!("journal read failed (error {}); rebuilding the index", unsafe { GetLastError() });
            unsafe { CloseHandle(h) };
            return;
        }
        let b = &buf[..n as usize];
        usn = i64::from_le_bytes(b[..8].try_into().unwrap());
        {
            let mut g = sh.write().unwrap();
            if b.len() > 8 {
                records(b, |r| {
                    let rec = (r.frn & REC_MASK) as u32;
                    if r.reason & USN_REASON_FILE_DELETE != 0 {
                        g.idx.remove(r.frn);
                        pending.remove(&rec);
                        return;
                    }
                    if r.reason & (USN_REASON_FILE_CREATE | USN_REASON_RENAME_NEW_NAME) != 0 {
                        g.idx.put(r.frn, r.parent, &r.name, flags_of(r.attrs, false));
                    }
                    if r.reason & (USN_REASON_FILE_CREATE | DATA_REASONS) != 0 && g.idx.get(rec).is_some() {
                        g.idx.meta(rec, None, Some(r.time), Some(flags_of(r.attrs, false)));
                        if r.reason & DATA_REASONS != 0 && r.attrs & FILE_ATTRIBUTE_DIRECTORY == 0 {
                            pending.insert(rec);
                        }
                    }
                });
                g.dirty = true;
            }
            g.usn = usn;
        }
        if !pending.is_empty() && last.elapsed() >= Duration::from_secs(1) {
            // read outside the lock: searches go on meanwhile
            let got: Vec<(u32, mft::Meta)> = pending.drain().filter_map(|rec| Some((rec, mft::record(h, rec, rs)?))).collect();
            let mut g = sh.write().unwrap();
            for (rec, m) in got {
                if m.base == 0 && g.idx.get(rec).is_some() {
                    g.idx.meta(rec, m.size, m.modified, None);
                }
            }
            last = Instant::now();
        }
    }
}

fn next_backoff(cur_secs: u64, ran: Duration) -> u64 {
    if ran >= Duration::from_secs(60) { 15 } else { (cur_secs * 2).min(120) }
}

/// Keeps the index current for as long as the process lives: follow the journal, and when that is no
/// longer possible (journal wrapped past us, recreated, volume remounted) index from scratch and go on.
fn maintain(drive: char, sh: Arc<RwLock<Shared>>) {
    let mut backoff = 15u64;
    loop {
        let t0 = Instant::now();
        tail(drive, &sh);
        backoff = next_backoff(backoff, t0.elapsed());
        thread::sleep(Duration::from_secs(backoff)); // never spin or hammer a resetting disk
        loop {
            match open_volume(drive).and_then(|h| {
                // cursor first, then scan: nothing is missed
                let r = journal(h).and_then(|j| scan(h).map(|idx| (idx, j)));
                unsafe { CloseHandle(h) };
                r
            }) {
                Ok((idx, j)) => {
                    *sh.write().unwrap() = Shared { idx, jid: j.UsnJournalID, usn: j.NextUsn, dirty: true };
                    eprintln!("index rebuilt");
                    break;
                }
                Err(e) => {
                    backoff = (backoff * 2).min(120);
                    eprintln!("rebuild failed: {e}; retrying in {backoff}s");
                    thread::sleep(Duration::from_secs(backoff));
                }
            }
        }
    }
}

/// Per-drive snapshot path. Under the account's own LOCALAPPDATA: for the SYSTEM service that is its private
/// profile, so other users cannot read a listing of every file name on the disk.
fn index_path(drive: char) -> Option<PathBuf> {
    Some(PathBuf::from(env::var_os("LOCALAPPDATA")?).join("rs-search").join(format!("index2-{drive}.bin")))
}

/// The snapshot of the index before sizes and dates (`index-X.bin`): removed once the new one is saved.
fn old_index_path(drive: char) -> Option<PathBuf> {
    Some(PathBuf::from(env::var_os("LOCALAPPDATA")?).join("rs-search").join(format!("index-{drive}.bin")))
}

/// The saved index and the journal position to resume from, if it still fits this volume's journal.
fn load_saved(drive: char, j: &USN_JOURNAL_DATA_V0) -> Option<(Index, i64)> {
    let (idx, jid, usn) = Index::read_from(&fs::read(index_path(drive)?).ok()?)?;
    (jid == j.UsnJournalID && usn >= j.FirstUsn && usn <= j.NextUsn).then_some((idx, usn))
}

/// Writes the snapshot (temp file + rename, so a crash never leaves a torn file) if anything changed.
fn save(drive: char, sh: &RwLock<Shared>) {
    let Some(path) = index_path(drive) else { return };
    let r = {
        let g = sh.read().unwrap();
        if !g.dirty {
            return;
        }
        let tmp = path.with_extension("tmp");
        fs::create_dir_all(path.parent().unwrap()).and_then(|_| {
            let mut w = BufWriter::with_capacity(1 << 20, File::create(&tmp)?);
            g.idx.write_to(&mut w, g.jid, g.usn)?;
            w.flush()?;
            drop(w);
            fs::rename(&tmp, &path)
        })
    };
    match r {
        Ok(()) => {
            sh.write().unwrap().dirty = false;
            if let Some(old) = old_index_path(drive) {
                let _ = fs::remove_file(old);
            }
        }
        Err(e) => eprintln!("cannot save index to {}: {e}", path.display()),
    }
}

const SAVE_EVERY: Duration = Duration::from_secs(600);

/// "Now" for `dm:` in a plain request: this PC's clock and its time zone's offset now.
fn now() -> Now {
    use windows_sys::Win32::System::Time::{GetTimeZoneInformation, TIME_ZONE_INFORMATION};
    let unix = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let mut tz: TIME_ZONE_INFORMATION = unsafe { std::mem::zeroed() };
    let id = unsafe { GetTimeZoneInformation(&mut tz) };
    let bias = tz.Bias + if id == 2 { tz.DaylightBias } else { tz.StandardBias }; // minutes, UTC = local + bias
    Now { unix, offset: -(bias as i64) * 60 }
}

/// A plain request (the typed text alone, from older clients and `rs <words>`): up to SHOW paths and "... N more".
fn render_v1(idx: &Index, drive: char, text: &str, rules: &[Exclude]) -> String {
    let mut q = query::parse(text, now());
    let Some(Answer { hits, total }) = search_or_loosen(idx, drive, &mut q, rules, SHOW, &|| false) else { return String::new() };
    let mut out: String = hits.iter().map(|h| format!("{}\n", h.path)).collect();
    if total > SHOW {
        out += &format!("... {} more\n", total - SHOW);
    }
    out
}

/// A v2 reply: `#v2 \t total \t ms`, then one `Hit` line per result.
fn render_v2(a: &Answer, ms: u128) -> String {
    let mut out = format!("#v2\t{}\t{ms}\n", a.total);
    for h in &a.hits {
        out += &h.line();
        out.push('\n');
    }
    out
}

/// Pipe security: only SYSTEM, Administrators and `allow` (a user SID) get access. None = Windows' default for a pipe
/// (full control for SYSTEM, Administrators and the owner; others may read but cannot send a query).
fn pipe_security(allow: Option<&str>) -> Result<Option<SECURITY_ATTRIBUTES>, String> {
    let Some(sid) = allow else { return Ok(None) };
    let sddl: Vec<u16> = format!("D:(A;;GA;;;SY)(A;;GA;;;BA)(A;;GRGW;;;{sid})").encode_utf16().chain([0]).collect();
    let mut sd = ptr::null_mut();
    let ok = unsafe { ConvertStringSecurityDescriptorToSecurityDescriptorW(sddl.as_ptr(), 1, &mut sd, ptr::null_mut()) };
    if ok == 0 {
        return Err(format!("bad --allow SID (error {})", unsafe { GetLastError() }));
    }
    // sd is intentionally never freed: it lives as long as the pipe, i.e. the process
    Ok(Some(SECURITY_ATTRIBUTES { nLength: size_of::<SECURITY_ATTRIBUTES>() as u32, lpSecurityDescriptor: sd, bInheritHandle: 0 }))
}

/// Pipe instances served at once: a search card and Start can ask together, and a newer request from one of them
/// is read while its older one still runs (and stops it).
const INSTANCES: u32 = 3;

/// The newest request number of each client (`id=client:seq`): an older search still running ends at its next check.
static LATEST: Mutex<Option<HashMap<String, u64>>> = Mutex::new(None);

/// The client and number of a request id; a request without one is never stopped.
fn client_seq(id: &str) -> Option<(String, u64)> {
    let (c, s) = id.rsplit_once(':')?;
    Some((c.to_string(), s.parse().ok()?))
}

fn newer_arrived(client: &str, seq: u64) -> bool {
    LATEST.lock().unwrap().as_ref().and_then(|m| m.get(client)).is_some_and(|&l| l > seq)
}

/// One request: the query (v2 wire form, or the typed text), then the client's exclusions, one per line.
fn answer(sh: &RwLock<Shared>, drive: char, req: &str) -> String {
    let (first, rest) = req.split_once('\n').unwrap_or((req, ""));
    let rules: Vec<Exclude> = parse_excludes(rest).into_iter().filter(|r| r.drive.is_none_or(|d| d == drive)).collect();
    let Some((mut q, id, max)) = Query::from_wire(first) else {
        return if first.trim().is_empty() { String::new() } else { render_v1(&sh.read().unwrap().idx, drive, first, &rules) };
    };
    let who = client_seq(&id);
    if let Some((c, s)) = &who {
        let mut g = LATEST.lock().unwrap();
        let e = g.get_or_insert_with(HashMap::new).entry(c.clone()).or_insert(0);
        *e = (*e).max(*s);
    }
    let stop = || who.as_ref().is_some_and(|(c, s)| newer_arrived(c, *s));
    let t = Instant::now();
    match search_or_loosen(&sh.read().unwrap().idx, drive, &mut q, &rules, max, &stop) {
        Some(a) => render_v2(&a, t.elapsed().as_millis()),
        None => "#v2\t0\t0\tstopped\n".to_string(), // a newer request took over
    }
}

fn serve(drive: char, allow: Option<String>) -> Result<(), String> {
    let sa = pipe_security(allow.as_deref())?;
    let h = open_volume(drive)?;
    let j = journal(h)?; // read the cursor BEFORE scanning so no change is missed
    let t = Instant::now();
    // A saved snapshot is only a head start: the journal replays everything that changed since it was written.
    let (idx, usn, how) = match load_saved(drive, &j) {
        Some((idx, usn)) => (idx, usn, "loaded"),
        None => (scan(h)?, j.NextUsn, "scanned"),
    };
    unsafe { CloseHandle(h) };
    eprintln!("{how} {} entries ({} distinct names, {} MB) in {:?}, serving {}", idx.len(), idx.pool.len(), idx.bytes_used() >> 20, t.elapsed(), pipe_name(drive));
    let sh = Arc::new(RwLock::new(Shared { idx, jid: j.UsnJournalID, usn, dirty: how == "scanned" }));

    let s = sh.clone();
    thread::spawn(move || maintain(drive, s));
    let s = sh.clone();
    thread::spawn(move || loop {
        save(drive, &s);
        thread::sleep(SAVE_EVERY);
    });

    let name: Vec<u16> = pipe_name(drive).encode_utf16().chain([0]).collect();
    let sa_ptr = sa.as_ref().map_or(ptr::null(), |s| s as *const SECURITY_ATTRIBUTES) as usize;
    let mut servers = Vec::new();
    for i in 0..INSTANCES {
        // the index names every file on the drive, other users' too: it is answered on this PC only, never over the network
        let first = if i == 0 { FILE_FLAG_FIRST_PIPE_INSTANCE } else { 0 };
        let pipe = unsafe {
            CreateNamedPipeW(name.as_ptr(), PIPE_ACCESS_DUPLEX | first, PIPE_TYPE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS, INSTANCES, 1 << 16, 1 << 16, 0, sa_ptr as *const SECURITY_ATTRIBUTES)
        };
        if pipe == INVALID_HANDLE_VALUE {
            return Err(format!("cannot create pipe (error {}); is a server already running?", unsafe { GetLastError() }));
        }
        let (s, pipe) = (sh.clone(), pipe as usize);
        servers.push(thread::spawn(move || {
            let pipe = pipe as HANDLE;
            loop {
                let ok = unsafe { ConnectNamedPipe(pipe, ptr::null_mut()) };
                if ok != 0 || unsafe { GetLastError() } == ERROR_PIPE_CONNECTED {
                    // ManuallyDrop: the pipe handle is reused for the next client, so File must not close it
                    let mut f = ManuallyDrop::new(unsafe { File::from_raw_handle(pipe as _) });
                    let mut buf = [0u8; REQUEST_MAX];
                    if let Ok(n) = f.read(&mut buf) {
                        let out = answer(&s, drive, &String::from_utf8_lossy(&buf[..n]));
                        if !out.is_empty() {
                            let _ = f.write_all(out.as_bytes());
                            let _ = f.sync_all(); // FlushFileBuffers: wait until the client has read the reply
                        }
                    }
                }
                unsafe { DisconnectNamedPipe(pipe) };
            }
        }));
    }
    for t in servers {
        let _ = t.join();
    }
    Ok(())
}

/// rs --bench [query]: scan once and say what the index holds, then time some searches 5 times each (the search
/// alone: no pipe, no process).
fn bench(drive: char, args: &[String]) -> Result<(), String> {
    let h = open_volume(drive)?;
    let t = Instant::now();
    let idx = scan(h)?;
    unsafe { CloseHandle(h) };
    println!("{drive}: {} entries, {} distinct names, {} MB, scanned in {:.1} s", idx.len(), idx.pool.len(), idx.bytes_used() >> 20, t.elapsed().as_secs_f64());
    let st = *SCAN_STATS.lock().unwrap();
    println!("  MFT: {} records read, {} in use, {} extension records, {} named slots, {} names refused; {} slots ({} MB of them)", st[0], st[1], st[2], st[3], st[4], idx.ents.len(), (idx.ents.capacity() * 16) >> 20);
    let given = args.join(" ");
    let mut queries: Vec<String> = if given.trim().is_empty() { Vec::new() } else { vec![given] };
    queries.extend(["ic akmal", "akmal", "a", "ext:pdf akmal", "size:>1gb", "dm:today", "kind:video sort:big"].map(String::from));
    for text in queries {
        let mut times = Vec::new();
        let mut last = None;
        for _ in 0..5 {
            let mut q = query::parse(&text, now());
            let t = Instant::now();
            last = search_or_loosen(&idx, drive, &mut q, &[], 200, &|| false);
            times.push(t.elapsed().as_secs_f64() * 1000.0);
        }
        times.sort_by(f64::total_cmp);
        let a = last.unwrap();
        println!("{text:<22} {:>8} hits  median {:>7.1} ms  (best {:.1})  first: {}", a.total, times[2], times[0], a.hits.first().map_or("-", |h| h.path.as_str()));
    }
    Ok(())
}

const TASK: &str = "rs-search";

fn ps(script: &str) -> Result<String, String> {
    let o = std::process::Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", script])
        .output()
        .map_err(|e| format!("cannot run powershell: {e}"))?;
    if o.status.success() {
        Ok(String::from_utf8_lossy(&o.stdout).into_owned())
    } else {
        Err(String::from_utf8_lossy(&o.stderr).into_owned())
    }
}

fn install_dir() -> std::path::PathBuf {
    std::path::Path::new(&env::var("ProgramFiles").unwrap_or_else(|_| "C:\\Program Files".into())).join("rs-search")
}

/// Registers and starts one boot task per drive. A drive whose task was disabled (Task Scheduler, `Disable-ScheduledTask`)
/// stays disabled and is not started: reinstalling or updating must not bring back a drive the user turned off.
fn task_script(drives: &[char], exe: &str, sid: &str) -> String {
    let list = drives.iter().map(|d| format!("'{d}'")).collect::<Vec<_>>().join(",");
    format!(
        "$off = @(Get-ScheduledTask -TaskName '{TASK}-*' -ErrorAction SilentlyContinue | Where-Object State -eq 'Disabled' | ForEach-Object TaskName); \
         Unregister-ScheduledTask -TaskName {TASK} -Confirm:$false -ErrorAction SilentlyContinue; \
         $t = New-ScheduledTaskTrigger -AtStartup; \
         $s = New-ScheduledTaskSettingsSet -ExecutionTimeLimit ([TimeSpan]::Zero) -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -Priority 4 -RestartCount 3 -RestartInterval (New-TimeSpan -Minutes 1); \
         foreach ($d in {list}) {{ \
           $n = \"{TASK}-$d\"; \
           $a = New-ScheduledTaskAction -Execute '{exe}' -Argument \"-d $d --serve --allow {sid}\"; \
           Register-ScheduledTask -TaskName $n -Action $a -Trigger $t -Settings $s -User SYSTEM -RunLevel Highest -Force | Out-Null; \
           if ($off -contains $n) {{ Disable-ScheduledTask -TaskName $n | Out-Null; \"off $d\" }} else {{ Start-ScheduledTask -TaskName $n }} \
         }}"
    )
}

/// Runs `rs --serve` for every fixed NTFS drive at boot, as SYSTEM, from Program Files (admin-only writable:
/// a SYSTEM task must never run a binary from a user-writable folder). The installing user gets the pipes.
fn install() -> Result<(), String> {
    // the installer passes the signed-in user's SID when UAC was answered with another administrator
    let (sid, who) = match env::var(winrust_common::reg::SID_ENV).ok().filter(|s| winrust_common::reg::valid_sid(s)) {
        Some(sid) => (sid, String::new()),
        None => {
            let who = ps("whoami /user /fo csv /nh")?;
            (who.trim().rsplit('"').nth(1).unwrap_or("").to_string(), who) // "DOM\user","S-1-5-..."
        }
    };
    if !winrust_common::reg::valid_sid(&sid) {
        return Err(format!("cannot determine your SID from: {who}"));
    }
    let drives = fixed_ntfs_drives();
    if drives.is_empty() {
        return Err("no fixed NTFS drives found".into());
    }
    let _ = ps(&format!("Get-ScheduledTask -TaskName '{TASK}*' -ErrorAction SilentlyContinue | Stop-ScheduledTask; Start-Sleep 1"));
    let dir = install_dir();
    let dst = dir.join("rs.exe");
    let me = env::current_exe().map_err(|e| e.to_string())?;
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e} (run as admin)", dir.display()))?;
    if me.canonicalize().ok() != dst.canonicalize().ok() {
        std::fs::copy(&me, &dst).map_err(|e| format!("copy to {}: {e}", dst.display()))?;
    }
    let off: Vec<String> = ps(&task_script(&drives, &dst.display().to_string(), &sid))?.lines().filter_map(|l| l.trim().strip_prefix("off ")).map(|d| format!("{d}:")).collect();
    let names: Vec<String> = drives.iter().map(|d| format!("{d}:")).filter(|d| !off.contains(d)).collect();
    println!("installed to {} for {} and started; runs at every boot. Query with: rs <term>", dst.display(), names.join(" "));
    if !off.is_empty() {
        println!("kept disabled: {}", off.join(" "));
    }
    Ok(())
}

fn uninstall() -> Result<(), String> {
    ps(&format!("Get-ScheduledTask -TaskName '{TASK}*' -ErrorAction SilentlyContinue | ForEach-Object {{ Stop-ScheduledTask -InputObject $_; Unregister-ScheduledTask -InputObject $_ -Confirm:$false }}; Start-Sleep 1"))?;
    let _ = std::fs::remove_dir_all(install_dir());
    // the service's saved indexes live in SYSTEM's profile
    let _ = std::fs::remove_dir_all(PathBuf::from(env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into())).join(r"System32\config\systemprofile\AppData\Local\rs-search"));
    println!("uninstalled");
    Ok(())
}

/// The boot task has no console, so stderr would go nowhere: when run from Program Files, send it to serve-<drive>.log there
/// (admin-only writable, unlike ProgramData where a user could plant a link for SYSTEM to follow). Restarted at 1 MB.
fn serve_log(drive: char) {
    use std::os::windows::io::IntoRawHandle;
    use windows_sys::Win32::System::Console::{STD_ERROR_HANDLE, SetStdHandle};
    if !env::current_exe().is_ok_and(|e| e.starts_with(install_dir())) {
        return;
    }
    let p = install_dir().join(format!("serve-{drive}.log"));
    if std::fs::metadata(&p).is_ok_and(|m| m.len() > 1 << 20) {
        let _ = std::fs::remove_file(&p);
    }
    let Ok(f) = std::fs::OpenOptions::new().create(true).append(true).open(&p) else { return };
    unsafe { SetStdHandle(STD_ERROR_HANDLE, f.into_raw_handle() as _) };
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    eprintln!("[{t}] serve {drive}: start"); // unix seconds, like the launcher's install.log
}

fn main() {
    let mut args: Vec<String> = env::args().skip(1).collect();
    let (mut drive, mut explicit) = ('C', None);
    if args.first().map(|a| a == "-d").unwrap_or(false) && args.len() >= 2 {
        drive = args[1].chars().next().unwrap_or('C').to_ascii_uppercase();
        explicit = Some(drive);
        args.drain(..2);
    }
    let cmd = args.first().map(String::as_str);
    if cmd == Some("--serve") {
        serve_log(drive);
    }
    if matches!(cmd, Some("--serve" | "--install" | "--uninstall" | "--bench")) {
        let allow = args.iter().position(|a| a == "--allow").and_then(|i| args.get(i + 1)).cloned();
        let r = match cmd {
            Some("--serve") => serve(drive, allow),
            Some("--install") => install(),
            Some("--bench") => bench(drive, &args[1..]),
            _ => uninstall(),
        };
        if let Err(e) = r {
            eprintln!("{e}");
            std::process::exit(1);
        }
        return;
    }
    let q = args.join(" ");
    if q.trim().is_empty() {
        eprintln!("usage: rs [-d X] <term>...   |   rs [-d X] --serve");
        std::process::exit(2);
    }

    // Ask every drive's service; a missing pipe only means that drive has none (or the user excluded the whole drive).
    let rules = excludes();
    let mut answered = false;
    for d in explicit.map_or_else(drive_letters, |d| vec![d]) {
        match ask_excluding(d, &q, &rules) {
            Some(Ok(out)) => {
                answered = true;
                print!("{out}");
            }
            Some(Err(e)) => {
                eprintln!("cannot reach the {d}: service: {e}");
                std::process::exit(1);
            }
            None => {}
        }
    }
    if answered {
        return;
    }
    // No service anywhere: scan the volume(s) ourselves (needs an admin shell).
    for d in explicit.map_or_else(fixed_ntfs_drives, |d| vec![d]).into_iter().filter(|&d| !rules.iter().any(|r| r.hides_drive(d))) {
        let t = Instant::now();
        let idx = open_volume(d).and_then(scan).unwrap_or_else(|e| {
            eprintln!("{e}");
            std::process::exit(1);
        });
        eprintln!("no server running; indexed {} entries on {d}: in {:?}", idx.len(), t.elapsed());
        let rules: Vec<Exclude> = rules.iter().filter(|r| r.drive.is_none_or(|x| x == d)).cloned().collect();
        print!("{}", render_v1(&idx, d, &q, &rules));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rebuild_backoff_grows_and_resets_after_stable_run() {
        let b = next_backoff(15, Duration::from_secs(2));
        assert_eq!(b, 30);
        let b = next_backoff(b, Duration::from_secs(5));
        assert_eq!(b, 60);
        let b = next_backoff(b, Duration::from_secs(5));
        assert_eq!(b, 120);
        let b = next_backoff(b, Duration::from_secs(5));
        assert_eq!(b, 120);
        assert_eq!(next_backoff(b, Duration::from_secs(60)), 15);
    }

    #[test]
    fn reinstall_keeps_disabled_drive_tasks_off() {
        let s = task_script(&['C', 'W'], r"C:\Program Files\rs-search\rs.exe", "S-1-5-21-1-2-3-1001");
        let (off, reg) = (s.find("$off = ").unwrap(), s.find("Register-ScheduledTask").unwrap());
        assert!(off < reg, "the disabled tasks are read before they are replaced");
        assert!(s[..reg].contains("Where-Object State -eq 'Disabled'"));
        assert!(s.contains("foreach ($d in 'C','W')"));
        assert!(s[reg..].contains("if ($off -contains $n) { Disable-ScheduledTask -TaskName $n"), "{s}");
        assert!(s.contains(r#"-Execute 'C:\Program Files\rs-search\rs.exe' -Argument "-d $d --serve --allow S-1-5-21-1-2-3-1001""#), "{s}");
    }

    /// A USN_RECORD_V2 as the journal hands it over, after the 8-byte cursor.
    fn usn_record(frn: u64, parent: u64, reason: u32, attrs: u32, name: &str) -> Vec<u8> {
        let n: Vec<u8> = name.encode_utf16().flat_map(u16::to_le_bytes).collect();
        let len = (60 + n.len() + 7) & !7;
        let mut r = vec![0u8; len];
        r[0..4].copy_from_slice(&(len as u32).to_le_bytes());
        r[4..6].copy_from_slice(&2u16.to_le_bytes());
        r[8..16].copy_from_slice(&frn.to_le_bytes());
        r[16..24].copy_from_slice(&parent.to_le_bytes());
        r[32..40].copy_from_slice(&((1_733_000_000u64 + 11_644_473_600) * 10_000_000).to_le_bytes());
        r[40..44].copy_from_slice(&reason.to_le_bytes());
        r[52..56].copy_from_slice(&attrs.to_le_bytes());
        r[56..58].copy_from_slice(&(n.len() as u16).to_le_bytes());
        r[58..60].copy_from_slice(&60u16.to_le_bytes());
        r[60..60 + n.len()].copy_from_slice(&n);
        r
    }

    #[test]
    fn journal_records_carry_attributes_and_time() {
        let mut b = vec![0u8; 8];
        b.extend(usn_record(100, 20, USN_REASON_FILE_CREATE, FILE_ATTRIBUTE_DIRECTORY | FILE_ATTRIBUTE_HIDDEN, "Projects"));
        b.extend(usn_record(101, 100, USN_REASON_DATA_EXTEND, 0, "notes.txt"));
        let mut got = Vec::new();
        records(&b, |r| got.push((r.frn, r.parent, r.reason, flags_of(r.attrs, false), r.time, r.name)));
        assert_eq!(got.len(), 2);
        assert_eq!(got[0], (100, 20, USN_REASON_FILE_CREATE, F_DIR | F_HIDDEN, 1_733_000_000, "Projects".to_string()));
        assert_eq!(got[1].3, 0);
        // a cut record stops the walk instead of reading past the reply
        records(&b[..b.len() - 4], |_| {});
    }

    #[test]
    fn requests_old_and_new_are_answered() {
        let mut idx = Index::new();
        idx.put(20, 5, "Users", F_DIR);
        idx.put(100, 20, "IC AKMAL ALIF.pdf", 0);
        idx.meta(100, Some(414_000), Some(1_733_000_000), None);
        let sh = RwLock::new(Shared { idx, jid: 1, usn: 0, dirty: false });
        // the typed text alone: paths
        assert_eq!(answer(&sh, 'C', "ic akmal"), "C:\\Users\\IC AKMAL ALIF.pdf\n");
        // the v2 form: a header, then hits with size and date
        let q = query::parse("ic akmal ext:pdf", Now { unix: 1_797_724_800, offset: 0 });
        let out = answer(&sh, 'C', &q.to_wire("test:1", 50));
        let mut lines = out.lines();
        assert!(lines.next().unwrap().starts_with("#v2\t1\t"));
        let h = query::Hit::parse(lines.next().unwrap()).unwrap();
        assert_eq!((h.path.as_str(), h.dir, h.size, h.modified), ("C:\\Users\\IC AKMAL ALIF.pdf", false, 414_000, 1_733_000_000));
        // exclusions after the query still hide
        assert_eq!(answer(&sh, 'C', "ic akmal\nC:\\Users"), "");
        // a request numbered lower than one already seen from the same client stops at once
        let older = answer(&sh, 'C', &q.to_wire("test:0", 50));
        assert!(older.contains("stopped"), "{older}");
    }
}
