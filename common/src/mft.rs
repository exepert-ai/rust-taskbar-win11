// NTFS MFT reader shared by rs-du (console) and wiztree (GUI).
use std::{collections::HashMap, mem::size_of, ptr};
use crate::tf;
use windows_sys::Win32::{Foundation::*, Storage::FileSystem::*, System::{IO::DeviceIoControl, Ioctl::*}};

pub const MASK: u64 = 0xFFFF_FFFF_FFFF;
pub const ROOT: u32 = 5;

/// One file or folder. The name is a `Box<str>` (8 bytes less than a String, 16 M times on a big drive).
pub struct Rec { pub parent: u32, pub name: Box<str>, pub dir: bool, pub alloc: u64, pub logical: u64 }

pub fn rd(b: &[u8], o: usize, n: usize) -> Option<u64> {
    let s = b.get(o..o.checked_add(n)?)?;
    Some(s.iter().rev().fold(0u64, |a, &x| (a << 8) | x as u64))
}

/// Checks the "FILE" magic and undoes the update-sequence fixups. None for garbage or torn records.
pub fn fixup(b: &mut [u8]) -> Option<()> {
    if b.get(..4)? != b"FILE" { return None; }
    let (uo, uc) = (rd(b, 4, 2)? as usize, rd(b, 6, 2)? as usize);
    let seq = [*b.get(uo)?, *b.get(uo + 1)?];
    for i in 1..uc {
        let end = i * 512 - 2;
        if end + 2 > b.len() { break; }
        if b[end..end + 2] != seq { return None; } // torn record
        let (x, y) = (*b.get(uo + 2 * i)?, *b.get(uo + 2 * i + 1)?);
        b[end] = x;
        b[end + 1] = y;
    }
    Some(())
}

/// Data runs (lcn, clusters) of the first unnamed non-resident $DATA of a fixed-up record. Sparse runs have lcn 0.
pub fn data_runs(b: &[u8]) -> Option<Vec<(u64, u64)>> {
    let mut o = rd(b, 0x14, 2)? as usize;
    loop {
        let (ty, len) = (rd(b, o, 4)?, rd(b, o + 4, 4)? as usize);
        if ty == 0xFFFF_FFFF || len == 0 { return None; }
        if ty == 0x80 && rd(b, o + 8, 1)? != 0 && rd(b, o + 9, 1)? == 0 { break; }
        o += len;
    }
    runs_at(b, o)
}

/// The run list (lcn, clusters) of the non-resident attribute at offset `o` of a record. Sparse runs have lcn 0.
fn runs_at(b: &[u8], o: usize) -> Option<Vec<(u64, u64)>> {
    let (mut p, mut lcn, mut runs) = (o + rd(b, o + 0x20, 2)? as usize, 0i64, vec![]);
    while let Some(&h) = b.get(p) {
        if h == 0 { break; }
        let (ln, on) = ((h & 15) as usize, (h >> 4) as usize);
        if ln > 8 || on > 8 { return None; } // a damaged run list: the fields are at most 8 bytes
        let clusters = rd(b, p + 1, ln)?;
        let off = rd(b, p + 1 + ln, on)?;
        let shift = 64 - 8 * on as u32;
        let delta = if on == 0 { 0 } else { ((off << shift) as i64) >> shift };
        lcn = lcn.checked_add(delta)?;
        runs.push((if on == 0 { 0 } else { lcn as u64 }, clusters));
        p += 1 + ln + on;
    }
    Some(runs)
}

