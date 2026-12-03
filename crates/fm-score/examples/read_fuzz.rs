//! `read_fuzz [--seeds A,B,..] [--count N] [--jobs J] [--ms T] [--out DIR] [--no-laws] SEED...`
//! (or `read_fuzz --one FILE...`: each file as it is, read and timed):
//! the MusicXML reader (`musicxml::read::read`) over mutated files, to find inputs that make it
//! (or what runs on what it reads) panic or hang.
//!
//! The seeds are MusicXML files (`.musicxml`, `.xml`, or a directory of them, recursively) and
//! `.fmn` texts (each compiled, and read as written, which the strict reader takes, and with its
//! parts' ids said otherwise, which only the general front-end takes). Each input is a seed
//! file mutated one to four times, deterministically from its seed and its number: an element
//! deleted, duplicated, repeated, moved, swapped with another, renamed (to a name of the
//! vocabulary the seeds use), nested deep, or its closing tag dropped; a text or an attribute
//! value made 0, -1, huge or garbage; a measure spliced in from another file; the text cut
//! short; bytes flipped (the bytes then decoded as the app decodes them, `text::decode`); a
//! byte-order mark or a DOCTYPE with entities put first.
//!
//! Each input is read under `catch_unwind`, on a thread of its own with a time bound (`--ms`,
//! default 2000). An input that reads goes on through what the laws run, each step under
//! `catch_unwind` too (unless `--no-laws`): the file written back (`splice::write`, which must be
//! the input: R1), `splice::check_measure` of every measure, `sound::heard`,
//! `sound::playing_order`, `Source::note_trace` of every part, `fmn::print`, and every open
//! measure written anew.
//!
//! A panic is counted by the step and the place (`file:line`) it happened; the first input of
//! each is minimised (elements, then lines, then characters taken out while it still panics
//! there) and kept in `--out` (default: a folder `read_fuzz` in the system's temp folder) as
//! `<step>-<file>-<line>.xml`. A hang is kept as it is (`hang-<n>.xml`). The last line said
//! is `read_fuzz: holds ...` when nothing panicked, hung or broke R1, else
//! `read_fuzz: FAILS ...`, and the process exits 1.

use fm_score::fmn;
use fm_score::musicxml::{self, read, splice, text};
use fm_score::sound;
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::panic::{self, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

// ---- a deterministic generator (splitmix64) ----

struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Rng {
        Rng(seed ^ 0x9E37_79B9_7F4A_7C15)
    }
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    /// A number in `0..n` (0 where `n` is 0).
    fn below(&mut self, n: usize) -> usize {
        if n == 0 {
            0
        } else {
            (self.next() % n as u64) as usize
        }
    }
    fn chance(&mut self, one_in: usize) -> bool {
        self.below(one_in) == 0
    }
    fn pick<'a, T>(&mut self, v: &'a [T]) -> Option<&'a T> {
        if v.is_empty() {
            None
        } else {
            Some(&v[self.below(v.len())])
        }
    }
}

// ---- the text's elements, found by a scan that takes any text (not a parser) ----

#[derive(Clone, Debug)]
struct El {
    /// The name's bytes.
    name: (usize, usize),
    /// The whole element, from its `<` to the end of its closing tag (or its own `/>`).
    all: (usize, usize),
    /// Its closing tag, where it has one.
    close: Option<(usize, usize)>,
}

/// Each element of `t` the scan can match, and each text between tags and each attribute value
/// (the byte ranges of their content).
/// Byte ranges.
type Spans = Vec<(usize, usize)>;

