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
//! - with no measure closed, `OUTDIR/printed.fmn` and `OUTDIR/bare.musicxml` (written anew
//!   with every hint dropped) (`OUTDIR/unprintable.txt` with the reason if
//!   the printer refuses);
//! - one line on stdout: `bars N part-measures M closed-gap A closed-misread B
//!   closed-unreadable C R1 ok|FAIL printed yes|no`.

use fm_score::fmn;
use fm_score::model::Why;
use fm_score::musicxml::{read, splice};
use std::fmt::Write as _;
use std::fs;
use std::path::Path;
use std::process::exit;

/// A text on one line, tabs and line ends as spaces.
fn one_line(s: &str) -> String {
    s.split(['\t', '\r', '\n']).collect::<Vec<_>>().join(" ")
}

fn run(text: &str, out: &Path) -> Result<String, String> {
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
    let closed = gap + misread + unreadable;

    // The printed text, where nothing is closed.
    let mut printed = false;
    if closed == 0 {
        match fmn::print(&s) {
            Ok(p) => {
                w("printed.fmn", &p)?;
                printed = true;
            }
            Err(e) => w("unprintable.txt", &format!("{e:#}"))?,
        }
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
        let mut bare = s.clone();
        bare.given.clear();
        bare.given_marks.clear();
        bare.given_spans.clear();
        for p in &mut bare.parts {
            for m in &mut p.measures {
                m.given = None;
            }
        }
        if let Ok(x) = splice::write(&bare) {
            w("bare.musicxml", &x)?;
        }
    }
    let pm: usize = s.parts.iter().map(|p| p.measures.len()).sum();
    Ok(format!(
        "bars {bars} part-measures {pm} closed-gap {gap} closed-misread {misread} \
         closed-unreadable {unreadable} R1 {} printed {}",
        if r1 { "ok" } else { "FAIL" },
        if printed { "yes" } else { "no" }
    ))
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    if a.len() != 3 {
        eprintln!("usage: read_foreign FILE OUTDIR");
        exit(2);
    }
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
    let done = std::panic::catch_unwind(|| run(&text, out));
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
