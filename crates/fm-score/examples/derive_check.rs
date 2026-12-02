//! `cargo run --release -p fm-score --example derive_check -- LIST`: compile every `.fmn` named in
//! LIST (a path a line) and check that deriving needs nothing of the pairing: with everything
//! derived wiped (each note's `Derived`, each mark's `DerivedMark`, the implied rests, the
//! onsets, lengths and marks' places, the stored carries, and every span's number made wrong),
//! `derive::derive_all` gives back what is written byte for byte, the same carries and the same
//! said layer (`said::dump`: deriving says nothing); and on the score as compiled,
//! `derive::derive_from(k, k)` derives bar `k` alone and changes no byte, for a few `k`. A line
//! a file: `PATH<TAB>ok`, `PATH<TAB>refused` (the compiler refuses the text) or
//! `PATH<TAB>FAIL <why>`; the counts on stderr. `tools/same/derive_check.py` runs it over the
//! frozen texts.

use fm_score::derive;
use fm_score::model::{Derived, Item, Score};
use fm_score::musicxml;
use fm_score::said;
use fm_score::Q;

/// Everything derived of `score` wiped, and every span's number wrong.
fn wipe(score: &mut Score) {
    score.derived = vec![Derived::default(); score.notes.len()];
    score.derived_marks.clear();
    score.carries.clear();
    for n in &mut score.notes {
        (n.onset, n.dur) = (Q::ZERO, Q::ZERO);
    }
    for p in &mut score.parts {
        for m in &mut p.measures {
            m.implied.clear();
            for item in m.voices.values_mut().flatten() {
                if let Item::Dir(d) = item {
                    d.at = Q::ZERO;
                }
            }
        }
    }
    for i in 0..score.spans.iter().count() {
        score.spans.set_number(i, 99);
    }
}

fn check(text: &str) -> Result<(), String> {
    let (score, _) = fm_score::fmn::parse(text).map_err(|_| "refused".to_owned())?;
    let out = musicxml::write(&score).map_err(|_| "refused".to_owned())?;
    let said = said::dump(&score);
    // derived anew from nothing derived
    let mut anew = score.clone();
    wipe(&mut anew);
    if said::dump(&anew) != said {
        return Err("wiping changed the said layer".into());
    }
    derive::derive_all(&mut anew).map_err(|e| format!("derive_all: {e:#}"))?;
    if said::dump(&anew) != said {
        return Err("derive_all changed the said layer".into());
    }
    if anew.carries != score.carries {
        let at = (anew.carries.iter().zip(&score.carries)).position(|(a, b)| a != b);
        return Err(format!(
            "derive_all's carries differ ({} and {} stored; the first differing after bar {at:?})",
            anew.carries.len(),
            score.carries.len()
        ));
    }
    let again = musicxml::write(&anew).map_err(|e| format!("write after derive_all: {e:#}"))?;
    if again != out {
        let at = again
            .bytes()
            .zip(out.bytes())
            .position(|(a, b)| a != b)
            .unwrap_or(again.len().min(out.len()));
        return Err(format!(
            "derive_all writes otherwise (from byte {at} of {})",
            out.len()
        ));
    }
    // one bar derived again on the score as compiled
    let bars = score.bars.len();
    let mut ks = vec![0, bars / 2, bars - 1];
    ks.dedup();
    for k in ks {
        let mut one = score.clone();
        let done =
            derive::derive_from(&mut one, k, k).map_err(|e| format!("derive_from {k}: {e:#}"))?;
        if done != (k..k + 1) {
            return Err(format!("derive_from {k} derived the bars {done:?}"));
        }
        if one.notes.len() != score.notes.len() || one.carries != score.carries {
            return Err(format!("derive_from {k} changed the notes or the carries"));
        }
        let again =
            musicxml::write(&one).map_err(|e| format!("write after derive_from {k}: {e:#}"))?;
        if again != out {
            return Err(format!("derive_from {k} writes otherwise"));
        }
    }
    Ok(())
}

fn main() {
    let list = std::env::args().nth(1).expect("usage: derive_check LIST");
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
