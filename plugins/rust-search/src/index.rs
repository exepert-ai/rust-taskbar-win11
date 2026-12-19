//! The file index of one NTFS volume, and searching it.
//!
//! A file's slot is its MFT record number (the low 48 bits of its file reference), so a lookup is a Vec index. Each slot
//! is 16 bytes: the parent record (with the folder, hidden and reparse flags in its top bits), the name's id, the size
//! and the modified time. Names live in a pool where each distinct name is stored once ("index.js" once for 40,000
//! node_modules copies), with a mask of its letters, so a search tests each distinct name once and then only looks the
//! slots' name ids up. The pool and the mask follow what rustyfiles (MIT) and Arke do; the code is our own.
use std::{
    collections::{BinaryHeap, HashMap},
    io::{self, Write},
    mem::size_of,
};
use winrust_common::{
    query::{self, Hit, Matcher, Query, Sort, Walk},
    search::Exclude,
};

pub const REC_MASK: u64 = (1 << 48) - 1;
pub const MAX_REC: usize = 1 << 28;
pub const NONE: u32 = u32::MAX;
pub const F_DIR: u32 = 1 << 31;
pub const F_HIDDEN: u32 = 1 << 30; // hidden or system
pub const F_REPARSE: u32 = 1 << 29;
const PARENT: u32 = (1 << 28) - 1;
/// 2000-01-01 in unix seconds: what a slot's modified time counts from (it fits a u32 until 2136).
pub const EPOCH: u64 = 946_684_800;
/// Records below this are NTFS's own ($MFT, $LogFile, the root itself...): never results.
pub const FIRST_USER_REC: u32 = 16;
/// $Extend: the folder of NTFS's own metafiles ($UsnJrnl, $ObjId): what is in it is not indexed.
pub const EXTEND_REC: u32 = 11;

#[derive(Clone, Copy, Debug, PartialEq)]
#[repr(C)]
pub struct Ent {
    pub parent: u32, // parent record | flags
    pub name: u32,   // pool id; NONE: the slot is unused
    pub size: u32,   // bytes; u32::MAX: in `big`
    pub mtime: u32,  // seconds since 2000 (0: not known)
}

impl Default for Ent {
    fn default() -> Self {
        Ent { parent: 0, name: NONE, size: 0, mtime: 0 }
    }
}

const _: () = assert!(size_of::<Ent>() == 16);

#[derive(Clone, Copy, Debug, Default)]
#[repr(C)]
struct PName {
    off: u32,
    len: u32,
    mask: u32,
    refs: u32, // slots using it; 0: dead, kept until the pool is compacted
}

/// Every distinct name once: bytes in one arena, an open-addressing table of ids (id + 1; 0 = empty) to find them.
#[derive(Default)]
pub struct Pool {
    arena: Vec<u8>,
    names: Vec<PName>,
    table: Vec<u32>,
    dead: usize, // arena bytes of names no slot uses
}

fn fnv(b: &[u8]) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for &x in b {
        h ^= x as u64;
        h = h.wrapping_mul(0x100_0000_01b3);
    }
    h
}

/// Grows a Vec by an eighth plus `floor` at a time: a doubling Vec of a 15 M-file volume would hold hundreds of MB
/// for nothing.
fn room<T>(v: &mut Vec<T>, more: usize, floor: usize) {
    if v.capacity() - v.len() < more {
        v.reserve_exact(more.max(v.len() / 8 + floor));
    }
}

impl Pool {
    pub fn len(&self) -> usize {
        self.names.len()
    }

    pub fn get(&self, id: u32) -> &str {
        let n = self.names[id as usize];
        // SAFETY: the arena only receives whole &str names, and (off, len) always span one of them.
        unsafe { std::str::from_utf8_unchecked(&self.arena[n.off as usize..(n.off + n.len) as usize]) }
    }

    fn bytes(&self, id: u32) -> &[u8] {
        let n = self.names[id as usize];
        &self.arena[n.off as usize..(n.off + n.len) as usize]
    }

    fn place(&mut self, id: u32) {
        let m = self.table.len() - 1;
        let mut i = fnv(self.bytes(id)) as usize & m;
        while self.table[i] != 0 {
            i = (i + 1) & m;
        }
        self.table[i] = id + 1;
    }

