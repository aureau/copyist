//! `cargo run --release -p fm-score --example ops_fuzz -- LIST [--seed N] [--seqs N] [--ops N]
//! [--jobs N] [--quiet]`: the editing operations (`fm_score::ops`) on every score named in LIST
//! (a path a line: a `.fmn`, compiled and read back from the MusicXML written for it, or a
//! MusicXML file, read), in random sequences, to show that no sequence panics and that what a
//! sequence commits holds the laws.
//!
//! For each score, `--seqs` sequences (default 4) of up to `--ops` operations (default 12), each
//! drawn from the 26 with targets that are there (a said note, mark or span; a bar and a voice
//! of the score) or are not (an id past the last, a note taken away, a bar past the end, a staff
//! the part has not), values in range and out of it, and texts that say something and that do
//! not (a staff's printed bar, cut about). Every call is under `catch_unwind`: an operation, the
//! draft's `reaches`, `loses` and `fill_words`, and the commit. After a sequence committed:
//!
//! - E (as `edit_check`): it reaches what it lists; the file spliced differs from the file only
//!   inside the measures listed, and reads back as the edited score (but for forced accidentals
//!   and beam groups left said where the rule now gives them);
//! - U: the operations undone (each one's inverse, in reverse order, in a draft of its own) and
//!   committed hold E again; and where nothing was lost either way and the score says what it
//!   said before, the file is the file again, byte for byte (a score whose measures written
//!   anew are not its file's bytes, as a foreign file's, is checked to read back as before).
//!
//! The draws are a xorshift seeded by `--seed` and the file's name: a run is the same run again.
//! A failure is said with its seed, its file and its operations, cut down to those it needs.
//! The last line: `ops_fuzz: holds ...` or `ops_fuzz: FAILS ...`. `tools/same/ops_fuzz.py` runs a
//! short fixed run.

use fm_score::fmn;
use fm_score::model::*;
use fm_score::musicxml::{self, read, source::Source, splice};
use fm_score::ops::{End, Grace, MarkKind, New, NewSpan, Op, Place, Size, StaffRef};
use fm_score::said;
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::Instant;

/// A xorshift64*.
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Rng {
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn below(&mut self, n: usize) -> usize {
        if n == 0 {
            0
        } else {
            (self.next() % n as u64) as usize
        }
    }
    fn chance(&mut self, percent: u64) -> bool {
        self.next() % 100 < percent
    }
    fn pick<T: Clone>(&mut self, xs: &[T]) -> Option<T> {
        if xs.is_empty() {
            None
        } else {
            Some(xs[self.below(xs.len())].clone())
        }
    }
}

fn fnv(s: &str) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in s.bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x100_0000_01b3);
    }
    h
}

thread_local! {
    /// The last panic's words and place, on this thread.
    static PANIC: RefCell<String> = const { RefCell::new(String::new()) };
}

fn last_panic() -> String {
    PANIC.with(|p| p.borrow().clone())
}

/// A call under `catch_unwind`: its value, or the panic's words and place.
fn guarded<T>(f: impl FnOnce() -> T) -> Result<T, String> {
    catch_unwind(AssertUnwindSafe(f)).map_err(|_| last_panic())
}

/// What the score holds that an operation can name, as it stands.
struct Names {
    notes: Vec<EventId>,
    marks: Vec<MarkId>,
    spans: Vec<SpanId>,
    arena: usize,
    bars: usize,
    parts: Vec<(String, u8)>,
}

fn names(s: &Score) -> Names {
    let mut notes = Vec::new();
    let mut marks = Vec::new();
    for p in &s.parts {
        for m in &p.measures {
            for items in m.voices.values() {
                for it in items {
                    match it {
                        Item::Note(n) => notes.push(*n),
                        Item::Dir(d) => marks.push(d.id),
                    }
                }
            }
        }
    }
    Names {
        notes,
        marks,
        spans: s.spans.with_ids().map(|(i, _)| i).collect(),
        arena: s.notes.len(),
        bars: s.bars.len(),
        parts: s.parts.iter().map(|p| (p.id.clone(), p.staves)).collect(),
    }
}

const MARK_WORDS: [&str; 22] = [
    ".",
    ">",
    "_",
    "^",
    "fermata",
    "tr",
    "turn",
    "mordent",
    "arp",
    "string2",
    "!",
    "",
    "zzz",
    "-",
    "\"",
    "tr~",
    "gliss",
    "1",
    "fermata:short",
    "breath",
    "stopped",
    "trem3",
];
const TEXTS: [&str; 14] = [
    "la", "lo", "", "ser_", "a-", "\"", " ", "_", "*", "x y", "mf", "cresc.", "A", "l'a",
];
const BASES: [u32; 14] = [1, 2, 4, 8, 16, 32, 64, 128, 256, 3, 0, 1_000_002, 4, 8];
const TOKENS: [&str; 26] = [
    "(",
    ")",
    "~",
    "\\<",
    "\\>",
    "\\!",
    "r4",
    "c4/8",
    "-.",
    "_",
    "*",
    "la",
    "\\8va",
    "\\loco",
    "s4",
    "[",
    "]",
    "{3/2",
    "}",
    ":",
    "~~",
    "\\--",
    "_\"x\"--",
    "R",
    "<c4 e4>/4",
    "-tr",
];