/// Parses one raw MFT record into (base record ref, what it holds). Extension records (base != 0) carry attributes
/// that did not fit in their base record (often $FILE_NAME or more $DATA); `merge` joins them. None for unused/garbage.
pub fn parse(b: &mut [u8]) -> Option<(u64, Rec)> {
    fixup(b)?;
    let flags = rd(b, 0x16, 2)?;
    let base = rd(b, 0x20, 8)? & MASK;
    if flags & 1 == 0 { return None; }
    let used = (rd(b, 0x18, 4)? as usize).min(b.len());
    let mut o = rd(b, 0x14, 2)? as usize;
    let (mut name, mut parent, mut ns) = (None::<Box<str>>, 0u32, 2u64);
    let (mut alloc, mut logical) = (0u64, 0u64);
    while o + 8 <= used {
        let ty = rd(b, o, 4)?;
        let len = rd(b, o + 4, 4)? as usize;
        if ty == 0xFFFF_FFFF || len == 0 || o + len > used { break; }
        let nonres = rd(b, o + 8, 1)? != 0;
        if ty == 0x30 && !nonres {
            let c = o + rd(b, o + 0x14, 2)? as usize;
            let n = rd(b, c + 0x41, 1)?;
            if name.is_none() || (ns == 2 && n != 2) { // prefer a non-DOS name
                let nl = rd(b, c + 0x40, 1)? as usize;
                let u16s: Vec<u16> = (0..nl).map(|i| rd(b, c + 0x42 + 2 * i, 2).unwrap_or(0) as u16).collect();
                name = Some(String::from_utf16_lossy(&u16s).into_boxed_str());
                parent = (rd(b, c, 8)? & MASK) as u32;
                ns = n;
            }
        } else if ty == 0x80 {
            if !nonres { logical += rd(b, o + 0x10, 4)?; }
            else if rd(b, o + 0x10, 8)? == 0 {
                // A sparse or compressed stream's allocated size spans its holes too (the USN journal's $J claimed
                // 139 GB of a C: that holds 40 MB of it): the clusters really in use come after the header, at 0x40.
                let packed = rd(b, o + 0x0C, 2)? & 0x8001 != 0;
                alloc += if packed { rd(b, o + 0x40, 8)? } else { rd(b, o + 0x28, 8)? };
                logical += rd(b, o + 0x30, 8)?;
            }
        }
        o += len;
    }
    Some((base, Rec { parent, name: name.unwrap_or_default(), dir: flags & 2 != 0, alloc, logical }))
}

pub fn merge(recs: &mut HashMap<u32, Rec>, id: u32, r: Rec) {
    match recs.entry(id) {
        std::collections::hash_map::Entry::Vacant(v) => { v.insert(r); }
        std::collections::hash_map::Entry::Occupied(o) => {
            let e = o.into_mut();
            if e.name.is_empty() { e.name = r.name; e.parent = r.parent; }
            e.dir |= r.dir;
            e.alloc += r.alloc;
            e.logical += r.logical;
        }
    }
}