    fn rehash(&mut self, size: usize) {
        self.table = vec![0; size.next_power_of_two().max(1 << 12)];
        for id in 0..self.names.len() as u32 {
            self.place(id);
        }
    }

    /// The id of `s`, added if new; one more slot uses it.
    pub fn intern(&mut self, s: &str) -> u32 {
        if self.table.len() < 2 * (self.names.len() + 1) {
            self.rehash(4 * (self.names.len() + 1));
        }
        let b = s.as_bytes();
        let m = self.table.len() - 1;
        let mut i = fnv(b) as usize & m;
        loop {
            let v = self.table[i];
            if v == 0 {
                break;
            }
            if self.bytes(v - 1) == b {
                let n = &mut self.names[(v - 1) as usize];
                if n.refs == 0 {
                    self.dead -= n.len as usize;
                }
                n.refs += 1;
                return v - 1;
            }
            i = (i + 1) & m;
        }
        let id = self.names.len() as u32;
        room(&mut self.arena, b.len(), 4 << 20);
        room(&mut self.names, 1, 1 << 16);
        self.names.push(PName { off: self.arena.len() as u32, len: b.len() as u32, mask: query::mask(s), refs: 1 });
        self.arena.extend_from_slice(b);
        self.table[i] = id + 1;
        id
    }

    /// One slot fewer uses `id`.
    pub fn release(&mut self, id: u32) {
        let n = &mut self.names[id as usize];
        n.refs = n.refs.saturating_sub(1);
        if n.refs == 0 {
            self.dead += n.len as usize;
        }
    }

    fn bytes_used(&self) -> usize {
        self.arena.capacity() + self.names.capacity() * size_of::<PName>() + self.table.len() * 4
    }
}

#[derive(Default)]
pub struct Index {
    pub ents: Vec<Ent>,
    pub pool: Pool,
    pub big: HashMap<u32, u64>, // sizes of 4 GiB and more
    pub live: usize,
}

const MAGIC: &[u8; 8] = b"RSIDX002";

impl Index {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn len(&self) -> usize {
        self.live
    }

    fn slot(&mut self, rec: usize) -> &mut Ent {
        if rec >= self.ents.len() {
            let more = rec + 1 - self.ents.len();
            room(&mut self.ents, more, 1 << 16);
            self.ents.resize(rec + 1, Ent::default());
        }
        &mut self.ents[rec]
    }

    /// A file found or renamed: its name, folder and flags (size and date stay).
    pub fn put(&mut self, frn: u64, parent: u64, name: &str, flags: u32) {
        let rec = (frn & REC_MASK) as usize;
        let parent = (parent & REC_MASK) as u32;
        if rec >= MAX_REC || name.is_empty() || (rec as u32) < FIRST_USER_REC || parent == EXTEND_REC {
            return;
        }
        let old = *self.slot(rec);
        if old.name == NONE {
            self.live += 1;
        } else {
            self.pool.release(old.name);
        }
        let id = self.pool.intern(name);
        self.ents[rec] = Ent { parent: (parent & PARENT) | flags, name: id, ..old };
        if self.pool.dead > (8 << 20) && self.pool.dead * 4 > self.pool.arena.len() {
            self.compact();
        }
    }

    /// Size, modified time (unix seconds) and flags of a slot, those that are known.
    pub fn meta(&mut self, rec: u32, size: Option<u64>, modified: Option<u64>, flags: Option<u32>) {
        if rec as usize >= MAX_REC {
            return;
        }
        if let Some(s) = size {
            if s >= u32::MAX as u64 {
                self.big.insert(rec, s);
            } else {
                self.big.remove(&rec);
            }
            self.slot(rec as usize).size = s.min(u32::MAX as u64) as u32;
        }
        if let Some(m) = modified {
            self.slot(rec as usize).mtime = m.saturating_sub(EPOCH).min(u32::MAX as u64) as u32;
        }
        if let Some(f) = flags {
            let e = self.slot(rec as usize);
            e.parent = (e.parent & PARENT) | f;
        }
    }

    pub fn remove(&mut self, frn: u64) {
        let rec = (frn & REC_MASK) as usize;
        if let Some(e) = self.ents.get_mut(rec) {
            if e.name != NONE {
                let id = e.name;
                *e = Ent::default();
                self.pool.release(id);
                self.live -= 1;
                self.big.remove(&(rec as u32));
            }
        }
    }