fn scan(t: &str) -> (Vec<El>, Spans, Spans) {
    let b = t.as_bytes();
    let mut els = Vec::new();
    let mut texts = Vec::new();
    let mut values = Vec::new();
    let mut stack: Vec<(usize, (usize, usize))> = Vec::new();
    let mut i = 0;
    let find = |from: usize, pat: &[u8]| -> Option<usize> {
        b.get(from..)?
            .windows(pat.len())
            .position(|w| w == pat)
            .map(|p| p + from)
    };
    let mut last_gt = 0;
    while i < b.len() {
        if b[i] != b'<' {
            i += 1;
            continue;
        }
        if last_gt < i && !t[last_gt..i].trim().is_empty() {
            texts.push((last_gt, i));
        }
        let rest = &b[i..];
        let skip_to = |pat: &[u8]| find(i, pat).map(|p| p + pat.len()).unwrap_or(b.len());
        if rest.starts_with(b"<!--") {
            i = skip_to(b"-->");
            last_gt = i;
            continue;
        }
        if rest.starts_with(b"<![CDATA[") {
            i = skip_to(b"]]>");
            last_gt = i;
            continue;
        }
        if rest.starts_with(b"<?") || rest.starts_with(b"<!") {
            i = skip_to(b">");
            last_gt = i;
            continue;
        }
        let Some(gt) = find(i, b">") else { break };
        let closing = rest.get(1) == Some(&b'/');
        let ns = i + if closing { 2 } else { 1 };
        let mut ne = ns;
        while ne < gt && !b[ne].is_ascii_whitespace() && b[ne] != b'/' {
            ne += 1;
        }
        let name = (ns, ne);
        if closing {
            let nm = &b[ns..ne];
            if let Some(k) = stack.iter().rposition(|(_, n)| &b[n.0..n.1] == nm) {
                let (start, n) = stack[k];
                stack.truncate(k);
                els.push(El {
                    name: n,
                    all: (start, gt + 1),
                    close: Some((i, gt + 1)),
                });
            }
        } else {
            // attribute values
            let mut j = ne;
            while j < gt {
                if b[j] == b'"' || b[j] == b'\'' {
                    let q = b[j];
                    let Some(e) = b[j + 1..gt].iter().position(|&c| c == q) else {
                        break;
                    };
                    values.push((j + 1, j + 1 + e));
                    j = j + 2 + e;
                } else {
                    j += 1;
                }
            }
            if b[gt - 1] == b'/' {
                els.push(El {
                    name,
                    all: (i, gt + 1),
                    close: None,
                });
            } else {
                stack.push((i, name));
            }
        }
        i = gt + 1;
        last_gt = i;
    }
    (els, texts, values)
}

// ---- the mutations ----

const NUMBERS: &[&str] = &[
    "0",
    "-1",
    "-0",
    "1",
    "2",
    "3",
    "4",
    "5",
    "7",
    "8",
    "12",
    "16",
    "64",
    "1000",
    "65535",
    "65536",
    "2147483647",
    "2147483648",
    "-2147483648",
    "4294967296",
    "9223372036854775807",
    "-9223372036854775808",
    "99999999999999999999",
    "1000000000",
    "1e9",
    "1e300",
    "NaN",
    "inf",
    "0.5",
    "1.5",
    "0.000001",
    "7.333333",
    "999999999999.999999",
    "x",
    "",
    "  ",
    " 3 ",
    "+4",
    "\u{FF11}",
    "&amp;",
    "\"",
];

/// Element names likely to matter to the reader's arithmetic and indexing.
const HOT: &[&str] = &[
    "duration",
    "divisions",
    "voice",
    "staff",
    "staves",
    "beats",
    "beat-type",
    "actual-notes",
    "normal-notes",
    "fifths",
    "octave",
    "alter",
    "dot",
    "type",
    "chord",
    "backup",
    "forward",
    "note",
    "measure",
    "attributes",
    "lines",
    "line",
    "number",
    "octave-change",
    "per-minute",
    "tremolo",
    "verse",
];

struct Seeds {
    texts: Vec<(String, String)>,
    /// Every element name the seeds use.
    names: Vec<String>,
    /// Some elements of the seeds, to put elsewhere.
    snippets: Vec<String>,
    /// Some measures of the seeds.
    measures: Vec<String>,
}

fn grow_ok(len: usize) -> bool {
    len < 4_000_000
}

