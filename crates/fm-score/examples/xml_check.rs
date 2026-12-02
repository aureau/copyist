//! `cargo run --release -p fm-score --example xml_check -- LIST`: compile every `.fmn` named in
//! LIST (a path a line) and check that the MusicXML reader's first half reads what came of it:
//! the source layer's pieces tile the text, each part's measure is a well-formed `<measure>`
//! and exactly what `write_measure` writes for it, the lenient XML layer ([`xml::read_lenient`], through `read::whole`)
//! takes every element, attribute and text with no gap and no unknown element, and the two agree on the parts and measures. A line a file: `PATH<TAB>ok`,
//! `PATH<TAB>refused` (the compiler refuses the text) or `PATH<TAB>FAIL <why>`; the counts on
//! stderr. `tools/same/xml_check.py` runs it over the frozen texts.

use fm_score::musicxml::{self, read, source::Source, xml};

fn check(text: &str) -> Result<(), String> {
    let (doc, _) = fm_score::fmn::parse(text).map_err(|_| "refused".to_owned())?;
    let out = musicxml::write(&doc).map_err(|_| "refused".to_owned())?;
    let src = Source::scan(&out).map_err(|e| format!("scan: {e}"))?;
    if src.whole() != out {
        return Err("scan: the pieces do not tile the text".into());
    }
    let x = read::whole(&out).map_err(|u| format!("read: {u}"))?;
    if x.parts.len() != src.parts().len() {
        return Err(format!(
            "{} parts read, {} scanned",
            x.parts.len(),
            src.parts().len()
        ));
    }
    let divisions = musicxml::divisions(&doc);
    for (pi, (xp, sp)) in x.parts.iter().zip(src.parts()).enumerate() {
        if xp.measures.len() != sp.measures.len() || xp.id != sp.id {
            return Err(format!(
                "part {}: {} measures read, {} scanned",
                pi + 1,
                xp.measures.len(),
                sp.measures.len()
            ));
        }
        for (bi, (xm, sm)) in xp.measures.iter().zip(&sp.measures).enumerate() {
            let at = format!("part {} measure {}", pi + 1, bi + 1);
            let piece = src.slice(&sm.body);
            let opt = roxmltree::ParsingOptions::default();
            match roxmltree::Document::parse_with_options(piece, opt) {
                Ok(d) if d.root_element().has_tag_name("measure") => {}
                Ok(_) => return Err(format!("{at}: the piece is not a <measure>")),
                Err(e) => return Err(format!("{at}: the piece is not XML: {e}")),
            }
            let mut anew = String::new();
            musicxml::write_measure(&mut anew, &doc, pi, bi, divisions)
                .map_err(|e| format!("{at}: write_measure: {e}"))?;
            if anew != piece {
                return Err(format!("{at}: the piece is not what write_measure writes"));
            }
            let inside = |r: &xml::Span, o: &xml::Span| o.start <= r.start && r.end <= o.end;
            if !inside(&xm.range, &sm.body) || xm.items.iter().any(|i| !inside(&i.range, &xm.range))
            {
                return Err(format!("{at}: a range outside its measure"));
            }
        }
    }
    Ok(())
}

fn main() {
    let list = std::env::args().nth(1).expect("usage: xml_check LIST");
    let list = std::fs::read_to_string(list).expect("reading the list");
    let (mut ok, mut refused, mut failed) = (0, 0, 0);
    let mut out = String::new();
    for path in list.lines().filter(|l| !l.trim().is_empty()) {
        let text = std::fs::read_to_string(path).expect("reading a .fmn");
        let said = match check(&text) {
            Ok(()) => {
                ok += 1;
                "ok".to_owned()
            }
            Err(e) if e == "refused" => {
                refused += 1;
                e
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
