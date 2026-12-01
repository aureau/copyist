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

use anyhow::Result;
use fm_score::model::Kind;
use fm_score::{fmn, musicxml};

mod checker;
#[cfg(test)]
mod gap_tests;
#[cfg(feature = "keep")]
pub mod keep;
mod rewrite;
#[cfg(test)]
mod tests;
pub use checker::Checker;
pub use fm_score::musicxml::is_chord_symbol;
pub use fm_score::Q;
pub use rewrite::{replace_bars, BarText};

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
    let (doc, warnings) = fmn::parse(text)?;
    let musicxml = musicxml::write(&doc)?;
    #[cfg(test)]
    tests::keep(text, &musicxml);
    let syllables = doc
        .notes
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
