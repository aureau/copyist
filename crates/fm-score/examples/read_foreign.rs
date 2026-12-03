//! `read_foreign FILE OUTDIR`: one MusicXML file through the reader, for the corpus judge
//! (`tools/same/facts_check.py`).
//!
//! - the reader refuses the whole file: `OUTDIR/refused.txt` with the reason, exit 2 (a panic of
//!   the reader is `refused.txt` with `panic: ...`, exit 3);
//! - `OUTDIR/closed.tsv`: a line per closed part-measure, `part<TAB>bar<TAB>why<TAB>what` (from
//!   0), the reader's own (`Score::gaps`) and those `splice::check_measure` closes besides
//!   (`misread`);
//! - `OUTDIR/same.musicxml`: `splice::write` before anything is marked (law R1: the input, byte
//!   for byte; said `R1 ok` or `R1 FAIL`);
//! - `OUTDIR/anew.musicxml`: every open part-measure marked to be written anew, then written
//!   (closed measures stay the file's bytes); `OUTDIR/anew_error.txt` if that fails;
//! - `OUTDIR/printed.fmn` and `OUTDIR/bare.musicxml` (written anew with every hint dropped; the
//!   closed measures stay the file's bytes, and `fmn::print` prints what the model holds of them,
//!   so the judge skips them) (`OUTDIR/unprintable.txt` with the reason if the printer refuses);
//! - with a third argument `--hints`, one `OUTDIR/hint-FIELD.musicxml` for each hint field the
//!   score has set (`FIELD` as `given.stem`, `measure.number`, `mark.side`, `span.side`): the
//!   file written anew with every hint dropped but that field, for the judge to say which hint
//!   field draws a bar otherwise. `hint-fields.txt` lists the fields set; `hint-unlisted.txt` is
//!   written if some hint is held that no listed field restores (a field added to the model and
//!   not to the lists below);
//! - `OUTDIR/doubts.tsv`: a line per doubt of the reading (`Score::doubts`), `part<TAB>bar<TAB>
//!   kind<TAB>missing<TAB>how<TAB>line` (from 0; the span's kind, the end the file leaves out,
//!   how it was read: `alone` or `continue`, the XML line of its element, from 1);
//! - one line on stdout: `bars N part-measures M closed-gap A closed-misread B
//!   closed-unreadable C R1 ok|FAIL printed yes|no doubted D lone-tie-ends T` (`D` the bars
//!   doubted in some part, `T` the tie ends said alone, doubted or not).

use fm_score::fmn;
use fm_score::model::{
    Doubted, Given, Kind, MarkGiven, MeasureGiven, ReadAs, Score, SpanGiven, SpanSide, Why,
};
use fm_score::musicxml::{read, splice};
use std::fmt::Write as _;
use std::fs;
use std::path::Path;
use std::process::exit;