/// One mutation of `t`; `None` where it does not apply.
fn mutate(t: &str, s: &Seeds, r: &mut Rng) -> Option<Vec<u8>> {
    let (els, texts, values) = scan(t);
    let el = |r: &mut Rng| r.pick(&els).cloned();
    // (prefer the elements the reader computes with)
    let hot_el = |r: &mut Rng| -> Option<El> {
        let h = r.pick(HOT)?;
        let of: Vec<&El> = els
            .iter()
            .filter(|e| &t[e.name.0..e.name.1] == *h)
            .collect();
        r.pick(&of).map(|e| (*e).clone())
    };
    let cat = |parts: &[&str]| -> Vec<u8> { parts.concat().into_bytes() };
    match r.below(17) {
        // delete an element
        0 => {
            let e = if r.chance(2) { hot_el(r) } else { el(r) }?;
            Some(cat(&[&t[..e.all.0], &t[e.all.1..]]))
        }
        // duplicate an element
        1 => {
            let e = if r.chance(2) { hot_el(r) } else { el(r) }?;
            let body = &t[e.all.0..e.all.1];
            Some(cat(&[&t[..e.all.1], body, &t[e.all.1..]]))
        }
        // repeat an element many times
        2 => {
            let e = if r.chance(2) { hot_el(r) } else { el(r) }?;
            let body = &t[e.all.0..e.all.1];
            let n = [10, 100, 1000, 5000][r.below(4)];
            if !grow_ok(t.len() + body.len() * n) {
                return None;
            }
            Some(cat(&[&t[..e.all.1], &body.repeat(n), &t[e.all.1..]]))
        }
        // swap two elements that do not overlap
        3 => {
            let (a, b) = (el(r)?, el(r)?);
            let (a, b) = if a.all.0 <= b.all.0 { (a, b) } else { (b, a) };
            if a.all.1 > b.all.0 {
                return None;
            }
            Some(cat(&[
                &t[..a.all.0],
                &t[b.all.0..b.all.1],
                &t[a.all.1..b.all.0],
                &t[a.all.0..a.all.1],
                &t[b.all.1..],
            ]))
        }
        // move an element to before another
        4 => {
            let (a, b) = (el(r)?, el(r)?);
            let body = &t[a.all.0..a.all.1];
            let rest = format!("{}{}", &t[..a.all.0], &t[a.all.1..]);
            let at = if b.all.0 >= a.all.1 {
                b.all.0 - (a.all.1 - a.all.0)
            } else if b.all.0 <= a.all.0 {
                b.all.0
            } else {
                return None;
            };
            Some(cat(&[&rest[..at], body, &rest[at..]]))
        }
        // rename an element
        5 => {
            let e = el(r)?;
            let to = r.pick(&s.names)?.clone();
            let to = if r.chance(8) {
                r.pick(HOT)?.to_string()
            } else {
                to
            };
            match e.close {
                Some(c) => Some(cat(&[
                    &t[..e.name.0],
                    &to,
                    &t[e.name.1..c.0],
                    "</",
                    &to,
                    ">",
                    &t[c.1..],
                ])),
                None => Some(cat(&[&t[..e.name.0], &to, &t[e.name.1..]])),
            }
        }
        // a text made a number or garbage
        6 | 7 => {
            let (a, b) = if r.chance(3) {
                *r.pick(&texts)?
            } else {
                let e = hot_el(r)?;
                let c = e.close?;
                let open_end = t[e.all.0..c.0].find('>')? + e.all.0 + 1;
                if open_end > c.0 {
                    return None;
                }
                (open_end, c.0)
            };
            let v = r.pick(NUMBERS)?;
            Some(cat(&[&t[..a], v, &t[b..]]))
        }
        // an attribute value changed
        8 => {
            let (a, b) = *r.pick(&values)?;
            let v = if r.chance(2) {
                r.pick(NUMBERS)?.to_string()
            } else {
                // another value from elsewhere in the file
                let (c, d) = *r.pick(&values)?;
                t[c..d].to_owned()
            };
            Some(cat(&[&t[..a], &v, &t[b..]]))
        }
        // a closing tag dropped
        9 => {
            let e = el(r)?;
            let c = e.close?;
            Some(cat(&[&t[..c.0], &t[c.1..]]))
        }
        // cut short
        10 => {
            let mut at = r.below(t.len());
            while !t.is_char_boundary(at) {
                at -= 1;
            }
            Some(t.as_bytes()[..at].to_vec())
        }
        // a measure spliced in from another file
        11 => {
            let ms: Vec<&El> = els
                .iter()
                .filter(|e| &t[e.name.0..e.name.1] == "measure")
                .collect();
            let m = r.pick(&ms)?;
            let other = r.pick(&s.measures)?;
            Some(cat(&[&t[..m.all.0], other, &t[m.all.1..]]))
        }
        // an element of another file put in
        12 => {
            let e = el(r)?;
            let snip = r.pick(&s.snippets)?;
            let at = if r.chance(2) {
                e.all.0
            } else {
                // inside it, after its start tag
                t[e.all.0..e.all.1].find('>')? + e.all.0 + 1
            };
            Some(cat(&[&t[..at], snip, &t[at..]]))
        }
        // nested deep
        13 => {
            let e = el(r)?;
            let n = [50, 500, 5000, 50_000][r.below(4)];
            let name = &t[e.name.0..e.name.1];
            let open = format!("<{name}>");
            let close = format!("</{name}>");
            Some(cat(&[
                &t[..e.all.0],
                &open.repeat(n),
                &t[e.all.0..e.all.1],
                &close.repeat(n),
                &t[e.all.1..],
            ]))
        }
        // bytes flipped
        14 => {
            let mut b = t.as_bytes().to_vec();
            for _ in 0..1 + r.below(8) {
                let i = r.below(b.len());
                if let Some(c) = b.get_mut(i) {
                    *c ^= 1 << r.below(8);
                }
            }
            Some(b)
        }
        // something put first
        15 => {
            let body = t.find("<score-partwise").map_or(t, |i| &t[i..]);
            let head = match r.below(6) {
                0 => "\u{FEFF}".to_owned(),
                1 => "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE score-partwise [<!ENTITY a \"aaaaaaaaaa\"><!ENTITY b \"&a;&a;&a;&a;&a;&a;&a;&a;&a;&a;\"><!ENTITY c \"&b;&b;&b;&b;&b;&b;&b;&b;&b;&b;\"><!ENTITY d \"&c;&c;&c;&c;&c;&c;&c;&c;&c;&c;\"><!ENTITY e \"&d;&d;&d;&d;&d;&d;&d;&d;&d;&d;\"><!ENTITY f \"&e;&e;&e;&e;&e;&e;&e;&e;&e;&e;\">]>\n".to_owned(),
                2 => "<?xml version=\"1.0\" encoding=\"ISO-8859-1\"?>\n".to_owned(),
                3 => "<!DOCTYPE score-partwise [<!ENTITY x SYSTEM \"file:///etc/passwd\">]>\n".to_owned(),
                4 => "\u{FEFF}\u{FEFF}<?xml version=\"1.0\"?>".to_owned(),
                _ => "<?xml version=\"1.1\"?>\n<!-- -->\n".to_owned(),
            };
            let mut out = head.into_bytes();
            if r.chance(3) {
                // an entity used in a text
                let (a, b) = r.pick(&texts).copied().unwrap_or((0, 0));
                if b > 0 && t.find("<score-partwise").is_some_and(|i| a > i) {
                    let i = t.find("<score-partwise").unwrap_or(0);
                    let body = format!("{}&f;{}", &t[i..a], &t[b..]);
                    out.extend_from_slice(body.as_bytes());
                    return Some(out);
                }
            }
            out.extend_from_slice(body.as_bytes());
            Some(out)
        }
        // a measure's contents cleared or doubled
        _ => {
            let ms: Vec<&El> = els
                .iter()
                .filter(|e| &t[e.name.0..e.name.1] == "measure" && e.close.is_some())
                .collect();
            let m = r.pick(&ms)?;
            let c = m.close?;
            let open_end = t[m.all.0..c.0].find('>')? + m.all.0 + 1;
            if r.chance(2) {
                Some(cat(&[&t[..open_end], &t[c.0..]]))
            } else {
                let inner = &t[open_end..c.0];
                Some(cat(&[&t[..c.0], inner, &t[c.0..]]))
            }
        }
    }
}

