//! The compiler's own MusicXML read element by element, with nothing passed over unseen.
//!
//! [`read_lenient`] gives the file as typed data shaped after the file (not after the
//! compiler's model): the header, then each part's measures in file order with their items in
//! order, each with its byte range in the text. What it has no field for it records as a
//! [`Gap`] where it is (never passes it over unseen); the strict reader
//! (`musicxml::read::whole`) refuses a file with any. Comments and processing instructions are
//! not music and are passed over.
//!
//! Lengths stay in the file's divisions (a decimal duration read exactly, as a fraction); texts stay as written (unescaped);
//! values of a closed set (a tie's type, a stem) are checked against the set and kept as the
//! set's words.

use crate::tables::DYNAMICS;
use crate::Q;
use std::fmt;
use std::ops::Range;

mod layout;
mod lenient;

pub use layout::{LAYOUT_ATTRIBUTES, LAYOUT_ELEMENTS};
pub use lenient::read_lenient;

/// The bounds of the numbers a file states, wider than any score's: a value outside them is a
/// gap where it is (as a value out of its set is), and the arithmetic the readers do with the
/// values that pass stays in range whatever the file says.
pub mod limits {
    /// `<divisions>`: from 1.
    pub const DIVISIONS: i64 = 1 << 20;
    /// A `<duration>` (or an `<offset>`, either way) in divisions.
    pub const DURATION: i64 = 1 << 31;
    /// `<staves>` and a `<staff>` number.
    pub const STAVES: i64 = 16;
    /// The dots of a note (or of a tuplet's normal note).
    pub const DOTS: u32 = 8;
    /// A tuplet's actual or normal notes.
    pub const TUPLET: i64 = 999;
    /// A pitch's alteration, either way, in semitones.
    pub const ALTER: i64 = 3;
    /// A pitch's octave: from 0.
    pub const OCTAVE: i64 = 9;
    /// A repeat's `times`.
    pub const REPEAT_TIMES: i64 = 99;
    /// The most beats of a time signature, or the largest beat type.
    pub const TIME_NUMBER: i64 = 1024;
}

/// `text` parsed as XML (a DTD allowed: MusicXML files carry one), unless it is nested too
/// deep to parse ([`super::text::too_deep`]). Every parse of a score's text goes through here.
pub(crate) fn parse(text: &str) -> Result<roxmltree::Document<'_>, String> {
    if let Some(why) = super::text::too_deep(text) {
        return Err(why);
    }
    let opt = roxmltree::ParsingOptions {
        allow_dtd: true,
        ..Default::default()
    };
    roxmltree::Document::parse_with_options(text, opt).map_err(|e| e.to_string())
}

/// Something in the file the reader has no field for, or a value it cannot take: where it is
/// and what it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unread {
    /// The part it is in, counted from 0 in file order (none in the header).
    pub part: Option<usize>,
    /// The measure it is in, counted from 0 by position in its part (none outside one).
    pub bar: Option<usize>,
    /// Where, as `part[1]/measure[12]/note[3]/notations/foo` (counted from 1, as XPath does;
    /// an element is given its place among its namesakes where it has any, and always in a
    /// part and in a measure).
    pub path: String,
    /// What: `element foo`, `attribute bar`, `text "x"`, `no <duration>`, `value "x" of type`.
    pub what: String,
}

impl fmt::Display for Unread {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.path, self.what)
    }
}

impl std::error::Error for Unread {}

/// Something the lenient reading ([`read_lenient`]) found in the file and has no field for, or
/// a value it could not take: recorded where it is, never passed over unseen. (The strict
/// reader, `musicxml::read::whole`, refuses the file at the first of these instead.)
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Gap {
    /// What it is, for a person and for counting: `element slide`, `attribute foo of bar`,
    /// `value "x" of type`, `text "..."`, `no <duration>`.
    pub what: String,
    /// Where, in the same form as [`Unread::path`].
    pub path: String,
    /// The measure item (index into [`XMeasure::items`]) it is in or on, when it is in one.
    pub item: Option<usize>,
    /// The item's core could not be read (a note with no usable duration or pitch, a backup
    /// with no duration): the measure's timeline cannot be trusted.
    pub fatal: bool,
}

/// The gap of a note with neither `<duration>` nor `<type>`, with the length it is heard at.
/// MusicXML gives it no length and no default; the player hears a quarter, the beat of 4/4,
/// the time a file is taken to be in where it states none, so that each note sounds after the
/// one before it rather than all at once.
pub const LENGTH_UNSTATED: &str =
    "note with neither duration nor type (no length stated: heard as a quarter, 4/4's beat)";

/// A byte range in the text read.
pub type Span = Range<u32>;

/// A whole file.
#[derive(Clone, Debug, PartialEq)]
pub struct XScore {
    pub header: Header,
    pub parts: Vec<XPart>,
}

/// Everything before the parts.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Header {
    /// `<score-partwise version>`.
    pub version: Option<String>,
    /// `<work><work-title>`.
    pub work_title: Option<String>,
    /// `<work><work-number>`.
    pub work_number: Option<String>,
    pub movement_number: Option<String>,
    pub movement_title: Option<String>,
    pub identification: Option<Identification>,
    pub credits: Vec<Credit>,
    pub part_list: Vec<ScorePart>,
    /// The names of the header's elements no field takes, in order (`defaults`): passed over,
    /// since the header is written back as its bytes.
    pub foreign: Vec<String>,
    /// What the lenient reading found in the header and has no field for (these close no
    /// measure).
    pub gaps: Vec<Gap>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Identification {
    pub creators: Vec<Creator>,
    pub rights: Vec<String>,
    pub encoding: Option<Encoding>,
    pub source: Option<String>,
    /// `<relation>`s, as written.
    pub relations: Vec<String>,
    /// `<miscellaneous-field name>`: (name, text).
    pub miscellaneous: Vec<(String, String)>,
}