impl Names {
    fn note(&self, r: &mut Rng) -> EventId {
        match r.below(20) {
            0 => self.arena + r.below(3),
            1 => r.below(self.arena.max(1)),
            2 => usize::MAX - r.below(2),
            _ => r.pick(&self.notes).unwrap_or(0),
        }
    }
    fn mark(&self, r: &mut Rng) -> MarkId {
        match r.below(10) {
            0 => MarkId(r.next() as u32),
            1 => MarkId(r.below(64) as u32),
            _ => r.pick(&self.marks).unwrap_or(MarkId(0)),
        }
    }
    fn span(&self, r: &mut Rng) -> SpanId {
        match r.below(10) {
            0 => SpanId(r.next() as u32),
            1 => SpanId(r.below(64) as u32),
            _ => r.pick(&self.spans).unwrap_or(SpanId(0)),
        }
    }
    fn bar(&self, r: &mut Rng) -> usize {
        match r.below(20) {
            0 => self.bars + r.below(3),
            1 => usize::MAX,
            _ => r.below(self.bars.max(1)),
        }
    }
    fn voice(&self, r: &mut Rng) -> VoiceKey {
        let (part, staves) = r.pick(&self.parts).unwrap_or(("P1".into(), 1));
        let part = if r.chance(3) { "nope".into() } else { part };
        let staff = if r.chance(5) {
            r.below(usize::from(staves) + 3) as u8
        } else {
            1 + r.below(usize::from(staves.max(1))) as u8
        };
        let voice = if r.chance(5) {
            r.below(7) as u8
        } else {
            1 + r.below(2) as u8
        };
        (part, staff, voice)
    }
    fn place(&self, r: &mut Rng) -> Place {
        match r.below(4) {
            0 => Place::Before(self.note(r)),
            1 => Place::After(self.note(r)),
            2 => Place::Start {
                bar: self.bar(r),
                voice: self.voice(r),
            },
            _ => Place::End {
                bar: self.bar(r),
                voice: self.voice(r),
            },
        }
    }
    fn anchor(&self, s: &Score, r: &mut Rng) -> Anchor {
        match r.below(10) {
            0 => Anchor::Mark(self.mark(r)),
            1 => {
                let n = self.note(r);
                let key = match s.notes.get(n).map(|e| &e.kind) {
                    Some(Kind::Pitches(ps)) if !ps.is_empty() => ps[r.below(ps.len())].key(),
                    _ => ('C', 0, 4),
                };
                Anchor::Pitch(n, key)
            }
            _ => Anchor::Note(self.note(r)),
        }
    }
}

fn pitch(r: &mut Rng) -> Pitch {
    let wild = r.chance(10);
    Pitch {
        step: if wild {
            ['C', 'H', 'c', 'Z'][r.below(4)]
        } else {
            ['C', 'D', 'E', 'F', 'G', 'A', 'B'][r.below(7)]
        },
        alter: if wild {
            r.below(9) as i8 - 4
        } else {
            r.below(3) as i8 - 1
        },
        octave: if wild {
            r.below(14) as i8 - 2
        } else {
            3 + r.below(3) as i8
        },
        force: None,
        bracket: false,
        tie: wild && r.chance(30),
        held: false,
        respelt: false,
        to_grace: false,
        tie_open: false,
        tie_end: false,
        drawn: PitchDrawn::default(),
    }
}

fn text(r: &mut Rng) -> String {
    if r.chance(5) {
        "é\u{301}ü\u{0}x".into()
    } else {
        TEXTS[r.below(TEXTS.len())].into()
    }
}

/// A staff's printed bar, cut about (or not).
fn fmn_text(s: &Score, nm: &Names, r: &mut Rng, bar: usize, part: &str, staff: u8) -> String {
    let printed = if bar < s.bars.len() && s.parts.iter().any(|p| p.id == part) {
        guarded(|| fmn::print_staff(s, bar, part, staff))
            .ok()
            .and_then(Result::ok)
            .unwrap_or_default()
    } else {
        String::new()
    };
    if r.chance(40) {
        return printed;
    }
    if r.chance(5) {
        return String::new();
    }
    if r.chance(5) {
        let b = r.below(nm.bars.max(1));
        return guarded(|| fmn::print_staff(s, b, part, staff))
            .ok()
            .and_then(Result::ok)
            .unwrap_or_default();
    }
    let mut lines: Vec<Vec<String>> = printed
        .lines()
        .map(|l| l.split(' ').map(str::to_owned).collect())
        .collect();
    if lines.is_empty() {
        lines.push(vec![format!("{part}.{staff}/1:"), "c4/4".into()]);
    }
    for _ in 0..1 + r.below(3) {
        let li = r.below(lines.len());
        let l = &mut lines[li];
        if l.len() < 2 {
            l.push(TOKENS[r.below(TOKENS.len())].into());
            continue;
        }
        let i = 1 + r.below(l.len() - 1);
        match r.below(6) {
            0 => {
                l.remove(i);
            }
            1 => {
                let t = l[i].clone();
                l.insert(i, t);
            }
            2 => {
                let j = 1 + r.below(l.len() - 1);
                l.swap(i, j);
            }
            3 => l.insert(i, TOKENS[r.below(TOKENS.len())].into()),
            4 => {
                let t = &mut l[i];
                if !t.is_empty() {
                    let k = r.below(t.len());
                    if t.is_char_boundary(k) && t.is_char_boundary(k + 1) {
                        t.remove(k);
                    }
                }
            }
            _ => {
                let t = TOKENS[r.below(TOKENS.len())];
                l[i].push_str(t);
            }
        }
    }
    let mut out = String::new();
    for l in lines {
        out.push_str(&l.join(" "));
        out.push('\n');
    }
    out
}

/// The operations (by their place in [`draw`]) that leave every bar's time as it was: a
/// sequence of these alone mostly commits.
const KEEP_FILL: [usize; 14] = [2, 3, 4, 7, 12, 14, 15, 16, 17, 18, 19, 20, 21, 22];