/// The input numbered `n` of seed `seed`: its seed file and its text.
fn input(s: &Seeds, seed: u64, n: u64) -> (usize, Vec<u8>) {
    let mut r = Rng::new(seed.wrapping_mul(0x1000_0000_01B3) ^ n);
    let f = r.below(s.texts.len());
    let mut t = s.texts[f].1.as_bytes().to_vec();
    let k = 1 + r.below(4);
    for _ in 0..k {
        let txt = text::decode(&t).into_owned();
        // (a mutation that does not apply is tried again, a few times)
        for _ in 0..4 {
            if let Some(b) = mutate(&txt, s, &mut r) {
                t = b;
                break;
            }
        }
    }
    (f, t)
}

// ---- running one input ----

thread_local! {
    static LAST: RefCell<Option<(String, String)>> = const { RefCell::new(None) };
}

/// A failure: its step, its place (`file:line`) and message.
#[derive(Clone, Debug)]
struct Failure {
    step: &'static str,
    place: String,
    what: String,
}

#[derive(Debug, Default)]
struct Outcome {
    read: bool,
    failures: Vec<Failure>,
    /// Each step's time, in seconds.
    times: Vec<(&'static str, f64)>,
}

fn guarded<T>(step: &'static str, out: &mut Outcome, f: impl FnOnce() -> T) -> Option<T> {
    let start = Instant::now();
    let done = panic::catch_unwind(AssertUnwindSafe(f));
    out.times.push((step, start.elapsed().as_secs_f64()));
    match done {
        Ok(v) => Some(v),
        Err(_) => {
            let (place, what) = LAST
                .with(|l| l.borrow_mut().take())
                .unwrap_or_else(|| ("?".into(), "?".into()));
            out.failures.push(Failure { step, place, what });
            None
        }
    }
}

fn run(bytes: &[u8], laws: bool) -> Outcome {
    let mut out = Outcome::default();
    let Some(t) = guarded("decode", &mut out, || text::decode(bytes).into_owned()) else {
        return out;
    };
    let Some(r) = guarded("read", &mut out, || read::read(&t)) else {
        return out;
    };
    let Ok(mut s) = r else { return out };
    out.read = true;
    if !laws {
        return out;
    }
    if let Some(Ok(x)) = guarded("write", &mut out, || splice::write(&s)) {
        if x != t {
            out.failures.push(Failure {
                step: "R1",
                place: "R1".into(),
                what: "the file written back is not the file".into(),
            });
        }
    }
    guarded("heard", &mut out, || sound::heard(&s));
    guarded("playing_order", &mut out, || sound::playing_order(&s));
    guarded("note_trace", &mut out, || {
        if let Some(src) = s.source() {
            for p in 0..s.parts.len() {
                src.note_trace(p);
            }
        }
    });
    guarded("print", &mut out, || fmn::print(&s).is_ok());
    let parts = s.parts.len();
    guarded("check_measure", &mut out, || {
        for pi in 0..parts {
            for bi in 0..s.parts[pi].measures.len() {
                let _ = splice::check_measure(&mut s, pi, bi);
            }
        }
    });
    guarded("anew", &mut out, || {
        for pi in 0..parts {
            for bi in 0..s.parts[pi].measures.len() {
                if s.closed(pi, bi).is_none() {
                    s.set_anew(pi, bi);
                }
            }
        }
        let _ = splice::write(&s);
    });
    out
}

/// `run` on a thread of its own: `None` where it takes longer than `limit`.
fn run_bounded(bytes: Vec<u8>, laws: bool, limit: Duration) -> Option<Outcome> {
    let (tx, rx) = mpsc::channel();
    let h = std::thread::Builder::new()
        .stack_size(2 << 20)
        .spawn(move || {
            let _ = tx.send(run(&bytes, laws));
        })
        .ok()?;
    match rx.recv_timeout(limit) {
        Ok(o) => {
            let _ = h.join();
            Some(o)
        }
        // (left running: the process ends soon enough)
        Err(_) => None,
    }
}

/// `bytes` made as small as it can be while `still` holds of it: chunks of lines taken out,
/// then elements (the largest first), then chunks of characters.
fn minimise(bytes: Vec<u8>, still: &dyn Fn(&[u8]) -> bool, budget: Duration) -> Vec<u8> {
    let start = Instant::now();
    let in_time = || start.elapsed() < budget;
    let mut best = bytes;
    let chunks = |best: &mut Vec<u8>, lines: bool| {
        let mut chunk = (best.len() / 2).max(1);
        while in_time() {
            let mut i = 0;
            while i < best.len() && in_time() {
                let mut j = (i + chunk).min(best.len());
                if lines {
                    while j < best.len() && best[j - 1] != b'\n' {
                        j += 1;
                    }
                }
                let mut cand = best[..i].to_vec();
                cand.extend_from_slice(&best[j..]);
                if still(&cand) {
                    *best = cand;
                } else {
                    i = j;
                }
            }
            if chunk == 1 {
                break;
            }
            chunk /= 2;
        }
    };
    chunks(&mut best, true);
    let mut changed = true;
    while changed && in_time() {
        changed = false;
        let t = text::decode(&best).into_owned();
        let (mut els, _, _) = scan(&t);
        els.sort_by_key(|e| std::cmp::Reverse(e.all.1 - e.all.0));
        // (one pass: each element tried in the text as the pass found it, offsets kept by
        // taking the elements out from the last)
        let mut gone: Vec<(usize, usize)> = Vec::new();
        for e in els {
            if !in_time() {
                break;
            }
            if gone.iter().any(|g| g.0 < e.all.1 && e.all.0 < g.1) {
                continue;
            }
            let mut cut = gone.clone();
            cut.push(e.all);
            cut.sort();
            let mut cand = String::new();
            let mut at = 0;
            for (a, b) in &cut {
                cand.push_str(&t[at..*a]);
                at = *b;
            }
            cand.push_str(&t[at..]);
            if still(cand.as_bytes()) {
                gone = cut;
                best = cand.into_bytes();
                changed = true;
            }
        }
    }
    chunks(&mut best, false);
    best
}

fn collect(path: &Path, into: &mut Vec<PathBuf>) {
    if path.is_dir() {
        let Ok(rd) = std::fs::read_dir(path) else {
            return;
        };
        let mut kids: Vec<PathBuf> = rd.filter_map(|e| e.ok().map(|e| e.path())).collect();
        kids.sort();
        for k in kids {
            collect(&k, into);
        }
    } else if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
        if matches!(ext, "musicxml" | "xml" | "fmn") {
            into.push(path.to_owned());
        }
    }
}