/// `<creator type>`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Creator {
    pub kind: Option<String>,
    pub text: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Encoding {
    pub software: Vec<String>,
    pub date: Vec<String>,
    pub encoder: Vec<String>,
    pub supports: Vec<Supports>,
    /// `<encoding-description>`s.
    pub descriptions: Vec<String>,
}

/// `<supports element type>`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Supports {
    pub element: String,
    pub yes: bool,
    /// `attribute` and `value`: the element's attribute (and its value) that is supported.
    pub attribute: Option<String>,
    pub value: Option<String>,
}

/// `<credit page>`: its types, then its words.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Credit {
    pub page: Option<u32>,
    pub types: Vec<String>,
    pub words: Vec<CreditWords>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct CreditWords {
    pub justify: Option<String>,
    pub valign: Option<String>,
    pub font_size: Option<String>,
    pub text: String,
}

/// A `<score-part>` of the part list.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ScorePart {
    pub id: String,
    pub name: String,
    /// `<part-abbreviation>`.
    pub abbreviation: Option<String>,
    pub instruments: Vec<ScoreInstrument>,
    pub midi: Vec<MidiInstrument>,
    /// `<midi-device>`s (given: playback).
    pub midi_devices: Vec<MidiDevice>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ScoreInstrument {
    pub id: String,
    pub name: String,
    pub sound: Option<String>,
    /// `<instrument-abbreviation>`.
    pub abbreviation: Option<String>,
    /// `<solo/>`.
    pub solo: bool,
    /// `<ensemble>`: its size as written (empty for an ensemble of no stated size).
    pub ensemble: Option<String>,
    /// `<virtual-instrument>`: (`virtual-library`, `virtual-name`) (given: playback).
    pub virtual_instrument: Option<(Option<String>, Option<String>)>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct MidiInstrument {
    pub id: String,
    pub channel: Option<u32>,
    pub program: Option<u32>,
    /// As the file counts it, from 1.
    pub unpitched: Option<u32>,
    /// The rest is given (playback): `<midi-name>`, `<midi-bank>`, `<volume>`, `<pan>`,
    /// `<elevation>`, as written.
    pub name: Option<String>,
    pub bank: Option<String>,
    pub volume: Option<String>,
    pub pan: Option<String>,
    pub elevation: Option<String>,
}

/// `<midi-device id port>` (given: playback).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MidiDevice {
    pub id: Option<String>,
    pub port: Option<String>,
    pub text: String,
}

/// A `<part>`.
#[derive(Clone, Debug, PartialEq)]
pub struct XPart {
    pub id: String,
    /// The `<part>` element's bytes, from `<part` to `</part>`.
    pub range: Span,
    pub measures: Vec<XMeasure>,
}

/// A `<measure>`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct XMeasure {
    /// From `<measure` to `</measure>` (the source layer's piece adds the line around it).
    pub range: Span,
    pub number: String,
    pub implicit: Option<bool>,
    /// `text`: the number as printed, where it is not the number (given).
    pub text: Option<String>,
    pub items: Vec<Item>,
    /// What the lenient reading found in the measure and has no field for.
    pub gaps: Vec<Gap>,
}

/// One of a measure's children, with its bytes.
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub range: Span,
    pub what: What,
}

#[derive(Clone, Debug, PartialEq)]
pub enum What {
    Print(Print),
    Barline(Barline),
    Attributes(Box<Attributes>),
    Note(Box<Note>),
    /// `<backup><duration>`, in divisions (a decimal read exactly).
    Backup(Q),
    Forward(Forward),
    Direction(Box<Direction>),
    Harmony(Box<Harmony>),
    FiguredBass(FiguredBass),
    /// A `<sound>` of its own, outside a direction.
    Sound(Box<Sound>),
    Listening(Listening),
    Grouping(Grouping),
    Link(Link),
    Bookmark(Bookmark),
    /// An element the lenient reading has no field for (its name), recorded as a gap too.
    Unknown(String),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Print {
    pub new_page: Option<bool>,
    pub new_system: Option<bool>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Barline {
    /// `left`, `right` or `middle`.
    pub location: Option<&'static str>,
    pub style: Option<&'static str>,
    pub ending: Option<Ending>,
    pub repeat: Option<Repeat>,
    /// `<fermata>`s over the barline.
    pub fermatas: Vec<Fermata>,
    /// A `<segno>` or `<coda>` sign on the barline.
    pub segno: Option<Sign>,
    pub coda: Option<Sign>,
}

/// A `<fermata type>` of a barline, and its shape (`angled`; empty for the plain one).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Fermata {
    pub kind: Option<&'static str>,
    pub shape: String,
}

/// A `<segno>` or `<coda>` sign: its `id` and its SMuFL glyph where another than the plain one.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sign {
    pub id: Option<String>,
    pub smufl: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Ending {
    /// As written: `1`, `1, 2`.
    pub number: String,
    /// `start`, `stop` or `discontinue`.
    pub kind: &'static str,
    /// What is printed (`1.`); empty where none is.
    pub text: String,
    /// `print-object` (given: a hidden ending bracket).
    pub print_object: Option<bool>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Repeat {
    /// `forward` or `backward`.
    pub direction: &'static str,
    pub times: Option<u32>,
    /// `winged`: `none`, `straight`, `curved`, `double-straight`, `double-curved`.
    pub winged: Option<&'static str>,
    /// `after-jump` (given: playback).
    pub after_jump: Option<bool>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Attributes {
    pub divisions: Option<i64>,
    pub keys: Vec<Key>,
    pub times: Vec<Time>,
    pub staves: Option<u8>,
    /// `<part-symbol>` (given: how a part's staves are joined).
    pub part_symbol: Option<PartSymbol>,
    /// `<instruments>`: how many instruments the part has.
    pub instruments: Option<u32>,
    pub clefs: Vec<Clef>,
    pub staff_details: Vec<StaffDetails>,
    pub transposes: Vec<Transpose>,
}

/// `<part-symbol top-staff bottom-staff>`: `brace`, `bracket`, `line`, `square`, `none`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PartSymbol {
    pub value: &'static str,
    pub top_staff: Option<u8>,
    pub bottom_staff: Option<u8>,
}

/// `<key number>`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Key {
    pub number: Option<u8>,
    pub fifths: i32,
    pub mode: Option<String>,
    /// `<cancel location>`: the fifths of the key cancelled, and where its naturals stand
    /// (given).
    pub cancel: Option<(i32, Option<&'static str>)>,
    /// `print-object` (given: a hidden key signature).
    pub print_object: Option<bool>,
}

/// `<time number symbol>`: its beats and beat types as written (`3+2` over `8`), several
/// where a time is a sum of times, or no time at all.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Time {
    pub number: Option<u8>,
    pub symbol: Option<&'static str>,
    pub signatures: Vec<(String, String)>,
    pub senza_misura: bool,
    /// `separator` (given): `none`, `horizontal`, `diagonal`, `vertical`, `adjacent`.
    pub separator: Option<&'static str>,
    /// `print-object` (given: a hidden time signature).
    pub print_object: Option<bool>,
}

/// `<clef number>`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Clef {
    pub number: Option<u8>,
    pub sign: String,
    pub line: Option<u8>,
    pub octave_change: Option<i32>,
    /// `after-barline`: a clef change at a bar's start drawn after its barline.
    pub after_barline: Option<bool>,
    /// `additional`: a clef said again beside another.
    pub additional: Option<bool>,
    /// `print-object` (given: a hidden clef).
    pub print_object: Option<bool>,
}