    /// (parent record, name) of a live record.
    pub fn get(&self, rec: u32) -> Option<(u32, &str)> {
        self.ents.get(rec as usize).filter(|e| e.name != NONE).map(|e| (e.parent & PARENT, self.pool.get(e.name)))
    }

    /// A slot's flags (folder, hidden, reparse).
    pub fn flags(&self, rec: u32) -> u32 {
        self.ents.get(rec as usize).map_or(0, |e| e.parent & !PARENT)
    }

    pub fn is_dir(&self, rec: u32) -> bool {
        self.ents.get(rec as usize).is_some_and(|e| e.parent & F_DIR != 0)
    }

    pub fn size(&self, rec: u32) -> u64 {
        match self.ents.get(rec as usize) {
            Some(e) if e.size == u32::MAX => self.big.get(&rec).copied().unwrap_or(u32::MAX as u64),
            Some(e) => e.size as u64,
            None => 0,
        }
    }

    /// Modified, unix seconds (0: not known).
    pub fn modified(&self, rec: u32) -> u64 {
        self.ents.get(rec as usize).filter(|e| e.mtime != 0).map_or(0, |e| e.mtime as u64 + EPOCH)
    }

    /// The names of the folders above `rec`, nearest first (a cycle in a damaged index stops at 256).
    pub fn folders(&self, rec: u32) -> Vec<&str> {
        let mut out = Vec::new();
        let mut r = self.get(rec).map(|(p, _)| p);
        while let Some(p) = r {
            match self.get(p) {
                Some((pp, n)) if out.len() < 256 && pp != p => {
                    out.push(n);
                    r = Some(pp);
                }
                Some((_, n)) => {
                    out.push(n);
                    break;
                }
                None => break,
            }
        }
        out
    }

    pub fn full_path(&self, drive: char, rec: u32) -> String {
        let mut parts = self.folders(rec);
        parts.reverse();
        if let Some((_, n)) = self.get(rec) {
            parts.push(n);
        }
        format!("{drive}:\\{}", parts.join("\\"))
    }

    /// Builds the pool again from the names still used (after many renames and deletes).
    fn compact(&mut self) {
        let mut pool = Pool::default();
        let mut map = vec![NONE; self.pool.names.len()];
        for e in self.ents.iter_mut().filter(|e| e.name != NONE) {
            let old = e.name as usize;
            if map[old] == NONE {
                let s = self.pool.get(e.name).to_string();
                map[old] = pool.intern(&s);
            } else {
                pool.names[map[old] as usize].refs += 1;
            }
            e.name = map[old];
        }
        self.pool = pool;
    }

    /// Drops the slack left by growing; once after a scan.
    pub fn shrink(&mut self) {
        self.ents.shrink_to_fit();
        self.pool.arena.shrink_to_fit();
        self.pool.names.shrink_to_fit();
    }

    /// Bytes held (slots, pool, table, big sizes).
    pub fn bytes_used(&self) -> usize {
        self.ents.capacity() * size_of::<Ent>() + self.pool.bytes_used() + self.big.len() * 24
    }

    /// Snapshot: header, slots, names, the arena, the big sizes. `jid`/`usn` = the journal position it is consistent with.
    pub fn write_to(&self, w: &mut impl Write, jid: u64, usn: i64) -> io::Result<()> {
        w.write_all(MAGIC)?;
        let p = &self.pool;
        for v in [jid, usn as u64, self.ents.len() as u64, p.names.len() as u64, p.arena.len() as u64, self.live as u64, self.big.len() as u64] {
            w.write_all(&v.to_le_bytes())?;
        }
        let mut buf = Vec::with_capacity(1 << 20);
        for e in &self.ents {
            for v in [e.parent, e.name, e.size, e.mtime] {
                buf.extend_from_slice(&v.to_le_bytes());
            }
            if buf.len() >= 1 << 20 {
                w.write_all(&buf)?;
                buf.clear();
            }
        }
        for n in &p.names {
            for v in [n.off, n.len, n.mask] {
                buf.extend_from_slice(&v.to_le_bytes());
            }
            if buf.len() >= 1 << 20 {
                w.write_all(&buf)?;
                buf.clear();
            }
        }
        w.write_all(&buf)?;
        w.write_all(&p.arena)?;
        let mut big: Vec<_> = self.big.iter().collect();
        big.sort();
        for (r, s) in big {
            w.write_all(&r.to_le_bytes())?;
            w.write_all(&s.to_le_bytes())?;
        }
        Ok(())
    }

