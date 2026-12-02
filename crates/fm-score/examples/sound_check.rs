//! `cargo run --release -p fm-score --example sound_check -- LIST`: compile every `.fmn` named in
//! LIST (a path a line) and check `fm_score::sound` on what came of it. With `s = parse(text)`,
//! `x` the MusicXML the compiler writes for it and `r = read(x)`:
//!
//! - `notes`: `heard(s)` is what `readback` hears in `x`: every note's part, staff, bar, MIDI
//!   pitch, onset and length (in readback's ticks, a part whose time is its own counted in the
//!   first part's quarters as readback counts it), whether a tie lands on it, and its whole
//!   length with its ties merged (a time within 2 ticks, and one more for each note or rest of
//!   its measure whose length is no whole number of them: readback rounds each length and sums
//!   them). Readback reads no ties: this example reads each note's
//!   `<tie>`s and voice beside it (the notes readback keeps, in its order) and merges them by
//!   time, on notes of the pitch with a tie's stop not taken by another: first onto one that
//!   starts where the tied note ends in its own voice, then in another voice; then onto the
//!   part's earliest one from where it ends (a tie held over what follows, or waiting over time
//!   with nothing written); the whole length runs to the end of the chain's last note, each
//!   part's measures placed one after another as far as they reach (as `bars` measures them).
//!   Left out (counted): grace notes, silent cue notes and unpitched notes, which readback does
//!   not keep; and the whole length of a note in a part whose time is not the first part's
//!   (readback's bars are the first part's there).
//! - `bars`: `bar_length(s, b)` is what the first part's measure `b` of `x` measures, as
//!   Fermata's structure reader measures it (as far as any voice reaches, rests counted). Not
//!   readback's `bar_ticks`: those count a voice's reach only at an element after a rest, so a
//!   bar that ends in a rest measures short there.
//! - `read`: `heard(r)` is `heard(s)`, field for field (each note named by its place in the list,
//!   not by its id: the reader gives its own; the written pitch by its spelling, its octave
//!   being in the MIDI note: see `placed`).
//! - `order`: `playing_order(s)` and `playing_order(r)` are readback's `playback_order` of `x`.
//!
//! A line a file: `PATH<TAB>ok`, `PATH<TAB>refused` (the compiler refuses the text) or
//! `PATH<TAB>FAIL <law>: <why>`; then `<TAB>notes C L P T`: the notes compared, those left out,
//! those compared without their whole lengths, and those compared that a tie lands on.
//! The counts on stderr. `tools/same/sound_check.py` runs it over the frozen texts.
//!
//! `sound_check --show PATH`: for one file, what each law says, and every note heard.

use fm_score::model::Score;
use fm_score::musicxml::{self, read};
use fm_score::sound::{self, Heard};
use fm_score::{fmn, Q};
use readback::TICKS_PER_QUARTER as TPQ;
use std::collections::HashMap;

/// Quarters as readback's ticks.
fn ticks(q: Q) -> i64 {
    let (n, d) = (q.n() * TPQ, q.d());
    // (rounded to the nearest, as readback rounds a duration)
    (2 * n + d).div_euclid(2 * d)
}

/// A note as both sides say it: part, staff, bar, MIDI pitch, onset, length, tied into,
/// whole length (none where left out).
type Row = (usize, u8, usize, i32, i64, i64, bool, Option<i64>);

/// Each note readback keeps, in its order, with its `<tie>`s and voice: (start, stop, voice);
/// and what each
/// part's measures measure in ticks (Fermata's `measure_extent`: as far as any voice reaches,
/// following `<backup>` and `<forward>`, rests counted).
type Marks = (Vec<(bool, bool, String)>, Vec<Vec<i64>>);

