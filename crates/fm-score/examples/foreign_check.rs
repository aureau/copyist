//! `cargo run --release -p fm-score --example foreign_check -- LIST`: compile every `.fmn` named
//! in LIST (a path a line) and check that the general front-end (`foreign`) hears what came of it
//! as the strict reader does. With `x` the MusicXML the compiler writes for a text:
//!
//! - `strict`: `read(x)` is the strict reader's score (`x` is the compiler's own);
//! - `foreign`: `read(y)`, where `y` is `x` with every id `P...` said `X...` (its parts, their
//!   instruments): the strict reader refuses a part not named `P1`, `P2` ..., so `y` is read by
//!   the general front-end, and nothing it hears depends on an id;
//! - the law: `heard` of both is the same, note for note (each note named by its place in the
//!   list, as `sound_check`'s `read` law names them), and so is `playing_order`.
//!
//! The measures of `y` the general front-end closes are counted, not failed: each is a gap of
//! its own (what `.fmn` says that the front-end cannot yet read back), and heard as written.
//!
//! A line a file: `PATH<TAB>ok<TAB>closed N`, `PATH<TAB>refused` (the compiler refuses the
//! text) or `PATH<TAB>FAIL <law>: <why>`; with `closed N` the first closed measure's reason.
//! The counts on stderr. `tools/same/foreign_check.py` runs it over
//! the frozen texts.
//!
//! `foreign_check --show PATH`: for one file, what the law says, and where the two first differ.
//!
//! `foreign_check --bars LIST`: the files of LIST whose bars the two readers measure differently
//! (`sound::bar_lengths`: a tie chain's `whole` length runs over them), with how many bars; with
//! `FOREIGN_CHECK_KIND` set, a line on stderr a bar saying only in what way (longer or shorter,
//! whether it is its time's length), never what is in it.

use fm_score::fmn;
use fm_score::musicxml::{self, read};
use fm_score::sound::{self, Heard};
use std::collections::HashMap;

/// `x` with every id `P...` said `X...`: a part, and the instruments named after it.
fn renamed(x: &str) -> String {
    x.replace(" id=\"P", " id=\"X")
}

/// `heard` with each note named by its place in the list (the readers give their own ids).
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
    /// The measures closed, and the first one's reason.
    Ok(usize, String),
    Refused,
}

fn check(text: &str) -> Result<Said, String> {
    let Ok((s, _)) = fmn::parse(text) else {
        return Ok(Said::Refused);
    };
    let Ok(x) = musicxml::write(&s) else {
        return Ok(Said::Refused);
    };
    let strict = read::read(&x).map_err(|e| format!("strict: {e}"))?;
    let y = renamed(&x);
    let foreign = read::read(&y).map_err(|e| format!("foreign: refused: {e}"))?;
    let gaps = foreign.gaps();
    let first = gaps
        .first()
        .map(|(pi, bi, c)| format!("part {pi} bar {bi}: {:?} {}", c.why, c.what))
        .unwrap_or_default();
    let closed = gaps.len();
    let (a, b) = (
        placed(&sound::heard(&foreign)),
        placed(&sound::heard(&strict)),
    );
    if a != b {
        return Err(format!("heard: {}", first_difference(&a, &b)));
    }
    let (a, b) = (
        sound::playing_order(&foreign),
        sound::playing_order(&strict),
    );
    if a != b {
        return Err(format!("order: {a:?} against {b:?}"));
    }
    Ok(Said::Ok(closed, first))
}

/// Where the two readers' bar lengths differ, counted: (parts, bars that differ).
fn bar_lengths_differ(text: &str) -> Option<usize> {
    let (s, _) = fmn::parse(text).ok()?;
    let x = musicxml::write(&s).ok()?;
    let strict = read::read(&x).ok()?;
    let foreign = read::read(&renamed(&x)).ok()?;
    let mut n = 0;
    for pi in 0..strict.parts.len().min(foreign.parts.len()) {
        let (a, b) = (
            sound::bar_lengths(&strict, pi),
            sound::bar_lengths(&foreign, pi),
        );
        n += (0..a.len().max(b.len()))
            .filter(|&i| a.get(i) != b.get(i))
            .count();
        if std::env::var("FOREIGN_CHECK_KIND").is_ok() {
            for i in (0..a.len().max(b.len())).filter(|&i| a.get(i) != b.get(i)) {
                let t = |sc: &fm_score::model::Score| {
                    sc.carries
                        .get(i)
                        .map(|c| c.time.of(&sc.parts[pi].id, 1).length())
                };
                let (la, lb) = (a.get(i).copied(), b.get(i).copied());
                eprintln!(
                    "kind: strict {} foreign (lengths {:?}), strict=its time {}, foreign=its time {}, same bar count {}, last bar {}, first bar {}",
                    if la.zip(lb).is_some_and(|(x, y)| y.lt(x)) { ">" } else { "<" }, (la.is_some(), lb.is_some()),
                    la == t(&strict), lb == t(&foreign), a.len() == b.len(), i + 1 == a.len(), i == 0
                );
            }
        }
    }
    Some(n)
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("--bars") {
        let list = std::fs::read_to_string(args.get(1).expect("usage: --bars LIST")).unwrap();
        for path in list.lines().filter(|l| !l.trim().is_empty()) {
            let text = std::fs::read_to_string(path).unwrap();
            if let Some(n) = bar_lengths_differ(&text).filter(|&n| n > 0) {
                println!("{path}	{n}");
            }
        }
        return;
    }
    if args.first().map(String::as_str) == Some("--show") {
        let path = args.get(1).expect("usage: foreign_check --show PATH");
        let text = std::fs::read_to_string(path).expect("reading a .fmn");
        match check(&text) {
            Ok(Said::Ok(n, first)) => println!("# ok, {n} measures closed {first}"),
            Ok(Said::Refused) => println!("# refused by the compiler"),
            Err(e) => println!("# FAIL {e}"),
        }
        return;
    }
    let list = args
        .first()
        .expect("usage: foreign_check LIST | --show PATH");
    let list = std::fs::read_to_string(list).expect("reading the list");
    let (mut ok, mut refused, mut failed, mut closed) = (0, 0, 0, 0);
    let mut out = String::new();
    for path in list.lines().filter(|l| !l.trim().is_empty()) {
        let text = std::fs::read_to_string(path).expect("reading a .fmn");
        let said = match check(&text) {
            Ok(Said::Ok(n, first)) => {
                ok += 1;
                closed += n;
                format!("ok\tclosed {n} {}", first.replace(['\n', '\r', '\t'], " "))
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
        out.push_str(&format!("{path}\t{said}\n"));
    }
    print!("{out}");
    eprintln!("{ok} ok ({closed} measures closed), {failed} failed, {refused} refused");
}