    /// The inverse of write_to. None for anything that is not a fully consistent snapshot: names are read back
    /// unchecked later, so each one is validated here, and the use counts are counted again rather than trusted.
    pub fn read_from(b: &[u8]) -> Option<(Index, u64, i64)> {
        const HEADER: usize = 8 + 7 * 8;
        if b.len() < HEADER || &b[..8] != MAGIC {
            return None;
        }
        let num = |i: usize| u64::from_le_bytes(b[8 + i * 8..16 + i * 8].try_into().unwrap());
        let (jid, usn) = (num(0), num(1) as i64);
        let (n_ents, n_names, arena_len, live, n_big) = (num(2) as usize, num(3) as usize, num(4) as usize, num(5) as usize, num(6) as usize);
        if n_ents > MAX_REC || n_names > MAX_REC {
            return None;
        }
        let (ents_at, names_at) = (HEADER, HEADER + n_ents * 16);
        let arena_at = names_at + n_names * 12;
        let big_at = arena_at + arena_len;
        if b.len() != big_at + n_big * 12 {
            return None;
        }
        let u = |o: usize| u32::from_le_bytes(b[o..o + 4].try_into().unwrap());
        let arena = b[arena_at..big_at].to_vec();
        let mut names = Vec::with_capacity(n_names);
        for i in 0..n_names {
            let o = names_at + i * 12;
            let (off, len, mask) = (u(o), u(o + 4), u(o + 8));
            std::str::from_utf8(arena.get(off as usize..(off as usize).checked_add(len as usize)?)?).ok()?;
            names.push(PName { off, len, mask, refs: 0 });
        }
        let mut ents = Vec::with_capacity(n_ents);
        let mut seen = 0;
        for i in 0..n_ents {
            let o = ents_at + i * 16;
            let e = Ent { parent: u(o), name: u(o + 4), size: u(o + 8), mtime: u(o + 12) };
            if e.name != NONE {
                names.get_mut(e.name as usize)?.refs += 1;
                seen += 1;
            }
            ents.push(e);
        }
        if seen != live {
            return None;
        }
        let mut big = HashMap::with_capacity(n_big);
        for i in 0..n_big {
            let o = big_at + i * 12;
            big.insert(u(o), u64::from_le_bytes(b[o + 4..o + 12].try_into().unwrap()));
        }
        let dead = names.iter().filter(|n| n.refs == 0).map(|n| n.len as usize).sum();
        let mut pool = Pool { arena, names, table: Vec::new(), dead };
        pool.rehash(4 * (pool.names.len() + 1));
        Some((Index { ents, pool, big, live }, jid, usn))
    }
}

// ---------- searching ----------

/// What a search found: the best hits (`max` of them) and how many matched in all.
pub struct Answer {
    pub hits: Vec<Hit>,
    pub total: usize,
}

/// The order a query asks for, as a key (smaller first).
type Key = (u64, u64, u32);

fn key(q: &Query, rank: u32, size: u64, mtime: u64, name: &str) -> Key {
    let r = rank as u64;
    let len = name.len() as u32;
    match q.sort {
        Sort::Best => (r, u64::MAX - mtime, len),
        Sort::New => (u64::MAX - mtime, r, len),
        Sort::Old => (mtime, r, len),
        Sort::Big => (u64::MAX - size, r, len),
        Sort::Small => (size, r, len),
        Sort::Name => {
            let mut k = [0u8; 8];
            for (d, c) in k.iter_mut().zip(query::fold(name).bytes()) {
                *d = c;
            }
            (u64::from_be_bytes(k), r, len)
        }
    }
}

/// The walk to a folder from the root (Users, a profile, Downloads...), remembered per folder for this search.
fn walk_of(idx: &Index, dir: u32, memo: &mut HashMap<u32, Walk>) -> Walk {
    if let Some(w) = memo.get(&dir) {
        return *w;
    }
    let (mut chain, mut r, mut w) = (Vec::new(), dir, Walk::Root);
    loop {
        if let Some(&m) = memo.get(&r) {
            w = m;
            break;
        }
        match idx.get(r) {
            Some((p, _)) if chain.len() < 256 && p != r => {
                chain.push(r);
                r = p;
            }
            Some(_) => {
                chain.push(r);
                break;
            }
            None => break,
        }
    }
    for &c in chain.iter().rev() {
        w = w.enter(idx.get(c).map_or("", |(_, n)| n));
        memo.insert(c, w);
    }
    w
}