/// A random operation on the draft `s`: any of the 26, or (`keep`) one that keeps the fill.
fn draw(s: &Score, r: &mut Rng, keep: bool) -> Op {
    let nm = names(s);
    let small = |r: &mut Rng| -> i32 {
        match r.below(12) {
            0 => i32::MAX,
            1 => i32::MIN,
            2 => r.below(200) as i32 - 100,
            _ => r.below(7) as i32 - 3,
        }
    };
    let small8 = |r: &mut Rng| -> i8 {
        match r.below(12) {
            0 => i8::MAX,
            1 => i8::MIN,
            _ => r.below(5) as i8 - 2,
        }
    };
    let index = |r: &mut Rng| -> Option<u8> {
        match r.below(4) {
            0 => Some(r.below(4) as u8),
            1 if r.chance(20) => Some(u8::MAX),
            _ => None,
        }
    };
    let which = if keep {
        match r.below(KEEP_FILL.len() + 2) {
            // (a direction, or a staff's bar given as it is printed)
            k if k == KEEP_FILL.len() => 23,
            k if k > KEEP_FILL.len() => 25,
            k => KEEP_FILL[k],
        }
    } else {
        r.below(26)
    };
    match which {
        0 => Op::SetValue {
            ev: nm.note(r),
            base: BASES[r.below(BASES.len())],
        },
        1 => Op::ToggleDot { ev: nm.note(r) },
        2 => Op::Step {
            ev: nm.note(r),
            note: index(r),
            by: small(r),
        },
        3 => Op::Alter {
            ev: nm.note(r),
            note: index(r),
            by: small8(r),
        },
        4 => Op::Octave {
            ev: nm.note(r),
            by: small8(r),
        },
        5 => {
            let kind = match r.below(5) {
                0 => Kind::Rest,
                1 => Kind::BarRest,
                2 => Kind::Space,
                3 if r.chance(10) => Kind::Pitches(Vec::new()),
                _ => Kind::Pitches((0..1 + r.below(2)).map(|_| pitch(r)).collect()),
            };
            Op::Insert {
                at: nm.place(r),
                what: New {
                    kind,
                    base: BASES[r.below(BASES.len())],
                    dots: if r.chance(10) { r.below(4) as u32 } else { 0 },
                },
            }
        }
        6 => Op::Delete { ev: nm.note(r) },
        7 => Op::AddNote {
            ev: nm.note(r),
            pitch: pitch(r),
        },
        8 => Op::RemoveNote {
            ev: nm.note(r),
            note: r.below(4) as u8,
        },
        9 => {
            let first = nm.note(r);
            // (mostly a note or two on from the first, in its line)
            let last = match r.below(3) {
                0 => nm.note(r),
                _ => {
                    let at = nm.notes.iter().position(|&n| n == first).unwrap_or(0);
                    nm.notes
                        .get(at + r.below(4))
                        .copied()
                        .unwrap_or_else(|| nm.note(r))
                }
            };
            let ratio = match r.below(8) {
                0 => (r.below(70) as u32, r.below(70) as u32),
                1 => (2, 3),
                2 => (5, 4),
                _ => (3, 2),
            };
            Op::Tuplet { first, last, ratio }
        }
        10 => Op::Untuplet { ev: nm.note(r) },
        11 => Op::ToVoice {
            ev: nm.note(r),
            voice: {
                let v = nm.voice(r);
                (v.1, v.2)
            },
        },
        12 => Op::OnStaff {
            ev: nm.note(r),
            staff: if r.chance(30) {
                None
            } else {
                Some(r.below(4) as u8)
            },
        },
        13 => Op::SetGrace {
            ev: nm.note(r),
            grace: if r.chance(40) {
                None
            } else {
                Some(Grace {
                    slashed: r.chance(50),
                })
            },
        },
        14 => Op::SetSize {
            ev: nm.note(r),
            size: [Size::Full, Size::Cue, Size::Silent][r.below(3)],
        },
        15 => Op::Tie {
            ev: nm.note(r),
            note: index(r),
            on: r.chance(70),
        },
        16 => {
            let kind = match r.below(8) {
                0 => NewSpan::Slur,
                1 => NewSpan::Crescendo,
                2 => NewSpan::Diminuendo,
                3 => NewSpan::Dashes {
                    text: text(r),
                    above: r.chance(50),
                },
                4 => NewSpan::Ottava([1, 2, -1, -2, 0, 3, i8::MIN][r.below(7)]),
                5 => NewSpan::TrillLine,
                6 => NewSpan::Glissando,
                _ => NewSpan::Slur,
            };
            let from = nm.anchor(s, r);
            // (mostly a note a little after the first)
            let to = match (&from, r.below(3)) {
                (Anchor::Note(f), 0 | 1) => {
                    let at = nm.notes.iter().position(|n| n == f).unwrap_or(0);
                    nm.notes
                        .get(at + r.below(6))
                        .map_or_else(|| nm.anchor(s, r), |&n| Anchor::Note(n))
                }
                _ => nm.anchor(s, r),
            };
            Op::AddSpan { kind, from, to }
        }
        17 => Op::MoveEnd {
            span: nm.span(r),
            which: if r.chance(50) { End::Start } else { End::Stop },
            to: nm.anchor(s, r),
        },
        18 => Op::RemoveSpan { span: nm.span(r) },
        19 => Op::Mark {
            ev: nm.note(r),
            mark: MarkKind(MARK_WORDS[r.below(MARK_WORDS.len())].into()),
            on: r.chance(60),
        },
        20 => Op::SetSyllable {
            ev: nm.note(r),
            verse: [1, 1, 1, 2, 0, 3, u32::MAX][r.below(7)],
            text: text(r),
        },
        21 => Op::JoinSyllable {
            ev: nm.note(r),
            verse: [1, 1, 2, 0][r.below(4)],
            continues: r.chance(50),
            extends: r.chance(50),
        },
        22 => Op::SetWords {
            dir: nm.mark(r),
            text: text(r),
        },
        23 => {
            let dir = match r.below(12) {
                0 => DirKind::Dynamic(["p", "mf", "ff", "zz", ""][r.below(5)].into()),
                1 => DirKind::Words {
                    text: text(r),
                    above: r.chance(50),
                    dashes: r.chance(10),
                },
                2 => DirKind::Rehearsal(text(r)),
                3 => DirKind::Harmony(["C", "Am7", "", "N.C.", "H"][r.below(5)].into()),
                4 => DirKind::Tempo(text(r), None),
                5 => DirKind::Pedal(["start", "stop", "change", "x"][r.below(4)]),
                6 => DirKind::Wedge("crescendo", 1),
                7 => DirKind::Octave(1),
                8 => DirKind::Symbol("keyboardPedalDot".into()),
                9 => DirKind::Figures(vec!["6".into()]),
                10 => DirKind::DashesStop,
                _ => DirKind::Dynamic("p".into()),
            };
            Op::AddDirection {
                at: nm.place(r),
                dir,
            }
        }
        24 => Op::RemoveDirection { dir: nm.mark(r) },
        _ => {
            let (part, staff, _) = nm.voice(r);
            let bar = nm.bar(r);
            let fmn = if keep {
                guarded(|| fmn::print_staff(s, bar, &part, staff))
                    .ok()
                    .and_then(Result::ok)
                    .unwrap_or_default()
            } else {
                fmn_text(s, &nm, r, bar, &part, staff)
            };
            Op::ReplaceVoices {
                bar,
                staff: StaffRef { part, staff },
                fmn,
            }
        }
    }
}

