//! A score read from a file written back: an untouched measure is the file's own bytes
//! (`docs/design/score-model.md`, "The source layer").
//!
//! [`write`] puts the file back together piece by piece: its header, each part's opening, each
//! measure (its bytes, or where an edit reached it, the measure written anew in the file's
//! divisions), each part's closing, its tail. [`write_anew`] writes the whole score anew, as
//! the compiler does. [`check_measure`] says whether a measure may be written anew: written
//! unedited it must be its bytes, else the reader misread it and it is closed.

use crate::model::{Closed, Item, Score, Why};
use std::fmt;

/// Why a score could not be written: where (part and measure, from 0, when in one) and what.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpliceError {
    pub part: Option<usize>,
    pub bar: Option<usize>,
    pub what: String,
}

impl fmt::Display for SpliceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match (self.part, self.bar) {
            (Some(p), Some(b)) => write!(f, "part {}, measure {}: {}", p + 1, b + 1, self.what),
            (Some(p), None) => write!(f, "part {}: {}", p + 1, self.what),
            _ => write!(f, "{}", self.what),
        }
    }
}

impl std::error::Error for SpliceError {}

fn error(part: Option<usize>, bar: Option<usize>, what: impl Into<String>) -> SpliceError {
    SpliceError {
        part,
        bar,
        what: what.into(),
    }
}

/// The score as MusicXML: where it was read from a file, the file's bytes but in the measures
/// an edit reached ([`Score::set_anew`]), which are written anew in the file's divisions; else
/// written anew whole ([`write_anew`]).
///
/// Round 1 keeps the file's shape: the score must have the parts and bars the file has, and a
/// measure written anew must fit the file's divisions (a note that needs finer ones is refused,
/// not written in other divisions: the other measures' bytes would no longer agree).
pub fn write(score: &Score) -> Result<String, SpliceError> {
    let Some(src) = score.source() else {
        return write_anew(score);
    };
    let divisions = src
        .divisions()
        .ok_or_else(|| error(None, None, "the source has no divisions"))?;
    if src.parts().len() != score.parts.len() {
        return Err(error(None, None, "the score's parts are not the file's"));
    }
    let mut x = String::with_capacity(src.text().len());
    x.push_str(src.header());
    for (pi, part) in src.parts().iter().enumerate() {
        if part.measures.len() != score.bars.len() {
            let what = "the score's bars are not the file's measures";
            return Err(error(Some(pi), None, what));
        }
        x.push_str(src.slice(&part.open));
        for (bi, m) in part.measures.iter().enumerate() {
            x.push_str(src.slice(&m.lead));
            if score.is_anew(pi, bi) {
                x.push_str(&measure_anew(score, pi, bi, divisions)?);
            } else {
                x.push_str(src.slice(&m.body));
            }
        }
        x.push_str(src.slice(&part.close));
    }
    x.push_str(src.tail());
    Ok(x)
}

/// The score written anew whole, as the compiler writes it (`musicxml::write`).
pub fn write_anew(score: &Score) -> Result<String, SpliceError> {
    super::write(score).map_err(|e| error(None, None, e.to_string()))
}

/// A part's measure written anew in `divisions` to the quarter note, if every note in it fits.
fn measure_anew(
    score: &Score,
    pi: usize,
    bi: usize,
    divisions: i64,
) -> Result<String, SpliceError> {
    for (_, items) in score.parts[pi].voices_placed(bi) {
        for it in items {
            let Item::Note(n) = it else { continue };
            let ev = &score.notes[*n];
            let fits = |q: crate::Q| divisions % q.d() == 0;
            if !fits(ev.onset) || !fits(ev.dur) {
                return Err(error(
                    Some(pi),
                    Some(bi),
                    format!("a note needs finer divisions than the file's {divisions}"),
                ));
            }
        }
    }
    let mut x = String::new();
    super::write_measure(&mut x, score, pi, bi, divisions)
        .map_err(|e| error(Some(pi), Some(bi), e.to_string()))?;
    Ok(x)
}

