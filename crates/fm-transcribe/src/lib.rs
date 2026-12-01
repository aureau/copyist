//! `fermata-cli transcribe`: a score written out by hand in a small text
//! format (`.fmn`, "Fermata notes"; the format is `docs/transcribing.md`)
//! compiled to MusicXML, with every check a hand transcription needs made
//! on the way: each voice fills its bar, each bar's lyrics fit its sung
//! notes, every tie lands on its pitch, slurs and hairpins close.
//!
//! The compiler writes what an engraver needs and what a reader can
//! check: the accidentals shown (from the key and the bar's earlier
//! notes, never typed), the beams (by the beat, unless the line groups
//! them with `[` `]`), stems apart where two voices share a staff, a
//! syllable's `<syllabic>` from its hyphens, and the source's systems as
//! `<print new-system>` so a proof engraving lines up with the scan.
//! The output is a function of the text alone (no date, no randomness),
//! so a committed `score.musicxml` is checked against its `.fmn` by
//! `tests/transcribed.rs`.

use std::fmt::Write as _;
use std::ops::{Add as _, Mul as _};

use anyhow::Result;

mod checker;
#[cfg(test)]
mod gap_tests;
#[cfg(feature = "keep")]
pub mod keep;
mod parse;
mod place;
mod rewrite;
mod tables;
#[cfg(test)]
mod tests;
mod write;
pub use checker::Checker;
pub use fm_score::Q;
pub use rewrite::{replace_bars, BarText};
pub use write::is_chord_symbol;

use fm_score::model::*;
use fm_score::{gcd, lcm};
use parse::*;
use place::*;
use tables::*;
use write::*;

/// What the compiler made, with what is worth saying about it.
pub struct Compiled {
    pub musicxml: String,
    pub bars: usize,
    pub notes: usize,
    pub syllables: usize,
    pub warnings: Vec<String>,
}

/// Compile `.fmn` text to MusicXML.
pub fn compile(text: &str) -> Result<Compiled> {
    let made = compile_text(text);
    #[cfg(feature = "keep")]
    keep::compiled(text, &made);
    made
}

fn compile_text(text: &str) -> Result<Compiled> {
    let mut doc = Score {
        key: (0, "major".into()),
        ..Score::default()
    };
    parse(text, &mut doc)?;
    let mut warnings = Vec::new();
    check_and_place(&mut doc, &mut warnings)?;
    let musicxml = write(&doc)?;
    #[cfg(test)]
    tests::keep(text, &musicxml);
    let syllables = doc
        .derived
        .iter()
        .map(|n| n.lyrics.values().filter(|l| !l.text.is_empty()).count())
        .sum();
    let notes = doc
        .notes
        .iter()
        .filter(|n| matches!(n.kind, Kind::Pitches(_)))
        .count();
    Ok(Compiled {
        musicxml,
        bars: doc.bars.len(),
        notes,
        syllables,
        warnings,
    })
}