/// An operation's undoing, as far as one is known: worked out from the draft before it (`b`),
/// after it (`a`) and what it made.
fn inverse(op: &Op, b: &Score, a: &Score, made: &fm_score::ops::Applied) -> Option<Vec<Op>> {
    let ev_of = |n: EventId| b.notes.get(n);
    Some(match op {
        Op::SetValue { ev, .. } => {
            let e = ev_of(*ev)?;
            vec![Op::SetValue {
                ev: *ev,
                base: e.base,
            }]
        }
        Op::ToggleDot { ev } => {
            if ev_of(*ev)?.dots > 1 {
                return None;
            }
            vec![Op::ToggleDot { ev: *ev }]
        }
        Op::Step { ev, note, by } => vec![Op::Step {
            ev: *ev,
            note: *note,
            by: by.checked_neg()?,
        }],
        Op::Alter { ev, note, by } => vec![Op::Alter {
            ev: *ev,
            note: *note,
            by: by.checked_neg()?,
        }],
        Op::Octave { ev, by } => vec![Op::Octave {
            ev: *ev,
            by: by.checked_neg()?,
        }],
        Op::Insert { .. } => vec![Op::Delete { ev: made.event? }],
        Op::AddNote { ev, .. } => {
            let Kind::Pitches(ps) = &a.notes.get(*ev)?.kind else {
                return None;
            };
            if !matches!(b.notes.get(*ev)?.kind, Kind::Pitches(_)) {
                return None;
            }
            vec![Op::RemoveNote {
                ev: *ev,
                note: u8::try_from(ps.len().checked_sub(1)?).ok()?,
            }]
        }
        Op::Tuplet { first, .. } => vec![Op::Untuplet { ev: *first }],
        Op::OnStaff { ev, .. } => vec![Op::OnStaff {
            ev: *ev,
            staff: ev_of(*ev)?.on_staff,
        }],
        Op::SetGrace { ev, .. } => {
            let e = ev_of(*ev)?;
            vec![Op::SetGrace {
                ev: *ev,
                grace: e.grace.map(|slashed| Grace { slashed }),
            }]
        }
        Op::SetSize { ev, .. } => {
            let e = ev_of(*ev)?;
            let size = match (e.cue, e.silent) {
                (false, false) => Size::Full,
                (true, false) => Size::Cue,
                (false, true) => Size::Silent,
                _ => return None,
            };
            vec![Op::SetSize { ev: *ev, size }]
        }
        Op::Tie { ev, on: true, .. } => {
            let (Kind::Pitches(p0), Kind::Pitches(p1)) =
                (&b.notes.get(*ev)?.kind, &a.notes.get(*ev)?.kind)
            else {
                return None;
            };
            p0.iter()
                .zip(p1)
                .enumerate()
                .filter(|(_, (x, y))| !x.tie && y.tie)
                .map(|(i, _)| Op::Tie {
                    ev: *ev,
                    note: u8::try_from(i).ok(),
                    on: false,
                })
                .collect()
        }
        Op::Mark { ev, mark, on } => {
            let (x, y) = (
                &b.notes.get(*ev)?.articulations,
                &a.notes.get(*ev)?.articulations,
            );
            if x == y {
                return Some(Vec::new());
            }
            // (on puts it last; off takes it from where it is: put back last, it is the same
            // only where it was last)
            let undoable = if *on {
                y.len() == x.len() + 1 && y.starts_with(x)
            } else {
                x.len() == y.len() + 1 && x.starts_with(y)
            };
            if !undoable {
                return None;
            }
            vec![Op::Mark {
                ev: *ev,
                mark: mark.clone(),
                on: !on,
            }]
        }
        Op::SetSyllable { ev, verse, .. } => {
            let was = b.notes.get(*ev)?.lyrics.get(verse);
            vec![Op::SetSyllable {
                ev: *ev,
                verse: *verse,
                text: was.map_or(String::new(), |s| s.text.clone()),
            }]
        }
        Op::JoinSyllable { ev, verse, .. } => {
            let was = b.notes.get(*ev)?.lyrics.get(verse)?;
            vec![Op::JoinSyllable {
                ev: *ev,
                verse: *verse,
                continues: was.continues,
                extends: was.extend,
            }]
        }
        Op::SetWords { dir, .. } => {
            let mut text = None;
            for p in &b.parts {
                for m in &p.measures {
                    for items in m.voices.values() {
                        for it in items {
                            if let Item::Dir(d) = it {
                                if d.id == *dir {
                                    text = match &d.kind {
                                        DirKind::Words { text, .. }
                                        | DirKind::Rehearsal(text)
                                        | DirKind::Harmony(text)
                                        | DirKind::Dynamic(text)
                                        | DirKind::Tempo(text, _) => Some(text.clone()),
                                        _ => None,
                                    };
                                }
                            }
                        }
                    }
                }
            }
            vec![Op::SetWords {
                dir: *dir,
                text: text?,
            }]
        }
        Op::AddSpan { .. } => vec![Op::RemoveSpan { span: made.span? }],
        Op::AddDirection { .. } => vec![Op::RemoveDirection { dir: made.mark? }],
        Op::MoveEnd { span, which, .. } => {
            let sp = b.spans.get(*span)?;
            let to = match which {
                End::Start => sp.start.clone(),
                End::Stop => sp.end.clone()?,
            };
            // (a mark's end moves back to its note: the note it stood before or after)
            let Anchor::Note(_) = to else { return None };
            vec![Op::MoveEnd {
                span: *span,
                which: *which,
                to,
            }]
        }
        Op::ToVoice { ev, .. } => {
            let line = |s: &Score| {
                s.parts.iter().find_map(|p| {
                    p.measures.iter().find_map(|m| {
                        m.voices
                            .iter()
                            .find(|(_, items)| {
                                items
                                    .iter()
                                    .any(|it| matches!(it, Item::Note(n) if n == ev))
                            })
                            .map(|(l, _)| *l)
                    })
                })
            };
            vec![Op::ToVoice {
                ev: *ev,
                voice: line(b)?,
            }]
        }
        Op::ReplaceVoices { bar, staff, .. } => {
            let fmn = fmn::print_staff(b, *bar, &staff.part, staff.staff).ok()?;
            vec![Op::ReplaceVoices {
                bar: *bar,
                staff: staff.clone(),
                fmn,
            }]
        }
        Op::Tie { on: false, .. }
        | Op::Delete { .. }
        | Op::RemoveNote { .. }
        | Op::Untuplet { .. }
        | Op::RemoveSpan { .. }
        | Op::RemoveDirection { .. } => return None,
    })
}