/// `<staff-details number>`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StaffDetails {
    pub number: Option<u8>,
    /// `<staff-type>`: `ossia`, `editorial`, `cue`, `alternate`, `regular`.
    pub staff_type: Option<&'static str>,
    pub lines: Option<u8>,
    pub tunings: Vec<Tuning>,
    /// `<capo>`.
    pub capo: Option<u32>,
    /// `show-frets` (given): `numbers` or `letters`.
    pub show_frets: Option<&'static str>,
}

/// `<staff-tuning line>`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tuning {
    pub line: Option<u8>,
    pub step: String,
    pub alter: Option<i32>,
    pub octave: i32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Transpose {
    /// `number`: the staff it is for.
    pub number: Option<u8>,
    pub diatonic: Option<i32>,
    pub chromatic: i32,
    pub octave_change: Option<i32>,
    /// `<double/>`: played an octave below as well.
    pub double: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Forward {
    /// In divisions (a decimal read exactly).
    pub duration: Q,
    pub voice: Option<String>,
    pub staff: Option<u8>,
}

/// A `<note>`, its children in the order MusicXML has them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Note {
    pub print_object: Option<bool>,
    pub grace: Option<Grace>,
    pub cue: bool,
    pub chord: bool,
    pub sound: Sounding,
    /// A `<pitch>`'s `<alter>` that is not a whole number of semitones (a quarter-tone), as
    /// written; its `alter` is then the nearest semitone.
    pub alter_micro: Option<f64>,
    /// In divisions: MusicXML's `positive-divisions` is a decimal (`7.5` in 6 to the quarter is
    /// a quarter and a quarter of one), read exactly.
    pub duration: Option<Q>,
    /// No `<duration>` written, the note having a `<type>` (not a grace note's): it lasts its
    /// value, which the reader puts in `duration`.
    pub duration_unwritten: bool,
    /// Neither `<duration>` nor `<type>` written (not a grace note): no length is stated, and
    /// the note is a gap ([`LENGTH_UNSTATED`]); the reader times it as a quarter.
    pub length_unstated: bool,
    /// Each `<tie type>`.
    pub ties: Vec<&'static str>,
    /// `<instrument id>`.
    pub instrument: Option<String>,
    pub voice: Option<String>,
    pub kind: Option<NoteType>,
    pub dots: u32,
    pub accidental: Option<Accidental>,
    pub time_modification: Option<TimeModification>,
    pub stem: Option<&'static str>,
    pub notehead: Option<Notehead>,
    pub staff: Option<u8>,
    pub beams: Vec<Beam>,
    pub notations: Vec<Notations>,
    pub lyrics: Vec<Lyric>,
    /// The note's `id` (given).
    pub id: Option<String>,
    /// The first `<dot placement>` (given).
    pub dot_placement: Option<&'static str>,
    /// `print-dot` and `print-lyric` (given).
    pub print_dot: Option<bool>,
    pub print_lyric: Option<bool>,
    /// How it is played (given), as written: `dynamics`, `end-dynamics`, `attack`, `release`,
    /// `pizzicato`, `time-only`, `<play>`.
    pub playback: Playback,
}

/// A note's playback attributes and `<play>` (given), as written.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Playback {
    pub dynamics: Option<String>,
    pub end_dynamics: Option<String>,
    pub attack: Option<String>,
    pub release: Option<String>,
    pub pizzicato: Option<bool>,
    pub time_only: Option<String>,
    pub play: Option<Play>,
}