/// A record the user's exclusions hide: its names are compared on the way up to the root, no path is built.
pub fn excluded(idx: &Index, drive: char, rec: u32, rules: &[Exclude]) -> bool {
    let mut names = idx.folders(rec);
    names.reverse();
    if let Some((_, n)) = idx.get(rec) {
        names.push(n);
    }
    rules.iter().any(|r| r.hides(drive, &names))
}

/// The folders a query's `within` paths name on this drive (their record numbers); Err(()) when every one of them is
/// on another drive (nothing here can be a hit), Ok(empty) when there is no such limit or one is the drive's root.
fn within_recs(idx: &Index, drive: char, q: &Query) -> Result<Vec<u32>, ()> {
    if q.within.is_empty() {
        return Ok(Vec::new());
    }
    let d = drive.to_ascii_lowercase();
    let here: Vec<&String> = q.within.iter().filter(|w| w.starts_with(d) && w[1..].starts_with(":\\")).collect();
    if here.is_empty() {
        return Err(());
    }
    if here.iter().any(|w| w.len() <= 3) {
        return Ok(Vec::new()); // `c:\`: the whole drive
    }
    let mut out = Vec::new();
    for w in here {
        let path = w.trim_end_matches('\\');
        let last = path.rsplit('\\').next().unwrap_or("");
        let ids: Vec<bool> = (0..idx.pool.len() as u32).map(|id| idx.pool.names[id as usize].refs > 0 && query::fold(idx.pool.get(id)) == last).collect();
        for (rec, e) in idx.ents.iter().enumerate() {
            if e.name != NONE && e.parent & F_DIR != 0 && ids[e.name as usize] && query::fold(&idx.full_path(drive, rec as u32)) == path {
                out.push(rec as u32);
            }
        }
    }
    if out.is_empty() { Err(()) } else { Ok(out) }
}