/// Where two texts first differ.
fn first_difference(a: &str, b: &str) -> String {
    let (mut la, mut lb) = (a.lines(), b.lines());
    let mut i = 1;
    loop {
        match (la.next(), lb.next()) {
            (Some(x), Some(y)) if x == y => i += 1,
            (None, None) => return "(the same lines)".into(),
            (x, y) => {
                let cut =
                    |s: Option<&str>| -> String { s.unwrap_or("").chars().take(100).collect() };
                return format!("line {i}: {:?} against {:?}", cut(x), cut(y));
            }
        }
    }
}

/// Whether two said layers differ only by forced accidentals or beam groups by hand, and write
/// the same file (as `edit_check`'s `hints_alone`).
fn hints_alone(a: &Score, b: &Score) -> bool {
    let (da, db) = (said::dump(a), said::dump(b));
    let (la, lb): (Vec<&str>, Vec<&str>) = (da.lines().collect(), db.lines().collect());
    if la.len() != lb.len() {
        return false;
    }
    let unbeamed = |l: &str| -> String {
        l.split(' ')
            .filter(|w| !w.starts_with("beam="))
            .collect::<Vec<_>>()
            .join(" ")
    };
    for (x, y) in la.iter().zip(&lb) {
        if x != y && x.replace('?', "") != y.replace('?', "") && unbeamed(x) != unbeamed(y) {
            return false;
        }
    }
    matches!(
        (splice::write_anew(a), splice::write_anew(b)),
        (Ok(x), Ok(y)) if x == y
    )
}

/// A file with each span's number taken out (not a beam's, a lyric's, a measure's or an
/// ending's).
fn unnumbered(x: &str) -> String {
    let mut out = String::with_capacity(x.len());
    let mut rest = x;
    while let Some(i) = rest.find(" number=\"") {
        let (head, tail) = rest.split_at(i);
        let tag = head
            .rfind('<')
            .map_or("", |k| head[k + 1..].split([' ', '>']).next().unwrap_or(""));
        out.push_str(head);
        let end = tail[9..].find('"').map_or(tail.len(), |k| 9 + k + 1);
        if matches!(tag, "beam" | "lyric" | "measure" | "ending") {
            out.push_str(&tail[..end]);
        }
        rest = &tail[end..];
    }
    out.push_str(rest);
    out
}

/// Where the law E fails for a score read from the compiler's own file for a reason outside
/// the operations, which: `known-reader` (the file spliced is what the compiler writes for the
/// score's printed text, and the reader does not read that back as compiled), or
/// `known-numbers` (it is that file but for the numbers of spans the edit kept from the file
/// and numbered among them, which the strict reader does not take: the foreign reader reads it).
fn outside_ops(s: &Score, y: &str) -> Option<&'static str> {
    let text = fmn::print(s).ok()?;
    let (c, _) = fmn::parse(&text).ok()?;
    // (a hairpin's number is said: the file's, kept; the order of spans on one note is the
    // order they were paired in)
    let wedges = |s: &Score| -> String {
        said::dump(s)
            .split("Wedge(")
            .map(|piece| match piece.split_once(", ") {
                Some((way, rest)) if rest.starts_with(|c: char| c.is_ascii_digit()) => {
                    let rest = rest.trim_start_matches(|c: char| c.is_ascii_digit());
                    format!("{way}, N{rest}")
                }
                _ => piece.to_owned(),
            })
            .collect::<Vec<_>>()
            .join("Wedge(")
            // (and the order of spans that start or end on one note)
            .split(" (#")
            .map(|piece| match piece.split_once(" there)") {
                Some((k, rest)) if k.chars().all(|c| c.is_ascii_digit()) => rest,
                _ => piece,
            })
            .collect::<String>()
    };
    // (and the spans in the order paired)
    let wedges = |s: &Score| -> String {
        let text = wedges(s);
        let (mut spans, rest): (Vec<&str>, Vec<&str>) =
            text.lines().partition(|l| l.starts_with("span "));
        spans.sort_unstable();
        format!("{}\n{}", rest.join("\n"), spans.join("\n"))
    };
    if said::dump(&c) != said::dump(s) && wedges(&c) != wedges(s) {
        return None;
    }
    let xc = musicxml::write(&c).ok()?;
    if xc == y {
        let r = read::read(&xc).ok()?;
        return (said::dump(&r) != said::dump(&c)).then_some("known-reader");
    }
    (unnumbered(&xc) == unnumbered(y)).then_some("known-numbers")
}

