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
use fm_score::refusal::Refusal;
use fm_score::{fmn, musicxml};

mod checker;
#[cfg(test)]
mod gap_tests;
#[cfg(test)]
mod hint_tests;
#[cfg(feature = "keep")]
pub mod keep;
mod rewrite;
#[cfg(test)]
mod span_tests;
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
    let (doc, warnings) = fmn::parse(text).map_err(refused)?;
    let musicxml = musicxml::write(&doc).map_err(refused)?;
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

/// A refusal as the error `compile` has always given: its sentence, with each of its contexts
/// on top (`line 12: V: c4/4 d4/4`), so `{}` says the outermost and `{:#}` all of them. The
/// [`Refusal`] itself (with no context: the line is its `line`) is the error's cause, and
/// `downcast_ref::<Refusal>()` finds it.
pub(crate) fn refused(r: Refusal) -> anyhow::Error {
    let mut e = anyhow::Error::new(r.without_context());
    for c in r.context() {
        e = e.context(c.clone());
    }
    e
}

/// `compile`'s refusals: the words as they always were, `{}` and `{:#}`, and the typed
/// [`Refusal`] got back from the error. (`compile_text` is `compile` unrecorded: the texts here
/// are no frozen test's, and `tools/same` compares the tests' records.)
#[cfg(test)]
mod refused_tests {
    use crate::compile_text as compile;
    use fm_score::refusal::{Fill, Hairpin, Kind, Refusal, Syntax, Tie};

    const HEAD: &str = "part V \"Voice\" voice\npart P \"Piano\" piano\n\nkey 0 major\ntime 4/4\nclef V treble\nclef P.1 treble\nclef P.2 bass\n";

    fn refused(body: &str) -> anyhow::Error {
        match compile(&format!("{HEAD}{body}")) {
            Ok(_) => panic!("compiles: {body}"),
            Err(e) => e,
        }
    }

    #[test]
    fn the_syntax_with_its_line() {
        let e = refused("bar 1\nV: x4/4\n");
        let said = "\"x4\" is not a pitch (a pitch is like bf4, fs5, c4)";
        assert_eq!(e.to_string(), "line 10: V: x4/4");
        assert_eq!(format!("{e:#}"), format!("line 10: V: x4/4: {said}"));
        let r = e.downcast_ref::<Refusal>().expect("a refusal");
        assert_eq!(r.kind, Kind::Syntax(Syntax::Pitch));
        assert_eq!(r.line, Some(10));
        assert_eq!(r.to_string(), said);
        // (the chain: the line's context, then the refusal)
        let chain: Vec<String> = e.chain().map(|c| c.to_string()).collect();
        assert_eq!(chain, ["line 10: V: x4/4", said]);
    }

    #[test]
    fn two_contexts() {
        let e = refused("bar x\n");
        assert_eq!(e.to_string(), "line 9: bar x");
        let said = "line 9: bar x: bar number: invalid digit found in string";
        assert_eq!(format!("{e:#}"), said);
        let r = e.downcast_ref::<Refusal>().expect("a refusal");
        assert_eq!(r.kind, Kind::Syntax(Syntax::Number));
        assert_eq!(r.sentence(), "invalid digit found in string");
    }

    #[test]
    fn the_fill() {
        let e = refused("bar 0 pickup\nV: c5/2\nP.1: c4/4\nP.2: c3/4\n");
        let said = "bar 0: V.1/1 lasts 2 quarter(s), other voices 1 quarter(s)";
        assert_eq!(e.to_string(), said);
        assert_eq!(format!("{e:#}"), said);
        let r = e.downcast_ref::<Refusal>().expect("a refusal");
        let Kind::Fill(Fill::Voice { fill, odd: true }) = &r.kind else {
            panic!("{:?}", r.kind);
        };
        assert_eq!(fill.voice, ("V".to_owned(), 1, 1));
        assert_eq!(
            (fill.has, fill.wants),
            (crate::Q::new(2, 1), crate::Q::new(1, 1))
        );
        assert_eq!(r.bar, Some(0));
    }

    #[test]
    fn a_tie_and_a_hairpin() {
        let e = refused(
            "bar 1\nV: c5/1~\nP.1: c4/1\nP.2: c3/1\nbar 2\nV: d5/1\nP.1: c4/1\nP.2: c3/1\n",
        );
        let said = "bar 2, line 14: the tie from bar 1 wants c5 next, and this note is d5";
        assert_eq!(
            (e.to_string(), format!("{e:#}")),
            (said.into(), said.into())
        );
        let r = e.downcast_ref::<Refusal>().expect("a refusal");
        let kind = Tie::WantsPitch {
            from_bar: 1,
            wants: ('C', 0, 5),
            found: vec![('D', 0, 5)],
        };
        assert_eq!(r.kind, Kind::Tie(kind));
        assert_eq!((r.bar, r.line), (Some(2), Some(14)));

        let e = refused("bar 1\nV: c5/1\nP.1: \\< c4/1\nP.2: c3/1\n");
        let said = "a hairpin on P.1 from bar 1 is never closed (\\!)";
        assert_eq!(
            (e.to_string(), format!("{e:#}")),
            (said.into(), said.into())
        );
        let r = e.downcast_ref::<Refusal>().expect("a refusal");
        let kind = Hairpin::NeverClosed {
            staff: ("P".to_owned(), 1),
            number: 1,
            from_bar: 1,
        };
        assert_eq!(r.kind, Kind::Hairpin(kind));
    }
}