/// Searches the index. `stop` is asked every few thousand slots: true ends the search (None), as a newer request
/// came. Only the best `max` paths are built.
pub fn search(idx: &Index, drive: char, q: &Query, rules: &[Exclude], max: usize, stop: &(dyn Fn() -> bool + Sync)) -> Option<Answer> {
    let none = Answer { hits: Vec::new(), total: 0 };
    let Ok(targets) = within_recs(idx, drive, q) else { return Some(none) };
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get()).min(8);
    // 1. each distinct name once
    let m = Matcher::new(q);
    let words = !(q.terms.is_empty() && q.not.is_empty());
    let n_names = idx.pool.len();
    let mut nk = vec![NONE; n_names];
    let chunk = n_names.div_ceil(threads).max(1);
    std::thread::scope(|s| {
        for (ci, part) in nk.chunks_mut(chunk).enumerate() {
            let m = &m;
            s.spawn(move || {
                for (i, slot) in part.iter_mut().enumerate() {
                    let id = (ci * chunk + i) as u32;
                    let n = idx.pool.names[id as usize];
                    if n.refs == 0 {
                        continue;
                    }
                    *slot = if words { m.name(idx.pool.get(id), Some(n.mask)).map_or(NONE, |s| s.key()) } else { 0 };
                }
            });
        }
    });
    if stop() {
        return None;
    }
    // 2. each slot: its name's match, then the filters, then its place; the best `max` per thread
    let n = idx.ents.len();
    let chunk = n.div_ceil(threads).max(1);
    let parts: Vec<Option<(BinaryHeap<(Key, u32)>, usize)>> = std::thread::scope(|s| {
        let jobs: Vec<_> = (0..threads)
            .map(|t| {
                let (nk, targets) = (&nk, &targets);
                s.spawn(move || {
                    let (mut heap, mut count, mut memo) = (BinaryHeap::with_capacity(max + 1), 0usize, HashMap::new());
                    let (from, to) = (t * chunk, ((t + 1) * chunk).min(n));
                    for rec in from..to {
                        if (rec - from) % 16384 == 0 && rec != from && stop() {
                            return None;
                        }
                        let e = idx.ents[rec];
                        if e.name == NONE || nk[e.name as usize] == NONE {
                            continue;
                        }
                        let rec = rec as u32;
                        let dir = e.parent & F_DIR != 0;
                        let name = idx.pool.get(e.name);
                        if !q.what_ok(dir) || !q.ext_ok(name, dir) {
                            continue;
                        }
                        let size = idx.size(rec);
                        if q.size.is_some() && (dir || !q.size_ok(size)) {
                            continue; // a folder has no size of its own
                        }
                        let mtime = idx.modified(rec);
                        if q.modified.is_some() && !q.modified_ok(mtime) {
                            continue;
                        }
                        if !targets.is_empty() && !under(idx, rec, targets) {
                            continue;
                        }
                        if !q.path.is_empty() {
                            let mut f = idx.folders(rec);
                            f.reverse();
                            if !query::path_ok(q, &f) {
                                continue;
                            }
                        }
                        if !rules.is_empty() && excluded(idx, drive, rec, rules) {
                            continue;
                        }
                        let walk = walk_of(idx, if dir { rec } else { e.parent & PARENT }, &mut memo);
                        let mut place = walk.place();
                        if e.parent & F_HIDDEN != 0 {
                            place = place.max(query::Place::System);
                        }
                        count += 1;
                        let rank = nk[e.name as usize] << 4 | place as u32;
                        let k = key(q, rank, size, mtime, name);
                        if heap.len() < max {
                            heap.push((k, rec));
                        } else if heap.peek().is_some_and(|top| k < top.0) {
                            heap.pop();
                            heap.push((k, rec));
                        }
                    }
                    Some((heap, count))
                })
            })
            .collect();
        jobs.into_iter().map(|j| j.join().ok().flatten()).collect()
    });
    let mut all = Vec::new();
    let mut total = 0;
    for p in parts {
        let (heap, count) = p?;
        total += count;
        all.extend(heap.into_vec());
    }
    all.sort_unstable();
    all.truncate(max);
    let hits = all
        .into_iter()
        .map(|(k, rec)| {
            let rank = match q.sort {
                Sort::Best => k.0 as u32,
                _ => k.1 as u32,
            };
            Hit { path: idx.full_path(drive, rec), dir: idx.is_dir(rec), size: idx.size(rec), modified: idx.modified(rec), rank }
        })
        .collect();
    Some(Answer { hits, total })
}

/// Whether `rec` is inside one of the folders `targets` (walking up at most 256 folders).
fn under(idx: &Index, rec: u32, targets: &[u32]) -> bool {
    let mut r = rec;
    for _ in 0..256 {
        match idx.get(r) {
            Some((p, _)) if p != r => {
                if targets.contains(&p) {
                    return true;
                }
                r = p;
            }
            _ => return false,
        }
    }
    false
}

/// A search as the plain query types it, with the fallback for short words: when "ic" at word starts finds nothing,
/// inside words too.
pub fn search_or_loosen(idx: &Index, drive: char, q: &mut Query, rules: &[Exclude], max: usize, stop: &(dyn Fn() -> bool + Sync)) -> Option<Answer> {
    let a = search(idx, drive, q, rules, max, stop)?;
    let short = q.terms.iter().any(|t| t.alts.iter().any(|p| matches!(p, query::Pat::Word(w) if w.chars().count() <= 2)));
    if a.total == 0 && q.strict && short {
        q.strict = false;
        return search(idx, drive, q, rules, max, stop);
    }
    Some(a)
}

#[cfg(test)]
mod tests {
    use super::*;
    use winrust_common::query::{Now, parse};
    use winrust_common::search::parse_excludes;

    const NOW: Now = Now { unix: 1_797_724_800, offset: 0 };

