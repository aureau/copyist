//! The general front-end: any partwise MusicXML file read into the score, as far as the model
//! can say it (`docs/design/score-model.md`, "What M7 and MR need next").
//!
//! [`super::read`] tries the strict reader first (the compiler's own files); where it refuses,
//! this one reads the file over [`xml::read_lenient`]. It fails only where the text is not a
//! partwise score (a part with fewer measures than the others has its missing ones read empty
//! and closed): every measure the model
//! cannot say is read as far as it can be and closed ([`Closed`]), with what it holds that
//! the model has no word for (a gap, named as the scan of the catalogue names it), or why its
//! timeline cannot be trusted. The text is the score's source, so a measure never touched is
//! written back as its bytes.
//!
//! How it reads:
//! - bars by position: the frame's number counts the bars, the file's own number (and
//!   `implicit`) is a measure's given where it differs;
//! - time by a cursor through each measure, in the divisions in force (a running value
//!   through each part);
//! - a voice by its `<voice>` text, homed on the staff most of its notes stand on: the
//!   `(staff - 1) * 4 + voice` number MuseScore writes is kept where it fits, else the lowest
//!   free voice of the staff; a note on another staff is drawn there (`on_staff`); the file's
//!   text is a given where the writer would write another;
//! - each voice's line in time order, the time no note of it covers filled with spaces, and
//!   padded to the measure's end;
//! - a direction in a line of its staff at its time: before the note that starts there, or
//!   at a line's end; where no line of the staff has a note boundary there, a space split, or
//!   a line of spaces of its own (`s`), which `.fmn` says as a voice of spaces;
//! - spans paired by number in the file's order of time (MuseScore reuses a slur's number
//!   across voices: a stop takes the open start of its own voice first), through closed
//!   measures; a hairpin or a line of dashes left open ends nowhere;
//! - pitches as written: an ottava line's shift taken off after deriving;
//! - what the file draws otherwise than the writer as given hints (stems, beams, voice
//!   numbers, note ids, accidentals the rule would not show, placements, ...).

use super::*;
use crate::model::{
    Blank, BreathShape, CaesuraShape, Doubt, Doubted, Given, ReadAs, SpanLine, SpanSide,
};
use crate::musicxml::{jump_xml, time_modification, trim_float, tuplet_marks};
use crate::tables::{ARTICULATIONS, DYNAMICS, ORNAMENTS, TECHNICAL};
use std::ops::Range;

// ---- the gaps: what the model has no word for, named as the scan of the catalogue names
// them (`fmngaps/merge.py`), or in its manner where the scan has no name ----

/// A span as it is linked: where it starts, its kind, its two ends and its given.
type SpanAt = (When, SpanKind, Anchor, Option<Anchor>, Option<SpanGiven>);
/// A chord's non-arpeggiate bracket ends: its part, its bar, (its note, `top` or `bottom`).
type NonArps = (usize, usize, Vec<(usize, &'static str)>);
/// A part's measure's barlines inside the bar: (part, bar, [(where, staff, style)]).
type Middle = (usize, usize, Vec<(Q, u8, &'static str)>);
/// The line a mark starts or ends: its kind, whether it starts it, its number.
type LineMark = (Line, bool, u8);

/// A SMuFL glyph's name as `.fmn` says one (`\sym:NAME`, `-sym:NAME`): letters and digits.
fn glyph(g: &str) -> bool {
    !g.is_empty() && g.chars().all(|c| c.is_ascii_alphanumeric())
}

const LOOSE_SYMBOL: &str =
    "loose symbol placed by hand (a SMuFL glyph on a note or as a direction)";
const CHORD_DIFFERS: &str =
    "chord whose notes differ otherwise than drawn (on two staves, a fill undone)";
const NON_ARPEGGIATE: &str = "non-arpeggiate bracket";
const SLUR_OTHER_PART: &str = "slur from one part into another";
const SLUR_AT_ONCE: &str = "slur from a note to another voice's note at the same time";
/// A bar whose voices last otherwise than `.fmn` lets them (parts of different lengths in a
/// bar no time fixes, as the compiler's fill check finds them).
const VOICES_UNEVEN: &str = "voices of different lengths in a bar";
const ENDING_OPEN: &str = "ending left open in a bar it starts in";
const NOTATIONS_HIDDEN: &str = "notations not printed on some notes of a chord, or with a tuplet";
const QUARTER_TONE: &str = "quarter-tone accidental";
const TEXT_UNSAYABLE: &str = "text with a line break or a double quote (.fmn holds none)";
const TIE_ANOTHER_VOICE: &str =
    "tie into another voice than the first of those with its pitch where it ends";
const HAIRPIN_PAIRS: &str =
    "hairpin .fmn pairs otherwise (one end missing, or its ends on two staves)";
const DASHES_ONE_END: &str = "line of dashes with one end missing";
const OTTAVA_TWICE: &str = "two ottava lines open at once on one staff";
const SYLLABLE_TIED_OVER: &str =
    "syllable on a note reached only by ties (no lyric token reaches it)";
const ENDING_AGAIN: &str =
    "ending started again with its number in the next bar, the bracket before left open";
const INVISIBLE_BARLINE: &str = "invisible barline (bar-style none)";
const BARLINE_FERMATA: &str = "fermata over a barline";
const DASHED_SLUR: &str = "dashed slur or tie (a curve's continuation drawn dashed)";
const TIE_ONE_END: &str =
    "tie with one end missing (into a second ending, before a repeat, onto another spelling)";
const TIE_RESPELT: &str = "tie onto another spelling, held or into another voice";
const TIE_BESIDE_OWN: &str =
    "tie into another voice where its own voice has a note of the pitch at that moment";
const BRACKET_LINE: &str = "bracket line over the staff (text line, not dashes)";
const METRONOME_WORDS: &str = "metronome mark without a plain number (ca. 72, note = note)";
const ORNAMENT_ACCIDENTAL: &str = "accidental on a trill or mordent";
const TIE_HELD_ONTO_GRACE: &str = "tie held onto a grace note";
const FINGERS_ON_ONE_NOTE: &str = "two fingerings on one note (a change of finger)";
const MIDDLE_BARLINE: &str = "barline inside a bar";
const PART_SHORTER: &str = "part with fewer measures than the score";
const INSTRUMENT_CHANGE: &str = "instrument change inside the piece";
const LYRIC_ON_REST: &str = "lyric on a rest or a grace note";
const VARIANT_SIGN: &str = "second segno or coda (variant sign)";
const BARLINE_STYLE: &str = "dashed or dotted barline";
const FINGERING: &str = "fingering other than one of 1 to 5";
const SLIDE: &str = "slide (portamento line)";
const FIVE_VOICES: &str = "more than four voices on a staff";
const ARPEGGIO_ARROW: &str = "arpeggio with an arrow (up/down)";
const HEAD_SHAPE: &str = "notehead shape fmn has no name for";
const TECHNICAL_NAME: &str = "technical mark fmn has no name for";
const ORNAMENT_NAME: &str = "ornament fmn has no name for";
const HARMONY_KIND: &str = "chord symbol of a kind fmn does not read";
const CLEF_NAME: &str = "clef fmn has no name for";
const TIME_SIGNATURE: &str = "time signature fmn cannot write";
const STAVES_CHANGE: &str = "staves or staff lines change inside the piece";
const TREMOLO: &str = "tremolo fmn cannot write (unmeasured, on a grace note, 5+ strokes)";
const FERMATA_SHAPE: &str = "fermata shape fmn has no name for";

// ---- content the file gives that `.fmn` does not say yet: each closes its measure by name
// (`close_unsaid`, `say`), its hint kept on the closed measure, so what is heard is as before ----

const BREATH_SHAPE: &str = "breath mark of a shape fmn has no name for (tick, upbow, salzedo)";
const CAESURA_SHAPE: &str = "caesura of a shape fmn has no name for (thick, short, curved, single)";
const LYRIC_HIDDEN: &str = "syllable not printed";
const NOTE_LOUDNESS: &str = "note's own loudness (dynamics, end-dynamics)";
const GRACE_TIMING: &str = "grace note's timing (steal-time-following, make-time)";
const MARKS_UNPRINTED: &str = "marks for playback only (notations not printed)";
const TIE_UNSOUNDED: &str = "tie's end alone drawn without its sound";
const DURATION_WRITTEN: &str = "duration written otherwise than its value";
const NIENTE: &str = "hairpin from or to nothing (niente)";
const SOUND_TEMPO: &str = "tempo played otherwise than printed (sound tempo)";
const TEMPO_UNSOUNDED: &str = "tempo mark not played (another part's is)";
const OFFSET_SOUNDED: &str = "mark's offset that moves its sound";
const SOUNDS_UNPRINTED: &str = "sound with nothing printed (tempo, swing)";
const LOUDNESS_UNSAID: &str = "loudness fmn cannot say (sound dynamics not a plain decimal)";
const REPEAT_TIMES: &str = "repeat played other times than fmn says";
const ENDING_LEFT_OPEN: &str = "ending left open at its end";
const ENDING_PARTS: &str = "ending drawn otherwise in some parts";
const BRACKET_UNSAID: &str = "line of dashes drawn as a bracket fmn has no words for";
const FRETBOARD_UNSAID: &str = "fretboard diagram fmn has no words for";
const HARMONIC_CHORD: &str =
    "artificial harmonic not a chord of its stopped, touched (and sounding) notes";

/// A length as a note's scale (numerator, denominator), each kept within `1..=u32::MAX`.
fn scale_of(q: Q) -> (u32, u32) {
    let part = |x: i64| u32::try_from(x.max(1)).unwrap_or(u32::MAX);
    (part(q.n()), part(q.d()))
}

/// `a - b`.
fn sub(a: Q, b: Q) -> Q {
    a.add(Q::new(-b.n(), b.d()))
}

fn max_q(a: Q, b: Q) -> Q {
    if a.lt(b) {
        b
    } else {
        a
    }
}

/// A clef `.fmn` has a name for.
fn clef_named(c: &xml::Clef) -> Option<Clef> {
    let octave = c.octave_change.unwrap_or(0);
    CLEFS
        .iter()
        .find(|k| {
            k.1 == c.sign
                && c.line.is_none_or(|l| l == k.2)
                && (c.line.is_some() || matches!(k.1, "percussion" | "TAB"))
                && k.3 as i32 == octave
        })
        .map(|k| Clef {
            sign: k.1,
            line: k.2,
            octave: k.3,
        })
}

fn beam_mark(v: &str) -> Option<BeamMark> {
    Some(match v {
        "begin" => BeamMark::Begin,
        "continue" => BeamMark::Continue,
        "end" => BeamMark::End,
        "forward hook" => BeamMark::ForwardHook,
        "backward hook" => BeamMark::BackwardHook,
        _ => return None,
    })
}

fn side_of(p: Option<&str>) -> Option<Side> {
    match p {
        Some("above") => Some(Side::Above),
        Some("below") => Some(Side::Below),
        _ => None,
    }
}

fn orientation_of(p: Option<&str>) -> Option<Side> {
    match p {
        Some("over") => Some(Side::Above),
        Some("under") => Some(Side::Below),
        _ => None,
    }
}

/// What the file shows of a note that deriving works out: compared once the score is derived.
#[derive(Debug, Default, Clone)]
struct FileNote {
    /// Each pitch's accidental: (its alteration, in parentheses, in brackets).
    accidentals: Vec<Option<(i8, bool, bool)>>,
    beams: Vec<BeamMark>,
    stem: Option<Stem>,
    /// Each verse's `<syllabic>` as the file has it.
    syllabic: Vec<(u32, Option<&'static str>)>,
    /// Each verse's `<extend>` as the file draws it: none, `Some("")` bare, else its type.
    extends: Vec<(u32, Option<&'static str>)>,
}

/// A note (the first of a chord) or a hidden rest of a measure being read.
#[derive(Debug, Clone)]
struct Head {
    id: EventId,
    voice: String,
    staff: u8,
    at: Q,
    dur: Q,
    seq: usize,
    /// Its pitches' ties as the file has them: (sounding pitch, start).
    ties: Vec<(PitchKey, bool)>,
}

/// A mark of a measure waiting for its place in a line.
#[derive(Debug, Clone)]
struct Pending {
    kind: DirKind,
    given: MarkGiven,
    said: MarkSaid,
    line: Option<(Line, bool, u8)>,
    at: Q,
    staff: u8,
    seq: usize,
}

/// What a mark draws that `.fmn` says, kept until the score is whole ([`Said`]).
#[derive(Debug, Clone, Default)]
struct MarkSaid {
    /// A line of dashes drawn as a bracket.
    bracket: Option<BracketDrawn>,
    /// A chord symbol's fretboard diagram.
    frame: Option<Fretboard>,
    /// A dynamic's loudness, where it is not its own (`Score::loudness`).
    loud: Option<Loudness>,
}

/// What the file says that `.fmn` says too and that is said only once the score is whole
/// ([`say`]): where it goes needs the score's lines, its closed measures or every part's
/// measure of a bar.
#[derive(Debug, Default)]
struct Said {
    /// Each syllable's blanks after its text: (its note, its verse, the blanks).
    blanks: Vec<(EventId, u32, Vec<Blank>)>,
    /// The rests not printed that carry a mark.
    rests_hidden: Vec<EventId>,
    /// Each line of dashes drawn as a bracket, by its mark.
    brackets: Vec<(MarkId, BracketDrawn)>,
    /// Each chord symbol's fretboard diagram, by its mark.
    fretboards: Vec<(MarkId, Fretboard)>,
    /// Each part's measure's barlines inside the bar: (part, bar, where, staff, style).
    middle: Vec<Middle>,
    /// How each part's measure draws its bar's ending, where it draws it otherwise than the
    /// writer: by (part, bar).
    endings: BTreeMap<(usize, usize), EndingDrawn>,
}

/// How a part's measure draws its bar's ending, where the writer draws it otherwise.
#[derive(Debug, Clone, Default, PartialEq)]
struct EndingDrawn {
    /// No bracket over the part, though the bar is in an ending.
    none: bool,
    /// Its printed text, where not the writer's.
    text: Option<String>,
    /// Its bracket not printed.
    hidden: bool,
    /// Its end closed with a hook (`Some(true)`) or left open, where the writer draws the
    /// other.
    hook: Option<bool>,
}

/// A doubt of the reading, with where in the file to find its element: the byte ranges of
/// the items it is on, the element's name, and its `type` (none: any but `stop`).
#[derive(Debug, Clone)]
struct FDoubt {
    doubt: Doubt,
    ranges: Vec<Range<u32>>,
    element: &'static str,
    ty: Option<&'static str>,
}

/// A slur's `continue` on a note: the slur of its number goes on over it.
#[derive(Debug, Clone)]
struct Continue {
    part: usize,
    number: u8,
    voice: String,
    when: When,
    note: EventId,
}

/// A numbered line's end, with the file's voice it is in.
#[derive(Debug, Clone)]
struct FEnd {
    end: End,
    voice: String,
    /// Its place among the file's ends (set where they are paired).
    order: usize,
}

/// What a part's measure says of its bar.
#[derive(Debug, Clone, Default)]
struct PFrame {
    number: String,
    implicit: bool,
    new_page: bool,
    new_system: bool,
    left: Option<&'static str>,
    right: Option<&'static str>,
    /// A fermata over its end barline: `upright` or `inverted`; drawn once, though the part
    /// has two staves.
    fermata: Option<&'static str>,
    fermata_once: bool,
    /// No fermata over this part's barline where another part's has one.
    fermata_unwritten: bool,
    /// Its fermatas, staff by staff, where the writer would draw others (a given); and as
    /// the file draws them, where the writer draws them so.
    fermatas_drawn: Option<Vec<&'static str>>,
    fermata_kinds: Vec<&'static str>,
    /// Barlines inside the bar: where, on which staff, of what style.
    middle: Vec<(Q, u8, &'static str)>,
    /// (number, printed text, hidden)
    ending_start: Option<(String, String, bool)>,
    /// (number, with a hook, hidden)
    ending_stop: Option<(String, bool, bool)>,
    repeat_times: Option<u32>,
    /// A forward and a backward repeat drawn in a style of their own (`None` inside: no
    /// `<bar-style>`).
    left_style: Option<Option<&'static str>>,
    right_style: Option<Option<&'static str>>,
    keys: Vec<Option<(i8, String)>>,
    times: Vec<Option<Time>>,
    clefs: Vec<Option<Clef>>,
    tempo: Option<Tempo>,
    /// The jumps: what is played, where, on which staff, the words drawn where they are not
    /// the writer's, whether the file leaves its sound out (a sign with no `<sound>`), and
    /// whether it draws nothing (a `<sound>` of its own, outside a direction).
    jumps: Vec<(Jump, Q, u8, Option<String>, bool, bool)>,
    /// Where its lines end (none before they are made).
    end: Option<Q>,
    hidden: Vec<(Sign, Option<u8>)>,
    staves: Vec<(u8, StaffDrawn)>,
    sounds: Vec<(Q, SoundGiven)>,
    /// The frame's tempo written after this many of the marks at the bar's start.
    tempo_after: u8,
    /// Some length is written as a decimal of the divisions in force (`7.5`).
    decimals: bool,
    /// The divisions it leaves in force, where it changes those it found.
    leave: Option<i64>,
}

/// A voice's tuplets open, and the value of its last note (a whole bar's rest with no type
/// takes it).
#[derive(Default)]
struct VState {
    tuplets: Vec<Ratio>,
    value: Option<(u32, u32)>,
    /// The grace notes since the voice's last note, and the syllables drawn on them (by
    /// which of them, from 0), which the note they lead to sings.
    graces: u8,
    grace_lyrics: Vec<(u8, xml::Lyric)>,
}

struct Foreign {
    score: Score,
    div: i64,
    first_div: Option<i64>,
    into: Vec<Vec<i64>>,
    frames: Vec<Vec<PFrame>>,
    closed: BTreeMap<(usize, usize), Closed>,
    files: BTreeMap<EventId, FileNote>,
    /// Each chord's non-arpeggiate bracket ends as the file has them: (its note, `top` or
    /// `bottom`), and where it is.
    nonarps: BTreeMap<EventId, NonArps>,
    ends: Vec<FEnd>,
    /// The slurs' `continue`s, in the order of the file.
    continues: Vec<Continue>,
    /// The notes (not rests, not grace notes; a chord once) by part and the file's voice, with
    /// their seqs, in the order of the file.
    voice_notes: Vec<(usize, String, usize)>,
    /// The byte range of the measure's item each `seq` was given in (a note's, a
    /// direction's), and the item being read.
    seq_at: BTreeMap<usize, Range<u32>>,
    item_at: Range<u32>,
    /// What the reader read but doubts ([`crate::model::Doubt`]), with the byte range of the
    /// item it is about and the element's name and `type` to find in it.
    doubts: Vec<FDoubt>,
    ties: Vec<TieEnd>,
    /// Each note's `<voice>` as the file has it (a tie pairs along it across bars, whichever
    /// line of the model the voice is in each bar).
    file_voices: BTreeMap<EventId, String>,
    /// The measure's `<forward>`s read so far: their voices and staves (time with nothing drawn
    /// stands on its voice's own staff).
    forwards: Vec<(String, u8)>,
    /// The measure is read in its part's own time though some of its notes' durations are not
    /// their values: each such note lasts its value, its duration given.
    by_values: bool,
    notes_at: BTreeMap<EventId, Place>,
    ranges: BTreeMap<EventId, Vec<Range<u32>>>,
    /// Each part's MIDI program stated or not.
    programs: Vec<bool>,
    /// Each part played as percussion by its instruments: MIDI channel 10, or a
    /// `<midi-unpitched>` (whatever its clef).
    percussion: Vec<bool>,
    totals: BTreeMap<(usize, usize, (u8, u8)), Q>,
    /// What the file drew for a slur: (the seq of the note of its end, a start, the drawing).
    span_given: Vec<(usize, bool, SpanGiven)>,
    /// How the file draws each end of a tie: (the note, the pitch as it sounds, a start).
    tie_drawn: BTreeMap<(EventId, PitchKey, bool), SpanGiven>,
    /// The lines of dashes open on each part's staff, as the file opens and closes them.
    dashes_open: BTreeMap<(usize, u8), u32>,
    ottava: bool,
    seq: usize,
    /// What each bar's measures say of its length as the file writes it, whatever their times
    /// say: a `<backup>`'s length, a whole bar's rest's `<duration>`, a voice's that holds a
    /// rest stretched (MuseScore writes them by its score's bar, `local-time-signatures.md`).
    said_lengths: Vec<Vec<Q>>,
    /// Each bar: one of local times (parts or staves in times of different lengths at once, or
    /// all in one that is not the score's).
    local: Vec<bool>,
    /// Each bar's parts: in a bar of local times, a part whose staves are in a time of their own
    /// of another length than the score's: (its length, the score's). MuseScore writes its
    /// `<backup>`s and `<forward>`s, its rests and its whole bar's rests by the score's bar, its
    /// notes at their values.
    scaled: Vec<Vec<Option<(Q, Q)>>>,
    /// What `.fmn` says that is said once the score is whole.
    said: Said,
    /// The notes of artificial harmonics' chords other than the first that say their part in
    /// it: (the chord, which of its notes).
    harmonics: Vec<(EventId, usize)>,
    /// The file is the compiler's (`read::COMPILER_MARK`): under a part's own time it moves
    /// by value.
    compiled: bool,
}

/// The most parts a file may have to be read: no score has nearly as many.
const MOST_PARTS: usize = 256;

/// The most the ratios of the tuplets a note is in may multiply to (actual or normal).
const NESTED_TUPLETS: u64 = 1 << 20;

/// The score of a MusicXML text the strict reader refused.
pub(super) fn read(text: &str) -> R<Score> {
    let mut x = xml::read_lenient(text)?;
    let mut source = Source::scan(text).map_err(|e| ReadError {
        part: None,
        bar: None,
        what: e,
    })?;
    if source.parts().len() != x.parts.len() {
        return fail_score("the parts read are not the parts scanned");
    }
    if x.parts.is_empty() {
        return fail_score("no parts");
    }
    // (deriving takes time growing faster than the square of the parts: a small file of a
    // few thousand empty parts would take minutes)
    if x.parts.len() > MOST_PARTS {
        return fail_score(format!("more than {MOST_PARTS} parts"));
    }
    for (pi, p) in x.parts.iter().enumerate() {
        if source.parts()[pi].measures.len() != p.measures.len() {
            return fail_score("the measures read are not the measures scanned");
        }
    }
    // (a part with fewer measures than the score: its measures past its end are empty, and
    // closed, numbered as the longest part's; the file has no bytes for them)
    let bars = x.parts.iter().map(|p| p.measures.len()).max().unwrap_or(0);
    if bars == 0 {
        return fail_score("no measures");
    }
    let longest = x
        .parts
        .iter()
        .position(|p| p.measures.len() == bars)
        .unwrap_or(0);
    let numbers: Vec<(String, Option<bool>)> = x.parts[longest]
        .measures
        .iter()
        .map(|m| (m.number.clone(), m.implicit))
        .collect();
    let mut missing: Vec<(usize, usize)> = Vec::new();
    for (pi, p) in x.parts.iter_mut().enumerate() {
        for (bi, (number, implicit)) in numbers.iter().enumerate().skip(p.measures.len()) {
            missing.push((pi, bi));
            p.measures.push(xml::XMeasure {
                number: number.clone(),
                implicit: *implicit,
                ..xml::XMeasure::default()
            });
        }
    }
    let mut f = Foreign {
        score: Score::new(),
        div: 1,
        first_div: None,
        into: Vec::new(),
        frames: Vec::new(),
        closed: BTreeMap::new(),
        files: BTreeMap::new(),
        nonarps: BTreeMap::new(),
        ends: Vec::new(),
        continues: Vec::new(),
        voice_notes: Vec::new(),
        seq_at: BTreeMap::new(),
        item_at: 0..0,
        doubts: Vec::new(),
        ties: Vec::new(),
        file_voices: BTreeMap::new(),
        forwards: Vec::new(),
        by_values: false,
        notes_at: BTreeMap::new(),
        ranges: BTreeMap::new(),
        programs: Vec::new(),
        percussion: Vec::new(),
        totals: BTreeMap::new(),
        span_given: Vec::new(),
        tie_drawn: BTreeMap::new(),
        dashes_open: BTreeMap::new(),
        ottava: false,
        seq: 0,
        said_lengths: Vec::new(),
        local: Vec::new(),
        scaled: Vec::new(),
        said: Said::default(),
        harmonics: Vec::new(),
        compiled: text.contains(super::COMPILER_MARK),
    };
    for &(pi, bi) in &missing {
        f.gap(pi, bi, PART_SHORTER);
    }
    f.header(&x);
    // (a measure whose lengths the arithmetic cannot take is closed, read as holding nothing
    // but its attributes, which later measures depend on)
    for (pi, p) in x.parts.iter_mut().enumerate() {
        let mut div = f.first_div.unwrap_or(1).max(1);
        for (bi, m) in p.measures.iter_mut().enumerate() {
            let bytes = source.measure(pi, bi).map_or(0, str::len);
            let why = if bytes > LARGEST_MEASURE {
                // (the divisions it changes to are still followed)
                let _ = unfit(m, &mut div);
                Some(format!(
                    "a measure of more than {} KB",
                    LARGEST_MEASURE >> 10
                ))
            } else {
                unfit(m, &mut div)
            };
            if let Some(why) = why {
                f.unreadable(pi, bi, why);
                m.items.retain(|it| matches!(it.what, What::Attributes(_)));
                for g in &mut m.gaps {
                    g.item = None;
                }
            }
        }
    }
    // (a note written with no duration lasts its value, in the divisions in force)
    for (pi, p) in x.parts.iter_mut().enumerate() {
        let mut div = f.first_div.unwrap_or(1).max(1);
        for (bi, m) in p.measures.iter_mut().enumerate() {
            for it in &mut m.items {
                match &mut it.what {
                    What::Attributes(a) => {
                        if let Some(d) = a.divisions.filter(|d| *d > 0) {
                            div = d;
                        }
                    }
                    // (no length stated: heard as a quarter, the note a gap)
                    What::Note(n) if n.length_unstated => {
                        n.duration = Some(Q::new(div, 1));
                    }
                    What::Note(n) if n.duration_unwritten => {
                        let base = n.kind.as_ref().map_or(0, |k| base_of(k.value));
                        let mut v = written(base, n.dots);
                        if let Some(tm) = &n.time_modification {
                            v = v.mul(Q::new(tm.normal.max(1) as i64, tm.actual.max(1) as i64));
                        }
                        // (in divisions, exactly: a decimal where they do not divide it)
                        if base != 0 {
                            n.duration = Some(v.mul(Q::new(div, 1)));
                        } else {
                            f.unreadable(pi, bi, "no usable <duration>");
                        }
                    }
                    _ => {}
                }
            }
        }
    }
    f.bar_lengths(&x);
    for (pi, p) in x.parts.iter().enumerate() {
        f.frames.push(Vec::new());
        f.div = f.first_div.unwrap_or(1);
        let mut into = Vec::with_capacity(bars);
        for (bi, m) in p.measures.iter().enumerate() {
            let at_start = f.div;
            f.measure(pi, bi, m);
            if bi > 0 && f.div != at_start {
                f.frames[pi][bi].leave = Some(f.div);
            }
            into.push(if bi == 0 { f.div } else { at_start });
        }
        f.into.push(into);
    }
    f.frames();
    f.unsounded_tempos();
    f.bar_rests();
    f.langs();
    f.drums(&x);
    f.texts();
    f.link_lines();
    f.non_arpeggiates();
    f.written_pitches()?;
    f.link_ties();
    f.extenders();
    f.differences()?;
    f.close_unsaid();
    let first = f.first_div.unwrap_or(1);
    source.set_divisions(first, std::mem::take(&mut f.into));
    source.set_events(std::mem::take(&mut f.ranges));
    source.set_programs_stated(std::mem::take(&mut f.programs));
    let said = std::mem::take(&mut f.said);
    let mut score = f.score;
    score.set_source(source);
    for ((pi, bi), c) in f.closed {
        score.close(pi, bi, c);
    }
    // (each doubt's line in the file: the lines' starts found once)
    let breaks: Vec<usize> = match f.doubts.is_empty() {
        true => Vec::new(),
        false => text.match_indices('\n').map(|(i, _)| i).collect(),
    };
    score.doubts = f
        .doubts
        .into_iter()
        .map(|f| {
            let at = f
                .ranges
                .iter()
                .find_map(|r| element_in(text, r.clone(), f.element, f.ty))
                .or_else(|| f.ranges.first().map(|r| r.start as usize));
            let mut d = f.doubt;
            d.xml_line = at.map(|at| 1 + breaks.partition_point(|&b| b < at) as u32);
            d
        })
        .collect();
    say(&mut score, said);
    close_uneven(&mut score);
    Ok(score)
}

/// Where in `text`'s bytes `range` (an item's: a note, a direction) holds the element
/// `<element ... type="ty">` (with `ty` none: of any type but `stop`), the first such.
fn element_in(text: &str, range: Range<u32>, element: &str, ty: Option<&str>) -> Option<usize> {
    let (a, z) = (range.start as usize, (range.end as usize).min(text.len()));
    let item = text.get(a..z)?;
    let has = |tag: &str, ty: &str| {
        tag.contains(&format!("type=\"{ty}\"")) || tag.contains(&format!("type='{ty}'"))
    };
    let open = format!("<{element}");
    let mut from = 0;
    while let Some(i) = item[from..].find(&open) {
        let at = from + i;
        let rest = &item[at + open.len()..];
        let tag = &rest[..rest.find('>').unwrap_or(rest.len())];
        let bounded = rest.starts_with(|c: char| c.is_whitespace() || c == '/' || c == '>');
        let fits = match ty {
            Some(ty) => has(tag, ty),
            None => !has(tag, "stop"),
        };
        if bounded && fits {
            return Some(a + at);
        }
        from = at + open.len();
    }
    None
}

/// Each part's measure of a bar whose voices the compiler's fill check refuses
/// ([`derive::fill`]) closed: the bar's printed text would not compile. (A staff in a time of
/// its own padded to the bar, which the check takes, is left open.)
fn close_uneven(score: &mut Score) {
    let Ok(mut carry) = derive::Carry::new(score) else {
        return;
    };
    let mut uneven: Vec<(usize, usize)> = Vec::new();
    for bi in 0..score.bars.len() {
        for f in derive::fill(score, bi, &carry) {
            if f.has != f.wants {
                if let Some(pi) = score.parts.iter().position(|p| p.id == f.voice.0) {
                    uneven.push((pi, bi));
                }
            }
        }
        match score.carries.get(bi) {
            Some(c) => carry = c.clone(),
            None => break,
        }
    }
    for (pi, bi) in uneven {
        if score.closed(pi, bi).is_none() {
            let what = VOICES_UNEVEN.to_owned();
            score.close(
                pi,
                bi,
                Closed {
                    why: Why::Gap,
                    what,
                    at: None,
                },
            );
        }
    }
}

impl Foreign {
    fn next_seq(&mut self) -> usize {
        self.seq += 1;
        self.seq_at.insert(self.seq, self.item_at.clone());
        self.seq
    }

    fn q(&self, d: i64) -> Q {
        Q::new(d, self.div.max(1))
    }

    /// A length in divisions as the file writes it (a `<duration>`, a decimal read exactly), in
    /// quarters.
    fn qd(&self, d: Q) -> Q {
        d.mul(Q::new(1, self.div.max(1)))
    }

    /// The measure closed for a gap (the first reason found is said).
    fn gap(&mut self, pi: usize, bi: usize, what: impl Into<String>) {
        self.close(pi, bi, Why::Gap, what.into());
    }

    fn unreadable(&mut self, pi: usize, bi: usize, what: impl Into<String>) {
        self.close(pi, bi, Why::Unreadable, what.into());
    }

    fn close(&mut self, pi: usize, bi: usize, why: Why, what: String) {
        let c = self.closed.entry((pi, bi)).or_insert(Closed {
            why,
            what: what.clone(),
            at: None,
        });
        // (a timeline that cannot be trusted says so before any gap)
        if why == Why::Unreadable && c.why == Why::Gap {
            *c = Closed {
                why,
                what,
                at: None,
            };
        }
    }

    /// The metadata and the parts.
    fn header(&mut self, x: &xml::XScore) {
        let h = &x.header;
        let mut meta: BTreeMap<&str, String> = BTreeMap::new();
        if let Some(t) = &h.movement_title {
            meta.insert("title", t.clone());
        }
        if let Some(w) = &h.work_title {
            meta.insert("work", w.clone());
        }
        if let Some(n) = &h.movement_number {
            meta.insert("number", n.clone());
        }
        for c in &h.credits {
            if c.types.iter().any(|t| t == "subtitle") {
                if let Some(w) = c.words.first() {
                    meta.insert("subtitle", w.text.clone());
                }
            }
        }
        if let Some(id) = &h.identification {
            for c in &id.creators {
                let k = match c.kind.as_deref() {
                    Some("composer") => "composer",
                    Some("lyricist" | "poet") => "lyricist",
                    Some("arranger") => "arranger",
                    _ => continue,
                };
                meta.entry(k).or_insert_with(|| c.text.clone());
            }
            if let Some(r) = id.rights.first() {
                meta.insert("rights", r.clone());
            }
            if let Some(e) = &id.encoding {
                if let Some(d) = e.date.first() {
                    meta.insert("transcribed", d.clone());
                }
                if let Some(t) = e.encoder.first() {
                    meta.insert("transcriber", t.clone());
                }
            }
            if let Some(s) = &id.source {
                meta.insert("source", s.clone());
            }
        }
        for k in META_KEYS {
            if let Some(v) = meta.remove(k) {
                self.score.meta.push(((*k).to_owned(), v));
            }
        }
        for (pi, xp) in x.parts.iter().enumerate() {
            let sp = h
                .part_list
                .iter()
                .find(|s| s.id == xp.id)
                .or(h.part_list.get(pi));
            let inst = sp.and_then(|s| s.instruments.first());
            let midi = sp.and_then(|s| {
                inst.and_then(|i| s.midi.iter().find(|m| m.id == i.id))
                    .or(s.midi.first())
            });
            // the part's staves: the first statement of them
            let staves = xp
                .measures
                .iter()
                .flat_map(|m| &m.items)
                .find_map(|i| match &i.what {
                    What::Attributes(a) => a.staves,
                    _ => None,
                })
                .unwrap_or(1)
                .max(1);
            // the divisions: the first part's first statement of them
            if self.first_div.is_none() {
                self.first_div =
                    xp.measures
                        .iter()
                        .flat_map(|m| &m.items)
                        .find_map(|i| match &i.what {
                            What::Attributes(a) => a.divisions.filter(|d| *d > 0),
                            _ => None,
                        });
            }
            self.programs
                .push(midi.is_some_and(|m| m.program.is_some()));
            self.percussion.push(sp.is_some_and(|s| {
                s.midi
                    .iter()
                    .any(|m| m.channel == Some(10) || m.unpitched.is_some())
            }));
            self.score.parts.push(Part {
                id: format!("P{}", pi + 1),
                name: sp.map(|s| s.name.clone()).unwrap_or_default(),
                staves,
                program: midi.and_then(|m| m.program).unwrap_or(1).clamp(1, 128) as u8,
                sound: inst.and_then(|i| i.sound.clone()).unwrap_or_default(),
                lang: None,
                drums: false,
                transpose: None,
                measures: Vec::new(),
            });
        }
    }

    /// One part's measure: its frame, its voices' lines, its marks in them.
    fn measure(&mut self, pi: usize, bi: usize, xm: &xml::XMeasure) {
        let staves = self.score.parts[pi].staves;
        let mut f = PFrame {
            number: xm.number.clone(),
            implicit: xm.implicit == Some(true),
            keys: vec![None; staves as usize],
            times: vec![None; staves as usize],
            clefs: vec![None; staves as usize],
            ..PFrame::default()
        };
        f.decimals = xm.items.iter().any(|it| match &it.what {
            What::Note(n) => n.duration.is_some_and(|d| d.d() != 1) && !n.duration_unwritten,
            What::Backup(d) => d.d() != 1,
            What::Forward(fw) => fw.duration.d() != 1,
            _ => false,
        });
        for g in &xm.gaps {
            if g.fatal {
                self.unreadable(pi, bi, g.what.clone());
            } else {
                self.gap(pi, bi, g.what.clone());
            }
        }
        // (a measure some of whose notes last other than their values, MuseScore's stretch on
        // them too, or one a voice's notes overfill, is read by the file's own arithmetic, as
        // elsewhere)
        let mut div = self.div;
        let mut sums: BTreeMap<Option<String>, Q> = BTreeMap::new();
        let scaled = self.scaled_in(pi, bi).filter(|&(own, _)| {
            xm.items.iter().all(|it| match &it.what {
                What::Attributes(a) => {
                    if let Some(d) = a.divisions.filter(|d| *d > 0) {
                        div = d;
                    }
                    true
                }
                What::Note(n) => {
                    let (Some(k), Some(d), None) = (&n.kind, n.duration, &n.grace) else {
                        return true;
                    };
                    let base = base_of(k.value);
                    if matches!(n.sound, xml::Sounding::Rest { .. }) || base == 0 {
                        return true;
                    }
                    let mut want = written(base, n.dots);
                    if let Some(tm) = &n.time_modification {
                        want = want.mul(Q::new(tm.normal as i64, tm.actual.max(1) as i64));
                    }
                    let sum = sums.entry(n.voice.clone()).or_insert(Q::ZERO);
                    if !n.chord {
                        *sum = sum.add(want);
                    }
                    d.mul(Q::new(1, div.max(1))) == want && sum.le(own)
                }
                _ => true,
            })
        });
        // (or one whose every voice's values, its rests' and its notes', fill its own bar
        // exactly, where some tuplets' notes are written at their values times the tuplet's
        // actual notes, as MuseScore writes them there: each lasts its value, its duration
        // given)
        self.by_values = false;
        let scaled = scaled.or_else(|| {
            let (own, score) = self.scaled_in(pi, bi)?;
            self.by_values = values_fill(xm, own, score, self.div);
            self.by_values.then_some((own, score))
        });
        // (backups and forwards as the compiler writes them, by value, in its own file where so
        // read every voice fills its own bar exactly; MuseScore's, by the score's bar, never do)
        let moves = match scaled {
            Some((own, _)) if self.compiled && moves_by_value(xm, own, self.div) => None,
            s => s,
        };
        let mut t = Q::ZERO;
        // (the file's cursor: where its durations put it. A rest stretched in a bar of local
        // times moves `t` by its written value, until the next backup)
        let mut ft = Q::ZERO;
        let mut reach = Q::ZERO;
        let mut heads: Vec<Head> = Vec::new();
        self.forwards.clear();
        let mut pend: Vec<Pending> = Vec::new();
        let mut last: Option<usize> = None;
        let mut states: BTreeMap<String, VState> = BTreeMap::new();
        for it in &xm.items {
            self.item_at = it.range.clone();
            match &it.what {
                What::Print(p) => {
                    f.new_page |= p.new_page == Some(true);
                    f.new_system |= p.new_system == Some(true);
                }
                // (a barline inside the bar, of a style alone: drawn there, given)
                What::Barline(b)
                    if b.location == Some("middle")
                        && b.repeat.is_none()
                        && b.ending.is_none()
                        && b.fermatas.is_empty()
                        && b.segno.is_none()
                        && b.coda.is_none() =>
                {
                    match b
                        .style
                        .and_then(|s| crate::fmn::parse::BAR_STYLES.iter().find(|x| **x == s))
                    {
                        Some(s) => {
                            let staff = heads.last().map_or(1, |h| h.staff);
                            f.middle.push((t, staff, s));
                        }
                        None => self.gap(pi, bi, MIDDLE_BARLINE),
                    }
                }
                What::Barline(b) => self.barline(pi, bi, b, &mut f),
                What::Attributes(a) => self.attributes(pi, bi, a, t, &mut f, &mut pend),
                What::Note(n) => {
                    if !n.chord && n.grace.is_none() {
                        ft = ft.add(n.duration.map_or(Q::ZERO, |d| self.qd(d)));
                    }
                    let seq = self.next_seq();
                    self.note(
                        (pi, bi),
                        n,
                        it.range.clone(),
                        seq,
                        &mut t,
                        &mut heads,
                        &mut last,
                        &mut states,
                    );
                }
                What::Backup(d) => {
                    last = None;
                    // (in a part in a time of its own, MuseScore goes back by the score's bar:
                    // from where the voice's values have put it, in its own time)
                    let (from, back) = match moves {
                        Some((own, score)) => {
                            (t, self.qd(*d).mul(own).mul(Q::new(score.d(), score.n())))
                        }
                        None => (ft, self.qd(*d)),
                    };
                    ft = sub(from, back);
                    if ft.lt(Q::ZERO) {
                        self.unreadable(pi, bi, "a backup to before the measure's start");
                        ft = Q::ZERO;
                    }
                    t = ft;
                }
                What::Forward(fw) => {
                    last = None;
                    if let (Some(v), Some(s)) = (&fw.voice, fw.staff) {
                        self.forwards.push((v.clone(), s));
                    }
                    let d = match moves {
                        Some((own, score)) => self
                            .qd(fw.duration)
                            .mul(own)
                            .mul(Q::new(score.d(), score.n())),
                        None => self.qd(fw.duration),
                    };
                    t = t.add(d);
                    ft = ft.add(d);
                    // (MuseScore may go forward past its own bar there: the bar is no longer)
                    if let Some((own, _)) = moves {
                        reach = max_q(reach, if own.lt(t) { own } else { t });
                        continue;
                    }
                }
                What::Direction(d) => self.direction(pi, bi, d, t, &mut f, &mut pend),
                What::Harmony(h) => self.harmony(pi, bi, h, t, &mut pend),
                What::FiguredBass(fb) => {
                    let figs: Vec<String> = fb.figures.iter().map(figure_text).collect();
                    if figs.is_empty() || figs.iter().any(|g| figure_xml(g).is_err()) {
                        self.gap(pi, bi, "figured bass fmn cannot write");
                    } else {
                        let seq = self.next_seq();
                        pend.push(Pending {
                            said: MarkSaid::default(),
                            kind: DirKind::Figures(figs),
                            given: MarkGiven::default(),
                            line: None,
                            at: t,
                            staff: 1,
                            seq,
                        });
                    }
                }
                What::Sound(s) => {
                    if let Some(v) = s.tempo.as_ref().and_then(|v| v.parse::<f64>().ok()) {
                        f.sounds.push((t, SoundGiven::Tempo(v)));
                    }
                    if let Some(v) = &s.dynamics {
                        self.loudness_alone(pi, bi, v, t, 1, &mut pend);
                    }
                    if let Some(g) = s.swing.as_ref().and_then(swing_given) {
                        f.sounds.push((t, g));
                    }
                    if !s.instrument_changes.is_empty() {
                        self.gap(pi, bi, INSTRUMENT_CHANGE);
                    }
                    // (a jump played with nothing drawn for it, as a direction's `<sound>`
                    // says one: the frame's, on the first part)
                    if let Some(j) = jump_meant(s, None) {
                        if pi == 0 {
                            f.jumps.push((j, t, 1, None, false, true));
                        } else {
                            self.gap(pi, bi, "jump mark on a part but the first");
                        }
                    }
                }
                What::Listening(_) => self.gap(pi, bi, "element listening"),
                What::Grouping(_) => self.gap(pi, bi, "element grouping"),
                What::Link(_) => self.gap(pi, bi, "element link"),
                What::Bookmark(_) => {}
                // (its gap is said)
                What::Unknown(_) => {}
            }
            reach = max_q(reach, t);
        }
        // (a syllable on a grace note no note follows in the measure)
        if states.values().any(|s| !s.grace_lyrics.is_empty()) {
            self.gap(pi, bi, LYRIC_ON_REST);
        }
        // the lines: each file voice homed on a staff, numbered, in time order
        self.lines(pi, bi, heads, reach, &mut f, pend);
        self.frames[pi].push(f);
    }

    /// The voices' lines of a measure, its marks placed in them.
    fn lines(
        &mut self,
        pi: usize,
        bi: usize,
        heads: Vec<Head>,
        reach: Q,
        f: &mut PFrame,
        mut pend: Vec<Pending>,
    ) {
        let staves = self.score.parts[pi].staves;
        // the file's voices, in their order of appearance
        let mut voices: Vec<(String, Vec<usize>)> = Vec::new();
        for (i, h) in heads.iter().enumerate() {
            match voices.iter_mut().find(|v| v.0 == h.voice) {
                Some(v) => v.1.push(i),
                None => voices.push((h.voice.clone(), vec![i])),
            }
        }
        // each voice's home: the staff most of its notes stand on (or where it goes forward, if
        // it does: a note may stand on another staff, time with nothing drawn does not)
        let mut homed: Vec<(u8, String, Vec<usize>)> = voices
            .into_iter()
            .map(|(v, hs)| {
                let gone: Vec<&u8> = (self.forwards.iter())
                    .filter(|f| f.0 == v)
                    .map(|f| &f.1)
                    .collect();
                let staves_of: Vec<&u8> = if gone.is_empty() {
                    hs.iter().map(|i| &heads[*i].staff).collect()
                } else {
                    gone
                };
                let mut home = commonest(&staves_of).unwrap_or(1);
                // (the commonest, the lowest of those as common)
                let n = staves_of.iter().filter(|s| ***s == home).count();
                for s in 1..home {
                    if staves_of.iter().filter(|x| ***x == s).count() == n {
                        home = s;
                        break;
                    }
                }
                // (but the staff its number names, MuseScore's and the writer's 1 to 4 on the
                // first, 5 to 8 on the second: a voice drawn mostly or wholly on the other
                // staff is still its own staff's)
                let named = v
                    .parse::<u8>()
                    .ok()
                    .filter(|v| *v >= 1)
                    .map(|v| (v - 1) / 4 + 1)
                    .filter(|s| *s <= staves);
                if let Some(s) = named {
                    home = s;
                }
                (home.clamp(1, staves), v, hs)
            })
            .collect();
        homed.sort_by_key(|(home, v, _)| (*home, v.parse::<u32>().unwrap_or(u32::MAX)));
        let mut lines: BTreeMap<(u8, u8), (String, Vec<Item>, Q)> = BTreeMap::new();
        for (home, vtext, hs) in homed {
            // the voice as sequences: a note that starts before the one before ends opens
            // another
            let mut order = hs.clone();
            order.sort_by(|a, b| {
                let (x, y) = (&heads[*a], &heads[*b]);
                (x.at.n() * y.at.d())
                    .cmp(&(y.at.n() * x.at.d()))
                    .then(x.seq.cmp(&y.seq))
            });
            let mut seqs: Vec<(Vec<usize>, Q)> = Vec::new();
            for i in order {
                let h = &heads[i];
                match seqs.iter_mut().find(|s| s.1.le(h.at)) {
                    Some(s) => {
                        s.0.push(i);
                        s.1 = h.at.add(h.dur);
                    }
                    None => seqs.push((vec![i], h.at.add(h.dur))),
                }
            }
            if seqs.len() > 1 {
                self.unreadable(pi, bi, "a voice that overlaps itself");
            }
            let wanted = vtext
                .parse::<u8>()
                .ok()
                .filter(|v| *v >= 1 && (*v - 1) / 4 + 1 == home)
                .map(|v| (v - 1) % 4 + 1);
            for (k, (seq, _)) in seqs.into_iter().enumerate() {
                let free = |v: u8| !lines.contains_key(&(home, v));
                let slot = match wanted.filter(|v| k == 0 && free(*v)) {
                    Some(v) => v,
                    None => match (1..=4).find(|v| free(*v)) {
                        Some(v) => v,
                        None => {
                            self.gap(pi, bi, FIVE_VOICES);
                            (5..=u8::MAX).find(|v| free(*v)).unwrap_or(u8::MAX)
                        }
                    },
                };
                let mut line = Vec::new();
                let mut pos = Q::ZERO;
                let mut prev: Option<EventId> = None;
                for i in seq {
                    let h = &heads[i];
                    if pos.lt(h.at) {
                        let id = self.space(sub(h.at, pos));
                        if let Some(p) = prev {
                            self.space_in_tuplets(id, p, h.id);
                        }
                        line.push(Item::Note(id));
                    }
                    line.push(Item::Note(h.id));
                    prev = Some(h.id);
                    pos = h.at.add(h.dur);
                }
                lines.insert((home, slot), (vtext.clone(), line, pos));
            }
        }
        // every line to the measure's end
        let end = lines.values().fold(reach, |a, l| max_q(a, l.2));
        for (_, line, pos) in lines.values_mut() {
            if pos.lt(end) {
                let id = self.space(sub(end, *pos));
                line.push(Item::Note(id));
                *pos = end;
            }
        }
        // a staff with no line: one of spaces (deriving would give it a rest)
        for st in 1..=staves {
            if !lines.keys().any(|k| k.0 == st) && Q::ZERO.lt(end) {
                let id = self.space(end);
                lines.insert((st, 1), (String::new(), vec![Item::Note(id)], end));
            }
        }
        f.end = Some(end);
        // the marks, by time and the file's order
        pend.sort_by(|a, b| {
            (a.at.n() * b.at.d())
                .cmp(&(b.at.n() * a.at.d()))
                .then(a.seq.cmp(&b.seq))
        });
        for p in pend {
            self.place(pi, bi, &mut lines, p, end);
        }
        // the notes' voices and staves as the file has them
        let mut measure = Measure::default();
        for (&(st, v), (vtext, line, total)) in &lines {
            let mv = (st as u32 - 1) * 4 + v as u32;
            for it in line {
                let Item::Note(n) = it else { continue };
                let ev = &self.score.notes[*n];
                if ev.kind == Kind::Space {
                    continue;
                }
                if !vtext.is_empty() && *vtext != mv.to_string() {
                    self.score.given.entry(*n).or_default().voice = Some(vtext.clone());
                }
            }
            self.totals.insert((pi, bi, (st, v)), *total);
            measure.voices.insert((st, v), line.clone());
        }
        // where each note is, its staff, its ties
        for (&vk, (_, line, _)) in &lines {
            for (ii, it) in line.iter().enumerate() {
                let Item::Note(n) = it else { continue };
                self.notes_at.insert(*n, (pi, bi, vk, ii));
            }
        }
        for h in heads {
            let Some(&(_, _, vk, _)) = self.notes_at.get(&h.id) else {
                continue;
            };
            if staves > 1 && h.staff != vk.0 {
                self.score.notes[h.id].on_staff = Some(h.staff);
            }
            let grace = self.score.notes[h.id].grace.is_some();
            self.file_voices.insert(h.id, h.voice.clone());
            for (p, start) in h.ties {
                self.ties.push(TieEnd {
                    part: pi,
                    note: h.id,
                    voice: vk,
                    sounding: p,
                    start,
                    when: When {
                        bar: bi,
                        at: h.at,
                        seq: h.seq,
                    },
                    grace,
                });
            }
        }
        self.score.parts[pi].measures.push(measure);
    }

    /// Time with nothing written: a space of that length.
    fn space(&mut self, d: Q) -> EventId {
        let mut ev = blank_note(Kind::Space);
        match spell(d) {
            Some((b, dots)) => (ev.base, ev.dots) = (b, dots),
            None => ev.scale = Some(scale_of(d)),
        }
        ev.dur = d;
        let id = self.score.notes.len();
        self.score.notes.push(ev);
        id
    }

    /// A space between two notes of a tuplet (a `<forward>` inside its bracket) is in it: the
    /// tuplets the note before leaves open and the note after goes on in, its value the one
    /// it lasts in them.
    fn space_in_tuplets(&mut self, space: EventId, before: EventId, after: EventId) {
        let open = self.score.notes[before].tuplets.iter().take_while(|t| !t.3);
        let going = self.score.notes[after].tuplets.iter().take_while(|t| !t.2);
        let shared: Vec<(u32, u32, bool, bool)> = open
            .zip(going)
            .take_while(|(a, b)| (a.0, a.1) == (b.0, b.1))
            .map(|(a, _)| (a.0, a.1, false, false))
            .collect();
        if shared.is_empty() {
            return;
        }
        let ev = &self.score.notes[space];
        let value = shared
            .iter()
            .fold(ev.dur, |d, t| d.mul(Q::new(t.0 as i64, t.1 as i64)));
        if let Some((b, dots)) = spell(value) {
            let ev = &mut self.score.notes[space];
            (ev.base, ev.dots, ev.scale) = (b, dots, None);
            ev.tuplets = shared;
            self.score.given.entry(space).or_default().forward = true;
        }
    }

    /// A mark put in a line of its staff at its time.
    fn place(
        &mut self,
        pi: usize,
        bi: usize,
        lines: &mut BTreeMap<(u8, u8), (String, Vec<Item>, Q)>,
        p: Pending,
        end: Q,
    ) {
        let staff = p.staff;
        let id = self.score.new_mark_id();
        let dir = DirEv {
            kind: p.kind,
            at: p.at,
            id,
        };
        if let Some(g) = Some(p.given).filter(|g| *g != MarkGiven::default()) {
            self.score.given_marks.insert(id, g);
        }
        if let Some(b) = p.said.bracket {
            self.said.brackets.push((id, b));
        }
        if let Some(f) = p.said.frame {
            self.said.fretboards.push((id, f));
        }
        if let Some(l) = p.said.loud {
            self.score.loudness.insert(id, l);
        }
        // a line of dashes opened while another is open on its staff goes in a line of its own
        // (`.fmn` opens one line of dashes in a voice at a time)
        let open = self.dashes_open.entry((pi, staff)).or_default();
        let own_line = match p.line {
            Some((Line::Dashes, true, _)) => {
                *open += 1;
                *open > 1
            }
            Some((Line::Dashes, false, _)) => {
                *open = open.saturating_sub(1);
                false
            }
            _ => false,
        };
        if let Some((line, start, number)) = p.line {
            self.ends.push(FEnd {
                end: End {
                    line,
                    start,
                    number,
                    anchor: Anchor::Mark(id),
                    part: pi,
                    when: When {
                        bar: bi,
                        at: p.at,
                        seq: p.seq,
                    },
                },
                // (a mark's end pairs first with a start on its staff: MuseScore numbers
                // the hairpins of each staff apart)
                voice: format!("staff {staff}"),
                order: 0,
            });
        }
        // a line of the staff with a note's boundary there: before the note that starts
        // there (after the marks already there), or at its end
        let keys: Vec<(u8, u8)> = if own_line {
            Vec::new()
        } else {
            lines.keys().copied().filter(|k| k.0 == staff).collect()
        };
        for k in &keys {
            let Some((_, line, _)) = lines.get_mut(k) else {
                continue;
            };
            let mut pos = Q::ZERO;
            let mut at = None;
            for (ii, it) in line.iter().enumerate() {
                match it {
                    Item::Dir(_) => {}
                    Item::Note(n) => {
                        if pos == p.at {
                            at = Some(ii);
                            break;
                        }
                        if p.at.lt(pos) {
                            break;
                        }
                        pos = pos.add(self.score.notes[*n].dur);
                    }
                }
            }
            if at.is_none() && pos == p.at {
                at = Some(line.len());
            }
            if let Some(ii) = at {
                line.insert(ii, Item::Dir(dir));
                return;
            }
        }
        // a space of a line split there
        for k in &keys {
            let Some((_, line, _)) = lines.get_mut(k) else {
                continue;
            };
            let mut pos = Q::ZERO;
            for ii in 0..line.len() {
                let Item::Note(n) = line[ii] else { continue };
                let d = self.score.notes[n].dur;
                let after = pos.add(d);
                if self.score.notes[n].kind == Kind::Space && pos.lt(p.at) && p.at.lt(after) {
                    let (a, b) = (sub(p.at, pos), sub(after, p.at));
                    let first = self.space(a);
                    let second = self.space(b);
                    let Some((_, line, _)) = lines.get_mut(k) else {
                        return;
                    };
                    line.splice(
                        ii..=ii,
                        [Item::Note(first), Item::Dir(dir), Item::Note(second)],
                    );
                    return;
                }
                pos = after;
            }
        }
        // a line of spaces of its own
        if let Some(v) = (1..=4).find(|v| !lines.contains_key(&(staff, *v))) {
            if staff >= 1 && staff <= self.score.parts[pi].staves {
                let mut line = Vec::new();
                if Q::ZERO.lt(p.at) {
                    line.push(Item::Note(self.space(p.at)));
                }
                line.push(Item::Dir(dir));
                let total = max_q(end, p.at);
                if p.at.lt(total) {
                    line.push(Item::Note(self.space(sub(total, p.at))));
                }
                lines.insert((staff, v), (String::new(), line, total));
                return;
            }
        }
        self.gap(
            pi,
            bi,
            "direction at a time where no voice of its staff can hold it",
        );
        // (kept in the first line, so that a span that ends on it still has its end)
        if let Some(l) = lines.values_mut().next() {
            l.1.push(Item::Dir(dir));
        }
    }

    fn barline(&mut self, pi: usize, bi: usize, b: &xml::Barline, f: &mut PFrame) {
        // (a fermata of the plain shape over the bar's end, one a staff: `barline fermata`)
        let staves = self.score.parts[pi].staves;
        let kinds: Vec<&'static str> = b
            .fermatas
            .iter()
            .filter(|f| f.shape.is_empty())
            .map(|f| f.kind.unwrap_or("upright"))
            .collect();
        if !b.fermatas.is_empty() {
            let said = ["upright", "inverted"].into_iter().find(|k| {
                kinds.len() == b.fermatas.len()
                    && (kinds == crate::musicxml::barline_fermatas(k, staves) || kinds == [*k])
            });
            // (plain fermatas, one a staff at most, drawn otherwise than the writer draws
            // them: the first's kind the bar's, how they are drawn a given)
            let drawn = (kinds.len() == b.fermatas.len() && kinds.len() <= staves as usize)
                .then(|| kinds.first().copied())
                .flatten();
            match (b.location.unwrap_or("right"), said, drawn) {
                ("right", Some(k), _) => {
                    f.fermata = Some(k);
                    f.fermata_once = staves > 1 && kinds.len() == 1;
                }
                ("right", None, Some(k)) => {
                    f.fermata = Some(k);
                    f.fermatas_drawn = Some(kinds.clone());
                }
                _ => self.gap(pi, bi, BARLINE_FERMATA),
            }
            if f.fermata.is_some() && f.fermatas_drawn.is_none() {
                f.fermata_kinds = kinds;
            }
        }
        if b.segno.is_some() || b.coda.is_some() {
            self.gap(pi, bi, "segno or coda on a barline");
        }
        if let Some(r) = &b.repeat {
            if r.winged.is_some_and(|w| w != "none") {
                self.gap(pi, bi, "repeat barline with wings");
            }
        }
        let style_gap = |me: &mut Self, s: &str| {
            if s == "none" {
                me.gap(pi, bi, INVISIBLE_BARLINE);
            } else {
                me.gap(pi, bi, BARLINE_STYLE);
            }
        };
        match b.location.unwrap_or("right") {
            "left" => {
                match (b.style, &b.repeat) {
                    // (a repeat whatever its style: the style drawn is given)
                    (style, Some(r)) if r.direction == "forward" => {
                        f.left = Some("repeat-start");
                        if style != Some("heavy-light") {
                            f.left_style = Some(style);
                        }
                    }
                    (None, None) => {}
                    (Some(s), None) => style_gap(self, s),
                    _ => self.gap(pi, bi, "repeat barline of its own style"),
                }
                if let Some(e) = &b.ending {
                    if e.kind == "start" {
                        f.ending_start = Some((
                            e.number.clone(),
                            e.text.clone(),
                            e.print_object == Some(false),
                        ));
                    } else {
                        self.gap(pi, bi, "ending that ends at a bar's start");
                    }
                }
            }
            "right" => {
                match (b.style, &b.repeat) {
                    (style, Some(r)) if r.direction == "backward" => {
                        f.right = Some("repeat-end");
                        f.repeat_times = r.times;
                        if style != Some("light-heavy") {
                            f.right_style = Some(style);
                        }
                    }
                    (Some("light-heavy"), None) => f.right = Some("final"),
                    (Some("light-light"), None) => f.right = Some("double"),
                    (None, None) => {}
                    // (another style: `barline none`, `barline dashed`)
                    (Some(s), None) if crate::fmn::parse::BAR_STYLES.contains(&s) => {
                        f.right = crate::fmn::parse::BAR_STYLES
                            .iter()
                            .find(|x| **x == s)
                            .copied()
                    }
                    (Some(s), None) => style_gap(self, s),
                    _ => self.gap(pi, bi, "repeat barline of its own style"),
                }
                if let Some(e) = &b.ending {
                    match e.kind {
                        "stop" | "discontinue" => {
                            f.ending_stop = Some((
                                e.number.clone(),
                                e.kind == "stop",
                                e.print_object == Some(false),
                            ))
                        }
                        _ => self.gap(pi, bi, "ending that starts at a bar's end"),
                    }
                }
            }
            _ => self.gap(pi, bi, MIDDLE_BARLINE),
        }
    }

    fn attributes(
        &mut self,
        pi: usize,
        bi: usize,
        a: &xml::Attributes,
        t: Q,
        f: &mut PFrame,
        pend: &mut Vec<Pending>,
    ) {
        let staves = self.score.parts[pi].staves;
        if let Some(d) = a.divisions.filter(|d| *d > 0) {
            self.div = d;
        }
        if a.staves.is_some_and(|s| s != staves) {
            self.gap(pi, bi, STAVES_CHANGE);
        }
        let at_start = t == Q::ZERO;
        let number_ok = |n: Option<u8>| n.is_none_or(|n| n >= 1 && n <= staves);
        for k in &a.keys {
            if !number_ok(k.number) {
                self.gap(pi, bi, "key of no staff of the part");
                continue;
            }
            if at_start {
                let v = key_of(k);
                match k.number {
                    None => f.keys.fill(Some(v)),
                    Some(n) => f.keys[n as usize - 1] = Some(v),
                }
                if k.print_object == Some(false) {
                    f.hidden.push((Sign::Key, k.number));
                }
            } else {
                if k.print_object == Some(false) {
                    self.gap(pi, bi, "key not printed inside a bar");
                }
                let seq = self.next_seq();
                pend.push(Pending {
                    said: MarkSaid::default(),
                    kind: DirKind::Key(k.fifths as i8, k.mode.clone().unwrap_or_default()),
                    given: MarkGiven::default(),
                    line: None,
                    at: t,
                    staff: k.number.unwrap_or(1),
                    seq,
                });
            }
        }
        for tm in &a.times {
            if !number_ok(tm.number) {
                self.gap(pi, bi, "time of no staff of the part");
                continue;
            }
            let Some(time) = time_fit(tm) else {
                self.gap(pi, bi, TIME_SIGNATURE);
                continue;
            };
            if !at_start {
                self.gap(pi, bi, "time signature change inside a bar");
                continue;
            }
            match tm.number {
                None => f.times.fill(Some(time)),
                Some(n) => f.times[n as usize - 1] = Some(time),
            }
            if tm.print_object == Some(false) {
                f.hidden.push((Sign::Time, tm.number));
            }
        }
        for c in &a.clefs {
            if !number_ok(c.number) {
                self.gap(pi, bi, "clef of no staff of the part");
                continue;
            }
            let Some(clef) = clef_named(c) else {
                self.gap(pi, bi, CLEF_NAME);
                continue;
            };
            // (a second clef at the bar's start is a change there)
            let again = match c.number {
                None => f.clefs.iter().any(Option::is_some),
                Some(n) => f.clefs[n as usize - 1].is_some(),
            };
            if at_start && !again {
                match c.number {
                    None => f.clefs.fill(Some(clef)),
                    Some(n) => f.clefs[n as usize - 1] = Some(clef),
                }
                if c.print_object == Some(false) {
                    f.hidden.push((Sign::Clef, c.number.filter(|_| staves > 1)));
                }
            } else {
                if c.print_object == Some(false) {
                    self.gap(pi, bi, "clef not printed inside a bar");
                }
                let seq = self.next_seq();
                pend.push(Pending {
                    said: MarkSaid::default(),
                    kind: DirKind::Clef(clef),
                    given: MarkGiven::default(),
                    line: None,
                    at: t,
                    staff: c.number.unwrap_or(1),
                    seq,
                });
            }
        }
        let id = self.score.parts[pi].id.clone();
        for d in &a.staff_details {
            let st = d.number.unwrap_or(1);
            let tuning: Vec<Pitch> = d
                .tunings
                .iter()
                .map(|t| {
                    let step = t.step.chars().next().unwrap_or('C');
                    plain_pitch(step, t.alter.unwrap_or(0) as i8, t.octave as i8)
                })
                .collect();
            let lines = d
                .lines
                .filter(|l| tuning.is_empty() || *l as usize != tuning.len());
            if bi == 0 && at_start {
                if lines.is_some() || !tuning.is_empty() {
                    self.score
                        .staff_details
                        .push((id.clone(), st, lines, tuning));
                }
            } else {
                let was = self
                    .score
                    .staff_details
                    .iter()
                    .find(|x| x.0 == id && x.1 == st);
                // (staff details that state no lines and no tuning change neither)
                let same = match was {
                    _ if lines.is_none() && tuning.is_empty() => true,
                    Some(w) => w.2 == lines && w.3 == tuning,
                    None => tuning.is_empty() && lines.is_none_or(|l| l == 5),
                };
                if !same {
                    self.gap(pi, bi, STAVES_CHANGE);
                }
            }
        }
        if let Some(tr) = a.transposes.first() {
            let o = tr.octave_change.unwrap_or(0);
            let v = (tr.diatonic.unwrap_or(0) + 7 * o, tr.chromatic + 12 * o);
            if bi == 0 && at_start {
                self.score.parts[pi].transpose = Some(v).filter(|v| *v != (0, 0));
            } else if self.score.parts[pi].transpose.unwrap_or((0, 0)) != v {
                self.gap(pi, bi, "transposition change inside the piece");
            }
        }
    }

    /// A `<note>`: a new note in its voice, or (`<chord/>`) another pitch of the one before.
    #[allow(clippy::too_many_arguments)]
    fn note(
        &mut self,
        (pi, bi): (usize, usize),
        n: &xml::Note,
        range: Range<u32>,
        seq: usize,
        t: &mut Q,
        heads: &mut Vec<Head>,
        last: &mut Option<usize>,
        states: &mut BTreeMap<String, VState>,
    ) {
        let staves = self.score.parts[pi].staves;
        let staff = n.staff.unwrap_or(1);
        if staff < 1 || staff > staves {
            self.gap(pi, bi, "note on no staff of the part");
        }
        let staff = staff.clamp(1, staves);
        let pitch = match &n.sound {
            xml::Sounding::Pitch {
                step,
                alter,
                octave,
            } => Some((*step, alter.unwrap_or(0) as i8, *octave as i8)),
            xml::Sounding::Unpitched { step, octave } => Some((*step, 0, *octave as i8)),
            xml::Sounding::Rest { .. } => None,
        };
        let cents = n.alter_micro.map(|m| {
            self.gap(pi, bi, QUARTER_TONE);
            (m - m.round()) * 100.0
        });
        let accidental = match &n.accidental {
            None => None,
            Some(a) => {
                let alter = match a.value {
                    "flat-flat" => Some(-2),
                    "flat" | "natural-flat" => Some(-1),
                    "natural" => Some(0),
                    "sharp" | "natural-sharp" => Some(1),
                    "double-sharp" => Some(2),
                    _ => None,
                };
                match alter {
                    Some(al) => Some((al, a.parentheses == Some(true), a.bracket == Some(true))),
                    None => {
                        self.gap(pi, bi, "accidental fmn cannot write");
                        None
                    }
                }
            }
        };
        let natural = n.accidental.as_ref().and_then(|a| match a.value {
            "natural-sharp" => Some(NaturalWith::Sharp),
            "natural-flat" => Some(NaturalWith::Flat),
            _ => None,
        });
        let size = n.kind.as_ref().and_then(|k| k.size);
        // (a head in parentheses: its pitch's, `-head:paren`)
        let parentheses = n
            .notehead
            .as_ref()
            .is_some_and(|h| h.parentheses == Some(true));
        // the ties on its pitch: its sound (`<tie>`) or its curve (`<tied>`), either alone
        // being the tie (Dorico and Finale write a tie as its curve alone); what the file
        // leaves out of the two, and how it draws the curve, a given
        let mut ties: Vec<(PitchKey, bool)> = Vec::new();
        let mut tie_drawn: Vec<(PitchKey, bool, SpanGiven)> = Vec::new();
        if let Some(p) = pitch {
            let mut curves: Vec<(&str, SpanGiven)> = Vec::new();
            for no in &n.notations {
                for item in &no.items {
                    if let Notation::Tied {
                        kind,
                        line_type,
                        placement,
                        orientation,
                        ..
                    } = item
                    {
                        // (a curve drawn dashed or dotted: given)
                        let drawn = line_type.filter(|l| *l != "solid");
                        if matches!(*kind, "start" | "stop") {
                            let g = SpanGiven {
                                side: side_of(*placement),
                                orientation: orientation_of(*orientation),
                                line_type: drawn,
                                ..SpanGiven::default()
                            };
                            curves.push((kind, g));
                        } else if drawn.is_some() {
                            self.gap(pi, bi, DASHED_SLUR);
                        }
                    }
                }
            }
            for k in ["stop", "start"] {
                let sound = n.ties.contains(&k);
                let curve = curves.iter().find(|c| c.0 == k).map(|c| c.1);
                if !sound && curve.is_none() {
                    continue;
                }
                ties.push((p, k == "start"));
                let mut g = curve.unwrap_or_default();
                // (this end's, in the first place: the two ends are joined as they pair)
                g.tie_unsounded = (!sound, false);
                g.tie_undrawn = (curve.is_none(), false);
                tie_drawn.push((p, k == "start", g));
            }
        }
        if n.chord {
            let Some(hi) = *last else {
                self.unreadable(pi, bi, "a chord's note with no note before it");
                return;
            };
            let head = heads[hi].id;
            let Some(p) = pitch else {
                self.unreadable(pi, bi, "a rest in a chord");
                return;
            };
            if !matches!(self.score.notes[head].kind, Kind::Pitches(_)) {
                self.unreadable(pi, bi, "a chord's note after a rest");
                return;
            }
            self.ranges.entry(head).or_default().push(range);
            heads[hi].ties.extend(ties);
            for (p, start, g) in tie_drawn {
                self.tie_drawn.insert((head, p, start), g);
            }
            if staff != heads[hi].staff {
                self.gap(pi, bi, CHORD_DIFFERS);
            }
            let (own_head, own_fill) = self.head(pi, bi, n.notehead.as_ref());
            let ev = &mut self.score.notes[head];
            let (first_head, first_fill, first_cue) = (ev.notehead, ev.head_fill, ev.cue);
            let mut k = 0;
            let mut twice = false;
            if let Kind::Pitches(ps) = &mut ev.kind {
                let q = plain_pitch(p.0, p.1, p.2);
                twice = ps.iter().any(|x| x.key() == q.key());
                ps.push(q);
                k = ps.len() - 1;
            }
            if twice {
                self.gap(pi, bi, "chord with one pitch twice (a unison)");
            }
            // (its head drawn otherwise than the chord's first: its own, `<c4 e4-head:x>`)
            let plain = |h: Option<&str>| h.is_none_or(|h| h == "diamond");
            let mut drawn = PitchDrawn {
                parentheses,
                ..PitchDrawn::default()
            };
            if own_head != first_head && !(plain(own_head) && plain(first_head)) {
                drawn.head = Some(own_head.unwrap_or("normal"));
            }
            if own_fill != first_fill {
                drawn.fill = own_fill;
            }
            let cue = size == Some("cue");
            if cue != first_cue {
                drawn.cue = Some(cue);
            }
            let silent = self.score.notes[head].silent;
            if let Kind::Pitches(ps) = &mut self.score.notes[head].kind {
                ps[k].drawn = drawn;
            }
            if n.cue != silent {
                drawn.silent = Some(n.cue);
            }
            if let Kind::Pitches(ps) = &mut self.score.notes[head].kind {
                ps[k].drawn.silent = drawn.silent;
            }
            if own_fill.is_none() && first_fill.is_some() {
                self.gap(pi, bi, CHORD_DIFFERS);
            }
            // the chord's note's own marks: its fingering, string, fret, its arpeggio
            let mut arpeggiate = false;
            let hidden_head = self
                .score
                .given
                .get(&head)
                .is_some_and(|g| g.notations_hidden);
            if n.notations
                .iter()
                .any(|no| !no.items.is_empty() && (no.print_object == Some(false)) != hidden_head)
            {
                self.gap(pi, bi, NOTATIONS_HIDDEN);
            }
            for no in &n.notations {
                for item in &no.items {
                    match item {
                        Notation::Tied { .. } => {}
                        Notation::Arpeggiate { direction, .. } => {
                            arpeggiate = true;
                            if direction.is_some() {
                                self.gap(pi, bi, ARPEGGIO_ARROW);
                            }
                        }
                        Notation::NonArpeggiate { kind, .. } => {
                            let e = self.nonarps.entry(head).or_insert((pi, bi, Vec::new()));
                            e.2.push((k, kind));
                        }
                        Notation::Technical(ts) => {
                            for tc in ts {
                                self.chord_technical(pi, bi, head, k, tc);
                            }
                        }
                        // (a slur drawn from or to the chord's other note: the chord's slur, drawn
                        // there as given)
                        Notation::Slur {
                            kind: kind @ ("start" | "stop"),
                            number,
                            line_type,
                            placement,
                            orientation,
                        } if k <= u8::MAX as usize => {
                            let start = *kind == "start";
                            let number = number.unwrap_or(1);
                            let h = &heads[hi];
                            let when = When {
                                bar: bi,
                                at: h.at,
                                seq: h.seq,
                            };
                            self.ends.push(FEnd {
                                end: End {
                                    line: Line::Slur,
                                    start,
                                    number,
                                    anchor: Anchor::Note(head),
                                    part: pi,
                                    when,
                                },
                                voice: h.voice.clone(),
                                order: 0,
                            });
                            let mut sg = SpanGiven {
                                side: side_of(*placement),
                                orientation: orientation_of(*orientation),
                                line_type: line_type.filter(|l| *l != "solid"),
                                ..SpanGiven::default()
                            };
                            if start {
                                sg.pitch.0 = k as u8;
                            } else {
                                sg.pitch.1 = k as u8;
                            }
                            self.span_given.push((when.seq, start, sg));
                        }
                        _ => self.gap(pi, bi, "mark on a chord's other note"),
                    }
                }
            }
            let ev = &self.score.notes[head];
            if arpeggiate != ev.articulations.iter().any(|a| a == "arpeggiate") {
                self.gap(pi, bi, "arpeggio on some notes of a chord only");
            }
            if !n.lyrics.is_empty() {
                self.gap(pi, bi, "lyric on a chord's other note");
            }
            let file = self.files.entry(head).or_default();
            file.accidentals.push(accidental);
            let g = self.score.given.entry(head).or_default();
            while g.ids.len() < k {
                g.ids.push(None);
            }
            g.ids.push(n.id.clone());
            while g.instruments.len() < k {
                g.instruments.push(None);
            }
            g.instruments.push(n.instrument.clone());
            while g.naturals.len() < k {
                g.naturals.push(None);
            }
            g.naturals.push(natural);
            while g.cents.len() < k {
                g.cents.push(None);
            }
            g.cents.push(cents);
            return;
        }
        let hidden = n.print_object == Some(false);
        let rest_measure = matches!(
            n.sound,
            xml::Sounding::Rest {
                measure: Some(true),
                ..
            }
        );
        // (a rest not printed that carries a mark is a rest drawn so: `s` carries none)
        let marked = n
            .notations
            .iter()
            .flat_map(|ns| &ns.items)
            .any(|m| !matches!(m, xml::Notation::Tuplet { .. }));
        let rest_hidden = hidden && pitch.is_none() && marked;
        let kind = match pitch {
            Some(p) => Kind::Pitches(vec![plain_pitch(p.0, p.1, p.2)]),
            None if hidden && !marked => Kind::Space,
            None if rest_measure => Kind::BarRest,
            None => Kind::Rest,
        };
        if hidden && pitch.is_some() {
            self.gap(pi, bi, "note not printed (print-object=no)");
        }
        let grace = n.grace.is_some();
        let mut dur = if grace {
            Q::ZERO
        } else {
            n.duration.map_or(Q::ZERO, |d| self.qd(d))
        };
        // (in a part in a time of its own, a whole bar's rest lasts its own bar, and a rest
        // with no type what its duration is in its own time: the file has them by the score's)
        if let (Some((own, score)), None) = (self.scaled_in(pi, bi), pitch) {
            if rest_measure {
                dur = own;
            } else if n.kind.is_none() && !grace {
                dur = dur.mul(own).mul(Q::new(score.d(), score.n()));
            }
        }
        let vtext = n.voice.clone().unwrap_or_else(|| "1".into());
        let mut ev = blank_note(kind.clone());
        ev.grace = n.grace.as_ref().map(|g| g.slash == Some(true));
        let mut given = Given {
            duration_unwritten: n.duration_unwritten,
            ..Given::default()
        };
        if let Some(g) = &n.grace {
            if let Some(s) = &g.steal_time_previous {
                match s.parse::<f64>() {
                    Ok(v) if v >= 0.0 && v.fract() == 0.0 && v > 0.0 => ev.steal = v as u32,
                    _ => self.gap(pi, bi, "grace note's time taken otherwise"),
                }
            }
            let mut gg = GraceGiven::default();
            if let Some(s) = &g.steal_time_following {
                match s.parse::<f64>() {
                    Ok(v) if v >= 0.0 && v.fract() == 0.0 => gg.steal_following = Some(v as u32),
                    _ => self.gap(pi, bi, "grace note's time taken otherwise"),
                }
            }
            if let Some(s) = &g.make_time {
                match s.parse::<i64>() {
                    Ok(v) if v > 0 => gg.make_time = Some(self.q(v)),
                    _ => self.gap(pi, bi, "grace note's time taken otherwise"),
                }
            }
            if gg != GraceGiven::default() {
                given.grace = Some(gg);
            }
            if pitch.is_none() {
                self.gap(pi, bi, "grace rest");
            }
        }
        // (a hidden rest is time passing: nothing of it is small or silent)
        ev.silent = n.cue && kind != Kind::Space;
        let st = states.entry(vtext.clone()).or_default();
        match &n.kind {
            Some(k) => {
                ev.base = base_of(k.value);
                ev.dots = n.dots;
                match k.size {
                    None => {}
                    Some("cue") => ev.cue = kind != Kind::Space,
                    Some("grace-cue") => given.grace_cue = true,
                    Some(_) => self.gap(pi, bi, "note size fmn cannot write"),
                }
                if ev.base == 0 {
                    self.gap(pi, bi, "note value fmn cannot write");
                }
                if kind == Kind::BarRest {
                    self.gap(pi, bi, "whole bar's rest with a value written");
                }
            }
            None if kind == Kind::BarRest => {
                (ev.base, ev.dots) = st.value.unwrap_or((1, 0));
            }
            // (the value its duration lasts, out of a tuplet: drawn so, written with no type;
            // a length no one value lasts, a quarter that lasts so many quarters, as time with
            // nothing written is: `r/4*5/4`)
            None if kind != Kind::Space => {
                if n.time_modification.is_none() && Q::ZERO.lt(dur) {
                    given.type_unwritten = true;
                } else {
                    self.gap(pi, bi, "note with no type");
                }
            }
            None => {}
        }
        if ev.base == 0 || (n.kind.is_none() && kind != Kind::BarRest) {
            match spell(dur) {
                Some((b, d)) => (ev.base, ev.dots) = (b, d),
                None => (ev.base, ev.dots) = (4, 0),
            }
        }
        let (head, fill) = self.head(pi, bi, n.notehead.as_ref());
        ev.notehead = head;
        ev.head_fill = fill;
        if let Kind::Pitches(ps) = &mut ev.kind {
            ps[0].drawn.parentheses = parentheses;
        }
        // the marks
        let mut tuplet_starts: Vec<(Option<u8>, Option<Ratio>)> = Vec::new();
        let mut tuplet_stops: Vec<Option<u8>> = Vec::new();
        // (each start's bracket and number as drawn, and whether it is hidden)
        let mut shown_tuplets: Vec<(Option<bool>, Option<&'static str>, bool)> = Vec::new();
        let mut lines: Vec<(Line, bool, u8)> = Vec::new();
        let mut arts: Vec<String> = Vec::new();
        let mut nonarp: Option<&'static str> = None;
        let mut span_given: Vec<(Line, bool, u8, SpanGiven)> = Vec::new();
        // (the slurs the file marks as going on over the note, by number)
        let mut continues: Vec<u8> = Vec::new();
        // (marks for playback only: every notations hidden, no tuplet among them)
        let hidden_all = n.notations.iter().all(|no| no.print_object == Some(false))
            && n.notations
                .iter()
                .flat_map(|no| &no.items)
                .all(|i| !matches!(i, Notation::Tuplet { .. }));
        given.notations_hidden = hidden_all && !n.notations.is_empty();
        for no in &n.notations {
            // (MuseScore hides a tuplet's number and bracket by hiding its notations)
            let hidden = no.print_object == Some(false);
            if hidden
                && !hidden_all
                && !no
                    .items
                    .iter()
                    .all(|i| matches!(i, Notation::Tuplet { .. }))
            {
                self.gap(pi, bi, NOTATIONS_HIDDEN);
            }
            for item in &no.items {
                match item {
                    Notation::Tied {
                        kind,
                        placement,
                        orientation,
                        ..
                    } => {
                        if *kind == "let-ring" {
                            arts.push("let-ring".into());
                        }
                        let _ = (placement, orientation);
                    }
                    Notation::Slur {
                        kind,
                        number,
                        line_type,
                        placement,
                        orientation,
                    } => {
                        // (a curve drawn dashed or dotted: given)
                        let drawn = line_type.filter(|l| *l != "solid");
                        if drawn.is_some() && !matches!(*kind, "start" | "stop") {
                            self.gap(pi, bi, DASHED_SLUR);
                        }
                        if *kind == "continue" && drawn.is_none() {
                            continues.push(number.unwrap_or(1));
                        }
                        if matches!(*kind, "start" | "stop") {
                            let num = number.unwrap_or(1);
                            lines.push((Line::Slur, *kind == "start", num));
                            let sg = SpanGiven {
                                number: None,
                                side: side_of(*placement),
                                orientation: orientation_of(*orientation),
                                line_type: drawn,
                                ..SpanGiven::default()
                            };
                            if sg != SpanGiven::default() {
                                span_given.push((Line::Slur, *kind == "start", num, sg));
                            }
                        }
                    }
                    Notation::Tuplet {
                        kind,
                        number,
                        actual,
                        normal,
                        bracket,
                        show_number,
                        ..
                    } => {
                        if *kind == "start" {
                            tuplet_starts.push((*number, actual.zip(*normal)));
                            shown_tuplets.push((*bracket, *show_number, hidden));
                        } else {
                            tuplet_stops.push(*number);
                        }
                    }
                    Notation::Glissando { kind, number, .. } => {
                        if *kind == "start" {
                            ev.gliss_start = true;
                        }
                        lines.push((Line::Glissando, *kind == "start", number.unwrap_or(1)));
                    }
                    Notation::Slide { .. } => self.gap(pi, bi, SLIDE),
                    Notation::Articulations(a) => {
                        for m in a {
                            if ARTICULATIONS.contains(&m.name) {
                                arts.push(m.name.to_owned());
                                if let Some(s) = side_of(m.placement) {
                                    given.sides.push((m.name.to_owned(), s));
                                }
                                match (m.name, m.text.as_str()) {
                                    ("breath-mark", "comma") => {
                                        given.breath = Some(BreathShape::Comma)
                                    }
                                    ("breath-mark", "tick") => {
                                        given.breath = Some(BreathShape::Tick)
                                    }
                                    ("breath-mark", "upbow") => {
                                        given.breath = Some(BreathShape::Upbow)
                                    }
                                    ("breath-mark", "salzedo") => {
                                        given.breath = Some(BreathShape::Salzedo)
                                    }
                                    ("caesura", "normal") => {
                                        given.caesura = Some(CaesuraShape::Normal)
                                    }
                                    ("caesura", "thick") => {
                                        given.caesura = Some(CaesuraShape::Thick)
                                    }
                                    ("caesura", "short") => {
                                        given.caesura = Some(CaesuraShape::Short)
                                    }
                                    ("caesura", "curved") => {
                                        given.caesura = Some(CaesuraShape::Curved)
                                    }
                                    ("caesura", "single") => {
                                        given.caesura = Some(CaesuraShape::Single)
                                    }
                                    ("breath-mark" | "caesura", "") => {}
                                    ("breath-mark" | "caesura", _) => {
                                        self.gap(pi, bi, "breath mark or caesura of another shape")
                                    }
                                    _ => {}
                                }
                            } else if m.name == "other-articulation" {
                                // (a SMuFL glyph by its name alone, drawn as an
                                // articulation: `-sym:NAME`, so drawn a given)
                                match &m.smufl {
                                    Some(g) if m.text.is_empty() && glyph(g) => {
                                        arts.push(format!("symbol:{g}"));
                                        given.symbols_articulated.push(g.clone());
                                    }
                                    _ => self.gap(pi, bi, LOOSE_SYMBOL),
                                }
                            } else {
                                self.gap(pi, bi, "articulation fmn has no name for");
                            }
                        }
                    }
                    Notation::Ornaments(os) => {
                        let mut trill = false;
                        let mut turn = false;
                        // (the trill or mordent an accidental after it belongs to)
                        let mut ornament: Option<&'static str> = None;
                        for o in os {
                            match o {
                                Ornament::Tremolo { kind, marks } => {
                                    let ty: Option<&'static str> = match *kind {
                                        None | Some("single") => Some("single"),
                                        Some("start") => Some("start"),
                                        Some("stop") => Some("stop"),
                                        _ => None,
                                    };
                                    match ty {
                                        Some(ty) if (1..=4).contains(marks) && !grace => {
                                            ev.tremolo = Some((*marks, ty))
                                        }
                                        _ => self.gap(pi, bi, TREMOLO),
                                    }
                                }
                                Ornament::WavyLine { kind, number } => {
                                    match (*kind, trill) {
                                        ("stop", false) => ev.wavy_stop = true,
                                        ("start", true) => ev.wavy_start = true,
                                        ("stop", true) if ev.wavy_start => {
                                            ev.wavy_start = false;
                                            ev.wavy_whole = true;
                                        }
                                        _ => {
                                            self.gap(pi, bi, "trill line fmn cannot write");
                                            continue;
                                        }
                                    }
                                    lines.push((
                                        Line::Trill,
                                        *kind == "start",
                                        number.unwrap_or(1),
                                    ));
                                }
                                Ornament::Mark(m) => {
                                    trill = m.name == "trill-mark";
                                    turn = m.name == "turn";
                                    ornament = matches!(
                                        m.name,
                                        "trill-mark" | "inverted-mordent" | "mordent"
                                    )
                                    .then_some(m.name);
                                    if ORNAMENTS.contains(&m.name) && m.kind.is_none() {
                                        arts.push(m.name.to_owned());
                                        if let Some(s) = side_of(m.placement) {
                                            given.sides.push((m.name.to_owned(), s));
                                        }
                                    } else if m.name == "other-ornament" {
                                        self.gap(pi, bi, LOOSE_SYMBOL);
                                    } else {
                                        self.gap(pi, bi, ORNAMENT_NAME);
                                    }
                                }
                                Ornament::AccidentalMark(xml::AccidentalMark {
                                    placement,
                                    value,
                                    ..
                                }) => {
                                    // a trill's or a mordent's, once, drawn on its own side
                                    if let Some(o) = ornament.take() {
                                        let side = crate::tables::ornament_accidental_side(o);
                                        if placement.is_none_or(|p| p == side)
                                            && crate::tables::ORNAMENT_ACCIDENTALS.contains(value)
                                            && arts.last().is_some_and(|a| a == o)
                                        {
                                            arts.push(crate::tables::ornament_accidental(o, value));
                                            if let Some(s) = side_of(*placement) {
                                                given.sides.push((arts[arts.len() - 1].clone(), s));
                                            }
                                            continue;
                                        }
                                    }
                                    trill = false;
                                    if !turn {
                                        self.gap(pi, bi, ORNAMENT_ACCIDENTAL);
                                        continue;
                                    }
                                    let place = placement.unwrap_or("above");
                                    let mark = format!("accidental-mark:{place}:{value}");
                                    if !arts.contains(&mark) {
                                        arts.push(mark);
                                    }
                                }
                            }
                        }
                    }
                    Notation::Technical(ts) => {
                        for tc in ts {
                            self.technical(pi, bi, &mut ev, &mut arts, &mut given, tc);
                        }
                    }
                    Notation::Dynamics(_) => self.gap(pi, bi, "dynamic on a note"),
                    Notation::Fermata { kind, shape } => {
                        let kind = kind.unwrap_or("upright");
                        if !matches!(shape.as_str(), "" | "normal" | "angled" | "square") {
                            self.gap(pi, bi, FERMATA_SHAPE);
                        }
                        if kind == "upright" && shape.is_empty() {
                            arts.push("fermata".into());
                        } else {
                            arts.push(format!("fermata:{kind}:{shape}"));
                        }
                    }
                    Notation::Arpeggiate { direction, .. } => {
                        if direction.is_some() {
                            self.gap(pi, bi, ARPEGGIO_ARROW);
                        }
                        arts.push("arpeggiate".into());
                    }
                    Notation::NonArpeggiate { kind, .. } => nonarp = Some(kind),
                    Notation::AccidentalMark(_) => self.gap(pi, bi, "accidental mark over a note"),
                    // (a SMuFL glyph by its name alone, on the note: `-sym:NAME`)
                    Notation::OtherNotation {
                        kind: "single",
                        number: None | Some(1),
                        smufl: Some(g),
                        text,
                    } if text.is_empty() && glyph(g) => arts.push(format!("symbol:{g}")),
                    Notation::OtherNotation { .. } => self.gap(pi, bi, LOOSE_SYMBOL),
                }
            }
        }
        if !ev.fingers.is_empty() && pitch.is_none() {
            self.gap(pi, bi, "fingering on a rest");
        }
        ev.articulations = arts;
        // the tuplets it is in: those open, then those it starts
        let alternating = matches!(ev.tremolo, Some((_, "start" | "stop")));
        let tm = n.time_modification.as_ref().map(|t| (t.actual, t.normal));
        if !(grace && tm.is_none() && tuplet_starts.is_empty() && tuplet_stops.is_empty()) {
            let mut ratio = tm.map_or(Q::new(1, 1), |t| Q::new(t.0 as i64, t.1 as i64));
            if alternating {
                ratio = ratio.mul(Q::new(1, 2));
            }
            let mut started: Vec<bool> = vec![false; st.tuplets.len()];
            let mut bad = false;
            let kept = st.tuplets.len();
            for (number, given_ratio) in &tuplet_starts {
                let r = match given_ratio {
                    Some(r) => *r,
                    None => {
                        let open = st
                            .tuplets
                            .iter()
                            .fold(Q::new(1, 1), |a, t| a.mul(Q::new(t.0 as i64, t.1 as i64)));
                        let left = ratio.mul(Q::new(open.d(), open.n()));
                        scale_of(left)
                    }
                };
                let _ = number;
                st.tuplets.push(r);
                started.push(true);
                // (tuplets nested until their ratios multiplied pass 2^20: the product of them
                // overflowed where it was taken. A gap, and the ones the note starts dropped)
                let product = st.tuplets.iter().fold((1u64, 1u64), |(a, n), t| {
                    (a.saturating_mul(t.0 as u64), n.saturating_mul(t.1 as u64))
                });
                if product.0.max(product.1) > NESTED_TUPLETS {
                    st.tuplets.truncate(kept);
                    started.truncate(kept);
                    bad = true;
                    break;
                }
            }
            let mut stopped = vec![false; st.tuplets.len()];
            for number in &tuplet_stops {
                let level = match number {
                    // (a number names the level where the file numbers its tuplets so)
                    Some(k) if (*k as usize) <= st.tuplets.len() && st.tuplets.len() > 1 => {
                        *k as usize
                    }
                    _ => st.tuplets.len(),
                };
                if level == 0 {
                    bad = true;
                    continue;
                }
                stopped[level - 1] = true;
            }
            let open: Vec<(u32, u32, bool, bool)> = st
                .tuplets
                .iter()
                .enumerate()
                .map(|(i, t)| (t.0, t.1, started[i], stopped[i]))
                .collect();
            ev.tuplets = open;
            if ev.tuplets.is_empty() {
                // (a ratio with no bracket: an alternating tremolo's halving is the writer's)
                if let Some((a, nn)) = tm {
                    let (a, nn) = if alternating {
                        let g = crate::gcd(a as i64, 2 * nn as i64).max(1) as u32;
                        (a / g, 2 * nn / g)
                    } else {
                        (a, nn)
                    };
                    if (a, nn) != (1, 1) || grace {
                        ev.tuplets = vec![(a, nn, false, false)];
                    }
                }
            }
            while stopped.last() == Some(&true) {
                stopped.pop();
                st.tuplets.pop();
            }
            if stopped.contains(&true) {
                bad = true;
                // (the stopped ones closed all the same)
                let keep: Vec<Ratio> = st
                    .tuplets
                    .iter()
                    .zip(&stopped)
                    .filter(|x| !*x.1)
                    .map(|x| *x.0)
                    .collect();
                st.tuplets = keep;
            }
            // the writer's ratio and bracket ends must be the file's
            let mut probe = ev.clone();
            probe.tremolo = ev.tremolo;
            let written_tm = time_modification(&probe);
            let file_tm = match tm {
                Some((a, nn)) => format!(
                    "<time-modification><actual-notes>{a}</actual-notes><normal-notes>{nn}</normal-notes></time-modification>"
                ),
                None => String::new(),
            };
            let marks = tuplet_marks(&probe);
            let starts = marks.matches("<tuplet type=\"start\"").count();
            let stops = marks.matches("<tuplet type=\"stop\"").count();
            if starts != tuplet_starts.len() || stops != tuplet_stops.len() || bad {
                self.gap(pi, bi, "tuplet bracket fmn cannot write");
            } else if written_tm != file_tm {
                // (the same ratio, not in lowest terms: as the file writes it)
                let number = |x: &str, tag: &str| -> i64 {
                    x.split(&format!("<{tag}>"))
                        .nth(1)
                        .and_then(|r| r.split('<').next())
                        .and_then(|v| v.parse().ok())
                        .unwrap_or(0)
                };
                let (wa, wn) = (
                    number(&written_tm, "actual-notes"),
                    number(&written_tm, "normal-notes"),
                );
                match tm {
                    Some((a, nn)) if wa * nn as i64 == a as i64 * wn && wa > 0 => {
                        given.time_modification = Some(Some((a, nn)));
                    }
                    // (a bracket over notes of their own length: the file writes no ratio)
                    None if wa == wn && wa > 0 => given.time_modification = Some(None),
                    _ => self.gap(pi, bi, "tuplet ratio fmn cannot write"),
                }
            }
            for (lvl, (bracket, show, hidden)) in shown_tuplets.iter().enumerate() {
                let level =
                    (ev.tuplets.len() - tuplet_starts.len().min(ev.tuplets.len()) + lvl) as u8;
                let number = match *show {
                    _ if *hidden => Some(ShowNumber::None),
                    Some("actual") => Some(ShowNumber::Actual),
                    Some("both") => Some(ShowNumber::Both),
                    Some("none") => Some(ShowNumber::None),
                    _ => None,
                };
                let bracket = if *hidden {
                    Some(false)
                } else {
                    bracket.filter(|b| *b)
                };
                if number.is_some() || bracket.is_some() {
                    given.tuplets.push(TupletShown {
                        level,
                        number,
                        bracket,
                    });
                }
            }
        }
        // what it lasts: its value and tuplets, and a share where the file's duration is
        // another
        if !grace && kind != Kind::BarRest {
            let mut want = written(ev.base, ev.dots);
            for tp in &ev.tuplets {
                want = want.mul(Q::new(tp.1 as i64, tp.0 as i64));
            }
            if alternating {
                want = want.mul(Q::new(1, 2));
            }
            // (a plain rest in a bar of local times: its written value, whatever its duration,
            // `local-time-signatures.md`, "Decided")
            let stretched = matches!(kind, Kind::Rest | Kind::Space) && n.kind.is_some();
            if self.by_values && want != dur && want != Q::ZERO && (pitch.is_some() || stretched) {
                given.duration = Some(dur);
                dur = want;
            }
            if stretched && self.local.get(bi) == Some(&true) && want != Q::ZERO {
                dur = want;
            }
            if want != dur && want != Q::ZERO && Q::ZERO.lt(dur) {
                let s = dur.mul(Q::new(want.d(), want.n()));
                ev.scale = Some(scale_of(s));
            } else if dur == Q::ZERO {
                self.unreadable(pi, bi, "a note of no length");
            }
        }
        ev.dur = dur;
        ev.onset = *t;
        // the words it sings
        let mut file = FileNote {
            accidentals: if pitch.is_some() {
                vec![accidental]
            } else {
                Vec::new()
            },
            beams: n.beams.iter().filter_map(|b| beam_mark(b.value)).collect(),
            syllabic: Vec::new(),
            extends: Vec::new(),
            stem: match n.stem {
                Some("up") => Some(Stem::Up),
                Some("down") => Some(Stem::Down),
                Some("none") => Some(Stem::None),
                Some("double") => Some(Stem::Double),
                _ => None,
            },
        };
        // (a syllable drawn on a grace note before its note, Sibelius's: the note's, given)
        let before = n
            .grace
            .as_ref()
            .is_some_and(|g| g.steal_time_previous.is_none());
        if grace && before && pitch.is_some() && !n.chord {
            for l in &n.lyrics {
                st.grace_lyrics.push((st.graces, l.clone()));
            }
        }
        let on_graces = if !grace && pitch.is_some() && !n.chord {
            std::mem::take(&mut st.grace_lyrics)
        } else {
            Vec::new()
        };
        let lyrics = n
            .lyrics
            .iter()
            .map(|l| (None, l))
            .chain(on_graces.iter().map(|(g, l)| (Some(*g), l)));
        let mut blanks: Vec<(u32, Vec<Blank>)> = Vec::new();
        for (on_grace, l) in lyrics {
            if pitch.is_none() || (grace && !(before && !n.chord)) {
                self.gap(pi, bi, LYRIC_ON_REST);
            }
            if grace {
                // (sung by the note it leads to)
                continue;
            }
            if l.humming || l.laughing {
                self.gap(pi, bi, "lyric humming or laughing");
                continue;
            }
            // (a verse's number as a name, Sibelius's `part1verse2`: the number it ends in, else
            // verse 1; the name written, given)
            let number = l.number.as_deref().unwrap_or("1");
            let verse = match number.parse::<u32>() {
                Ok(v) => Some(v),
                Err(_) => {
                    let digits =
                        number.len() - number.trim_end_matches(|c: char| c.is_ascii_digit()).len();
                    let v = if digits == 0 {
                        Some(1)
                    } else {
                        number[number.len() - digits..].parse::<u32>().ok()
                    };
                    if v.is_some() {
                        given
                            .lyric_numbers
                            .push((v.unwrap_or(1), number.to_owned()));
                    }
                    v
                }
            };
            let Some(verse) = verse.filter(|v| *v >= 1) else {
                self.gap(pi, bi, "lyric of a verse with no number");
                continue;
            };
            let Some(first) = l.syllables.first() else {
                self.gap(pi, bi, "lyric extender with no syllable");
                continue;
            };
            if ev.lyrics.contains_key(&verse) {
                self.gap(pi, bi, "two syllables of one verse on a note");
            }
            if let Some(g) = on_grace {
                given.lyrics_on_grace.push((verse, g));
            }
            if l.print_object == Some(false) {
                given.hidden_lyrics.push(verse);
            }
            file.syllabic.push((verse, first.syllabic));
            // (an empty text after the syllable, of no elision, draws nothing: a given)
            let mut syllables = &l.syllables[..];
            if let [before @ .., last] = syllables {
                if !before.is_empty() && last.text.is_empty() && last.elision.is_none() {
                    given.empty_texts.push(verse);
                    syllables = before;
                }
            }
            file.extends
                .push((verse, l.extend.then(|| l.extend_type.unwrap_or(""))));
            let text: Vec<String> = syllables
                .iter()
                .map(|s| s.text.replace('_', LYRIC_UNDERSCORE))
                .collect();
            // (an apostrophe drawn curly is the text's own character, `s\’io`)
            let text: String = text.join("_");
            // (the spaces after it, which draw nothing: the text's own too, `la\u{A0}`, said
            // once the score is whole, past `texts`, which closes a line break in a text)
            let kept = text.trim_end_matches(|c| Blank::of(c).is_some());
            let text = if kept.len() < text.len() && !kept.trim().is_empty() {
                let b: Vec<Blank> = text[kept.len()..].chars().filter_map(Blank::of).collect();
                blanks.push((verse, b));
                kept.to_owned()
            } else {
                text
            };
            ev.lyrics.insert(
                verse,
                Syllable {
                    text,
                    continues: matches!(first.syllabic, Some("begin" | "middle")),
                    extend: l.extend,
                    lang: first.lang.clone(),
                },
            );
        }
        if !grace && kind != Kind::Space {
            st.value = Some((ev.base, ev.dots));
        }
        if grace && before && !n.chord {
            st.graces = st.graces.saturating_add(1);
        } else if !grace && !n.chord {
            st.graces = 0;
        }
        // what the file draws that the writer draws otherwise
        if let xml::Sounding::Rest {
            display: Some((s, o)),
            ..
        } = &n.sound
        {
            given.rest_at = Some((*s, *o as i8));
        }
        given.slur_continues = continues.clone();
        given.ids = vec![n.id.clone()];
        given.instruments = vec![n.instrument.clone()];
        given.naturals = vec![natural];
        given.cents = vec![cents];
        given.dynamics = n.playback.dynamics.as_ref().and_then(|v| v.parse().ok());
        given.end_dynamics = n
            .playback
            .end_dynamics
            .as_ref()
            .and_then(|v| v.parse().ok());
        let id = self.score.notes.len();
        self.score.notes.push(ev);
        self.ranges.entry(id).or_default().push(range);
        for (p, start, g) in tie_drawn {
            self.tie_drawn.insert((id, p, start), g);
        }
        if given != Given::default() {
            self.score.given.insert(id, given);
        }
        for (verse, b) in blanks {
            self.said.blanks.push((id, verse, b));
        }
        if rest_hidden {
            self.said.rests_hidden.push(id);
        }
        // (a note a slur could go on over: a `continue` of each slur open over it, or none)
        if !grace && matches!(kind, Kind::Pitches(_)) {
            self.voice_notes.push((pi, vtext.clone(), seq));
        }
        for number in continues {
            self.continues.push(Continue {
                part: pi,
                number,
                voice: vtext.clone(),
                when: When {
                    bar: bi,
                    at: *t,
                    seq,
                },
                note: id,
            });
        }
        self.files.insert(id, file);
        if let Some(kind) = nonarp {
            self.nonarps.insert(id, (pi, bi, vec![(0, kind)]));
        }
        for (line, start, number) in lines {
            let given = span_given
                .iter()
                .find(|g| (g.0, g.1, g.2) == (line, start, number))
                .map(|g| g.3);
            self.ends.push(FEnd {
                end: End {
                    line,
                    start,
                    number,
                    anchor: Anchor::Note(id),
                    part: pi,
                    when: When {
                        bar: bi,
                        at: *t,
                        seq,
                    },
                },
                voice: vtext.clone(),
                order: 0,
            });
            if let Some(g) = given {
                // (said once the span is made: kept by the start's place)
                self.span_given.push((seq, start, g));
            }
        }
        heads.push(Head {
            id,
            voice: vtext,
            staff,
            at: *t,
            dur,
            seq,
            ties,
        });
        *last = matches!(kind, Kind::Pitches(_)).then_some(heads.len() - 1);
        if !grace {
            *t = t.add(dur);
        }
    }

    /// A notehead `.fmn` has a name for, and its fill.
    fn head(
        &mut self,
        pi: usize,
        bi: usize,
        h: Option<&xml::Notehead>,
    ) -> (Option<&'static str>, Option<bool>) {
        let Some(h) = h else {
            return (None, None);
        };
        if h.value == "normal" {
            return (None, h.filled);
        }
        match head_of(&h.value) {
            Some(head) => (Some(head), h.filled),
            None => {
                self.gap(pi, bi, HEAD_SHAPE);
                (None, h.filled)
            }
        }
    }

    fn technical(
        &mut self,
        pi: usize,
        bi: usize,
        ev: &mut NoteEv,
        arts: &mut Vec<String>,
        given: &mut Given,
        tc: &Technical,
    ) {
        match tc {
            Technical::Fingering {
                text, placement, ..
            } => match text.trim().parse::<u8>() {
                // (a second on the note: a change of finger, which .fmn does not say)
                Ok(_) if !ev.fingers.is_empty() => self.gap(pi, bi, FINGERS_ON_ONE_NOTE),
                Ok(f) if (1..=5).contains(&f) && text.trim() == text => {
                    ev.fingers.push(f);
                    if let Some(s) = side_of(*placement) {
                        given.sides.push(("fingering".into(), s));
                    }
                }
                _ => self.gap(pi, bi, FINGERING),
            },
            Technical::Mark(m) if TECHNICAL.contains(&m.name) => {
                arts.push(m.name.to_owned());
                if let Some(s) = side_of(m.placement) {
                    given.sides.push((m.name.to_owned(), s));
                }
            }
            Technical::Harmonic {
                kind: Some("natural"),
                pitch: None,
            } => arts.push("harmonic".into()),
            // (an artificial harmonic, `-aharm`: the chord's first note the stopped one; its
            // others say theirs, `chord_technical`, checked in `close_unsaid`)
            Technical::Harmonic {
                kind: Some("artificial"),
                pitch: Some("base-pitch"),
            } => arts.push("harmonic:artificial".into()),
            Technical::String(s) => arts.push(format!("string:{s}")),
            Technical::Fret(f) => arts.push(format!("fret:{f}")),
            _ => self.gap(pi, bi, TECHNICAL_NAME),
        }
    }

    /// A chord's note's own fingering, string or fret.
    fn chord_technical(&mut self, pi: usize, bi: usize, head: EventId, k: usize, tc: &Technical) {
        let ev = &mut self.score.notes[head];
        match tc {
            Technical::Fingering { text, .. } => match text.trim().parse::<u8>() {
                Ok(_) if ev.fingers.len() > k => self.gap(pi, bi, FINGERS_ON_ONE_NOTE),
                Ok(f) if (1..=5).contains(&f) => {
                    while ev.fingers.len() < k {
                        ev.fingers.push(0);
                    }
                    ev.fingers.push(f);
                    if ev.fingers.contains(&0) {
                        self.gap(pi, bi, "fingering on some notes of a chord only");
                    }
                }
                _ => self.gap(pi, bi, FINGERING),
            },
            Technical::String(s) => {
                match ev
                    .articulations
                    .iter_mut()
                    .find(|a| a.starts_with("string:"))
                {
                    Some(a) if *s < 10 => a.push_str(&s.to_string()),
                    _ => self.gap(pi, bi, "string on some notes of a chord only"),
                }
            }
            Technical::Fret(f) => {
                match ev.articulations.iter_mut().find(|a| a.starts_with("fret:")) {
                    Some(a) => {
                        a.push(',');
                        a.push_str(&f.to_string());
                    }
                    None => self.gap(pi, bi, "fret on some notes of a chord only"),
                }
            }
            // (the note touched, then the one sounding, of an artificial harmonic)
            Technical::Harmonic {
                kind: Some("artificial"),
                pitch: Some(p),
            } if ev.articulations.iter().any(|a| a == "harmonic:artificial")
                && [(1, "touching-pitch"), (2, "sounding-pitch")].contains(&(k, *p)) =>
            {
                self.harmonics.push((head, k));
            }
            _ => self.gap(pi, bi, "mark on a chord's other note"),
        }
    }

    /// A `<direction>`: its marks, waiting for their places; a tempo or a jump of the bar's
    /// frame.
    fn direction(
        &mut self,
        pi: usize,
        bi: usize,
        d: &xml::Direction,
        t: Q,
        f: &mut PFrame,
        pend: &mut Vec<Pending>,
    ) {
        let staff = d.staff.unwrap_or(1);
        if staff < 1 || staff > self.score.parts[pi].staves {
            self.gap(pi, bi, "direction on no staff of the part");
        }
        let staff = staff.clamp(1, self.score.parts[pi].staves);
        let sound = d.sound.as_ref();
        if let Some(g) = sound.and_then(|s| s.swing.as_ref()).and_then(swing_given) {
            f.sounds.push((t, g));
        }
        if sound.is_some_and(|s| !s.instrument_changes.is_empty()) {
            self.gap(pi, bi, INSTRUMENT_CHANGE);
        }
        let marks: Vec<&DirMark> = d.types.iter().flatten().collect();
        // a jump
        let jumps = sound.is_some_and(|s| {
            s.segno.is_some()
                || s.coda.is_some()
                || s.tocoda.is_some()
                || s.fine.is_some()
                || s.dalsegno.is_some()
                || s.dacapo.is_some()
        });
        // (a segno or a coda sign with no sound is the sign all the same, words beside it are
        // words: the sound left out is given)
        let is_sign = |m: &DirMark| matches!(m, DirMark::Segno(_) | DirMark::Coda(_));
        let sign_alone = !jumps
            && marks.iter().filter(|m| is_sign(m)).count() == 1
            && marks
                .iter()
                .all(|m| is_sign(m) || matches!(m, DirMark::Words { .. }));
        if jumps || sign_alone {
            // (what else its sound plays, with nothing printed for it: a tempo, a loudness)
            if let Some(v) = sound
                .and_then(|s| s.tempo.as_ref())
                .and_then(|v| v.parse::<f64>().ok())
            {
                f.sounds.push((t, SoundGiven::Tempo(v)));
            }
            if let Some(v) = sound.and_then(|s| s.dynamics.as_ref()) {
                self.loudness_alone(pi, bi, v, t, staff, pend);
            }
            self.jump(pi, bi, d, t, staff, f, pend);
            return;
        }
        let mut given = MarkGiven::default();
        if let Some(o) = d.offset {
            given.offset = Some((self.q(o), d.offset_sound == Some(true)));
        }
        // a tempo: words and a metronome mark, or words the player reads a tempo beside
        let tempo_sound = sound.and_then(|s| s.tempo.as_ref());
        let metronome = marks.iter().any(|m| matches!(m, DirMark::Metronome { .. }));
        if metronome || tempo_sound.is_some() {
            let only_words = marks
                .iter()
                .all(|m| matches!(m, DirMark::Words { .. } | DirMark::Metronome { .. }));
            if only_words && !marks.is_empty() {
                match self.tempo(d) {
                    Ok((tempo, more)) => {
                        // (the frame's tempo, after the marks of the bar's start the file
                        // writes before it; the words after it join it. One the file moves by
                        // an `<offset>` is its voice's mark, keeping it, as in any other part:
                        // the frame's tempo has no place for one)
                        let seq = self.next_seq();
                        let frame = pi == 0 && t == Q::ZERO && staff == 1 && f.tempo.is_none();
                        if frame && given.offset.is_none() {
                            f.tempo = Some(tempo);
                            let before = pend.iter().filter(|p| p.at == t && p.staff == staff);
                            f.tempo_after = before.count().min(u8::MAX as usize) as u8;
                        } else {
                            given.side = side_of(d.placement).filter(|s| *s != Side::Above);
                            // (a numbered mark with no sound: not played, where another part's
                            // mark at its place is; see `unsounded_tempos`)
                            given.tempo_unsounded = tempo_sound.is_none()
                                && tempo.1.is_some_and(|b| b.shown && !b.mark.unplayed);
                            pend.push(Pending {
                                said: MarkSaid::default(),
                                kind: DirKind::Tempo(tempo.0, tempo.1),
                                given,
                                line: None,
                                at: t,
                                staff,
                                seq,
                            });
                        }
                        // (the texts after the first: words beside it, in its direction)
                        for text in more {
                            let seq = self.next_seq();
                            pend.push(Pending {
                                said: MarkSaid::default(),
                                kind: DirKind::Words {
                                    text,
                                    above: d.placement == Some("above"),
                                    dashes: false,
                                },
                                given: MarkGiven {
                                    joined: true,
                                    ..MarkGiven::default()
                                },
                                line: None,
                                at: t,
                                staff,
                                seq,
                            });
                        }
                    }
                    Err(what) => self.gap(pi, bi, what),
                }
                return;
            }
            if metronome {
                self.gap(pi, bi, "metronome mark with other marks");
                return;
            }
            if let Some(v) = tempo_sound.and_then(|v| v.parse::<f64>().ok()) {
                f.sounds.push((t, SoundGiven::Tempo(v)));
            }
        }
        let sound_dynamics = sound.and_then(|s| s.dynamics.as_ref());
        let mut out: Vec<(DirKind, Option<LineMark>)> = Vec::new();
        // (the dynamics written as words though they have an element: by their place in `out`)
        let mut as_words: Vec<usize> = Vec::new();
        // (words written as `<other-direction>`, and whether not printed: by their place)
        let mut others: Vec<(usize, bool)> = Vec::new();
        // (a line of dashes from no words, and one drawn as a bracket: by their place)
        let mut unworded: Vec<usize> = Vec::new();
        let mut brackets: Vec<(usize, BracketDrawn)> = Vec::new();
        let types: Vec<&Vec<DirMark>> = d.types.iter().collect();
        let mut ti = 0;
        while ti < types.len() {
            let ty = types[ti];
            for (mi, m) in ty.iter().enumerate() {
                match m {
                    DirMark::Dynamics(ds) => {
                        for x in ds {
                            match x {
                                xml::Dynamic::Mark(m) => {
                                    out.push((DirKind::Dynamic((*m).into()), None))
                                }
                                // (words as a dynamic: `più f`, `dolce`; a line break or a
                                // quote in them closes the measure with the texts)
                                xml::Dynamic::Other(s) if !DYNAMICS.contains(&s.as_str()) => {
                                    out.push((DirKind::Dynamic(s.clone()), None))
                                }
                                // (one with an element of its own: that dynamic, drawn as words)
                                xml::Dynamic::Other(s) => {
                                    as_words.push(out.len());
                                    out.push((DirKind::Dynamic(s.clone()), None))
                                }
                            }
                        }
                    }
                    DirMark::Wedge {
                        kind,
                        number,
                        niente,
                        line_type,
                    } => {
                        let k: &'static str = match *kind {
                            "crescendo" => "crescendo",
                            "diminuendo" => "diminuendo",
                            "stop" => "stop",
                            _ => {
                                self.gap(pi, bi, "hairpin's continue");
                                continue;
                            }
                        };
                        if line_type.is_some_and(|l| l != "solid") {
                            self.gap(pi, bi, "dashed or dotted hairpin");
                        }
                        if *niente == Some(true) {
                            given.niente = true;
                        }
                        out.push((
                            DirKind::Wedge(k, 1),
                            Some((Line::Hairpin, k != "stop", number.unwrap_or(1))),
                        ));
                    }
                    DirMark::Words { text, .. } => {
                        // words a line of dashes (or a bracket) runs on from
                        let dashes = mi + 1 == ty.len()
                            && types.get(ti + 1).is_some_and(|n| {
                                matches!(
                                    n.as_slice(),
                                    [DirMark::Dashes { kind: "start", .. }]
                                        | [DirMark::Bracket { kind: "start", .. }]
                                )
                            });
                        let mut line = None;
                        if dashes {
                            match types[ti + 1].as_slice() {
                                [DirMark::Dashes { number, .. }] => {
                                    line = Some((Line::Dashes, true, number.unwrap_or(1)));
                                }
                                [DirMark::Bracket {
                                    number,
                                    line_end,
                                    line_type,
                                    ..
                                }] => {
                                    line = Some((Line::Dashes, true, number.unwrap_or(1)));
                                    brackets.push((
                                        out.len(),
                                        BracketDrawn {
                                            line_end: *line_end,
                                            line_type: *line_type,
                                        },
                                    ));
                                }
                                _ => {}
                            }
                        }
                        out.push((
                            DirKind::Words {
                                text: text.clone(),
                                above: d.placement == Some("above"),
                                dashes,
                            },
                            line,
                        ));
                        if dashes {
                            ti += 1;
                        }
                    }
                    DirMark::Dashes { kind, number } => match *kind {
                        "stop" => out.push((
                            DirKind::DashesStop,
                            Some((Line::Dashes, false, number.unwrap_or(1))),
                        )),
                        // (from no words: its words empty, and not written)
                        "start" => {
                            unworded.push(out.len());
                            out.push((
                                DirKind::Words {
                                    text: String::new(),
                                    above: d.placement == Some("above"),
                                    dashes: true,
                                },
                                Some((Line::Dashes, true, number.unwrap_or(1))),
                            ));
                        }
                        _ => self.gap(pi, bi, "line of dashes' continue"),
                    },
                    // a bracket (a text line): a line of dashes drawn so
                    DirMark::Bracket {
                        kind,
                        number,
                        line_end,
                        line_type,
                    } => {
                        let drawn = BracketDrawn {
                            line_end: *line_end,
                            line_type: *line_type,
                        };
                        match *kind {
                            "stop" if line_type.is_none() => {
                                brackets.push((out.len(), drawn));
                                out.push((
                                    DirKind::DashesStop,
                                    Some((Line::Dashes, false, number.unwrap_or(1))),
                                ));
                            }
                            "start" => {
                                unworded.push(out.len());
                                brackets.push((out.len(), drawn));
                                out.push((
                                    DirKind::Words {
                                        text: String::new(),
                                        above: d.placement == Some("above"),
                                        dashes: true,
                                    },
                                    Some((Line::Dashes, true, number.unwrap_or(1))),
                                ));
                            }
                            _ => self.gap(pi, bi, BRACKET_LINE),
                        }
                    }
                    DirMark::OctaveShift { kind, size, number } => {
                        let size = match size.unwrap_or(8) {
                            8 => 1,
                            15 => 2,
                            _ => {
                                self.gap(pi, bi, "ottava of another size (22ma)");
                                continue;
                            }
                        };
                        let o = match *kind {
                            "down" => size,
                            "up" => -size,
                            "stop" => 0,
                            _ => {
                                self.gap(pi, bi, "ottava line's continue");
                                continue;
                            }
                        };
                        self.ottava = true;
                        out.push((
                            DirKind::Octave(o),
                            Some((Line::Ottava, o != 0, number.unwrap_or(1))),
                        ));
                    }
                    DirMark::Pedal {
                        kind, line, sign, ..
                    } => {
                        let k: &'static str = match *kind {
                            "start" => "start",
                            "stop" => "stop",
                            "change" => "change",
                            "discontinue" => "discontinue",
                            "resume" => "resume",
                            _ => {
                                self.gap(pi, bi, "pedal mark fmn cannot write");
                                continue;
                            }
                        };
                        if *line == Some(true) || sign.is_some() {
                            given.pedal = Some(PedalDrawn {
                                line: *line == Some(true),
                                sign: *sign,
                            });
                        }
                        out.push((DirKind::Pedal(k), None));
                    }
                    DirMark::Metronome { .. } => {}
                    DirMark::Rehearsal(r) => out.push((DirKind::Rehearsal(r.clone()), None)),
                    DirMark::Segno(_) | DirMark::Coda(_) => {
                        self.gap(pi, bi, "segno or coda sign with no jump")
                    }
                    // (a SMuFL glyph by its name alone: `\sym:NAME`)
                    DirMark::OtherDirection {
                        text,
                        smufl: Some(g),
                        print_object: None | Some(true),
                    } if text.is_empty() && glyph(g) => {
                        out.push((DirKind::Symbol(g.clone()), None))
                    }
                    // (words of its own kind, printed or not: words, drawn so as given)
                    DirMark::OtherDirection {
                        text,
                        smufl: None,
                        print_object,
                    } if !text.trim().is_empty() => {
                        others.push((out.len(), *print_object == Some(false)));
                        out.push((
                            DirKind::Words {
                                text: text.clone(),
                                above: d.placement == Some("above"),
                                dashes: false,
                            },
                            None,
                        ))
                    }
                    DirMark::OtherDirection { .. } | DirMark::Symbol(_) => {
                        self.gap(pi, bi, LOOSE_SYMBOL)
                    }
                    DirMark::StringMute(_) => {
                        self.gap(pi, bi, "string mute (con sord., senza sord.)")
                    }
                }
            }
            ti += 1;
        }
        // (the direction's loudness: on the first of its dynamics that has a loudness of its
        // own, which it is compared with, else on its first; with none, played alone)
        let named = |k: &DirKind| match k {
            DirKind::Dynamic(n) => Some(n.clone()),
            _ => None,
        };
        let loud_on = out
            .iter()
            .position(|o| named(&o.0).is_some_and(|n| Loudness::of_dynamic(&n).is_some()))
            .or_else(|| out.iter().position(|o| named(&o.0).is_some()));
        let mut loud: Option<(usize, Loudness)> = None;
        if let Some(v) = sound_dynamics {
            match (loud_on, Loudness::parse(v)) {
                (None, _) => self.loudness_alone(pi, bi, v, t, staff, pend),
                (Some(_), None) => self.gap(pi, bi, LOUDNESS_UNSAID),
                (Some(i), Some(l)) => {
                    let own = named(&out[i].0).and_then(|n| Loudness::of_dynamic(&n));
                    if own != Some(l) {
                        loud = Some((i, l));
                    }
                }
            }
        }
        if out.is_empty() {
            return;
        }
        for (i, (kind, line)) in out.into_iter().enumerate() {
            let mut g = given.clone();
            // (the marks after the first: in its direction)
            g.joined = i > 0;
            // the writer's side for each mark
            let writer = match &kind {
                DirKind::Words { above, .. } => {
                    if *above {
                        Some(Side::Above)
                    } else {
                        Some(Side::Below)
                    }
                }
                DirKind::Rehearsal(_) | DirKind::Tempo(..) => Some(Side::Above),
                DirKind::Octave(o) if *o > 0 => Some(Side::Above),
                DirKind::Octave(o) if *o < 0 => Some(Side::Below),
                DirKind::Octave(_) | DirKind::DashesStop => None,
                _ => Some(Side::Below),
            };
            g.side = side_of(d.placement).filter(|s| writer.is_some_and(|w| w != *s));
            if !matches!(kind, DirKind::Wedge(..)) {
                g.niente = false;
            }
            if !matches!(kind, DirKind::Pedal(_)) {
                g.pedal = None;
            }
            g.dynamic_as_words = as_words.contains(&i);
            if let Some((_, hidden)) = others.iter().find(|o| o.0 == i) {
                g.other_direction = Some(*hidden);
            }
            g.words_unwritten = unworded.contains(&i);
            let bracket = brackets.iter().find(|b| b.0 == i).map(|b| b.1);
            let seq = self.next_seq();
            pend.push(Pending {
                said: MarkSaid {
                    bracket,
                    loud: loud.filter(|l| l.0 == i).map(|l| l.1),
                    ..MarkSaid::default()
                },
                kind,
                given: g,
                line,
                at: t,
                staff,
                seq,
            });
        }
    }

    /// A loudness played with nothing printed (`<sound dynamics>` alone, or beside a jump or
    /// words): a mark of its own, `\loud:72`, at its time on its staff; one `.fmn` cannot say
    /// closes the measure.
    fn loudness_alone(
        &mut self,
        pi: usize,
        bi: usize,
        v: &str,
        t: Q,
        staff: u8,
        pend: &mut Vec<Pending>,
    ) {
        let Some(l) = Loudness::parse(v) else {
            self.gap(pi, bi, LOUDNESS_UNSAID);
            return;
        };
        let seq = self.next_seq();
        pend.push(Pending {
            said: MarkSaid::default(),
            kind: DirKind::Loudness(l),
            given: MarkGiven::default(),
            line: None,
            at: t,
            staff,
            seq,
        });
    }

    /// A tempo mark's words and number, and the texts after its first, or the gap it is.
    fn tempo(&self, d: &xml::Direction) -> Result<(Tempo, Vec<String>), &'static str> {
        let mut words: Option<String> = None;
        let mut more: Vec<String> = Vec::new();
        let mut shown: Option<(u32, u32, f64, MetronomeMark)> = None;
        for m in d.types.iter().flatten() {
            match m {
                DirMark::Words { text, .. } => {
                    if words.is_some() {
                        more.push(text.clone());
                    } else {
                        words = Some(text.clone());
                    }
                }
                DirMark::Metronome {
                    beat_unit,
                    dots,
                    per_minute,
                    second,
                    parentheses,
                    print_object,
                } => {
                    if shown.is_some() {
                        return Err(METRONOME_WORDS);
                    }
                    if *print_object == Some(false) {
                        return Err("metronome mark not printed");
                    }
                    let note = |unit: &str, dots: u32| {
                        let base = base_of(unit);
                        (base != 0 && base <= 64 && dots <= 2).then_some(base)
                    };
                    let base = note(beat_unit, *dots).ok_or(METRONOME_WORDS)?;
                    let per_minute = per_minute.trim();
                    let (equals, per) = match second {
                        Some((u, d)) => (
                            BeatEquals::Note(note(u, *d).ok_or(METRONOME_WORDS)?, *d as u8),
                            0.0,
                        ),
                        None if per_minute.is_empty() => (BeatEquals::Nothing, 0.0),
                        None => (
                            BeatEquals::Number,
                            per_minute
                                .parse::<f64>()
                                .ok()
                                .filter(|p| *p > 0.0 && trim_float(*p) == per_minute)
                                .ok_or(METRONOME_WORDS)?,
                        ),
                    };
                    let mark = MetronomeMark {
                        double_dot: *dots == 2,
                        equals,
                        parentheses: *parentheses == Some(true),
                        unplayed: false,
                    };
                    shown = Some((base, *dots, per, mark));
                }
                _ => return Err("tempo mark with other marks"),
            }
        }
        let quarters = d
            .sound
            .as_ref()
            .and_then(|s| s.tempo.as_ref())
            .and_then(|t| t.parse::<f64>().ok());
        let bpm = match (shown, quarters) {
            (Some((base, dots, per, mut mark)), q) => Some(Bpm {
                base,
                dotted: dots == 1,
                per,
                quarters: match (q, mark.equals) {
                    (Some(q), _) => q,
                    (None, BeatEquals::Number) => {
                        let beat = written(base, dots);
                        per * beat.n() as f64 / beat.d() as f64
                    }
                    (None, _) => {
                        mark.unplayed = true;
                        0.0
                    }
                },
                shown: true,
                mark,
            }),
            (None, Some(q)) => Some(Bpm {
                base: 4,
                dotted: false,
                per: q,
                quarters: q,
                shown: false,
                mark: MetronomeMark::default(),
            }),
            (None, None) => None,
        };
        // (the writer prints no words where a number is printed with none)
        if words.as_deref() == Some("") && shown.is_some() {
            return Err("tempo mark of empty words");
        }
        Ok(((words.unwrap_or_default(), bpm), more))
    }

    /// A jump: the bar's frame's. What is played is its `<sound>`'s (a D.S. or D.C. al Coda or
    /// al Fine by its words' meaning); words the writer does not draw for it are given.
    #[allow(clippy::too_many_arguments)]
    fn jump(
        &mut self,
        pi: usize,
        bi: usize,
        d: &xml::Direction,
        t: Q,
        staff: u8,
        f: &mut PFrame,
        pend: &mut Vec<Pending>,
    ) {
        let mut marks: Vec<&DirMark> = d.types.iter().flatten().collect();
        // (a sign beside words: the sign is the jump's, the words are words of their own)
        let is_sign = |m: &DirMark| matches!(m, DirMark::Segno(_) | DirMark::Coda(_));
        let mut beside: Vec<String> = Vec::new();
        if marks.len() > 1
            && marks.iter().filter(|m| is_sign(m)).count() == 1
            && marks
                .iter()
                .all(|m| is_sign(m) || matches!(m, DirMark::Words { .. }))
        {
            for m in &marks {
                if let DirMark::Words { text, .. } = m {
                    beside.push(text.clone());
                }
            }
            marks.retain(|m| is_sign(m));
        }
        let words = match marks.as_slice() {
            [DirMark::Words { text, .. }] => Some(text.as_str()),
            _ => None,
        };
        let sounded = d.sound.as_ref().is_some_and(|s| {
            s.segno.is_some()
                || s.coda.is_some()
                || s.tocoda.is_some()
                || s.fine.is_some()
                || s.dalsegno.is_some()
                || s.dacapo.is_some()
        });
        let meant = match (sounded, marks.as_slice()) {
            (true, _) => d.sound.as_ref().and_then(|s| jump_meant(s, words)),
            (false, [DirMark::Segno(_)]) => Some(Jump::Segno),
            (false, [DirMark::Coda(_)]) => Some(Jump::Coda),
            _ => None,
        };
        let Some(j) = meant else {
            self.gap(pi, bi, "jump mark fmn cannot write");
            return;
        };
        let sign = |m: &DirMark| match (j, m) {
            (Jump::Segno, DirMark::Segno(s)) => {
                Some(s.smufl.as_deref().is_some_and(|g| g != "segno"))
            }
            (Jump::Coda, DirMark::Coda(s)) => Some(s.smufl.as_deref().is_some_and(|g| g != "coda")),
            _ => None,
        };
        let drawn = match (marks.as_slice(), words) {
            ([m], None) => match sign(m) {
                Some(variant) => {
                    if variant {
                        self.gap(pi, bi, VARIANT_SIGN);
                    }
                    Some(None)
                }
                None => None,
            },
            (_, Some(w)) => {
                let x = jump_xml(j);
                let want = x
                    .split("<words>")
                    .nth(1)
                    .and_then(|w| w.split("</words>").next());
                Some(Some(w.to_owned()).filter(|w| Some(w.trim()) != want))
            }
            _ => None,
        };
        let Some(words) = drawn else {
            self.gap(pi, bi, "jump mark fmn cannot write");
            return;
        };
        if pi != 0 {
            self.gap(pi, bi, "jump mark on a part but the first");
            return;
        }
        f.jumps.push((j, t, staff, words, !sounded, false));
        for text in beside {
            let seq = self.next_seq();
            pend.push(Pending {
                said: MarkSaid::default(),
                kind: DirKind::Words {
                    text,
                    above: d.placement == Some("above"),
                    dashes: false,
                },
                given: MarkGiven {
                    offset: d.offset.map(|o| (self.q(o), d.offset_sound == Some(true))),
                    ..MarkGiven::default()
                },
                line: None,
                at: t,
                staff,
                seq,
            });
        }
    }

    /// A chord symbol, where the writer writes its root and kind as the file has them: a kind
    /// with no text of its own as its plainest (`<kind>minor</kind>`, `m`), and text alone
    /// (MuseScore's kind `none` on a root not printed) as text.
    fn harmony(&mut self, pi: usize, bi: usize, h: &xml::Harmony, t: Q, pend: &mut Vec<Pending>) {
        let mut sym = harmony_text(h);
        if h.kind.text.is_none() && h.kind.value != "none" {
            if let Some((suffix, _)) = crate::musicxml::HARMONY_KINDS
                .iter()
                .find(|k| k.1 == h.kind.value)
            {
                let mut k = h.kind.clone();
                k.text = Some((*suffix).to_owned());
                sym = harmony_text(&xml::Harmony {
                    kind: k,
                    ..h.clone()
                });
            }
        }
        let text_alone = h.kind.value == "none"
            && h.root.step == 'C'
            && !crate::musicxml::is_chord_symbol(&sym)
            && h.root.alter.unwrap_or(0) == 0
            && h.bass.is_none();
        let ok = text_alone
            || match harmony_xml(&sym, None) {
                Ok(x) => {
                    let inner = |open: &str, close: &str| -> String {
                        x.split(open)
                            .nth(1)
                            .and_then(|r| r.split_once('>').map(|(_, r)| r))
                            .and_then(|r| r.split(close).next())
                            .unwrap_or("")
                            .to_owned()
                    };
                    let root = inner("<root-step", "</root-step>");
                    let kind = inner("<kind", "</kind>");
                    root == h.root.step.to_string() && kind == h.kind.value
                }
                Err(_) => false,
            };
        if !ok {
            self.gap(pi, bi, HARMONY_KIND);
            return;
        }
        if h.print_object == Some(false) {
            self.gap(pi, bi, "chord symbol not printed");
        }
        // (its offset from where it stands, and its fretboard diagram: as drawn)
        let given = MarkGiven {
            offset: h.offset.map(|o| (self.q(o), h.offset_sound == Some(true))),
            ..MarkGiven::default()
        };
        let seq = self.next_seq();
        pend.push(Pending {
            said: MarkSaid {
                frame: h.frame.clone(),
                ..MarkSaid::default()
            },
            kind: DirKind::Harmony(sym),
            given,
            line: None,
            at: t,
            staff: h.staff.unwrap_or(1).clamp(1, self.score.parts[pi].staves),
            seq,
        });
    }

    /// The bars' frames and the score's header from what each part's measures stated.
    fn frames(&mut self) {
        let parts = self.score.parts.len();
        let bars = self.frames[0].len();
        let ids: Vec<String> = self.score.parts.iter().map(|p| p.id.clone()).collect();
        let mut ending: Option<String> = None;
        let mut number = 0i64;
        for bi in 0..bars {
            let f0 = self.frames[0][bi].clone();
            number = if bi == 0 {
                i64::from(!f0.implicit)
            } else {
                number + 1
            };
            let mut frame = BarFrame {
                number,
                // (a measure the file numbers as no bar later on is a short bar, its number
                // the file's: .fmn's only pickup is the first bar)
                pickup: f0.implicit && bi == 0,
                new_system: f0.new_system && !f0.new_page,
                new_page: f0.new_page,
                left: f0.left,
                right: f0.right,
                ..BarFrame::default()
            };
            // a fermata over the barline, every part's; one some parts draw is the bar's, the
            // others' barlines given as drawn with none (two kinds of it are a gap)
            let fermatas: Vec<Option<&'static str>> =
                (0..parts).map(|pi| self.frames[pi][bi].fermata).collect();
            let drawn: Vec<&'static str> = fermatas.iter().flatten().copied().collect();
            if fermatas.iter().all(|f| *f == fermatas[0]) {
                frame.fermata = fermatas[0];
            } else if drawn.iter().all(|k| *k == drawn[0]) {
                frame.fermata = Some(drawn[0]);
                for (pi, f) in fermatas.iter().enumerate() {
                    self.frames[pi][bi].fermata_unwritten = f.is_none();
                }
            } else {
                // (of two kinds: the first part's drawing it the bar's, each other kind as
                // the part draws it, a given)
                frame.fermata = Some(drawn[0]);
                for (pi, f) in fermatas.iter().enumerate() {
                    let pf = &mut self.frames[pi][bi];
                    pf.fermata_unwritten = f.is_none();
                    if f.is_some_and(|k| k != drawn[0]) && pf.fermatas_drawn.is_none() {
                        pf.fermatas_drawn = Some(std::mem::take(&mut pf.fermata_kinds));
                    }
                }
            }
            if let Some((n, _, _)) = &f0.ending_start {
                ending = Some(n.clone());
            }
            frame.ending = ending.clone();
            if f0.ending_stop.is_some() {
                ending = None;
            }
            // the jumps, on the first staff at the bar's start or its end: the writer draws a
            // sign at the start and words at the end, and where the file drew one at the
            // other, or with words of its own, that is given
            let mut jumps_drawn: Vec<JumpDrawn> = Vec::new();
            for (j, at, staff, words, unsounded, undrawn) in &f0.jumps {
                let end = f0.end.unwrap_or(Q::ZERO);
                let at_start = if *at == Q::ZERO && *at == end {
                    None
                } else if *at == Q::ZERO {
                    (!j.at_start()).then_some(true)
                } else if *at == end {
                    j.at_start().then_some(false)
                } else {
                    self.gap(0, bi, "jump mark away from the bar's start or end");
                    continue;
                };
                if *staff != 1 {
                    self.gap(0, bi, "jump mark away from the bar's start or end");
                    continue;
                }
                frame.jumps.push(*j);
                if words.is_some() || at_start.is_some() || *unsounded || *undrawn {
                    jumps_drawn.push(JumpDrawn {
                        jump: *j,
                        words: words.clone(),
                        at_start,
                        unsounded: *unsounded,
                        undrawn: *undrawn,
                    });
                }
            }
            frame.jumps.sort_by_key(|j| !j.at_start());
            let keys: Stated<(i8, String)> = (0..parts)
                .map(|pi| (ids[pi].clone(), self.frames[pi][bi].keys.clone()))
                .collect();
            let times: Stated<Time> = (0..parts)
                .map(|pi| (ids[pi].clone(), self.frames[pi][bi].times.clone()))
                .collect();
            let (key, own_keys) = scoped(&keys);
            let (time, own_times) = scoped_time(&times, &self.said_lengths[bi]);
            if bi == 0 {
                let all_keys: Vec<&(i8, String)> =
                    keys.iter().flat_map(|x| x.1.iter()).flatten().collect();
                let all_times: Vec<&Time> =
                    times.iter().flat_map(|x| x.1.iter()).flatten().collect();
                self.score.key_unstated = key.is_none() && all_keys.is_empty();
                self.score.key = key
                    .or_else(|| commonest(&all_keys))
                    .unwrap_or((0, String::new()));
                self.score.own_keys = own_keys;
                self.score.time = Some(
                    time.or_else(|| commonest(&all_times))
                        .unwrap_or(Time::plain(0, 0, Some("none"))),
                );
                self.score.own_times = own_times;
                self.score.tempo = f0.tempo.clone();
                for (pi, id) in ids.iter().enumerate() {
                    let staves = self.score.parts[pi].staves;
                    let first = self.frames[pi][0].clefs.first().copied().flatten();
                    let clef_drums = first.is_some_and(|c| c.sign == "percussion");
                    // (played as drums by its instruments, under another clef: the clefs the
                    // file implies are said, not the percussion clef `drums` implies)
                    let drums = clef_drums || self.percussion[pi];
                    self.score.parts[pi].drums = drums;
                    if drums && !clef_drums {
                        for st in 1..=staves {
                            if self.frames[pi][0].clefs[st as usize - 1].is_none() {
                                let implied = if staves > 1 && st == 2 {
                                    "bass"
                                } else {
                                    "treble"
                                };
                                if let Ok(c) = crate::tables::clef_named(implied) {
                                    self.score.clefs.push((id.clone(), st, c));
                                }
                            }
                        }
                    }
                    for st in 1..=staves {
                        let default = if drums {
                            "percussion"
                        } else if staves > 1 && st == 2 {
                            "bass"
                        } else {
                            "treble"
                        };
                        let default = crate::tables::clef_named(default).ok();
                        let Some(c) = self.frames[pi][0].clefs[st as usize - 1] else {
                            continue;
                        };
                        let carried = drums && st == 1;
                        if Some(c) != default || (c.sign == "percussion") != carried {
                            self.score.clefs.push((id.clone(), st, c));
                        }
                    }
                }
            } else {
                frame.key = key;
                frame.own_keys = own_keys;
                frame.time = time;
                frame.own_times = own_times;
                frame.tempo = f0.tempo.clone();
                for (pi, id) in ids.iter().enumerate() {
                    for (s, c) in self.frames[pi][bi].clefs.iter().enumerate() {
                        if let Some(c) = c {
                            frame.clefs.push((id.clone(), s as u8 + 1, *c));
                        }
                    }
                }
            }
            // each part's measure: what it draws otherwise than the bar
            for pi in 0..parts {
                let f = self.frames[pi][bi].clone();
                let lines = (&f.left, &f.right, &f.ending_start, &f.ending_stop);
                let lines = (
                    lines.0,
                    lines.1,
                    lines.2.as_ref().map(|e| &e.0),
                    lines.3.as_ref().map(|e| &e.0),
                );
                let first = (
                    &f0.left,
                    &f0.right,
                    f0.ending_start.as_ref().map(|e| &e.0),
                    f0.ending_stop.as_ref().map(|e| &e.0),
                );
                let mut g = MeasureGiven::default();
                let mut e = EndingDrawn::default();
                if lines != first {
                    // (an ending drawn over the first part alone)
                    let none = f.ending_start.is_none() && f.ending_stop.is_none();
                    if (lines.0, lines.1) == (first.0, first.1) && none {
                        e.none = true;
                    } else {
                        self.gap(pi, bi, "barline of a part other than the first part's");
                    }
                }
                if f.number != frame.number.to_string() {
                    g.number = Some(f.number.clone());
                }
                if f.implicit != frame.pickup {
                    g.implicit = Some(f.implicit);
                }
                g.hidden = f.hidden.clone();
                if let Some((n, text, hidden)) = &f.ending_start {
                    if *text != format!("{n}.") {
                        e.text = Some(text.clone());
                    }
                    e.hidden |= *hidden;
                }
                if let Some((_, hook, hidden)) = &f.ending_stop {
                    if *hook != (frame.right == Some("repeat-end")) {
                        e.hook = Some(*hook);
                    }
                    e.hidden |= *hidden;
                }
                if e != EndingDrawn::default() {
                    self.said.endings.insert((pi, bi), e);
                }
                if f.right == Some("repeat-end") {
                    let default = frame
                        .ending
                        .as_deref()
                        .and_then(|n| n.split(", ").filter_map(|n| n.parse::<u32>().ok()).max())
                        .filter(|&l| l >= 2)
                        .map(|l| l + 1);
                    if f.repeat_times.is_some() && f.repeat_times != default {
                        g.repeat_times = f.repeat_times;
                    }
                    // (none written where the writer writes one)
                    g.repeat_times_unsaid = f.repeat_times.is_none() && default.is_some();
                }
                g.fermata_once = f.fermata_once && frame.fermata.is_some();
                g.fermata_unwritten = f.fermata_unwritten;
                g.fermatas_drawn = f.fermatas_drawn.clone().filter(|_| frame.fermata.is_some());
                if !f.middle.is_empty() {
                    self.said.middle.push((pi, bi, f.middle.clone()));
                }
                g.decimal_lengths = f.decimals;
                g.divisions_after = f.leave;
                g.repeat_start_style = f.left_style;
                g.repeat_end_style = f.right_style;
                g.sounds = f.sounds.clone();
                g.staves = f.staves.clone();
                if pi == 0 {
                    g.tempo_after_marks = f.tempo_after;
                }
                if pi == 0 {
                    g.jumps = jumps_drawn.clone();
                }
                if g != MeasureGiven::default() {
                    self.score.parts[pi].measures[bi].given = Some(Box::new(g));
                }
            }
            self.score.bars.push(frame);
        }
        // an ending the file leaves open (no stop where the next bar is in no ending or
        // another, or at the score's end): its end not drawn, on every part
        for bi in 0..bars {
            // (an ending that starts again, of the same number, in the bar after its bracket
            // ends: one ending, drawn a bracket a bar, given; where the bracket before is
            // left open, .fmn reads the two as one)
            let again = bi > 0
                && self.frames[0][bi].ending_start.is_some()
                && self.score.bars[bi].ending == self.score.bars[bi - 1].ending;
            if again {
                for pi in 0..parts {
                    let f = &self.frames[pi];
                    match (&f[bi - 1].ending_stop, &f[bi].ending_start) {
                        (Some(_), Some(_)) => {
                            let m = &mut self.score.parts[pi].measures[bi];
                            m.given.get_or_insert_with(Default::default).ending_again = true;
                            // (said on the bar where the first part draws it anew; the hint
                            // stays, which `sound` reads)
                            if pi == 0 && self.score.bars[bi].ending.is_some() {
                                self.score.bars[bi].ending_again = true;
                            }
                        }
                        // (a part that draws no ending here)
                        (None, None) if pi > 0 => {}
                        _ => {
                            self.gap(pi, bi - 1, ENDING_AGAIN);
                            self.gap(pi, bi, ENDING_AGAIN);
                        }
                    }
                }
            }
            let here = &self.score.bars[bi].ending;
            let ends = here.is_some()
                && self
                    .score
                    .bars
                    .get(bi + 1)
                    .is_none_or(|n| n.ending != *here);
            if !ends || self.frames[0][bi].ending_stop.is_some() {
                continue;
            }
            let starts = bi == 0 || self.score.bars[bi - 1].ending != *here || again;
            for pi in 0..parts {
                if starts {
                    self.gap(pi, bi, ENDING_OPEN);
                    continue;
                }
                self.said.endings.entry((pi, bi)).or_default().none = true;
            }
        }
        // a bar whose voices do not fill its time, where nothing else says so
        let t = (self.score.time).unwrap_or(Time::plain(0, 0, Some("none")));
        let mut times = Held::new(t, &self.score.own_times);
        for bi in 0..bars {
            let frame = &self.score.bars[bi];
            if bi > 0 {
                times.take(frame.time.as_ref(), &frame.own_times);
            }
            if frame.pickup {
                continue;
            }
            let (mut short, mut long) = (false, false);
            for pi in 0..parts {
                // (a measure closed unreadable says nothing of its bar's length)
                if self
                    .closed
                    .get(&(pi, bi))
                    .is_some_and(|c| c.why == Why::Unreadable)
                {
                    continue;
                }
                // (a whole bar's rest says nothing of its bar's length either: it is the bar,
                // whatever its duration)
                if self.rests_whole(pi, bi) {
                    continue;
                }
                let end = self.frames[pi][bi].end.unwrap_or(Q::ZERO);
                for st in 1..=self.score.parts[pi].staves {
                    let t = times.of(&ids[pi], st);
                    if t.unmeasured() {
                        continue;
                    }
                    short |= end.lt(t.length());
                    long |= t.length().lt(end);
                }
            }
            let frame = &mut self.score.bars[bi];
            frame.free = long;
            frame.short = short && !long;
        }
    }

    /// What each bar's measures say of its length as the file writes it (`said_lengths`), and
    /// which bars are of local times (`local`): read before the measures, which need it.
    fn bar_lengths(&mut self, x: &xml::XScore) {
        let bars = x.parts[0].measures.len();
        let mut said: Vec<Vec<Q>> = vec![Vec::new(); bars];
        let mut stated: Vec<Stated<Time>> = vec![Vec::new(); bars];
        for (pi, p) in x.parts.iter().enumerate() {
            let staves = self.score.parts[pi].staves;
            let id = self.score.parts[pi].id.clone();
            let mut div = self.first_div.unwrap_or(1).max(1);
            for (bi, m) in p.measures.iter().enumerate() {
                let mut times: Vec<Option<Time>> = vec![None; staves as usize];
                let mut t = Q::ZERO;
                let mut voices: BTreeMap<(u8, String), (Q, bool)> = BTreeMap::new();
                for it in &m.items {
                    match &it.what {
                        What::Attributes(a) => {
                            if let Some(d) = a.divisions.filter(|d| *d > 0) {
                                div = d;
                            }
                            for tm in &a.times {
                                let ok = tm.number.is_none_or(|n| n >= 1 && n <= staves);
                                let (Some(time), true, true) = (time_fit(tm), ok, t == Q::ZERO)
                                else {
                                    continue;
                                };
                                match tm.number {
                                    None => times.fill(Some(time)),
                                    Some(n) => times[n as usize - 1] = Some(time),
                                }
                            }
                        }
                        What::Backup(d) => {
                            said[bi].push(d.mul(Q::new(1, div)));
                            t = sub(t, d.mul(Q::new(1, div)));
                        }
                        What::Forward(fw) => t = t.add(fw.duration.mul(Q::new(1, div))),
                        What::Note(n) if !n.chord && n.grace.is_none() => {
                            let d = n.duration.map_or(Q::ZERO, |d| d.mul(Q::new(1, div)));
                            t = t.add(d);
                            let v = voices
                                .entry((n.staff.unwrap_or(1), n.voice.clone().unwrap_or_default()))
                                .or_insert((Q::ZERO, false));
                            v.0 = v.0.add(d);
                            let xml::Sounding::Rest { measure, .. } = &n.sound else {
                                continue;
                            };
                            if *measure == Some(true) {
                                said[bi].push(d);
                            } else if let Some(k) = &n.kind {
                                let mut w = written(base_of(k.value), n.dots);
                                if let Some(tm) = &n.time_modification {
                                    w = w.mul(Q::new(
                                        tm.normal.max(1) as i64,
                                        tm.actual.max(1) as i64,
                                    ));
                                }
                                v.1 |= w != d;
                            }
                        }
                        _ => {}
                    }
                }
                said[bi].extend(voices.values().filter(|v| v.1).map(|v| v.0));
                stated[bi].push((id.clone(), times));
            }
        }
        // the times each staff is in, bar by bar, as `frames` will say them
        let mut local = Vec::with_capacity(bars);
        let mut scaled = Vec::with_capacity(bars);
        let mut held: Option<Held<Time>> = None;
        for bi in 0..bars {
            let (time, own) = scoped_time(&stated[bi], &said[bi]);
            let h = match &mut held {
                None => {
                    let all: Vec<&Time> = stated[bi]
                        .iter()
                        .flat_map(|x| x.1.iter())
                        .flatten()
                        .collect();
                    let t =
                        time.or_else(|| commonest(&all))
                            .unwrap_or(Time::plain(0, 0, Some("none")));
                    held.insert(Held::new(t, &own))
                }
                Some(h) => {
                    h.take(time.as_ref(), &own);
                    h
                }
            };
            let score = h.score.length();
            let lengths: Vec<Vec<Q>> = self
                .score
                .parts
                .iter()
                .map(|p| (1..=p.staves).map(|st| h.of(&p.id, st).length()).collect())
                .collect();
            let all: Vec<Q> = lengths.iter().flatten().copied().collect();
            // (staves in times of different lengths, or all in one of another length than the
            // score's where the file's bar is the score's: MuseScore keeps its score's bar under
            // every staff's own time)
            let theirs = !said[bi].is_empty() && said[bi].iter().all(|l| *l == score);
            let here = all.iter().any(|l| Some(l) != all.first())
                || (theirs
                    && Q::ZERO.lt(score)
                    && all.iter().all(|l| Q::ZERO.lt(*l) && *l != score));
            local.push(here);
            scaled.push(
                lengths
                    .iter()
                    .map(|ls| match ls.first() {
                        Some(&l)
                            if here
                                && Q::ZERO.lt(score)
                                && Q::ZERO.lt(l)
                                && l != score
                                && ls.iter().all(|x| *x == l) =>
                        {
                            Some((l, score))
                        }
                        _ => None,
                    })
                    .collect(),
            );
        }
        self.said_lengths = said;
        self.local = local;
        self.scaled = scaled;
    }

    /// A numbered tempo mark the file gives no sound is not played only where another part's
    /// mark at its place (or the bar's own tempo) is: elsewhere its number is played.
    fn unsounded_tempos(&mut self) {
        let mut tempos: Vec<(usize, Q, MarkId, bool)> = Vec::new();
        for p in &self.score.parts {
            for (bi, m) in p.measures.iter().enumerate() {
                for it in m.voices.values().flatten() {
                    if let Item::Dir(d) = it {
                        if let DirKind::Tempo(_, Some(_)) = d.kind {
                            let unsounded = self
                                .score
                                .given_marks
                                .get(&d.id)
                                .is_some_and(|g| g.tempo_unsounded);
                            tempos.push((bi, d.at, d.id, unsounded));
                        }
                    }
                }
            }
        }
        for &(bi, at, id, unsounded) in &tempos {
            if !unsounded {
                continue;
            }
            let frame = match bi {
                0 => self.score.tempo.as_ref(),
                _ => self.score.bars[bi].tempo.as_ref(),
            };
            let framed = at == Q::ZERO && frame.is_some_and(|t| t.1.is_some());
            let other = tempos
                .iter()
                .any(|o| o.0 == bi && o.1 == at && o.2 != id && !o.3);
            if !framed && !other {
                if let Some(g) = self.score.given_marks.get_mut(&id) {
                    g.tempo_unsounded = false;
                    if *g == MarkGiven::default() {
                        self.score.given_marks.remove(&id);
                    }
                }
            }
        }
    }

    /// Part `pi` in bar `bi`, where it is in a time of its own of another length than the
    /// score's in a bar of local times: (its own bar's length, the score's).
    fn scaled_in(&self, pi: usize, bi: usize) -> Option<(Q, Q)> {
        self.scaled
            .get(bi)
            .and_then(|b| b.get(pi))
            .copied()
            .flatten()
    }

    /// Whether every line of part `pi`'s measure of bar `bi` that has a note is a whole bar's
    /// rest alone.
    fn rests_whole(&self, pi: usize, bi: usize) -> bool {
        let m = &self.score.parts[pi].measures[bi];
        let mut any = false;
        for l in m.voices.values() {
            let notes: Vec<EventId> = l
                .iter()
                .filter_map(|i| match i {
                    Item::Note(n) => Some(*n),
                    Item::Dir(_) => None,
                })
                .filter(|n| self.score.notes[*n].kind != Kind::Space)
                .collect();
            match notes[..] {
                [] => {}
                [n] if self.score.notes[n].kind == Kind::BarRest => any = true,
                _ => return false,
            }
        }
        any
    }

    /// A whole bar's rest whose duration is not its bar's time: that share of it; but in a bar
    /// of local times (parts or staves in times of different lengths at once) it is its own
    /// time's, whatever its duration (`docs/local-time-signatures.md`, "Decided").
    fn bar_rests(&mut self) {
        let Some(t) = self.score.time else { return };
        let mut times = Held::new(t, &self.score.own_times);
        for bi in 0..self.score.bars.len() {
            if bi > 0 {
                let frame = &self.score.bars[bi];
                times.take(frame.time.as_ref(), &frame.own_times);
            }
            let local = self.local.get(bi) == Some(&true);
            for pi in 0..self.score.parts.len() {
                let id = self.score.parts[pi].id.clone();
                let notes: Vec<(u8, EventId)> = self.score.parts[pi].measures[bi]
                    .voices
                    .iter()
                    .flat_map(|(k, l)| {
                        l.iter().filter_map(move |i| match i {
                            Item::Note(n) => Some((k.0, *n)),
                            Item::Dir(_) => None,
                        })
                    })
                    .collect();
                for (st, n) in notes {
                    if self.score.notes[n].kind != Kind::BarRest {
                        continue;
                    }
                    let len = times.of(&id, st).length();
                    let dur = self.score.notes[n].dur;
                    if len == Q::ZERO {
                        self.gap(pi, bi, "whole bar's rest in a bar of no time");
                    } else if dur != len && !local {
                        let s = dur.mul(Q::new(len.d(), len.n()));
                        self.score.notes[n].scale = Some(scale_of(s));
                    }
                }
            }
        }
    }

    /// The measures with a text `.fmn` cannot hold: a line break where the text is not quoted
    /// (a syllable, the metadata), and in a quoted one a carriage return or what reads as an
    /// escape (`\"` and `\n` are a double quote and a line break) or a backslash at its end.
    /// (A part's name, the metadata and the first bar's tempo are the header's: no measure is
    /// closed for them, and the printed text does not compile.)
    /// The drums of a part played as percussion: each instrument a note names whose MIDI
    /// instrument gives a `<midi-unpitched>`, at the place of the first note naming it, with that
    /// note's head where another drum shares the place (as `.fmn`'s `drum` lines say them). A
    /// drum named at a second place closes the measures it is there in: `.fmn` gives a drum one.
    fn drums(&mut self, x: &xml::XScore) {
        const DRUM_TWO_PLACES: &str = "a drum at two places on its staff";
        for (pi, xp) in x.parts.iter().enumerate() {
            if !self.score.parts[pi].drums {
                continue;
            }
            let Some(sp) = x
                .header
                .part_list
                .iter()
                .find(|s| s.id == xp.id)
                .or(x.header.part_list.get(pi))
            else {
                continue;
            };
            // (every note of the part naming an instrument: its instrument, place, head, bar)
            type Named = (String, (char, i8), Option<&'static str>, usize);
            let mut named: Vec<Named> = Vec::new();
            for (bi, m) in self.score.parts[pi].measures.iter().enumerate() {
                for items in m.voices.values() {
                    for it in items {
                        let Item::Note(n) = it else { continue };
                        let ev = &self.score.notes[*n];
                        let (Kind::Pitches(ps), Some(g)) = (&ev.kind, self.score.given.get(n))
                        else {
                            continue;
                        };
                        for (p, i) in ps.iter().zip(&g.instruments) {
                            let Some(i) = i else { continue };
                            let s = self.score.sounding(*n, p);
                            named.push((i.clone(), (s.step, s.octave), ev.notehead, bi));
                        }
                    }
                }
            }
            let id = self.score.parts[pi].id.clone();
            let mut closes = Vec::new();
            for inst in &sp.instruments {
                let midi = sp
                    .midi
                    .iter()
                    .find(|m| m.id == inst.id)
                    .and_then(|m| m.unpitched)
                    .filter(|u| (1..=128).contains(u));
                let mine: Vec<_> = named.iter().filter(|n| n.0 == inst.id).collect();
                let (Some(midi), Some(first)) = (midi, mine.first()) else {
                    continue;
                };
                let at = first.1;
                closes.extend(mine.iter().filter(|m| m.1 != at).map(|m| m.3));
                let others = named.iter().any(|n| n.0 != inst.id && n.1 == at);
                let head = if others { first.2 } else { None };
                self.score.drums.push((
                    id.clone(),
                    (at.0, at.1, head),
                    (midi - 1) as u8,
                    inst.name.clone(),
                ));
            }
            for bi in closes {
                self.gap(pi, bi, DRUM_TWO_PLACES);
            }
        }
    }

    fn texts(&mut self) {
        let breaks = |t: &str| t.contains(['\n', '\r']);
        let quoted = |t: &str| {
            t.contains('\r') || t.contains("\\\"") || t.contains("\\n") || t.ends_with('\\')
        };
        let mut found: Vec<(usize, usize)> = Vec::new();
        for (pi, part) in self.score.parts.iter().enumerate() {
            for (bi, m) in part.measures.iter().enumerate() {
                let bad = m.voices.values().flatten().any(|i| match i {
                    Item::Dir(d) => match &d.kind {
                        DirKind::Words { text, .. }
                        | DirKind::Dynamic(text)
                        | DirKind::Tempo(text, _)
                        | DirKind::Harmony(text)
                        | DirKind::Rehearsal(text) => quoted(text),
                        DirKind::Figures(fs) => fs.iter().any(|t| quoted(t)),
                        _ => false,
                    },
                    Item::Note(n) => self.score.notes[*n]
                        .lyrics
                        .values()
                        .any(|l| breaks(&l.text)),
                });
                if bad {
                    found.push((pi, bi));
                }
            }
        }
        for (bi, frame) in self.score.bars.iter().enumerate().skip(1) {
            if frame.tempo.as_ref().is_some_and(|t| quoted(&t.0)) {
                found.push((0, bi));
            }
        }
        for (pi, bi) in found {
            self.gap(pi, bi, TEXT_UNSAYABLE);
        }
        // the header's: no measure to close
        let mut header: Vec<String> = Vec::new();
        for p in &self.score.parts {
            if quoted(&p.name) {
                header.push(format!("part {}'s name: {TEXT_UNSAYABLE}", p.id));
            }
        }
        // (lines of metadata say any character, `\u{HEX}`: none is unsayable)
        if self.score.tempo.as_ref().is_some_and(|t| quoted(&t.0)) {
            header.push(format!("the first tempo: {TEXT_UNSAYABLE}"));
        }
        for d in &self.score.drums {
            if quoted(&d.3) {
                header.push(format!("drum {}: {TEXT_UNSAYABLE}", d.3.escape_debug()));
            }
        }
        self.score.header_gaps = header;
    }

    /// The extender lines: a syllable is held (`Syllable::extend`) where the file draws its
    /// `<extend/>` (`.fmn` says it by a `_` after it, or on it where none after it does); one the
    /// file draws with a type is a given. A syllable on a
    /// note no lyric token reaches (every pitch tied into) is a gap.
    fn extenders(&mut self) {
        const TIED: &[TieWay] = &[TieWay::Next, TieWay::Held];
        let score = &self.score;
        let sung = |n: EventId| {
            let ev = &score.notes[n];
            ev.grace.is_none()
                && match &ev.kind {
                    Kind::Pitches(ps) => ps.iter().any(|p| {
                        !score.spans.tied_into(n, p.key(), TIED)
                            || score.spans.tied_into(n, p.key(), &[TieWay::Held])
                    }),
                    _ => false,
                }
        };
        let mut found: Vec<(usize, usize)> = Vec::new();
        // (note, verse, held as .fmn says it, the file's drawing)
        let mut held: Vec<(EventId, u32, bool, Option<&'static str>)> = Vec::new();
        for (pi, part) in score.parts.iter().enumerate() {
            // (each voice's sung notes in order)
            let mut lines: BTreeMap<(u8, u8), Vec<EventId>> = BTreeMap::new();
            for (bi, m) in part.measures.iter().enumerate() {
                for (vk, items) in &m.voices {
                    for i in items {
                        if let Item::Note(n) = i {
                            if sung(*n) {
                                lines.entry(*vk).or_default().push(*n);
                            } else if !score.notes[*n].lyrics.is_empty() {
                                found.push((pi, bi));
                            }
                        }
                    }
                }
            }
            for notes in lines.values() {
                for &n in notes {
                    for (verse, syl) in &score.notes[n].lyrics {
                        // (said: by a `_` after it, or on it, `ser,_`, where none after it
                        // says it)
                        let say = syl.extend;
                        let drawn = self
                            .files
                            .get(&n)
                            .and_then(|f| f.extends.iter().find(|x| x.0 == *verse))
                            .and_then(|x| x.1);
                        held.push((n, *verse, say, drawn));
                    }
                }
            }
        }
        for (n, verse, say, drawn) in held {
            if let Some(l) = self.score.notes[n].lyrics.get_mut(&verse) {
                l.extend = say;
            }
            if drawn != say.then_some("") {
                let g = self.score.given.entry(n).or_default();
                g.extends.push((verse, drawn));
            }
        }
        for (pi, bi) in found {
            self.gap(pi, bi, SYLLABLE_TIED_OVER);
        }
    }

    /// A part's language, where every syllable of the part has the same one.
    fn langs(&mut self) {
        for pi in 0..self.score.parts.len() {
            let notes: Vec<EventId> = self
                .notes_at
                .iter()
                .filter(|(_, at)| at.0 == pi)
                .map(|(n, _)| *n)
                .collect();
            let langs: BTreeSet<Option<String>> = notes
                .iter()
                .flat_map(|n| self.score.notes[*n].lyrics.values().map(|l| l.lang.clone()))
                .collect();
            if let [Some(l)] = langs.into_iter().collect::<Vec<_>>().as_slice() {
                self.score.parts[pi].lang = Some(l.clone());
                for n in notes {
                    for syl in self.score.notes[n].lyrics.values_mut() {
                        syl.lang = None;
                    }
                }
            }
        }
    }

    /// The bar a mark is in, and its line and place.
    fn mark_place(&self, id: MarkId) -> Option<Place> {
        for (pi, p) in self.score.parts.iter().enumerate() {
            for (bi, m) in p.measures.iter().enumerate() {
                for (vk, line) in &m.voices {
                    for (ii, it) in line.iter().enumerate() {
                        if matches!(it, Item::Dir(d) if d.id == id) {
                            return Some((pi, bi, *vk, ii));
                        }
                    }
                }
            }
        }
        None
    }

    /// The chords' non-arpeggiate brackets: one from the chord's lowest note on the staff
    /// (`bottom`) to its highest (`top`) is the chord's (`-nonarp`), and a note's its `top` alone
    /// (MuseScore's on one note); any other (its ends on two chords or staves, a third end) is
    /// a gap.
    fn non_arpeggiates(&mut self) {
        for (n, (pi, bi, ends)) in std::mem::take(&mut self.nonarps) {
            let said = match &self.score.notes[n].kind {
                Kind::Pitches(ps) if ps.len() > 1 => {
                    let (low, high) = crate::musicxml::chord_ends(ps);
                    let mut ends = ends.clone();
                    let mut want = vec![(low, "bottom"), (high, "top")];
                    ends.sort();
                    want.sort();
                    ends == want
                }
                Kind::Pitches(ps) if ps.len() == 1 => ends == [(0, "top")],
                _ => false,
            };
            if said {
                self.score.notes[n]
                    .articulations
                    .push("non-arpeggiate".into());
            } else {
                self.gap(pi, bi, NON_ARPEGGIATE);
            }
        }
    }

    /// A span's end said alone, its other end not in the file (`:open` on a start, `:end` on a
    /// stop): a slur's on a note or a rest, a glissando's or a trill line's on a note, a line of
    /// dashes' or an ottava line's on its mark. False where `.fmn` has no such end alone.
    fn lone_end(&mut self, e: &End) -> bool {
        match (e.line, &e.anchor) {
            (Line::Slur | Line::Glissando | Line::Trill, Anchor::Note(n)) => {
                let n = *n;
                let ev = &self.score.notes[n];
                let ok = match e.line {
                    Line::Slur => matches!(ev.kind, Kind::Pitches(_) | Kind::Rest | Kind::BarRest),
                    Line::Glissando => {
                        matches!(ev.kind, Kind::Pitches(_)) && (!e.start || ev.gliss_start)
                    }
                    _ => {
                        matches!(ev.kind, Kind::Pitches(_))
                            && if e.start { ev.wavy_start } else { ev.wavy_stop }
                    }
                };
                if !ok {
                    return false;
                }
                let l = self.score.lone_notes.entry(n).or_default();
                match (e.line, e.start) {
                    (Line::Slur, true) => l.slur_opens += 1,
                    (Line::Slur, false) => l.slur_ends += 1,
                    (Line::Glissando, true) => l.gliss_open = true,
                    (Line::Glissando, false) => l.gliss_end = true,
                    (_, true) => l.trill_open = true,
                    (_, false) => l.trill_end = true,
                }
                self.doubt_end(e, ReadAs::Alone);
                true
            }
            (Line::Dashes | Line::Ottava, Anchor::Mark(id)) => {
                self.score.lone_marks.insert(*id);
                self.doubt_end(e, ReadAs::Alone);
                true
            }
            _ => false,
        }
    }

    /// A span's end with no partner in the file, read as `how`, doubted
    /// ([`crate::model::Doubt`]): well-formed MusicXML pairs every end, so the file's exporter
    /// likely dropped the other. Not in a file the compiler wrote, whose `.fmn` said the end
    /// alone.
    fn doubt_end(&mut self, e: &End, how: ReadAs) {
        if self.compiled {
            return;
        }
        let (kind, element) = match e.line {
            Line::Slur => (SpanLine::Slur, "slur"),
            Line::Glissando => (SpanLine::Glissando, "glissando"),
            Line::Trill => (SpanLine::TrillLine, "wavy-line"),
            Line::Hairpin => (SpanLine::Hairpin, "wedge"),
            Line::Dashes => (SpanLine::Dashes, "dashes"),
            Line::Ottava => (SpanLine::Ottava, "octave-shift"),
        };
        let what = Doubted::SpanEnd {
            kind,
            missing: if e.start {
                SpanSide::Stop
            } else {
                SpanSide::Start
            },
            how,
            on: e.anchor.clone(),
        };
        // (a hairpin's start is its `crescendo` or `diminuendo`, an ottava line's its `up` or
        // `down`: any but a stop)
        let ty = match (e.start, e.line) {
            (false, _) => Some("stop"),
            (true, Line::Hairpin | Line::Ottava) => None,
            (true, _) => Some("start"),
        };
        let ranges = self.ranges_of(&e.anchor, e.when.seq);
        let doubt = Doubt {
            what,
            xml_line: None,
        };
        self.doubts.push(FDoubt {
            doubt,
            ranges,
            element,
            ty,
        });
    }

    /// The byte ranges of the file's items an end is on: a note's (each of a chord's notes), or
    /// the item its `seq` was given in (a direction's).
    fn ranges_of(&self, a: &Anchor, seq: usize) -> Vec<Range<u32>> {
        match a.note().and_then(|n| self.ranges.get(&n)) {
            Some(r) => r.clone(),
            None => self.seq_at.get(&seq).cloned().into_iter().collect(),
        }
    }

    /// The hairpin mark of `e` made one alone, paired with nothing (`\<:open`, `\!:end`), and
    /// doubted.
    fn wedge_alone(&mut self, e: &End) {
        self.doubt_end(e, ReadAs::Alone);
        self.wedge_unpaired(e);
    }

    /// The hairpin mark of `e` made one alone (`\!:end`), with no doubt: a stop written again
    /// after its hairpin has closed (`link_lines`).
    fn wedge_unpaired(&mut self, e: &End) {
        let Anchor::Mark(id) = e.anchor else {
            return;
        };
        if let Some((pi, bi, vk, ii)) = self.mark_place(id) {
            let item = self.score.parts[pi].measures[bi]
                .voices
                .get_mut(&vk)
                .and_then(|l| l.get_mut(ii));
            if let Some(Item::Dir(d)) = item {
                if let DirKind::Wedge(_, k) = &mut d.kind {
                    *k = 0;
                }
            }
        }
    }

    fn remove_mark(&mut self, id: MarkId) {
        if let Some((pi, bi, vk, ii)) = self.mark_place(id) {
            if let Some(l) = self.score.parts[pi].measures[bi].voices.get_mut(&vk) {
                l.remove(ii);
            }
        }
    }

    /// The slurs as the file pairs them, by each end's `order`: a stop ends the latest start of
    /// its number in the part left open before it in the file, whatever voice either is in
    /// (on one note, a stop before a start); a stop with none open before it, on a note that is
    /// not a grace note, ends a grace note's start of its number in another voice at its time
    /// written after it (MuseScore's slur from a grace note to another voice's note, the stop
    /// written first, as it sounds after the grace note). Returns each stop's start, and those
    /// pairs from a grace note (stop, start).
    fn slurs_as_written(&self, ends: &[FEnd]) -> (BTreeMap<usize, usize>, Vec<(usize, usize)>) {
        let grace = |a: &Anchor| {
            a.note()
                .is_some_and(|n| self.score.notes[n].grace.is_some())
        };
        let mut idx: Vec<usize> = (0..ends.len())
            .filter(|&i| ends[i].end.line == Line::Slur)
            .collect();
        idx.sort_by_key(|&i| {
            let e = &ends[i].end;
            (e.part, e.when.seq, e.start, i)
        });
        let mut open: BTreeMap<(usize, u8), Vec<usize>> = BTreeMap::new();
        let mut taken: BTreeSet<usize> = BTreeSet::new();
        let mut pairs: BTreeMap<usize, usize> = BTreeMap::new();
        let mut from_grace: Vec<(usize, usize)> = Vec::new();
        for (k, &i) in idx.iter().enumerate() {
            if taken.contains(&i) {
                continue;
            }
            let e = &ends[i];
            let key = (e.end.part, e.end.number);
            if e.end.start {
                open.entry(key).or_default().push(i);
                continue;
            }
            if let Some(s) = open.get_mut(&key).and_then(|v| v.pop()) {
                pairs.insert(ends[i].order, ends[s].order);
                continue;
            }
            if grace(&e.end.anchor) {
                continue;
            }
            let later = idx[k + 1..]
                .iter()
                .take_while(|&&j| {
                    ends[j].end.part == e.end.part && ends[j].end.when.bar == e.end.when.bar
                })
                .find(|&&j| {
                    let s = &ends[j];
                    s.end.start
                        && s.end.number == e.end.number
                        && s.voice != e.voice
                        && s.end.when.at == e.end.when.at
                        && grace(&s.end.anchor)
                        && !taken.contains(&j)
                });
            if let Some(&j) = later {
                taken.insert(j);
                pairs.insert(ends[i].order, ends[j].order);
                from_grace.push((ends[i].order, ends[j].order));
            }
        }
        (pairs, from_grace)
    }

    /// Where the slurs the file starts and never stops end, by their starts' seqs: each on
    /// the last note it goes on over, by the file's `continue`s (Soundslice writes one on
    /// every note under a slur, a note under k slurs of a number k of them).
    ///
    /// Each (part, number, voice)'s notes are walked in the file's order from the first such
    /// start. A note's `continue`s that the slurs the file pairs do not account for (`pairs`:
    /// (part, number, the start's seq, the stop's); one open over the note, started before it
    /// and stopped after it, accounts for one) are the slurs never stopped still open over it:
    /// where they are fewer than those open, the latest started have ended (they nest, the
    /// inner ending first). A note with none ends them all. A rest or a grace note is passed
    /// over. `unclosed`: (part, number, the file's voice) -> the starts' seqs, sorted.
    fn continue_ends(
        &self,
        pairs: &[(usize, u8, usize, usize)],
        unclosed: &BTreeMap<(usize, u8, String), Vec<usize>>,
    ) -> BTreeMap<usize, Continue> {
        let mut out = BTreeMap::new();
        // (each number's paired slurs' starts and stops, sorted: those open over a note are
        // the starts before it less the stops at it or before)
        let mut ends: BTreeMap<(usize, u8), (Vec<usize>, Vec<usize>)> = BTreeMap::new();
        for &(part, number, a, z) in pairs.iter().filter(|p| p.2 < p.3) {
            let e = ends.entry((part, number)).or_default();
            e.0.push(a);
            e.1.push(z);
        }
        for e in ends.values_mut() {
            e.0.sort_unstable();
            e.1.sort_unstable();
        }
        for ((part, number, voice), starts) in unclosed {
            let Some(&first) = starts.first() else {
                continue;
            };
            let mut counts: BTreeMap<usize, (usize, usize)> = BTreeMap::new();
            for (i, c) in self.continues.iter().enumerate() {
                if c.part == *part && c.number == *number && c.voice == *voice {
                    counts.entry(c.when.seq).or_insert((0, i)).0 += 1;
                }
            }
            if counts.is_empty() {
                continue;
            }
            let (a, z) = ends
                .get(&(*part, *number))
                .map_or((&[][..], &[][..]), |e| (&e.0[..], &e.1[..]));
            let mut open: Vec<usize> = Vec::new();
            let mut next = 0;
            let notes = self
                .voice_notes
                .iter()
                .filter(|(p, v, seq)| p == part && v == voice && *seq > first);
            for &(_, _, seq) in notes {
                while next < starts.len() && starts[next] < seq {
                    open.push(starts[next]);
                    next += 1;
                }
                if open.is_empty() {
                    if next == starts.len() {
                        break;
                    }
                    continue;
                }
                let (count, i) = counts.get(&seq).copied().unwrap_or((0, 0));
                let inside = a.partition_point(|&x| x < seq) - z.partition_point(|&x| x <= seq);
                open.truncate(count.saturating_sub(inside));
                for st in &open {
                    out.insert(*st, self.continues[i].clone());
                }
            }
        }
        out
    }

    /// The numbered lines' spans, paired from the file's starts and stops.
    fn link_lines(&mut self) {
        let mut spans: Vec<SpanAt> = Vec::new();
        let mut ends = self.ends.clone();
        for (i, e) in ends.iter_mut().enumerate() {
            e.order = i;
        }
        let (written, from_grace) = self.slurs_as_written(&ends);
        // (a slur from a grace note to another voice's note at its time, the stop written
        // first: paired as written, before the rest, so neither end is taken by another)
        for &(stop, start) in &from_grace {
            let (s, e) = (&ends[start], &ends[stop]);
            let given = self.span_given_of(s, e);
            spans.push((
                e.end.when,
                SpanKind::Slur,
                s.end.anchor.clone(),
                Some(e.end.anchor.clone()),
                given,
            ));
        }
        // (the slurs paired, as (part, number, its start's seq, its stop's seq): what accounts
        // for the `continue`s over a note)
        let mut slur_pairs: Vec<(usize, u8, usize, usize)> = from_grace
            .iter()
            .map(|&(stop, start)| {
                let (s, e) = (&ends[start].end, &ends[stop].end);
                (e.part, e.number, s.when.seq, e.when.seq)
            })
            .collect();
        let paired: BTreeSet<usize> = from_grace.iter().flat_map(|&(a, b)| [a, b]).collect();
        ends.retain(|e| !paired.contains(&e.order));
        ends.sort_by(|a, b| by_time(&a.end.when, &b.end.when));
        let mut open: BTreeMap<(usize, Line, u8), Vec<FEnd>> = BTreeMap::new();
        let mut remove: Vec<MarkId> = Vec::new();
        let mut lone_stops: Vec<FEnd> = Vec::new();
        // (the hairpins' numbers, by part, whose latest hairpin has closed and none has
        // started since: a stop of such a number is that hairpin's stop written again)
        let mut closed: BTreeSet<(usize, u8)> = BTreeSet::new();
        for e in ends {
            let k = (e.end.part, e.end.line, e.end.number);
            if e.end.line == Line::Hairpin && e.end.start {
                closed.remove(&(e.end.part, e.end.number));
            }
            if e.end.start {
                let starts = open.entry(k).or_default();
                // (an ottava line opened on a staff while one of its number is open there:
                // .fmn opens a staff's line over none)
                let staff = |r: &Self, a: &Anchor| match a {
                    Anchor::Mark(id) => r.mark_place(*id).map(|p| p.2 .0),
                    _ => None,
                };
                if e.end.line == Line::Ottava {
                    let here = staff(self, &e.end.anchor);
                    let was = starts
                        .iter()
                        .rev()
                        .find(|s| here.is_some() && staff(self, &s.end.anchor) == here);
                    if let Some(was) = was {
                        let (pi, a, b) = (e.end.part, was.end.when.bar, e.end.when.bar);
                        self.gap(pi, a, OTTAVA_TWICE);
                        self.gap(pi, b, OTTAVA_TWICE);
                    }
                }
                open.entry(k).or_default().push(e);
                continue;
            }
            let starts = open.entry(k).or_default();
            // (never a slur's start on the note it ends on: .fmn has no such slur, and where
            // one ends and another starts on a note, the one ending started before)
            let own = |s: &FEnd| {
                e.end.line == Line::Slur
                    && s.end.anchor.note().is_some()
                    && s.end.anchor.note() == e.end.anchor.note()
            };
            // (nor, from another voice, a slur's start at the stop's own time on a note that
            // is not a grace note, where an earlier one is open: .fmn has no slur from a note
            // to a note of another voice at once, and the file's slur of that number in the
            // other voice began before; nor one from a grace note to another voice's grace note
            // at once, which .fmn has no word for either)
            let grace = |a: &Anchor| {
                a.note()
                    .is_some_and(|n| self.score.notes[n].grace.is_some())
            };
            let at_once = |s: &FEnd| {
                e.end.line == Line::Slur
                    && s.voice != e.voice
                    && s.end.when.bar == e.end.when.bar
                    && s.end.when.at == e.end.when.at
                    && (!grace(&s.end.anchor) || grace(&e.end.anchor))
            };
            let pick = starts
                .iter()
                .rposition(|s| s.voice == e.voice && !own(s))
                .or_else(|| starts.iter().rposition(|s| !own(s) && !at_once(s)));
            // (only a start at its time in another voice: a slur from a note to another
            // voice's at once, which .fmn has no word for; the start ends in its own voice)
            if pick.is_none() && starts.iter().any(|s| !own(s) && at_once(s)) {
                // (where the file ends that start with this stop, it is taken with it: left
                // open, a later stop of its number would end it, bars on, in another voice)
                let mine = written.get(&e.order).and_then(|w| {
                    starts
                        .iter()
                        .position(|s| s.order == *w && !own(s) && at_once(s))
                });
                if let Some(i) = mine {
                    starts.remove(i);
                }
                self.gap(e.end.part, e.end.when.bar, SLUR_AT_ONCE);
                continue;
            }
            let Some(i) = pick else {
                let (pi, bi) = (e.end.part, e.end.when.bar);
                match e.end.line {
                    Line::Slur => lone_stops.push(e),
                    // (an ottava line's, a glissando's, a trill line's end from nowhere: said
                    // alone, `\loco:end`, `-gliss:end`, `-trstop:end`)
                    _ if e.end.line != Line::Hairpin && self.lone_end(&e.end) => {}
                    Line::Ottava => {
                        self.gap(pi, bi, "ottava line with one end missing");
                        if let Anchor::Mark(id) = e.end.anchor {
                            remove.push(id);
                        }
                    }
                    Line::Glissando => self.gap(pi, bi, "glissando with one end missing"),
                    Line::Trill => self.gap(pi, bi, "trill line with one end missing"),
                    // (a hairpin's stop written again, its hairpin already closed and none of
                    // its number started since: MuseScore Studio writes a second stop of a
                    // hairpin, often at its bar's end. It closes none, `\!:end`, and is the
                    // exporter's noise, not a lost start: no doubt)
                    Line::Hairpin if closed.contains(&(pi, e.end.number)) => {
                        self.wedge_unpaired(&e.end)
                    }
                    // (a hairpin's end, from nowhere, no hairpin of its number closed before
                    // it: a close that closes none, `\!:end`, doubted)
                    Line::Hairpin => self.wedge_alone(&e.end),
                    // (a line of dashes' end, from nowhere: said as the file has it; .fmn
                    // closes only what it opened)
                    Line::Dashes => self.gap(pi, bi, DASHES_ONE_END),
                }
                continue;
            };
            let s = starts.remove(i);
            if e.end.line == Line::Slur {
                slur_pairs.push((e.end.part, e.end.number, s.end.when.seq, e.end.when.seq));
            }
            if e.end.line == Line::Hairpin {
                closed.insert((e.end.part, e.end.number));
            }
            let given = self.span_given_of(&s, &e);
            spans.push((
                e.end.when,
                e.end.line.kind(),
                s.end.anchor,
                Some(e.end.anchor),
                given,
            ));
        }
        // a slur that stops in another part (MuseScore's slur from one part's staff to
        // another's): its start the latest of its number left open in another part before it.
        // One span in the model, its ends in two parts; .fmn says a slur within a part only
        // a slur from a grace note that stops on a note of another voice at the grace note's
        // time, the stop written first (it sounds after the grace note)
        let mut lone_stops: Vec<FEnd> = lone_stops
            .into_iter()
            .filter(|e| {
                let k = (e.end.part, Line::Slur, e.end.number);
                let grace = |st: &FEnd| {
                    st.end.when.bar == e.end.when.bar
                        && st.end.when.at == e.end.when.at
                        && st.voice != e.voice
                        && st
                            .end
                            .anchor
                            .note()
                            .is_some_and(|n| self.score.notes[n].grace.is_some())
                        && e.end
                            .anchor
                            .note()
                            .is_some_and(|n| self.score.notes[n].grace.is_none())
                };
                let Some(v) = open.get_mut(&k) else {
                    return true;
                };
                let Some(i) = v.iter().position(grace) else {
                    return true;
                };
                let st = v.remove(i);
                let given = self.span_given_of(&st, e);
                spans.push((
                    e.end.when,
                    SpanKind::Slur,
                    st.end.anchor,
                    Some(e.end.anchor.clone()),
                    given,
                ));
                false
            })
            .collect();
        lone_stops.sort_by(|a, b| by_time(&a.end.when, &b.end.when));
        for e in lone_stops {
            let (pi, bi) = (e.end.part, e.end.when.bar);
            let mut best: Option<((usize, Line, u8), usize)> = None;
            for (k, starts) in &open {
                if k.0 == pi || k.1 != Line::Slur || k.2 != e.end.number {
                    continue;
                }
                for (i, st) in starts.iter().enumerate() {
                    if by_time(&st.end.when, &e.end.when).is_gt() {
                        continue;
                    }
                    let later = best.as_ref().is_none_or(|(bk, bi)| {
                        by_time(&open[bk][*bi].end.when, &st.end.when).is_lt()
                    });
                    if later {
                        best = Some((*k, i));
                    }
                }
            }
            let Some((k, i)) = best else {
                // (a slur from nowhere: `):end`)
                if !self.lone_end(&e.end) {
                    self.gap(pi, bi, "slur with one end missing");
                }
                continue;
            };
            let Some(st) = open
                .get_mut(&k)
                .filter(|v| i < v.len())
                .map(|v| v.remove(i))
            else {
                continue;
            };
            self.gap(k.0, st.end.when.bar, SLUR_OTHER_PART);
            self.gap(pi, bi, SLUR_OTHER_PART);
            let given = self.span_given_of(&st, &e);
            spans.push((
                e.end.when,
                SpanKind::Slur,
                st.end.anchor,
                Some(e.end.anchor),
                given,
            ));
        }
        // (a slur never stopped whose `continue`s go on after its start: it ends on the last
        // of them, an ordinary slur whose stop the file writes as a `continue`)
        let mut unclosed: BTreeMap<(usize, u8, String), Vec<usize>> = BTreeMap::new();
        for (k, v) in open.iter().filter(|(k, _)| k.1 == Line::Slur) {
            for s in v {
                let seqs = unclosed.entry((k.0, k.2, s.voice.clone())).or_default();
                seqs.push(s.end.when.seq);
                seqs.sort_unstable();
            }
        }
        let mut last = match unclosed.is_empty() {
            true => BTreeMap::new(),
            false => self.continue_ends(&slur_pairs, &unclosed),
        };
        let mut ended: Vec<(End, EventId)> = Vec::new();
        for ((pi, line, _), starts) in open {
            for s in starts {
                let bi = s.end.when.bar;
                if line == Line::Slur {
                    if let Some(c) = last.remove(&s.end.when.seq) {
                        let mut given = self.span_given_of(&s, &s).unwrap_or_default();
                        given.pitch.1 = 0;
                        given.stop_as_continue = true;
                        // (the `continue` it ends on is its stop, no longer one over the note)
                        if let Some(g) = self.score.given.get_mut(&c.note) {
                            if let Some(i) = g.slur_continues.iter().position(|&k| k == c.number) {
                                g.slur_continues.remove(i);
                            }
                        }
                        ended.push((s.end.clone(), c.note));
                        spans.push((
                            c.when,
                            SpanKind::Slur,
                            s.end.anchor,
                            Some(Anchor::Note(c.note)),
                            Some(given),
                        ));
                        continue;
                    }
                }
                match line {
                    // (a line to nothing: `(:open`, `-gliss:open`, `-trstart:open`, `\8va:open`,
                    // `_"cresc."--:open`)
                    Line::Hairpin => {}
                    _ if self.lone_end(&s.end) => continue,
                    _ => {}
                }
                match line {
                    Line::Slur => self.gap(pi, bi, "slur with one end missing"),
                    Line::Glissando => self.gap(pi, bi, "glissando with one end missing"),
                    Line::Trill => self.gap(pi, bi, "trill line with one end missing"),
                    Line::Ottava => self.gap(pi, bi, "ottava line with one end missing"),
                    Line::Hairpin | Line::Dashes => {
                        // (a hairpin never closed is `\<:open`; .fmn closes every line of
                        // dashes it opens)
                        if line == Line::Hairpin {
                            self.wedge_alone(&s.end);
                        } else {
                            self.gap(pi, bi, DASHES_ONE_END);
                        }
                        let given = self.span_given_of(&s, &s);
                        spans.push((s.end.when, line.kind(), s.end.anchor, None, given))
                    }
                }
            }
        }
        for id in remove {
            self.remove_mark(id);
        }
        self.push_spans(spans);
        for (e, last) in ended {
            let span = self.score.spans.with_ids().find(|(_, sp)| {
                sp.kind == SpanKind::Slur
                    && sp.start == e.anchor
                    && sp.end == Some(Anchor::Note(last))
            });
            if let Some((span, _)) = span {
                self.doubt_end(&e, ReadAs::EndedOnContinue { span, last });
            }
        }
        self.hairpins_by_staff();
    }

    /// The hairpins numbered as `.fmn` pairs them: each staff's in time order, a start taking
    /// the lowest number free on its staff (`\<2` where one is open), its stop the same one.
    /// Where `.fmn` cannot pair as the file does (a stop on another staff than its start's,
    /// with none open, or with no start), the measure is closed.
    fn hairpins_by_staff(&mut self) {
        // (each hairpin's start mark by its stop mark, as the file pairs them)
        let mut start_of: BTreeMap<MarkId, MarkId> = BTreeMap::new();
        for sp in self.score.spans.iter() {
            if let (SpanKind::Hairpin, Anchor::Mark(a), Some(Anchor::Mark(b))) =
                (sp.kind, &sp.start, &sp.end)
            {
                start_of.insert(*b, *a);
            }
        }
        let mut found: Vec<(usize, usize)> = Vec::new();
        let mut numbers: BTreeMap<MarkId, u8> = BTreeMap::new();
        for (pi, part) in self.score.parts.iter().enumerate() {
            // (each staff's open hairpins: number, start mark, bar)
            let mut open: BTreeMap<(u8, u8), (MarkId, usize)> = BTreeMap::new();
            for (bi, m) in part.measures.iter().enumerate() {
                let mut marks: Vec<(Q, bool, u8, MarkId)> = Vec::new();
                for ((staff, _), items) in &m.voices {
                    for i in items {
                        if let Item::Dir(d) = i {
                            // (one alone pairs with nothing)
                            if let DirKind::Wedge(w, k) = d.kind {
                                if k > 0 {
                                    marks.push((d.at, w != "stop", *staff, d.id));
                                }
                            }
                        }
                    }
                }
                // (at one moment, a stop first: the stop of one open before it; but the stop
                // of one that starts at that moment, a hairpin of no length (`\< \!`), after
                // its start)
                marks.sort_by(|a, b| {
                    let t = (a.0.n() * b.0.d()).cmp(&(b.0.n() * a.0.d()));
                    t.then(a.1.cmp(&b.1))
                });
                let mut ordered = Vec::with_capacity(marks.len());
                for group in marks.chunk_by(|a, b| a.0 == b.0) {
                    let starting = |id: &MarkId| {
                        start_of
                            .get(id)
                            .is_some_and(|s| group.iter().any(|m| m.1 && m.3 == *s))
                    };
                    let (late, early): (Vec<&(Q, bool, u8, MarkId)>, Vec<_>) =
                        group.iter().partition(|m| !m.1 && starting(&m.3));
                    ordered.extend(early);
                    ordered.extend(late);
                }
                for &(_, starts, staff, id) in ordered {
                    if starts {
                        let free = (1..=16u8).find(|k| !open.contains_key(&(staff, *k)));
                        match free {
                            Some(k) => {
                                open.insert((staff, k), (id, bi));
                                numbers.insert(id, k);
                            }
                            None => found.push((pi, bi)),
                        }
                        continue;
                    }
                    let from = start_of.get(&id);
                    let at = open
                        .iter()
                        .find(|(_, (s, _))| Some(s) == from)
                        .map(|(key, _)| *key);
                    match at {
                        Some((st, k)) if st == staff => {
                            open.remove(&(st, k));
                            numbers.insert(id, k);
                        }
                        Some(key) => {
                            if let Some((_, b)) = open.remove(&key) {
                                found.push((pi, b));
                            }
                            found.push((pi, bi));
                        }
                        None => found.push((pi, bi)),
                    }
                }
            }
            found.extend(open.into_values().map(|(_, bi)| (pi, bi)));
        }
        for part in &mut self.score.parts {
            for m in &mut part.measures {
                for items in m.voices.values_mut() {
                    for i in items {
                        if let Item::Dir(d) = i {
                            if let (DirKind::Wedge(_, k), Some(n)) =
                                (&mut d.kind, numbers.get(&d.id))
                            {
                                *k = *n;
                            }
                        }
                    }
                }
            }
        }
        // (at one moment, a stop said before a start that is not its own, as the staff's
        // marks pair: `\! \>`, the one open closed before the next opens)
        let stop_of: BTreeMap<MarkId, MarkId> = start_of.iter().map(|(b, a)| (*a, *b)).collect();
        for part in &mut self.score.parts {
            for m in &mut part.measures {
                for items in m.voices.values_mut() {
                    let mut moved = true;
                    while moved {
                        moved = false;
                        for i in 1..items.len() {
                            let (Item::Dir(a), Item::Dir(b)) = (&items[i - 1], &items[i]) else {
                                continue;
                            };
                            let (DirKind::Wedge(wa, ka), DirKind::Wedge(wb, kb)) =
                                (&a.kind, &b.kind)
                            else {
                                continue;
                            };
                            if a.at == b.at
                                && *wa != "stop"
                                && *wb == "stop"
                                && *ka > 0
                                && *kb > 0
                                && stop_of.get(&a.id) != Some(&b.id)
                            {
                                items.swap(i - 1, i);
                                moved = true;
                            }
                        }
                    }
                }
            }
        }
        for (pi, bi) in found {
            self.gap(pi, bi, HAIRPIN_PAIRS);
        }
    }

    /// The ties, paired from the file's starts and stops: each stop takes the latest start of
    /// its pitch in the part that reaches it.
    fn link_ties(&mut self) {
        let mut spans: Vec<SpanAt> = Vec::new();
        let mut starts: Vec<TieEnd> = self.ties.iter().filter(|t| t.start).cloned().collect();
        let mut stops: Vec<TieEnd> = self.ties.iter().filter(|t| !t.start).cloned().collect();
        stops.sort_by(|a, b| by_time(&a.when, &b.when));
        starts.sort_by(|a, b| by_time(&a.when, &b.when));
        let mut used = vec![false; starts.len()];
        let mut held: Vec<(EventId, PitchKey)> = Vec::new();
        let mut respelt: Vec<(EventId, PitchKey)> = Vec::new();
        let mut to_grace: Vec<(EventId, PitchKey)> = Vec::new();
        // (a stop takes a start that ends where it is first, then one held over what follows;
        // each of its own voice as the file has it first, then of its line of the model, then of
        // another voice: a tie held into another voice is not taken from the voice that goes on
        // with the pitch, and one into another voice where it ends is not taken by its own
        // voice's later note of the pitch)
        let voices = self.file_voices.clone();
        let file_voice = |n: EventId| voices.get(&n).cloned();
        let mut done = vec![false; stops.len()];
        // (the starts and stops paired, by index; the stops no start reaches)
        let mut pairs: Vec<(usize, usize)> = Vec::new();
        let mut lone_stops: Vec<usize> = Vec::new();
        let passes = [
            (true, Some(true)),
            (true, Some(false)),
            (true, None),
            (false, Some(true)),
            (false, Some(false)),
            (false, None),
        ];
        for (pass, &(exact, own)) in passes.iter().enumerate() {
            let last_pass = pass + 1 == passes.len();
            for (zi, z) in stops.iter().enumerate() {
                if done[zi] {
                    continue;
                }
                let zv = file_voice(z.note);
                let ours = |a: &TieEnd| match own {
                    Some(true) => file_voice(a.note) == zv,
                    Some(false) => a.voice == z.voice,
                    None => true,
                };
                let mut best: Option<(usize, (usize, Q))> = None;
                // (a start that ends where the stop is or before, in the stop's bar or the one
                // before: a tie is from a note to one that starts where it ends, or held over what
                // follows into the next bar at most; or onto its own voice's next note, however
                // many bars the voice is silent between)
                // (where the stop is: a grace note at its bar's end, the next bar's start)
                let zat = self.stop_at(z);
                let reaches = |a: &TieEnd| {
                    let end = self.end_of(a);
                    let at = end == zat;
                    if exact {
                        return at;
                    }
                    let before = end.0 < zat.0 || (end.0 == zat.0 && end.1.le(zat.1));
                    before
                        && (z.when.bar <= end.0 + 1
                            || (a.voice == z.voice
                                && self.next_in_voice(a, z.when.bar) == Some((z.when.bar, z.note))))
                };
                // (a start of the pitch first; else one of the same sound spelt otherwise)
                let same = starts.iter().enumerate().any(|(i, a)| {
                    !used[i]
                        && a.part == z.part
                        && a.sounding == z.sounding
                        && a.note != z.note
                        && ours(a)
                        && reaches(a)
                });
                for (i, a) in starts.iter().enumerate() {
                    let sound = if same {
                        a.sounding == z.sounding
                    } else {
                        Pitch::midi(a.sounding) == Pitch::midi(z.sounding)
                    };
                    if used[i] || a.part != z.part || !sound || a.note == z.note {
                        continue;
                    }
                    if !ours(a) {
                        continue;
                    }
                    let end = self.end_of(a);
                    if !reaches(a) {
                        continue;
                    }
                    // (a grace note's tie is its voice's, onto its next note of the pitch:
                    // taken before any other start)
                    if self.grace_lands(a, z) {
                        best = Some((i, end));
                        break;
                    }
                    let better = match &best {
                        None => true,
                        Some((b, eb)) => {
                            let later = eb.0 < end.0 || (eb.0 == end.0 && eb.1.lt(end.1));
                            let same =
                                *eb == end && a.voice == z.voice && starts[*b].voice != z.voice;
                            later || same
                        }
                    };
                    if better {
                        best = Some((i, end));
                    }
                }
                let Some((i, _)) = best else {
                    if last_pass {
                        lone_stops.push(zi);
                    }
                    continue;
                };
                done[zi] = true;
                used[i] = true;
                pairs.push((i, zi));
                let a = &starts[i];
                // (a tie onto a note with a syllable of its own is held, `~~`: the note it lands on
                // is sung, and takes a lyric token; onto its voice's next note, the same note, where
                // no other note of the pitch starts with it; onto a chord with a pitch of its own,
                // `~`, the chord sung for that pitch)
                // (the voices with another note of the pitch starting with the one it lands on)
                let rivals: Vec<(u8, u8)> = {
                    let m = &self.score.parts[z.part].measures[z.when.bar];
                    let score = &self.score;
                    m.voices
                        .iter()
                        .filter(|(_, items)| {
                            items.iter().any(|i| match i {
                                Item::Note(o) if *o != z.note => {
                                    let ev = &score.notes[*o];
                                    ev.onset == z.when.at
                                        && match &ev.kind {
                                            Kind::Pitches(ps) => ps
                                                .iter()
                                                .any(|p| score.sounding_key(*o, p) == z.sounding),
                                            _ => false,
                                        }
                                }
                                _ => false,
                            })
                        })
                        .map(|(vk, _)| *vk)
                        .collect()
                };
                // (into another voice, where its own has a note of the pitch at that moment: .fmn
                // lands it on its own voice's)
                if !a.grace && a.voice != z.voice && rivals.contains(&a.voice) {
                    self.gap(a.part, a.when.bar, TIE_BESIDE_OWN);
                    self.gap(z.part, z.when.bar, TIE_BESIDE_OWN);
                }
                // (a chord with a pitch no tie lands on is sung for that pitch: `~` lands there)
                let pitches = match &self.score.notes[z.note].kind {
                    Kind::Pitches(ps) => ps.len(),
                    _ => 0,
                };
                let whole = stops.iter().filter(|s| s.note == z.note).count() >= pitches;
                let sings =
                    !self.score.notes[z.note].lyrics.is_empty() && rivals.is_empty() && whole;
                // (onto the grace note its voice goes on with: `~g`)
                let onto_grace = !a.grace
                    && self.score.notes[z.note].grace.is_some()
                    && a.voice == z.voice
                    && self.next_or_grace(a, z.when.bar) == Some(z.note);
                let way = if a.grace {
                    TieWay::FromGrace
                } else if onto_grace || (self.lands_next(a, z) && !sings) {
                    TieWay::Next
                } else {
                    TieWay::Held
                };
                // (held onto a grace note: `~~` lands on the part's next note of the pitch that
                // is not one)
                if way == TieWay::Held && self.score.notes[z.note].grace.is_some() {
                    self.gap(z.part, z.when.bar, TIE_HELD_ONTO_GRACE);
                }
                // (into another voice: .fmn lands it on the first other voice, by staff and
                // voice, with a note of the pitch where it ends)
                if way == TieWay::Next && a.voice != z.voice && !self.first_beside(a, z) {
                    self.gap(z.part, z.when.bar, TIE_ANOTHER_VOICE);
                }
                let from = self.score.written_key(a.note, a.sounding);
                let to = self.score.written_key(z.note, z.sounding);
                if a.sounding != z.sounding {
                    // (onto another spelling: `~=`, onto its voice's next note only)
                    if way == TieWay::Next {
                        respelt.push((a.note, from));
                    } else {
                        self.gap(z.part, z.when.bar, TIE_RESPELT);
                    }
                }
                // how the file draws its two ends
                let drawn = |k: (EventId, PitchKey, bool)| self.tie_drawn.get(&k).copied();
                let (s, e) = (
                    drawn((a.note, a.sounding, true)),
                    drawn((z.note, z.sounding, false)),
                );
                let mut g = s.or(e).unwrap_or_default();
                g.side = s.and_then(|s| s.side).or(e.and_then(|e| e.side));
                g.orientation = s
                    .and_then(|s| s.orientation)
                    .or(e.and_then(|e| e.orientation));
                g.line_type = s.and_then(|s| s.line_type).or(e.and_then(|e| e.line_type));
                let ends = |f: fn(&SpanGiven) -> bool| {
                    (s.as_ref().is_some_and(f), e.as_ref().is_some_and(f))
                };
                g.tie_unsounded = ends(|g| g.tie_unsounded.0);
                g.tie_undrawn = ends(|g| g.tie_undrawn.0);
                spans.push((
                    z.when,
                    SpanKind::Tie(way),
                    Anchor::Pitch(a.note, from),
                    Some(Anchor::Pitch(z.note, to)),
                    Some(g).filter(|g| *g != SpanGiven::default()),
                ));
                if way == TieWay::Held {
                    held.push((a.note, from));
                }
                if onto_grace {
                    to_grace.push((a.note, from));
                }
            }
        }
        // a tie's end alone, its other end missing (into a second ending, before a repeat, onto
        // another octave): `~:end`, `~:open`, where the file draws it plain (its sound and its
        // curve) and no other tie of its pitch could be read as reaching it or from it; else a
        // gap
        let alone = {
            // (drawn plain: its curve, with its sound or without)
            let plain = |t: &TieEnd| {
                self.tie_drawn
                    .get(&(t.note, t.sounding, t.start))
                    .is_some_and(|g| {
                        SpanGiven {
                            tie_unsounded: (false, false),
                            ..*g
                        } == SpanGiven::default()
                    })
            };
            let unsounded = |t: &TieEnd| {
                self.tie_drawn
                    .get(&(t.note, t.sounding, t.start))
                    .is_some_and(|g| g.tie_unsounded.0)
            };
            let le = |x: (usize, Q), y: (usize, Q)| x.0 < y.0 || (x.0 == y.0 && x.1.le(y.1));
            let on = |t: &TieEnd| self.stop_at(t);
            let kin = |x: &TieEnd, y: &TieEnd| x.part == y.part && x.sounding == y.sounding;
            // (a stop: no start of its pitch ends where it is or before, still open there)
            let stop_alone = |z: &TieEnd| {
                plain(z)
                    && !starts.iter().enumerate().any(|(i, a)| {
                        kin(a, z)
                            && le(self.end_of(a), on(z))
                            && (!used[i]
                                || pairs
                                    .iter()
                                    .any(|&(j, zj)| j == i && le(on(z), on(&stops[zj]))))
                    })
            };
            // (a start: no tie of its pitch ends before it ends and lands after, and no stop of
            // its pitch left alone after it, which a reader would take it to)
            let start_alone = |a: &TieEnd| {
                plain(a)
                    && !lone_stops
                        .iter()
                        .any(|&zi| kin(a, &stops[zi]) && le(self.end_of(a), on(&stops[zi])))
                    && !pairs.iter().any(|&(j, zj)| {
                        let (b, z) = (&starts[j], &stops[zj]);
                        kin(a, b) && le(self.end_of(b), self.end_of(a)) && le(self.end_of(a), on(z))
                    })
            };
            let stops_alone: Vec<(usize, bool)> = lone_stops
                .iter()
                .map(|&zi| (zi, stop_alone(&stops[zi])))
                .collect();
            let starts_alone: Vec<bool> = starts
                .iter()
                .enumerate()
                .map(|(i, a)| !used[i] && start_alone(a))
                .collect();
            // (the notes whose lone ends are drawn without their sound)
            let mut quiet: Vec<EventId> = Vec::new();
            for (zi, ok) in &stops_alone {
                if *ok && unsounded(&stops[*zi]) {
                    quiet.push(stops[*zi].note);
                }
            }
            for (i, a) in starts.iter().enumerate() {
                if starts_alone[i] && unsounded(a) {
                    quiet.push(a.note);
                }
            }
            (stops_alone, starts_alone, quiet)
        };
        for n in &alone.2 {
            self.score.given.entry(*n).or_default().lone_ties_unsounded = true;
        }
        for (zi, ok) in alone.0 {
            let z = &stops[zi];
            if !ok {
                self.gap(z.part, z.when.bar, TIE_ONE_END);
                continue;
            }
            self.doubt_tie(z);
            let to = self.score.written_key(z.note, z.sounding);
            if let Kind::Pitches(ps) = &mut self.score.notes[z.note].kind {
                for p in ps.iter_mut().filter(|p| p.key() == to) {
                    p.tie_end = true;
                }
            }
        }
        for (i, a) in starts.iter().enumerate() {
            if !used[i] && !alone.1[i] {
                self.gap(a.part, a.when.bar, TIE_ONE_END);
            }
            if alone.1[i] {
                self.doubt_tie(a);
            }
            let from = self.score.written_key(a.note, a.sounding);
            if let Kind::Pitches(ps) = &mut self.score.notes[a.note].kind {
                for p in ps.iter_mut().filter(|p| p.key() == from) {
                    if alone.1[i] {
                        p.tie_open = true;
                        continue;
                    }
                    p.tie = true;
                    p.held |= held.contains(&(a.note, from));
                    p.respelt |= respelt.contains(&(a.note, from));
                    p.to_grace |= to_grace.contains(&(a.note, from));
                }
            }
        }
        self.push_spans(spans);
    }

    fn push_spans(&mut self, mut spans: Vec<SpanAt>) {
        spans.sort_by(|a, b| by_time(&a.0, &b.0));
        for (_, kind, start, end, given) in spans {
            if kind == SpanKind::Slur {
                if let (Some(a), Some(z)) = (start.note(), end.as_ref().and_then(Anchor::note)) {
                    self.score.notes[a].slur_starts += 1;
                    self.score.notes[z].slur_stops += 1;
                }
            }
            let id = match end {
                Some(end) => self.score.spans.push(kind, start, end),
                None => {
                    let id = self.score.spans.push(kind, start.clone(), start.clone());
                    self.score.spans.set_ends(id, start, None);
                    id
                }
            };
            if let Some(g) = given {
                self.score.given_spans.insert(id, g);
            }
        }
    }

    /// What the file drew for a slur, by its start's and its stop's notes.
    fn span_given_of(&self, s: &FEnd, e: &FEnd) -> Option<SpanGiven> {
        let mut found = self
            .span_given
            .iter()
            .filter(|g| (g.0 == s.end.when.seq && g.1) || (g.0 == e.end.when.seq && !g.1))
            .map(|g| g.2)
            .next()?;
        // (the chord's note each end is drawn on: the start's and the stop's own)
        let on = |seq: usize, start: bool| {
            self.span_given
                .iter()
                .filter(|g| g.0 == seq && g.1 == start)
                .map(|g| if start { g.2.pitch.0 } else { g.2.pitch.1 })
                .max()
                .unwrap_or(0)
        };
        found.pitch = (on(s.end.when.seq, true), on(e.end.when.seq, false));
        Some(found)
    }

    /// A tie's end said alone (`~:open`, `~:end`) doubted, unless a convention explains it
    /// ([`Foreign::tie_explained`]).
    fn doubt_tie(&mut self, t: &TieEnd) {
        if self.compiled || self.tie_explained(t) {
            return;
        }
        let what = Doubted::SpanEnd {
            kind: SpanLine::Tie,
            missing: if t.start {
                SpanSide::Stop
            } else {
                SpanSide::Start
            },
            how: ReadAs::Alone,
            on: Anchor::Pitch(t.note, self.score.written_key(t.note, t.sounding)),
        };
        let ty = if t.start { "start" } else { "stop" };
        let ranges = self.ranges_of(&Anchor::Note(t.note), t.when.seq);
        let doubt = Doubt {
            what,
            xml_line: None,
        };
        self.doubts.push(FDoubt {
            doubt,
            ranges,
            element: "tied",
            ty: Some(ty),
        });
    }

    /// Whether a tie's end alone is a convention of engraving, not a fault of the file: a tie
    /// across a seam of the playing order (a repeat, an ending, a jump, the piece's end), from
    /// the note that ends the bar before it or onto the note that starts the bar after it; or
    /// a tie left to ring (laissez vibrer), a start whose voice does not go on with its pitch
    /// (a rest, another pitch, or nothing after it). A start whose voice goes on with its pitch,
    /// and a stop with no seam before it, are not explained: the other end was likely dropped.
    fn tie_explained(&self, t: &TieEnd) -> bool {
        let bars = &self.score.bars;
        let b = t.when.bar;
        // (a seam at bar `b`'s end: a repeat back, an ending's last bar, a jump at its end, the
        // piece's end; or, at the next bar's start, a repeat from there, an ending, a sign)
        let seam_after = |b: usize| -> bool {
            let Some(f) = bars.get(b) else {
                return false;
            };
            let next = bars.get(b + 1);
            f.right == Some("repeat-end")
                || (f.ending.is_some() && next.is_none_or(|n| n.ending != f.ending))
                || f.jumps.iter().any(|j| !j.at_start())
                || next.is_none_or(|n| {
                    n.left == Some("repeat-start")
                        || (n.ending.is_some() && n.ending != f.ending)
                        || n.jumps.iter().any(|j| j.at_start())
                })
        };
        if t.start {
            if self.end_of(t).0 > b && seam_after(b) {
                return true;
            }
            // (left to ring: the voice does not go on with the pitch)
            match self.next_in_voice(t, b + 1) {
                None => true,
                Some((_, n)) => match &self.score.notes[n].kind {
                    Kind::Pitches(ps) => !ps
                        .iter()
                        .any(|p| self.score.sounding_key(n, p) == t.sounding),
                    _ => true,
                },
            }
        } else {
            b > 0 && t.when.at == Q::ZERO && seam_after(b - 1)
        }
    }

    /// Where a tie's stop stands, as [`Foreign::end_of`] has a note's end: its bar and place,
    /// the next bar's start for a grace note written at its voice's bar's end (after a note
    /// that fills the bar, which ends there).
    fn stop_at(&self, z: &TieEnd) -> (usize, Q) {
        let total = self.totals.get(&(z.part, z.when.bar, z.voice)).copied();
        if z.grace && Some(z.when.at) == total {
            (z.when.bar + 1, Q::ZERO)
        } else {
            (z.when.bar, z.when.at)
        }
    }

    /// Where a tie's note stops sounding: its bar, and its place there (the next bar's start
    /// where it ends its voice's bar).
    fn end_of(&self, a: &TieEnd) -> (usize, Q) {
        let ev = &self.score.notes[a.note];
        let end = a.when.at.add(ev.dur);
        let total = self.totals.get(&(a.part, a.when.bar, a.voice)).copied();
        if !a.grace && Some(end) == total {
            (a.when.bar + 1, Q::ZERO)
        } else {
            (a.when.bar, end)
        }
    }

    /// Whether `z` is the note the parser lands `a`'s tie on in another voice: the first of
    /// the part's other voices', by staff and voice, of its pitch that starts where it ends.
    fn first_beside(&self, a: &TieEnd, z: &TieEnd) -> bool {
        let end = self.end_of(a);
        let Some(m) = self.score.parts[a.part].measures.get(end.0) else {
            return false;
        };
        let first = m
            .voices
            .iter()
            .filter(|(vk, _)| **vk != a.voice)
            .flat_map(|(_, items)| items)
            .find_map(|it| match it {
                Item::Note(n) => {
                    let ev = &self.score.notes[*n];
                    let has = matches!(&ev.kind, Kind::Pitches(ps)
                        if ps.iter().any(|p| self.score.sounding_key(*n, p) == a.sounding));
                    (has && ev.grace.is_none() && ev.onset == end.1).then_some(*n)
                }
                Item::Dir(_) => None,
            });
        first.is_none_or(|n| n == z.note)
    }

    /// Whether the parser would land a plain tie (`~`) from `a` on `z`.
    fn lands_next(&self, a: &TieEnd, z: &TieEnd) -> bool {
        let end = self.end_of(a);
        let own = self.next_in_voice(a, z.when.bar.max(end.0));
        if z.voice != a.voice {
            // (onto another voice's note that starts where it ends, unless its own voice goes
            // on with the pitch first: the parser lands it there)
            let own_first = own.is_some_and(|(bar, n)| {
                bar <= end.0
                    && match &self.score.notes[n].kind {
                        Kind::Pitches(ps) => ps
                            .iter()
                            .any(|p| self.score.sounding_key(n, p) == a.sounding),
                        _ => false,
                    }
            });
            return z.when.bar == end.0 && z.when.at == end.1 && !own_first;
        }
        own.is_some_and(|(_, n)| n == z.note)
    }

    /// The next note of `a`'s voice after it, a grace note too, that is not time with nothing
    /// written, up to bar `last`.
    fn next_or_grace(&self, a: &TieEnd, last: usize) -> Option<EventId> {
        let &(_, bi, vk, ii) = self.notes_at.get(&a.note)?;
        for bar in bi..=last.min(self.score.bars.len().saturating_sub(1)) {
            let from = if bar == bi { ii + 1 } else { 0 };
            let Some(line) = self.score.parts[a.part].measures[bar].voices.get(&vk) else {
                continue;
            };
            for it in &line[from.min(line.len())..] {
                let Item::Note(n) = it else { continue };
                if self.score.notes[*n].kind == Kind::Space {
                    continue;
                }
                return Some(*n);
            }
        }
        None
    }

    /// Whether `a` is a grace note's tie that the parser lands on `z`: its voice's next note of
    /// its pitch (one not a grace note) is `z`.
    fn grace_lands(&self, a: &TieEnd, z: &TieEnd) -> bool {
        if !a.grace || a.voice != z.voice {
            return false;
        }
        let Some(&(_, bi, vk, ii)) = self.notes_at.get(&a.note) else {
            return false;
        };
        for bar in bi..=z.when.bar.min(self.score.bars.len().saturating_sub(1)) {
            let from = if bar == bi { ii + 1 } else { 0 };
            let Some(line) = self.score.parts[a.part].measures[bar].voices.get(&vk) else {
                continue;
            };
            for it in &line[from.min(line.len())..] {
                let Item::Note(n) = it else { continue };
                let ev = &self.score.notes[*n];
                if ev.grace.is_some() {
                    continue;
                }
                let has = match &ev.kind {
                    Kind::Pitches(ps) => ps
                        .iter()
                        .any(|p| self.score.sounding_key(*n, p) == a.sounding),
                    _ => false,
                };
                if has {
                    return *n == z.note;
                }
            }
        }
        false
    }

    /// The next note of `a`'s voice after it that is not a grace note nor time with nothing
    /// written, up to bar `last`: its bar and the note.
    fn next_in_voice(&self, a: &TieEnd, last: usize) -> Option<(usize, EventId)> {
        let &(_, bi, vk, ii) = self.notes_at.get(&a.note)?;
        for bar in bi..=last.min(self.score.bars.len().saturating_sub(1)) {
            let from = if bar == bi { ii + 1 } else { 0 };
            let Some(line) = self.score.parts[a.part].measures[bar].voices.get(&vk) else {
                continue;
            };
            for it in &line[from.min(line.len())..] {
                let Item::Note(n) = it else { continue };
                let ev = &self.score.notes[*n];
                if ev.grace.is_some() || ev.kind == Kind::Space {
                    continue;
                }
                return Some((bar, *n));
            }
        }
        None
    }

    /// Every measure that holds content the file gives as a hint and `.fmn` does not say yet,
    /// closed by its name (`unsaid_given`, `unsaid_mark`, `unsaid_measure`).
    fn close_unsaid(&mut self) {
        let mut notes: BTreeMap<EventId, (usize, usize)> = BTreeMap::new();
        let mut marks: BTreeMap<MarkId, (usize, usize)> = BTreeMap::new();
        for (pi, p) in self.score.parts.iter().enumerate() {
            for (bi, m) in p.measures.iter().enumerate() {
                for it in m.voices.values().flatten() {
                    match it {
                        Item::Note(n) => {
                            notes.insert(*n, (pi, bi));
                        }
                        Item::Dir(d) => {
                            marks.insert(d.id, (pi, bi));
                        }
                    }
                }
            }
        }
        let mut found: Vec<(usize, usize, &'static str)> = Vec::new();
        // (an artificial harmonic is a chord of two or three notes, each saying its part)
        for (n, &(pi, bi)) in &notes {
            let ev = &self.score.notes[*n];
            if !ev.articulations.iter().any(|a| a == "harmonic:artificial") {
                continue;
            }
            let count = match &ev.kind {
                Kind::Pitches(ps) => ps.len(),
                _ => 0,
            };
            let each = (1..count).all(|k| self.harmonics.contains(&(*n, k)));
            if !(2..=3).contains(&count) || !each {
                found.push((pi, bi, HARMONIC_CHORD));
            }
        }
        for (n, g) in &self.score.given {
            if let Some(&(pi, bi)) = notes.get(n) {
                found.extend(unsaid_given(g).into_iter().map(|w| (pi, bi, w)));
            }
        }
        for (id, g) in &self.score.given_marks {
            if let Some(&(pi, bi)) = marks.get(id) {
                found.extend(unsaid_mark(g).into_iter().map(|w| (pi, bi, w)));
            }
        }
        for (pi, p) in self.score.parts.iter().enumerate() {
            for (bi, m) in p.measures.iter().enumerate() {
                if let Some(g) = m.given.as_deref() {
                    found.extend(unsaid_measure(g).into_iter().map(|w| (pi, bi, w)));
                }
            }
        }
        for (pi, bi, what) in found {
            self.gap(pi, bi, what);
        }
    }

    /// The score derived; where deriving refuses a bar, its measures closed and its ottava
    /// lines dropped, and derived again.
    fn derive(&mut self) -> R<()> {
        for _ in 0..64 {
            let e = match derive::derive_all(&mut self.score) {
                Ok(()) => return Ok(()),
                Err(e) => e,
            };
            let what = format!("deriving: {e}");
            let bars: Vec<usize> = match e.bar {
                Some(n) => (0..self.score.bars.len())
                    .filter(|b| self.score.bars[*b].number == n)
                    .collect(),
                None => Vec::new(),
            };
            let bars = if bars.is_empty() {
                (0..self.score.bars.len()).collect()
            } else {
                bars
            };
            let mut dropped = false;
            for &bi in &bars {
                for pi in 0..self.score.parts.len() {
                    self.unreadable(pi, bi, what.clone());
                    for line in self.score.parts[pi].measures[bi].voices.values_mut() {
                        let before = line.len();
                        line.retain(|i| {
                            !matches!(
                                i,
                                Item::Dir(DirEv {
                                    kind: DirKind::Octave(_) | DirKind::OctaveVoice(_),
                                    ..
                                })
                            )
                        });
                        dropped |= line.len() != before;
                    }
                }
            }
            if !dropped {
                // (the spans dropped, as a last resort)
                if self.score.spans.is_empty() {
                    return fail_score(what);
                }
                self.score.spans = Spans::default();
                for ev in &mut self.score.notes {
                    ev.slur_starts = 0;
                    ev.slur_stops = 0;
                }
            }
        }
        fail_score("deriving: refused again and again")
    }

    /// The pitches as written: the file's are where they sound under an ottava line.
    fn written_pitches(&mut self) -> R<()> {
        if !self.ottava {
            return Ok(());
        }
        self.derive()?;
        for n in 0..self.score.notes.len() {
            let o = self.score.derived.get(n).map_or(0, |d| d.ottava);
            if o == 0 {
                continue;
            }
            if let Kind::Pitches(ps) = &mut self.score.notes[n].kind {
                for p in ps {
                    p.octave -= o;
                }
            }
        }
        Ok(())
    }

    /// The score derived, and what the file shows that deriving does not said: forced
    /// accidentals, then stems and beams given.
    fn differences(&mut self) -> R<()> {
        self.derive()?;
        let ids: Vec<EventId> = self.files.keys().copied().collect();
        let mut forced = false;
        for &n in &ids {
            let file = &self.files[&n];
            let der = &self.score.derived[n];
            if let Kind::Pitches(ps) = &mut self.score.notes[n].kind {
                for (k, p) in ps.iter_mut().enumerate() {
                    let shown = file.accidentals.get(k).copied().flatten();
                    let rule = der.accidentals.get(k).copied().flatten();
                    match (shown, rule) {
                        (None, _) => {}
                        (Some((_, _, true)), _) => {
                            (p.force, p.bracket) = (Some(true), true);
                            forced = true;
                        }
                        (Some((_, true, false)), Some((_, false)) | None) => {
                            p.force = Some(true);
                            forced = true;
                        }
                        (Some((_, false, false)), None) => {
                            p.force = Some(false);
                            forced = true;
                        }
                        (Some(_), Some(_)) => {}
                    }
                }
            }
        }
        if forced {
            self.derive()?;
        }
        // an accidental the rules show and the file leaves out: said left out (`-acc:none`),
        // as MuseScore leaves one out after a courtesy accidental on a tied-over note (counted
        // for the rest of its bar), or on one of two notes of a pitch at once
        let mut hidden = false;
        for &n in &ids {
            let file = &self.files[&n];
            let der = &self.score.derived[n];
            let Kind::Pitches(ps) = &mut self.score.notes[n].kind else {
                continue;
            };
            for (k, p) in ps.iter_mut().enumerate() {
                let shown = file.accidentals.get(k).copied().flatten();
                let rule = der.accidentals.get(k).copied().flatten();
                if shown.is_none() && rule.is_some() {
                    p.drawn.accidental_hidden = true;
                    hidden = true;
                }
            }
        }
        if hidden {
            self.derive()?;
        }
        for &n in &ids {
            let file = &self.files[&n];
            let der = &self.score.derived[n];
            let ev = &self.score.notes[n];
            if ev.kind == Kind::Space {
                continue;
            }
            let pitched = matches!(ev.kind, Kind::Pitches(_));
            let stem = file.stem.filter(|s| pitched && Some(s.name()) != der.stem);
            let beams = (file.beams != der.beams).then(|| file.beams.clone());
            let syllabic: Vec<(u32, Option<&'static str>)> = file
                .syllabic
                .iter()
                .filter(|(v, s)| *s != Some(der.syllabic.get(v).copied().unwrap_or("single")))
                .copied()
                .collect();
            if stem.is_some() || beams.is_some() || !syllabic.is_empty() {
                let g = self.score.given.entry(n).or_default();
                g.stem = stem;
                g.beams = beams;
                g.syllabic = syllabic;
            }
        }
        // (a given with nothing in it is none)
        self.score.given.retain(|_, g| {
            let empty_list = |v: &Vec<Option<String>>| v.iter().all(Option::is_none);
            !(g.stem.is_none()
                && g.beams.is_none()
                && empty_list(&g.ids)
                && g.voice.is_none()
                && g.rest_at.is_none()
                && g.tuplets.is_empty()
                && g.sides.is_empty()
                && g.fermata.is_none()
                && g.breath.is_none()
                && g.caesura.is_none()
                && empty_list(&g.instruments)
                && g.dynamics.is_none()
                && g.end_dynamics.is_none()
                && g.naturals.iter().all(Option::is_none)
                && g.hidden_lyrics.is_empty()
                && g.lyric_numbers.is_empty()
                && g.lyrics_on_grace.is_empty()
                && g.grace.is_none()
                && !g.grace_cue
                && !g.type_unwritten
                && !g.forward
                && g.time_modification.is_none()
                && g.syllabic.is_empty()
                && g.apostrophes.is_empty()
                && g.extends.is_empty()
                && g.cents.iter().all(Option::is_none)
                && g.blanks.is_empty()
                && g.empty_texts.is_empty()
                && !g.lone_ties_unsounded
                && g.slur_continues.is_empty()
                && g.symbols_articulated.is_empty()
                && !g.notations_hidden
                && !g.rest_hidden
                && g.duration.is_none()
                && !g.duration_unwritten)
        });
        Ok(())
    }
}

/// A `<swing>` as the player reads it: straight, or `first`:`second` of eighths or 16ths;
/// `None` when it gives neither.
/// The jump a direction's `<sound>` plays: a D.S. or a D.C. al Coda or al Fine by what its
/// words say (their markup left out, in any case: `<b>Da Capo al Fine.</b>`).
/// A bar's times said as [`scoped`] says them, but the score's is the one whose length the
/// file's bar has (`said`: its backups, its whole bar's rests, its voices with a rest
/// stretched), where the staves are in times of different lengths: MuseScore writes a part in
/// a time of its own with its notes at their values and the rest by the score's bar. Where
/// nothing says, the commonest.
/// Whether every voice of measure `xm`, in a part whose own bar is `own` where the score's is
/// `score`, fills its own bar exactly by its values (its notes', its rests', a whole bar's rest
/// the bar, a `<forward>` by the score's bar scaled to its own), where some notes' durations are
/// not their values and each such is MuseScore's slip under a local time: a tuplet's note
/// written at its value times the tuplet's actual notes (a duplet's 32nd at twice it, a
/// triplet's eighth at three times). `div` is the divisions in force at its start.
/// Whether measure `xm`, of a part in a time of its own whose bar is `own`, moves by its
/// `<backup>`s and `<forward>`s by value, as the compiler writes them (and not by the score's
/// bar, as MuseScore does): it has one, and so read, each voice ends its own bar exactly where
/// the file goes back and at the measure's end, and no backup goes before the measure's start.
/// `div` is the divisions in force at its start.
fn moves_by_value(xm: &xml::XMeasure, own: Q, mut div: i64) -> bool {
    let mut t = Q::ZERO;
    let mut moved = false;
    for it in &xm.items {
        match &it.what {
            What::Attributes(a) => {
                if let Some(d) = a.divisions.filter(|d| *d > 0) {
                    div = d;
                }
            }
            What::Note(n) if !n.chord && n.grace.is_none() => {
                let Some(d) = n.duration else {
                    return false;
                };
                t = t.add(d.mul(Q::new(1, div.max(1))));
            }
            What::Backup(d) => {
                if t != own {
                    return false;
                }
                moved = true;
                t = sub(t, d.mul(Q::new(1, div.max(1))));
                if t.lt(Q::ZERO) {
                    return false;
                }
            }
            What::Forward(fw) => {
                moved = true;
                t = t.add(fw.duration.mul(Q::new(1, div.max(1))));
            }
            _ => {}
        }
    }
    moved && t == own
}

/// A time `.fmn` can say whose bar the arithmetic can take: at most [`BEATS`] beats of a
/// type of at most [`BEAT_TYPE`] (or none, senza misura).
fn time_fit(t: &xml::Time) -> Option<Time> {
    time_of(t).filter(|t| {
        (t.beats == 0 && t.beat_type == 0)
            || ((1..=BEATS).contains(&t.beats) && (1..=BEAT_TYPE).contains(&t.beat_type))
    })
}
const BEATS: u32 = 255;
const BEAT_TYPE: u32 = 128;

/// The longest a measure may be, in quarters, and the finest its lengths may be (the least
/// denominator of all of them, in quarters): a measure past either is closed unread. No score
/// comes near either (the catalogue's longest bar is some tens of quarters, its finest lengths
/// 1/480 of one); within them the exact arithmetic of a measure's times stays in range.
const LONGEST: i128 = 1 << 12;
const FINEST: i128 = 1 << 24;
/// The most items a part's measure may have (notes, backups, directions and each mark of a
/// direction, ...), and the most bytes: the catalogue's fullest has some 140 items in 47 KB,
/// and writing a measure anew takes time growing faster than its items (a direction of 5,000
/// dynamics took seconds).
const FULLEST: usize = 1 << 10;
const LARGEST_MEASURE: usize = 1 << 18;

/// Why measure `m` cannot be read where its lengths are past [`LONGEST`] or [`FINEST`], in the
/// divisions `div` in force at its start (left as those in force at its end).
fn unfit(m: &xml::XMeasure, div: &mut i64) -> Option<String> {
    fn gcd(a: i128, b: i128) -> i128 {
        if b == 0 {
            a.abs()
        } else {
            gcd(b, a % b)
        }
    }
    let items: usize = m
        .items
        .iter()
        .map(|it| match &it.what {
            What::Direction(d) => d.types.iter().flatten().fold(1, |n, k| {
                n + match k {
                    xml::DirMark::Dynamics(v) => v.len().max(1),
                    _ => 1,
                }
            }),
            _ => 1,
        })
        .sum();
    if items > FULLEST {
        return Some(format!("a measure of more than {FULLEST} notes and marks"));
    }
    let mut den: i128 = 1;
    let mut fine = |q: Q| -> bool {
        let d = i128::from(q.d());
        den = den / gcd(den, d).max(1) * d;
        den <= FINEST
    };
    let long = |q: Q| i128::from(q.n()).abs() > LONGEST * i128::from(q.d());
    // (where the voices' cursor goes, roughly: only its reach is bounded)
    let (mut t, mut reach) = (0f64, 0f64);
    for it in &m.items {
        let length = |d: Q, div: i64| Q::new(d.n(), d.d().saturating_mul(div.max(1)));
        let len = match &it.what {
            What::Attributes(a) => {
                if let Some(d) = a.divisions {
                    *div = d;
                }
                continue;
            }
            What::Note(n) => {
                if let Some(k) = n.kind.as_ref().filter(|k| base_of(k.value) != 0) {
                    let mut v = written(base_of(k.value), n.dots);
                    if let Some(tm) = &n.time_modification {
                        v = v.mul(Q::new(tm.normal as i64, tm.actual.max(1) as i64));
                    }
                    if !fine(v) {
                        return Some("a note's value too fine to read".into());
                    }
                }
                let Some(d) = n.duration else { continue };
                let l = length(d, *div);
                if !n.chord && n.grace.is_none() {
                    t += l.n() as f64 / l.d() as f64;
                }
                l
            }
            What::Forward(fw) => {
                let l = length(fw.duration, *div);
                t += l.n() as f64 / l.d() as f64;
                l
            }
            What::Backup(d) => {
                let l = length(*d, *div);
                t -= l.n() as f64 / l.d() as f64;
                l
            }
            _ => continue,
        };
        reach = reach.max(t);
        if long(len) || reach > LONGEST as f64 {
            return Some(format!("a measure longer than {LONGEST} quarters"));
        }
        if !fine(len) {
            return Some("a length too fine to read".into());
        }
    }
    None
}

fn values_fill(xm: &xml::XMeasure, own: Q, score: Q, mut div: i64) -> bool {
    let mut sums: BTreeMap<Option<String>, Q> = BTreeMap::new();
    let mut other = false;
    for it in &xm.items {
        match &it.what {
            What::Attributes(a) => {
                if let Some(d) = a.divisions.filter(|d| *d > 0) {
                    div = d;
                }
            }
            What::Forward(fw) => {
                let d = (fw.duration.mul(Q::new(1, div.max(1))))
                    .mul(own)
                    .mul(Q::new(score.d(), score.n()));
                let sum = sums.entry(fw.voice.clone()).or_insert(Q::ZERO);
                *sum = sum.add(d);
            }
            What::Note(n) if !n.chord && n.grace.is_none() => {
                let rest = matches!(n.sound, xml::Sounding::Rest { .. });
                let whole = matches!(
                    n.sound,
                    xml::Sounding::Rest {
                        measure: Some(true),
                        ..
                    }
                );
                let want = match &n.kind {
                    _ if whole => own,
                    Some(k) if base_of(k.value) != 0 => {
                        let mut w = written(base_of(k.value), n.dots);
                        if let Some(tm) = &n.time_modification {
                            w = w.mul(Q::new(tm.normal.max(1) as i64, tm.actual.max(1) as i64));
                        }
                        w
                    }
                    _ => return false,
                };
                // (each such note at its value times its tuplet's actual notes: the ratio's
                // division left out)
                let d = n.duration.map(|d| d.mul(Q::new(1, div.max(1))));
                if !rest && d != Some(want) {
                    let actual = n
                        .time_modification
                        .as_ref()
                        .map_or(1, |tm| tm.actual.max(1));
                    if actual == 1 || d != Some(want.mul(Q::new(actual as i64, 1))) {
                        return false;
                    }
                    other = true;
                }
                let sum = sums.entry(n.voice.clone()).or_insert(Q::ZERO);
                *sum = sum.add(want);
            }
            _ => {}
        }
    }
    other && !sums.is_empty() && sums.values().all(|s| *s == own)
}

fn scoped_time(stated: &Stated<Time>, said: &[Q]) -> (Option<Time>, Vec<(Scope, Time)>) {
    let (score, own) = scoped(stated);
    let Some(score) = score else {
        return (None, own);
    };
    let all: Vec<&Time> = stated
        .iter()
        .flat_map(|(_, v)| v.iter())
        .filter_map(Option::as_ref)
        .collect();
    let count = |t: &Time| said.iter().filter(|l| **l == t.length()).count();
    let best = all.iter().map(|t| count(t)).max().unwrap_or(0);
    if best == 0 || count(&score) == best {
        return (Some(score), own);
    }
    let likely: Vec<&Time> = all.iter().copied().filter(|t| count(t) == best).collect();
    let Some(score) = commonest(&likely) else {
        return (Some(score), own);
    };
    let mut own = Vec::new();
    for (id, v) in stated {
        let differs: Vec<(u8, &Time)> = v
            .iter()
            .enumerate()
            .filter_map(|(i, x)| x.as_ref().map(|x| (i as u8 + 1, x)))
            .filter(|(_, x)| **x != score)
            .collect();
        if differs.is_empty() {
            continue;
        }
        if v.iter().all(|x| x.is_some() && *x == v[0]) {
            own.push((Scope::Part(id.clone()), *differs[0].1));
        } else {
            for (st, x) in differs {
                own.push((Scope::Staff(id.clone(), st), *x));
            }
        }
    }
    (Some(score), own)
}

fn jump_meant(s: &crate::musicxml::xml::Sound, words: Option<&str>) -> Option<Jump> {
    let mut plain = String::new();
    let mut inside = false;
    for c in words.unwrap_or("").chars() {
        match c {
            '<' => inside = true,
            '>' => inside = false,
            c if !inside => plain.extend(c.to_lowercase()),
            _ => {}
        }
    }
    let al = if plain.contains("al coda") {
        " al Coda"
    } else if plain.contains("al fine") {
        " al Fine"
    } else {
        ""
    };
    Some(if s.segno.is_some() {
        Jump::Segno
    } else if s.coda.is_some() {
        Jump::Coda
    } else if s.tocoda.is_some() {
        Jump::ToCoda
    } else if s.fine.is_some() {
        Jump::Fine
    } else if s.dalsegno.is_some() {
        Jump::DalSegno(al)
    } else if s.dacapo.is_some() {
        Jump::DaCapo(al)
    } else {
        return None;
    })
}

fn swing_given(w: &crate::musicxml::xml::Swing) -> Option<SoundGiven> {
    use crate::model::{Swing, SwingUnit};
    if w.straight {
        return Some(SoundGiven::Swing(None));
    }
    let (first, second) = (w.first?, w.second?);
    let unit = match w.kind {
        Some("16th") => SwingUnit::Sixteenth,
        _ => SwingUnit::Eighth,
    };
    Some(SoundGiven::Swing(Some(Swing {
        first,
        second,
        unit,
    })))
}

/// What of a note's hint is content `.fmn` does not say yet, by the name it closes its measure
/// with (a quarter-tone is closed as it is read).
fn unsaid_given(g: &Given) -> Vec<&'static str> {
    let mut v = Vec::new();
    if g.breath.is_some_and(|b| b != BreathShape::Comma) {
        v.push(BREATH_SHAPE);
    }
    if g.caesura.is_some_and(|c| c != CaesuraShape::Normal) {
        v.push(CAESURA_SHAPE);
    }
    if !g.hidden_lyrics.is_empty() {
        v.push(LYRIC_HIDDEN);
    }
    if g.dynamics.is_some() || g.end_dynamics.is_some() {
        v.push(NOTE_LOUDNESS);
    }
    if g.grace.is_some() {
        v.push(GRACE_TIMING);
    }
    if g.notations_hidden {
        v.push(MARKS_UNPRINTED);
    }
    if g.lone_ties_unsounded {
        v.push(TIE_UNSOUNDED);
    }
    if g.duration.is_some() {
        v.push(DURATION_WRITTEN);
    }
    v
}

/// What of a mark's hint is content `.fmn` does not say yet (an offset that moves the drawing
/// alone is drawing). (A dynamic's `<sound dynamics>` is said: `\mf:72`, or derived.)
fn unsaid_mark(g: &MarkGiven) -> Vec<&'static str> {
    let mut v = Vec::new();
    if g.niente {
        v.push(NIENTE);
    }
    if g.sound_tempo.is_some() {
        v.push(SOUND_TEMPO);
    }
    if g.tempo_unsounded {
        v.push(TEMPO_UNSOUNDED);
    }
    if g.offset.is_some_and(|o| o.1) {
        v.push(OFFSET_SOUNDED);
    }
    v
}

/// What of a measure's hint is content `.fmn` does not say yet.
fn unsaid_measure(g: &MeasureGiven) -> Vec<&'static str> {
    let mut v = Vec::new();
    if !g.sounds.is_empty() {
        v.push(SOUNDS_UNPRINTED);
    }
    if g.repeat_times.is_some() || g.repeat_times_unsaid {
        v.push(REPEAT_TIMES);
    }
    v
}

// ---- what `.fmn` says that is said once the score is whole: its closed measures known, its
// lines made, every part's measure of a bar read ----

/// What a barline inside the bar that `.fmn` cannot place closes its measure with.
pub(crate) const MIDDLE_BARLINE_UNPLACED: &str = "barline inside the bar where no note ends";

/// What a rest not printed whose marks `.fmn` does not say closes its measure with.
pub(crate) const HIDDEN_REST_UNSAID: &str = "rest not printed whose marks are not said";

/// `said` said in `score`, in this order (each closing a measure the next passes over):
/// blanks, barlines inside the bar, rests not printed, brackets, fretboards, endings.
fn say(score: &mut Score, said: Said) {
    for (n, verse, blanks) in said.blanks {
        if let Some(l) = score
            .notes
            .get_mut(n)
            .and_then(|ev| ev.lyrics.get_mut(&verse))
        {
            l.text.extend(blanks.iter().map(|b| b.glyph()));
        }
    }
    say_middle_barlines(score, said.middle);
    say_hidden_rests(score, said.rests_hidden);
    say_brackets(score, said.brackets);
    say_fretboards(score, said.fretboards);
    say_endings(score, said.endings);
}

/// Part `pi`'s measure of bar `bi` closed for a gap `what`, where it is open.
fn close_gap(score: &mut Score, pi: usize, bi: usize, what: &'static str) {
    if score.closed(pi, bi).is_none() {
        let why = Closed {
            why: Why::Gap,
            what: what.to_owned(),
            at: None,
        };
        score.close(pi, bi, why);
    }
}

/// Where each mark is: (part, bar), by its id.
fn mark_places(score: &Score) -> BTreeMap<MarkId, (usize, usize)> {
    let mut at = BTreeMap::new();
    for (pi, p) in score.parts.iter().enumerate() {
        for (bi, m) in p.measures.iter().enumerate() {
            for it in m.voices.values().flatten() {
                if let Item::Dir(d) = it {
                    at.insert(d.id, (pi, bi));
                }
            }
        }
    }
    at
}

/// A rest not printed that carries a mark: `-hidden`, first of its marks. One whose marks are
/// none that `.fmn` says closes its measure.
fn say_hidden_rests(score: &mut Score, rests: Vec<EventId>) {
    let at = said_places(score);
    for n in rests {
        let Some(&(pi, bi)) = at.get(&n) else {
            continue;
        };
        if score.closed(pi, bi).is_some() {
            continue;
        }
        let ev = &score.notes[n];
        let slurred = score.spans.on_note(n).iter().any(|id| {
            score
                .spans
                .get(*id)
                .is_some_and(|s| s.kind == SpanKind::Slur)
        });
        let rest = matches!(ev.kind, Kind::Rest | Kind::BarRest);
        if !rest || !(crate::fmn::parse::hidden_carries(ev) || slurred) {
            let why = Closed {
                why: Why::Gap,
                what: HIDDEN_REST_UNSAID.to_owned(),
                at: Some((ev.onset, 1)),
            };
            score.close(pi, bi, why);
            continue;
        }
        score.notes[n].articulations.insert(0, "hidden".to_owned());
    }
}

/// Where each said note is: (part, bar), by its id.
fn said_places(score: &Score) -> BTreeMap<EventId, (usize, usize)> {
    let mut at = BTreeMap::new();
    for (pi, p) in score.parts.iter().enumerate() {
        for (bi, m) in p.measures.iter().enumerate() {
            for items in m.voices.values() {
                for it in items {
                    if let Item::Note(n) = it {
                        at.insert(*n, (pi, bi));
                    }
                }
            }
        }
    }
    at
}

/// A line of dashes drawn as a bracket: `--:solid:down` on its words and `\--:down` at its end
/// (`Score::brackets`). One that `.fmn` does not say (no line end, or of a kind it has no
/// word for) closes its measure, a hint; one on a mark no longer a line of dashes's stays a
/// hint, on no measure.
fn say_brackets(score: &mut Score, brackets: Vec<(MarkId, BracketDrawn)>) {
    let at = mark_places(score);
    let mut dashes = std::collections::BTreeSet::new();
    for p in &score.parts {
        for m in &p.measures {
            for it in m.voices.values().flatten() {
                if let Item::Dir(d) = it {
                    if matches!(
                        d.kind,
                        DirKind::Words { dashes: true, .. } | DirKind::DashesStop
                    ) {
                        dashes.insert(d.id);
                    }
                }
            }
        }
    }
    for (id, b) in brackets {
        if dashes.contains(&id) && crate::fmn::parse::bracket_said(&b).is_some() {
            score.brackets.insert(id, b);
            continue;
        }
        score.given_marks.entry(id).or_default().bracket = Some(b);
        if let Some(&(pi, bi)) = at.get(&id).filter(|_| dashes.contains(&id)) {
            close_gap(score, pi, bi, BRACKET_UNSAID);
        }
    }
}

/// A chord symbol's fretboard diagram: `\frame:6x5:3,2,0,0,0,3` after it (`Score::fretboards`),
/// where `.fmn` says it (its strings in order, from the lowest); else a hint, its measure
/// closed.
fn say_fretboards(score: &mut Score, frames: Vec<(MarkId, Fretboard)>) {
    let at = mark_places(score);
    for (id, f) in frames {
        if crate::fmn::parse::fretboard_said(&f).is_some() {
            score.fretboards.insert(id, f);
            continue;
        }
        score.given_marks.entry(id).or_default().frame = Some(f);
        if let Some(&(pi, bi)) = at.get(&id) {
            close_gap(score, pi, bi, FRETBOARD_UNSAID);
        }
    }
}

/// How an ending is drawn: said on the bar (`ending 1 "1.-3." hidden open over=V`), where every
/// part that draws its bracket there draws it alike. What they do not draw alike, or in a bar
/// with a measure closed, stays each part's hint, its measure closed; so does an ending left
/// open at its end (drawn over no part).
fn say_endings(score: &mut Score, mut drawn_as: BTreeMap<(usize, usize), EndingDrawn>) {
    let parts = score.parts.len();
    for bi in 0..score.bars.len() {
        let Some(here) = score.bars[bi].ending.clone() else {
            continue;
        };
        if (0..parts).any(|pi| score.closed(pi, bi).is_some()) {
            continue;
        }
        let again = |b: usize| score.bars.get(b).is_some_and(|f| f.ending_again);
        let starts = bi == 0 || score.bars[bi - 1].ending.as_ref() != Some(&here) || again(bi);
        let ends = score
            .bars
            .get(bi + 1)
            .is_none_or(|n| n.ending.as_ref() != Some(&here))
            || again(bi + 1);
        let gs: Vec<EndingDrawn> = (0..parts)
            .map(|pi| drawn_as.get(&(pi, bi)).cloned().unwrap_or_default())
            .collect();
        let drawn: Vec<usize> = (0..parts).filter(|pi| !gs[*pi].none).collect();
        let marks = starts || ends;
        // the parts drawn over
        let over = if !marks || drawn.len() == parts {
            Some(None)
        } else if drawn.is_empty() {
            // (drawn over no part: an ending left open, the file's)
            None
        } else {
            let ids = drawn.iter().map(|pi| score.parts[*pi].id.clone()).collect();
            Some(Some(ids))
        };
        let Some(over) = over else {
            for pi in 0..parts {
                close_gap(score, pi, bi, ENDING_LEFT_OPEN);
            }
            continue;
        };
        // what every part drawing it draws alike
        let alike = |f: &dyn Fn(&EndingDrawn) -> String| {
            drawn.windows(2).all(|w| f(&gs[w[0]]) == f(&gs[w[1]]))
        };
        let text = alike(&|g| format!("{:?}", g.text));
        let hidden = alike(&|g| format!("{:?}", g.hidden));
        let hook = alike(&|g| format!("{:?}", g.hook));
        let first = drawn.first().map(|pi| gs[*pi].clone()).unwrap_or_default();
        let f = &mut score.bars[bi];
        f.ending_over = over;
        // (where a part draws it)
        let drawing = !drawn.is_empty();
        if text && starts && drawing {
            f.ending_text = first.text.clone();
        }
        if hidden && marks && drawing {
            f.ending_hidden = first.hidden;
        }
        if hook && ends && drawing {
            f.ending_hook = first.hook;
        }
        for pi in 0..parts {
            let Some(g) = drawn_as.get_mut(&(pi, bi)) else {
                continue;
            };
            g.none = false;
            if text {
                g.text = None;
            }
            if hidden {
                g.hidden = false;
            }
            if hook {
                g.hook = None;
            }
        }
    }
    // (what is not said: each part's hint)
    for ((pi, bi), e) in drawn_as {
        if e == EndingDrawn::default() {
            continue;
        }
        close_gap(score, pi, bi, ENDING_PARTS);
        let m = &mut score.parts[pi].measures[bi];
        let g = m.given.get_or_insert_with(Default::default);
        g.ending_none = e.none;
        g.ending_text = e.text;
        g.ending_hidden = e.hidden;
        g.ending_hook = e.hook;
    }
}

/// A barline drawn inside the bar: a `\barline:STYLE` in the line of its staff's first voice
/// where a note ends at it, after that note. One where no said line's note ends at it closes
/// its measure.
fn say_middle_barlines(score: &mut Score, mut middle: Vec<Middle>) {
    middle.sort_by_key(|m| (m.0, m.1));
    for (pi, bi, wanted) in middle {
        if score.closed(pi, bi).is_some() {
            // (its bytes are the file's)
            let m = &mut score.parts[pi].measures[bi];
            m.given.get_or_insert_with(Default::default).middle_barlines = wanted;
            continue;
        }
        // where each goes: (the said line, the index after its note)
        let mut places: Vec<((u8, u8), usize, &'static str)> = Vec::new();
        let mut unplaced = None;
        for (q, staff, style) in &wanted {
            match middle_place(score, pi, bi, *q, *staff, &places) {
                Some((vk, at)) => places.push((vk, at, style)),
                None => {
                    unplaced = Some((*q, *staff));
                    break;
                }
            }
        }
        if let Some(at) = unplaced {
            let why = Closed {
                why: Why::Gap,
                what: MIDDLE_BARLINE_UNPLACED.to_owned(),
                at: Some(at),
            };
            score.close(pi, bi, why);
            let m = &mut score.parts[pi].measures[bi];
            m.given.get_or_insert_with(Default::default).middle_barlines = wanted;
            continue;
        }
        // (each put in, the later places in a line first, so an index stays right)
        places.sort_by_key(|p| std::cmp::Reverse((p.0, p.1)));
        for (vk, at, style) in places {
            let pos = line_q_at(score, pi, bi, vk, at);
            let id = score.new_mark_id();
            let line = score.parts[pi].measures[bi]
                .voices
                .get_mut(&vk)
                .expect("found");
            line.insert(
                at,
                Item::Dir(DirEv {
                    kind: DirKind::Barline(style),
                    at: pos,
                    id,
                }),
            );
        }
    }
}

/// Where the writer wrote a barline inside the bar at `q` on `staff`: after the first note of
/// the staff's lines (by voice, as placed) that ends there and is no grace note. `None` where
/// that is no said line's, or no note ends there; one already taken is passed over.
fn middle_place(
    score: &Score,
    pi: usize,
    bi: usize,
    q: Q,
    staff: u8,
    taken: &[((u8, u8), usize, &'static str)],
) -> Option<((u8, u8), usize)> {
    let p = &score.parts[pi];
    for (vk, items) in p.voices_placed(bi) {
        if vk.1 != staff {
            continue;
        }
        let mut pos = Q::ZERO;
        for (k, it) in items.iter().enumerate() {
            let Item::Note(n) = it else {
                continue;
            };
            let ev = &score.notes[*n];
            pos = pos + ev.dur;
            if pos == q && ev.grace.is_none() {
                let key = (vk.1, vk.2);
                if taken.iter().any(|t| t.0 == key && t.1 == k + 1) {
                    continue;
                }
                let said = p.measures[bi].voices.contains_key(&key);
                return said.then_some((key, k + 1));
            }
        }
    }
    None
}

/// Where in its bar a line's item `at` stands (the notes before it).
fn line_q_at(score: &Score, pi: usize, bi: usize, vk: (u8, u8), at: usize) -> Q {
    let line = &score.parts[pi].measures[bi].voices[&vk];
    line[..at]
        .iter()
        .filter_map(|i| match i {
            Item::Note(n) => Some(score.notes[*n].dur),
            Item::Dir(_) => None,
        })
        .fold(Q::ZERO, |a, d| a + d)
}

#[cfg(test)]
#[path = "doubt_tests.rs"]
mod doubt_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Why;
    use crate::musicxml::splice;

    /// A one-part file of 4/4 bars, each measure's body as given (MuseScore's way: divisions 2).
    fn file(measures: &[&str]) -> String {
        file_parts(&[measures])
    }

    fn file_parts(parts: &[&[&str]]) -> String {
        let mut x = String::from(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<score-partwise version=\"4.0\">\n<part-list>\n",
        );
        for pi in 0..parts.len() {
            x.push_str(&format!(
                "<score-part id=\"P{}\"><part-name>Part {}</part-name></score-part>\n",
                pi + 1,
                pi + 1
            ));
        }
        x.push_str("</part-list>\n");
        for (pi, ms) in parts.iter().enumerate() {
            x.push_str(&format!("<part id=\"P{}\">\n", pi + 1));
            for (bi, m) in ms.iter().enumerate() {
                x.push_str(&format!("<measure number=\"{}\">\n", bi + 1));
                if bi == 0 {
                    x.push_str("<attributes><divisions>2</divisions><key><fifths>0</fifths></key><time><beats>4</beats><beat-type>4</beat-type></time><clef><sign>G</sign><line>2</line></clef></attributes>\n");
                }
                x.push_str(m);
                x.push_str("\n</measure>\n");
            }
            x.push_str("</part>\n");
        }
        x.push_str("</score-partwise>\n");
        x
    }

    fn note(step: char, octave: i8, dur: u32, kind: &str, more: &str) -> String {
        format!("<note><pitch><step>{step}</step><octave>{octave}</octave></pitch><duration>{dur}</duration><voice>1</voice><type>{kind}</type>{more}</note>")
    }

    fn sharp(n: String) -> String {
        n.replace("<octave>", "<alter>1</alter><octave>")
    }

    fn whole(step: char) -> String {
        note(step, 4, 8, "whole", "")
    }

    /// Read, every measure checked as the judge does: the score and why each measure is closed.
    /// `x` read, its measures closed for `what` alone (content `.fmn` does not say yet), then
    /// opened again: what the model holds of them, and how the writer writes it, still tested.
    fn read_closed_for(x: &str, what: &str) -> Score {
        let (mut s, c) = read_checked(x);
        assert!(!c.is_empty() && c.iter().all(|c| c.3 == what), "{c:?}");
        for p in &mut s.parts {
            for m in &mut p.measures {
                m.closed = None;
            }
        }
        s
    }

    fn read_checked(x: &str) -> (Score, Vec<(usize, usize, Why, String)>) {
        let mut s = read(x).expect("read");
        for pi in 0..s.parts.len() {
            for bi in 0..s.bars.len() {
                let _ = splice::check_measure(&mut s, pi, bi);
            }
        }
        let c = s
            .gaps()
            .into_iter()
            .map(|(p, b, c)| (p, b, c.why, c.what.clone()))
            .collect();
        (s, c)
    }

    #[test]
    fn a_plain_foreign_file_is_read_open_and_written_back_byte_for_byte() {
        let x = file(&[&whole('C'), &whole('D')]);
        assert!(super::super::read_strict(&x).is_err());
        let (s, c) = read_checked(&x);
        assert!(c.is_empty(), "{c:?}");
        assert_eq!(splice::write(&s).unwrap(), x);
    }

    #[test]
    fn text_that_is_not_partwise_fails() {
        assert!(read("<score-timewise/>").is_err());
    }

    #[test]
    fn a_part_with_fewer_measures_is_read_its_missing_ones_closed() {
        let x = file_parts(&[&[&whole('C'), &whole('D')], &[&whole('E')]]);
        let (mut s, closed) = read_checked(&x);
        assert_eq!(s.bars.len(), 2);
        assert_eq!(
            closed,
            vec![(1, 1, Why::Gap, PART_SHORTER.to_owned())],
            "{closed:?}"
        );
        assert_eq!(splice::write(&s).unwrap(), x);
        s.set_anew(0, 1);
        s.set_anew(1, 0);
        assert!(splice::write(&s).is_ok());
        // (the other way round: the first part the shorter)
        let y = file_parts(&[&[&whole('E')], &[&whole('C'), &whole('D')]]);
        let (s, closed) = read_checked(&y);
        assert_eq!(closed, vec![(0, 1, Why::Gap, PART_SHORTER.to_owned())]);
        assert_eq!(splice::write(&s).unwrap(), y);
    }

    #[test]
    fn a_gap_closes_its_measure_by_name_and_keeps_its_bytes() {
        // (a bar's start drawn invisible: .fmn says a style at a bar's end only)
        let bar = format!(
            "<barline location=\"left\"><bar-style>none</bar-style></barline>{}",
            whole('C')
        );
        let x = file(&[&bar, &whole('D')]);
        let (s, c) = read_checked(&x);
        assert_eq!(c, vec![(0, 0, Why::Gap, INVISIBLE_BARLINE.to_owned())]);
        assert_eq!(splice::write(&s).unwrap(), x);
    }

    #[test]
    fn words_in_a_dynamic_are_said_beside_it() {
        let d = "<direction placement=\"below\"><direction-type><dynamics><other-dynamics>più </other-dynamics><f/></dynamics></direction-type></direction>";
        let x = file(&[&format!("{d}{}", whole('C'))]);
        let (s, c) = read_checked(&x);
        assert!(c.is_empty(), "{c:?}");
        let (text, _) = printed_again(&s);
        assert!(text.contains("\\dyn:\"più \" \\f"), "{text}");
    }

    #[test]
    fn a_curly_apostrophe_in_a_syllable_is_said_in_its_text() {
        let ly =
            "<lyric number=\"1\"><syllabic>single</syllabic><text>e\u{2019}er o'er</text></lyric>";
        let x = file(&[&note('C', 4, 8, "whole", ly)]);
        let (s, c) = read_checked(&x);
        assert!(c.is_empty(), "{c:?}");
        assert_eq!(s.notes[0].lyrics[&1].text, "e\u{2019}er o'er");
        assert!(!s.given.contains_key(&0), "{:?}", s.given);
        let (text, again) = printed_again(&s);
        assert_eq!(again.notes[0].lyrics[&1].text, "e\u{2019}er o'er", "{text}");
    }

    #[test]
    fn an_extender_over_tied_notes_only_is_said_on_its_syllable() {
        let ly = "<lyric number=\"1\"><syllabic>single</syllabic><text>Ah</text><extend type=\"start\"/></lyric>";
        let tie = format!("<tie type=\"start\"/>{ly}<notations><tied type=\"start\"/></notations>");
        let a = note('C', 4, 8, "whole", &tie);
        let stop = "<tie type=\"stop\"/><notations><tied type=\"stop\"/></notations>";
        let so = "<lyric number=\"1\"><syllabic>single</syllabic><text>so</text></lyric>";
        let b = format!(
            "{}{}",
            note('C', 4, 4, "half", stop),
            note('D', 4, 4, "half", so)
        );
        let (s, c) = read_checked(&file(&[&a, &b]));
        assert!(c.is_empty(), "{c:?}");
        // (held, said on the syllable, `Ah_`: no sung note follows with no syllable; its type
        // a given)
        assert!(s.notes[0].lyrics[&1].extend);
        assert_eq!(s.given[&0].extends, vec![(1, Some("start"))]);
        let (text, again) = printed_again(&s);
        assert!(text.contains("lyrics: Ah_"), "{text}");
        assert!(again.notes[0].lyrics[&1].extend);
    }

    #[test]
    fn a_syllable_on_a_note_a_tie_lands_on_is_sung_under_a_held_tie() {
        let a = note(
            'C',
            4,
            8,
            "whole",
            "<tie type=\"start\"/><notations><tied type=\"start\"/></notations>",
        );
        let ly = "<lyric number=\"1\"><syllabic>single</syllabic><text>so</text></lyric>";
        let b = note(
            'C',
            4,
            8,
            "whole",
            &format!("<tie type=\"stop\"/><notations><tied type=\"stop\"/></notations>{ly}"),
        );
        let (s, c) = read_checked(&file(&[&a, &b]));
        assert!(c.is_empty(), "{c:?}");
        let (text, again) = printed_again(&s);
        assert!(text.contains("P1: c4/1~~\n"), "{text}");
        assert_eq!(again.notes[1].lyrics[&1].text, "so");
        let xml = crate::musicxml::write(&again).unwrap();
        assert_eq!(xml.matches("<tie type=").count(), 2, "{xml}");
        // (where another note of the pitch starts with it, the tie is not said held: a gap)
        let other = whole('C').replace("<voice>1</voice>", "<voice>2</voice>");
        let bar2 = format!("{b}<backup><duration>8</duration></backup>{other}");
        let (_, c) = read_checked(&file(&[&a, &bar2]));
        assert_eq!(c[0].3, SYLLABLE_TIED_OVER);
    }

    #[test]
    fn a_chord_with_one_pitch_twice_is_a_gap() {
        let again = whole('C').replace("<note>", "<note><chord/>");
        let (_, c) = read_checked(&file(&[&format!("{}{again}", whole('C'))]));
        assert_eq!(c[0].3, "chord with one pitch twice (a unison)");
    }

    #[test]
    fn an_ending_left_open_at_the_end_is_not_drawn_closed() {
        let start = format!(
            "<barline location=\"left\"><ending number=\"2\" type=\"start\">2.</ending></barline>{}",
            whole('D')
        );
        let s = read_closed_for(&file(&[&whole('C'), &start, &whole('E')]), ENDING_LEFT_OPEN);
        assert!(s.parts[0].measures[2].given.as_ref().unwrap().ending_none);
        // (opened and left open in one bar: a gap)
        let (_, c) = read_checked(&file(&[&whole('C'), &start]));
        assert_eq!(c[0].3, ENDING_OPEN);
    }

    #[test]
    fn musescore_voices_five_to_eight_are_the_second_staffs() {
        let mut bar = String::from("<attributes><staves>2</staves><clef number=\"2\"><sign>F</sign><line>4</line></clef></attributes>");
        bar.push_str(&note('C', 5, 8, "whole", "<staff>1</staff>"));
        bar.push_str("<backup><duration>8</duration></backup>");
        let low = note('C', 3, 8, "whole", "<staff>2</staff>");
        bar.push_str(&low.replace("<voice>1</voice>", "<voice>5</voice>"));
        let (s, c) = read_checked(&file(&[&bar]));
        assert!(c.is_empty(), "{c:?}");
        let keys: Vec<(u8, u8)> = s.parts[0].measures[0].voices.keys().copied().collect();
        assert_eq!(keys, vec![(1, 1), (2, 1)]);
    }

    #[test]
    fn a_hairpin_never_closed_and_a_close_of_none_are_said_alone() {
        // bar 1: a crescendo opened and opened again before its stop (the first never closed);
        // bar 2: a diminuendo never closed; bar 3: a stop (numbered 2) with no start
        let w = |t: &str| {
            format!("<direction placement=\"below\"><direction-type><wedge type=\"{t}\" number=\"1\"/></direction-type></direction>")
        };
        let x = file(&[
            &format!(
                "{}{}{}{}{}",
                w("crescendo"),
                note('C', 4, 4, "half", ""),
                w("crescendo"),
                note('D', 4, 4, "half", ""),
                w("stop")
            ),
            &format!("{}{}", w("diminuendo"), whole('E')),
            &format!("{}{}", w("stop").replace("\"1\"", "\"2\""), whole('F')),
        ]);
        let (s, c) = read_checked(&x);
        assert!(c.is_empty(), "{c:?}");
        let (text, back) = printed_again(&s);
        assert!(
            text.contains(r"\<:open c4/2 \< d4 \!")
                && text.contains(r"\>:open e4/1")
                && text.contains(r"\!:end f4/1"),
            "{text}"
        );
        // (the marks and the spans read back as read: the file's key states no mode)
        let marks = |s: &Score| -> Vec<String> {
            crate::said::dump(s)
                .lines()
                .filter(|l| l.starts_with("span") || l.contains(" mark "))
                .map(str::to_owned)
                .collect()
        };
        assert_eq!(marks(&back), marks(&s), "{text}");
        let open = s
            .spans
            .iter()
            .filter(|sp| sp.kind == SpanKind::Hairpin && sp.end.is_none())
            .count();
        assert_eq!(open, 2);
    }

    #[test]
    fn a_non_arpeggiate_bracket_from_a_chords_lowest_note_to_its_highest_is_said() {
        let bracket = |t: &str| format!("<notations><non-arpeggiate type=\"{t}\"/></notations>");
        let other = |n: String| n.replace("<note>", "<note><chord/>");
        // written high to low: the top on the first, the bottom on the last
        let x = file(&[&format!(
            "{}{}{}",
            note('G', 4, 8, "whole", &bracket("top")),
            other(note('E', 4, 8, "whole", "")),
            other(note('C', 4, 8, "whole", &bracket("bottom")))
        )]);
        let (s, c) = read_checked(&x);
        assert!(c.is_empty(), "{c:?}");
        let (text, back) = printed_again(&s);
        assert!(text.contains("<g4 e4 c4>/1-nonarp"), "{text}");
        let xml = crate::musicxml::write(&back).unwrap();
        assert_eq!(xml.matches("<non-arpeggiate").count(), 2, "{xml}");
        // its top alone, on a note: a gap
        let x = file(&[&format!(
            "{}{}",
            note('G', 4, 8, "whole", &bracket("top")),
            other(note('C', 4, 8, "whole", ""))
        )]);
        let (_, c) = read_checked(&x);
        assert_eq!(c[0].3, NON_ARPEGGIATE);
    }

    #[test]
    fn a_fermata_over_a_barline_in_every_part_is_said() {
        let bar = |f: &str| {
            format!(
                "{}<barline location=\"right\"><bar-style>light-heavy</bar-style>{f}</barline>",
                whole('C')
            )
        };
        let up = "<fermata type=\"upright\"/>";
        let x = file_parts(&[&[&bar(up)], &[&bar(up)]]);
        let (s, c) = read_checked(&x);
        assert!(c.is_empty(), "{c:?}");
        let (text, back) = printed_again(&s);
        assert!(text.contains("barline final fermata"), "{text}");
        let xml = crate::musicxml::write(&back).unwrap();
        assert_eq!(
            xml.matches("<fermata type=\"upright\"/>").count(),
            2,
            "{xml}"
        );
        // (over one part's barline only: the bar's, the other part's barline given as drawn
        // with none; two kinds of it: a gap)
        let x = file_parts(&[&[&bar(up)], &[&bar("")]]);
        let (mut s, c) = read_checked(&x);
        assert!(c.is_empty(), "{c:?}");
        assert_eq!(s.bars[0].fermata, Some("upright"));
        let g = |s: &Score, pi: usize| s.parts[pi].measures[0].given.clone().unwrap_or_default();
        assert!(!g(&s, 0).fermata_unwritten && g(&s, 1).fermata_unwritten);
        s.set_anew(0, 0);
        s.set_anew(1, 0);
        let anew = splice::write(&s).unwrap();
        assert_eq!(
            anew.matches("<fermata type=\"upright\"/>").count(),
            1,
            "{anew}"
        );
        // (two kinds of it: the first part's the bar's, the other's as drawn a given; two
        // upright over a part of two staves, where the writer draws the lower inverted: given)
        let down = "<fermata type=\"inverted\"/>";
        let x = file_parts(&[&[&bar(up)], &[&bar(down)]]);
        let (mut s, c) = read_checked(&x);
        assert!(c.is_empty(), "{c:?}");
        assert_eq!(s.bars[0].fermata, Some("upright"));
        assert_eq!(g(&s, 1).fermatas_drawn, Some(vec!["inverted"]));
        s.set_anew(0, 0);
        s.set_anew(1, 0);
        let anew = splice::write(&s).unwrap();
        assert_eq!(
            (anew.matches(up).count(), anew.matches(down).count()),
            (1, 1),
            "{anew}"
        );
        let two = |f: &str| {
            format!(
                "<attributes><staves>2</staves><clef number=\"2\"><sign>F</sign><line>4</line></clef></attributes>{}<barline location=\"right\">{f}</barline>",
                whole('C')
            )
        };
        let x = file(&[&two(&format!("{up}{up}"))]);
        let (mut s, c) = read_checked(&x);
        assert!(c.is_empty(), "{c:?}");
        assert_eq!(g(&s, 0).fermatas_drawn, Some(vec!["upright", "upright"]));
        s.set_anew(0, 0);
        let anew = splice::write(&s).unwrap();
        assert_eq!(
            (anew.matches(up).count(), anew.matches(down).count()),
            (2, 0),
            "{anew}"
        );
    }

    /// A glyph drawn as an articulation (`<other-articulation smufl>`) is the note's symbol,
    /// `-sym:NAME`, drawn so as given.
    #[test]
    fn a_glyph_drawn_as_an_articulation_is_a_symbol() {
        let art = "<notations><articulations><other-articulation placement=\"above\" smufl=\"guitarVolumeSwell\"></other-articulation></articulations></notations>";
        let x = file(&[&note('C', 4, 8, "whole", art)]);
        let (mut s, c) = read_checked(&x);
        assert!(c.is_empty(), "{c:?}");
        assert_eq!(
            s.notes[0].articulations,
            vec!["symbol:guitarVolumeSwell".to_string()]
        );
        s.set_anew(0, 0);
        let w = splice::write(&s).expect("written");
        assert!(
            w.contains("<other-articulation smufl=\"guitarVolumeSwell\"/>")
                && !w.contains("other-notation"),
            "{w}"
        );
    }

    #[test]
    fn a_symbol_placed_by_hand_is_said_by_its_glyphs_name() {
        let on_note =
            "<notations><other-notation type=\"single\" smufl=\"articStaccatoBelow\"/></notations>";
        let alone = "<direction placement=\"below\"><direction-type><other-direction smufl=\"keyboardPedalDot\"/></direction-type></direction>";
        let x = file(&[&format!("{alone}{}", note('C', 4, 8, "whole", on_note))]);
        let (s, c) = read_checked(&x);
        assert!(c.is_empty(), "{c:?}");
        let (text, back) = printed_again(&s);
        assert!(
            text.contains(r"\sym:keyboardPedalDot c4/1-sym:articStaccatoBelow"),
            "{text}"
        );
        let xml = crate::musicxml::write(&back).unwrap();
        assert!(
            xml.contains("<other-direction smufl=\"keyboardPedalDot\"/>"),
            "{xml}"
        );
        // (one with text, or with no glyph's name, is a gap)
        let words = alone.replace(
            "/></direction-type>",
            ">Ped.</other-direction></direction-type>",
        );
        let (_, c) = read_checked(&file(&[&format!("{words}{}", whole('C'))]));
        assert_eq!(c[0].3, LOOSE_SYMBOL);
    }

    #[test]
    fn a_hairpin_opened_where_another_closes_is_said_after_the_close() {
        // the file writes the diminuendo (number 2) before the crescendo's stop, at one moment
        let w = |t: &str, n: u8| {
            format!("<direction placement=\"below\"><direction-type><wedge type=\"{t}\" number=\"{n}\"/></direction-type></direction>")
        };
        let x = file(&[&format!(
            "{}{}{}{}{}{}",
            w("crescendo", 1),
            note('C', 4, 4, "half", ""),
            w("diminuendo", 2),
            w("stop", 1),
            note('D', 4, 4, "half", ""),
            w("stop", 2)
        )]);
        let (s, c) = read_checked(&x);
        assert!(c.is_empty(), "{c:?}");
        let (text, _) = printed_again(&s);
        assert!(text.contains(r"\< c4/2 \! \> d4 \!"), "{text}");
    }

    #[test]
    fn a_text_with_a_line_break_or_a_double_quote_is_said() {
        let d = "<direction placement=\"above\"><direction-type><words>a\nsay \"b\" # c</words></direction-type></direction>";
        let x = file(&[&format!("{d}{}", whole('C'))]).replace("Part 1", "The \"Big\" Band");
        let (s, closed) = read_checked(&x);
        assert!(closed.is_empty(), "{closed:?}");
        assert!(s.header_gaps.is_empty(), "{:?}", s.header_gaps);
        let (text, again) = printed_again(&s);
        assert!(text.contains(r#"part P1 "The \"Big\" Band""#), "{text}");
        assert!(text.contains(r#"^"a\nsay \"b\" # c""#), "{text}");
        assert_eq!(again.parts[0].name, "The \"Big\" Band");
        let xml = crate::musicxml::write(&again).unwrap();
        assert!(xml.contains(">a\nsay &quot;b&quot; # c</words>"), "{xml}");
        // (what would read as an escape is still a gap)
        let d = d.replace("a\nsay", "a\\nsay");
        let (_, c) = read_checked(&file(&[&format!("{d}{}", whole('C'))]));
        assert_eq!(c[0].3, TEXT_UNSAYABLE);
    }

    #[test]
    fn an_accidental_left_out_after_a_courtesy_one_on_a_tied_over_note_is_said() {
        // an F# tied into a bar that shows its sharp again, then an F# the file leaves bare
        let start = "<tie type=\"start\"/><accidental>sharp</accidental><notations><tied type=\"start\"/></notations>";
        let a = format!(
            "{}{}",
            note('C', 4, 4, "half", ""),
            sharp(note('F', 4, 4, "half", start))
        );
        let stop = "<tie type=\"stop\"/><accidental cautionary=\"yes\">sharp</accidental><notations><tied type=\"stop\"/></notations>";
        let b = format!(
            "{}{}",
            sharp(note('F', 4, 4, "half", stop)),
            sharp(note('F', 4, 4, "half", ""))
        );
        let x = file(&[&a, &b]);
        let (s, c) = read_checked(&x);
        assert!(c.is_empty(), "{c:?}");
        let (text, back) = printed_again(&s);
        assert!(text.contains("fs4!/2 fs4-acc:none"), "{text}");
        let again = crate::musicxml::write(&back).unwrap();
        assert_eq!(again.matches("<accidental").count(), 2, "{again}");
    }

    #[test]
    fn an_accidental_on_the_second_voice_of_two_notes_of_a_pitch_at_once_is_said() {
        // an F# whole in each of two voices; the file shows the sharp on one of them
        let v2 = |n: String| n.replace("<voice>1</voice>", "<voice>2</voice>");
        let acc = "<accidental>sharp</accidental>";
        let bare = sharp(note('F', 4, 8, "whole", ""));
        let shown = sharp(note('F', 4, 8, "whole", acc));
        let backup = "<backup><duration>8</duration></backup>";
        // (on the first voice: .fmn says it so)
        let first = format!("{shown}{backup}{}", v2(bare.clone()));
        let (_, c) = read_checked(&file(&[&first]));
        assert!(c.is_empty(), "{c:?}");
        // (on the second: the first's left out, the second's forced)
        let second = format!("{bare}{backup}{}", v2(shown));
        let (s, c) = read_checked(&file(&[&second]));
        assert!(c.is_empty(), "{c:?}");
        let (text, back) = printed_again(&s);
        assert!(
            text.contains("fs4/1-acc:none") && text.contains("fs4!/1"),
            "{text}"
        );
        let again = crate::musicxml::write(&back).unwrap();
        assert_eq!(again.matches("<accidental").count(), 1, "{again}");
    }

    /// A part in 12/8 whose whole bar's rests last 4/4 beside one in 4/4, twice: the score's
    /// time is 4/4 (the bar's length as the file writes it), though 12/8 is commoner.
    #[test]
    fn the_scores_time_is_the_one_the_files_bar_lasts() {
        let twelve =
            "<attributes><time><beats>12</beats><beat-type>8</beat-type></time></attributes>";
        let rest = "<note><rest measure=\"yes\"/><duration>8</duration><voice>1</voice></note>";
        let p1 = format!("{twelve}{rest}");
        let (s, c) = read_checked(&file_parts(&[&[&p1], &[&whole('C')], &[&p1]]));
        assert!(c.is_empty(), "{c:?}");
        let t = s.time.expect("a time");
        assert_eq!((t.beats, t.beat_type), (4, 4));
        let own: Vec<(String, u32)> = s
            .own_times
            .iter()
            .map(|(sc, t)| (format!("{sc:?}"), t.beats))
            .collect();
        assert_eq!(own.len(), 2, "{own:?}");
        assert!(own.iter().all(|o| o.1 == 12), "{own:?}");
    }

    /// In a bar of local times a plain rest is read at its written value and moves its voice
    /// by it, whatever its duration (`local-time-signatures.md`, "Decided").
    #[test]
    fn a_stretched_rest_in_a_bar_of_local_times_is_its_written_value() {
        let two = "<attributes><time><beats>2</beats><beat-type>4</beat-type></time></attributes>";
        let six = "<attributes><time><beats>6</beats><beat-type>8</beat-type></time></attributes>";
        // (a quarter rest lasting a dotted quarter, then a quarter)
        let p1 = format!(
            "{two}<note><rest/><duration>3</duration><voice>1</voice><type>quarter</type></note>{}",
            note('C', 4, 2, "quarter", "")
        );
        let p2 = format!("{six}{}", note('E', 4, 6, "half", "<dot/>"));
        let (s, c) = read_checked(&file_parts(&[&[&p1], &[&p2]]));
        assert!(c.is_empty(), "{c:?}");
        let line = &s.parts[0].measures[0].voices[&(1, 1)];
        let notes: Vec<&NoteEv> = line
            .iter()
            .filter_map(|i| match i {
                Item::Note(n) => Some(&s.notes[*n]),
                Item::Dir(_) => None,
            })
            .collect();
        assert_eq!(notes[0].kind, Kind::Rest);
        assert_eq!((notes[0].dur, notes[0].scale), (Q::new(1, 1), None));
        assert_eq!(notes[1].onset, Q::new(1, 1));
        assert!(!s.bars[0].free && !s.bars[0].short);
    }

    /// A backward repeat closing an ending of two passes with no `times`: said, and written
    /// with none.
    #[test]
    fn a_part_in_a_time_of_its_own_goes_back_by_the_scores_bar() {
        // P2 in 6/8 under P1's 2/4: MuseScore writes its notes at their values, its backup by
        // the score's bar (two quarters), its whole bar's rest by the score's bar too
        let two = "<attributes><time><beats>2</beats><beat-type>4</beat-type></time></attributes>";
        let six = "<attributes><time><beats>6</beats><beat-type>8</beat-type></time></attributes>";
        let v2 = |n: String| n.replace("<voice>1</voice>", "<voice>2</voice>");
        let back = "<backup><duration>4</duration></backup>";
        let p1 = |n: String| format!("{two}{n}");
        let p2 = format!(
            "{six}{}{back}{}",
            note('E', 4, 6, "half", "<dot/>"),
            v2(note('C', 4, 6, "half", "<dot/>"))
        );
        let rest = "<note><rest measure=\"yes\"/><duration>4</duration><voice>1</voice></note>";
        let x = file_parts(&[
            &[
                &p1(note('C', 5, 4, "half", "")),
                &note('D', 5, 4, "half", ""),
            ],
            &[&p2, rest],
        ]);
        let s = read(&x).expect("read");
        let m = &s.parts[1].measures[0];
        let onset = |k: (u8, u8)| match m.voices[&k].first() {
            Some(Item::Note(n)) => s.notes[*n].onset,
            _ => panic!("{k:?}"),
        };
        assert_eq!((onset((1, 1)), onset((1, 2))), (Q::ZERO, Q::ZERO));
        assert!(!s.bars[0].free && !s.bars[0].short);
        // (the whole bar's rest lasts its own bar)
        let Some(Item::Note(r)) = s.parts[1].measures[1].voices[&(1, 1)].first() else {
            panic!()
        };
        assert_eq!(
            (s.notes[*r].kind.clone(), s.notes[*r].dur),
            (Kind::BarRest, Q::new(3, 1))
        );
        assert!(!s.bars[1].free && !s.bars[1].short);
    }

    #[test]
    fn a_tuplets_notes_written_at_their_value_times_its_actual_notes_under_a_local_time() {
        // P2 in 6/8 under P1's 2/4; in bar 2 MuseScore writes P2's triplet eighths at a
        // quarter each (their value times 3) while its half keeps its value, and P1 rests the
        // bar: P2 is read in its own time, the triplet at its values, the file's durations
        // given, and P1's rest lasts the score's bar
        let two = "<attributes><time><beats>2</beats><beat-type>4</beat-type></time></attributes>";
        let six = "<attributes><time><beats>6</beats><beat-type>8</beat-type></time></attributes>";
        let tm = "<time-modification><actual-notes>3</actual-notes><normal-notes>2</normal-notes></time-modification>";
        let rest = "<note><rest measure=\"yes\"/><duration>4</duration><voice>1</voice></note>";
        let bar2 = format!(
            "{}{}{}{}",
            note('C', 5, 2, "eighth", tm),
            note('D', 5, 2, "eighth", tm),
            note('E', 5, 2, "eighth", tm),
            note('F', 5, 4, "half", "")
        );
        let x = file_parts(&[
            &[&format!("{two}{}", note('C', 5, 4, "half", "")), rest],
            &[
                &format!("{six}{}", note('E', 4, 6, "half", "<dot/>")),
                &bar2,
            ],
        ]);
        let mut s = read_closed_for(&x, DURATION_WRITTEN);
        assert!(!s.bars[1].free && !s.bars[1].short);
        assert_eq!(crate::sound::bar_length(&s, 1), Q::new(2, 1));
        let line = |s: &Score, pi: usize| -> Vec<EventId> {
            s.parts[pi].measures[1].voices[&(1, 1)]
                .iter()
                .filter_map(|i| match i {
                    Item::Note(n) => Some(*n),
                    Item::Dir(_) => None,
                })
                .collect()
        };
        let r = line(&s, 0)[0];
        assert_eq!(
            (s.notes[r].kind.clone(), s.notes[r].dur),
            (Kind::BarRest, Q::new(2, 1))
        );
        let ns = line(&s, 1);
        let lasts: Vec<(Q, Option<Q>)> = ns
            .iter()
            .map(|n| (s.notes[*n].dur, s.given.get(n).and_then(|g| g.duration)))
            .collect();
        let third = Q::new(1, 3);
        assert_eq!(
            lasts,
            [
                (third, Some(Q::new(1, 1))),
                (third, Some(Q::new(1, 1))),
                (third, Some(Q::new(1, 1))),
                (Q::new(2, 1), None)
            ]
        );
        // written anew, the triplet's notes are written as the file has them
        s.set_anew(1, 1);
        let y = splice::write(&s).expect("written");
        assert!(
            y.contains("<duration>6</duration><voice>1</voice><type>eighth</type>"),
            "{y}"
        );
    }

    #[test]
    fn every_staff_in_a_time_other_than_the_scores_is_a_bar_of_local_times() {
        // the score's 2/4 held from bar 1; in bar 2 P1 and then (in bar 3) P2 take 6/8 of their
        // own: in bar 3 every staff is in 6/8, and MuseScore's bar is still the score's
        let six = "<attributes><time><beats>6</beats><beat-type>8</beat-type></time></attributes>";
        let two = "<attributes><time><beats>2</beats><beat-type>4</beat-type></time></attributes>";
        let rest = "<note><rest measure=\"yes\"/><duration>4</duration><voice>1</voice></note>";
        let x = file_parts(&[
            &[
                &format!("{two}{}", note('C', 5, 4, "half", "")),
                &format!("{six}{}", note('C', 5, 6, "half", "<dot/>")),
                rest,
            ],
            &[
                &format!("{two}{}", note('C', 4, 4, "half", "")),
                &note('C', 4, 4, "half", ""),
                &format!("{six}{}", note('C', 4, 6, "half", "<dot/>")),
            ],
        ]);
        let s = read(&x).expect("read");
        let Some(Item::Note(r)) = s.parts[0].measures[2].voices[&(1, 1)].first() else {
            panic!()
        };
        assert_eq!((s.notes[*r].dur, s.notes[*r].scale), (Q::new(3, 1), None));
        assert!(!s.bars[2].free && !s.bars[2].short);
        // (every part plays its own bar of three quarters)
        assert_eq!(crate::sound::bar_length(&s, 2), Q::new(3, 1));
    }

    #[test]
    fn a_repeat_with_no_times_is_written_with_none() {
        let start = "<barline location=\"left\"><ending number=\"1, 2\" type=\"start\"/></barline>";
        let end = "<barline location=\"right\"><bar-style>light-heavy</bar-style><ending number=\"1, 2\" type=\"stop\"/><repeat direction=\"backward\"/></barline>";
        let b1 = format!("{start}{}{end}", whole('C'));
        let mut s = read_closed_for(&file(&[&whole('D'), &b1, &whole('E')]), REPEAT_TIMES);
        let g = s.parts[0].measures[1].given.as_ref().expect("given");
        assert!(g.repeat_times_unsaid && g.repeat_times.is_none());
        s.parts[0].measures[1].anew = true;
        let x = splice::write(&s).expect("written");
        assert!(x.contains("<repeat direction=\"backward\"/>"), "{x}");
        // (the writer's own, where nothing is given)
        s.parts[0].measures[1].given = None;
        let x = splice::write(&s).expect("written");
        assert!(
            x.contains("<repeat direction=\"backward\" times=\"3\"/>"),
            "{x}"
        );
    }

    /// The bar's tempo written after a dynamic at the bar's start, with words after it: written
    /// after the dynamic, the words in its direction.
    #[test]
    fn the_bars_tempo_keeps_its_place_among_the_marks_at_its_start() {
        let p = "<direction placement=\"above\"><direction-type><dynamics><p/></dynamics></direction-type><sound dynamics=\"54.44\"/></direction>";
        let tempo = "<direction placement=\"above\"><direction-type><words font-weight=\"bold\">Lento </words><words> ad libitum</words></direction-type><sound tempo=\"64\"/></direction>";
        let (mut s, c) = read_checked(&file(&[&format!("{p}{tempo}{}", whole('C'))]));
        assert!(c.is_empty(), "{c:?}");
        let g = s.parts[0].measures[0].given.as_ref().expect("given");
        assert_eq!(g.tempo_after_marks, 1);
        s.parts[0].measures[0].anew = true;
        let x = splice::write(&s).expect("written");
        let (dynamic, lento) = (x.find("<p/>").unwrap(), x.find("Lento ").unwrap());
        assert!(dynamic < lento, "{x}");
        let words = x.find(" ad libitum").unwrap();
        assert!(!x[lento..words].contains("</direction>"), "{x}");
    }

    /// Two parts' metronome marks at one place, the second with no sound: the first is played,
    /// the second drawn alone. A mark with no sound and none beside it is played.
    #[test]
    fn a_tempo_with_no_sound_beside_another_part_s_is_not_played() {
        let mark = |n: u32, sound: &str| {
            format!("<direction placement=\"above\"><direction-type><metronome><beat-unit>quarter</beat-unit><per-minute>{n}</per-minute></metronome></direction-type>{sound}</direction>")
        };
        let p1 = format!("{}{}", mark(120, "<sound tempo=\"120\"/>"), whole('C'));
        let p2 = format!("{}{}", mark(100, ""), whole('E'));
        let mut s = read_closed_for(&file_parts(&[&[&p1], &[&p2]]), TEMPO_UNSOUNDED);
        assert_eq!(
            s.given_marks.values().filter(|g| g.tempo_unsounded).count(),
            1
        );
        s.parts[1].measures[0].anew = true;
        let x = splice::write(&s).expect("written");
        let p2 = &x[x.find("<part id=\"P2\"").unwrap()..];
        assert!(
            p2.contains("<per-minute>100</per-minute>") && !p2.contains("<sound tempo"),
            "{p2}"
        );
        // (alone, its number is played)
        let (s, _) = read_checked(&file(&[&p2_alone()]));
        assert!(s.given_marks.values().all(|g| !g.tempo_unsounded));
        fn p2_alone() -> String {
            "<note><rest/><duration>4</duration><voice>1</voice><type>half</type></note><direction placement=\"above\"><direction-type><metronome><beat-unit>quarter</beat-unit><per-minute>100</per-minute></metronome></direction-type></direction><note><rest/><duration>4</duration><voice>1</voice><type>half</type></note>".to_owned()
        }
    }

    /// A part on MIDI channel 10 under a treble clef is drums, its notes pitched: played on
    /// the drums' channel by their pitches, written back as they are.
    #[test]
    fn a_part_on_the_drums_channel_is_drums_under_its_own_clef() {
        let x = file(&[&whole('C')]).replace(
            "<part-name>Part 1</part-name>",
            "<part-name>Part 1</part-name><midi-instrument id=\"P1-I1\"><midi-channel>10</midi-channel><midi-program>1</midi-program></midi-instrument>",
        );
        let (mut s, c) = read_checked(&x);
        assert!(c.is_empty(), "{c:?}");
        assert!(s.parts[0].drums);
        assert!(s.clefs.iter().any(|c| c.2.sign == "G"), "{:?}", s.clefs);
        s.parts[0].measures[0].anew = true;
        let w = splice::write(&s).expect("written");
        assert!(
            w.contains("<pitch><step>C</step><octave>4</octave></pitch>"),
            "{w}"
        );
        // (no clef stated: the treble the file implies, not the percussion clef)
        let x = x.replace("<clef><sign>G</sign><line>2</line></clef>", "");
        let (s, c) = read_checked(&x);
        assert!(c.is_empty(), "{c:?}");
        assert!(s.parts[0].drums && s.clefs.iter().any(|c| c.2.sign == "G"));
    }

    /// A note with no `<type>` is the value its duration lasts, and is written with none.
    #[test]
    fn a_note_with_no_type_is_the_value_it_lasts() {
        let x = file(&[&format!(
            "{}{}",
            note('C', 4, 6, "half", "<dot/>").replace("<type>half</type><dot/>", ""),
            note('D', 4, 2, "quarter", "")
        )]);
        let (mut s, c) = read_checked(&x);
        assert!(c.is_empty(), "{c:?}");
        assert_eq!(s.given.values().filter(|g| g.type_unwritten).count(), 1);
        s.parts[0].measures[0].anew = true;
        let w = splice::write(&s).expect("written");
        assert_eq!(w.matches("<type>").count(), 1, "{w}");
        assert!(w.contains("<duration>6</duration>"), "{w}");
    }

    /// A `<duration>` of a decimal (MusicXML's divisions are decimals: `7.5` in 6 to the
    /// quarter is a quarter and a quarter of one) is read exactly; written anew, the measure
    /// stays in the file's divisions and writes it as the file did.
    #[test]
    fn a_decimal_duration_is_read_exactly_and_written_as_the_file_wrote_it() {
        let body = format!(
            "<note><rest/><duration>7.5</duration><voice>1</voice></note>{}{}{}",
            note('D', 4, 3, "eighth", ""),
            note('E', 4, 6, "quarter", ""),
            note('F', 4, 6, "quarter", "").replace("<duration>6<", "<duration>7.5<"),
        );
        let x = file(&[&note('C', 4, 24, "whole", ""), &body])
            .replace("<divisions>2</divisions>", "<divisions>6</divisions>");
        let (mut s, c) = read_checked(&x);
        assert!(c.is_empty(), "{c:?}");
        let durs: Vec<Q> = s.parts[0]
            .voices_placed(1)
            .flat_map(|(_, items)| items)
            .filter_map(|i| match i {
                Item::Note(n) => Some(s.notes[*n].dur),
                Item::Dir(_) => None,
            })
            .collect();
        let q = |n, d| Q::new(n, d);
        assert_eq!(durs, vec![q(5, 4), q(1, 2), q(1, 1), q(5, 4)]);
        let (text, _) = printed_again(&s);
        assert!(text.contains("r/4*5/4 d4/8 e4/4 f4/4*5/4"), "{text}");
        s.parts[0].measures[1].anew = true;
        let w = splice::write(&s).expect("written");
        assert_eq!(w.matches("<divisions>").count(), 1, "{w}");
        assert_eq!(w.matches("<duration>7.5</duration>").count(), 2, "{w}");
    }

    /// A measure's own `<sound>` (outside a direction) is read as a direction's: a Fine, a D.C.
    /// it plays is the bar's jump, drawn as nothing; its tempo is kept, its loudness said
    /// alone (`\loud:80`).
    #[test]
    fn a_measures_own_sound_plays_its_jumps_and_draws_nothing() {
        let x = file(&[
            &format!("<sound tempo=\"72\"/>{}", whole('C')),
            &format!("<sound fine=\"yes\" dynamics=\"80\"/>{}", whole('D')),
            &format!("{}<sound dacapo=\"yes\"/>", whole('E')),
        ]);
        let mut s = read_closed_for(&x, SOUNDS_UNPRINTED);
        assert_eq!(s.bars[1].jumps, vec![Jump::Fine]);
        assert_eq!(s.bars[2].jumps, vec![Jump::DaCapo("")]);
        let g = s.parts[0].measures[1].given.as_ref().expect("given");
        assert_eq!(g.jumps.len(), 1);
        assert!(g.jumps[0].undrawn);
        assert!(g.sounds.is_empty(), "{:?}", g.sounds);
        let (text, _) = printed_again(&s);
        assert!(text.contains("\\loud:80"), "{text}");
        assert!(s.parts[0].measures[2].given.as_ref().unwrap().jumps[0].undrawn);
        for m in &mut s.parts[0].measures {
            m.anew = true;
        }
        let w = splice::write(&s).expect("written");
        assert!(w.contains("<sound fine=\"yes\"/>"), "{w}");
        assert!(w.contains("<sound dacapo=\"yes\"/>"), "{w}");
        assert!(!w.contains("<words>"), "{w}");
        let (text, back) = printed_again(&s);
        assert!(text.contains("jump fine"), "{text}");
        assert_eq!(back.bars[2].jumps, vec![Jump::DaCapo("")]);
    }

    /// A measure that changes the divisions for the measures after it, written anew, leaves
    /// them changed: the measure after it, its bytes, is read as before.
    #[test]
    fn a_measure_changing_the_divisions_written_anew_leaves_them_changed() {
        let x = file(&[
            &whole('C'),
            &format!("<attributes><divisions>6</divisions></attributes>{}", note('D', 4, 24, "whole", "")),
            "<note><rest/><duration>7.5</duration><voice>1</voice></note><note><rest/><duration>16.5</duration><voice>1</voice></note>",
        ]);
        let (mut s, c) = read_checked(&x);
        assert!(c.is_empty(), "{c:?}");
        let lengths = |s: &Score| -> Vec<Q> {
            (0..3)
                .flat_map(|bi| {
                    s.parts[0]
                        .voices_placed(bi)
                        .flat_map(|(_, i)| i.clone())
                        .collect::<Vec<_>>()
                })
                .filter_map(|i| match i {
                    Item::Note(n) => Some(s.notes[n].dur),
                    Item::Dir(_) => None,
                })
                .collect()
        };
        let before = lengths(&s);
        assert_eq!(before[2], Q::new(5, 4));
        s.parts[0].measures[1].anew = true;
        let w = splice::write(&s).expect("written");
        let again = read(&w).expect("read again");
        assert_eq!(lengths(&again), before, "{w}");
    }

    /// A note with neither `<type>` nor `<duration>` states no length: its measure is closed
    /// for that gap, and the note is heard as a quarter (each after the one before).
    #[test]
    fn a_note_with_no_length_stated_is_a_gap_heard_as_a_quarter() {
        let x = "<score-partwise><part-list><score-part id=\"P1\"><part-name>Voice</part-name></score-part></part-list><part id=\"P1\"><measure number=\"1\"><note><pitch><step>C</step><octave>4</octave></pitch><lyric><syllabic>single</syllabic><text>si</text></lyric></note><note><pitch><step>D</step><octave>4</octave></pitch><lyric><syllabic>begin</syllabic><text>jo</text></lyric></note><note><pitch><step>E</step><octave>4</octave></pitch><lyric><syllabic>end</syllabic><text>lie</text></lyric></note></measure></part></score-partwise>";
        let s = read(x).expect("read");
        let gaps = s.gaps();
        assert_eq!(gaps.len(), 1);
        assert_eq!(
            (gaps[0].2.why, gaps[0].2.what.as_str()),
            (Why::Gap, xml::LENGTH_UNSTATED)
        );
        let heard: Vec<(Q, Q)> = s.parts[0]
            .voices_placed(0)
            .flat_map(|(_, items)| items)
            .filter_map(|i| match i {
                Item::Note(n) => Some((s.notes[*n].onset, s.notes[*n].dur)),
                Item::Dir(_) => None,
            })
            .collect();
        let q = |n| Q::new(n, 1);
        assert_eq!(heard, vec![(q(0), q(1)), (q(1), q(1)), (q(2), q(1))]);
    }

    /// A tie whose other end is missing (here onto another octave) is its ends alone, `~:open`
    /// and `~:end`, written back as the file has them; a start and a stop a reader could pair
    /// (here three bars apart) stay gaps.
    #[test]
    fn a_ties_end_alone_is_read_as_one_where_nothing_would_pair_it() {
        let start = "<tie type=\"start\"/>";
        let stop = "<tie type=\"stop\"/>";
        let tied = |k: &str| format!("<notations><tied type=\"{k}\"/></notations>");
        let x = file(&[
            &note('B', 4, 8, "whole", &format!("{start}{}", tied("start"))),
            &note('B', 3, 8, "whole", &format!("{stop}{}", tied("stop"))),
        ]);
        let (s, c) = read_checked(&x);
        assert!(c.is_empty(), "{c:?}");
        let text = crate::fmn::print(&s).expect("printed");
        assert!(text.contains("b4/1~:open"), "{text}");
        assert!(text.contains("b3/1~:end"), "{text}");
        let w = splice::write(&s).expect("written");
        assert_eq!(w.matches(start).count(), 1, "{w}");
        assert_eq!(w.matches("<tied type=\"stop\"/>").count(), 1, "{w}");
        // (its curve alone, no sound, as Finale draws one before a repeat: given)
        let x = file(&[&note('B', 4, 8, "whole", &tied("start"))]);
        let mut s = read_closed_for(&x, TIE_UNSOUNDED);
        assert!(s.given[&0].lone_ties_unsounded);
        s.set_anew(0, 0);
        let w = splice::write(&s).expect("written");
        assert_eq!(
            (
                w.matches(start).count(),
                w.matches("<tied type=\"start\"/>").count()
            ),
            (0, 1),
            "{w}"
        );
        // (E4 from bar 1, E4 into bar 4: as written, a tie)
        let x = file(&[
            &note('E', 4, 8, "whole", &format!("{start}{}", tied("start"))),
            &whole('C'),
            &whole('D'),
            &note('E', 4, 8, "whole", &format!("{stop}{}", tied("stop"))),
        ]);
        let (_, c) = read_checked(&x);
        let why: Vec<(usize, &str)> = c.iter().map(|c| (c.1, c.3.as_str())).collect();
        assert_eq!(why, vec![(0, TIE_ONE_END), (3, TIE_ONE_END)]);
    }

    /// Parts of different lengths in a bar the file does not mark (here the first part a
    /// quarter short in 4/4): the bar's printed text would not compile, so the bar is closed
    /// by name in the part the fill check names; a bar every part fills is open.
    #[test]
    fn a_bar_whose_parts_last_differently_is_closed_by_name() {
        let three = format!(
            "{}{}{}",
            note('C', 4, 2, "quarter", ""),
            note('D', 4, 2, "quarter", ""),
            note('E', 4, 2, "quarter", "")
        );
        let x = file_parts(&[&[&whole('C'), &three], &[&whole('E'), &whole('F')]]);
        let (s, c) = read_checked(&x);
        // (read as a short bar, the second part's whole note is longer than the first's three
        // quarters: the compiler would refuse `bar 2: P2.1/1 lasts 4 quarter(s), other voices
        // 3`); closed, the measure prints as rests, so the printed text parses
        let t = crate::fmn::print(&s).expect("printed");
        assert!(crate::fmn::parse(&t).is_ok(), "{t}");
        let c: Vec<_> = c.iter().map(|c| (c.0, c.1, c.3.as_str())).collect();
        assert_eq!(c, [(1, 1, VOICES_UNEVEN)]);
        // every part filling the bar: open
        let full = file_parts(&[&[&whole('C'), &whole('D')], &[&whole('E'), &whole('F')]]);
        assert!(read_checked(&full).1.is_empty());
        assert_eq!(splice::write(&s).unwrap(), x);
    }

    /// A whole bar's rest of a decimal duration lasts it, exactly.
    #[test]
    fn a_whole_bars_rest_of_a_decimal_duration_lasts_it() {
        let x = file(&[
            &note('C', 4, 24, "whole", ""),
            "<note><rest measure=\"yes\"/><duration>7.5</duration><voice>1</voice></note>",
        ])
        .replace("<divisions>2</divisions>", "<divisions>6</divisions>");
        // (a bar of 5/4 in 4/4 the file does not call short: its printed text, `R/1*5/16`
        // in a full bar, would not compile, so it is closed; what the model holds of it is
        // still tested)
        let mut s = read_closed_for(&x, VOICES_UNEVEN);
        let (_, items) = s.parts[0].voices_placed(1).next().expect("a voice");
        let Item::Note(r) = items[0] else {
            panic!("a rest")
        };
        assert_eq!(s.notes[r].dur, Q::new(5, 4));
        s.parts[0].measures[1].anew = true;
        let w = splice::write(&s).expect("written");
        assert!(w.contains("<duration>7.5</duration>"), "{w}");
        assert_eq!(w.matches("<divisions>").count(), 1, "{w}");
    }

    /// A `<forward>` between two notes of a tuplet is a space in it: one tuplet, as the file's.
    #[test]
    fn a_forward_inside_a_tuplet_is_a_space_in_it() {
        let tm = "<time-modification><actual-notes>3</actual-notes><normal-notes>2</normal-notes></time-modification>";
        let start = format!("{tm}<notations><tuplet type=\"start\" bracket=\"yes\"/></notations>");
        let stop = format!("{tm}<notations><tuplet type=\"stop\"/></notations>");
        // (divisions 6: a triplet eighth lasts 2)
        let x = file(&[&format!(
            "{}<forward><duration>2</duration></forward>{}{}",
            note('F', 4, 2, "eighth", &start),
            note('F', 4, 2, "eighth", &stop),
            note('C', 4, 18, "half", "<dot/>"),
        )])
        .replace("<divisions>2</divisions>", "<divisions>6</divisions>");
        let (mut s, c) = read_checked(&x);
        assert!(c.is_empty(), "{c:?}");
        let (text, _) = printed_again(&s);
        assert!(text.contains("3:2{ f4/8 s f4 }"), "{text}");
        s.parts[0].measures[0].anew = true;
        let w = splice::write(&s).expect("written");
        assert_eq!(w.matches("<tuplet type=\"start\"").count(), 1, "{w}");
        assert!(
            w.contains("<forward><duration>2</duration><voice>1</voice></forward>"),
            "{w}"
        );
    }

    #[test]
    fn a_hidden_rest_is_time_passing() {
        let bar = format!(
            "{}<note print-object=\"no\"><rest/><duration>4</duration><voice>1</voice><type>half</type></note>",
            note('C', 4, 4, "half", "")
        );
        let (s, c) = read_checked(&file(&[&bar]));
        assert!(c.is_empty(), "{c:?}");
        let line = &s.parts[0].measures[0].voices[&(1, 1)];
        let Item::Note(n) = line[1] else {
            panic!("a note")
        };
        assert_eq!(s.notes[n].kind, Kind::Space);
    }

    #[test]
    fn each_note_knows_its_elements_in_the_text() {
        let chord = whole('E').replace("<note>", "<note><chord/>");
        let x = file(&[&format!("{}{chord}", whole('C'))]);
        let s = read(&x).unwrap();
        let r = s.source().unwrap().event_ranges(0);
        assert_eq!(r.len(), 2);
        assert!(x[r[1].start as usize..r[1].end as usize].contains("<chord/>"));
    }

    #[test]
    fn each_note_element_is_traced_to_its_note_and_pitch() {
        let chord = whole('E').replace("<note>", "<note><chord/>");
        let rest = "<note><rest/><duration>8</duration><voice>1</voice><type>whole</type></note>";
        let x = file(&[&format!("{}{chord}", whole('C')), rest]);
        let s = read(&x).unwrap();
        let src = s.source().unwrap();
        assert_eq!(src.note_trace(0), vec![Some((0, 0)), Some((0, 1)), None]);
        assert!(src.note_trace(1).is_empty());
    }

    #[test]
    fn a_swing_carries_its_ratio_and_unit() {
        use crate::model::{Swing, SwingUnit};
        let dir = "<direction><direction-type><words>Swing</words></direction-type><sound><swing><first>2</first><second>1</second><swing-type>16th</swing-type></swing></sound></direction>";
        let s = read(&file(&[&format!("{dir}{}", whole('C'))])).unwrap();
        let swing = Swing {
            first: 2,
            second: 1,
            unit: SwingUnit::Sixteenth,
        };
        assert!(s.parts[0].measures[0]
            .given
            .as_ref()
            .unwrap()
            .sounds
            .iter()
            .any(|(_, g)| *g == SoundGiven::Swing(Some(swing))));
    }

    #[test]
    fn whether_the_midi_program_was_stated_is_known() {
        let x = file(&[&whole('C')]);
        assert!(!read(&x).unwrap().source().unwrap().program_stated(0));
        let stated = x.replace(
            "<part-name>Part 1</part-name>",
            "<part-name>Part 1</part-name><midi-instrument id=\"P1-I1\"><midi-program>41</midi-program></midi-instrument>",
        );
        let s = read(&stated).unwrap();
        assert!(s.source().unwrap().program_stated(0));
        assert_eq!(s.parts[0].program, 41);
    }

    #[test]
    fn a_quarter_tone_is_its_nearest_semitone_its_cents_given_and_a_gap() {
        let x = file(&[&whole('C').replace("<octave>", "<alter>0.5</alter><octave>")]);
        let (s, closed) = read_checked(&x);
        assert!(closed.iter().any(|c| c.3 == QUARTER_TONE), "{closed:?}");
        let Kind::Pitches(ps) = &s.notes[0].kind else {
            panic!("not a note")
        };
        assert_eq!(ps[0].alter, 1);
        assert_eq!(s.given[&0].cents, vec![Some(-50.0)]);
    }

    #[test]
    fn a_syllable_ending_in_a_space_keeps_the_space_in_its_text() {
        let lyric = "<lyric number=\"1\"><syllabic>single</syllabic><text>la\u{a0} </text></lyric>";
        let x = file(&[&note('C', 4, 8, "whole", lyric)]);
        let (s, closed) = read_checked(&x);
        assert!(closed.is_empty(), "{closed:?}");
        assert_eq!(s.notes[0].lyrics[&1].text, "la\u{a0} ");
        assert!(!s.given.contains_key(&0), "{:?}", s.given);
        let back = crate::musicxml::write(&s).unwrap();
        assert!(back.contains("<text>la\u{a0} </text>"), "{back}");
    }

    #[test]
    fn a_syllable_ending_in_a_line_break_keeps_it_in_its_text() {
        let lyric = |t: &str| {
            format!("<lyric number=\"1\"><syllabic>single</syllabic><text>{t}</text></lyric>")
        };
        let x = file(&[&note(
            'C',
            4,
            8,
            "whole",
            &lyric(
                "Schmer
",
            ),
        )]);
        let (mut s, closed) = read_checked(&x);
        assert!(closed.is_empty(), "{closed:?}");
        assert_eq!(s.notes[0].lyrics[&1].text, "Schmer\n");
        assert!(!s.given.contains_key(&0), "{:?}", s.given);
        s.set_anew(0, 0);
        assert!(splice::write(&s).unwrap().contains(
            "<text>Schmer
</text>"
        ));
        // (a line break, then an empty text: Finale's; the break said, the empty text given)
        let x = file(&[&note(
            'C',
            4,
            8,
            "whole",
            &lyric("Schmer\n").replace("</text>", "</text><text/>"),
        )]);
        let (mut s, closed) = read_checked(&x);
        assert!(closed.is_empty(), "{closed:?}");
        assert_eq!(s.notes[0].lyrics[&1].text, "Schmer\n");
        assert_eq!(s.given[&0].empty_texts, vec![1]);
        s.set_anew(0, 0);
        assert!(splice::write(&s)
            .unwrap()
            .contains("<text>Schmer\n</text><text></text>"));
        // (a line break alone: a gap)
        let x = file(&[&note(
            'C',
            4,
            8,
            "whole",
            &lyric(
                "
",
            ),
        )]);
        let (_, closed) = read_checked(&x);
        assert_eq!(closed[0].3, TEXT_UNSAYABLE);
    }

    #[test]
    fn metadata_of_several_lines_is_said_a_line_at_a_time() {
        let x = file(&[&whole('C')]).replace(
            "<part-list>",
            "<identification><rights>(c) 2001
All rights reserved</rights></identification>
<part-list>",
        );
        let s = read(&x).unwrap();
        assert!(s.header_gaps().is_empty(), "{:?}", s.header_gaps());
        let (text, back) = printed_again(&s);
        assert!(
            text.contains(
                "rights: (c) 2001
rights:+ All rights reserved
"
            ),
            "{text}"
        );
        assert_eq!(back.meta, s.meta);
        // (a line with spaces at its ends: said by its code points, `\u{20}`, and read back)
        let x = file(&[&whole('C')]).replace(
            "<part-list>",
            "<identification><rights>(c) 2001 
All</rights></identification>
<part-list>",
        );
        let s = read(&x).unwrap();
        assert!(s.header_gaps().is_empty(), "{:?}", s.header_gaps());
        let (text, back) = printed_again(&s);
        assert!(text.contains(r"rights: (c) 2001\u{20}"), "{text}");
        assert_eq!(back.meta, s.meta);
    }

    #[test]
    fn two_fingerings_on_one_note_are_a_gap() {
        let f = |a: &str, b: &str| {
            format!("<notations><technical><fingering>{a}</fingering><fingering>{b}</fingering></technical></notations>")
        };
        let x = file(&[&note('C', 4, 8, "whole", &f("2", "5"))]);
        let (_, closed) = read_checked(&x);
        assert_eq!(closed.len(), 1, "{closed:?}");
        assert_eq!(closed[0].3, FINGERS_ON_ONE_NOTE);
    }

    #[test]
    fn a_barline_inside_the_bar_is_said_after_the_note_ending_there() {
        let mid = "<barline location=\"middle\"><bar-style>dotted</bar-style></barline>";
        let half = |s: char| note(s, 4, 4, "half", "");
        let x = file(&[&format!("{}{mid}{}", half('C'), half('D'))]);
        let (mut s, closed) = read_checked(&x);
        assert!(closed.is_empty(), "{closed:?}");
        assert!(s.parts[0].measures[0].given.is_none());
        let (text, _) = printed_again(&s);
        assert!(text.contains(r"c4/2 \barline:dotted d4"), "{text}");
        s.set_anew(0, 0);
        let anew = splice::write(&s).unwrap();
        let at = anew.find(mid).expect("written");
        assert!(anew[..at].contains("<step>C</step>") && !anew[..at].contains("<step>D</step>"));
        // (with a repeat: a gap)
        let rep = "<barline location=\"middle\"><repeat direction=\"forward\"/></barline>";
        let x = file(&[&format!("{}{rep}{}", half('C'), half('D'))]);
        let (_, closed) = read_checked(&x);
        assert_eq!(closed[0].3, MIDDLE_BARLINE);
    }

    #[test]
    fn a_bracket_line_is_a_line_of_dashes_drawn_so() {
        let dir = |t: &str| format!("<direction placement=\"above\">{t}</direction>");
        let dt = |t: &str| format!("<direction-type>{t}</direction-type>");
        let words = dir(&format!(
            "{}{}",
            dt("<words>poco a poco</words>"),
            dt("<bracket type=\"start\" number=\"1\" line-end=\"none\" line-type=\"dotted\"/>")
        ));
        let bare = dir(&dt(
            "<bracket type=\"start\" number=\"1\" line-end=\"down\" line-type=\"solid\" end-length=\"10\"/>",
        ));
        let dashes = dir(&dt("<dashes type=\"start\" number=\"1\"/>"));
        let stop = |b: &str| dir(&dt(b));
        let x = file(&[
            &format!(
                "{words}{}{}",
                whole('C'),
                stop("<bracket type=\"stop\" number=\"1\" line-end=\"none\"/>")
            ),
            &format!(
                "{bare}{}{}",
                whole('D'),
                stop("<bracket type=\"stop\" number=\"1\" line-end=\"up\"/>")
            ),
            &format!(
                "{dashes}{}{}",
                whole('E'),
                stop("<dashes type=\"stop\" number=\"1\"/>")
            ),
        ]);
        let (mut s, closed) = read_checked(&x);
        assert!(closed.is_empty(), "{closed:?}");
        let (text, _) = printed_again(&s);
        assert!(text.contains("^\"poco a poco\"--"), "{text}");
        assert_eq!(text.matches("^\"\"--").count(), 2, "{text}");
        for bi in 0..3 {
            s.set_anew(0, bi);
        }
        let anew = splice::write(&s).unwrap();
        for b in [
            "<bracket type=\"start\" number=\"1\" line-end=\"none\" line-type=\"dotted\"/>",
            "<bracket type=\"stop\" number=\"1\" line-end=\"none\"/>",
            "<bracket type=\"start\" number=\"1\" line-end=\"down\" line-type=\"solid\"/>",
            "<bracket type=\"stop\" number=\"1\" line-end=\"up\"/>",
            "<dashes type=\"start\" number=\"1\"/>",
        ] {
            assert!(anew.contains(b), "{b} in {anew}");
        }
        assert_eq!(anew.matches("<words").count(), 1, "{anew}");
    }

    #[test]
    fn a_part_name_with_a_carriage_return_is_a_header_gap_the_printer_refuses() {
        // (a line break is said, `\n`; a carriage return is not)
        let x = file(&[&whole('C')]).replace("Part 1</part-name>", "Part&#13;1</part-name>");
        let s = read(&x).unwrap();
        assert_eq!(s.header_gaps().len(), 1);
        assert!(s.header_gaps()[0].starts_with("part P1's name"));
        let Err(e) = crate::fmn::print(&s) else {
            panic!("printed")
        };
        assert!(format!("{e}").contains("header gap"), "{e}");
    }

    #[test]
    fn a_rhythm_slash_keeps_its_head_and_its_stem() {
        let slash = |stem: &str| {
            note('B', 4, 2, "quarter", "").replace(
                "<type>quarter</type>",
                &format!("<type>quarter</type><stem>{stem}</stem><notehead>slash</notehead>"),
            )
        };
        let m = [slash("none"), slash("none"), slash("up"), slash("up")].concat();
        let x = file(&[&m]);
        let (s, closed) = read_checked(&x);
        assert!(closed.is_empty(), "{closed:?}");
        assert!((0..4).all(|i| s.notes[i].notehead == Some("slash")));
        assert_eq!(s.given[&0].stem, Some(Stem::None));
        let back = crate::musicxml::write(&s).unwrap();
        assert_eq!(
            back.matches("<stem>none</stem><notehead>slash</notehead>")
                .count(),
            2,
            "{back}"
        );
        assert_eq!(
            back.matches("<stem>up</stem><notehead>slash</notehead>")
                .count(),
            2,
            "{back}"
        );
    }

    #[test]
    fn marks_for_playback_only_are_drawn_hidden_as_given() {
        let hidden =
            "<notations print-object=\"no\"><articulations><staccato/></articulations></notations>";
        let x = file(&[&note('C', 4, 8, "whole", hidden)]);
        let s = read_closed_for(&x, MARKS_UNPRINTED);
        assert!(s.notes[0].articulations.iter().any(|a| a == "staccato"));
        assert!(s.given[&0].notations_hidden);
        let back = crate::musicxml::write(&s).unwrap();
        assert!(
            back.contains("<notations print-object=\"no\"><articulations><staccato/>"),
            "{back}"
        );
    }

    #[test]
    fn a_bracket_over_notes_of_their_own_length_writes_no_ratio_as_given() {
        let start = "<notations><tuplet type=\"start\"><tuplet-actual><tuplet-number>1</tuplet-number></tuplet-actual><tuplet-normal><tuplet-number>1</tuplet-number></tuplet-normal></tuplet></notations>";
        let stop = "<notations><tuplet type=\"stop\"/></notations>";
        let m = [
            note('C', 4, 4, "half", start),
            note('D', 4, 4, "half", stop),
        ]
        .concat();
        let (s, closed) = read_checked(&file(&[&m]));
        assert!(closed.is_empty(), "{closed:?}");
        assert_eq!(s.given[&0].time_modification, Some(None));
        let back = crate::musicxml::write(&s).unwrap();
        assert!(!back.contains("<time-modification>"), "{back}");
    }

    /// The text printed, compiled again: the score it reads to.
    fn printed_again(s: &Score) -> (String, Score) {
        let text = crate::fmn::print(s).expect("printed");
        let (back, _) = crate::fmn::parse(&text).unwrap_or_else(|e| panic!("{e}\n{text}"));
        (text, back)
    }

    /// A slur's stop in one voice at the time another voice's slur of its number starts: it
    /// ends the slur its own number began before (in a third voice), not the one starting at
    /// its time, which `.fmn` cannot say; that one ends later in its own voice.
    #[test]
    fn a_slur_from_a_grace_note_to_another_voices_grace_note_at_once_is_a_gap() {
        let slur = |t: &str| format!("<notations><slur type=\"{t}\" number=\"1\"/></notations>");
        let grace = |step: char, voice: u8, more: &str| {
            format!("<note><grace slash=\"yes\"/><pitch><step>{step}</step><octave>4</octave></pitch><voice>{voice}</voice><type>eighth</type>{more}</note>")
        };
        let v2 = |n: String| n.replace("<voice>1</voice>", "<voice>2</voice>");
        let m = format!(
            "{}{}<backup><duration>8</duration></backup>{}{}",
            grace('B', 1, &slur("start")),
            whole('C'),
            grace('G', 2, &slur("stop")),
            v2(whole('E')),
        );
        let (_, c) = read_checked(&file(&[&m]));
        let c: Vec<_> = c.iter().map(|c| (c.1, c.3.as_str())).collect();
        assert_eq!(c, [(0, SLUR_AT_ONCE)]);
    }

    /// Such a slur in two bars: each bar closed, and the first one's start taken with its stop,
    /// not left open for the second bar's stop to end bars on in another voice (jcw4smb1g4).
    #[test]
    fn a_slur_at_once_takes_its_start_with_it() {
        let slur = |t: &str| format!("<notations><slur type=\"{t}\" number=\"1\"/></notations>");
        let grace = |step: char, voice: u8, more: &str| {
            format!("<note><grace slash=\"yes\"/><pitch><step>{step}</step><octave>4</octave></pitch><voice>{voice}</voice><type>eighth</type>{more}</note>")
        };
        let v2 = |n: String| n.replace("<voice>1</voice>", "<voice>2</voice>");
        let m = format!(
            "{}{}<backup><duration>8</duration></backup>{}{}",
            grace('B', 1, &slur("start")),
            whole('C'),
            grace('G', 2, &slur("stop")),
            v2(whole('E')),
        );
        let (s, c) = read_checked(&file(&[&m, &m]));
        let c: Vec<_> = c.iter().map(|c| (c.1, c.3.as_str())).collect();
        assert_eq!(c, [(0, SLUR_AT_ONCE), (1, SLUR_AT_ONCE)]);
        assert!(s.spans.iter().all(|sp| sp.kind != SpanKind::Slur));
        crate::fmn::print(&s).expect("printed");
    }

    /// A stop at the time of a slur another voice starts (not said), and a grace note's start
    /// in a third voice at that time written after it: the grace note's slur onto the stop's
    /// note, in each bar; the grace note's start is not left open for the next bar's stop
    /// (wp002n5a27, 7214p4n46d).
    #[test]
    fn a_grace_notes_slur_onto_a_stop_at_another_voices_start_is_said_in_its_bar() {
        let slur = |t: &str| format!("<notations><slur type=\"{t}\" number=\"1\"/></notations>");
        let v = |n: String, voice: u8| {
            n.replace("<voice>1</voice>", &format!("<voice>{voice}</voice>"))
        };
        let back = "<backup><duration>8</duration></backup>";
        let grace = format!("<note><grace/><pitch><step>F</step><octave>3</octave></pitch><voice>3</voice><type>quarter</type>{}</note>", slur("start"));
        let m = format!(
            "{}{}<note><rest/><duration>4</duration><voice>1</voice><type>half</type></note>{back}{}{back}{grace}{}",
            note('C', 5, 2, "quarter", &slur("start")),
            note('D', 5, 2, "quarter", &slur("stop")),
            v(note('A', 4, 8, "whole", &slur("stop")), 2),
            v(note('F', 3, 8, "whole", ""), 3),
        );
        let x = file(&[&m, &m]);
        let (s, c) = read_checked(&x);
        assert!(c.is_empty(), "{c:?}");
        let slurs = |s: &Score| -> Vec<(char, bool, char)> {
            let mut v: Vec<_> = s
                .spans
                .iter()
                .filter(|sp| sp.kind == SpanKind::Slur)
                .map(|sp| {
                    let a = sp.start.note().unwrap();
                    let z = sp.end.as_ref().and_then(Anchor::note).unwrap();
                    let step = |n: EventId| match &s.notes[n].kind {
                        Kind::Pitches(ps) => ps[0].step,
                        _ => '-',
                    };
                    (step(a), s.notes[a].grace.is_some(), step(z))
                })
                .collect();
            v.sort();
            v
        };
        let want = vec![
            ('C', false, 'D'),
            ('C', false, 'D'),
            ('F', true, 'A'),
            ('F', true, 'A'),
        ];
        assert_eq!(slurs(&s), want);
        assert!(s.lone_notes.is_empty());
        let (text, again) = printed_again(&s);
        assert_eq!(slurs(&again), want, "{text}");
        assert_eq!(text.matches("(>").count(), 2, "{text}");
        assert!(!text.contains(":open") && !text.contains(":end"), "{text}");
    }

    #[test]
    fn a_slurs_stop_takes_the_one_begun_before_not_one_starting_at_its_time() {
        let slur = |t: &str| format!("<notations><slur type=\"{t}\" number=\"1\"/></notations>");
        let v = |n: String, voice: u8| {
            n.replace("<voice>1</voice>", &format!("<voice>{voice}</voice>"))
        };
        let q = |step: char, octave: i8, more: &str, voice: u8| {
            v(note(step, octave, 2, "quarter", more), voice)
        };
        let back = "<backup><duration>8</duration></backup>";
        let rest = |dur: u32, kind: &str, voice: u8| {
            format!("<note><rest/><duration>{dur}</duration><voice>{voice}</voice><type>{kind}</type></note>")
        };
        let m = format!(
            "{}{}{}{}{back}{}{}{back}{}{}{}{}",
            q('C', 5, "", 1),
            q('D', 5, "", 1),
            q('E', 5, &slur("start"), 1),
            q('F', 5, &slur("stop"), 1),
            v(note('A', 4, 4, "half", &slur("start")), 2),
            rest(4, "half", 2),
            q('C', 4, "", 3),
            q('D', 4, "", 3),
            q('E', 4, &slur("stop"), 3),
            rest(2, "quarter", 3),
        );
        let x = file(&[&m]);
        let (s, c) = read_checked(&x);
        assert!(c.is_empty(), "{c:?}");
        assert_eq!(splice::write(&s).unwrap(), x);
        let step = |a: &Anchor| match a.note().map(|n| &s.notes[n].kind) {
            Some(Kind::Pitches(ps)) => ps[0].step,
            _ => '-',
        };
        let mut slurs: Vec<(char, char)> = s
            .spans
            .iter()
            .filter(|sp| sp.kind == SpanKind::Slur)
            .map(|sp| (step(&sp.start), sp.end.as_ref().map_or('-', step)))
            .collect();
        slurs.sort();
        assert_eq!(slurs, [('A', 'E'), ('E', 'F')]);
        let (text, _) = printed_again(&s);
        assert!(text.contains("a4/2("), "{text}");
        // with no slur begun before it, the stop is one at the time of the start: a gap; the
        // start still ends in its own voice
        let alone = x.replace(&format!("half</type>{}", slur("start")), "half</type>");
        assert_ne!(alone, x);
        let (s, c) = read_checked(&alone);
        assert_eq!(c.len(), 1, "{c:?}");
        assert_eq!((c[0].1, c[0].3.as_str()), (0, SLUR_AT_ONCE));
        assert_eq!(splice::write(&s).unwrap(), alone);
        assert_eq!(
            s.spans
                .iter()
                .filter(|sp| sp.kind == SpanKind::Slur)
                .count(),
            1
        );
        crate::fmn::print(&s).expect("printed");
    }

    /// The first part's tempo at the bar's start moved by an `<offset>`: its voice's mark with
    /// the offset, as the same mark of another part is, not the bar's tempo without it.
    #[test]
    fn a_tempo_moved_by_an_offset_keeps_it_in_the_first_part_too() {
        let tempo = "<direction placement=\"above\"><direction-type><metronome><beat-unit>eighth</beat-unit><per-minute>69</per-minute></metronome></direction-type><offset>3</offset><sound tempo=\"35\"/></direction>";
        let x = file_parts(&[
            &[&format!("{tempo}{}", whole('C'))],
            &[&format!("{tempo}{}", whole('E'))],
        ]);
        let (s, c) = read_checked(&x);
        assert!(c.is_empty(), "{c:?}");
        assert_eq!(splice::write(&s).unwrap(), x);
        assert!(s.tempo.is_none() && s.bars[0].tempo.is_none());
        let offsets: Vec<_> = s.given_marks.values().filter_map(|g| g.offset).collect();
        assert_eq!(offsets, [(Q::new(3, 2), false), (Q::new(3, 2), false)]);
        let text = crate::fmn::print(&s).expect("printed");
        let lines: Vec<&str> = text.lines().filter(|l| l.contains("\\tempo")).collect();
        assert_eq!(lines.len(), 2, "{text}");
        let mark = |l: &str| l.split_whitespace().nth(1).map(str::to_owned);
        assert_eq!(mark(lines[0]), mark(lines[1]), "{text}");
    }

    /// A tie onto a grace note written at the bar's end, after a note that fills the bar
    /// (as Sibelius writes it): one tie, `~g`, the grace note not struck again.
    #[test]
    fn a_tie_onto_a_grace_note_at_the_bars_end_is_one() {
        let start = "<tie type=\"start\"/><notations><tied type=\"start\"/></notations>";
        let a = note('C', 5, 8, "whole", start);
        let g = "<note><grace/><pitch><step>C</step><octave>5</octave></pitch><tie type=\"stop\"/><voice>1</voice><type>eighth</type><notations><tied type=\"stop\"/></notations></note>";
        let x = file(&[&format!("{a}{g}"), &whole('D')]);
        let (s, c) = read_checked(&x);
        assert!(c.is_empty(), "{c:?}");
        assert_eq!(splice::write(&s).unwrap(), x);
        let (text, back) = printed_again(&s);
        assert!(text.contains("c5/1~g g:c5/8"), "{text}");
        assert!(!text.contains(":open") && !text.contains(":end"), "{text}");
        let heard = crate::sound::heard(&back);
        assert_eq!(heard.iter().filter(|h| h.midi == 72).count(), 2);
        assert!(
            heard
                .iter()
                .any(|h| h.grace.is_some() && h.tied_into.is_some()),
            "{heard:?}"
        );
    }

    #[test]
    fn a_tie_onto_the_grace_note_its_voice_goes_on_with_is_said() {
        // F4 tied onto the grace note F4 its voice goes on with, then F4 untied
        let tie = |t: &str| format!("<tie type=\"{t}\"/>");
        let tied = |t: &str| format!("<notations><tied type=\"{t}\"/></notations>");
        let a = note(
            'F',
            4,
            2,
            "quarter",
            &format!("{}{}", tie("start"), tied("start")),
        )
        .replace(
            "<duration>2</duration><voice>1</voice><type>quarter</type><tie type=\"start\"/>",
            "<duration>2</duration><tie type=\"start\"/><voice>1</voice><type>quarter</type>",
        );
        let g = format!(
            "<note><grace/><pitch><step>F</step><octave>4</octave></pitch><tie type=\"stop\"/><voice>1</voice><type>16th</type>{}</note>",
            tied("stop")
        );
        let b = note('F', 4, 2, "quarter", "");
        let r = "<note><rest/><duration>4</duration><voice>1</voice><type>half</type></note>";
        let x = file(&[&format!("{a}{g}{b}{r}")]);
        let (s, closed) = read_checked(&x);
        assert!(closed.is_empty(), "{closed:?}");
        let (text, again) = printed_again(&s);
        assert!(text.contains("f4/4~g g:f4/16"), "{text}");
        let into_grace = |s: &Score| {
            s.spans
                .iter()
                .filter(|sp| sp.kind == SpanKind::Tie(TieWay::Next))
                .filter_map(|sp| match sp.end {
                    Some(Anchor::Pitch(n, _)) => Some(s.notes[n].grace.is_some()),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(into_grace(&s), vec![true]);
        assert_eq!(into_grace(&again), vec![true], "{text}");
    }

    #[test]
    fn a_tie_drawn_alone_is_the_tie_its_sound_left_out_as_given() {
        let a = note(
            'C',
            4,
            8,
            "whole",
            "<notations><tied type=\"start\"/></notations>",
        );
        let b = note(
            'C',
            4,
            8,
            "whole",
            "<notations><tied type=\"stop\"/></notations>",
        );
        let x = file(&[&a, &b]);
        let (mut s, c) = read_checked(&x);
        assert!(c.is_empty(), "{c:?}");
        let ties: Vec<_> = s
            .spans
            .iter()
            .filter(|t| t.kind == SpanKind::Tie(TieWay::Next))
            .collect();
        assert_eq!(ties.len(), 1);
        let Kind::Pitches(ps) = &s.notes[0].kind else {
            panic!("a note")
        };
        assert!(ps[0].tie);
        for pi in 0..1 {
            for bi in 0..2 {
                s.set_anew(pi, bi);
            }
        }
        let back = splice::write(&s).unwrap();
        assert!(!back.contains("<tie "), "{back}");
        assert_eq!(back.matches("<tied type=").count(), 2, "{back}");
        // (.fmn says the tie; compiled, it sounds)
        let (text, again) = printed_again(&s);
        assert!(text.contains("c4/1~"), "{text}");
        assert!(crate::musicxml::write(&again)
            .unwrap()
            .contains("<tie type=\"start\"/>"));
    }

    #[test]
    fn a_tie_onto_another_spelling_is_said_and_read() {
        let a = note('E', 4, 8, "whole", "<tie type=\"start\"/><accidental>flat</accidental><notations><tied type=\"start\"/></notations>")
            .replace("<octave>", "<alter>-1</alter><octave>");
        let b = sharp(note('D', 4, 8, "whole", "<tie type=\"stop\"/><accidental>sharp</accidental><notations><tied type=\"stop\"/></notations>"));
        let x = file(&[&a, &b]);
        let (s, c) = read_checked(&x);
        assert!(c.is_empty(), "{c:?}");
        let tie = s
            .spans
            .iter()
            .find(|t| matches!(t.kind, SpanKind::Tie(_)))
            .expect("a tie");
        assert_eq!(tie.start, Anchor::Pitch(0, ('E', -1, 4)));
        assert_eq!(tie.end, Some(Anchor::Pitch(1, ('D', 1, 4))));
        let (text, again) = printed_again(&s);
        assert!(
            text.contains("P1: ef4/1~=\n") && text.contains("P1: ds4/1\n"),
            "{text}"
        );
        let tie = again
            .spans
            .iter()
            .find(|t| matches!(t.kind, SpanKind::Tie(_)))
            .expect("a tie");
        assert_eq!(tie.end, Some(Anchor::Pitch(1, ('D', 1, 4))));
        let xml = crate::musicxml::write(&again).unwrap();
        assert!(xml.contains("<accidental>sharp</accidental>"), "{xml}");
        // (written plainly, `~` onto another spelling is refused as ever)
        assert!(crate::fmn::parse(&text.replace("~=", "~")).is_err());
    }
    #[test]
    fn a_metronome_mark_without_a_plain_number_is_said() {
        let dir = |types: &str, sound: &str| {
            format!("<direction placement=\"above\">{types}{sound}<staff>1</staff></direction>")
        };
        let mt = |inner: &str, parens: &str| {
            format!("<direction-type><metronome parentheses=\"{parens}\">{inner}</metronome></direction-type>")
        };
        let words = |w: &str| format!("<direction-type><words>{w}</words></direction-type>");
        // (the direction, the bar's fmn, the metronome written, the sound written)
        let forms = [
            (
                dir(
                    &format!(
                        "{}{}{}",
                        words("Bewegt ("),
                        mt("<beat-unit>quarter</beat-unit><per-minute></per-minute>", "no"),
                        words("ca 72)")
                    ),
                    "<sound tempo=\"72\"/>",
                ),
                "\\tempo:\"Bewegt (\":4=_!:4=72",
                "<metronome><beat-unit>quarter</beat-unit><per-minute></per-minute></metronome>",
                "<sound tempo=\"72\"/>",
            ),
            (
                dir(
                    &mt(
                        "<beat-unit>quarter</beat-unit><beat-unit>quarter</beat-unit><beat-unit-dot/>",
                        "yes",
                    ),
                    "<sound tempo=\"100\"/>",
                ),
                "\\tempo:(4=/4.)!:4=100",
                "<metronome parentheses=\"yes\"><beat-unit>quarter</beat-unit><beat-unit>quarter</beat-unit><beat-unit-dot/></metronome>",
                "<sound tempo=\"100\"/>",
            ),
            (
                dir(
                    &mt(
                        "<beat-unit>quarter</beat-unit><beat-unit-dot/><beat-unit-dot/><per-minute>132</per-minute>",
                        "yes",
                    ),
                    "",
                ),
                "\\tempo:(4..=132)!",
                "<metronome parentheses=\"yes\"><beat-unit>quarter</beat-unit><beat-unit-dot/><beat-unit-dot/><per-minute>132</per-minute></metronome>",
                "<sound tempo=\"231\"/>",
            ),
            (
                dir(
                    &mt(
                        "<beat-unit>half</beat-unit><beat-unit>quarter</beat-unit>",
                        "no",
                    ),
                    "",
                ),
                "\\tempo:2=/4!",
                "<metronome><beat-unit>half</beat-unit><beat-unit>quarter</beat-unit></metronome>",
                "",
            ),
        ];
        for (d, fmn, metronome, sound) in &forms {
            let half = |c: char| note(c, 4, 4, "half", "");
            let x = file(&[&whole('C'), &format!("{}{d}{}", half('C'), half('D'))]);
            // (mid-bar, so it is the bar's mark, not its frame's)
            let (s, c) = read_checked(&x);
            assert!(c.is_empty(), "{c:?}\n{d}");
            let (text, again) = printed_again(&s);
            assert!(text.contains(fmn), "{fmn}\n{text}");
            let xml = crate::musicxml::write(&again).unwrap();
            assert!(xml.contains(metronome), "{metronome}\n{xml}");
            let bar = &xml[xml.find("<measure number=\"2\"").unwrap()..];
            if sound.is_empty() {
                assert!(!bar.contains("<sound tempo"), "{xml}");
            } else {
                assert!(bar.contains(sound), "{sound}\n{xml}");
            }
        }
        // the same at the start: the frame's tempo line
        let (d, _, metronome, _) = &forms[0];
        let x = file(&[&format!("{d}{}", whole('C'))]);
        let (s, c) = read_checked(&x);
        assert!(c.is_empty(), "{c:?}");
        let (text, again) = printed_again(&s);
        assert!(text.contains("tempo \"Bewegt (\" 4=_! 4=72\n"), "{text}");
        let xml = crate::musicxml::write(&again).unwrap();
        assert!(
            xml.contains(metronome) && xml.contains("<sound tempo=\"72\"/>"),
            "{xml}"
        );
        // a mark of these forms is printed, and a tempo played beside follows a printed mark
        let line = "tempo \"Bewegt (\" 4=_! 4=72\n";
        for bad in ["4=_", "4=72 4=80", "(4=72)", "4=/4", "4=_! 4=72!"] {
            let t = text.replace(line, &format!("tempo \"x\" {bad}\n"));
            assert!(crate::fmn::parse(&t).is_err(), "{bad}");
        }
        // a printed number with another tempo played beside it
        let t = text.replace(line, "tempo \"Andante\" 4=66! 4=72\n");
        let (s, _) = crate::fmn::parse(&t).expect("parsed");
        let xml = crate::musicxml::write(&s).unwrap();
        assert!(
            xml.contains("<per-minute>66</per-minute>") && xml.contains("<sound tempo=\"72\"/>")
        );
        let again = crate::fmn::print(&s).unwrap();
        assert!(again.contains("tempo \"Andante\" 4=66! 4=72\n"), "{again}");
    }
    #[test]
    fn the_marks_of_one_direction_are_written_in_one() {
        let half = |c: char| note(c, 4, 4, "half", "");
        let words = |w: &str| format!("<direction-type><words>{w}</words></direction-type>");
        let one = format!(
            "<direction placement=\"below\">{}<direction-type><dynamics><p/></dynamics></direction-type>{}</direction>",
            words("sempre"),
            words("dolce")
        );
        let tempo = format!(
            "<direction placement=\"above\">{}<direction-type><metronome><beat-unit>quarter</beat-unit><per-minute>66</per-minute></metronome></direction-type>{}<sound tempo=\"72\"/></direction>",
            words("Andante. ("),
            words(".)")
        );
        let x = file(&[
            &format!("{tempo}{}", whole('C')),
            &format!("{}{one}{}", half('C'), half('D')),
        ]);
        let (s, c) = read_checked(&x);
        assert!(c.is_empty(), "{c:?}");
        let xml = crate::musicxml::write(&s).unwrap();
        let directions: Vec<&str> = xml
            .split("<direction ")
            .skip(1)
            .map(|d| &d[..d.find("</direction>").unwrap()])
            .collect();
        assert_eq!(directions.len(), 2, "{xml}");
        let [a, b] = [directions[0], directions[1]];
        assert!(
            a.contains("Andante. (")
                && a.contains("<per-minute>66</per-minute>")
                && a.contains(".)</words>")
                && a.contains("<sound tempo=\"72\"/>"),
            "{a}"
        );
        assert!(
            a.find("<metronome").unwrap() < a.find(".)</words>").unwrap(),
            "{a}"
        );
        assert!(
            b.contains("sempre") && b.contains("<p/>") && b.contains("dolce"),
            "{b}"
        );
        // and the printed text says the same marks (the grouping is a drawing choice)
        let (text, again) = printed_again(&s);
        assert!(text.contains("tempo \"Andante. (\" 4=66! 4=72\n"), "{text}");
        let xml = crate::musicxml::write(&again).unwrap();
        assert!(xml.contains("sempre") && xml.contains("dolce") && xml.contains(".)"));
    }
    #[test]
    fn words_as_a_dynamic_are_said() {
        let half = |c: char| note(c, 4, 4, "half", "");
        let dynamics = |inner: &str, sound: &str| {
            format!("<direction placement=\"below\"><direction-type><dynamics>{inner}</dynamics></direction-type>{sound}</direction>")
        };
        let a = dynamics(
            "<other-dynamics>dolce</other-dynamics>",
            "<sound dynamics=\"54.44\"/>",
        );
        let b = dynamics("<other-dynamics>più f</other-dynamics>", "");
        let c = dynamics("<p/><other-dynamics>sub.</other-dynamics>", "");
        let x = file(&[&format!("{a}{}{b}{c}{}", half('C'), half('D'))]);
        let (s, closed) = read_checked(&x);
        assert!(closed.is_empty(), "{closed:?}");
        let (text, again) = printed_again(&s);
        for said in ["\\dyn:dolce:54.44", "\\dyn:\"più f\"", "\\p", "\\dyn:sub."] {
            assert!(text.contains(said), "{said}\n{text}");
        }
        let xml = crate::musicxml::write(&s).unwrap();
        for written in [
            "<other-dynamics>dolce</other-dynamics>",
            "<sound dynamics=\"54.44\"/>",
            "<other-dynamics>più f</other-dynamics>",
            "<dynamics><p/></dynamics>",
            "<other-dynamics>sub.</other-dynamics>",
        ] {
            assert!(xml.contains(written), "{written}\n{xml}");
        }
        let xml = crate::musicxml::write(&again).unwrap();
        assert!(
            xml.contains("<other-dynamics>più f</other-dynamics>"),
            "{xml}"
        );
        // a dynamic MusicXML has an element for, written as words: that dynamic, drawn as
        // words; and the sound of a direction of two dynamics, kept with the first
        let x = file(&[&format!(
            "{}{}",
            dynamics(
                "<other-dynamics>mf</other-dynamics><other-dynamics> sost.</other-dynamics>",
                "<sound dynamics=\"140\"/>"
            ),
            whole('C')
        )]);
        let (s, closed) = read_checked(&x);
        assert!(closed.is_empty(), "{closed:?}");
        let (text, _) = printed_again(&s);
        assert!(text.contains("\\mf:140 \\dyn:\" sost.\""), "{text}");
        assert!(s.given_marks.values().any(|g| g.dynamic_as_words));
        assert_eq!(
            s.loudness
                .values()
                .map(|l| l.to_string())
                .collect::<Vec<_>>(),
            ["140"]
        );
        let xml = crate::musicxml::write(&s).unwrap();
        assert!(xml.contains("<other-dynamics>mf</other-dynamics>"), "{xml}");
        assert!(xml.contains("<sound dynamics=\"140\"/>"), "{xml}");
    }
    #[test]
    fn a_rest_not_printed_keeps_its_marks() {
        let a = note(
            'C',
            4,
            4,
            "half",
            "<notations><slur type=\"start\" number=\"1\"/></notations>",
        );
        let b = "<note print-object=\"no\"><rest/><duration>4</duration><voice>1</voice><type>half</type><notations><slur type=\"stop\" number=\"1\"/><fermata type=\"upright\"/></notations></note>";
        let x = file(&[&format!("{a}{b}")]);
        let (s, c) = read_checked(&x);
        assert!(c.is_empty(), "{c:?}");
        // (a rest that is not printed: said so, `-hidden` first of its marks)
        assert_eq!(s.notes[1].articulations[0], "hidden");
        assert!(!s.given.contains_key(&1), "{:?}", s.given);
        let (text, again) = printed_again(&s);
        assert!(text.contains("c4/2( r)-hidden-fermata"), "{text}");
        assert!(crate::musicxml::write(&again)
            .unwrap()
            .contains("<note print-object=\"no\"><rest/>"));
        let xml = crate::musicxml::write(&s).unwrap();
        assert!(
            xml.contains("<note print-object=\"no\"><rest/>")
                && xml.contains("<slur type=\"stop\"")
                && xml.contains("<fermata"),
            "{xml}"
        );
    }

    /// A line with one end missing from the file, said alone at the end it has: a line of
    /// dashes to nothing and from nothing (`--:open`, `\--:end`), a slur's (`(:open`, `):end`),
    /// an ottava line's end (`\loco:end`), a trill line to nothing (`-trstart:open`). Nothing is
    /// closed, and the file is written back as it is.
    #[test]
    fn a_line_with_one_end_missing_is_said_alone() {
        let dt = |t: &str| {
            format!(
                "<direction placement=\"below\"><direction-type>{t}</direction-type></direction>"
            )
        };
        let words = "<direction placement=\"below\"><direction-type><words font-style=\"italic\">cresc.</words></direction-type><direction-type><dashes type=\"start\" number=\"1\"/></direction-type></direction>";
        let slur = |t: &str| format!("<notations><slur type=\"{t}\" number=\"1\"/></notations>");
        let trill = "<notations><ornaments><trill-mark/><wavy-line type=\"start\" number=\"1\"/></ornaments></notations>";
        let x = file(&[
            &format!("{words}{}", note('C', 4, 8, "whole", &slur("stop"))),
            &format!(
                "{}{}",
                dt("<octave-shift type=\"stop\" size=\"8\" number=\"1\"/>"),
                note('D', 4, 8, "whole", trill)
            ),
            &format!(
                "{}{}",
                dt("<dashes type=\"stop\" number=\"2\"/>"),
                note('E', 4, 8, "whole", &slur("start"))
            ),
        ]);
        let (mut s, closed) = read_checked(&x);
        assert!(closed.is_empty(), "{closed:?}");
        assert_eq!(splice::write(&s).unwrap(), x);
        let (text, _) = printed_again(&s);
        for said in [
            "\"cresc.\"--:open c4/1):end",
            "\\loco:end d4/1-trstart:open",
            "\\--:end e4/1(:open",
        ] {
            assert!(text.contains(said), "{said} in {text}");
        }
        for bi in 0..3 {
            s.set_anew(0, bi);
        }
        let anew = splice::write(&s).unwrap();
        for b in [
            "<dashes type=\"start\" number=\"16\"/>",
            "<slur type=\"stop\" number=\"15\"/>",
            "<octave-shift type=\"stop\" size=\"8\" number=\"15\"/>",
            "<wavy-line type=\"start\" number=\"16\"/>",
            "<dashes type=\"stop\" number=\"15\"/>",
            "<slur type=\"start\" number=\"16\"/>",
        ] {
            assert!(anew.contains(b), "{b} in {anew}");
        }
    }

    /// Two ottava lines of one number open at once on a staff (a second start before the first's
    /// stop): `.fmn` opens a staff's line over none, so both bars are closed, by name.
    #[test]
    fn two_ottava_lines_open_at_once_on_a_staff_are_a_gap() {
        let dt = |t: &str| {
            format!(
                "<direction placement=\"above\"><direction-type>{t}</direction-type></direction>"
            )
        };
        let x = file(&[
            &format!(
                "{}{}",
                dt("<octave-shift type=\"down\" size=\"8\" number=\"1\"/>"),
                whole('C')
            ),
            &format!(
                "{}{}{}",
                dt("<octave-shift type=\"down\" size=\"8\" number=\"1\"/>"),
                whole('D'),
                dt("<octave-shift type=\"stop\" size=\"8\" number=\"1\"/>")
            ),
        ]);
        let (_, c) = read_checked(&x);
        let c: Vec<_> = c.iter().map(|c| (c.1, c.3.as_str())).collect();
        assert_eq!(c, [(0, OTTAVA_TWICE), (1, OTTAVA_TWICE)]);
    }

    #[test]
    fn two_lines_of_dashes_open_at_once_on_a_staff() {
        let dashes = |w: &str, k: u8| {
            format!("<direction placement=\"below\"><direction-type><words>{w}</words></direction-type><direction-type><dashes type=\"start\" number=\"{k}\"/></direction-type></direction>")
        };
        let stop = |k: u8| {
            format!("<direction><direction-type><dashes type=\"stop\" number=\"{k}\"/></direction-type></direction>")
        };
        let x = file(&[
            &format!(
                "{}{}{}{}",
                dashes("dim.", 1),
                dashes("rit.", 2),
                whole('C'),
                stop(1)
            ),
            &format!("{}{}", whole('D'), stop(2)),
        ]);
        let (s, c) = read_checked(&x);
        assert!(c.is_empty(), "{c:?}");
        let (text, again) = printed_again(&s);
        let xml = crate::musicxml::write(&again).unwrap();
        assert_eq!(
            xml.matches("<dashes type=\"start\"").count(),
            2,
            "{text}\n{xml}"
        );
        assert_eq!(
            xml.matches("<dashes type=\"stop\"").count(),
            2,
            "{text}\n{xml}"
        );
    }
    #[test]
    fn a_tie_into_another_voice_where_its_own_goes_on_with_the_pitch_later() {
        // voice 2's A tied into bar 2 lands on voice 1's A at the bar's start, though voice 2
        // has an A of its own later in the bar (the parser would land a plain `~` there)
        let v = |n: String, voice: u8| {
            n.replace("<voice>1</voice>", &format!("<voice>{voice}</voice>"))
        };
        let back = "<backup><duration>8</duration></backup>";
        let hidden = "<note print-object=\"no\"><rest/><duration>4</duration><voice>2</voice><type>half</type></note>";
        let x = file(&[
            &format!(
                "{}{back}{}",
                whole('C'),
                v(
                    note(
                        'A',
                        3,
                        8,
                        "whole",
                        "<tie type=\"start\"/><notations><tied type=\"start\"/></notations>"
                    ),
                    2
                )
            ),
            &format!(
                "{}{back}{hidden}{}",
                note(
                    'A',
                    3,
                    8,
                    "whole",
                    "<tie type=\"stop\"/><notations><tied type=\"stop\"/></notations>"
                ),
                v(note('A', 3, 4, "half", ""), 2)
            ),
        ]);
        let (s, c) = read_checked(&x);
        assert!(c.is_empty(), "{c:?}");
        let (text, again) = printed_again(&s);
        let xml = crate::musicxml::write(&again).unwrap();
        let bar = &xml[xml.find("<measure number=\"2\"").unwrap()..];
        let first = &bar[bar.find("<note").unwrap()..];
        let first = &first[..first.find("</note>").unwrap()];
        assert!(first.contains("<tie type=\"stop\"/>"), "{text}\n{xml}");
    }
    /// Each tie's two notes' onsets, in time order.
    fn tie_onsets(s: &Score) -> Vec<(Q, Q)> {
        let mut v: Vec<(Q, Q)> = s
            .spans
            .iter()
            .filter(|sp| matches!(sp.kind, SpanKind::Tie(_)))
            .map(|sp| {
                let a = sp.start.note().unwrap();
                let z = sp.end.as_ref().and_then(Anchor::note).unwrap();
                (s.notes[a].onset, s.notes[z].onset)
            })
            .collect();
        let f = |q: Q| q.n() as f64 / q.d() as f64;
        v.sort_by(|x, y| (f(x.0), f(x.1)).partial_cmp(&(f(y.0), f(y.1))).unwrap());
        v
    }

    fn tied(n: String, voice: u8, types: &[&str]) -> String {
        let mut t = String::new();
        let mut d = String::from("<notations>");
        for k in types {
            t.push_str(&format!("<tie type=\"{k}\"/>"));
            d.push_str(&format!("<tied type=\"{k}\"/>"));
        }
        d.push_str("</notations>");
        n.replace("<voice>1</voice>", &format!("<voice>{voice}</voice>"))
            .replace("</type>", &format!("</type>{t}{d}"))
    }

    #[test]
    fn a_tie_into_another_voice_where_it_ends_is_not_taken_by_its_own_voices_later_note() {
        // voice 2's E tied into bar 2 lands on voice 1's E at the bar's start, whose tie lands
        // on voice 2's E at the half: voice 2's later E is not the first tie's end
        let back = "<backup><duration>8</duration></backup>";
        let rest = |voice: u8| {
            format!(
                "<note><rest/><duration>4</duration><voice>{voice}</voice><type>half</type></note>"
            )
        };
        let x = file(&[
            &format!(
                "{}{back}{}{}",
                whole('C'),
                rest(2),
                tied(note('E', 4, 4, "half", ""), 2, &["start"])
            ),
            &format!(
                "{}{}{back}{}{}",
                tied(note('E', 4, 4, "half", ""), 1, &["stop", "start"]),
                note('C', 5, 4, "half", ""),
                rest(2),
                tied(note('E', 4, 4, "half", ""), 2, &["stop"])
            ),
        ]);
        let (s, c) = read_checked(&x);
        assert!(c.is_empty(), "{c:?}");
        let two = Q::new(2, 1);
        assert_eq!(tie_onsets(&s), vec![(Q::ZERO, two), (two, Q::ZERO)]);
        let (text, again) = printed_again(&s);
        assert_eq!(tie_onsets(&again), tie_onsets(&s), "{text}");
    }

    #[test]
    fn a_tie_pairs_along_the_files_voice_whatever_line_it_is_in_a_bar() {
        // the file's voice 5 is staff 2's first line in bars 1 and 3, its second in bar 2
        // (voice 2 comes onto staff 2 there): its ties go bar to bar along voice 5
        let two = |n: String, voice: u8| {
            n.replace(
                "<voice>1</voice>",
                &format!("<voice>{voice}</voice><staff>2</staff>"),
            )
        };
        let back = "<backup><duration>8</duration></backup>";
        let piano = |body: &str| body.to_string();
        let attrs = "<attributes><divisions>2</divisions><key><fifths>0</fifths></key><time><beats>4</beats><beat-type>4</beat-type></time><staves>2</staves><clef number=\"1\"><sign>G</sign><line>2</line></clef><clef number=\"2\"><sign>F</sign><line>4</line></clef></attributes>";
        let c3 = |types: &[&str]| {
            let n = note('C', 3, 8, "whole", "");
            if types.is_empty() {
                two(n, 5)
            } else {
                two(tied(n, 1, types), 5)
            }
        };
        let x = file(&[
            &piano(&format!("{}{back}{}", whole('C'), c3(&["start"]))),
            &piano(&format!(
                "{}{back}{}{back}{}",
                whole('D'),
                two(note('E', 3, 8, "whole", ""), 2),
                c3(&["stop", "start"])
            )),
            &piano(&format!("{}{back}{}", whole('E'), c3(&["stop"]))),
        ])
        .replace(
            "<attributes><divisions>2</divisions><key><fifths>0</fifths></key><time><beats>4</beats><beat-type>4</beat-type></time><clef><sign>G</sign><line>2</line></clef></attributes>",
            attrs,
        );
        let (s, c) = read_checked(&x);
        assert!(c.is_empty(), "{c:?}");
        let ties: Vec<(usize, usize)> = s
            .spans
            .iter()
            .filter(|sp| matches!(sp.kind, SpanKind::Tie(_)))
            .map(|sp| {
                (
                    sp.start.note().unwrap(),
                    sp.end.as_ref().and_then(Anchor::note).unwrap(),
                )
            })
            .collect();
        assert_eq!(ties.len(), 2, "{ties:?}");
        // (each tie from one bar's C3 to the next's)
        let bar_of = |n: usize| {
            (0..3)
                .find(|b| {
                    s.parts[0].measures[*b]
                        .voices
                        .values()
                        .flatten()
                        .any(|i| matches!(i, Item::Note(m) if *m == n))
                })
                .unwrap()
        };
        let bars: Vec<(usize, usize)> =
            ties.iter().map(|(a, z)| (bar_of(*a), bar_of(*z))).collect();
        assert_eq!(bars, vec![(0, 1), (1, 2)]);
        let (text, again) = printed_again(&s);
        assert_eq!(tie_onsets(&again).len(), 2, "{text}");
    }

    #[test]
    fn a_chords_pitches_drawn_apart_and_heads_in_parentheses_are_said() {
        let chord = |n: String| n.replace("<pitch>", "<chord/><pitch>");
        let paren = "<notehead parentheses=\"yes\">normal</notehead>";
        let a = note('C', 4, 4, "half", "");
        let b = chord(note('E', 4, 4, "half", "<notehead>x</notehead>"));
        let c = chord(note('G', 4, 4, "half", paren))
            .replace("<type>half</type>", "<type size=\"cue\">half</type>");
        let d = note('D', 5, 4, "half", paren);
        let x = file(&[&format!("{a}{b}{c}{d}")]);
        let (s, closed) = read_checked(&x);
        assert!(closed.is_empty(), "{closed:?}");
        let (text, again) = printed_again(&s);
        assert!(
            text.contains("<c4 e4-head:x g4-cue-head:paren>/2 d5-head:paren"),
            "{text}"
        );
        let xml = crate::musicxml::write(&again).unwrap();
        for want in [
            "<notehead>x</notehead>",
            "<type size=\"cue\">half</type>",
            "<notehead parentheses=\"yes\">normal</notehead>",
        ] {
            assert!(xml.contains(want), "{want}\n{xml}");
        }
        assert_eq!(xml.matches("parentheses=\"yes\"").count(), 2, "{xml}");
        assert_eq!(xml.matches("size=\"cue\"").count(), 1, "{xml}");
    }
    #[test]
    fn a_chords_cue_pitch_is_said() {
        let a = note('C', 4, 8, "whole", "");
        let b = note('E', 4, 8, "whole", "").replace("<pitch>", "<cue/><chord/><pitch>");
        let x = file(&[&format!("{a}{b}")]);
        let (s, closed) = read_checked(&x);
        assert!(closed.is_empty(), "{closed:?}");
        let (text, again) = printed_again(&s);
        assert!(text.contains("<c4 e4-cue:silent>"), "{text}");
        let xml = crate::musicxml::write(&again).unwrap();
        assert_eq!(xml.matches("<cue/>").count(), 1, "{xml}");
    }
    #[test]
    fn a_played_pitch_under_a_cue_head_sounds_its_tie() {
        let tied = |t: &str| format!("<notations><tied type=\"{t}\"/></notations>");
        let cue = |n: String| n.replace("<pitch>", "<cue/><pitch>");
        let chord = |n: String, t: &str| {
            n.replace("<pitch>", "<chord/><pitch>")
                .replace("<voice>", &format!("<tie type=\"{t}\"/><voice>"))
        };
        let a = cue(note('C', 4, 4, "half", &tied("start")));
        let b = chord(note('G', 4, 4, "half", &tied("start")), "start");
        let c = cue(note('C', 4, 4, "half", &tied("stop")));
        let d = chord(note('G', 4, 4, "half", &tied("stop")), "stop");
        let x = file(&[&format!("{a}{b}{c}{d}")]);
        let (s, closed) = read_checked(&x);
        assert!(closed.is_empty(), "{closed:?}");
        let xml = crate::musicxml::write(&s).unwrap();
        assert_eq!(xml.matches("<tie type=").count(), 2, "{xml}");
        let (_, again) = printed_again(&s);
        let xml = crate::musicxml::write(&again).unwrap();
        assert_eq!(xml.matches("<tie type=").count(), 2, "{xml}");
        assert_eq!(xml.matches("<cue/>").count(), 2, "{xml}");
    }
    #[test]
    fn a_slur_whose_stop_the_file_writes_before_its_start_is_said() {
        // (the stop in voice 1, on the first staff; then, after a backup, its start earlier
        // in time in voice 5, on the second: paired in time, from one voice to the other)
        let mut bar = String::from("<attributes><staves>2</staves><clef number=\"2\"><sign>F</sign><line>4</line></clef></attributes>");
        bar.push_str(&note('C', 5, 4, "half", "<staff>1</staff>"));
        bar.push_str(&note(
            'D',
            5,
            4,
            "half",
            "<staff>1</staff><notations><slur type=\"stop\" number=\"1\"/></notations>",
        ));
        bar.push_str("<backup><duration>8</duration></backup>");
        let low = note(
            'C',
            3,
            4,
            "half",
            "<staff>2</staff><notations><slur type=\"start\" number=\"1\"/></notations>",
        );
        bar.push_str(&low.replace("<voice>1</voice>", "<voice>5</voice>"));
        let low = note('D', 3, 4, "half", "<staff>2</staff>");
        bar.push_str(&low.replace("<voice>1</voice>", "<voice>5</voice>"));
        let (s, c) = read_checked(&file(&[&bar]));
        assert!(c.is_empty(), "{c:?}");
        let slurs = |s: &Score| {
            s.spans
                .iter()
                .filter(|sp| sp.kind == SpanKind::Slur)
                .count()
        };
        assert_eq!(slurs(&s), 1);
        let (text, again) = printed_again(&s);
        assert_eq!(slurs(&again), 1, "{text}");
        let xml = crate::musicxml::write(&again).unwrap();
        assert_eq!(xml.matches("<slur type=").count(), 2, "{xml}");
    }
    #[test]
    fn a_slur_from_a_grace_note_onto_another_voices_note_at_its_time_is_said() {
        // voice 1's whole note ends the slur voice 2's grace note starts, the stop written first
        let back = "<backup><duration>8</duration></backup>";
        let v1 = note(
            'C',
            5,
            8,
            "whole",
            "<notations><slur type=\"stop\" number=\"1\"/></notations>",
        );
        let grace = "<note><grace/><pitch><step>F</step><octave>3</octave></pitch><voice>2</voice><type>quarter</type><notations><slur type=\"start\" number=\"1\"/></notations></note>";
        let v2 = note('A', 3, 8, "whole", "").replace("<voice>1</voice>", "<voice>2</voice>");
        let x = file(&[&format!("{v1}{back}{grace}{v2}")]);
        let (s, c) = read_checked(&x);
        assert!(c.is_empty(), "{c:?}");
        let slurs = |s: &Score| -> Vec<(bool, bool)> {
            s.spans
                .iter()
                .filter(|sp| sp.kind == SpanKind::Slur)
                .map(|sp| {
                    let a = sp.start.note().unwrap();
                    let z = sp.end.as_ref().and_then(Anchor::note).unwrap();
                    (s.notes[a].grace.is_some(), s.notes[z].grace.is_some())
                })
                .collect()
        };
        assert_eq!(slurs(&s), vec![(true, false)]);
        let (text, again) = printed_again(&s);
        assert_eq!(slurs(&again), vec![(true, false)], "{text}");
        // (begun `(>`: the grace note's marks taken before the others at its time)
        assert!(text.contains("(>"), "{text}");
    }

    #[test]
    fn a_slur_into_another_part_is_one_span_its_measures_closed() {
        let start = note(
            'C',
            5,
            8,
            "whole",
            "<notations><slur type=\"start\" number=\"1\"/></notations>",
        );
        let stop = note(
            'C',
            4,
            8,
            "whole",
            "<notations><slur type=\"stop\" number=\"1\"/></notations>",
        );
        let x = file_parts(&[&[&start, &whole('D')], &[&whole('E'), &stop]]);
        let s = read(&x).expect("read");
        let ends: Vec<(usize, usize)> = s
            .spans
            .iter()
            .filter(|sp| sp.kind == SpanKind::Slur)
            .map(|sp| {
                (
                    sp.start.note().unwrap(),
                    sp.end.as_ref().and_then(Anchor::note).unwrap(),
                )
            })
            .collect();
        assert_eq!(ends.len(), 1);
        let gaps: Vec<(usize, usize, String)> = s
            .gaps()
            .into_iter()
            .map(|(p, b, c)| (p, b, c.what.clone()))
            .collect();
        assert_eq!(
            gaps,
            vec![
                (0, 0, SLUR_OTHER_PART.to_string()),
                (1, 1, SLUR_OTHER_PART.to_string())
            ]
        );
    }

    #[test]
    fn a_file_with_no_key_is_said_to_state_none() {
        let x = file(&[&whole('C'), &whole('D')]).replace("<key><fifths>0</fifths></key>", "");
        let (s, closed) = read_checked(&x);
        assert!(closed.is_empty(), "{closed:?}");
        assert!(s.key_unstated);
        let mut m = String::new();
        crate::musicxml::write_measure(&mut m, &s, 0, 0, 2).unwrap();
        assert!(!m.contains("<key"), "{m}");
        let (text, again) = printed_again(&s);
        assert!(text.contains("\nkey none\n"), "{text}");
        let xml = crate::musicxml::write(&again).unwrap();
        assert!(!xml.contains("<key"), "{xml}");
        // (a key stated is still stated)
        let (s, _) = read_checked(&file(&[&whole('C')]));
        assert!(!s.key_unstated);
    }
    #[test]
    fn a_jump_is_read_by_its_sound_and_its_words_meaning_and_drawn_as_given() {
        let dir = |w: &str, sound: &str| {
            format!("<direction placement=\"above\"><direction-type><words>{w}</words></direction-type><sound {sound}/></direction>")
        };
        // (words of the file's own, at the bar's end; a To Coda at the bar's start)
        let a = format!(
            "{}{}",
            whole('C'),
            dir("&lt;b&gt;Da Capo al Fine.&lt;/b&gt;", "dacapo=\"yes\"")
        );
        let b = format!("{}{}", dir("To Coda", "tocoda=\"c1\""), whole('D'));
        let c = format!("{}{}", whole('E'), dir("Fine", "fine=\"yes\""));
        let x = file(&[&c, &a, &b]);
        let (s, closed) = read_checked(&x);
        assert!(closed.is_empty(), "{closed:?}");
        assert_eq!(s.bars[1].jumps, vec![Jump::DaCapo(" al Fine")]);
        assert_eq!(s.bars[2].jumps, vec![Jump::ToCoda]);
        let given = |bi: usize| {
            s.parts[0].measures[bi]
                .given
                .as_ref()
                .unwrap()
                .jumps
                .clone()
        };
        assert_eq!(
            given(1),
            vec![JumpDrawn {
                jump: Jump::DaCapo(" al Fine"),
                words: Some("<b>Da Capo al Fine.</b>".into()),
                at_start: None,
                unsounded: false,
                undrawn: false,
            }]
        );
        assert_eq!(given(2)[0].at_start, Some(true));
        assert!(s.parts[0].measures[0].given.is_none());
        let mut m = String::new();
        crate::musicxml::write_measure(&mut m, &s, 0, 2, 2).unwrap();
        assert!(m.find("To Coda").unwrap() < m.find("<note").unwrap(), "{m}");
        let (text, _) = printed_again(&s);
        assert!(
            text.contains("jump dc-al-fine") && text.contains("jump to-coda"),
            "{text}"
        );
    }
    #[test]
    fn a_pickup_of_a_whole_bars_rest_is_said_with_its_share() {
        let x = file(&[
            "<note><rest measure=\"yes\"/><duration>2</duration><voice>1</voice></note>",
            &whole('C'),
        ])
        .replacen(
            "<measure number=\"1\">",
            "<measure number=\"0\" implicit=\"yes\">",
            1,
        );
        let (s, closed) = read_checked(&x);
        assert!(closed.is_empty(), "{closed:?}");
        let (text, again) = printed_again(&s);
        assert!(text.contains("P1: R/1*1/4\n"), "{text}");
        let xml = crate::musicxml::write(&again).unwrap();
        assert!(
            xml.contains("<rest measure=\"yes\"/><duration>1</duration>"),
            "{xml}"
        );
        // (the share is the rest's alone: the next bar's note is a whole note)
        assert_eq!(again.notes[1].scale, None);
    }
    #[test]
    fn an_ending_drawn_a_bracket_a_bar_is_one_ending_given() {
        let bracket = |b: String| {
            format!("<barline location=\"left\"><ending number=\"1\" type=\"start\"/></barline>{b}<barline location=\"right\"><ending number=\"1\" type=\"stop\"/></barline>")
        };
        let x = file(&[
            &whole('C'),
            &bracket(whole('D')),
            &bracket(whole('E')),
            &whole('F'),
        ]);
        let (s, closed) = read_checked(&x);
        assert!(closed.is_empty(), "{closed:?}");
        assert_eq!(s.bars[1].ending.as_deref(), Some("1"));
        assert_eq!(s.bars[2].ending.as_deref(), Some("1"));
        let again = |bi: usize| {
            s.parts[0].measures[bi]
                .given
                .as_ref()
                .is_some_and(|g| g.ending_again)
        };
        assert!(!again(1) && again(2));
        let xml = crate::musicxml::write(&s).unwrap();
        assert_eq!(
            xml.matches("<ending number=\"1\" type=\"start\"").count(),
            2,
            "{xml}"
        );
        assert_eq!(
            xml.matches("<ending number=\"1\" type=\"stop\"").count(),
            2,
            "{xml}"
        );
        let (text, _) = printed_again(&s);
        assert_eq!(text.matches("ending 1").count(), 2, "{text}");
    }
    #[test]
    fn a_chord_symbols_kind_with_no_text_and_text_alone_are_said() {
        let plain = "<harmony><root><root-step>B</root-step></root><kind>minor</kind></harmony>";
        let alone = "<harmony print-frame=\"no\"><root><root-step text=\"\">C</root-step></root><kind text=\"IV\">none</kind></harmony>";
        let x = file(&[
            &format!("{plain}{}", whole('C')),
            &format!("{alone}{}", whole('D')),
        ]);
        let (s, closed) = read_checked(&x);
        assert!(closed.is_empty(), "{closed:?}");
        let (text, again) = printed_again(&s);
        assert!(text.contains("\\chord:Bm "), "{text}");
        assert!(text.contains("\\chordtext:IV "), "{text}");
        let xml = crate::musicxml::write(&again).unwrap();
        assert!(xml.contains("<kind text=\"m\">minor</kind>"), "{xml}");
        assert!(
            xml.contains("<root-step text=\"\">C</root-step></root><kind text=\"IV\">none</kind>"),
            "{xml}"
        );
        // (text that is a chord symbol is one: `\chordtext:` refuses it)
        let t = text.replace("\\chordtext:IV", "\\chordtext:C7");
        assert!(crate::fmn::parse(&t).is_err());
    }
    #[test]
    fn a_keys_mode_other_than_major_or_minor_is_said() {
        let x = file(&[&whole('C')]).replace(
            "<key><fifths>0</fifths></key>",
            "<key><fifths>0</fifths><mode>none</mode></key>",
        );
        let (s, closed) = read_checked(&x);
        assert!(closed.is_empty(), "{closed:?}");
        let (text, again) = printed_again(&s);
        assert!(text.contains("\nkey 0 none\n"), "{text}");
        let xml = crate::musicxml::write(&again).unwrap();
        assert!(xml.contains("<mode>none</mode>"), "{xml}");
        let t = text.replace("key 0 none", "key 0 dorian");
        assert_eq!(crate::fmn::parse(&t).unwrap().0.key.1, "dorian");
    }
    #[test]
    fn a_dashed_slur_and_a_dotted_tie_are_drawn_as_given() {
        let a = note(
            'C',
            4,
            4,
            "half",
            "<tie type=\"start\"/><notations><tied type=\"start\" line-type=\"dotted\"/><slur type=\"start\" number=\"1\" line-type=\"dashed\"/></notations>",
        );
        let b = note(
            'C',
            4,
            4,
            "half",
            "<tie type=\"stop\"/><notations><tied type=\"stop\"/></notations>",
        );
        let c = note(
            'D',
            4,
            8,
            "whole",
            "<notations><slur type=\"stop\" number=\"1\" line-type=\"dashed\"/></notations>",
        );
        let x = file(&[&format!("{a}{b}"), &c]);
        let (s, closed) = read_checked(&x);
        assert!(closed.is_empty(), "{closed:?}");
        let xml = crate::musicxml::write(&s).unwrap();
        assert_eq!(xml.matches("line-type=\"dashed\"").count(), 2, "{xml}");
        assert_eq!(xml.matches("line-type=\"dotted\"").count(), 2, "{xml}");
    }
    #[test]
    fn a_bars_end_drawn_invisible_or_dashed_is_said() {
        let end = |style: &str| {
            format!(
                "{}<barline location=\"right\"><bar-style>{style}</bar-style></barline>",
                whole('C')
            )
        };
        let x = file(&[&end("none"), &end("dashed"), &whole('D')]);
        let (s, closed) = read_checked(&x);
        assert!(closed.is_empty(), "{closed:?}");
        let (text, again) = printed_again(&s);
        assert!(
            text.contains("barline none\n") && text.contains("barline dashed\n"),
            "{text}"
        );
        let xml = crate::musicxml::write(&again).unwrap();
        assert!(xml.contains("<bar-style>none</bar-style>"), "{xml}");
        assert!(xml.contains("<bar-style>dashed</bar-style>"), "{xml}");
    }

    /// What a text compiles to, heard as the strict reader hears it and as this front-end does
    /// (each note by its place in the list: the readers give their own ids).
    fn heard_both(text: &str) -> (Vec<String>, Vec<String>) {
        let (s, _) = crate::fmn::parse(text).expect("compiled");
        let x = crate::musicxml::write(&s).expect("written");
        let strict = crate::musicxml::read::read(&x).expect("read strictly");
        let foreign = read(&x).expect("read");
        assert!(foreign.gaps().is_empty(), "{:?}", foreign.gaps());
        let rows = |s: &Score| {
            crate::sound::heard(s)
                .iter()
                .map(|h| {
                    format!(
                        "part {} bar {} voice {:?} staff {} onset {} len {} whole {} into {:?} midi {}",
                        h.part, h.bar, h.voice, h.staff, h.onset, h.len, h.whole, h.tied_into, h.midi
                    )
                })
                .collect()
        };
        (rows(&foreign), rows(&strict))
    }

    #[test]
    fn content_fmn_does_not_say_closes_its_measure_by_name() {
        let arts = |a: &str| format!("<notations><articulations>{a}</articulations></notations>");
        let cases = [
            (
                note('C', 4, 8, "whole", &arts("<breath-mark>tick</breath-mark>")),
                BREATH_SHAPE,
            ),
            (
                note('C', 4, 8, "whole", &arts("<caesura>curved</caesura>")),
                CAESURA_SHAPE,
            ),
            (
                whole('C').replace("<note>", "<note dynamics=\"80\">"),
                NOTE_LOUDNESS,
            ),
            (
                note('C', 4, 8, "whole", "<lyric number=\"1\" print-object=\"no\"><syllabic>single</syllabic><text>la</text></lyric>"),
                LYRIC_HIDDEN,
            ),
        ];
        for (m, what) in cases {
            let s = read_closed_for(&file(&[&m]), what);
            assert_eq!(s.notes.len(), 1);
        }
        // (the default shapes are drawn alike: hints, open)
        let x = file(&[&note(
            'C',
            4,
            8,
            "whole",
            &arts("<breath-mark>comma</breath-mark>"),
        )]);
        let (_, c) = read_checked(&x);
        assert!(c.is_empty(), "{c:?}");
    }

    #[test]
    fn an_artificial_harmonic_is_read() {
        for t in [
            "part P \"Guitar\"
time 2/4
bar 1
P.1: <d4 g4>/4-aharm c4
",
            "part P \"Guitar\"
time 2/4
bar 1
P.1: <d4 g4 d6>/4-aharm c4
",
        ] {
            let (a, b) = heard_both(t);
            assert_eq!(a, b, "{t}");
            let (s, _) = crate::fmn::parse(t).expect("compiled");
            let x = crate::musicxml::write(&s).expect("written");
            let (mut f, c) = read_checked(&x);
            assert!(c.is_empty(), "{c:?}");
            assert!(f.notes[0]
                .articulations
                .contains(&"harmonic:artificial".to_owned()));
            f.set_anew(0, 0);
            assert_eq!(splice::write(&f).unwrap(), x);
        }
        // (one note alone: a gap)
        let x = file(&[&note(
            'C',
            4,
            8,
            "whole",
            "<notations><technical><harmonic><artificial/><base-pitch/></harmonic></technical></notations>",
        )]);
        let (_, c) = read_checked(&x);
        assert_eq!(c[0].3, HARMONIC_CHORD);
    }

    #[test]
    fn a_parts_own_time_moves_by_value_where_the_compiler_wrote_it() {
        // (the compiler writes a part's `<forward>`s and `<backup>`s under a time of its own by
        // value; MuseScore by the score's bar)
        let texts = [
            // (time with nothing written at a voice's end, a bar of local times)
            "part V \"Voice\" voice
part P \"Piano\" piano
time 6/8
time V 2/4
bar 1
V: c5/4~ s/4
P.1: c4/4. c4/4.
bar 2
V: c5/4 r/4
P.1: c4/2.
",
            // (and at its start)
            "part V \"Voice\" voice
part P \"Piano\" piano
time 4/4
time P 6/8
bar 1
V: s/4 e3/8 e3/4 e3/4 g4/8
P.1: c4/4~ c4/4~ c4/4~~
bar 2
V: e3/4 g3/8 c5/8 e4/8 g3/8~ g3/4
P.1: c4/4 c5/4~~ c5/4
",
            // (two voices: a backup, under a shorter time and a longer)
            "part V \"Voice\" voice
part P \"Piano\" piano
time 6/8
time P 2/4
bar 1
V: c5/4. d5/4.
P.1: c4/4 s/8 e4/8
P.1/2: s/4 g3/4
bar 2
V: c5/2.
P.1: c4/2
",
            "part V \"Voice\" voice
part P \"Piano\" piano
time 2/4
time P 6/8
bar 1
V: c5/4 d5/4
P.1: c4/4. s/4.
P.1/2: s/8 g3/8 a3/8 s/4.
bar 2
V: c5/2
P.1: c4/2.
",
        ];
        for t in texts {
            let (a, b) = heard_both(t);
            assert_eq!(a, b, "{t}");
        }
    }

    #[test]
    fn a_compiled_text_is_heard_as_the_strict_reader_hears_it() {
        let texts = [
            // a drum's MIDI note is its instrument's
            "part D \"Drums\" drums
time 2/4
drum D f4 36 \"Bass Drum\"
drum D c5 38
             drum D c5:x 37 \"Side Stick\"
bar 1
D: f4/4 <f4 c5>/16 c5-head:x c5 f4
",
            // a tie onto a chord with a pitch of its own, the chord sung: `~`
            "part V \"Voice\" voice lang=it
time 2/4
bar 1
V: <c5 e5~>/4 <d5 e5>
             V lyrics: Voi che
",
            // a tie onto its voice's next note, past a bar the voice is silent in
            "part P \"Piano\" piano
time 2/4
bar 1
P.1: c5/2
P.1/2: f4/2~
bar 2
             P.1: c5/2
bar 3
P.1: c5/4 c5/4
P.1/2: f4/2
",
            // a voice whose notes are all drawn on the other staff: its home is where it goes
            // forward
            "part P \"Piano\" piano
time 2/4
bar 1
P.1: c5/2
P.1/3: s/4 a3/8@2 g3/8@2
             P.2: c3/2
",
            // a voice drawn wholly on the other staff, going nowhere forward: its number's
            // staff is its home
            "part P \"Piano\" piano
time 2/4
bar 1
P.1: c4/4@2 d4/4@2
P.2: c3/2
",
            // a grace note's tie after its note onto its voice's next note of the pitch, beside
            // a tie held into another voice's earlier one
            "part P \"Piano\" piano
time 2/4
bar 1
P.2: c3/4 b2/8. df3/16~~ ga:df3/16~
bar 2
P.2: s/4 df3/4
P.2/2: gf2/16 df3/16 gf3/8 c3/4
",
        ];
        for t in texts {
            let (a, b) = heard_both(t);
            assert_eq!(a, b, "{t}");
        }
    }

    #[test]
    fn a_chord_symbols_offset_is_drawn_as_given_and_its_fretboard_diagram_said() {
        // (a chord at beat 3 under a whole note, with its diagram)
        let framed = "<harmony><root><root-step>G</root-step></root><kind>dominant</kind><frame unplayed=\"\" height=\"60\"><frame-strings>6</frame-strings><frame-frets>4</frame-frets><first-fret location=\"right\">3</first-fret><frame-note><string>6</string><fret>3</fret><fingering>2</fingering><barre type=\"start\"/></frame-note><frame-note><string>1</string><fret>1</fret><barre type=\"stop\"/></frame-note></frame><offset>4</offset><staff>1</staff></harmony>";
        let x = file(&[&format!("{framed}{}", whole('C'))]);
        let (mut s, closed) = read_checked(&x);
        assert!(closed.is_empty(), "{closed:?}");
        let g = s.given_marks.values().next().expect("a hint");
        assert_eq!(g.offset, Some((Q::new(2, 1), false)));
        assert_eq!(g.frame, None);
        let f = s.fretboards.values().next().expect("a diagram");
        assert_eq!((f.strings, f.frets, f.notes.len()), (6, 4, 2));
        assert_eq!(f.unplayed.as_deref(), Some(""));
        assert_eq!(
            f.first_fret.as_ref().map(|f| (f.fret, f.right)),
            Some((3, Some(true)))
        );
        assert_eq!(f.notes[0].fingering.as_deref(), Some("2"));
        assert_eq!(
            (f.notes[0].barre, f.notes[1].barre),
            (Some(true), Some(false))
        );
        s.set_anew(0, 0);
        let anew = splice::write(&s).unwrap();
        assert!(
            anew.contains("<frame unplayed=\"\"><frame-strings>6</frame-strings><frame-frets>4</frame-frets><first-fret location=\"right\">3</first-fret><frame-note><string>6</string><fret>3</fret><fingering>2</fingering><barre type=\"start\"/></frame-note><frame-note><string>1</string><fret>1</fret><barre type=\"stop\"/></frame-note></frame><offset>4</offset></harmony>"),
            "{anew}"
        );
    }

    #[test]
    fn a_jumps_tempo_and_loudness_are_played() {
        let ds = "<direction placement=\"above\"><direction-type><words>D.S. al Coda</words></direction-type><sound dalsegno=\"s1\" tempo=\"90\" dynamics=\"70\"/></direction>";
        let segno = "<direction placement=\"above\"><direction-type><segno/></direction-type><sound segno=\"s1\"/></direction>";
        let x = file(&[
            &format!("{segno}{}", whole('C')),
            &format!("{}{ds}", whole('D')),
        ]);
        let s = read_closed_for(&x, SOUNDS_UNPRINTED);
        assert_eq!(s.bars[1].jumps, vec![Jump::DalSegno(" al Coda")]);
        let sounds = &s.parts[0].measures[1].given.as_ref().unwrap().sounds;
        assert_eq!(sounds, &vec![(Q::new(4, 1), SoundGiven::Tempo(90.0))]);
        // (its loudness: a mark of its own, at its time)
        let alone: Vec<String> = s.parts[0].measures[1].voices[&(1, 1)]
            .iter()
            .filter_map(|it| match it {
                Item::Dir(DirEv {
                    kind: DirKind::Loudness(l),
                    ..
                }) => Some(l.to_string()),
                _ => None,
            })
            .collect();
        assert_eq!(alone, ["70"]);
    }

    #[test]
    fn a_repeat_is_a_repeat_whatever_its_barlines_style() {
        let back = "<barline location=\"right\"><repeat direction=\"backward\"/></barline>";
        let fwd = "<barline location=\"left\"><bar-style>light-light</bar-style><repeat direction=\"forward\"/></barline>";
        let x = file(&[
            &format!("{fwd}{}", whole('C')),
            &format!("{}{back}", whole('D')),
        ]);
        let (mut s, closed) = read_checked(&x);
        assert!(closed.is_empty(), "{closed:?}");
        assert_eq!(s.bars[0].left, Some("repeat-start"));
        assert_eq!(s.bars[1].right, Some("repeat-end"));
        let g = |s: &Score, bi: usize| s.parts[0].measures[bi].given.clone().unwrap();
        assert_eq!(g(&s, 0).repeat_start_style, Some(Some("light-light")));
        assert_eq!(g(&s, 1).repeat_end_style, Some(None));
        s.set_anew(0, 0);
        s.set_anew(0, 1);
        let anew = splice::write(&s).unwrap();
        assert!(anew.contains("<barline location=\"left\"><bar-style>light-light</bar-style><repeat direction=\"forward\"/></barline>"), "{anew}");
        assert!(
            anew.contains("<barline location=\"right\"><repeat direction=\"backward\"/></barline>"),
            "{anew}"
        );
    }

    #[test]
    fn a_trills_or_a_mordents_accidental_is_said_with_it() {
        let orn = |o: &str| format!("<notations><ornaments>{o}</ornaments></notations>");
        let x = file(&[
            &note('C', 5, 8, "whole", &orn("<trill-mark/><wavy-line type=\"start\" number=\"1\"/><accidental-mark cautionary=\"yes\" parentheses=\"no\" placement=\"above\">natural</accidental-mark><wavy-line type=\"stop\" number=\"1\"/>")),
            &note('D', 5, 8, "whole", &orn("<inverted-mordent/><accidental-mark placement=\"above\">sharp</accidental-mark>")),
            &note('E', 5, 8, "whole", &orn("<mordent/><accidental-mark placement=\"below\">flat</accidental-mark>")),
            &note('F', 5, 8, "whole", &orn("<mordent/><accidental-mark placement=\"above\">flat</accidental-mark>")),
        ]);
        let (mut s, closed) = read_checked(&x);
        assert_eq!(closed.len(), 1, "{closed:?}");
        assert_eq!(
            (closed[0].1, closed[0].3.as_str()),
            (3, ORNAMENT_ACCIDENTAL)
        );
        let arts = |s: &Score, i: usize| s.notes[i].articulations.clone();
        assert_eq!(
            arts(&s, 0),
            ["trill-mark", "accidental-mark@trill-mark:natural"]
        );
        assert_eq!(
            arts(&s, 1),
            ["inverted-mordent", "accidental-mark@inverted-mordent:sharp"]
        );
        assert_eq!(arts(&s, 2), ["mordent", "accidental-mark@mordent:flat"]);
        let text = crate::fmn::print(&s).unwrap();
        for w in ["-trline:natural", "-prall:sharp", "-mordent:flat"] {
            assert!(text.contains(w), "{w} in {text}");
        }
        let (back, _) = crate::fmn::parse(&text).unwrap();
        for i in 0..3 {
            assert_eq!(arts(&back, i), arts(&s, i));
        }
        for bi in 0..3 {
            s.set_anew(0, bi);
        }
        let anew = splice::write(&s).unwrap();
        assert!(anew.contains("<trill-mark/><wavy-line type=\"start\" number=\"1\"/><accidental-mark placement=\"above\">natural</accidental-mark><wavy-line type=\"stop\" number=\"1\"/>"), "{anew}");
        assert!(
            anew.contains(
                "<inverted-mordent/><accidental-mark placement=\"above\">sharp</accidental-mark>"
            ),
            "{anew}"
        );
        assert!(
            anew.contains("<mordent/><accidental-mark placement=\"below\">flat</accidental-mark>"),
            "{anew}"
        );
    }

    #[test]
    fn a_sign_with_no_sound_or_beside_words_is_the_sign() {
        let segno =
            "<direction placement=\"above\"><direction-type><segno/></direction-type></direction>";
        let coda = "<direction placement=\"above\"><direction-type><coda/></direction-type><direction-type><words>dolce</words></direction-type><sound coda=\"c1\"/></direction>";
        let x = file(&[
            &format!("{segno}{}", whole('C')),
            &format!("{coda}{}", whole('D')),
        ]);
        let (mut s, closed) = read_checked(&x);
        assert!(closed.is_empty(), "{closed:?}");
        assert_eq!(s.bars[0].jumps, vec![Jump::Segno]);
        assert_eq!(s.bars[1].jumps, vec![Jump::Coda]);
        let drawn = &s.parts[0].measures[0].given.as_ref().unwrap().jumps;
        assert!(drawn[0].unsounded && drawn[0].words.is_none(), "{drawn:?}");
        assert!(s.parts[0].measures[1].given.is_none());
        let words = s.parts[0].voices_placed(1).flat_map(|(_, i)| i).any(|i| {
            matches!(i, Item::Dir(d) if matches!(&d.kind, DirKind::Words { text, .. } if text == "dolce"))
        });
        assert!(words);
        s.set_anew(0, 0);
        let anew = splice::write(&s).unwrap();
        assert!(
            anew.contains("<direction-type><segno/></direction-type></direction>"),
            "{anew}"
        );
        let (text, _) = printed_again(&s);
        assert!(
            text.contains("jump segno") && text.contains("jump coda"),
            "{text}"
        );
    }

    #[test]
    fn a_note_written_with_no_duration_lasts_its_value() {
        let n = note('C', 4, 0, "half", "").replace("<duration>0</duration>", "");
        let x = file(&[&format!("{n}{n}")]);
        let (mut s, closed) = read_checked(&x);
        assert!(closed.is_empty(), "{closed:?}");
        let durs: Vec<Q> = s.notes.iter().map(|e| e.dur).collect();
        assert_eq!(durs, vec![Q::new(2, 1), Q::new(2, 1)]);
        assert!(s.given.values().all(|g| g.duration_unwritten));
        s.set_anew(0, 0);
        let anew = splice::write(&s).unwrap();
        assert!(!anew.contains("<duration>"), "{anew}");
    }

    #[test]
    fn a_verse_named_its_words_hidden_and_a_slur_from_a_chords_other_note_are_said() {
        // (Sibelius: a verse named `part1verse1`, words as an other-direction not printed, a
        // slur from a chord's upper note)
        let sung = note(
            'C',
            4,
            4,
            "half",
            "<lyric number=\"part1verse1\"><syllabic>single</syllabic><text>la</text></lyric>",
        );
        let hidden = "<direction><direction-type><other-direction print-object=\"no\">Akzent dar&#252;ber</other-direction></direction-type></direction>";
        let upper = note(
            'E',
            4,
            4,
            "half",
            "<notations><slur type=\"start\" number=\"1\" orientation=\"under\"/></notations>",
        )
        .replace("<note>", "<note><chord/>");
        let end = note(
            'D',
            4,
            4,
            "half",
            "<notations><slur type=\"stop\" number=\"1\"/></notations>",
        );
        let x = file(&[&format!("{hidden}{sung}{upper}{end}")]);
        let (mut s, closed) = read_checked(&x);
        assert!(closed.is_empty(), "{closed:?}");
        assert_eq!(
            s.notes[0].lyrics.keys().copied().collect::<Vec<_>>(),
            vec![1]
        );
        let g = s.given.get(&0).unwrap();
        assert_eq!(g.lyric_numbers, vec![(1, "part1verse1".to_owned())]);
        let mg = s.given_marks.values().next().unwrap();
        assert_eq!(mg.other_direction, Some(true));
        let sg = s.given_spans.values().next().unwrap();
        assert_eq!(sg.pitch, (1, 0));
        s.set_anew(0, 0);
        let anew = splice::write(&s).unwrap();
        assert!(anew.contains("<lyric number=\"part1verse1\">"), "{anew}");
        assert!(
            anew.contains("<other-direction print-object=\"no\">Akzent darüber</other-direction>"),
            "{anew}"
        );
        let upper_at = anew.find("<step>E</step>").unwrap();
        assert!(
            anew[upper_at..].find("<slur type=\"start\"").unwrap()
                < anew[upper_at..].find("</note>").unwrap(),
            "{anew}"
        );
    }

    #[test]
    fn a_syllable_drawn_on_a_grace_note_is_its_notes() {
        let grace = "<note><grace/><pitch><step>F</step><octave>4</octave></pitch><voice>1</voice><type>eighth</type><lyric number=\"1\"><syllabic>begin</syllabic><text>Ste</text></lyric></note>";
        let main = note('G', 4, 8, "whole", "");
        let x = file(&[&format!("{grace}{main}")]);
        let (mut s, closed) = read_checked(&x);
        assert!(closed.is_empty(), "{closed:?}");
        let sung = s.notes.iter().position(|e| e.grace.is_none()).unwrap();
        assert_eq!(s.notes[sung].lyrics[&1].text, "Ste");
        assert_eq!(s.given[&sung].lyrics_on_grace, vec![(1, 0)]);
        s.set_anew(0, 0);
        let anew = splice::write(&s).unwrap();
        let g = anew.find("<grace/>").unwrap();
        let ly = anew.find("<lyric").unwrap();
        assert!(
            g < ly && ly < anew.find("<step>G</step>").unwrap(),
            "{anew}"
        );
        let (text, _) = printed_again(&s);
        assert!(text.contains("lyrics: Ste"), "{text}");
    }

    // ---- no input panics: what cannot be read is a closed measure or a refusal ----

    /// `x` read (by the whole reader: the strict one first), then heard, printed and written
    /// back as the laws do: none of it panics, and the file written back is the file.
    fn read_safely(x: &str) -> Score {
        let mut s = crate::musicxml::read::read(x).expect("read");
        assert_eq!(splice::write(&s).unwrap(), x);
        crate::sound::heard(&s);
        let _ = crate::sound::playing_order(&s);
        let _ = crate::fmn::print(&s);
        for pi in 0..s.parts.len() {
            for bi in 0..s.bars.len() {
                let _ = splice::check_measure(&mut s, pi, bi);
            }
        }
        s
    }

    fn closed_why(s: &Score, bi: usize) -> Option<(Why, String)> {
        s.closed(0, bi).map(|c| (c.why, c.what.clone()))
    }

    #[test]
    fn a_hairpin_of_no_length_is_read_open() {
        // (`\< \!` at one moment: its stop is after its start, not before it as a stop of
        // another would be; the compiler's own texts have them)
        let t = r#"part V "Voice" voice
time 4/4
bar 1
V: c5/2 \< \! d5/2
bar 2
V: \> \! e5/1
"#;
        let (a, b) = heard_both(t);
        assert_eq!(a, b);
    }

    #[test]
    fn a_key_of_more_than_seven_sharps_closes_its_measure() {
        // (it panicked deriving the key's accidentals)
        for fifths in ["8", "-8", "120", "-2147483648"] {
            let x = file(&[&whole('C')])
                .replace("<fifths>0</fifths>", &format!("<fifths>{fifths}</fifths>"));
            let s = read_safely(&x);
            assert_eq!(closed_why(&s, 0).map(|c| c.0), Some(Why::Gap), "{fifths}");
        }
    }

    #[test]
    fn too_many_dots_close_the_measure_unread() {
        // (33 dots overflowed the note's value)
        let dots = "<dot/>".repeat(33);
        let x = file(&[&note('C', 4, 8, "half", &dots)]);
        let s = read_safely(&x);
        assert_eq!(closed_why(&s, 0).map(|c| c.0), Some(Why::Unreadable));
    }

    #[test]
    fn a_time_of_too_many_beats_is_a_gap() {
        // (2147483647/4 overflowed the bar's length where it was heard)
        let x = file(&[&whole('C'), &whole('D')])
            .replace("<beats>4</beats>", "<beats>2147483647</beats>");
        let s = read_safely(&x);
        assert_eq!(
            closed_why(&s, 0),
            Some((
                Why::Gap,
                "a time of 2147483647 beats or beat type".to_owned()
            ))
        );
        // (past the lenient reader's bound but not the front-end's: still a gap)
        let x = file(&[&whole('C'), &whole('D')]).replace("<beats>4</beats>", "<beats>256</beats>");
        let s = read_safely(&x);
        assert_eq!(
            closed_why(&s, 0),
            Some((Why::Gap, TIME_SIGNATURE.to_owned()))
        );
        // (a beat's type of 2^31 - 1: the strict reader took it, and deriving the bar's beams
        // overflowed; the lenient reader now makes it a gap, so neither reader takes it)
        let x = file(&[&whole('C'), &whole('D')]).replace(
            "<beat-type>4</beat-type>",
            "<beat-type>2147483647</beat-type>",
        );
        let s = crate::musicxml::read::read(&x).expect("read");
        assert!(s.gaps().iter().any(|g| g.0 == 0 && g.1 == 0));
    }

    #[test]
    fn lengths_past_what_a_measure_holds_close_it_unread() {
        // (a duration of 2^31 divisions, a forward as long, a note's value 1/999 of a
        // 1024th: each overflowed the exact arithmetic of times somewhere)
        let long = note('C', 4, 2147483647, "whole", "");
        let forward = format!(
            "{}<forward><duration>2147483647</duration></forward>",
            whole('C')
        );
        let fine = format!(
            "<attributes><divisions>1048576</divisions></attributes>{}",
            "<note><pitch><step>C</step><octave>4</octave></pitch><duration>1.000001</duration><voice>1</voice><type>1024th</type><time-modification><actual-notes>999</actual-notes><normal-notes>997</normal-notes></time-modification></note>"
        );
        for m in [long, forward, fine] {
            let x = file(&[&m, &whole('D')]);
            let s = read_safely(&x);
            assert_eq!(closed_why(&s, 0).map(|c| c.0), Some(Why::Unreadable), "{m}");
            // (the next measure is read as it would be)
            assert!(s.closed(0, 1).is_none(), "{m}");
        }
    }

    #[test]
    fn numbers_out_of_bounds_are_gaps() {
        // (each a value the arithmetic or an index could not take)
        for (from, to) in [
            ("<divisions>2</divisions>", "<divisions>0</divisions>"),
            (
                "<divisions>2</divisions>",
                "<divisions>9223372036854775807</divisions>",
            ),
            ("<octave>4</octave>", "<octave>2147483647</octave>"),
            ("<octave>4</octave>", "<octave>-1</octave>"),
            ("<duration>8</duration>", "<duration>-8</duration>"),
            ("<voice>1</voice>", "<voice>1</voice><staff>0</staff>"),
            ("<octave>4</octave>", "<alter>99</alter><octave>4</octave>"),
            (
                "<octave>4</octave>",
                "<alter>1e300</alter><octave>4</octave>",
            ),
            ("</attributes>", "<staves>255</staves></attributes>"),
        ] {
            let x = file(&[&whole('C'), &whole('D')]).replacen(from, to, 1);
            assert_ne!(x, file(&[&whole('C'), &whole('D')]), "{to}");
            let s = read_safely(&x);
            assert!(s.closed(0, 0).is_some(), "{to}");
        }
    }

    #[test]
    fn text_nested_too_deep_to_parse_is_refused() {
        // (the XML parser recursed until the stack overflowed: an abort, not a panic)
        let deep = format!("{}{}", "<a>".repeat(50_000), "</a>".repeat(50_000));
        let x = file(&[&whole('C')]).replace("</part-list>", &format!("</part-list>{deep}"));
        let Err(e) = crate::musicxml::read::read(&x) else {
            panic!("read")
        };
        assert!(e.what.contains("nested deeper"), "{e}");
        // (an entity whose value holds markup could nest it out of sight)
        let x = file(&[&whole('C')]).replacen(
            "<score-partwise",
            "<!DOCTYPE score-partwise [<!ENTITY e \"<a><a></a></a>\">]><score-partwise",
            1,
        );
        assert!(crate::musicxml::read::read(&x).is_err());
    }

    #[test]
    fn tuplets_nested_past_any_ratio_are_a_gap() {
        // (thirty 3:2 tuplets started on one note: their ratios multiplied overflowed)
        let start = "<tuplet type=\"start\"><tuplet-actual><tuplet-number>3</tuplet-number></tuplet-actual><tuplet-normal><tuplet-number>2</tuplet-number></tuplet-normal></tuplet>";
        let n = format!(
            "<note><pitch><step>C</step><octave>4</octave></pitch><duration>8</duration><voice>1</voice><type>whole</type><notations>{}</notations></note>",
            start.repeat(30)
        );
        let s = read_safely(&file(&[&n, &whole('D')]));
        assert_eq!(
            closed_why(&s, 0),
            Some((Why::Gap, "tuplet bracket fmn cannot write".to_owned()))
        );
    }

    #[test]
    fn a_measure_fuller_than_any_score_is_closed_unread() {
        // (a direction of 5,000 dynamics: writing the measure anew took seconds)
        let marks = "<direction-type><dynamics><f/></dynamics></direction-type>".repeat(1100);
        let full = format!("<direction>{marks}</direction>{}", whole('C'));
        let s = read_safely(&file(&[&full, &whole('D')]));
        assert_eq!(
            closed_why(&s, 0),
            Some((
                Why::Unreadable,
                format!("a measure of more than {FULLEST} notes and marks")
            ))
        );
        assert_eq!(closed_why(&s, 1), None);
        let large = format!("{}{}", " ".repeat(LARGEST_MEASURE), whole('C'));
        let s = read_safely(&file(&[&large, &whole('D')]));
        assert_eq!(closed_why(&s, 0).map(|c| c.0), Some(Why::Unreadable));
    }

    #[test]
    fn more_parts_than_a_score_has_are_refused() {
        // (deriving took minutes over a small file of a few thousand empty parts)
        let w = whole('C');
        let one: &[&str] = &[&w];
        let x = file_parts(&vec![one; MOST_PARTS + 1]);
        let Err(e) = read(&x) else { panic!("read") };
        assert!(e.what.contains("parts"), "{e}");
        assert!(read(&file_parts(&[one; 3])).is_ok());
    }
}