pub fn scan(drive: char) -> Result<HashMap<u32, Rec>, String> {
    let path: Vec<u16> = format!("\\\\.\\{drive}:").encode_utf16().chain([0]).collect();
    let h = unsafe { CreateFileW(path.as_ptr(), GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE, ptr::null(), OPEN_EXISTING, 0, ptr::null_mut()) };
    if h == INVALID_HANDLE_VALUE { return Err(tf!("не удалось открыть том {0}: (нужны права администратора), код {1}", "cannot open volume {0}: (run as administrator), error {1}", ja: "ボリューム {0}: を開けません (管理者として実行してください)、エラー {1}", pt: "não foi possível abrir o volume {0}: (execute como administrador), erro {1}", zh: "无法打开卷 {0}:（请以管理员身份运行），错误 {1}", es: "no se puede abrir el volumen {0}: (ejecuta como administrador), error {1}", de: "Volume {0}: kann nicht geöffnet werden (als Administrator ausführen), Fehler {1}", tr: "{0} birimi açılamadı: (yönetici olarak aç), hata {1}", tw: "無法開啟磁碟區 {0}:（請以系統管理員身分執行），錯誤 {1}", drive, unsafe { GetLastError() })); }
    let mut vd: NTFS_VOLUME_DATA_BUFFER = unsafe { std::mem::zeroed() };
    let mut n = 0u32;
    let ok = unsafe { DeviceIoControl(h, FSCTL_GET_NTFS_VOLUME_DATA, ptr::null(), 0, &mut vd as *mut _ as _, size_of::<NTFS_VOLUME_DATA_BUFFER>() as u32, &mut n, ptr::null_mut()) };
    if ok == 0 { return Err(tf!("{0}: не NTFS (код {1})", "{0}: is not NTFS (error {1})", ja: "{0}: は NTFS ではありません (エラー {1})", pt: "{0}: não é NTFS (erro {1})", zh: "{0}: 不是 NTFS（错误 {1}）", es: "{0}: no es NTFS (error {1})", de: "{0}: ist nicht NTFS (Fehler {1})", tr: "{0}: NTFS değil (hata {1})", tw: "{0}: 不是 NTFS（錯誤 {1}）", drive, unsafe { GetLastError() })); }
    // The whole table, in big chunks. A fragmented $MFT lists where it lies in more records than record 0 (through
    // its $ATTRIBUTE_LIST): reading record 0's own list alone saw 14 of 26.6 million records on a 25 GB MFT.
    let rs = (vd.BytesPerFileRecordSegment as usize).max(1);
    // Room for most slots up front: growing the table half way keeps the old and the new one at once.
    let mut recs = HashMap::with_capacity(vd.MftValidDataLength as usize / rs * 5 / 8);
    let (mut seen, mut magic) = (0u32, 0u32);
    // Records are parsed on every core, a slice of the chunk each, then merged here in order.
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get()).min(8);
    let read = read_chunks(h, 16 << 20, |first, buf, rs| {
        let per = (buf.len() / rs).div_ceil(threads).max(1) * rs;
        let parts: Vec<(u32, Vec<(u32, Rec)>)> = std::thread::scope(|s| {
            let jobs: Vec<_> = buf
                .chunks_mut(per)
                .enumerate()
                .map(|(ci, part)| {
                    s.spawn(move || {
                        let start = first + (ci * per / rs) as u32;
                        let mut magic = 0u32;
                        let got = part
                            .chunks_exact_mut(rs)
                            .enumerate()
                            .filter_map(|(i, c)| {
                                magic += (&c[..4] == b"FILE") as u32;
                                let (base, r) = parse(c)?;
                                Some((if base == 0 { start + i as u32 } else { base as u32 }, r))
                            })
                            .collect();
                        (magic, got)
                    })
                })
                .collect();
            jobs.into_iter().map(|j| j.join().unwrap_or_default()).collect()
        });
        seen += (buf.len() / rs) as u32;
        for (m, got) in parts {
            magic += m;
            for (id, r) in got { merge(&mut recs, id, r); }
        }
    });
    if let Err(e) = read {
        unsafe { CloseHandle(h) };
        return Err(e);
    }
    unsafe { CloseHandle(h) };
    recs.retain(|_, r| !r.name.is_empty()); // no $FILE_NAME anywhere (e.g. attribute list in a record we never saw)
    eprintln!("mft: {seen} slots read, {magic} with FILE magic, {} named", recs.len());
    Ok(recs)
}

pub fn path_of(recs: &HashMap<u32, Rec>, mut id: u32, drive: char) -> (String, usize) {
    let mut parts = vec![];
    for _ in 0..128 {
        if id == ROOT { break; }
        let Some(r) = recs.get(&id) else { parts.push("?".to_string()); break };
        parts.push(r.name.to_string());
        id = r.parent;
    }
    let d = parts.len();
    parts.reverse();
    (format!("{drive}:\\{}", parts.join("\\")), d)
}

pub fn human(b: u64) -> String {
    let (mut v, mut i) = (b as f64, 0);
    while v >= 1024.0 && i < 4 { v /= 1024.0; i += 1; }
    format!("{v:.1} {}", ["B", "KB", "MB", "GB", "TB"][i])
}

