//! A score read from a file written back: an untouched measure is the file's own bytes
//! (`docs/design/score-model.md`, "The source layer").
//!
//! [`write`] puts the file back together piece by piece: its header, each part's opening, each
//! measure (its bytes, or where an edit reached it, the measure written anew in the file's
//! divisions), each part's closing, its tail. [`write_anew`] writes the whole score anew, as
//! the compiler does. [`check_measure`] says whether a measure may be written anew: written
//! unedited it must be its bytes, else the reader misread it and it is closed.

use crate::model::{Closed, Score, Why};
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
/// an edit reached ([`Score::set_anew`]), which are written anew into the divisions in force
/// where they stand ([`Source::divisions_into`](super::source::Source::divisions_into)); else
/// written anew whole ([`write_anew`]).
///
/// Round 1 keeps the file's shape: the score must have the parts and bars the file has. A
/// measure written anew whose lengths need finer divisions than the file's states its own and
/// closes by stating the file's again (`musicxml::write_measure`), so every other measure is
/// still its bytes.
pub fn write(score: &Score) -> Result<String, SpliceError> {
    let Some(src) = score.source() else {
        return write_anew(score);
    };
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
                let divisions = src.divisions_into(pi, bi).ok_or_else(|| {
                    error(Some(pi), Some(bi), "the source has no divisions for it")
                })?;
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

/// A part's measure written anew into `divisions` to the quarter note (in its own where they
/// do not fit it, closed by stating `divisions` again).
fn measure_anew(
    score: &Score,
    pi: usize,
    bi: usize,
    divisions: i64,
) -> Result<String, SpliceError> {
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
    let divisions = src.divisions_into(part, bar).unwrap_or(1);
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
    use crate::model::{Item, Kind};
    use crate::musicxml::read::read;
    use crate::musicxml::source::Source;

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

    // ---- a measure that needs finer divisions than the file's ----

    const HEAD4: &str =
        "title: T\npart P1 \"Voice\" voice\npart P2 \"Piano\" piano\nkey 0 major\ntime 4/4\n";

    /// A text in 4/4 compiled, and read back.
    fn read4(body: &str) -> (String, Score) {
        let (parsed, _) = crate::fmn::parse(&format!("{HEAD4}{body}")).unwrap();
        let x = crate::musicxml::write(&parsed).unwrap();
        let score = read(&x).unwrap_or_else(|e| panic!("{e}\n{x}"));
        (x, score)
    }

    /// The `k`th note of a voice (part `pi`, bar `bi`) replaced by three triplet eighths of its
    /// pitch, the bar derived again and marked anew.
    fn tripled(score: &mut Score, pi: usize, bi: usize, key: (u8, u8), k: usize) {
        let line = &score.parts[pi].measures[bi].voices[&key];
        let (at, n) = line
            .iter()
            .enumerate()
            .filter_map(|(i, it)| match it {
                Item::Note(n) => Some((i, *n)),
                Item::Dir(_) => None,
            })
            .nth(k)
            .unwrap();
        let mut items = Vec::new();
        for i in 0..3 {
            let mut ev = score.notes[n].clone();
            (ev.base, ev.dots) = (8, 0);
            ev.tuplets = vec![(3, 2, i == 0, i == 2)];
            let id = if i == 0 {
                score.notes[n] = ev;
                n
            } else {
                score.notes.push(ev);
                score.notes.len() - 1
            };
            items.push(Item::Note(id));
        }
        let line = score.parts[pi].measures[bi].voices.get_mut(&key).unwrap();
        line.splice(at..at + 1, items);
        crate::derive::derive_from(score, bi, bi).unwrap();
        score.set_anew(pi, bi);
    }

    /// The closing statement of `divisions`.
    fn closing(d: i64) -> String {
        format!("      <attributes><divisions>{d}</divisions></attributes>\n")
    }

    /// The edited score spliced into `x`: every measure not marked is its bytes; the file
    /// reads back to the edited score, is spliced back as itself (R1) and is so with any
    /// measure marked anew. Returns the spliced file.
    fn spliced(x: &str, score: &Score) -> String {
        let out = write(score).unwrap();
        let (before, after) = (Source::scan(x).unwrap(), Source::scan(&out).unwrap());
        for pi in 0..score.parts.len() {
            for bi in 0..score.bars.len() {
                if !score.is_anew(pi, bi) {
                    assert_eq!(after.measure(pi, bi), before.measure(pi, bi), "{pi} {bi}");
                }
            }
        }
        let again = read(&out).unwrap_or_else(|e| panic!("{e}\n{out}"));
        assert_eq!(crate::said::dump(&again), crate::said::dump(score));
        assert_eq!(write(&again).unwrap(), out, "R1");
        for pi in 0..score.parts.len() {
            for bi in 0..score.bars.len() {
                let mut one = read(&out).unwrap();
                assert_eq!(check_measure(&mut one, pi, bi), Ok(()), "{pi} {bi}");
                one.set_anew(pi, bi);
                assert_eq!(write(&one).unwrap(), out, "{pi} {bi} anew");
            }
        }
        out
    }

    /// Part `pi`'s measure `bi` of a file.
    fn measure_of(x: &str, pi: usize, bi: usize) -> String {
        Source::scan(x).unwrap().measure(pi, bi).unwrap().to_owned()
    }

    const QUARTERS: &str = "bar 1\nP1: c5/4 d5 e5 f5\nP2.1: c4/1\nP2.2: c3/1\n\
bar 2\nP1: g5/4 a5 b5 c6\nP2.1: d4/1\nP2.2: d3/1\n\
bar 3\nP1: c5/4 d5 e5 f5\nP2.1: e4/1\nP2.2: e3/1\n\
bar 4\nbarline final\nP1: g5/4 a5 b5 c6\nP2.1: f4/1\nP2.2: f3/1\n";

    #[test]
    fn a_middle_measure_with_a_triplet_opens_and_closes_with_its_divisions() {
        let (x, mut score) = read4(QUARTERS);
        assert!(x.contains("<divisions>1</divisions>"));
        tripled(&mut score, 0, 2, (1, 1), 1);
        let out = spliced(&x, &score);
        let m = measure_of(&out, 0, 2);
        let open =
            "    <measure number=\"3\">\n      <attributes><divisions>3</divisions></attributes>\n";
        assert!(m.starts_with(open), "{m}");
        assert!(
            m.ends_with(&format!("{}    </measure>\n", closing(1))),
            "{m}"
        );
        assert_eq!(m.matches("<duration>").count(), 6, "{m}");
        assert!(m.contains("<duration>1</duration><voice>1</voice><type>eighth</type>"));
        assert!(m.contains("<duration>3</duration>"));
    }

    #[test]
    fn the_first_and_the_last_measure_and_two_in_a_row() {
        // the first: it states the divisions anyway, and closes restating the file's
        let (x, mut score) = read4(QUARTERS);
        tripled(&mut score, 0, 0, (1, 1), 0);
        let out = spliced(&x, &score);
        let m = measure_of(&out, 0, 0);
        assert!(
            m.contains("<attributes><divisions>3</divisions><key>"),
            "{m}"
        );
        assert!(
            m.ends_with(&format!("{}    </measure>\n", closing(1))),
            "{m}"
        );
        let again = read(&out).unwrap();
        let src = again.source().unwrap();
        assert_eq!(src.divisions(), Some(3));
        assert_eq!(src.divisions_into(0, 0), Some(1));
        assert_eq!(src.divisions_into(1, 0), Some(1));
        // the last, under a final barline: the statement before it
        let (x, mut score) = read4(QUARTERS);
        tripled(&mut score, 0, 3, (1, 1), 3);
        let out = spliced(&x, &score);
        let m = measure_of(&out, 0, 3);
        let barline = m.find("<barline location=\"right\">").unwrap();
        let close = m.find(&closing(1)).unwrap();
        assert_eq!(close + closing(1).len() + "      ".len(), barline, "{m}");
        // two in a row, and a second edit of a file edited once
        let (x, mut score) = read4(QUARTERS);
        tripled(&mut score, 0, 1, (1, 1), 0);
        tripled(&mut score, 0, 2, (1, 1), 2);
        let out = spliced(&x, &score);
        assert_eq!(out.matches(&closing(1)).count(), 2);
        let mut again = read(&out).unwrap();
        tripled(&mut again, 0, 3, (1, 1), 0);
        let out2 = spliced(&out, &again);
        assert_eq!(out2.matches(&closing(1)).count(), 3);
    }

    #[test]
    fn a_trailing_forward_stands_after_the_closing_statement_in_the_files_divisions() {
        let body = QUARTERS.replace("bar 3\nP1: c5/4 d5 e5 f5", "bar 3\nP1: c5/4 d5 e5 s/4");
        let (x, mut score) = read4(&body);
        tripled(&mut score, 0, 2, (1, 1), 0);
        let out = spliced(&x, &score);
        let m = measure_of(&out, 0, 2);
        let fwd = "      <forward><duration>1</duration><voice>1</voice></forward>\n";
        assert!(m.contains(&format!("{}{fwd}", closing(1))), "{m}");
        // the space in triplets: not a <forward>, the statement after it
        let mut score = read(&x).unwrap();
        tripled(&mut score, 0, 2, (1, 1), 3);
        let out = spliced(&x, &score);
        let m = measure_of(&out, 0, 2);
        assert!(
            m.ends_with(&format!("{}    </measure>\n", closing(1))),
            "{m}"
        );
        assert!(!m.contains("<forward>"), "{m}");
    }

    #[test]
    fn two_staves_with_a_backup_and_a_voice_that_stops_early() {
        let body = QUARTERS.replace(
            "P2.1: d4/1\nP2.2: d3/1",
            "P2.1: d4/4 e4 f4 g4\nP2.1/2: b3/2 s/2\nP2.2: d3/1\nP2.2/2: b2/4 b2 s/2",
        );
        let (x, mut score) = read4(&body);
        tripled(&mut score, 1, 1, (1, 1), 2);
        let out = spliced(&x, &score);
        let m = measure_of(&out, 1, 1);
        let backup = "<backup><duration>12</duration></backup>";
        assert_eq!(m.matches(backup).count(), 3, "{m}");
        // (the trailing <forward> of the last voice in the file's divisions)
        assert!(m.contains(&format!("{}      <forward><duration>2", closing(1))));
        // a voice that stops early, last: its space a <forward> after the statement
        let (x, mut score) = read4(&body);
        tripled(&mut score, 1, 1, (2, 2), 0);
        let out = spliced(&x, &score);
        let m = measure_of(&out, 1, 1);
        assert!(
            m.contains("<attributes><divisions>3</divisions></attributes>"),
            "{m}"
        );
        assert_eq!(m.matches("<divisions>").count(), 2, "{m}");
        let fwd =
            "      <forward><duration>2</duration><voice>6</voice><staff>2</staff></forward>\n";
        assert!(
            m.ends_with(&format!("{}{fwd}    </measure>\n", closing(1))),
            "{m}"
        );
    }

    #[test]
    fn a_measure_that_needs_coarser_divisions_is_written_in_the_files() {
        let body = QUARTERS.replace(
            "bar 2\nP1: g5/4 a5 b5 c6",
            "bar 2\nP1: 3:2{ g5/8 a5 b5 } a5/4 b5 c6",
        );
        let (x, mut score) = read4(&body);
        assert!(x.contains("<divisions>3</divisions>"));
        let n = first_note(&score, 2);
        if let Kind::Pitches(ps) = &mut score.notes[n].kind {
            ps[0].step = 'G';
        }
        crate::derive::derive_from(&mut score, 2, 2).unwrap();
        score.set_anew(0, 2);
        let out = spliced(&x, &score);
        let m = measure_of(&out, 0, 2);
        assert!(!m.contains("<divisions>"), "{m}");
        assert!(m.contains("<duration>3</duration>"), "{m}");
    }
}
