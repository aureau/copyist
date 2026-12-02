//! `cargo run --release -p fm-score --example edit_check -- LIST`: compile every `.fmn` named in
//! LIST (a path a line), read the MusicXML the compiler writes for it (`s = read(x)`), and make a
//! few edits of it, each in a draft of its own, each committed and then undone:
//!
//! - `step`: the first note of the middle bar with a pitch (not tied, not a grace note) a step
//!   up, and back;
//! - `tie`: the first two notes of a voice, one each side of a bar line, with one pitch and the
//!   same one, the second singing no syllable (a tied note sings none), tied, and the tie taken
//!   off;
//! - `syllable`: the first syllable's text changed, and back;
//! - `replace`: every staff of the middle bar given anew as its own printed lines.
//!
//! For each edit committed (the law E): what it reaches is what it lists; `splice::write` of the
//! score differs from `x` only inside the measures listed; read back, it is the edited score
//! (`said::dump`; counted `forced` where the two differ only by forced accidentals the edit left
//! said and write the same file); and the edit undone writes `x` again, byte for byte. `replace` changes nothing:
//! it reaches nothing, loses nothing and lists nothing. An edit may be refused, at the operation
//! or at the commit, for a stated reason (counted by its kind); one that needs finer divisions
//! than the file's is counted `divisions` and not checked.
//!
//! A line a file: `PATH<TAB>refused` (the compiler refuses the text), `PATH<TAB>FAIL <why>`, or
//! `PATH<TAB>` and each edit's outcome (`step:ok tie:none syllable:refused-Syllable
//! replace:ok`: `ok`, `forced`, `none` where the text has no place for it, `divisions`,
//! `refused-KIND`, or `FAIL`); the counts on stderr. `tools/same/edit_check.py` runs it over the frozen texts.
//!
//! `edit_check --show PATH`: for one file, each edit's outcome with its words.

use fm_score::fmn;
use fm_score::model::*;
use fm_score::musicxml::{self, read, source::Source, splice};
use fm_score::ops::{Op, StaffRef};
use fm_score::refusal::{Edit as Refused, Kind as RefusalKind, Refusal};
use fm_score::said;

/// What became of an edit.
enum Outcome {
    Ok,
    /// As `Ok`, the score read back but for forced accidentals left said ([`forced_alone`]).
    Forced,
    None,
    Divisions,
    Refused(String, String),
    Fail(String),
}

impl Outcome {
    fn word(&self) -> String {
        match self {
            Outcome::Ok => "ok".into(),
            Outcome::Forced => "forced".into(),
            Outcome::None => "none".into(),
            Outcome::Divisions => "divisions".into(),
            Outcome::Refused(k, _) => format!("refused-{k}"),
            Outcome::Fail(_) => "FAIL".into(),
        }
    }
    fn why(&self) -> String {
        match self {
            Outcome::Refused(_, w) | Outcome::Fail(w) => w.clone(),
            _ => String::new(),
        }
    }
}

/// A refusal as an outcome: by the kind of its reason.
fn refusal(r: &Refusal) -> Outcome {
    match &r.kind {
        RefusalKind::Edit(Refused::Divisions) => Outcome::Divisions,
        RefusalKind::Edit(k) => {
            let name = format!("{k:?}");
            let name = name.split(['(', ' ', '{']).next().unwrap_or("").to_owned();
            Outcome::Refused(name, r.to_string())
        }
        k => Outcome::Fail(format!("refused otherwise ({k:?}): {r}")),
    }
}

/// Where two texts first differ: the line, and a little of each from there.
fn first_difference(a: &str, b: &str) -> String {
    let (mut la, mut lb) = (a.lines(), b.lines());
    let mut i = 1;
    loop {
        match (la.next(), lb.next()) {
            (Some(x), Some(y)) if x == y => i += 1,
            (None, None) => return "(the same lines; the ends differ)".into(),
            (x, y) => {
                let (x, y) = (x.unwrap_or(""), y.unwrap_or(""));
                let at = x
                    .chars()
                    .zip(y.chars())
                    .take_while(|(p, q)| p == q)
                    .count()
                    .saturating_sub(30);
                let cut = |s: &str| -> String { s.chars().skip(at).take(120).collect() };
                return format!("line {i}: {:?} against {:?}", cut(x), cut(y));
            }
        }
    }
}

