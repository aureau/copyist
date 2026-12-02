//! `cargo run -p fm-score --example facts -- FILE...`: every part-measure of a MusicXML file as
//! its musical facts (`fm_score::musicxml::facts`, the facts of `fmngaps/barfacts.py`), one
//! line a fact, prefixed `part<TAB>bar-index<TAB>` (both from 0), in the order the measure's
//! facts come. A measure whose facts cannot be taken prints one line,
//! `part<TAB>bar<TAB>ERROR <why>`. A line break or a tab inside a word is written `\n`, `\t`. With several files, each is headed `== FILE`.
//!
//! Each part is read as barfacts reads it: the divisions run on from measure to measure (1
//! until a measure states them), the first measure says no key, time or clef.

use fm_score::musicxml::facts::{of_measure, FactsIn};

fn main() {
    let files: Vec<String> = std::env::args().skip(1).collect();
    if files.is_empty() {
        eprintln!("usage: facts FILE...");
        std::process::exit(2);
    }
    let many = files.len() > 1;
    let mut out = String::new();
    for f in &files {
        if many {
            out.push_str(&format!("== {f}\n"));
        }
        if let Err(e) = facts(f, &mut out) {
            out.push_str(&format!("ERROR {e}\n"));
        }
    }
    print!("{out}");
}

fn facts(path: &str, out: &mut String) -> Result<(), String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let text = String::from_utf8(bytes).map_err(|e| e.to_string())?;
    let text = text.trim_start_matches('\u{feff}');
    let opts = roxmltree::ParsingOptions {
        allow_dtd: true,
        ..Default::default()
    };
    let doc = roxmltree::Document::parse_with_options(text, opts).map_err(|e| e.to_string())?;
    let parts = doc
        .root_element()
        .children()
        .filter(|c| c.has_tag_name("part"));
    for (pi, part) in parts.enumerate() {
        let mut divisions = 1;
        let measures = part.children().filter(|c| c.has_tag_name("measure"));
        for (bi, m) in measures.enumerate() {
            let cx = FactsIn {
                divisions,
                first: bi == 0,
            };
            match of_measure(&text[m.range()], &cx, false, None) {
                Ok((fs, d)) => {
                    divisions = d;
                    for f in fs {
                        // (a line a fact: a line break or a tab in a word is written escaped)
                        let f = f.to_string().replace('\n', "\\n").replace('\t', "\\t");
                        out.push_str(&format!("{pi}\t{bi}\t{f}\n"));
                    }
                }
                Err(e) => out.push_str(&format!("{pi}\t{bi}\tERROR {e}\n")),
            }
        }
    }
    Ok(())
}