fn seeds(paths: &[PathBuf]) -> Seeds {
    let mut files = Vec::new();
    for p in paths {
        collect(p, &mut files);
    }
    let mut texts = Vec::new();
    for f in &files {
        let Ok(bytes) = std::fs::read(f) else {
            continue;
        };
        let name = f.display().to_string();
        if f.extension().is_some_and(|e| e == "fmn") {
            let src = String::from_utf8_lossy(&bytes);
            let Ok((score, _)) = fmn::parse(&src) else {
                continue;
            };
            let Ok(x) = musicxml::write(&score) else {
                continue;
            };
            texts.push((format!("{name} (strict)"), x.clone()));
            texts.push((format!("{name} (foreign)"), x.replace(" id=\"P", " id=\"X")));
        } else if let Ok(t) = text::text(&bytes) {
            texts.push((name, t));
        }
    }
    let mut names = std::collections::BTreeSet::new();
    let mut snippets = Vec::new();
    let mut measures = Vec::new();
    let mut r = Rng::new(7);
    for (_, t) in &texts {
        let (els, _, _) = scan(t);
        for e in &els {
            names.insert(t[e.name.0..e.name.1].to_owned());
            let len = e.all.1 - e.all.0;
            if len < 4000 && r.chance(200) {
                snippets.push(t[e.all.0..e.all.1].to_owned());
            }
            if &t[e.name.0..e.name.1] == "measure" && len < 20_000 && r.chance(20) {
                measures.push(t[e.all.0..e.all.1].to_owned());
            }
        }
    }
    Seeds {
        texts,
        names: names.into_iter().collect(),
        snippets,
        measures,
    }
}