/// Bytes under every record (a folder = everything below it), summed up the parent chain. Skips root and $BadClus.
pub fn totals(recs: &HashMap<u32, Rec>, logical: bool) -> HashMap<u32, u64> {
    let mut tot: HashMap<u32, u64> = HashMap::new();
    for (&id, r) in recs {
        let s = if logical { r.logical } else { r.alloc };
        if s == 0 || id == ROOT || id == 8 { continue; } // 8 = $BadClus, a sparse file that claims the whole volume
        *tot.entry(id).or_default() += s;
        let mut p = r.parent;
        for _ in 0..128 { // the cap also breaks parent cycles
            *tot.entry(p).or_default() += s;
            if p == ROOT { break; }
            p = match recs.get(&p) { Some(x) => x.parent, None => break };
        }
    }
    tot
}

// ---------- the search index's reader: every record streamed, with size, date and attributes ----------

/// What the file search index keeps of one MFT record: a base record (`base == 0`) or an extension of one.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Meta {
    pub base: u32,
    pub parent: u32,
    /// The record's best `$FILE_NAME` (a long name before a DOS 8.3 one); None when it holds none.
    pub name: Option<String>,
    pub dir: bool,
    /// The unnamed `$DATA`'s size in bytes, when this record holds it (resident, or its first extent).
    pub size: Option<u64>,
    /// `$STANDARD_INFORMATION`'s modified time (unix seconds) and attributes, in base records.
    pub modified: Option<u64>,
    pub attrs: u32,
}

/// A FILETIME (100 ns since 1601) as unix seconds (0 before 1970).
pub fn unix_of_filetime(ft: u64) -> u64 {
    (ft / 10_000_000).saturating_sub(11_644_473_600)
}

/// Parses one raw record for the search index. `fixed`: its update sequence is already undone (records from
/// FSCTL_GET_NTFS_FILE_RECORD); raw reads are not. None for an unused, torn or garbage record.
pub fn parse_meta(b: &mut [u8], fixed: bool) -> Option<Meta> {
    if fixed {
        if b.get(..4)? != b"FILE" { return None; }
    } else {
        fixup(b)?;
    }
    let flags = rd(b, 0x16, 2)?;
    if flags & 1 == 0 { return None; }
    let base = (rd(b, 0x20, 8)? & MASK) as u32;
    let used = (rd(b, 0x18, 4)? as usize).min(b.len());
    let mut o = rd(b, 0x14, 2)? as usize;
    let mut m = Meta { base, dir: flags & 2 != 0, ..Meta::default() };
    let mut ns = 255u64;
    while o + 8 <= used {
        let ty = rd(b, o, 4)?;
        let len = rd(b, o + 4, 4)? as usize;
        if ty == 0xFFFF_FFFF || len == 0 || o + len > used { break; }
        let nonres = rd(b, o + 8, 1)? != 0;
        let named = rd(b, o + 9, 1)? != 0;
        match ty {
            0x10 if !nonres => {
                let c = o + rd(b, o + 0x14, 2)? as usize;
                m.modified = Some(unix_of_filetime(rd(b, c + 0x08, 8)?));
                m.attrs = rd(b, c + 0x20, 4)? as u32;
            }
            0x30 if !nonres => {
                let c = o + rd(b, o + 0x14, 2)? as usize;
                let n = rd(b, c + 0x41, 1)?;
                // 0 POSIX, 1 Win32, 3 Win32 and DOS: a long name; 2 DOS alone only when there is nothing better
                let better = m.name.is_none() || (ns == 2 && n != 2);
                if better {
                    let nl = rd(b, c + 0x40, 1)? as usize;
                    let u16s: Vec<u16> = (0..nl).map(|i| rd(b, c + 0x42 + 2 * i, 2).unwrap_or(0) as u16).collect();
                    m.name = Some(String::from_utf16_lossy(&u16s));
                    m.parent = (rd(b, c, 8)? & MASK) as u32;
                    ns = n;
                }
            }
            0x80 if !named => {
                if !nonres {
                    m.size = Some(rd(b, o + 0x10, 4)?);
                } else if rd(b, o + 0x10, 8)? == 0 {
                    m.size = Some(rd(b, o + 0x30, 8)?); // the first extent carries the stream's real size
                }
            }
            _ => {}
        }
        o += len;
    }
    Some(m)
}