/// The law E on a committed score `s` (from the file `x`, listing `listed`); `own`: the file is
/// the compiler's. Its failure: (kind, words).
fn law_e(x: &str, s: &Score, listed: &[usize], inp: &Input) -> Result<(), (String, String)> {
    law_e_words(x, s, listed, inp).map_err(|w| match w {
        (Some(k), w) => (k.to_owned(), w),
        (None, w) => ("law-e".to_owned(), w),
    })
}

fn law_e_words(
    x: &str,
    s: &Score,
    listed: &[usize],
    inp: &Input,
) -> Result<(), (Option<&'static str>, String)> {
    let plain = |w: String| (None, w);
    law_e_bytes(x, s, listed).map_err(plain)?;
    let y = splice::write(s).map_err(|e| plain(format!("splice: {e}")))?;
    let again = read::read(&y).map_err(|e| plain(format!("spliced file unread: {e}")))?;
    if said::dump(&again) != said::dump(s) && !hints_alone(&again, s) {
        let known = if inp.own {
            outside_ops(s, &y)
        } else if !inp.anew_reads {
            Some("known-foreign")
        } else {
            // (the reader of a foreign file reads the measures written anew among the file's
            // own by its rules for foreign files: a law of the reader, not the operations')
            Some("known-foreign-mixed")
        };
        return Err((
            known,
            format!(
                "read back otherwise: {}",
                first_difference(&said::dump(&again), &said::dump(s))
            ),
        ));
    }
    Ok(())
}

/// The first half of the law E: the file spliced is `x` but inside the measures listed.
fn law_e_bytes(x: &str, s: &Score, listed: &[usize]) -> Result<(), String> {
    let y = splice::write(s).map_err(|e| format!("splice: {e}"))?;
    let sx = Source::scan(x).map_err(|e| format!("scan: {e}"))?;
    let sy = Source::scan(&y).map_err(|e| format!("scan spliced: {e}"))?;
    let mut pieces: Vec<(std::ops::Range<u32>, &str)> = Vec::new();
    for p in 0..s.parts.len() {
        for &b in listed {
            let r = sx
                .measure_range(p, b)
                .ok_or("a listed measure is not in the file")?;
            let piece = sy
                .measure(p, b)
                .ok_or("a listed measure is not in the spliced file")?;
            pieces.push((r, piece));
        }
    }
    pieces.sort_by_key(|(r, _)| r.start);
    let mut made = String::new();
    let mut at = 0usize;
    for (r, piece) in pieces {
        made.push_str(x.get(at..r.start as usize).ok_or("measures overlap")?);
        made.push_str(piece);
        at = r.end as usize;
    }
    made.push_str(x.get(at..).ok_or("measures overlap")?);
    if made != y {
        return Err(format!(
            "differs outside the measures listed {listed:?}: {}",
            first_difference(&y, &made)
        ));
    }
    Ok(())
}

/// A score to edit: the file and what was read from it, and whether its measures written anew
/// are its bytes.
struct Input {
    x: String,
    s: Score,
    own: bool,
    /// The score written anew in full reads back as itself (a foreign file's may not: the
    /// reader of a foreign file is not the writer's inverse).
    anew_reads: bool,
}

fn load(path: &str) -> Result<Option<Input>, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("reading: {e}"))?;
    let x = if path.ends_with(".fmn") {
        let Ok((doc, _)) = fmn::parse(&text) else {
            return Ok(None);
        };
        let Ok(x) = musicxml::write(&doc) else {
            return Ok(None);
        };
        x
    } else {
        text
    };
    let Ok(s) = read::read(&x) else {
        return Ok(None);
    };
    let anew = splice::write_anew(&s);
    let own = matches!(&anew, Ok(y) if *y == x);
    let anew_reads = match &anew {
        Ok(y) => match read::read(y) {
            Ok(r) => said::dump(&r) == said::dump(&s) || hints_alone(&r, &s),
            Err(_) => false,
        },
        Err(_) => false,
    };
    Ok(Some(Input {
        x,
        s,
        own,
        anew_reads,
    }))
}

/// One step of a sequence: the operation, and its undoing where it was done and one is known
/// (`Some(None)`: done, with no undoing known).
#[derive(Clone)]
struct Step {
    op: Op,
    undo: Option<Option<Vec<Op>>>,
}

/// How a sequence ended.
#[derive(Default)]
struct Run {
    applied: usize,
    refused: usize,
    committed: bool,
    undone: bool,
    bytes: bool,
    /// (kind, where): what failed, and the words.
    fail: Option<(String, String)>,
}