fn tie_marks(x: &str) -> Result<Marks, String> {
    let options = roxmltree::ParsingOptions {
        allow_dtd: true,
        ..roxmltree::ParsingOptions::default()
    };
    let doc = roxmltree::Document::parse_with_options(x, options).map_err(|e| e.to_string())?;
    let child = |n: roxmltree::Node, name: &str| n.children().any(|c| c.has_tag_name(name));
    let number = |n: roxmltree::Node, name: &str| -> f64 {
        n.children()
            .find(|c| c.has_tag_name(name))
            .and_then(|c| c.text())
            .and_then(|t| t.trim().parse().ok())
            .unwrap_or(0.0)
    };
    let mut out = Vec::new();
    let mut extents = Vec::new();
    let root = doc.root_element();
    for part in root.children().filter(|c| c.has_tag_name("part")) {
        let mut divisions = 1.0;
        extents.push(Vec::new());
        for measure in part.children().filter(|c| c.has_tag_name("measure")) {
            // (in quarters, rounded to ticks at the end: not a tick lost to each septuplet note)
            let (mut pos, mut far) = (0f64, 0f64);
            for it in measure.children().filter(|c| c.is_element()) {
                let t = |n| number(n, "duration") / divisions;
                match it.tag_name().name() {
                    "attributes" if number(it, "divisions") > 0.0 => {
                        divisions = number(it, "divisions")
                    }
                    "note" if !child(it, "chord") && !child(it, "grace") => pos += t(it),
                    "forward" => pos += t(it),
                    "backup" => pos = (pos - t(it)).max(0.0),
                    _ => {}
                }
                far = far.max(pos);
            }
            if let Some(e) = extents.last_mut() {
                e.push((far * TPQ as f64).round() as i64);
            }
            for note in measure.children().filter(|c| c.has_tag_name("note")) {
                // (readback's filter: no grace notes, no cue notes, a pitch)
                if child(note, "grace") || child(note, "cue") || !child(note, "pitch") {
                    continue;
                }
                let tie = |t: &str| {
                    note.children()
                        .any(|c| c.has_tag_name("tie") && c.attribute("type") == Some(t))
                };
                let voice = note
                    .children()
                    .find(|c| c.has_tag_name("voice"))
                    .and_then(|c| c.text())
                    .unwrap_or("1")
                    .trim()
                    .to_owned();
                out.push((tie("start"), tie("stop"), voice));
            }
        }
    }
    Ok((out, extents))
}

/// What readback hears in `x`, its ties merged by time (see the module), as rows; and the
/// parts whose times are not the first part's somewhere (their whole lengths left out).
fn readback_rows(x: &str, scaled: &[bool]) -> Result<(Vec<Row>, Vec<i64>), String> {
    let ev = readback::parse_events(x)?;
    let (marks, extents) = tie_marks(x)?;
    if marks.len() != ev.notes.len() {
        return Err(format!(
            "{} notes with ties read, readback has {}",
            marks.len(),
            ev.notes.len()
        ));
    }
    // where each part's bars start, by its own measures
    let bar_start: Vec<Vec<i64>> = extents
        .iter()
        .map(|e| {
            let mut at = vec![0i64];
            for t in e {
                at.push(at.last().unwrap() + t);
            }
            at
        })
        .collect();
    let start = |i: usize| bar_start[ev.notes[i].part][ev.notes[i].bar] + ev.notes[i].onset;
    let end = |i: usize| start(i) + ev.notes[i].duration;
    // each tie's landing, as the compiler pairs them: first onto a note that starts where it
    // ends, in its own voice, then in another; then the rest, in order of their ends, onto the
    // part's earliest note of its pitch from where it ends (a tie held over what follows, or
    // waiting over time with nothing written). Always a note a tie stops on and no other tie
    // has landed on.
    let mut tied: Vec<usize> = (0..ev.notes.len()).filter(|&i| marks[i].0).collect();
    tied.sort_by_key(|&i| (end(i), i));
    let mut taken = vec![false; ev.notes.len()];
    let mut next: HashMap<usize, usize> = HashMap::new();
    for pass in 0..3 {
        for &i in &tied {
            if next.contains_key(&i) {
                continue;
            }
            let (a, e) = (&ev.notes[i], end(i));
            let landing = (0..ev.notes.len())
                .filter(|&j| {
                    let b = &ev.notes[j];
                    let at = match pass {
                        0 => start(j) == e && marks[j].2 == marks[i].2,
                        1 => start(j) == e,
                        _ => start(j) >= e,
                    };
                    j != i
                        && marks[j].1
                        && !taken[j]
                        && b.part == a.part
                        && b.pitch == a.pitch
                        && at
                })
                .min_by_key(|&j| (start(j), j));
            if let Some(j) = landing {
                taken[j] = true;
                next.insert(i, j);
            }
        }
    }
    let rows = (0..ev.notes.len())
        .map(|i| {
            let n = &ev.notes[i];
            let mut last = i;
            let mut seen = vec![i];
            while let Some(&j) = next.get(&last) {
                if seen.contains(&j) {
                    break;
                }
                seen.push(j);
                last = j;
            }
            let whole = (!scaled[n.part]).then(|| (end(last) - start(i)).max(n.duration));
            (
                n.part,
                n.staff,
                n.bar,
                n.pitch as i32,
                n.onset,
                n.duration,
                marks[i].1,
                whole,
            )
        })
        .collect();
    Ok((rows, extents.into_iter().next().unwrap_or_default()))
}

/// The length of the time in force on a part's staff in a bar, where it has one.
fn time_len(s: &Score, bi: usize, part: &str, staff: u8) -> Option<Q> {
    let t = s.carries.get(bi)?.time.of(part, staff);
    (!t.unmeasured()).then(|| t.length())
}