/// One hint field: its name, and how to copy it from a hint of the score read into a bare one.
type Field<T> = (&'static str, fn(&T, &mut T));

macro_rules! fields {
    ($t:ty, $prefix:literal; $($f:ident),* $(,)?) => {
        vec![$((concat!($prefix, stringify!($f)), (|o: &$t, n: &mut $t| n.$f = o.$f.clone()) as fn(&$t, &mut $t))),*] as Vec<Field<$t>>
    };
}

// (every field of the four hint structs of `fm_score::model`: `hint_unlisted` says if one is missing)
fn given_fields() -> Vec<Field<Given>> {
    fields!(Given, "given."; stem, beams, ids, voice, rest_at, tuplets, sides, fermata, breath, caesura,
        instruments, dynamics, end_dynamics, naturals, hidden_lyrics, grace, grace_cue, type_unwritten,
        lyrics_on_grace, lyric_numbers, duration_unwritten, forward, time_modification, syllabic,
        apostrophes, extends, cents, blanks, empty_texts, lone_ties_unsounded, slur_continues,
        symbols_articulated,
        notations_hidden, rest_hidden, duration)
}

fn mark_fields() -> Vec<Field<MarkGiven>> {
    fields!(MarkGiven, "mark."; side, offset, sound_dynamics, pedal, niente, sound_tempo, voice, joined,
        dynamic_as_words, tempo_unsounded, other_direction, frame, words_unwritten, bracket)
}

fn measure_fields() -> Vec<Field<MeasureGiven>> {
    fields!(MeasureGiven, "measure."; number, implicit, hidden, repeat_times, repeat_times_unsaid,
        tempo_after_marks, ending_text, repeat_start_style, repeat_end_style, fermata_once,
        fermata_unwritten, fermatas_drawn, middle_barlines, ending_hidden, ending_hook, sounds, staves,
        ending_none, jumps, ending_again, decimal_lengths, divisions_after)
}

fn span_fields() -> Vec<Field<SpanGiven>> {
    fields!(SpanGiven, "span."; number, side, orientation, tie_unsounded, tie_undrawn, line_type, pitch,
        stop_as_continue)
}

/// `s` with every hint dropped.
fn bared(s: &Score) -> Score {
    let mut bare = s.clone();
    bare.given.clear();
    bare.given_marks.clear();
    bare.given_spans.clear();
    for p in &mut bare.parts {
        for m in &mut p.measures {
            m.given = None;
        }
    }
    bare
}

/// `s` with every hint dropped but the one field `name` (of the lists above), and whether that
/// field is set anywhere.
fn with_field_only(s: &Score, name: &str) -> (Score, bool) {
    let mut v = bared(s);
    let mut set = false;
    if let Some((_, f)) = given_fields().into_iter().find(|(n, _)| *n == name) {
        for (id, o) in &s.given {
            let mut n = Given::default();
            f(o, &mut n);
            if n != Given::default() {
                set = true;
                v.given.insert(*id, n);
            }
        }
    }
    if let Some((_, f)) = mark_fields().into_iter().find(|(n, _)| *n == name) {
        for (id, o) in &s.given_marks {
            let mut n = MarkGiven::default();
            f(o, &mut n);
            if n != MarkGiven::default() {
                set = true;
                v.given_marks.insert(*id, n);
            }
        }
    }
    if let Some((_, f)) = span_fields().into_iter().find(|(n, _)| *n == name) {
        for (id, o) in &s.given_spans {
            let mut n = SpanGiven::default();
            f(o, &mut n);
            if n != SpanGiven::default() {
                set = true;
                v.given_spans.insert(*id, n);
            }
        }
    }
    if let Some((_, f)) = measure_fields().into_iter().find(|(n, _)| *n == name) {
        for (pi, p) in s.parts.iter().enumerate() {
            for (mi, m) in p.measures.iter().enumerate() {
                if let Some(o) = &m.given {
                    let mut n = MeasureGiven::default();
                    f(o, &mut n);
                    if n != MeasureGiven::default() {
                        set = true;
                        v.parts[pi].measures[mi].given = Some(Box::new(n));
                    }
                }
            }
        }
    }
    (v, set)
}

/// Whether the four lists restore every hint of `s`: every field copied onto defaults gives
/// what the score holds.
fn hint_unlisted(s: &Score) -> bool {
    let all = |o: &Given| {
        let mut n = Given::default();
        for (_, f) in given_fields() {
            f(o, &mut n);
        }
        n
    };
    s.given.values().any(|o| all(o) != *o)
        || s.given_marks.values().any(|o| {
            let mut n = MarkGiven::default();
            for (_, f) in mark_fields() {
                f(o, &mut n);
            }
            n != *o
        })
        || s.given_spans.values().any(|o| {
            let mut n = SpanGiven::default();
            for (_, f) in span_fields() {
                f(o, &mut n);
            }
            n != *o
        })
        || s.parts
            .iter()
            .flat_map(|p| &p.measures)
            .filter_map(|m| m.given.as_deref())
            .any(|o| {
                let mut n = MeasureGiven::default();
                for (_, f) in measure_fields() {
                    f(o, &mut n);
                }
                n != *o
            })
}

/// A text on one line, tabs and line ends as spaces.
fn one_line(s: &str) -> String {
    s.split(['\t', '\r', '\n']).collect::<Vec<_>>().join(" ")
}

fn run(text: &str, out: &Path, hints: bool) -> Result<String, String> {
    let mut s = read::read(text).map_err(|e| e.to_string())?;
    let bars = s.bars.len();
    let parts = s.parts.len();
    let w = |name: &str, body: &str| fs::write(out.join(name), body).map_err(|e| e.to_string());

    // R1: the score written back before anything is marked.
    let r1 = match splice::write(&s) {
        Ok(x) => {
            w("same.musicxml", &x)?;
            x == text
        }
        Err(e) => {
            w("same_error.txt", &e.to_string())?;
            false
        }
    };

    // The measures the reader closed, and those that written anew are not their bytes.
    for pi in 0..parts {
        for bi in 0..s.parts[pi].measures.len() {
            let _ = splice::check_measure(&mut s, pi, bi);
        }
    }
    let (mut gap, mut misread, mut unreadable) = (0, 0, 0);
    let mut tsv = String::new();
    for (pi, bi, c) in s.gaps() {
        match c.why {
            Why::Gap => gap += 1,
            Why::Misread => misread += 1,
            Why::Unreadable => unreadable += 1,
        }
        let why = match c.why {
            Why::Gap => "gap",
            Why::Misread => "misread",
            Why::Unreadable => "unreadable",
        };
        let _ = writeln!(tsv, "{pi}\t{bi}\t{why}\t{}", one_line(&c.what));
    }
    w("closed.tsv", &tsv)?;

    // The doubts: a reading kept for a person to confirm (the bars stay open).
    let mut tsv = String::new();
    let mut doubted = std::collections::BTreeSet::new();
    for (pi, bi, d) in s.doubts() {
        let Doubted::SpanEnd {
            kind, missing, how, ..
        } = &d.what;
        let missing = match missing {
            SpanSide::Start => "start",
            SpanSide::Stop => "stop",
        };
        let how = match how {
            ReadAs::Alone => "alone",
            ReadAs::EndedOnContinue { .. } => "continue",
        };
        let line = d.xml_line.map_or(String::new(), |l| l.to_string());
        let _ = writeln!(tsv, "{pi}\t{bi}\t{}\t{missing}\t{how}\t{line}", kind.name());
        doubted.insert(bi);
    }
    w("doubts.tsv", &tsv)?;
    let lone_ties: usize = s
        .notes
        .iter()
        .map(|n| match &n.kind {
            Kind::Pitches(ps) => ps
                .iter()
                .map(|p| p.tie_open as usize + p.tie_end as usize)
                .sum(),
            _ => 0,
        })
        .sum();

    // The printed text (what the model holds of a closed measure is printed too: the judge
    // skips those part-measures).
    let mut printed = false;
    match fmn::print(&s) {
        Ok(p) => {
            w("printed.fmn", &p)?;
            printed = true;
        }
        Err(e) => w("unprintable.txt", &format!("{e:#}"))?,
    }

    // Every open part-measure written anew.
    for pi in 0..parts {
        for bi in 0..s.parts[pi].measures.len() {
            if s.closed(pi, bi).is_none() {
                s.set_anew(pi, bi);
            }
        }
    }
    match splice::write(&s) {
        Ok(x) => w("anew.musicxml", &x)?,
        Err(e) => w("anew_error.txt", &e.to_string())?,
    }
    // where it is printed: written anew with no hint (what the .fmn says, and only that), for
    // telling a difference of the printed text's that is a hint's alone
    if printed {
        if let Ok(x) = splice::write(&bared(&s)) {
            w("bare.musicxml", &x)?;
        }
        if hints {
            let mut names: Vec<&'static str> = Vec::new();
            names.extend(given_fields().iter().map(|f| f.0));
            names.extend(mark_fields().iter().map(|f| f.0));
            names.extend(measure_fields().iter().map(|f| f.0));
            names.extend(span_fields().iter().map(|f| f.0));
            let mut set = String::new();
            for name in names {
                let (v, is_set) = with_field_only(&s, name);
                if !is_set {
                    continue;
                }
                if let Ok(x) = splice::write(&v) {
                    w(&format!("hint-{name}.musicxml"), &x)?;
                    let _ = writeln!(set, "{name}");
                }
            }
            w("hint-fields.txt", &set)?;
            if hint_unlisted(&s) {
                w(
                    "hint-unlisted.txt",
                    "a hint is held that no listed field restores",
                )?;
            }
        }
    }
    let pm: usize = s.parts.iter().map(|p| p.measures.len()).sum();
    Ok(format!(
        "bars {bars} part-measures {pm} closed-gap {gap} closed-misread {misread} \
         closed-unreadable {unreadable} R1 {} printed {} doubted {} lone-tie-ends {lone_ties}",
        if r1 { "ok" } else { "FAIL" },
        if printed { "yes" } else { "no" },
        doubted.len()
    ))
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    if a.len() != 3 && !(a.len() == 4 && a[3] == "--hints") {
        eprintln!("usage: read_foreign FILE OUTDIR [--hints]");
        exit(2);
    }
    let hints = a.len() == 4;
    let out = Path::new(&a[2]);
    if let Err(e) = fs::create_dir_all(out) {
        eprintln!("{e}");
        exit(4);
    }
    let text = match fs::read(&a[1]) {
        // (UTF-16, Latin-1 and, with the feature `mxl`, a zipped .mxl, as the app reads them)
        Ok(b) => match fm_score::musicxml::text::text(&b) {
            Ok(t) => t,
            Err(e) => {
                let _ = fs::write(out.join("refused.txt"), format!("unreadable file: {e}"));
                exit(2);
            }
        },
        Err(e) => {
            let _ = fs::write(out.join("refused.txt"), format!("unreadable file: {e}"));
            exit(2);
        }
    };
    std::panic::set_hook(Box::new(|_| {}));
    let done = std::panic::catch_unwind(|| run(&text, out, hints));
    match done {
        Ok(Ok(line)) => println!("{line}"),
        Ok(Err(why)) => {
            let _ = fs::write(out.join("refused.txt"), one_line(&why));
            exit(2);
        }
        Err(p) => {
            let m = p
                .downcast_ref::<&str>()
                .map(|s| s.to_string())
                .or_else(|| p.downcast_ref::<String>().cloned())
                .unwrap_or_default();
            let _ = fs::write(out.join("refused.txt"), format!("panic: {}", one_line(&m)));
            exit(3);
        }
    }
}