/// `<play id>`: how something is to be played (given).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Play {
    pub id: Option<String>,
    pub items: Vec<PlayItem>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum PlayItem {
    Ipa(String),
    Mute(String),
    SemiPitched(String),
    /// `<other-play type>`.
    Other {
        kind: Option<String>,
        text: String,
    },
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Grace {
    pub slash: Option<bool>,
    /// A percentage, as written.
    pub steal_time_previous: Option<String>,
    pub steal_time_following: Option<String>,
    /// `make-time`, in divisions as written.
    pub make_time: Option<String>,
}

/// What a note is: a pitch, a place on a percussion staff, or a rest.
#[derive(Clone, Debug, PartialEq)]
pub enum Sounding {
    Pitch {
        step: char,
        alter: Option<i32>,
        octave: i32,
    },
    Unpitched {
        step: char,
        octave: i32,
    },
    Rest {
        measure: Option<bool>,
        /// `<display-step>` and `<display-octave>`: the height it is drawn at (given).
        display: Option<(char, i32)>,
    },
}

impl Default for Sounding {
    fn default() -> Self {
        Sounding::Rest {
            measure: None,
            display: None,
        }
    }
}

/// `<type size>`: `quarter`, `16th`, `breve`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct NoteType {
    pub value: &'static str,
    pub size: Option<&'static str>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Accidental {
    pub value: &'static str,
    pub parentheses: Option<bool>,
    pub bracket: Option<bool>,
    /// `cautionary` and `editorial` (given).
    pub cautionary: Option<bool>,
    pub editorial: Option<bool>,
    /// `smufl`: the glyph of an `other-accidental`, or another than the plain one.
    pub smufl: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TimeModification {
    pub actual: u32,
    pub normal: u32,
    /// `<normal-type>` and its `<normal-dot>`s.
    pub normal_type: Option<&'static str>,
    pub normal_dots: u32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Notehead {
    pub value: String,
    pub filled: Option<bool>,
    /// `parentheses`: the head drawn in parentheses.
    pub parentheses: Option<bool>,
    /// `smufl`: the glyph of an `other` head, or another than the plain one.
    pub smufl: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Beam {
    pub number: Option<u8>,
    /// `begin`, `continue`, `end`, `forward hook`, `backward hook`.
    pub value: &'static str,
    /// `fan` (given: a feathered beam): `accel`, `rit`, `none`.
    pub fan: Option<&'static str>,
    /// `repeater` (given).
    pub repeater: Option<bool>,
}

/// One `<notations>`: its marks in order.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Notations {
    pub items: Vec<Notation>,
    /// `print-object` (given: a tuplet's number and bracket hidden).
    pub print_object: Option<bool>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Notation {
    Tied {
        kind: &'static str,
        number: Option<u8>,
        /// `line-type`: `solid`, `dashed`, `dotted`, `wavy`.
        line_type: Option<&'static str>,
        /// `placement` and `orientation` (given).
        placement: Option<&'static str>,
        orientation: Option<&'static str>,
    },
    Slur {
        kind: &'static str,
        number: Option<u8>,
        line_type: Option<&'static str>,
        placement: Option<&'static str>,
        orientation: Option<&'static str>,
    },
    /// The numbers of its `<tuplet-actual>` and `<tuplet-normal>` where they are written.
    Tuplet {
        kind: &'static str,
        number: Option<u8>,
        bracket: Option<bool>,
        actual: Option<u32>,
        normal: Option<u32>,
        /// The note value and dots of its `<tuplet-actual>` and `<tuplet-normal>`
        /// (`<tuplet-type>`, `<tuplet-dot>`), where written.
        actual_type: Option<(&'static str, u32)>,
        normal_type: Option<(&'static str, u32)>,
        /// `show-number`, `show-type` (`actual`, `both`, `none`), `line-shape`, `placement`
        /// (given).
        show_number: Option<&'static str>,
        show_type: Option<&'static str>,
        line_shape: Option<&'static str>,
        placement: Option<&'static str>,
    },
    Glissando {
        kind: &'static str,
        number: Option<u8>,
        line_type: Option<&'static str>,
        text: String,
    },
    /// `<slide>`: a portamento line.
    Slide {
        kind: &'static str,
        number: Option<u8>,
        line_type: Option<&'static str>,
        text: String,
    },
    Ornaments(Vec<Ornament>),
    Technical(Vec<Technical>),
    /// The marks in order (`staccato`, `breath-mark`).
    Articulations(Vec<Mark>),
    /// A `<dynamics>` among a note's notations.
    Dynamics(Vec<Dynamic>),
    /// `<fermata type>` and its shape (`angled`; empty for the plain one).
    Fermata {
        kind: Option<&'static str>,
        shape: String,
    },
    /// `<arpeggiate number direction>`: `direction` is `up` or `down` (an arrow).
    Arpeggiate {
        number: Option<u8>,
        direction: Option<&'static str>,
    },
    /// `<non-arpeggiate type number>`: the bracket's `top` or `bottom`.
    NonArpeggiate {
        kind: &'static str,
        number: Option<u8>,
    },
    /// An `<accidental-mark>` of the notations themselves (outside `<ornaments>`).
    AccidentalMark(AccidentalMark),
    /// `<other-notation type number smufl>` and its text.
    OtherNotation {
        kind: &'static str,
        number: Option<u8>,
        smufl: Option<String>,
        text: String,
    },
}

/// A mark by its element's name (an articulation, an ornament, a technical mark), with what
/// the element says besides.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mark {
    /// The element's name: `staccato`, `trill-mark`, `up-bow`, `other-articulation`.
    pub name: &'static str,
    /// `placement` (given).
    pub placement: Option<&'static str>,
    /// `type`: a strong accent's `up` or `down` (given).
    pub kind: Option<&'static str>,
    /// The element's text: a breath mark's or caesura's shape (given), an `other-*` mark's
    /// text; empty where none.
    pub text: String,
    /// `smufl`: the glyph, where named.
    pub smufl: Option<String>,
}

impl Mark {
    /// A mark of nothing but its name.
    pub fn named(name: &'static str) -> Mark {
        Mark {
            name,
            ..Mark::default()
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Ornament {
    /// An element by its name: `trill-mark`, `turn`, `mordent`, `other-ornament`.
    Mark(Mark),
    Tremolo {
        kind: Option<&'static str>,
        marks: u8,
    },
    WavyLine {
        kind: &'static str,
        number: Option<u8>,
    },
    AccidentalMark(AccidentalMark),
}

/// `<accidental-mark>`: an accidental over or under a mark.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AccidentalMark {
    pub placement: Option<&'static str>,
    pub value: &'static str,
    pub parentheses: Option<bool>,
    pub bracket: Option<bool>,
    /// `cautionary` and `editorial` (given).
    pub cautionary: Option<bool>,
    pub editorial: Option<bool>,
    /// `smufl`: the glyph of an `other-accidental`.
    pub smufl: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Technical {
    /// An element by its name: `up-bow`, `open-string`.
    Mark(Mark),
    Fingering {
        text: String,
        /// `substitution`, `alternate` (given: drawn in parentheses or after a dash).
        substitution: Option<bool>,
        alternate: Option<bool>,
        /// `placement` (given).
        placement: Option<&'static str>,
    },
    /// `<harmonic>`: `natural` or `artificial`, then which of the chord's pitches the note is
    /// (`base-pitch`, `touching-pitch`, `sounding-pitch`), where written.
    Harmonic {
        kind: Option<&'static str>,
        pitch: Option<&'static str>,
    },
    String(u32),
    Fret(u32),
    /// A mark with a text: `pluck`, `tap`, `handbell`, `other-technical` (the text as written).
    Text {
        name: &'static str,
        text: String,
        smufl: Option<String>,
    },
    /// `<hammer-on>` or `<pull-off>`: (name, type, number, text).
    Legato {
        name: &'static str,
        kind: &'static str,
        number: Option<u8>,
        text: String,
    },
}

/// `<lyric number>`: its syllables (more than one where `<elision>` joins them) and its
/// extender.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Lyric {
    pub number: Option<String>,
    pub syllables: Vec<Syllable>,
    pub extend: bool,
    /// `name`: the verse's name (`chorus`).
    pub name: Option<String>,
    /// `<extend type>`: `start`, `stop`, `continue`.
    pub extend_type: Option<&'static str>,
    /// `<laughing/>`, `<humming/>`, `<end-line/>`, `<end-paragraph/>`.
    pub laughing: bool,
    pub humming: bool,
    pub end_line: bool,
    pub end_paragraph: bool,
    /// `xml:lang` on the lyric.
    pub lang: Option<String>,
    /// `placement` and `print-object` (given: a hidden lyric).
    pub placement: Option<&'static str>,
    pub print_object: Option<bool>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Syllable {
    /// The `<elision>` before it (none before the first).
    pub elision: Option<String>,
    pub syllabic: Option<&'static str>,
    pub text: String,
    /// The text's `xml:lang`.
    pub lang: Option<String>,
}

/// A `<direction>`: its types (each holding one mark or more), then where it is and what is
/// played.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Direction {
    pub placement: Option<&'static str>,
    pub types: Vec<Vec<DirMark>>,
    pub offset: Option<i64>,
    pub voice: Option<String>,
    pub staff: Option<u8>,
    pub sound: Option<Sound>,
    /// `directive` (given: drawn as a tempo is, at the system's start).
    pub directive: Option<bool>,
    /// The `<offset sound>`: whether the offset moves the playing too (given).
    pub offset_sound: Option<bool>,
    /// `<listening>` in the direction.
    pub listening: Option<Listening>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum DirMark {
    Dynamics(Vec<Dynamic>),
    Wedge {
        kind: &'static str,
        number: Option<u8>,
        /// `niente`: a hairpin from or to nothing.
        niente: Option<bool>,
        line_type: Option<&'static str>,
    },
    Words {
        text: String,
        font_weight: Option<String>,
        font_style: Option<String>,
    },
    Dashes {
        kind: &'static str,
        number: Option<u8>,
    },
    /// `<bracket type number line-end line-type>`: a text line's bracket.
    Bracket {
        kind: &'static str,
        number: Option<u8>,
        line_end: Option<&'static str>,
        line_type: Option<&'static str>,
    },
    OctaveShift {
        kind: &'static str,
        size: Option<u8>,
        number: Option<u8>,
    },
    Pedal {
        kind: &'static str,
        line: Option<bool>,
        sign: Option<bool>,
        /// `abbreviated` (given).
        abbreviated: Option<bool>,
    },
    /// A metronome mark: `beat_unit` = `per_minute`, or `beat_unit` = `second` (a note
    /// equal to a note, with `per_minute` empty).
    Metronome {
        beat_unit: &'static str,
        dots: u32,
        /// As written: `120`, `92.5`, `c. 72`.
        per_minute: String,
        /// The second beat unit and its dots, where one note equals another.
        second: Option<(&'static str, u32)>,
        /// `parentheses`.
        parentheses: Option<bool>,
        /// `print-object` (given).
        print_object: Option<bool>,
    },
    Rehearsal(String),
    Segno(Sign),
    Coda(Sign),
    /// `<other-direction smufl>` and its text.
    OtherDirection {
        text: String,
        smufl: Option<String>,
        /// `print-object` (given).
        print_object: Option<bool>,
    },
    /// `<symbol>`: a SMuFL glyph by its name.
    Symbol(String),
    /// `<string-mute type>`: `on` or `off`.
    StringMute(&'static str),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Dynamic {
    /// An element by its name: `mf`, `sfz`.
    Mark(&'static str),
    Other(String),
}

/// `<sound>`: its attributes as written, and what it holds.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sound {
    pub tempo: Option<String>,
    pub dynamics: Option<String>,
    pub damper_pedal: Option<String>,
    pub segno: Option<String>,
    pub coda: Option<String>,
    pub tocoda: Option<String>,
    pub fine: Option<String>,
    pub dalsegno: Option<String>,
    pub dacapo: Option<String>,
    /// Given (playback), as written: `soft-pedal`, `sostenuto-pedal`, `forward-repeat`,
    /// `time-only`, `pizzicato`, `pan`, `elevation`, `divisions`, `id`.
    pub soft_pedal: Option<String>,
    pub sostenuto_pedal: Option<String>,
    pub forward_repeat: Option<String>,
    pub time_only: Option<String>,
    pub pizzicato: Option<String>,
    pub pan: Option<String>,
    pub elevation: Option<String>,
    pub divisions: Option<String>,
    pub id: Option<String>,
    /// `<instrument-change>`s: the part's instrument changes here.
    pub instrument_changes: Vec<InstrumentChange>,
    pub midi_devices: Vec<MidiDevice>,
    pub midi_instruments: Vec<MidiInstrument>,
    pub play: Option<Play>,
    pub swing: Option<Swing>,
    pub offset: Option<i64>,
}

/// `<instrument-change id>`: the instrument the part changes to (as `<score-instrument>` says
/// one, inside it or in place of it).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct InstrumentChange {
    pub id: Option<String>,
    pub sound: Option<String>,
    pub solo: bool,
    pub ensemble: Option<String>,
    pub virtual_instrument: Option<(Option<String>, Option<String>)>,
    pub instruments: Vec<ScoreInstrument>,
}

/// `<swing>` (given: playback): `<straight/>`, or `first`:`second` with its type and style.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Swing {
    pub straight: bool,
    pub first: Option<u32>,
    pub second: Option<u32>,
    pub kind: Option<&'static str>,
    pub style: Option<String>,
}

/// `<listening>`: `<sync type latency>`s and `<other-listening type>`s, then its offset.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Listening {
    pub syncs: Vec<(String, Option<String>)>,
    pub others: Vec<(String, String)>,
    pub offset: Option<i64>,
}

/// `<grouping type number member-of>` and its `<feature type>`s.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Grouping {
    pub kind: &'static str,
    pub number: Option<String>,
    pub member_of: Option<String>,
    pub features: Vec<(Option<String>, String)>,
}

/// `<link xlink:href name element position>`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Link {
    pub href: String,
    pub name: Option<String>,
    pub element: Option<String>,
    pub position: Option<u32>,
}

/// `<bookmark id name element position>`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Bookmark {
    pub id: String,
    pub name: Option<String>,
    pub element: Option<String>,
    pub position: Option<u32>,
}

/// `<harmony>`: a chord symbol.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Harmony {
    pub placement: Option<&'static str>,
    pub root: Root,
    pub kind: HarmonyKind,
    /// `<inversion>`.
    pub inversion: Option<u32>,
    pub bass: Option<(char, Option<i32>)>,
    pub degrees: Vec<Degree>,
    pub staff: Option<u8>,
    pub offset: Option<i64>,
    /// The `<offset sound>` (given).
    pub offset_sound: Option<bool>,
    /// The fretboard diagram drawn with it (given).
    pub frame: Option<crate::model::Fretboard>,
    /// `print-frame`, `print-object` (given).
    pub print_frame: Option<bool>,
    pub print_object: Option<bool>,
    /// `type`: `explicit`, `implied`, `alternate`.
    pub harmony_type: Option<&'static str>,
    /// The bass's `<bass-separator>` and `arrangement` (given): how the slash is drawn.
    pub bass_separator: Option<String>,
    pub bass_arrangement: Option<&'static str>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Root {
    pub step: char,
    /// The `text` printed for the step (`""` for no chord).
    pub step_text: Option<String>,
    pub alter: Option<i32>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct HarmonyKind {
    /// `major`, `dominant`, `none`.
    pub value: String,
    pub text: Option<String>,
    /// `use-symbols`, `stack-degrees`, `parentheses-degrees`, `bracket-degrees` (given).
    pub use_symbols: Option<bool>,
    pub stack_degrees: Option<bool>,
    pub parentheses_degrees: Option<bool>,
    pub bracket_degrees: Option<bool>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Degree {
    pub value: u32,
    pub alter: i32,
    /// `add`, `alter`, `subtract`.
    pub kind: &'static str,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct FiguredBass {
    pub figures: Vec<Figure>,
    /// `<duration>`, where written.
    pub duration: Option<i64>,
    /// `parentheses` (given).
    pub parentheses: Option<bool>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Figure {
    pub prefix: Option<&'static str>,
    pub number: Option<String>,
    pub suffix: Option<&'static str>,
    /// `<extend type>`, where it has one (`Some(None)`: an `<extend/>` with no type).
    pub extend: Option<Option<&'static str>>,
}

// the closed sets of values

const YES_NO: &[&str] = &["yes", "no"];
const START_STOP: &[&str] = &["start", "stop"];
const START_STOP_CONTINUE: &[&str] = &["start", "stop", "continue"];
const WEDGE: &[&str] = &["crescendo", "diminuendo", "stop", "continue"];
const PEDAL: &[&str] = &[
    "start",
    "stop",
    "sostenuto",
    "change",
    "continue",
    "discontinue",
    "resume",
];
const OCTAVE_SHIFT: &[&str] = &["up", "down", "stop", "continue"];
const BEAM: &[&str] = &["begin", "continue", "end", "forward hook", "backward hook"];
const STEM: &[&str] = &["down", "up", "double", "none"];
const NOTE_TYPES: &[&str] = &[
    "1024th", "512th", "256th", "128th", "64th", "32nd", "16th", "eighth", "quarter", "half",
    "whole", "breve", "long", "maxima",
];
const SIZE: &[&str] = &["full", "cue", "grace-cue", "large"];
const SYLLABIC: &[&str] = &["single", "begin", "end", "middle"];
const BAR_STYLE: &[&str] = &[
    "regular",
    "dotted",
    "dashed",
    "heavy",
    "light-light",
    "light-heavy",
    "heavy-light",
    "heavy-heavy",
    "tick",
    "short",
    "none",
];
const LOCATION: &[&str] = &["left", "right", "middle"];
const REPEAT: &[&str] = &["backward", "forward"];
const ENDING: &[&str] = &["start", "stop", "discontinue"];
const PLACEMENT: &[&str] = &["above", "below"];
const FERMATA: &[&str] = &["upright", "inverted"];
const TREMOLO: &[&str] = &["single", "start", "stop", "unmeasured"];
const TIME_SYMBOL: &[&str] = &[
    "common",
    "cut",
    "single-number",
    "note",
    "dotted-note",
    "normal",
];
const LINE_TYPE: &[&str] = &["solid", "dashed", "dotted", "wavy"];
const DEGREE: &[&str] = &["add", "alter", "subtract"];
const HARMONIC_PITCH: &[&str] = &["base-pitch", "touching-pitch", "sounding-pitch"];
const HARMONIC_KIND: &[&str] = &["natural", "artificial"];

/// The name of an element as the set's own word, if it is in the set.
fn named(set: &[&'static str], name: &str) -> Option<&'static str> {
    set.iter().find(|s| **s == name).copied()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(measure: &str) -> String {
        format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE score-partwise PUBLIC \"-//Recordare//DTD MusicXML 4.0 Partwise//EN\" \"http://www.musicxml.org/dtds/partwise.dtd\">\n<score-partwise version=\"4.0\">\n  <part-list>\n    <score-part id=\"P1\">\n      <part-name>A</part-name>\n    </score-part>\n  </part-list>\n  <part id=\"P1\">\n    <measure number=\"1\">\n      <attributes><divisions>1</divisions></attributes>\n    </measure>\n{measure}  </part>\n</score-partwise>\n"
        )
    }

    const NOTE: &str = "    <measure number=\"2\">\n      <note><pitch><step>C</step><octave>4</octave></pitch><duration>4</duration><voice>1</voice><type>whole</type><notations><articulations><staccato/></articulations></notations><lyric number=\"1\"><syllabic>single</syllabic><text xml:lang=\"de\">a&amp;b</text><elision>\u{203F}</elision><text>c</text><extend/></lyric></note>\n    </measure>\n";

    #[test]
    fn a_note_is_read() {
        let x = read_lenient(&file(NOTE)).unwrap();
        assert!(gaps(&x).is_empty());
        assert_eq!(x.parts.len(), 1);
        let m = &x.parts[0].measures[1];
        assert_eq!(m.number, "2");
        let What::Note(n) = &m.items[0].what else {
            panic!("not a note");
        };
        assert_eq!(
            n.sound,
            Sounding::Pitch {
                step: 'C',
                alter: None,
                octave: 4
            }
        );
        assert_eq!(n.duration, Some(Q::new(4, 1)));
        assert_eq!(
            n.notations[0].items,
            vec![Notation::Articulations(vec![Mark::named("staccato")])]
        );
        let l = &n.lyrics[0];
        assert_eq!(l.syllables[0].text, "a&b");
        assert_eq!(l.syllables[0].lang.as_deref(), Some("de"));
        assert_eq!(l.syllables[1].elision.as_deref(), Some("\u{203F}"));
        assert!(l.extend);
        let text = file(NOTE);
        let r = &m.items[0].range;
        assert!(text[r.start as usize..r.end as usize].starts_with("<note>"));
        assert!(text[r.start as usize..r.end as usize].ends_with("</note>"));
    }

    /// Every gap the lenient reading records, header first, as (path, what).
    fn gaps(x: &XScore) -> Vec<(String, String)> {
        let mut out: Vec<_> = x.header.gaps.iter().collect();
        for p in &x.parts {
            for m in &p.measures {
                out.extend(&m.gaps);
            }
        }
        out.into_iter()
            .map(|g| (g.path.clone(), g.what.clone()))
            .collect()
    }

    /// The first gap of a file with `measure` as its second measure.
    fn refused(measure: &str) -> (String, String) {
        gaps(&read_lenient(&file(measure)).unwrap())
            .into_iter()
            .next()
            .expect("a gap")
    }

    #[test]
    fn an_unknown_element_is_a_gap_with_its_path() {
        let (path, what) = refused(&NOTE.replace("<staccato/>", "<staccato/><foo/>"));
        assert_eq!(
            path,
            "part[1]/measure[2]/note[1]/notations/articulations/foo"
        );
        assert_eq!(what, "element foo");
        let (path, what) = refused(&NOTE.replace("<voice>", "<foo/><voice>"));
        assert_eq!(path, "part[1]/measure[2]/note[1]/foo");
        assert_eq!(what, "element foo");
    }

    #[test]
    fn an_unknown_attribute_is_a_gap_with_its_path() {
        let (path, what) = refused(&NOTE.replace("<duration>", "<duration bar=\"1\">"));
        assert_eq!(path, "part[1]/measure[2]/note[1]/duration");
        assert!(what.starts_with("attribute bar"), "{what}");
        let (path, what) =
            refused(&NOTE.replace("<measure number=\"2\">", "<measure number=\"2\" foo=\"9\">"));
        assert_eq!(path, "part[1]/measure[2]");
        assert!(what.starts_with("attribute foo"), "{what}");
    }

    #[test]
    fn stray_text_is_a_gap_with_its_path() {
        let (path, what) = refused(&NOTE.replace("<pitch>", "<pitch>x"));
        assert_eq!(path, "part[1]/measure[2]/note[1]/pitch");
        assert_eq!(what, "text \"x\"");
        let (_, what) = refused(&NOTE.replace("<staccato/>", "<staccato>y</staccato>"));
        assert_eq!(what, "text \"y\"");
    }

    #[test]
    fn a_value_out_of_its_set_is_a_gap() {
        let (path, what) = refused(&NOTE.replace("<type>whole", "<type>wholes"));
        assert_eq!(path, "part[1]/measure[2]/note[1]/type");
        assert_eq!(what, "value \"wholes\" of type");
        let (_, what) = refused(&NOTE.replace("<step>C</step><octave>4</octave>", ""));
        assert_eq!(what, "no usable pitch");
    }

    /// An element of a measure with no word for it is an item, so a reader that refuses gaps
    /// sees it by name.
    #[test]
    fn an_unknown_measure_element_is_an_item_and_a_gap() {
        let x = read_lenient(&file(&NOTE.replace("</note>", "</note><foo/>"))).unwrap();
        let m = &x.parts[0].measures[1];
        assert!(m
            .items
            .iter()
            .any(|i| i.what == What::Unknown("foo".into())));
        assert_eq!(gaps(&x)[0].1, "element foo");
    }

    /// The writer's rarer forms, as it writes them.
    const RARE: &str = concat!(
        "    <measure number=\"3\" implicit=\"yes\">\n",
        "      <print new-page=\"yes\"/>\n",
        "      <barline location=\"left\"><bar-style>heavy-light</bar-style><ending number=\"1, 2\" type=\"start\">1, 2.</ending><repeat direction=\"forward\"/></barline>\n",
        "      <attributes><key number=\"1\"><fifths>-3</fifths><mode>minor</mode></key><key number=\"2\"><fifths>0</fifths></key><time symbol=\"cut\"><beats>3+2</beats><beat-type>8</beat-type></time><time number=\"2\"><senza-misura/></time><clef number=\"1\"><sign>G</sign><line>2</line><clef-octave-change>-1</clef-octave-change></clef><staff-details number=\"2\"><staff-lines>6</staff-lines><staff-tuning line=\"1\"><tuning-step>E</tuning-step><tuning-alter>-1</tuning-alter><tuning-octave>2</tuning-octave></staff-tuning></staff-details><transpose><diatonic>-1</diatonic><chromatic>-2</chromatic><octave-change>-1</octave-change></transpose></attributes>\n",
        "      <direction placement=\"above\"><direction-type><words>D.S. al Coda</words></direction-type><sound dalsegno=\"s1\"/></direction>\n",
        "      <direction placement=\"above\"><direction-type><words font-weight=\"bold\">Allegro</words></direction-type><direction-type><metronome><beat-unit>quarter</beat-unit><beat-unit-dot/><per-minute>92.5</per-minute></metronome></direction-type><staff>1</staff><sound tempo=\"138.75\"/></direction>\n",
        "      <direction placement=\"below\"><direction-type><pedal type=\"discontinue\" line=\"no\" sign=\"no\"/></direction-type><voice>1</voice><staff>2</staff></direction>\n",
        "      <direction><direction-type><octave-shift type=\"stop\" size=\"15\" number=\"2\"/></direction-type><voice>1</voice></direction>\n",
        "      <harmony placement=\"above\"><root><root-step>B</root-step><root-alter>-1</root-alter></root><kind text=\"7b9\">dominant</kind><bass><bass-step>D</bass-step></bass><degree><degree-value>9</degree-value><degree-alter>-1</degree-alter><degree-type>add</degree-type></degree><staff>1</staff></harmony>\n",
        "      <harmony placement=\"above\"><root><root-step text=\"\">C</root-step></root><kind text=\"N.C.\">none</kind></harmony>\n",
        "      <figured-bass><figure><prefix>sharp</prefix><figure-number>6</figure-number><suffix>backslash</suffix></figure><figure><extend type=\"continue\"/></figure></figured-bass>\n",
        "      <note print-object=\"no\"><rest/><duration>1</duration><voice>1</voice><type>eighth</type><dot/><time-modification><actual-notes>3</actual-notes><normal-notes>2</normal-notes></time-modification><notations><tuplet type=\"start\" number=\"1\" bracket=\"no\"><tuplet-actual><tuplet-number>3</tuplet-number></tuplet-actual><tuplet-normal><tuplet-number>2</tuplet-number></tuplet-normal></tuplet></notations></note>\n",
        "      <note><grace slash=\"yes\" steal-time-previous=\"25\"/><cue/><unpitched><display-step>E</display-step><display-octave>4</display-octave></unpitched><instrument id=\"P1-D1\"/><voice>1</voice><type size=\"cue\">16th</type><notehead filled=\"no\">x</notehead><staff>2</staff><beam number=\"1\">forward hook</beam></note>\n",
        "      <note><chord/><pitch><step>F</step><alter>1</alter><octave>5</octave></pitch><duration>2</duration><tie type=\"stop\"/><tie type=\"start\"/><voice>5</voice><type>quarter</type><accidental bracket=\"yes\">sharp</accidental><stem>down</stem><notations><tied type=\"stop\"/><tied type=\"start\"/><tied type=\"let-ring\"/><glissando type=\"start\" number=\"1\" line-type=\"wavy\">gliss.</glissando><slur type=\"stop\" number=\"2\"/><ornaments><tremolo type=\"start\">2</tremolo><wavy-line type=\"stop\" number=\"1\"/><turn/><accidental-mark placement=\"above\">sharp</accidental-mark></ornaments><fermata type=\"upright\">angled</fermata><fermata type=\"inverted\"/><technical><fingering>3</fingering><up-bow/><harmonic><artificial/><touching-pitch/></harmonic><string>2</string><fret>5</fret></technical><arpeggiate/></notations></note>\n",
        "      <backup><duration>4</duration></backup>\n",
        "      <forward><duration>2</duration><voice>5</voice><staff>2</staff></forward>\n",
        "      <direction placement=\"below\"><direction-type><dynamics><other-dynamics>sfffz</other-dynamics></dynamics></direction-type><voice>1</voice></direction>\n",
        "      <barline location=\"right\"><bar-style>light-heavy</bar-style><ending number=\"1, 2\" type=\"stop\"/><repeat direction=\"backward\" times=\"3\"/></barline>\n",
        "    </measure>\n",
    );

    #[test]
    fn the_writers_rarer_forms_are_read() {
        let x = read_lenient(&file(RARE)).unwrap();
        assert!(gaps(&x).is_empty());
        let m = &x.parts[0].measures[1];
        assert_eq!(m.implicit, Some(true));
        assert_eq!(m.items.len(), 17);
        let What::Attributes(a) = &m.items[2].what else {
            panic!("not attributes");
        };
        assert_eq!(a.times[0].signatures, vec![("3+2".into(), "8".into())]);
        assert!(a.times[1].senza_misura);
        assert_eq!(a.staff_details[0].tunings[0].alter, Some(-1));
        let What::Note(n) = &m.items[12].what else {
            panic!("not a note");
        };
        assert!(n.chord);
        assert_eq!(n.ties, vec!["stop", "start"]);
        assert_eq!(n.notations[0].items.len(), 10);
        let What::Barline(b) = &m.items[16].what else {
            panic!("not a barline");
        };
        assert_eq!(b.repeat.as_ref().unwrap().times, Some(3));
        assert_eq!(b.ending.as_ref().unwrap().text, "");
    }

    #[test]
    fn a_header_element_no_field_takes_is_passed_over_by_its_name() {
        let t = file("").replace("<part-list>", "<defaults><scaling/></defaults><part-list>");
        let x = read_lenient(&t).unwrap();
        assert_eq!(x.header.foreign, vec!["defaults".to_owned()]);
        assert!(gaps(&x).is_empty());
    }
}