/// The ticks a time may be off by in each part's measure: 2, and one more for each note or
/// rest in it whose length is no whole number of ticks (readback rounds each and sums them).
fn slack(s: &Score) -> HashMap<(usize, usize), i64> {
    let mut out = HashMap::new();
    for (pi, p) in s.parts.iter().enumerate() {
        for bi in 0..s.bars.len() {
            let mut odd = 0;
            for (_, items) in p.voices_placed(bi) {
                for it in items {
                    if let fm_score::model::Item::Note(n) = it {
                        let d = s.notes[*n].dur;
                        odd += i64::from((d.n() * TPQ) % d.d() != 0);
                    }
                }
            }
            out.insert((pi, bi), 2 + odd);
        }
    }
    out
}

/// `heard(s)` as rows (the notes readback keeps), with how many were left out; and which parts
/// are counted in the first part's quarters somewhere.
fn heard_rows(s: &Score, heard: &[Heard]) -> (Vec<Row>, usize, Vec<bool>) {
    let mut scaled = vec![false; s.parts.len()];
    let first = s.parts.first().map(|p| p.id.clone()).unwrap_or_default();
    // the factor a staff's ticks are counted by: (first, own) where they differ
    let factor = |h: &Heard| -> Option<(Q, Q)> {
        let own = time_len(s, h.bar, &s.parts[h.part].id, h.staff)?;
        let first = time_len(s, h.bar, &first, 1)?;
        (own != first).then_some((first, own))
    };
    for h in heard {
        if factor(h).is_some() {
            scaled[h.part] = true;
        }
    }
    let mut rows = Vec::new();
    let mut left = 0;
    for h in heard {
        if h.grace.is_some() || h.silent || h.unpitched {
            left += 1;
            continue;
        }
        let as_first = |t: i64| match factor(h) {
            // (readback's rounding: of the ticks, by the two lengths)
            Some((f, o)) => {
                let (f, o) = (f.n() as f64 / f.d() as f64, o.n() as f64 / o.d() as f64);
                (t as f64 * f / o).round() as i64
            }
            None => t,
        };
        let (on, len) = (ticks(h.onset), ticks(h.len));
        let onset = as_first(on);
        let whole = (!scaled[h.part]).then(|| ticks(h.whole));
        rows.push((
            h.part,
            h.staff,
            h.bar,
            h.midi.clamp(0, 127),
            onset,
            as_first(on + len) - onset,
            h.tied_into.is_some(),
            whole,
        ));
    }
    (rows, left, scaled)
}

/// Where two lists of rows first say otherwise, and in what (a time within its measure's
/// [`slack`]; a whole length within the sum of its part's).
fn rows_differ(
    a: &[Row],
    b: &[Row],
    slack: &HashMap<(usize, usize), i64>,
) -> Option<(usize, &'static str)> {
    let part_slack = |p: usize| {
        slack
            .iter()
            .filter(|(k, _)| k.0 == p)
            .map(|(_, v)| *v)
            .sum::<i64>()
    };
    for i in 0..a.len().max(b.len()) {
        let (Some(x), Some(y)) = (a.get(i), b.get(i)) else {
            return Some((i, "count"));
        };
        let near = |p: i64, q: i64, by: i64| (p - q).abs() <= by;
        let by = slack.get(&(x.0, x.2)).copied().unwrap_or(2);
        let what = if (x.0, x.1, x.2, x.3) != (y.0, y.1, y.2, y.3) {
            "note"
        } else if !near(x.4, y.4, by) {
            "onset"
        } else if !near(x.5, y.5, by) {
            "length"
        } else if x.6 != y.6 {
            "tied into"
        } else if !match (x.7, y.7) {
            (Some(p), Some(q)) => near(p, q, part_slack(x.0)),
            (p, q) => p == q,
        } {
            "whole length"
        } else {
            continue;
        };
        return Some((i, what));
    }
    None
}

/// `heard` with each note named by its place in the list, and its written pitch by its
/// spelling alone (its octave is in its MIDI note: the reader may read an ottava line over one
/// voice as the staff's, and the note written an octave away under it; and what `.fmn` says of
/// a pitch beside it, `!`, `?`, a grace note's tie that lands nowhere, is no sound).
fn placed(heard: &[Heard]) -> Vec<String> {
    let at: HashMap<(usize, usize), usize> = heard
        .iter()
        .enumerate()
        .map(|(i, h)| ((h.note, h.pitch), i))
        .collect();
    heard
        .iter()
        .map(|h| {
            let head = at.get(&h.head).copied();
            format!(
                "pitch {} part {} bar {} voice {:?} staff {} onset {} len {} whole {} into {:?} head {:?} midi {} spelt {}{} grace {:?} unpitched {} silent {}",
                h.pitch, h.part, h.bar, h.voice, h.staff, h.onset, h.len, h.whole, h.tied_into,
                head, h.midi, h.written.step, h.written.alter, h.grace, h.unpitched, h.silent
            )
        })
        .collect()
}