/// Reads the whole MFT of an open volume (`h`, needs admin) in chunks of about `chunk` bytes: `f(first record number,
/// the chunk's raw records, the size of a record)`. Sparse holes are skipped. Returns the number of records read.
pub fn read_chunks(h: HANDLE, chunk: usize, mut f: impl FnMut(u32, &mut [u8], usize)) -> Result<u64, String> {
    let mut vd: NTFS_VOLUME_DATA_BUFFER = unsafe { std::mem::zeroed() };
    let mut n = 0u32;
    let ok = unsafe { DeviceIoControl(h, FSCTL_GET_NTFS_VOLUME_DATA, ptr::null(), 0, &mut vd as *mut _ as _, size_of::<NTFS_VOLUME_DATA_BUFFER>() as u32, &mut n, ptr::null_mut()) };
    if ok == 0 { return Err(format!("not NTFS (error {})", unsafe { GetLastError() })); }
    let (rs, cl) = (vd.BytesPerFileRecordSegment as usize, vd.BytesPerCluster as u64);
    if rs == 0 || cl == 0 { return Err("bad volume data".into()); }
    let mut out = vec![0u8; 12 + rs];
    let inp = NTFS_FILE_RECORD_INPUT_BUFFER { FileReferenceNumber: 0 };
    let ok = unsafe { DeviceIoControl(h, FSCTL_GET_NTFS_FILE_RECORD, &inp as *const _ as _, size_of::<NTFS_FILE_RECORD_INPUT_BUFFER>() as u32, out.as_mut_ptr() as _, out.len() as u32, &mut n, ptr::null_mut()) };
    if ok == 0 { return Err(format!("cannot read the $MFT record (error {})", unsafe { GetLastError() })); }
    let runs = mft_runs(h, &out[12..12 + rs], cl)?;
    let mut left = vd.MftValidDataLength as u64;
    let chunk = (chunk / rs).max(1) * rs;
    let (mut idx, mut buf, mut total) = (0u32, vec![0u8; chunk], 0u64);
    for (lcn, clusters) in runs {
        let mut len = (clusters * cl).min(left);
        left -= len;
        if lcn == 0 { idx += (len / rs as u64) as u32; continue; }
        let mut pos = (lcn * cl) as i64;
        while len > 0 {
            let want = len.min(buf.len() as u64) as usize;
            let mut got = 0u32;
            let ok = unsafe { SetFilePointerEx(h, pos, ptr::null_mut(), FILE_BEGIN) != 0 && ReadFile(h, buf.as_mut_ptr() as _, want as u32, &mut got, ptr::null_mut()) != 0 };
            if !ok || got as usize != want { return Err(format!("reading the MFT failed at byte {pos} (error {})", unsafe { GetLastError() })); }
            f(idx, &mut buf[..want], rs);
            let recs = (want / rs) as u32;
            idx += recs;
            total += recs as u64;
            pos += want as i64;
            len -= want as u64;
        }
        if left == 0 { break; }
    }
    Ok(total)
}

/// The unnamed non-resident `$DATA` pieces of a record: (first VCN, run list) each.
fn data_extents(b: &[u8]) -> Vec<(u64, Vec<(u64, u64)>)> {
    let mut out = Vec::new();
    let Some(mut o) = rd(b, 0x14, 2).map(|v| v as usize) else { return out };
    let used = rd(b, 0x18, 4).map_or(0, |v| v as usize).min(b.len());
    while o + 0x40 <= used {
        let (Some(ty), Some(len)) = (rd(b, o, 4), rd(b, o + 4, 4).map(|v| v as usize)) else { break };
        if ty == 0xFFFF_FFFF || len == 0 || o + len > used {
            break;
        }
        if ty == 0x80 && rd(b, o + 8, 1) != Some(0) && rd(b, o + 9, 1) == Some(0) {
            if let (Some(vcn), Some(runs)) = (rd(b, o + 0x10, 8), runs_at(b, o)) {
                out.push((vcn, runs));
            }
        }
        o += len;
    }
    out
}