/// Whether two said layers differ only by forced accidentals (`!` in the text, `?` in
/// `said::dump`) that one says and the other
/// does not, and write the same file: an edit leaves a note's `!` said where it no longer
/// needs it (the note before it in its bar no longer has its accidental), and the reader, which
/// says an accidental forced only where the rule would not show it, reads none.
fn forced_alone(a: &Score, b: &Score) -> bool {
    let (da, db) = (said::dump(a), said::dump(b));
    let (la, lb): (Vec<&str>, Vec<&str>) = (da.lines().collect(), db.lines().collect());
    let same_lines = la.len() == lb.len()
        && la
            .iter()
            .zip(&lb)
            .all(|(x, y)| x == y || x.replace('?', "") == y.replace('?', ""));
    let (wa, wb) = (splice::write_anew(a), splice::write_anew(b));
    same_lines && matches!((wa, wb), (Ok(x), Ok(y)) if x == y)
}

/// The law E on a score edited and committed (`listed`): the file spliced differs from `x` only
/// inside the measures listed, and reads back as the score (`Ok(false)`: as the score but for
/// forced accidentals the edit left said where they are no longer needed: [`forced_alone`]).
fn spliced_law(x: &str, s: &Score, listed: &[usize]) -> Result<bool, String> {
    let y = splice::write(s).map_err(|e| format!("splice: {e}"))?;
    let (sx, sy) = (
        Source::scan(x).map_err(|e| format!("scan: {e}"))?,
        Source::scan(&y).map_err(|e| format!("scan spliced: {e}"))?,
    );
    // x with the listed measures put in from y is y
    let mut pieces: Vec<(std::ops::Range<u32>, &str)> = Vec::new();
    for p in 0..s.parts.len() {
        for &b in listed {
            let r = sx
                .measure_range(p, b)
                .ok_or("a listed measure is not in the file")?;
            pieces.push((
                r,
                sy.measure(p, b)
                    .ok_or("a listed measure is not in the spliced file")?,
            ));
        }
    }
    pieces.sort_by_key(|(r, _)| r.start);
    let mut made = String::new();
    let mut at = 0usize;
    for (r, piece) in pieces {
        made.push_str(&x[at..r.start as usize]);
        made.push_str(piece);
        at = r.end as usize;
    }
    made.push_str(&x[at..]);
    if made != y {
        return Err(format!(
            "differs outside the measures listed {listed:?}: {}",
            first_difference(&y, &made)
        ));
    }
    let again = read::read(&y).map_err(|e| format!("spliced file unread: {e}"))?;
    if said::dump(&again) != said::dump(s) {
        if forced_alone(&again, s) {
            return Ok(false);
        }
        return Err(format!(
            "read back otherwise: {}",
            first_difference(&said::dump(&again), &said::dump(s))
        ));
    }
    Ok(true)
}

/// An edit (`ops`) and its undoing (`undo`, from the edited score), each committed, with the
/// law E checked.
fn round(x: &str, s: &Score, ops: Vec<Op>, undo: impl Fn(&Score) -> Vec<Op>) -> Outcome {
    let mut t = s.clone();
    let mut e = t.edit();
    for op in ops {
        if let Err(r) = e.apply(op) {
            return refusal(&r);
        }
    }
    let reaches = e.reaches();
    let listed = match e.commit() {
        Ok(l) => l,
        Err(r) => return refusal(&r),
    };
    if reaches != listed {
        return Outcome::Fail(format!("reaches {reaches:?} but lists {listed:?}"));
    }
    let exact = match spliced_law(x, &t, &listed) {
        Ok(exact) => exact,
        Err(w) => return Outcome::Fail(w),
    };
    let undo = undo(&t);
    let mut e = t.edit();
    for op in undo {
        if let Err(r) = e.apply(op) {
            return Outcome::Fail(format!("undoing refused: {r}"));
        }
    }
    let listed = match e.commit() {
        Ok(l) => l,
        Err(r) => return Outcome::Fail(format!("undoing refused at commit: {r}")),
    };
    match splice::write(&t) {
        Ok(y) if y == x && exact => Outcome::Ok,
        Ok(y) if y == x => Outcome::Forced,
        Ok(y) => Outcome::Fail(format!(
            "undone, it is not the file (lists {listed:?}): {}",
            first_difference(&y, x)
        )),
        Err(e) => Outcome::Fail(format!("undone, splice: {e}")),
    }
}

