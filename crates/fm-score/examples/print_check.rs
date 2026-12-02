//! `cargo run --release -p fm-score --example print_check -- LIST`: for every `.fmn` named in
//! LIST (a path a line), check the printer's laws on it. With `t` the text, `parse` the parser
//! and placing, `compile` that and the writer:
//!
//! 1. `compile(print(parse(t)))` gives the MusicXML of `compile(t)`, byte for byte, with the
//!    same counts (bars, notes, syllables) and the same warnings but for their line numbers;
//! 2. `said::dump(parse(print(parse(t))))` is `said::dump(parse(t))`;
//! 3. `print(parse(print(parse(t))))` is `print(parse(t))`: the normal form is a fixed point.
//!
//! A line a file: `PATH<TAB>ok`, `PATH<TAB>refused` (the compiler refuses the text itself) or
//! `PATH<TAB>FAIL <the law, and the first difference>`; the counts on stderr.
//! `tools/same/print_check.py` runs it over the frozen texts.
//!
//! `print_check --show PATH`: the printed text of one file, and for each law that fails, the
//! first lines that differ.

use fm_score::{fmn, musicxml, said};

/// What a text compiles to: the MusicXML, then the counts and the warnings (their line numbers
/// left out) as one text.
fn compiled(
    score: &fm_score::model::Score,
    warnings: &[String],
) -> Result<(String, String), String> {
    let xml = musicxml::write(score).map_err(|e| format!("{e:#}"))?;
    let notes = score
        .notes
        .iter()
        .filter(|n| matches!(n.kind, fm_score::model::Kind::Pitches(_)))
        .count();
    let syllables: usize = score
        .notes
        .iter()
        .map(|n| n.lyrics.values().filter(|l| !l.text.is_empty()).count())
        .sum();
    let mut said = format!(
        "{} bars, {notes} notes, {syllables} syllables\n",
        score.bars.len()
    );
    for w in warnings {
        said.push_str(&without_line_numbers(w));
        said.push('\n');
    }
    Ok((xml, said))
}

/// `line 12` as `line #`.
fn without_line_numbers(w: &str) -> String {
    let mut out = String::new();
    let mut rest = w;
    while let Some(i) = rest.find("line ") {
        out.push_str(&rest[..i + 5]);
        rest = &rest[i + 5..];
        let digits = rest.chars().take_while(char::is_ascii_digit).count();
        if digits > 0 {
            out.push('#');
            rest = &rest[digits..];
        }
    }
    out.push_str(rest);
    out
}

/// The first line where two texts differ, in a few words: each from a little before the first
/// character that differs.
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
                    .saturating_sub(20);
                let cut = |s: &str| -> String {
                    let s: String = s.chars().skip(at).take(60).collect();
                    s.replace('\t', " ")
                };
                return format!("line {i}: {:?} against {:?}", cut(x), cut(y));
            }
        }
    }
}

/// The laws on one text: `Ok(None)` when it is refused, `Ok(Some(printed))` when all hold.
fn check(text: &str) -> Result<Option<String>, String> {
    let Ok((score, warnings)) = fmn::parse(text) else {
        return Ok(None);
    };
    let Ok(was) = compiled(&score, &warnings) else {
        return Ok(None);
    };
    let printed = fmn::print(&score).map_err(|e| format!("print: {e:#}"))?;
    let (again, warned) =
        fmn::parse(&printed).map_err(|e| format!("law 1: the printed text is refused: {e:#}"))?;
    let is = compiled(&again, &warned).map_err(|e| format!("law 1: not written: {e}"))?;
    if is.0 != was.0 {
        return Err(format!(
            "law 1: MusicXML {}",
            first_difference(&is.0, &was.0)
        ));
    }
    if is.1 != was.1 {
        return Err(format!(
            "law 1: counts or warnings {}",
            first_difference(&is.1, &was.1)
        ));
    }
    let (d1, d0) = (said::dump(&again), said::dump(&score));
    if d1 != d0 {
        return Err(format!("law 2: {}", first_difference(&d1, &d0)));
    }
    let twice = fmn::print(&again).map_err(|e| format!("fixed point: print: {e:#}"))?;
    if twice != printed {
        return Err(format!(
            "fixed point: {}",
            first_difference(&twice, &printed)
        ));
    }
    Ok(Some(printed))
}

fn show(path: &str) {
    let text = std::fs::read_to_string(path).expect("reading a .fmn");
    let (score, _) = match fmn::parse(&text) {
        Ok(s) => s,
        Err(e) => return println!("refused: {e:#}"),
    };
    let printed = match fmn::print(&score) {
        Ok(p) => p,
        Err(e) => return println!("print: {e:#}"),
    };
    println!("{printed}");
    match check(&text) {
        Ok(_) => println!("# ok"),
        Err(e) => println!("# FAIL {e}"),
    }
    if let Ok((again, _)) = fmn::parse(&printed) {
        let (d1, d0) = (said::dump(&again), said::dump(&score));
        let (l1, l0): (Vec<&str>, Vec<&str>) = (d1.lines().collect(), d0.lines().collect());
        if let Some(i) = (0..l1.len().max(l0.len())).find(|&i| l1.get(i) != l0.get(i)) {
            println!("# the said layers differ from dump line {}:", i + 1);
            for j in i.saturating_sub(3)..(i + 4).min(l0.len().max(l1.len())) {
                println!("#   printed: {}", l1.get(j).unwrap_or(&""));
                println!("#   text:    {}", l0.get(j).unwrap_or(&""));
            }
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("--show") {
        return show(args.get(1).expect("usage: print_check --show PATH"));
    }
    let list = args.first().expect("usage: print_check LIST | --show PATH");
    let list = std::fs::read_to_string(list).expect("reading the list");
    let (mut ok, mut refused, mut failed) = (0, 0, 0);
    let mut out = String::new();
    for path in list.lines().filter(|l| !l.trim().is_empty()) {
        let text = std::fs::read_to_string(path).expect("reading a .fmn");
        let said = match check(&text) {
            Ok(Some(_)) => {
                ok += 1;
                "ok".to_owned()
            }
            Ok(None) => {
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
    eprintln!("{ok} ok, {failed} failed, {refused} refused");
}