/// Where the whole MFT lies: the run list of `$MFT`'s `$DATA`, from record 0 (`rec0`, its fixups undone) and, when the
/// table is so fragmented that the list goes on in other records, from those (found through its `$ATTRIBUTE_LIST`).
/// A 25 GB MFT had only its first 14 of 26 million records in record 0's own list.
fn mft_runs(h: HANDLE, rec0: &[u8], cl: u64) -> Result<Vec<(u64, u64)>, String> {
    let mut extents = data_extents(rec0);
    // the attribute list: resident in record 0, or in clusters of its own
    let mut list = Vec::new();
    let mut o = rd(rec0, 0x14, 2).unwrap_or(0) as usize;
    let used = (rd(rec0, 0x18, 4).unwrap_or(0) as usize).min(rec0.len());
    while o + 0x18 <= used {
        let (Some(ty), Some(len)) = (rd(rec0, o, 4), rd(rec0, o + 4, 4).map(|v| v as usize)) else { break };
        if ty == 0xFFFF_FFFF || len == 0 || o + len > used {
            break;
        }
        if ty == 0x20 {
            if rd(rec0, o + 8, 1) == Some(0) {
                let (c, n) = (o + rd(rec0, o + 0x14, 2).unwrap_or(0) as usize, rd(rec0, o + 0x10, 4).unwrap_or(0) as usize);
                list = rec0.get(c..c + n).map(<[u8]>::to_vec).unwrap_or_default();
            } else {
                let size = rd(rec0, o + 0x30, 8).unwrap_or(0) as usize;
                for (lcn, clusters) in runs_at(rec0, o).unwrap_or_default() {
                    let mut buf = vec![0u8; (clusters * cl) as usize];
                    let mut got = 0u32;
                    let ok = unsafe { SetFilePointerEx(h, (lcn * cl) as i64, ptr::null_mut(), FILE_BEGIN) != 0 && ReadFile(h, buf.as_mut_ptr() as _, buf.len() as u32, &mut got, ptr::null_mut()) != 0 };
                    if !ok {
                        return Err(format!("cannot read the MFT's attribute list (error {})", unsafe { GetLastError() }));
                    }
                    list.extend_from_slice(&buf[..got as usize]);
                }
                list.truncate(size);
            }
        }
        o += len;
    }
    // each $DATA piece it names in another record
    let mut seen = std::collections::HashSet::new();
    let mut p = 0;
    while p + 0x1A <= list.len() {
        let (Some(ty), Some(elen)) = (rd(&list, p, 4), rd(&list, p + 4, 2).map(|v| v as usize)) else { break };
        if elen == 0 {
            break;
        }
        let (nlen, seg) = (rd(&list, p + 6, 1).unwrap_or(1), (rd(&list, p + 0x10, 8).unwrap_or(0) & MASK) as u32);
        if ty == 0x80 && nlen == 0 && seg != 0 && seen.insert(seg) {
            let rs = rec0.len();
            let mut out = vec![0u8; 12 + rs];
            let inp = NTFS_FILE_RECORD_INPUT_BUFFER { FileReferenceNumber: seg as i64 };
            let mut n = 0u32;
            let ok = unsafe { DeviceIoControl(h, FSCTL_GET_NTFS_FILE_RECORD, &inp as *const _ as _, size_of::<NTFS_FILE_RECORD_INPUT_BUFFER>() as u32, out.as_mut_ptr() as _, out.len() as u32, &mut n, ptr::null_mut()) };
            if ok == 0 {
                return Err(format!("cannot read MFT extension record {seg} (error {})", unsafe { GetLastError() }));
            }
            extents.extend(data_extents(&out[12..]));
        }
        p += elen;
    }
    if extents.is_empty() {
        return Err("no $DATA runs in the $MFT record".into());
    }
    extents.sort_by_key(|e| e.0);
    extents.dedup_by_key(|e| e.0);
    Ok(extents.into_iter().flat_map(|e| e.1).collect())
}