/// The notes of each line of a bar, by part and line.
fn lines_of(s: &Score, bar: usize) -> Vec<(usize, (u8, u8), Vec<EventId>)> {
    let mut out = Vec::new();
    for (pi, p) in s.parts.iter().enumerate() {
        for (&line, items) in &p.measures[bar].voices {
            let notes = items
                .iter()
                .filter_map(|it| match it {
                    Item::Note(n) => Some(*n),
                    Item::Dir(_) => None,
                })
                .collect();
            out.push((pi, line, notes));
        }
    }
    out
}

/// Whether a note is tied, into it or out of it.
fn tied(s: &Score, n: EventId) -> bool {
    let Kind::Pitches(ps) = &s.notes[n].kind else {
        return false;
    };
    ps.iter().any(|p| p.tie)
        || s.spans.iter().any(|sp| {
            matches!(sp.kind, SpanKind::Tie(_))
                && (sp.start.note() == Some(n) || sp.end.as_ref().and_then(Anchor::note) == Some(n))
        })
}

fn step(x: &str, s: &Score) -> Outcome {
    let bar = s.bars.len() / 2;
    let found = lines_of(s, bar).into_iter().flat_map(|l| l.2).find(|&n| {
        let ev = &s.notes[n];
        matches!(ev.kind, Kind::Pitches(_)) && ev.grace.is_none() && !tied(s, n)
    });
    let Some(n) = found else { return Outcome::None };
    round(
        x,
        s,
        vec![Op::Step {
            ev: n,
            note: None,
            by: 1,
        }],
        |_| {
            vec![Op::Step {
                ev: n,
                note: None,
                by: -1,
            }]
        },
    )
}

fn tie(x: &str, s: &Score) -> Outcome {
    for bar in 0..s.bars.len().saturating_sub(1) {
        for (pi, line, notes) in lines_of(s, bar) {
            let real = |n: &&EventId| s.notes[**n].grace.is_none();
            let Some(&a) = notes.iter().rev().find(real) else {
                continue;
            };
            let Some(next) = s.parts[pi].measures[bar + 1].voices.get(&line) else {
                continue;
            };
            let Some(z) = next.iter().find_map(|it| match it {
                Item::Note(n) if s.notes[*n].grace.is_none() && s.notes[*n].kind != Kind::Space => {
                    Some(*n)
                }
                _ => None,
            }) else {
                continue;
            };
            let (Kind::Pitches(pa), Kind::Pitches(pz)) = (&s.notes[a].kind, &s.notes[z].kind)
            else {
                continue;
            };
            let one = pa.len() == 1 && pz.len() == 1;
            let sings = !s.notes[z].lyrics.is_empty();
            if one && pa[0].key() == pz[0].key() && !tied(s, a) && !tied(s, z) && !sings {
                return round(
                    x,
                    s,
                    vec![Op::Tie {
                        ev: a,
                        note: None,
                        on: true,
                    }],
                    |_| {
                        vec![Op::Tie {
                            ev: a,
                            note: None,
                            on: false,
                        }]
                    },
                );
            }
        }
    }
    Outcome::None
}

fn syllable(x: &str, s: &Score) -> Outcome {
    for bar in 0..s.bars.len() {
        for (_, _, notes) in lines_of(s, bar) {
            for n in notes {
                let Some((&verse, syl)) = s.notes[n].lyrics.iter().next() else {
                    continue;
                };
                let was = syl.text.clone();
                let new = if was == "la" { "lo" } else { "la" }.to_owned();
                return round(
                    x,
                    s,
                    vec![Op::SetSyllable {
                        ev: n,
                        verse,
                        text: new,
                    }],
                    move |_| {
                        vec![Op::SetSyllable {
                            ev: n,
                            verse,
                            text: was.clone(),
                        }]
                    },
                );
            }
        }
    }
    Outcome::None
}