/// A sequence run on a copy of the score: `ops` drawn as it goes (`steps` empty) or given.
fn run(
    inp: &Input,
    r: &mut Rng,
    n_ops: usize,
    keep: bool,
    given: Option<&[Step]>,
) -> (Vec<Step>, Run) {
    let mut out = Run::default();
    let mut steps: Vec<Step> = Vec::new();
    let mut t = inp.s.clone();
    let mut e = t.edit();
    let count = given.map_or(n_ops, <[Step]>::len);
    for k in 0..count {
        let op = match given {
            Some(g) => g[k].op.clone(),
            None => match guarded(|| draw(e.score(), r, keep)) {
                Ok(op) => op,
                Err(w) => {
                    out.fail = Some(("fuzzer".into(), w));
                    return (steps, out);
                }
            },
        };
        let before = e.score().clone();
        match guarded(|| e.apply(op.clone())) {
            Err(w) => {
                steps.push(Step { op, undo: None });
                out.fail = Some(("panic-apply".into(), w));
                return (steps, out);
            }
            Ok(Err(_)) => {
                out.refused += 1;
                steps.push(Step { op, undo: None });
            }
            Ok(Ok(made)) => {
                out.applied += 1;
                let undo = match given {
                    Some(g) => g[k].undo.clone().unwrap_or(None),
                    None => guarded(|| inverse(&op, &before, e.score(), &made))
                        .ok()
                        .flatten(),
                };
                steps.push(Step {
                    op,
                    undo: Some(undo),
                });
            }
        }
        if given.is_none() && r.chance(10) {
            let bar = r.below(before.bars.len() + 1);
            let q = guarded(|| (e.reaches(), e.loses(), e.fill_words(bar)));
            if let Err(w) = q {
                out.fail = Some(("panic-query".into(), w));
                return (steps, out);
            }
        }
    }
    let q = guarded(|| (e.reaches(), e.loses()));
    let (reaches, lost) = match q {
        Ok(v) => v,
        Err(w) => {
            out.fail = Some(("panic-query".into(), w));
            return (steps, out);
        }
    };
    let listed = match guarded(|| e.commit()) {
        Err(w) => {
            out.fail = Some(("panic-commit".into(), w));
            return (steps, out);
        }
        Ok(Err(_)) => return (steps, out),
        Ok(Ok(l)) => l,
    };
    out.committed = true;
    // N: a draft in which nothing was done changes nothing
    if out.applied == 0 && said::dump(&t) != said::dump(&inp.s) {
        out.fail = Some((
            "law-n".into(),
            format!(
                "nothing done, and committed it says otherwise: {}",
                first_difference(&said::dump(&t), &said::dump(&inp.s))
            ),
        ));
        return (steps, out);
    }
    if reaches != listed {
        out.fail = Some((
            "law-reaches".into(),
            format!("reaches {reaches:?} but lists {listed:?}"),
        ));
        return (steps, out);
    }
    match guarded(|| law_e(&inp.x, &t, &listed, inp)) {
        Err(w) => {
            out.fail = Some(("panic-law".into(), w));
            return (steps, out);
        }
        Ok(Err(kw)) => {
            out.fail = Some(kw);
            return (steps, out);
        }
        Ok(Ok(())) => {}
    }
    // U: undone, in a draft of its own
    let mut undo: Vec<Op> = Vec::new();
    for st in steps.iter().rev() {
        match &st.undo {
            None => {}
            Some(None) => return (steps, out),
            Some(Some(ops)) => undo.extend(ops.iter().rev().cloned()),
        }
    }
    let mut u = t.clone();
    let mut e = u.edit();
    for op in undo {
        match guarded(|| e.apply(op.clone())) {
            Err(w) => {
                out.fail = Some(("panic-apply-undo".into(), format!("{w} ({op:?})")));
                return (steps, out);
            }
            Ok(Err(_)) => return (steps, out),
            Ok(Ok(_)) => {}
        }
    }
    let Ok((reaches, lost_undo)) = guarded(|| (e.reaches(), e.loses())) else {
        out.fail = Some(("panic-query-undo".into(), last_panic()));
        return (steps, out);
    };
    let Ok(x_t) = splice::write(&t) else {
        out.fail = Some(("law-e".into(), "the edited score does not splice".into()));
        return (steps, out);
    };
    let listed = match guarded(|| e.commit()) {
        Err(w) => {
            out.fail = Some(("panic-commit-undo".into(), w));
            return (steps, out);
        }
        Ok(Err(_)) => return (steps, out),
        Ok(Ok(l)) => l,
    };
    out.undone = true;
    // (against the file edited, the undoing changes what it reaches: those it lists are
    // written anew, the others are their file's bytes again)
    let _ = listed;
    match guarded(|| law_e(&x_t, &u, &reaches, inp)) {
        Err(w) => {
            out.fail = Some(("panic-law-undo".into(), w));
            return (steps, out);
        }
        Ok(Err((k, w))) => {
            out.fail = Some((format!("{k}-undo"), w));
            return (steps, out);
        }
        Ok(Ok(())) => {}
    }
    if lost.is_empty() && lost_undo.is_empty() && said::dump(&u) == said::dump(&inp.s) {
        out.bytes = true;
        if inp.own {
            match splice::write(&u) {
                Ok(y) if y == inp.x => {}
                Ok(y) => {
                    out.fail = Some((
                        "law-u".into(),
                        format!(
                            "undone, it is not the file: {}",
                            first_difference(&y, &inp.x)
                        ),
                    ));
                }
                Err(e) => out.fail = Some(("law-u".into(), format!("undone, splice: {e}"))),
            }
        }
    }
    (steps, out)
}

/// A failure's name for telling failures apart: its kind and, for a panic, its place.
fn signature(kind: &str, words: &str) -> String {
    if kind.starts_with("panic") {
        let at = words.rsplit(" at ").next().unwrap_or(words);
        format!("{kind} {at}")
    } else {
        kind.to_owned()
    }
}

/// A failing sequence cut down: each step dropped where the failure stays without it.
fn minimise(inp: &Input, steps: Vec<Step>, sig: &str) -> Vec<Step> {
    let mut steps = steps;
    let mut i = 0;
    while i < steps.len() {
        let mut fewer = steps.clone();
        fewer.remove(i);
        let mut r = Rng::new(1);
        let (_, out) = run(inp, &mut r, 0, false, Some(&fewer));
        let same = out
            .fail
            .as_ref()
            .is_some_and(|(k, w)| signature(k, w) == sig);
        if same {
            steps = fewer;
        } else {
            i += 1;
        }
    }
    steps
}

/// A failure found: how many files, and the first (file, seed, sequence, words, steps).
type Found = (usize, String, u64, usize, String, Vec<Step>);