fn safe_name(s: &str) -> String {
    s.chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect()
}

/// A failure seen: how often, its message, its first input and that input's seed file.
type Seen = (usize, String, Vec<u8>, String);

struct Tally {
    inputs: usize,
    read: usize,
    /// (step, place) -> (count, a message, the first input, its seed file)
    failures: BTreeMap<(String, String), Seen>,
    hangs: Vec<(Vec<u8>, String)>,
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut seeds_list: Vec<u64> = vec![1];
    let mut count: u64 = 10_000;
    let mut jobs = std::thread::available_parallelism().map_or(4, |n| n.get());
    let mut ms = 2000u64;
    let mut laws = true;
    let mut one = false;
    let mut out_dir = std::env::temp_dir().join("read_fuzz");
    let mut paths = Vec::new();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let mut val = || it.next().cloned().unwrap_or_default();
        match a.as_str() {
            "--seeds" => {
                seeds_list = val()
                    .split(',')
                    .filter_map(|s| s.trim().parse().ok())
                    .collect()
            }
            "--count" => count = val().parse().unwrap_or(count),
            "--jobs" => jobs = val().parse().unwrap_or(jobs),
            "--ms" => ms = val().parse().unwrap_or(ms),
            "--out" => out_dir = PathBuf::from(val()),
            "--no-laws" => laws = false,
            "--one" => one = true,
            _ => paths.push(PathBuf::from(a)),
        }
    }
    if one {
        // (each file as it is, timed: for a failure or a hang kept)
        for p in &paths {
            let Ok(bytes) = std::fs::read(p) else {
                continue;
            };
            let start = Instant::now();
            let o = run(&bytes, laws);
            println!(
                "{}: {} in {:.2} s ({}){}",
                p.display(),
                if o.read { "read" } else { "refused" },
                start.elapsed().as_secs_f64(),
                o.times
                    .iter()
                    .map(|(s, t)| format!("{s} {t:.2}"))
                    .collect::<Vec<_>>()
                    .join(", "),
                o.failures
                    .iter()
                    .map(|f| format!("; {} at {}: {}", f.step, f.place, f.what))
                    .collect::<String>()
            );
        }
        return;
    }
    let s = Arc::new(seeds(&paths));
    if s.texts.is_empty() {
        eprintln!("read_fuzz: no seed files");
        std::process::exit(2);
    }
    let _ = std::fs::create_dir_all(&out_dir);
    panic::set_hook(Box::new(|info| {
        let at = |file: &str, line: u32| format!("{}:{line}", file.replace('\\', "/"));
        let mut place = info
            .location()
            .map(|l| at(l.file(), l.line()))
            .unwrap_or_default();
        // (where the panic is in a helper, the first caller in the crate's own code)
        let bt = std::backtrace::Backtrace::force_capture().to_string();
        let caller = bt
            .lines()
            .filter_map(|l| l.trim().strip_prefix("at "))
            .map(|l| l.replace('\\', "/"))
            .filter(|l| l.contains("fm-score/src/") || l.contains("fm-transcribe/src/"))
            .map(|l| {
                // (`file:line`, a column taken off)
                let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
                let l = match l.rsplitn(3, ':').collect::<Vec<_>>()[..] {
                    [col, line, file] if digits(col) && digits(line) => format!("{file}:{line}"),
                    _ => l.clone(),
                };
                let from = l.find("crates/").unwrap_or(0);
                l[from..].to_owned()
            })
            .find(|l| !place.starts_with(l.rsplit_once(':').map_or(l.as_str(), |x| x.0)));
        if let Some(c) = caller {
            place = format!("{place} <- {c}");
        }
        let what = info
            .payload()
            .downcast_ref::<&str>()
            .map(|s| s.to_string())
            .or_else(|| info.payload().downcast_ref::<String>().cloned())
            .unwrap_or_default();
        LAST.with(|l| *l.borrow_mut() = Some((place, what)));
    }));
    let started = Instant::now();
    let limit = Duration::from_millis(ms);
    let tally = Arc::new(Mutex::new(Tally {
        inputs: 0,
        read: 0,
        failures: BTreeMap::new(),
        hangs: Vec::new(),
    }));
    for &seed in &seeds_list {
        let next = Arc::new(AtomicUsize::new(0));
        let mut hs = Vec::new();
        for _ in 0..jobs.max(1) {
            let (s, next, tally) = (s.clone(), next.clone(), tally.clone());
            hs.push(std::thread::spawn(move || loop {
                let n = next.fetch_add(1, Ordering::Relaxed) as u64;
                if n >= count {
                    break;
                }
                let (f, bytes) = input(&s, seed, n);
                let o = run_bounded(bytes.clone(), laws, limit);
                let mut t = tally.lock().unwrap_or_else(|e| e.into_inner());
                t.inputs += 1;
                match o {
                    None => {
                        // (a candidate: tried again alone at the end, the machine not busy)
                        if t.hangs.len() < 200 {
                            t.hangs.push((bytes, s.texts[f].0.clone()));
                        }
                        if t.hangs.len() >= 200 {
                            // (the hung threads go on running: stop here)
                            next.store(usize::MAX / 2, Ordering::Relaxed);
                        }
                    }
                    Some(o) => {
                        t.read += o.read as usize;
                        for fl in o.failures {
                            let e = t
                                .failures
                                .entry((fl.step.to_string(), fl.place.clone()))
                                .or_insert_with(|| {
                                    (0, fl.what.clone(), bytes.clone(), s.texts[f].0.clone())
                                });
                            e.0 += 1;
                        }
                    }
                }
            }));
        }
        for h in hs {
            let _ = h.join();
        }
    }
    let mut t = tally.lock().unwrap_or_else(|e| e.into_inner());
    // the hangs: each input that ran out of time among the others, alone with five times the time
    let candidates = std::mem::take(&mut t.hangs);
    let mut slow = 0;
    for (bytes, from) in candidates {
        match run_bounded(bytes.clone(), laws, limit * 5) {
            None => t.hangs.push((bytes, from)),
            Some(o) => {
                slow += 1;
                t.read += o.read as usize;
            }
        }
    }
    let secs = started.elapsed().as_secs_f64();
    let r1 = t
        .failures
        .iter()
        .filter(|((s, _), _)| s == "R1")
        .map(|(_, v)| v.0)
        .sum::<usize>();
    let panics: usize = t
        .failures
        .iter()
        .filter(|((s, _), _)| s != "R1")
        .map(|(_, v)| v.0)
        .sum();
    // each failure's first input, minimised (all at once, each on a thread)
    let mut work = Vec::new();
    for ((step, place), (n, what, bytes, from)) in t.failures.iter() {
        let (step, place, bytes) = (step.clone(), place.clone(), bytes.clone());
        let file = out_dir.join(format!(
            "{}-{}.xml",
            safe_name(&step),
            safe_name(place.trim_start_matches("crates/fm-score/src/"))
        ));
        let said = format!(
            "FAIL {step} at {place}: {} ({n} inputs; first from {from}",
            what.replace(['\n', '\r'], " ")
        );
        work.push(std::thread::spawn(move || {
            let still = |b: &[u8]| -> bool {
                run_bounded(b.to_vec(), true, limit).is_some_and(|o| {
                    o.failures
                        .iter()
                        .any(|f| f.step == step && f.place == place)
                })
            };
            let small = if step == "R1" {
                bytes
            } else {
                minimise(bytes, &still, Duration::from_secs(120))
            };
            let _ = std::fs::write(&file, &small);
            format!(
                "{said}; minimised {} bytes: {})",
                small.len(),
                file.display()
            )
        }));
    }
    for w in work {
        if let Ok(line) = w.join() {
            println!("{line}");
        }
    }
    for (k, (bytes, from)) in t.hangs.iter().enumerate() {
        let file = out_dir.join(format!("hang-{k}.xml"));
        let _ = std::fs::write(&file, bytes);
        println!(
            "HANG over {ms} ms (from {from}; {} bytes: {})",
            bytes.len(),
            file.display()
        );
    }
    let seeds_said = seeds_list
        .iter()
        .map(u64::to_string)
        .collect::<Vec<_>>()
        .join(",");
    let line = format!(
        "{} inputs (seeds {seeds_said}, {} seed files), {} read, {} refused; {panics} panics at {} places, {} hangs ({slow} more only slow among the others), R1 {r1}; {secs:.0} s",
        t.inputs,
        s.texts.len(),
        t.read,
        t.inputs - t.read - t.hangs.len(),
        t.failures.keys().filter(|(s, _)| s != "R1").count(),
        t.hangs.len(),
    );
    if t.failures.is_empty() && t.hangs.is_empty() {
        println!("read_fuzz: holds: {line}");
    } else {
        println!("read_fuzz: FAILS: {line}");
        std::process::exit(1);
    }
    // (hung threads may still run)
    std::process::exit(0);
}