    /// C:\Users\Admin\Downloads\..., C:\Windows\WinSxS\..., C:\dev\node_modules\...
    fn sample() -> Index {
        let mut idx = Index::new();
        let d = |idx: &mut Index, rec: u64, parent: u64, name: &str| idx.put(rec, parent, name, F_DIR);
        d(&mut idx, 20, 5, "Users");
        d(&mut idx, 21, 20, "Admin");
        d(&mut idx, 22, 21, "Downloads");
        d(&mut idx, 23, 22, "Documents");
        d(&mut idx, 30, 5, "Windows");
        d(&mut idx, 31, 30, "WinSxS");
        d(&mut idx, 40, 5, "dev");
        d(&mut idx, 41, 40, "node_modules");
        let f = |idx: &mut Index, rec: u64, parent: u64, name: &str, size: u64, modified: u64| {
            idx.put(rec, parent, name, 0);
            idx.meta(rec as u32, Some(size), Some(modified), None);
        };
        f(&mut idx, 100, 23, "IC AKMAL ALIF.pdf", 414_000, 1_733_000_000);
        f(&mut idx, 101, 22, "AKMAL IC.pdf", 200_000, 1_700_000_000);
        f(&mut idx, 102, 22, "Akmal (IC Contract).pdf", 300_000, 1_790_000_000);
        f(&mut idx, 103, 40, "akmalalif.com music", 0, 1_790_000_000);
        f(&mut idx, 104, 31, "hosts", 1_000, 1_600_000_000);
        f(&mut idx, 105, 23, "hosts", 1_000, 1_600_000_000);
        f(&mut idx, 106, 41, "index.js", 5_000, 1_600_000_000);
        f(&mut idx, 107, 23, "index.js", 6_000, 1_600_000_000);
        f(&mut idx, 108, 22, "movie.mkv", 6 << 30, 1_797_730_000); // 6 GiB, modified "today"
        idx
    }

    fn find(idx: &Index, text: &str) -> (Vec<String>, usize) {
        let mut q = parse(text, NOW);
        let a = search_or_loosen(idx, 'C', &mut q, &[], 100, &|| false).unwrap();
        (a.hits.into_iter().map(|h| h.path).collect(), a.total)
    }

    #[test]
    fn names_are_stored_once() {
        let idx = sample();
        assert_eq!(idx.pool.len(), 15, "hosts and index.js twice, stored once");
        assert_eq!(idx.len(), 17);
    }

    #[test]
    fn the_owners_search_finds_the_ic_pdfs_first_and_music_never() {
        let (p, total) = find(&sample(), "ic akmal");
        assert_eq!(total, 3, "{p:?}");
        assert_eq!(p[0], r"C:\Users\Admin\Downloads\Documents\IC AKMAL ALIF.pdf");
        assert!(!p.iter().any(|x| x.contains("music")));
    }

    #[test]
    fn user_folders_beat_system_and_tool_folders() {
        let (p, _) = find(&sample(), "hosts");
        assert_eq!(p, [r"C:\Users\Admin\Downloads\Documents\hosts", r"C:\Windows\WinSxS\hosts"]);
        let (p, _) = find(&sample(), "index.js");
        assert_eq!(p[0], r"C:\Users\Admin\Downloads\Documents\index.js", "node_modules last");
    }

    #[test]
    fn filters_use_the_kept_sizes_and_dates() {
        let idx = sample();
        assert_eq!(idx.size(108), 6 << 30, "past 4 GiB: kept aside");
        assert_eq!(find(&idx, "size:>1gb").0, [r"C:\Users\Admin\Downloads\movie.mkv"]);
        assert_eq!(find(&idx, "dm:today").0, [r"C:\Users\Admin\Downloads\movie.mkv"]);
        assert_eq!(find(&idx, "akmal ext:pdf").1, 3);
        assert_eq!(find(&idx, "kind:video").1, 1);
        assert_eq!(find(&idx, "folder:down").0, [r"C:\Users\Admin\Downloads"]);
        assert_eq!(find(&idx, "documents\\hosts").0, [r"C:\Users\Admin\Downloads\Documents\hosts"]);
        assert_eq!(find(&idx, "c:\\windows\\ hosts").0, [r"C:\Windows\WinSxS\hosts"]);
        assert_eq!(find(&idx, "d:\\x\\ hosts").1, 0, "another drive's folder");
        let (p, _) = find(&idx, "akmal sort:new");
        assert!(p[0].ends_with("Akmal (IC Contract).pdf") || p[0].ends_with("akmalalif.com music"), "{p:?}");
    }

    #[test]
    fn short_words_loosen_only_when_nothing_matches() {
        assert_eq!(find(&sample(), "mus").1, 1, "three letters: inside a word is fine");
        assert_eq!(find(&sample(), "si").1, 1, "\"si\" at no word start: inside \"music\" then");
    }