/// One record by number from an open volume (`FSCTL_GET_NTFS_FILE_RECORD`), parsed; None when the record is not in
/// use (the call then hands back a lower one: its number is checked).
pub fn record(h: HANDLE, rec: u32, rs: usize) -> Option<Meta> {
    let mut out = vec![0u8; 12 + rs.max(1024)];
    let inp = NTFS_FILE_RECORD_INPUT_BUFFER { FileReferenceNumber: rec as i64 };
    let mut n = 0u32;
    let ok = unsafe { DeviceIoControl(h, FSCTL_GET_NTFS_FILE_RECORD, &inp as *const _ as _, size_of::<NTFS_FILE_RECORD_INPUT_BUFFER>() as u32, out.as_mut_ptr() as _, out.len() as u32, &mut n, ptr::null_mut()) };
    if ok == 0 || (rd(&out, 0, 8)? & MASK) as u32 != rec { return None; }
    let len = (rd(&out, 8, 4)? as usize).min(out.len() - 12);
    parse_meta(&mut out[12..12 + len], true)
}

/// The size of one MFT record on an open volume (1024 or 4096).
pub fn record_size(h: HANDLE) -> Option<usize> {
    let mut vd: NTFS_VOLUME_DATA_BUFFER = unsafe { std::mem::zeroed() };
    let mut n = 0u32;
    let ok = unsafe { DeviceIoControl(h, FSCTL_GET_NTFS_VOLUME_DATA, ptr::null(), 0, &mut vd as *mut _ as _, size_of::<NTFS_VOLUME_DATA_BUFFER>() as u32, &mut n, ptr::null_mut()) };
    (ok != 0).then_some(vd.BytesPerFileRecordSegment as usize)
}

#[cfg(test)]
mod meta_tests {
    use super::*;

    /// A 1 KB record in use: header, $STANDARD_INFORMATION, a Win32 $FILE_NAME, a resident unnamed $DATA, a named
    /// stream that must not count, the end marker. Its update sequence is already undone (`fixed`).
    fn record_bytes() -> Vec<u8> {
        let mut b = vec![0u8; 1024];
        b[..4].copy_from_slice(b"FILE");
        b[0x14..0x16].copy_from_slice(&0x38u16.to_le_bytes()); // first attribute
        b[0x16..0x18].copy_from_slice(&1u16.to_le_bytes()); // in use, a file
        b[0x18..0x1C].copy_from_slice(&1024u32.to_le_bytes());
        let mut o = 0x38;
        let mut attr = |b: &mut Vec<u8>, ty: u32, name_len: u8, content: &[u8]| {
            let len = (0x18 + content.len() + 7) & !7;
            b[o..o + 4].copy_from_slice(&ty.to_le_bytes());
            b[o + 4..o + 8].copy_from_slice(&(len as u32).to_le_bytes());
            b[o + 9] = name_len;
            b[o + 0x10..o + 0x14].copy_from_slice(&(content.len() as u32).to_le_bytes());
            b[o + 0x14..o + 0x16].copy_from_slice(&0x18u16.to_le_bytes());
            b[o + 0x18..o + 0x18 + content.len()].copy_from_slice(content);
            o += len;
        };
        let mut si = vec![0u8; 0x30];
        let ft: u64 = (1_733_000_000 + 11_644_473_600) * 10_000_000;
        si[0x08..0x10].copy_from_slice(&ft.to_le_bytes());
        si[0x20..0x24].copy_from_slice(&0x22u32.to_le_bytes()); // hidden | archive
        attr(&mut b, 0x10, 0, &si);
        let name: Vec<u16> = "IC ALEX TAN.pdf".encode_utf16().collect();
        let mut fname = vec![0u8; 0x42 + 2 * name.len()];
        fname[..8].copy_from_slice(&77u64.to_le_bytes()); // parent record 77
        fname[0x40] = name.len() as u8;
        fname[0x41] = 1; // Win32
        for (i, u) in name.iter().enumerate() {
            fname[0x42 + 2 * i..0x44 + 2 * i].copy_from_slice(&u.to_le_bytes());
        }
        attr(&mut b, 0x30, 0, &fname);
        attr(&mut b, 0x80, 0, &[7u8; 300]);
        attr(&mut b, 0x80, 4, &[1u8; 900 - 600]); // a named stream: not the file's size
        b[o..o + 4].copy_from_slice(&0xFFFF_FFFFu32.to_le_bytes());
        b
    }