/// Whether part `part`'s measure of bar `bar` may be written anew: written unedited, it is its
/// bytes in the file. Where it is not, the reader misread it: it is closed ([`Why::Misread`]).
/// A closed measure says why it is; a score not read from a file has every measure open.
pub fn check_measure(score: &mut Score, part: usize, bar: usize) -> Result<(), Closed> {
    if let Some(c) = score.closed(part, bar) {
        return Err(c.clone());
    }
    let Some(src) = score.source() else {
        return Ok(());
    };
    let Some(bytes) = src.measure(part, bar) else {
        return Err(Closed {
            why: Why::Unreadable,
            what: "no such measure in the file".into(),
            at: None,
        });
    };
    let divisions = src.divisions().unwrap_or(1);
    let what = match measure_anew(score, part, bar, divisions) {
        Ok(x) if x == bytes => return Ok(()),
        Ok(x) => format!(
            "written anew it is otherwise: {}",
            super::read::first_difference(bytes, &x)
        ),
        Err(e) => e.what,
    };
    let closed = Closed {
        why: Why::Misread,
        what,
        at: None,
    };
    score.close(part, bar, closed.clone());
    Err(closed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Kind;
    use crate::musicxml::read::read;

    const HEAD: &str = "title: T\npart V \"Voice\" voice\nkey 0 major\ntime 2/4\n";

    fn compiled(body: &str) -> String {
        let (score, _) = crate::fmn::parse(&format!("{HEAD}{body}")).unwrap();
        crate::musicxml::write(&score).unwrap()
    }

    fn first_note(score: &Score, bi: usize) -> usize {
        score.parts[0].measures[bi].voices[&(1, 1)]
            .iter()
            .find_map(|i| match i {
                Item::Note(n) => Some(*n),
                Item::Dir(_) => None,
            })
            .unwrap()
    }

    #[test]
    fn a_file_with_a_comment_and_a_header_element_no_field_takes_is_written_back_whole() {
        let x = compiled("bar 1\nV: c4/4 d4/4\nbar 2\nV: e4/2\n");
        let at = x.find("    <measure number=\"2\"").unwrap();
        let mut odd = x.clone();
        odd.insert_str(at, "    <!-- the second bar -->\n");
        let pl = odd.find("  <part-list>").unwrap();
        odd.insert_str(
            pl,
            "  <defaults><scaling><millimeters>7</millimeters><tenths>40</tenths></scaling></defaults>\n",
        );
        let score = read(&odd).unwrap();
        assert_eq!(write(&score).unwrap(), odd);
        // (written anew, the comment and the defaults are gone)
        assert_eq!(write_anew(&score).unwrap(), x);
    }

    #[test]
    fn a_measure_marked_anew_is_written_anew_and_the_rest_kept() {
        let x = compiled("bar 1\nV: c4/4 d4/4\nbar 2\nV: e4/2\n");
        let mut score = read(&x).unwrap();
        assert_eq!(check_measure(&mut score, 0, 1), Ok(()));
        // the second bar's note changed, and the bar marked
        let n = first_note(&score, 1);
        if let Kind::Pitches(ps) = &mut score.notes[n].kind {
            ps[0].step = 'F';
        }
        assert_eq!(
            write(&score).unwrap(),
            x,
            "unmarked, the bytes are the file's"
        );
        score.set_anew(0, 1);
        let out = write(&score).unwrap();
        assert_eq!(out, x.replace("<step>E</step>", "<step>F</step>"));
        assert!(score.gaps().is_empty());
    }

    #[test]
    fn a_measure_that_is_not_its_bytes_written_anew_is_closed() {
        let x = compiled("bar 1\nV: c4/4 d4/4\n");
        let mut score = read(&x).unwrap();
        let n = first_note(&score, 0);
        if let Kind::Pitches(ps) = &mut score.notes[n].kind {
            ps[0].step = 'A';
        }
        let closed = check_measure(&mut score, 0, 0).unwrap_err();
        assert_eq!(closed.why, Why::Misread);
        assert_eq!(score.gaps().len(), 1);
        assert_eq!(check_measure(&mut score, 0, 0), Err(closed));
    }

    #[test]
    fn a_score_not_read_from_a_file_is_written_anew() {
        let (score, _) = crate::fmn::parse(&format!("{HEAD}bar 1\nV: c4/2\n")).unwrap();
        assert_eq!(
            write(&score).unwrap(),
            crate::musicxml::write(&score).unwrap()
        );
    }
}
