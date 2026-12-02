//! `.fmn` text into a `Score`: its lines parsed, then its bars placed one after another: each
//! checked (its voices fill it), paired (its ties, slurs, hairpins and lines made spans, its
//! words given to their notes) and derived ([`crate::derive::derive_bar`]).

pub(crate) mod parse;
pub(crate) mod place;
pub(crate) mod print;

pub use parse::{parse_line, parse_lines, strip_comment, BarWords, LyricLine, OpenBar, Words};
pub use place::{check_and_place, finish_place, place_bars, PlaceState};
pub use print::{print, print_bar, print_staff};

use crate::model::Score;

/// A `.fmn` text as a score, or why it is not one: a [`Refusal`](crate::refusal::Refusal),
/// its sentence as `fm-transcribe`'s `compile` has always said it. With the score come the
/// warnings: what was left out and said.
///
/// The bars are placed one after another, each wholly before the next is looked at (its fill
/// checked, its ties, slurs and lines paired, its words given to their notes, then its
/// accidentals, beams and stems derived), so the first refusal is the first bar's.
pub fn parse(text: &str) -> crate::refusal::Result<(Score, Vec<String>)> {
    let mut score = Score::new();
    let mut words = Words::default();
    parse_lines(text, &mut score, &mut words)?;
    let mut warnings = Vec::new();
    check_and_place(&mut score, &words, &mut warnings)?;
    Ok((score, warnings))
}