fn replace(x: &str, s: &Score) -> Outcome {
    let bar = s.bars.len() / 2;
    let mut t = s.clone();
    let mut e = t.edit();
    for p in &s.parts {
        for st in 1..=p.staves {
            let fmn = match fmn::print_staff(e.score(), bar, &p.id, st) {
                Ok(f) => f,
                Err(r) => return Outcome::Refused("print".into(), r.to_string()),
            };
            let staff = StaffRef {
                part: p.id.clone(),
                staff: st,
            };
            if let Err(r) = e.apply(Op::ReplaceVoices { bar, staff, fmn }) {
                return refusal(&r);
            }
        }
    }
    let (reaches, loses) = (e.reaches(), e.loses());
    if !reaches.is_empty() || !loses.is_empty() {
        return Outcome::Fail(format!(
            "given its own lines, it reaches {reaches:?} and loses {loses:?}"
        ));
    }
    if said::dump(e.score()) != said::dump(s) {
        return Outcome::Fail(format!(
            "given its own lines, it is otherwise: {}",
            first_difference(&said::dump(e.score()), &said::dump(s))
        ));
    }
    match e.commit() {
        Ok(l) if l.is_empty() => {}
        Ok(l) => return Outcome::Fail(format!("given its own lines, it lists {l:?}")),
        Err(r) => return Outcome::Fail(format!("given its own lines, commit refused: {r}")),
    }
    match splice::write(&t) {
        Ok(y) if y == x => Outcome::Ok,
        Ok(y) => Outcome::Fail(format!(
            "given its own lines, the file: {}",
            first_difference(&y, x)
        )),
        Err(e) => Outcome::Fail(format!("splice: {e}")),
    }
}

/// An edit of a file `x` read as a score: what became of it.
type EditOf = fn(&str, &Score) -> Outcome;

const EDITS: [(&str, EditOf); 4] = [
    ("step", step),
    ("tie", tie),
    ("syllable", syllable),
    ("replace", replace),
];

/// Each edit's outcome, or why the file could not be edited at all.
fn check(text: &str) -> Result<Option<Vec<(&'static str, Outcome)>>, String> {
    let Ok((doc, _)) = fmn::parse(text) else {
        return Ok(None);
    };
    let Ok(x) = musicxml::write(&doc) else {
        return Ok(None);
    };
    let s = read::read(&x).map_err(|e| format!("read: {e}"))?;
    let mut out = Vec::new();
    for (name, edit) in EDITS {
        let o = std::panic::catch_unwind(|| edit(&x, &s))
            .unwrap_or_else(|_| Outcome::Fail("panicked".into()));
        out.push((name, o));
    }
    Ok(Some(out))
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("--show") {
        let path = args.get(1).expect("usage: edit_check --show PATH");
        let text = std::fs::read_to_string(path).expect("reading a .fmn");
        match check(&text) {
            Ok(None) => println!("# refused by the compiler"),
            Ok(Some(out)) => {
                for (name, o) in out {
                    println!("{name}: {} {}", o.word(), o.why());
                }
            }
            Err(e) => println!("# FAIL {e}"),
        }
        return;
    }
    std::panic::set_hook(Box::new(|_| {}));
    let list = args.first().expect("usage: edit_check LIST | --show PATH");
    let list = std::fs::read_to_string(list).expect("reading the list");
    let (mut edited, mut refused, mut failed) = (0, 0, 0);
    let mut out = String::new();
    for path in list.lines().filter(|l| !l.trim().is_empty()) {
        let text = std::fs::read_to_string(path).expect("reading a .fmn");
        let said = match check(&text) {
            Ok(None) => {
                refused += 1;
                "refused".to_owned()
            }
            Ok(Some(outs)) => {
                let fails: Vec<String> = outs
                    .iter()
                    .filter(|(_, o)| matches!(o, Outcome::Fail(_)))
                    .map(|(n, o)| format!("{n}: {}", o.why()))
                    .collect();
                if fails.is_empty() {
                    edited += 1;
                    let words: Vec<String> = outs
                        .iter()
                        .map(|(n, o)| format!("{n}:{}", o.word()))
                        .collect();
                    words.join(" ")
                } else {
                    failed += 1;
                    format!("FAIL {}", fails.join("; ").replace(['\n', '\r', '\t'], " "))
                }
            }
            Err(e) => {
                failed += 1;
                format!("FAIL {}", e.replace(['\n', '\r', '\t'], " "))
            }
        };
        out.push_str(&format!("{path}\t{said}\n"));
    }
    print!("{out}");
    eprintln!("{edited} edited, {failed} failed, {refused} refused");
}
