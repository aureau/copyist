use crate::all::*;
use crate::refusal::{refuse, Kind, Result, Syntax};

/// The clefs by name: (name, sign, line, the octaves its 8 or 15 moves it).
pub(crate) const CLEFS: &[(&str, &str, u8, i8)] = &[
    ("treble", "G", 2, 0),
    ("G", "G", 2, 0),
    ("treble8", "G", 2, -1),
    ("tenorG", "G", 2, -1),
    ("treble15", "G", 2, -2),
    ("treble8va", "G", 2, 1),
    ("treble15ma", "G", 2, 2),
    ("french", "G", 1, 0),
    ("bass", "F", 4, 0),
    ("F", "F", 4, 0),
    ("bass8", "F", 4, -1),
    ("bass15", "F", 4, -2),
    ("bass8va", "F", 4, 1),
    ("bass15ma", "F", 4, 2),
    ("baritone", "F", 3, 0),
    ("subbass", "F", 5, 0),
    ("soprano", "C", 1, 0),
    ("mezzo", "C", 2, 0),
    ("alto", "C", 3, 0),
    ("tenor", "C", 4, 0),
    ("baritoneC", "C", 5, 0),
    ("percussion", "percussion", 2, 0),
    ("tab", "TAB", 5, 0),
];

pub(crate) fn clef_named(name: &str) -> Result<Clef> {
    let Some(&(_, sign, line, octave)) = CLEFS.iter().find(|c| c.0 == name) else {
        let names: Vec<&str> = CLEFS
            .iter()
            .map(|c| c.0)
            .filter(|n| !matches!(*n, "G" | "F" | "tenorG"))
            .collect();
        let kind = Kind::Syntax(Syntax::Clef);
        return Err(refuse!(
            kind,
            "unknown clef {name:?} ({})",
            names.join(", ")
        ));
    };
    Ok(Clef { sign, line, octave })
}

pub(crate) const META_KEYS: &[&str] = &[
    "title",
    "subtitle",
    "work",
    "number",
    "composer",
    "lyricist",
    "arranger",
    "source",
    "rights",
    "transcriber",
    "transcribed",
    "notes",
];

/// The dynamics MusicXML has an element for; any other is written as `<other-dynamics>`.
pub(crate) const DYNAMICS: &[&str] = &[
    "pppppp", "ppppp", "pppp", "ppp", "pp", "p", "mp", "mf", "f", "ff", "fff", "ffff", "fffff",
    "ffffff", "sf", "sfz", "sfp", "fp", "fz", "rfz", "rf", "sffz", "pf", "sfpp", "sfzp", "n",
];

/// The loudness each printed dynamic is played at where its file states none, in percent of a
/// forte's (MusicXML's `<sound dynamics>`; [`crate::model::Loudness::of_dynamic`]). It is the
/// table that makes the most of the catalogue's stated loudnesses derived (26,699 of its 29,169
/// directions with one; all MuseScore's): MuseScore's MIDI velocity for the mark over 90, in
/// percent to two decimals (`p` 49: 54.44), and where the catalogue's commonest value for a
/// mark is another, that value (`pf` 100, `s` 106.67, `sfpp` 42.22, `ffz` and `sfmf` as the
/// `sf` family). One table for every file: another exporter's other values (Finale's `p` 67,
/// `f` 111) are said. A dynamic not here (words: `dolce`, `più`) has none: whatever loudness
/// its file states beside it is said. In a direction of several dynamics (`più` and `f`,
/// `p` and `dolce`) the file's one loudness is the first of them that is here's (MuseScore
/// writes that mark's), and is said, if said, on it.
///
/// Four entries rest on thin evidence and are accepted as they are (decided 3 Dec 2026), to be
/// looked at again only if files turn up that say otherwise:
/// - `pf` 100: the commonest of only 7 directions in 3 files of the catalogue that print it
///   alone and state a loudness (100 four times, 61.11 twice, 106.67 once);
/// - `sfpp` 42.22: one direction in one file;
/// - `s` 106.67: the catalogue prints it alone nowhere; in two directions it follows an `f`
///   and the direction states 106.67 (the `f`'s own), in one it begins a direction of words
///   that states 44.44;
/// - `n` 0: niente as silence; no direction of the catalogue prints it.
///
/// A file that states another value for any of them loses nothing: the value is said.
pub(crate) const LOUDNESS: &[(&str, &str)] = &[
    ("pppppp", "1.11"),
    ("ppppp", "5.56"),
    ("pppp", "11.11"),
    ("ppp", "17.78"),
    ("pp", "36.67"),
    ("p", "54.44"),
    ("mp", "71.11"),
    ("mf", "88.89"),
    ("f", "106.67"),
    ("ff", "124.44"),
    ("fff", "140"),
    ("ffff", "141.11"),
    ("fffff", "141.11"),
    ("ffffff", "141.11"),
    ("fp", "106.67"),
    ("pf", "100"),
    ("sf", "124.44"),
    ("sfz", "124.44"),
    ("sfp", "124.44"),
    ("sfpp", "42.22"),
    ("sfzp", "124.44"),
    ("sff", "140"),
    ("sffz", "140"),
    ("sfff", "140"),
    ("fz", "124.44"),
    ("ffz", "124.44"),
    ("rf", "124.44"),
    ("rfz", "124.44"),
    ("sfmf", "124.44"),
    ("m", "106.67"),
    ("r", "124.44"),
    ("s", "106.67"),
    ("z", "88.89"),
    ("n", "0"),
];

