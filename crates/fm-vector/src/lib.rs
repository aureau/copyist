//! A notation program's PDF read from its vectors (docs/pdf-import.md).
//!
//! A PDF that MuseScore, Dorico, Sibelius or Finale wrote holds its music as the engraver set it:
//! every notehead, rest, clef, accidental, flag and dot a glyph of a SMuFL music font at its exact
//! place, every staff line, stem, barline and beam a drawn line or shape, and the words as text.
//! Read from there, a notehead's pitch is its place on the staff and a note's length its head,
//! flags or beams and dots: nothing is guessed from a picture, and nothing needs a model or a
//! server, so it runs in the browser.
//!
//! [`read_pdf`] finds the systems (staves a line joins), the parts (staves the barlines join are a
//! piano's; a staff with words under it a voice), and reads system after system into `.fmn`
//! (docs/transcribing.md), compiling each after the ones before it with [`fm_transcribe`]: what
//! comes out always opens. It takes notes and chords in up to two voices a staff (rests a program
//! hid are filled in), rests, dots, ties, slurs, accidentals (cautionary ones too), key, time and
//! clef changes, a pickup, dynamics, fermatas and the common articulations, the barlines (double,
//! final, repeats), endings, the segno and coda, To Coda, Fine, D.S. and D.C., printed beams that differ from the beat, and the words of each voice, hyphens
//! and held syllables included. A PDF with anything it does not take (a tuplet, a grace note, an
//! ornament, a pedal mark, an ottava, a clef change inside a system, a voice that enters mid-bar
//! with nothing to time it by) is refused, saying where and why; so is a scan, or a PDF in a
//! music font that is not SMuFL. Chord symbols, hairpins and other words over the staff are not
//! read.

mod frac;
mod jumps;
mod layout;
mod lyrics;
mod page;
mod read;
mod smufl;
mod staff;
mod words;
mod write;

pub use read::{Reading, Refusal};

/// Read a PDF's bytes into a score, or say why it cannot be read.
pub fn read_pdf(bytes: &[u8]) -> Result<Reading, Refusal> {
    let pages = page::read_pages(bytes).map_err(|why| Refusal { system: None, why })?;
    read::read(&pages)
}

/// Whether a PDF looks like a notation program's own: music-font glyphs on its pages, as text.
/// Cheap next to [`read_pdf`]; a scan has none.
pub fn is_engraved(bytes: &[u8]) -> bool {
    page::read_pages(bytes)
        .map(|pages| {
            pages.iter().any(|p| {
                p.glyphs
                    .iter()
                    .filter(|g| smufl::head(g.code).is_some())
                    .count()
                    > 10
            })
        })
        .unwrap_or(false)
}

/// The layout found, in words: each system's page and staves, and the parts (for looking into a
/// refusal).
pub fn describe_layout(bytes: &[u8]) -> Result<String, String> {
    let pages = page::read_pages(bytes)?;
    let systems = layout::systems(&pages);
    let mut out = String::new();
    for (i, s) in systems.iter().enumerate() {
        let tops: Vec<String> = s
            .staves
            .iter()
            .map(|st| format!("{:.0}", st.top()))
            .collect();
        out.push_str(&format!(
            "system {} page {}: staves at {}\n",
            i + 1,
            s.page + 1,
            tops.join(" ")
        ));
    }
    for p in layout::parts(&pages, &systems) {
        out.push_str(&format!("part {} {:?} {:?}\n", p.id, p.name, p.kind));
    }
    for (pi, p) in pages.iter().enumerate() {
        let braces = p
            .glyphs
            .iter()
            .filter(|g| (0xE000..=0xE003).contains(&g.code))
            .count();
        out.push_str(&format!(
            "page {}: {} music glyphs, {} braces/brackets as glyphs, {} vertical lines\n",
            pi + 1,
            p.glyphs.len(),
            braces,
            p.vlines.len()
        ));
    }
    Ok(out)
}
