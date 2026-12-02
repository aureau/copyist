//! `cargo run --release -p fm-score --example read_check -- LIST`: compile every `.fmn` named in
//! LIST (a path a line) and check the MusicXML reader's laws on what came of it. With `x` the
//! MusicXML the compiler writes for the text and `s = read(x)`:
//!
//! - R1: `splice::write(s)` is `x`, byte for byte;
//! - R2: `splice::write_anew(s)` is `x`, and each part's measure written alone
//!   (`write_measure`) is its piece of `x`;
//! - every measure passes `splice::check_measure` (none is closed);
//! - and apart, whether it is sayable: `write(parse(print(s)))` is `x`.
//!
//! A line a file: `PATH<TAB>ok` (all four), `PATH<TAB>unsayable <kind>: <why>` (R1, R2 and the
//! measures hold; `<kind>` is one of `print`, `refused`, `otherwise`), `PATH<TAB>refused` (the
//! compiler refuses the text) or `PATH<TAB>FAIL <law>: <why>`; the counts on stderr.
//! `tools/same/read_check.py` runs it over the frozen texts.
//!
//! `read_check --show PATH`: for one file, what each law says, and the printed text.

use fm_score::fmn;
use fm_score::musicxml::{self, read, source::Source, splice};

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

enum Said {
    Ok,
    Refused,
    Unsayable(&'static str, String),
}

fn check(text: &str) -> Result<Said, String> {
    let Ok((doc, _)) = fmn::parse(text) else {
        return Ok(Said::Refused);
    };
    let Ok(x) = musicxml::write(&doc) else {
        return Ok(Said::Refused);
    };
    let mut s = read::read(&x).map_err(|e| format!("read: {e}"))?;
    let r1 = splice::write(&s).map_err(|e| format!("R1: {e}"))?;
    if r1 != x {
        return Err(format!("R1: {}", first_difference(&r1, &x)));
    }
    let r2 = splice::write_anew(&s).map_err(|e| format!("R2: {e}"))?;
    if r2 != x {
        return Err(format!("R2: {}", first_difference(&r2, &x)));
    }
    let src = Source::scan(&x).map_err(|e| format!("scan: {e}"))?;
    let divisions = musicxml::divisions(&s);
    for pi in 0..s.parts.len() {
        for bi in 0..s.bars.len() {
            let mut m = String::new();
            musicxml::write_measure(&mut m, &s, pi, bi, divisions)
                .map_err(|e| format!("R2: part {} measure {}: {e}", pi + 1, bi + 1))?;
            let piece = src.measure(pi, bi).unwrap_or_default();
            if m != piece {
                let d = first_difference(&m, piece);
                return Err(format!("R2: part {} measure {}: {d}", pi + 1, bi + 1));
            }
        }
    }
    for pi in 0..s.parts.len() {
        for bi in 0..s.bars.len() {
            if let Err(c) = splice::check_measure(&mut s, pi, bi) {
                let at = format!("part {} measure {}", pi + 1, bi + 1);
                return Err(format!("check_measure: {at}: {:?} {}", c.why, c.what));
            }
        }
    }
    let printed = match fmn::print(&s) {
        Ok(p) => p,
        Err(e) => return Ok(Said::Unsayable("print", format!("{e:#}"))),
    };
    let again = match fmn::parse(&printed) {
        Ok((again, _)) => again,
        Err(e) => return Ok(Said::Unsayable("refused", format!("{e:#}"))),
    };
    match musicxml::write(&again) {
        Ok(y) if y == x => Ok(Said::Ok),
        Ok(y) => Ok(Said::Unsayable("otherwise", first_difference(&y, &x))),
        Err(e) => Ok(Said::Unsayable("refused", format!("not written: {e:#}"))),
    }
}

fn show(path: &str) {
    let text = std::fs::read_to_string(path).expect("reading a .fmn");
    match check(&text) {
        Ok(Said::Ok) => println!("# ok"),
        Ok(Said::Refused) => return println!("# refused by the compiler"),
        Ok(Said::Unsayable(k, why)) => println!("# unsayable {k}: {why}"),
        Err(e) => println!("# FAIL {e}"),
    }
    let (doc, _) = fmn::parse(&text).expect("compiled");
    let x = musicxml::write(&doc).expect("written");
    if let Ok(s) = read::read(&x) {
        match fmn::print(&s) {
            Ok(p) => {
                println!("{p}");
                // where the printed text compiles otherwise: the lines around it
                if let Ok(y) = fmn::parse(&p).map(|(a, _)| musicxml::write(&a)) {
                    let y = y.unwrap_or_default();
                    let (lx, ly): (Vec<&str>, Vec<&str>) =
                        (x.lines().collect(), y.lines().collect());
                    if let Some(i) = (0..lx.len().max(ly.len())).find(|&i| lx.get(i) != ly.get(i)) {
                        for j in i.saturating_sub(8)..(i + 3).min(lx.len().max(ly.len())) {
                            println!("# file:     {}", lx.get(j).unwrap_or(&""));
                            println!("# printed:  {}", ly.get(j).unwrap_or(&""));
                        }
                    }
                }
            }
            Err(e) => println!("# print: {e:#}"),
        }
        let (d1, d0) = (fm_score::said::dump(&s), fm_score::said::dump(&doc));
        let (l1, l0): (Vec<&str>, Vec<&str>) = (d1.lines().collect(), d0.lines().collect());
        if let Some(i) = (0..l1.len().max(l0.len())).find(|&i| l1.get(i) != l0.get(i)) {
            println!("# the said layers differ from dump line {}:", i + 1);
            for j in i.saturating_sub(2)..(i + 4).min(l0.len().max(l1.len())) {
                println!("#   read:   {}", l1.get(j).unwrap_or(&""));
                println!("#   parsed: {}", l0.get(j).unwrap_or(&""));
            }
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("--show") {
        return show(args.get(1).expect("usage: read_check --show PATH"));
    }
    let list = args.first().expect("usage: read_check LIST | --show PATH");
    let list = std::fs::read_to_string(list).expect("reading the list");
    let (mut ok, mut unsayable, mut refused, mut failed) = (0, 0, 0, 0);
    let mut out = String::new();
    for path in list.lines().filter(|l| !l.trim().is_empty()) {
        let text = std::fs::read_to_string(path).expect("reading a .fmn");
        let said = match check(&text) {
            Ok(Said::Ok) => {
                ok += 1;
                "ok".to_owned()
            }
            Ok(Said::Refused) => {
                refused += 1;
                "refused".to_owned()
            }
            Ok(Said::Unsayable(kind, why)) => {
                unsayable += 1;
                format!("unsayable {kind}: {}", why.replace(['\n', '\r', '\t'], " "))
            }
            Err(e) => {
                failed += 1;
                format!("FAIL {}", e.replace(['\n', '\r', '\t'], " "))
            }
        };
        out.push_str(&format!("{path}\t{said}\n"));
    }
    print!("{out}");
    eprintln!("{ok} ok, {unsayable} unsayable, {failed} failed, {refused} refused");
}