struct Totals {
    scores: usize,
    unread: usize,
    seqs: usize,
    applied: usize,
    refused: usize,
    committed: usize,
    undone: usize,
    bytes: usize,
    /// By signature: how many, and the first (file, seed, sequence, words, steps).
    fails: BTreeMap<String, Found>,
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let flag = |name: &str, d: u64| -> u64 {
        args.iter()
            .position(|a| a == name)
            .and_then(|i| args.get(i + 1))
            .and_then(|v| v.parse().ok())
            .unwrap_or(d)
    };
    let Some(list) = args.first() else {
        eprintln!("usage: ops_fuzz LIST [--seed N] [--seqs N] [--ops N] [--jobs N] [--quiet]");
        std::process::exit(2);
    };
    let seed = flag("--seed", 1);
    let seqs = flag("--seqs", 4) as usize;
    let n_ops = flag("--ops", 12) as usize;
    let jobs = flag(
        "--jobs",
        std::thread::available_parallelism().map_or(4, |n| n.get() as u64),
    ) as usize;
    let quiet = args.iter().any(|a| a == "--quiet");
    // (every failure said, a line a file and kind, for sorting them out)
    let each = args.iter().any(|a| a == "--each");
    let list = std::fs::read_to_string(list).unwrap_or_default();
    let paths: Vec<String> = list
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(str::to_owned)
        .collect();
    std::panic::set_hook(Box::new(|info| {
        let at = info
            .location()
            .map_or(String::new(), |l| format!("{}:{}", l.file(), l.line()));
        let msg = info
            .payload()
            .downcast_ref::<&str>()
            .map(|s| (*s).to_owned())
            .or_else(|| info.payload().downcast_ref::<String>().cloned())
            .unwrap_or_default();
        let msg: String = msg.chars().take(200).collect();
        PANIC.with(|p| *p.borrow_mut() = format!("{msg} at {at}"));
    }));
    let started = Instant::now();
    let next = AtomicUsize::new(0);
    let totals = Mutex::new(Totals {
        scores: 0,
        unread: 0,
        seqs: 0,
        applied: 0,
        refused: 0,
        committed: 0,
        undone: 0,
        bytes: 0,
        fails: BTreeMap::new(),
    });
    std::thread::scope(|sc| {
        for _ in 0..jobs.max(1) {
            sc.spawn(|| loop {
                let i = next.fetch_add(1, Ordering::Relaxed);
                let Some(path) = paths.get(i) else { break };
                let inp = match guarded(|| load(path)) {
                    Ok(Ok(Some(inp))) => inp,
                    Ok(Ok(None)) | Ok(Err(_)) | Err(_) => {
                        totals.lock().unwrap_or_else(|e| e.into_inner()).unread += 1;
                        continue;
                    }
                };
                let name = std::path::Path::new(path)
                    .file_name()
                    .map_or(path.clone(), |f| f.to_string_lossy().into_owned());
                let file_seed = seed ^ fnv(&name);
                let mut found: Vec<(String, usize, String, Vec<Step>)> = Vec::new();
                // (first, nothing done)
                if let (
                    _,
                    Run {
                        fail: Some((kind, words)),
                        ..
                    },
                ) = run(&inp, &mut Rng::new(1), 0, false, Some(&[]))
                {
                    found.push((signature(&kind, &words), 0, words, Vec::new()));
                }
                let mut sums = (0, 0, 0, 0, 0, 0);
                for q in 0..seqs {
                    let mut r = Rng::new(file_seed.wrapping_add(q as u64));
                    // (every other sequence keeps the fill, and mostly commits)
                    let (steps, out) = run(&inp, &mut r, n_ops, q % 2 == 1, None);
                    sums.0 += 1;
                    sums.1 += out.applied;
                    sums.2 += out.refused;
                    sums.3 += usize::from(out.committed);
                    sums.4 += usize::from(out.undone);
                    sums.5 += usize::from(out.bytes);
                    if let Some((kind, words)) = out.fail {
                        let sig = signature(&kind, &words);
                        if found.iter().any(|f| f.0 == sig) {
                            continue;
                        }
                        let steps = minimise(&inp, steps, &sig);
                        found.push((sig, q, words, steps));
                    }
                }
                let mut t = totals.lock().unwrap_or_else(|e| e.into_inner());
                t.scores += 1;
                t.seqs += sums.0;
                t.applied += sums.1;
                t.refused += sums.2;
                t.committed += sums.3;
                t.undone += sums.4;
                t.bytes += sums.5;
                if each {
                    for (sig, q, words, steps) in &found {
                        let ops: Vec<String> = steps
                            .iter()
                            .filter(|s| s.undo.is_some())
                            .map(|s| format!("{:?}", s.op))
                            .collect();
                        let words: String = words.chars().take(300).collect();
                        println!("EACH {name}\t{sig}\t{q}\t{words}\t{}", ops.join(" ; "));
                    }
                }
                for (sig, q, words, steps) in found {
                    let e = t.fails.entry(sig).or_insert((
                        0,
                        name.clone(),
                        seed,
                        q,
                        words.clone(),
                        steps.clone(),
                    ));
                    e.0 += 1;
                    // (the shortest found is kept)
                    if steps.len() < e.5.len() {
                        (e.1, e.3, e.4, e.5) = (name.clone(), q, words, steps);
                    }
                }
            });
        }
    });
    let t = totals.into_inner().unwrap_or_else(|e| e.into_inner());
    let secs = started.elapsed().as_secs_f64();
    let known = |sig: &str| sig.starts_with("known-");
    for (sig, (count, file, seed, q, words, steps)) in &t.fails {
        let what = if known(sig) { "KNOWN" } else { "FAIL" };
        println!("{what} {sig} ({count} file(s)): {file} seed {seed} sequence {q}: {words}");
        if !quiet {
            for st in steps {
                let done = match &st.undo {
                    None => "refused",
                    Some(_) => "done",
                };
                println!("    {done}: {:?}", st.op);
            }
        }
    }
    let counts = format!(
        "{} scores ({} unread), {} sequences, {} operations applied ({} refused), {} committed, {} undone ({} to the same said layer), seed {seed}, {secs:.1} s",
        t.scores, t.unread, t.seqs, t.applied + t.refused, t.refused, t.committed, t.undone, t.bytes
    );
    let failing = t.fails.keys().filter(|k| !known(k)).count();
    let outside: Vec<&str> = t
        .fails
        .keys()
        .filter(|k| known(k))
        .map(String::as_str)
        .collect();
    let outside = if outside.is_empty() {
        String::new()
    } else {
        format!(
            "; outside the operations (reported, not counted): {}",
            outside.join(", ")
        )
    };
    if failing == 0 {
        println!("ops_fuzz: holds: {counts}{outside}");
    } else {
        println!("ops_fuzz: FAILS {failing} way(s): {counts}{outside}");
        std::process::exit(1);
    }
}