    #[test]
    fn a_record_gives_its_name_size_date_and_attributes() {
        let mut b = record_bytes();
        let m = parse_meta(&mut b, true).unwrap();
        assert_eq!(m.name.as_deref(), Some("IC ALEX TAN.pdf"));
        assert_eq!(m.parent, 77);
        assert!(!m.dir);
        assert_eq!(m.size, Some(300), "the unnamed stream only");
        assert_eq!(m.modified, Some(1_733_000_000));
        assert_eq!(m.attrs & 2, 2);
        assert_eq!(m.base, 0);
        // not in use: nothing
        b[0x16] = 0;
        assert!(parse_meta(&mut b, true).is_none());
    }

    /// A record whose unnamed `$DATA` is non-resident with these header flags, allocated and in-use bytes.
    fn nonresident(flags: u16, alloc: u64, in_use: u64) -> Vec<u8> {
        let mut b = vec![0u8; 1024];
        b[..4].copy_from_slice(b"FILE");
        b[0x14..0x16].copy_from_slice(&0x38u16.to_le_bytes());
        b[0x16..0x18].copy_from_slice(&1u16.to_le_bytes());
        b[0x18..0x1C].copy_from_slice(&1024u32.to_le_bytes());
        let o = 0x38;
        b[o..o + 4].copy_from_slice(&0x80u32.to_le_bytes());
        b[o + 4..o + 8].copy_from_slice(&0x50u32.to_le_bytes());
        b[o + 8] = 1; // non-resident, unnamed, first extent (VCN 0)
        b[o + 0x0C..o + 0x0E].copy_from_slice(&flags.to_le_bytes());
        b[o + 0x20..o + 0x22].copy_from_slice(&0x48u16.to_le_bytes()); // an empty run list
        b[o + 0x28..o + 0x30].copy_from_slice(&alloc.to_le_bytes());
        b[o + 0x30..o + 0x38].copy_from_slice(&alloc.to_le_bytes());
        b[o + 0x40..o + 0x48].copy_from_slice(&in_use.to_le_bytes());
        b[o + 0x50..o + 0x54].copy_from_slice(&0xFFFF_FFFFu32.to_le_bytes());
        b
    }

    #[test]
    fn sparse_and_compressed_streams_count_the_clusters_in_use() {
        let gb = 1u64 << 30;
        assert_eq!(parse(&mut nonresident(0, 4 * gb, 0)).unwrap().1.alloc, 4 * gb, "a plain stream: its allocation");
        let journal = parse(&mut nonresident(0x8000, 139 * gb, 40 << 20)).unwrap().1;
        assert_eq!(journal.alloc, 40 << 20, "sparse: only what is in use");
        assert_eq!(journal.logical, 139 * gb, "its logical size stays");
        assert_eq!(parse(&mut nonresident(0x0001, 8 * gb, gb)).unwrap().1.alloc, gb, "compressed: the packed size");
    }

    #[test]
    fn filetimes_become_unix_seconds() {
        assert_eq!(unix_of_filetime(116_444_736_000_000_000), 0);
        assert_eq!(unix_of_filetime(0), 0);
    }
}