/// A dynamic is any run of the letters dynamics are printed in.
pub(crate) fn is_dynamic(d: &str) -> bool {
    !d.is_empty() && d.chars().all(|c| "pmfszrn".contains(c))
}

/// A notehead's shape by its name (`-head:x`), as MusicXML calls it.
pub(crate) fn head_named(w: &str) -> Option<&'static str> {
    Some(match w {
        "x" => "x",
        "diamond" => "diamond",
        "triangle" => "triangle",
        "slash" => "slash",
        "square" => "square",
        "cross" => "cross",
        "circlex" => "circle-x",
        // no head at all (a tie's far end drawn into a second ending, a rhythm's stems alone)
        "none" => "none",
        _ => return None,
    })
}

/// More marks after a note, by the element MusicXML has for each: (the word after `-`, the
/// element). [`TECHNICAL`], [`ARTICULATIONS`] and [`ORNAMENTS`] say where each is written.
pub(crate) const MARKS: &[(&str, &str)] = &[
    // a string player's (and a wind player's, an organist's) technical marks
    ("upbow", "up-bow"),
    ("downbow", "down-bow"),
    ("harm", "harmonic"),
    ("aharm", "harmonic:artificial"),
    ("open", "open-string"),
    ("stopped", "stopped"),
    ("snap", "snap-pizzicato"),
    ("thumb", "thumb-position"),
    ("doubletongue", "double-tongue"),
    ("tripletongue", "triple-tongue"),
    ("heel", "heel"),
    ("toe", "toe"),
    // articulations
    ("caesura", "caesura"),
    ("spiccato", "spiccato"),
    ("portato", "detached-legato"),
    ("stress", "stress"),
    ("unstress", "unstress"),
    ("softaccent", "soft-accent"),
    ("scoop", "scoop"),
    ("plop", "plop"),
    ("doit", "doit"),
    ("falloff", "falloff"),
    // a tie that lands on no note (laissez vibrer)
    ("lv", "let-ring"),
    // ornaments
    ("invturn", "inverted-turn"),
    ("delayedturn", "delayed-turn"),
    ("shake", "shake"),
    ("schleifer", "schleifer"),
    ("haydn", "haydn"),
];

pub(crate) const TECHNICAL: &[&str] = &[
    "up-bow",
    "down-bow",
    "open-string",
    "stopped",
    "snap-pizzicato",
    "thumb-position",
    "double-tongue",
    "triple-tongue",
    "heel",
    "toe",
];

pub(crate) const ARTICULATIONS: &[&str] = &[
    "staccato",
    "accent",
    "tenuto",
    "strong-accent",
    "staccatissimo",
    "breath-mark",
    "caesura",
    "spiccato",
    "detached-legato",
    "stress",
    "unstress",
    "soft-accent",
    "scoop",
    "plop",
    "doit",
    "falloff",
];

pub(crate) const ORNAMENTS: &[&str] = &[
    "trill-mark",
    "turn",
    "mordent",
    "inverted-mordent",
    "inverted-turn",
    "delayed-turn",
    "shake",
    "schleifer",
    "haydn",
];

/// The accidentals a trill or a mordent may carry over it (under a mordent), as `.fmn` and
/// MusicXML's `<accidental-mark>` name them: `-tr:natural`, `-prall:sharp`, `-mordent:flat`.
/// Longest first, so that one is not read as the start of another.
pub(crate) const ORNAMENT_ACCIDENTALS: &[&str] = &[
    "natural-sharp",
    "natural-flat",
    "double-sharp",
    "sharp-sharp",
    "flat-flat",
    "natural",
    "sharp",
    "flat",
];

/// The articulation an ornament's accidental is held as on its note: `accidental-mark@` the
/// ornament's MusicXML name, `:` the accidental (a turn's are `accidental-mark:PLACE:VALUE`).
pub(crate) fn ornament_accidental(ornament: &str, value: &str) -> String {
    format!("accidental-mark@{ornament}:{value}")
}

/// Where an ornament's accidental is drawn: under a mordent, over a trill or an inverted one.
pub(crate) fn ornament_accidental_side(ornament: &str) -> &'static str {
    if ornament == "mordent" {
        "below"
    } else {
        "above"
    }
}

/// The lengths longer than a whole note, as a note's `base`: a double whole note (a breve), a
/// long and a maxima (`/0`, `/00`, `/000`).
pub(crate) const BREVE: u32 = 1_000_002;
pub(crate) const LONG: u32 = 1_000_004;
pub(crate) const MAXIMA: u32 = 1_000_008;

/// A literal `_` inside a syllable's text (written `\_`), kept apart from the `_` that joins two
/// syllables on one note until the text is written.
pub(crate) const LYRIC_UNDERSCORE: &str = "\u{E000}";