    #[test]
    fn deletes_renames_and_sequence_bits() {
        let mut idx = sample();
        idx.put((3 << 48) | 200, (9 << 48) | 23, "new.txt", 0);
        assert_eq!(idx.full_path('C', 200), r"C:\Users\Admin\Downloads\Documents\new.txt");
        idx.put(200, 23, "renamed.txt", 0);
        idx.remove((3 << 48) | 100);
        assert_eq!(idx.full_path('C', 200), r"C:\Users\Admin\Downloads\Documents\renamed.txt");
        assert_eq!(find(&idx, "ic akmal").1, 2);
        assert!(idx.get(100).is_none());
        // NTFS's own records and $Extend's files are never indexed
        idx.put(11, 5, "$Extend", F_DIR);
        idx.put(300, 11, "$UsnJrnl", 0);
        assert!(idx.get(11).is_none() && idx.get(300).is_none());
    }

    #[test]
    fn a_stop_ends_the_search() {
        let q = parse("hosts", NOW);
        assert!(search(&sample(), 'C', &q, &[], 10, &|| true).is_none());
    }

    #[test]
    fn exclusions_still_hide() {
        let idx = sample();
        let q = parse("hosts", NOW);
        let a = search(&idx, 'C', &q, &parse_excludes(r"C:\Windows"), 10, &|| false).unwrap();
        assert_eq!(a.total, 1);
        assert!(excluded(&idx, 'C', 104, &parse_excludes("winsxs")));
    }

    fn snapshot(idx: &Index) -> Vec<u8> {
        let mut b = Vec::new();
        idx.write_to(&mut b, 42, 1000).unwrap();
        b
    }

    #[test]
    fn snapshots_round_trip_and_bad_ones_are_refused() {
        let mut idx = sample();
        idx.remove(105); // a dead slot and a name with one user less
        let b = snapshot(&idx);
        let (back, jid, usn) = Index::read_from(&b).unwrap();
        assert_eq!((jid, usn, back.len()), (42, 1000, idx.len()));
        assert_eq!(back.full_path('C', 100), idx.full_path('C', 100));
        assert_eq!((back.size(108), back.modified(108)), (6 << 30, 1_797_730_000));
        assert_eq!(find(&back, "ic akmal").1, 3);
        let mut again = back;
        let n = again.pool.len();
        let id = again.pool.intern("hosts");
        assert_eq!((again.pool.get(id), again.pool.len()), ("hosts", n), "the rebuilt table finds a name it has");
        assert!(Index::read_from(&b[..b.len() - 1]).is_none(), "truncated");
        assert!(Index::read_from(&[b.clone(), vec![0]].concat()).is_none(), "trailing bytes");
        let mut bad = b.clone();
        bad[0] ^= 0xff;
        assert!(Index::read_from(&bad).is_none(), "magic");
        let mut bad = b.clone();
        bad[8 + 5 * 8] ^= 1;
        assert!(Index::read_from(&bad).is_none(), "live count");
        assert!(Index::read_from(&[]).is_none());
    }

    #[test]
    fn many_renames_compact_the_pool() {
        let mut idx = sample();
        for i in 0..20_000 {
            idx.put(500, 23, &format!("{}{i}", "x".repeat(1000)), 0);
        }
        assert!(idx.pool.arena.len() < 12 << 20, "pool not compacted: {}", idx.pool.arena.len());
        assert!(idx.get(500).unwrap().1.ends_with("19999"));
        assert_eq!(idx.full_path('C', 100), r"C:\Users\Admin\Downloads\Documents\IC AKMAL ALIF.pdf");
    }

    // cargo test --release -- --ignored --nocapture
    #[test]
    #[ignore]
    fn bench_over_3m_files() {
        let mut idx = Index::new();
        for i in 0..3_000_000u64 {
            idx.put(100 + i, 20, &format!("Some_File_Name_{}.dat", i % 400_000), 0);
        }
        let mut q = parse("name_77", NOW);
        let t = std::time::Instant::now();
        let a = search_or_loosen(&idx, 'C', &mut q, &[], 200, &|| false).unwrap();
        eprintln!("{} files, {} names, {} MB: {:?} for {} hits", idx.len(), idx.pool.len(), idx.bytes_used() >> 20, t.elapsed(), a.total);
    }
}