/// The first place two lists differ.
fn first_difference<T: std::fmt::Debug + PartialEq>(a: &[T], b: &[T]) -> String {
    match (0..a.len().max(b.len())).find(|&i| a.get(i) != b.get(i)) {
        Some(i) => format!("at {i}: {:?} against {:?}", a.get(i), b.get(i)),
        None => "(the same)".into(),
    }
}

enum Said {
    Ok,
    Refused,
}

#[derive(Default)]
struct Counts {
    compared: usize,
    left: usize,
    /// Compared with their whole lengths left out.
    partial: usize,
    /// Compared that a tie lands on.
    tied: usize,
}

fn check(text: &str, c: &mut Counts) -> Result<Said, String> {
    let Ok((s, _)) = fmn::parse(text) else {
        return Ok(Said::Refused);
    };
    let Ok(x) = musicxml::write(&s) else {
        return Ok(Said::Refused);
    };
    let heard = sound::heard(&s);
    // notes
    let (mut ours, left, scaled) = heard_rows(&s, &heard);
    let (mut theirs, extents) = readback_rows(&x, &scaled).map_err(|e| format!("notes: {e}"))?;
    c.compared = ours.len();
    c.left = left;
    c.partial = ours.iter().filter(|r| r.7.is_none()).count();
    c.tied = ours.iter().filter(|r| r.6).count();
    ours.sort();
    theirs.sort();
    if let Some((i, what)) = rows_differ(&ours, &theirs, &slack(&s)) {
        let (a, b) = (ours.get(i), theirs.get(i));
        return Err(format!("notes: {what}: at {i}: {a:?} against {b:?}"));
    }
    // bars
    let lengths: Vec<i64> = (0..s.bars.len())
        .map(|b| ticks(sound::bar_length(&s, b)))
        .collect();
    if lengths != extents {
        return Err(format!("bars: {}", first_difference(&lengths, &extents)));
    }
    // read
    let r = read::read(&x).map_err(|e| format!("read: {e}"))?;
    let (a, b) = (placed(&sound::heard(&r)), placed(&heard));
    if a != b {
        return Err(format!("read: {}", first_difference(&a, &b)));
    }
    // order
    let want = readback::parse_str(&x)
        .map_err(|e| format!("order: {e}"))?
        .playback_order();
    for (who, score) in [("parsed", &s), ("read", &r)] {
        let got = sound::playing_order(score);
        if got != want {
            return Err(format!("order: {who}: {got:?} against {want:?}"));
        }
    }
    Ok(Said::Ok)
}

fn show(path: &str) {
    let text = std::fs::read_to_string(path).expect("reading a .fmn");
    let mut c = Counts::default();
    match check(&text, &mut c) {
        Ok(Said::Ok) => println!(
            "# ok: {} notes compared ({} without their whole lengths), {} left out",
            c.compared, c.partial, c.left
        ),
        Ok(Said::Refused) => return println!("# refused by the compiler"),
        Err(e) => println!("# FAIL {e}"),
    }
    let (s, _) = fmn::parse(&text).expect("compiled");
    for (i, h) in placed(&sound::heard(&s)).iter().enumerate() {
        println!("{i}\t{h}");
    }
    println!("# order {:?}", sound::playing_order(&s));
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("--show") {
        return show(args.get(1).expect("usage: sound_check --show PATH"));
    }
    let list = args.first().expect("usage: sound_check LIST | --show PATH");
    let list = std::fs::read_to_string(list).expect("reading the list");
    let (mut ok, mut refused, mut failed) = (0, 0, 0);
    let (mut compared, mut left, mut partial, mut tied) = (0, 0, 0, 0);
    let mut out = String::new();
    for path in list.lines().filter(|l| !l.trim().is_empty()) {
        let text = std::fs::read_to_string(path).expect("reading a .fmn");
        let mut c = Counts::default();
        let said = match check(&text, &mut c) {
            Ok(Said::Ok) => {
                ok += 1;
                "ok".to_owned()
            }
            Ok(Said::Refused) => {
                refused += 1;
                "refused".to_owned()
            }
            Err(e) => {
                failed += 1;
                format!("FAIL {}", e.replace(['\n', '\r', '\t'], " "))
            }
        };
        compared += c.compared;
        left += c.left;
        partial += c.partial;
        tied += c.tied;
        let counts = format!("notes {} {} {} {}", c.compared, c.left, c.partial, c.tied);
        out.push_str(&format!("{path}\t{said}\t{counts}\n"));
    }
    print!("{out}");
    eprintln!(
        "{ok} ok, {failed} failed, {refused} refused; {compared} notes compared ({tied} tied into, {partial} without their whole lengths), {left} left out"
    );
}
