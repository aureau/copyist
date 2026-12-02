//! The compiler's own MusicXML read element by element, with nothing passed over unseen.
//!
//! [`read`] gives the file as typed data shaped after the file (not after the compiler's
//! model): the header, then each part's measures in file order with their items in order,
//! each with its byte range in the text. Every element, attribute and non-blank text of the
//! file is taken into a field, or the read fails with an [`Unread`] that names it and the
//! measure it is in. The check is mechanical: every element is read through a cursor over
//! its attributes, children and text, and a cursor that is done with an element and has left
//! any of them untaken refuses it. Comments and processing instructions are not music and are
//! passed over.
//!
//! What it reads is what `musicxml::write` can write (round 1 of the design's reader). Lengths
//! stay whole numbers in the file's divisions; texts stay as written (unescaped); values of a
//! closed set (a tie's type, a stem) are checked against the set and kept as the set's words.

use crate::tables::{ARTICULATIONS, DYNAMICS, ORNAMENTS, TECHNICAL};
use roxmltree::Node;
use std::fmt;
use std::ops::Range;
use std::str::FromStr;

mod layout;
mod lenient;

pub use layout::{LAYOUT_ATTRIBUTES, LAYOUT_ELEMENTS};
pub use lenient::read_lenient;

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
/// [`read`] refuses the file at the first of these instead.)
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
    /// `<backup><duration>`.
    Backup(i64),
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
    pub duration: i64,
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
    pub duration: Option<i64>,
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
const TIED: &[&str] = &["start", "stop", "continue", "let-ring"];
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
const ACCIDENTALS: &[&str] = &[
    "sharp",
    "natural",
    "flat",
    "double-sharp",
    "sharp-sharp",
    "flat-flat",
    "natural-sharp",
    "natural-flat",
];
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
const FIGURE_SIGN: &[&str] = &[
    "sharp",
    "flat",
    "natural",
    "double-sharp",
    "flat-flat",
    "sharp-sharp",
    "cross",
    "backslash",
    "slash",
];
const HARMONIC_PITCH: &[&str] = &["base-pitch", "touching-pitch", "sounding-pitch"];
const HARMONIC_KIND: &[&str] = &["natural", "artificial"];

const XML_NS: &str = "http://www.w3.org/XML/1998/namespace";

type R<T> = Result<T, Unread>;

/// Which part and measure a cursor is in, for an [`Unread`].
#[derive(Clone, Copy, Default)]
struct At {
    part: Option<usize>,
    bar: Option<usize>,
}

/// An element being read: what of it is still to be taken. Made and checked only by
/// [`Cur::read`], so no element is left without the check that all of it was taken.
struct Cur<'a, 'i> {
    node: Node<'a, 'i>,
    path: String,
    at: At,
    /// (name, value, taken)
    attrs: Vec<(String, &'a str, bool)>,
    kids: Vec<Node<'a, 'i>>,
    next: usize,
    text_taken: bool,
    /// Whether each child's path names its place among its namesakes even when it has none.
    index_all: bool,
}

impl<'a, 'i> Cur<'a, 'i> {
    /// Read an element with `f`, then check that `f` took all of it.
    fn read<T>(
        node: Node<'a, 'i>,
        path: String,
        at: At,
        index_all: bool,
        f: impl FnOnce(&mut Cur<'a, 'i>) -> R<T>,
    ) -> R<T> {
        let attrs = node
            .attributes()
            .map(|a| {
                let name = match a.namespace() {
                    Some(XML_NS) => format!("xml:{}", a.name()),
                    Some(ns) => format!("{{{ns}}}{}", a.name()),
                    None => a.name().to_owned(),
                };
                (name, a.value(), false)
            })
            .collect();
        let mut c = Cur {
            node,
            path,
            at,
            attrs,
            kids: node.children().filter(|n| n.is_element()).collect(),
            next: 0,
            text_taken: false,
            index_all,
        };
        let v = f(&mut c)?;
        c.finish()?;
        Ok(v)
    }

    fn finish(&self) -> R<()> {
        if let Some(k) = self.kids.get(self.next) {
            return Err(self.fail_at(
                self.kid_path(self.next),
                format!("element {}", k.tag_name().name()),
            ));
        }
        if let Some(a) = self.attrs.iter().find(|a| !a.2) {
            return Err(self.fail(format!("attribute {}", a.0)));
        }
        if !self.text_taken {
            let text = self.all_text();
            if !text.trim().is_empty() {
                return Err(self.fail(format!("text {:?}", text.trim())));
            }
        }
        Ok(())
    }

    fn fail(&self, what: String) -> Unread {
        self.fail_at(self.path.clone(), what)
    }

    fn fail_at(&self, path: String, what: String) -> Unread {
        Unread {
            part: self.at.part,
            bar: self.at.bar,
            path,
            what,
        }
    }

    /// This element as one no field takes.
    fn unknown(&self) -> Unread {
        self.fail(format!("element {}", self.name()))
    }

    fn name(&self) -> &'a str {
        self.node.tag_name().name()
    }

    fn range(&self) -> Span {
        let r = self.node.range();
        r.start as u32..r.end as u32
    }

    fn kid_path(&self, i: usize) -> String {
        let name = self.kids[i].tag_name().name();
        let same = |n: &&Node| n.tag_name().name() == name;
        let k = self.kids[..i].iter().filter(same).count() + 1;
        let all = self.kids.iter().filter(same).count();
        let sep = if self.path.is_empty() { "" } else { "/" };
        if self.index_all || all > 1 {
            format!("{}{sep}{name}[{k}]", self.path)
        } else {
            format!("{}{sep}{name}", self.path)
        }
    }

    // attributes

    fn attr(&mut self, name: &str) -> Option<&'a str> {
        let a = self.attrs.iter_mut().find(|a| a.0 == name)?;
        a.2 = true;
        Some(a.1)
    }

    fn attr_req(&mut self, name: &str) -> R<&'a str> {
        self.attr(name)
            .ok_or_else(|| self.fail(format!("no attribute {name}")))
    }

    fn attr_num<T: FromStr>(&mut self, name: &str) -> R<Option<T>> {
        match self.attr(name) {
            None => Ok(None),
            Some(v) => v
                .trim()
                .parse()
                .map(Some)
                .map_err(|_| self.fail(format!("value {v:?} of {name}"))),
        }
    }

    fn attr_of(&mut self, name: &str, set: &[&'static str]) -> R<Option<&'static str>> {
        match self.attr(name) {
            None => Ok(None),
            Some(v) => match set.iter().find(|s| **s == v) {
                Some(s) => Ok(Some(*s)),
                None => Err(self.fail(format!("value {v:?} of {name}"))),
            },
        }
    }

    fn attr_of_req(&mut self, name: &str, set: &[&'static str]) -> R<&'static str> {
        self.attr_of(name, set)?
            .ok_or_else(|| self.fail(format!("no attribute {name}")))
    }

    fn attr_yes(&mut self, name: &str) -> R<Option<bool>> {
        Ok(self.attr_of(name, YES_NO)?.map(|v| v == "yes"))
    }

    fn attr_string(&mut self, name: &str) -> Option<String> {
        self.attr(name).map(str::to_owned)
    }

    // the element's own text

    fn all_text(&self) -> String {
        self.node
            .children()
            .filter(|n| n.is_text())
            .filter_map(|n| n.text())
            .collect()
    }

    fn text(&mut self) -> String {
        self.text_taken = true;
        self.all_text()
    }

    fn num<T: FromStr>(&mut self) -> R<T> {
        let t = self.text();
        t.trim()
            .parse()
            .map_err(|_| self.fail(format!("text {t:?}")))
    }

    fn of(&mut self, set: &[&'static str]) -> R<&'static str> {
        let t = self.text();
        set.iter()
            .find(|s| **s == t)
            .copied()
            .ok_or_else(|| self.fail(format!("text {t:?}")))
    }

    fn step(&mut self) -> R<char> {
        let t = self.text();
        match t.as_bytes() {
            [c @ b'A'..=b'G'] => Ok(*c as char),
            _ => Err(self.fail(format!("text {t:?}"))),
        }
    }

    // children, in order

    fn peek(&self) -> Option<&'a str> {
        self.kids.get(self.next).map(|n| n.tag_name().name())
    }

    fn take<T>(&mut self, at: At, f: impl FnOnce(&mut Cur<'a, 'i>) -> R<T>) -> R<T> {
        let i = self.next;
        self.next += 1;
        Cur::read(self.kids[i], self.kid_path(i), at, false, f)
    }

    /// The next child, if it is a `name`.
    fn opt<T>(&mut self, name: &str, f: impl FnOnce(&mut Cur<'a, 'i>) -> R<T>) -> R<Option<T>> {
        if self.peek() != Some(name) {
            return Ok(None);
        }
        let at = self.at;
        self.take(at, f).map(Some)
    }

    fn req<T>(&mut self, name: &str, f: impl FnOnce(&mut Cur<'a, 'i>) -> R<T>) -> R<T> {
        self.opt(name, f)?.ok_or_else(|| self.missing(name))
    }

    /// No `name` where one must be: the element that stands there instead is what is not read,
    /// or, with none, the want of it.
    fn missing(&self, name: &str) -> Unread {
        match self.peek() {
            Some(other) => self.fail_at(self.kid_path(self.next), format!("element {other}")),
            None => self.fail(format!("no <{name}>")),
        }
    }

    /// The next children while they are `name`s.
    fn many<T>(&mut self, name: &str, mut f: impl FnMut(&mut Cur<'a, 'i>) -> R<T>) -> R<Vec<T>> {
        let mut out = Vec::new();
        while let Some(v) = self.opt(name, &mut f)? {
            out.push(v);
        }
        Ok(out)
    }

    /// The next child whatever it is: `f` reads it by its name, or refuses it with
    /// [`Cur::unknown`].
    fn any<T>(&mut self, f: impl FnOnce(&mut Cur<'a, 'i>) -> R<T>) -> R<Option<T>> {
        if self.next >= self.kids.len() {
            return Ok(None);
        }
        let at = self.at;
        self.take(at, f).map(Some)
    }

    /// Every child left, each read by `f`.
    fn each<T>(&mut self, mut f: impl FnMut(&mut Cur<'a, 'i>) -> R<T>) -> R<Vec<T>> {
        let mut out = Vec::new();
        while let Some(v) = self.any(&mut f)? {
            out.push(v);
        }
        Ok(out)
    }

    /// An empty `<name/>` next: whether it is there.
    fn flag(&mut self, name: &str) -> R<bool> {
        Ok(self.opt(name, |_| Ok(()))?.is_some())
    }

    fn text_of(&mut self, name: &str) -> R<Option<String>> {
        self.opt(name, |c| Ok(c.text()))
    }

    fn text_req(&mut self, name: &str) -> R<String> {
        self.req(name, |c| Ok(c.text()))
    }

    fn num_of<T: FromStr>(&mut self, name: &str) -> R<Option<T>> {
        self.opt(name, |c| c.num())
    }

    fn num_req<T: FromStr>(&mut self, name: &str) -> R<T> {
        self.req(name, |c| c.num())
    }

    fn of_of(&mut self, name: &str, set: &[&'static str]) -> R<Option<&'static str>> {
        self.opt(name, |c| c.of(set))
    }
}

/// The name of an element as the set's own word, if it is in the set.
fn named(set: &[&'static str], name: &str) -> Option<&'static str> {
    set.iter().find(|s| **s == name).copied()
}

/// Read a MusicXML text whole: every element, attribute and text of it into a field, or the
/// first that is not.
pub fn read(text: &str) -> Result<XScore, Unread> {
    let opt = roxmltree::ParsingOptions {
        allow_dtd: true,
        ..Default::default()
    };
    let doc = roxmltree::Document::parse_with_options(text, opt).map_err(|e| Unread {
        part: None,
        bar: None,
        path: String::new(),
        what: format!("not XML: {e}"),
    })?;
    let root = doc.root_element();
    if root.tag_name().name() != "score-partwise" {
        return Err(Unread {
            part: None,
            bar: None,
            path: root.tag_name().name().to_owned(),
            what: format!("element {}", root.tag_name().name()),
        });
    }
    Cur::read(root, String::new(), At::default(), false, |c| {
        let header = header(c)?;
        let mut parts = Vec::new();
        while c.peek() == Some("part") {
            let at = At {
                part: Some(parts.len()),
                bar: None,
            };
            let i = c.next;
            c.next += 1;
            let path = format!("part[{}]", parts.len() + 1);
            parts.push(Cur::read(c.kids[i], path, at, true, part)?);
        }
        Ok(XScore { header, parts })
    })
}

fn header(c: &mut Cur) -> R<Header> {
    let version = c.attr_string("version");
    let (mut work_title, mut movement_number, mut movement_title) = (None, None, None);
    let (mut identification, mut credits, mut foreign) = (None, Vec::new(), Vec::new());
    // (the header is the file's own bytes whatever is read of it: an element the reader has no
    // field for is passed over, by its name)
    loop {
        match c.peek() {
            Some("work") => work_title = c.opt("work", |c| c.text_of("work-title"))?.flatten(),
            Some("movement-number") => movement_number = c.text_of("movement-number")?,
            Some("movement-title") => movement_title = c.text_of("movement-title")?,
            Some("identification") => {
                identification = c.opt("identification", identification_of)?
            }
            Some("credit") => credits.extend(c.opt("credit", credit)?),
            Some("part-list") | None => break,
            Some(other) => {
                foreign.push(other.to_owned());
                c.next += 1;
            }
        }
    }
    let part_list = c.req("part-list", |c| {
        c.each(|c| {
            if c.name() != "score-part" {
                return Err(c.unknown());
            }
            let id = c.attr_req("id")?.to_owned();
            let name = c.text_req("part-name")?;
            let instruments = c.many("score-instrument", |c| {
                Ok(ScoreInstrument {
                    id: c.attr_req("id")?.to_owned(),
                    name: c.text_req("instrument-name")?,
                    sound: c.text_of("instrument-sound")?,
                    ..ScoreInstrument::default()
                })
            })?;
            let midi = c.many("midi-instrument", |c| {
                Ok(MidiInstrument {
                    id: c.attr_req("id")?.to_owned(),
                    channel: c.num_of("midi-channel")?,
                    program: c.num_of("midi-program")?,
                    unpitched: c.num_of("midi-unpitched")?,
                    ..MidiInstrument::default()
                })
            })?;
            Ok(ScorePart {
                id,
                name,
                instruments,
                midi,
                ..ScorePart::default()
            })
        })
    })?;
    Ok(Header {
        version,
        work_title,
        movement_number,
        movement_title,
        identification,
        credits,
        part_list,
        foreign,
        ..Header::default()
    })
}

fn identification_of(c: &mut Cur) -> R<Identification> {
    let creators = c.many("creator", |c| {
        Ok(Creator {
            kind: c.attr_string("type"),
            text: c.text(),
        })
    })?;
    let rights = c.many("rights", |c| Ok(c.text()))?;
    let encoding = c.opt("encoding", |c| {
        let mut e = Encoding::default();
        c.each(|c| {
            match c.name() {
                "software" => e.software.push(c.text()),
                "encoding-date" => e.date.push(c.text()),
                "encoder" => e.encoder.push(c.text()),
                "supports" => {
                    let element = c.attr_req("element")?.to_owned();
                    let yes = c.attr_of_req("type", YES_NO)? == "yes";
                    e.supports.push(Supports {
                        element,
                        yes,
                        ..Supports::default()
                    });
                }
                _ => return Err(c.unknown()),
            }
            Ok(())
        })?;
        Ok(e)
    })?;
    let source = c.text_of("source")?;
    Ok(Identification {
        creators,
        rights,
        encoding,
        source,
        ..Identification::default()
    })
}

fn credit(c: &mut Cur) -> R<Credit> {
    let page = c.attr_num("page")?;
    let types = c.many("credit-type", |c| Ok(c.text()))?;
    let words = c.many("credit-words", |c| {
        Ok(CreditWords {
            justify: c.attr_string("justify"),
            valign: c.attr_string("valign"),
            font_size: c.attr_string("font-size"),
            text: c.text(),
        })
    })?;
    Ok(Credit { page, types, words })
}

fn part(c: &mut Cur) -> R<XPart> {
    let id = c.attr_req("id")?.to_owned();
    let range = c.range();
    let mut measures = Vec::new();
    while c.peek().is_some() {
        if c.peek() != Some("measure") {
            return Err(c.missing("measure"));
        }
        let at = At {
            part: c.at.part,
            bar: Some(measures.len()),
        };
        let i = c.next;
        c.next += 1;
        let path = c.kid_path(i);
        measures.push(Cur::read(c.kids[i], path, at, true, measure)?);
    }
    Ok(XPart {
        id,
        range,
        measures,
    })
}

fn measure(c: &mut Cur) -> R<XMeasure> {
    let range = c.range();
    let number = c.attr_req("number")?.to_owned();
    let implicit = c.attr_yes("implicit")?;
    let items = c.each(|c| {
        let range = c.range();
        let what = match c.name() {
            "note" => What::Note(Box::new(note(c)?)),
            "backup" => What::Backup(c.num_req("duration")?),
            "forward" => What::Forward(Forward {
                duration: c.num_req("duration")?,
                voice: c.text_of("voice")?,
                staff: c.num_of("staff")?,
            }),
            "direction" => What::Direction(Box::new(direction(c)?)),
            "attributes" => What::Attributes(Box::new(attributes(c)?)),
            "harmony" => What::Harmony(Box::new(harmony(c)?)),
            "figured-bass" => What::FiguredBass(figured_bass(c)?),
            "barline" => What::Barline(barline(c)?),
            "print" => What::Print(Print {
                new_page: c.attr_yes("new-page")?,
                new_system: c.attr_yes("new-system")?,
            }),
            _ => return Err(c.unknown()),
        };
        Ok(Item { range, what })
    })?;
    Ok(XMeasure {
        range,
        number,
        implicit,
        items,
        ..XMeasure::default()
    })
}

fn barline(c: &mut Cur) -> R<Barline> {
    Ok(Barline {
        location: c.attr_of("location", LOCATION)?,
        style: c.of_of("bar-style", BAR_STYLE)?,
        ending: c.opt("ending", |c| {
            Ok(Ending {
                number: c.attr_req("number")?.to_owned(),
                kind: c.attr_of_req("type", ENDING)?,
                text: c.text(),
                print_object: None,
            })
        })?,
        repeat: c.opt("repeat", |c| {
            Ok(Repeat {
                direction: c.attr_of_req("direction", REPEAT)?,
                times: c.attr_num("times")?,
                ..Repeat::default()
            })
        })?,
        ..Barline::default()
    })
}

fn attributes(c: &mut Cur) -> R<Attributes> {
    Ok(Attributes {
        divisions: c.num_of("divisions")?,
        keys: c.many("key", |c| {
            Ok(Key {
                number: c.attr_num("number")?,
                fifths: c.num_req("fifths")?,
                mode: c.text_of("mode")?,
                ..Key::default()
            })
        })?,
        times: c.many("time", |c| {
            let number = c.attr_num("number")?;
            let symbol = c.attr_of("symbol", TIME_SYMBOL)?;
            let senza_misura = c.flag("senza-misura")?;
            let mut signatures = Vec::new();
            if !senza_misura {
                while let Some(beats) = c.text_of("beats")? {
                    signatures.push((beats, c.text_req("beat-type")?));
                }
                if signatures.is_empty() {
                    return Err(c.missing("beats"));
                }
            }
            Ok(Time {
                number,
                symbol,
                signatures,
                senza_misura,
                ..Time::default()
            })
        })?,
        staves: c.num_of("staves")?,
        clefs: c.many("clef", |c| {
            Ok(Clef {
                number: c.attr_num("number")?,
                sign: c.text_req("sign")?,
                line: c.num_of("line")?,
                octave_change: c.num_of("clef-octave-change")?,
                ..Clef::default()
            })
        })?,
        staff_details: c.many("staff-details", |c| {
            Ok(StaffDetails {
                number: c.attr_num("number")?,
                lines: c.num_of("staff-lines")?,
                tunings: c.many("staff-tuning", |c| {
                    Ok(Tuning {
                        line: c.attr_num("line")?,
                        step: c.text_req("tuning-step")?,
                        alter: c.num_of("tuning-alter")?,
                        octave: c.num_req("tuning-octave")?,
                    })
                })?,
                ..StaffDetails::default()
            })
        })?,
        transposes: c.many("transpose", |c| {
            Ok(Transpose {
                diatonic: c.num_of("diatonic")?,
                chromatic: c.num_req("chromatic")?,
                octave_change: c.num_of("octave-change")?,
                ..Transpose::default()
            })
        })?,
        ..Attributes::default()
    })
}

fn note(c: &mut Cur) -> R<Note> {
    let mut n = Note {
        print_object: c.attr_yes("print-object")?,
        grace: c.opt("grace", |c| {
            Ok(Grace {
                slash: c.attr_yes("slash")?,
                steal_time_previous: c.attr_string("steal-time-previous"),
                ..Grace::default()
            })
        })?,
        cue: c.flag("cue")?,
        chord: c.flag("chord")?,
        ..Note::default()
    };
    n.sound = match c.peek() {
        Some("pitch") => c.req("pitch", |c| {
            Ok(Sounding::Pitch {
                step: c.req("step", |c| c.step())?,
                alter: c.num_of("alter")?,
                octave: c.num_req("octave")?,
            })
        })?,
        Some("unpitched") => c.req("unpitched", |c| {
            Ok(Sounding::Unpitched {
                step: c.req("display-step", |c| c.step())?,
                octave: c.num_req("display-octave")?,
            })
        })?,
        Some("rest") => c.req("rest", |c| {
            Ok(Sounding::Rest {
                measure: c.attr_yes("measure")?,
                display: None,
            })
        })?,
        _ => return Err(c.missing("pitch")),
    };
    n.duration = c.num_of("duration")?;
    n.ties = c.many("tie", |c| c.attr_of_req("type", START_STOP))?;
    n.instrument = c.opt("instrument", |c| Ok(c.attr_req("id")?.to_owned()))?;
    n.voice = c.text_of("voice")?;
    n.kind = c.opt("type", |c| {
        Ok(NoteType {
            size: c.attr_of("size", SIZE)?,
            value: c.of(NOTE_TYPES)?,
        })
    })?;
    n.dots = c.many("dot", |_| Ok(()))?.len() as u32;
    n.accidental = c.opt("accidental", |c| {
        Ok(Accidental {
            parentheses: c.attr_yes("parentheses")?,
            bracket: c.attr_yes("bracket")?,
            value: c.of(ACCIDENTALS)?,
            ..Accidental::default()
        })
    })?;
    n.time_modification = c.opt("time-modification", |c| {
        Ok(TimeModification {
            actual: c.num_req("actual-notes")?,
            normal: c.num_req("normal-notes")?,
            ..TimeModification::default()
        })
    })?;
    n.stem = c.of_of("stem", STEM)?;
    n.notehead = c.opt("notehead", |c| {
        Ok(Notehead {
            filled: c.attr_yes("filled")?,
            value: c.text(),
            ..Notehead::default()
        })
    })?;
    n.staff = c.num_of("staff")?;
    n.beams = c.many("beam", |c| {
        Ok(Beam {
            number: c.attr_num("number")?,
            value: c.of(BEAM)?,
            ..Beam::default()
        })
    })?;
    n.notations = c.many("notations", |c| {
        Ok(Notations {
            items: c.each(notation)?,
            print_object: None,
        })
    })?;
    n.lyrics = c.many("lyric", lyric)?;
    Ok(n)
}

fn notation(c: &mut Cur) -> R<Notation> {
    Ok(match c.name() {
        "tied" => Notation::Tied {
            kind: c.attr_of_req("type", TIED)?,
            number: c.attr_num("number")?,
            line_type: None,
            placement: None,
            orientation: None,
        },
        "slur" => Notation::Slur {
            kind: c.attr_of_req("type", START_STOP_CONTINUE)?,
            number: c.attr_num("number")?,
            line_type: None,
            placement: None,
            orientation: None,
        },
        "tuplet" => {
            let portion = |c: &mut Cur| c.num_of::<u32>("tuplet-number");
            Notation::Tuplet {
                kind: c.attr_of_req("type", START_STOP)?,
                number: c.attr_num("number")?,
                bracket: c.attr_yes("bracket")?,
                actual: c.opt("tuplet-actual", portion)?.flatten(),
                normal: c.opt("tuplet-normal", portion)?.flatten(),
                actual_type: None,
                normal_type: None,
                show_number: None,
                show_type: None,
                line_shape: None,
                placement: None,
            }
        }
        "glissando" => Notation::Glissando {
            kind: c.attr_of_req("type", START_STOP)?,
            number: c.attr_num("number")?,
            line_type: c.attr_of("line-type", LINE_TYPE)?,
            text: c.text(),
        },
        "ornaments" => Notation::Ornaments(c.each(|c| {
            Ok(match c.name() {
                "tremolo" => Ornament::Tremolo {
                    kind: c.attr_of("type", TREMOLO)?,
                    marks: c.num()?,
                },
                "wavy-line" => Ornament::WavyLine {
                    kind: c.attr_of_req("type", START_STOP_CONTINUE)?,
                    number: c.attr_num("number")?,
                },
                "accidental-mark" => Ornament::AccidentalMark(AccidentalMark {
                    placement: c.attr_of("placement", PLACEMENT)?,
                    value: c.of(ACCIDENTALS)?,
                    ..AccidentalMark::default()
                }),
                name => Ornament::Mark(Mark::named(
                    named(ORNAMENTS, name).ok_or_else(|| c.unknown())?,
                )),
            })
        })?),
        "technical" => Notation::Technical(c.each(|c| {
            Ok(match c.name() {
                "fingering" => Technical::Fingering {
                    text: c.text(),
                    substitution: None,
                    alternate: None,
                    placement: None,
                },
                "string" => Technical::String(c.num()?),
                "fret" => Technical::Fret(c.num()?),
                "harmonic" => {
                    let mut kind = None;
                    for k in HARMONIC_KIND {
                        if c.flag(k)? {
                            kind = Some(*k);
                            break;
                        }
                    }
                    let mut pitch = None;
                    for p in HARMONIC_PITCH {
                        if c.flag(p)? {
                            pitch = Some(*p);
                            break;
                        }
                    }
                    Technical::Harmonic { kind, pitch }
                }
                name => Technical::Mark(Mark::named(
                    named(TECHNICAL, name).ok_or_else(|| c.unknown())?,
                )),
            })
        })?),
        "articulations" => Notation::Articulations(c.each(|c| {
            named(ARTICULATIONS, c.name())
                .map(Mark::named)
                .ok_or_else(|| c.unknown())
        })?),
        "fermata" => Notation::Fermata {
            kind: c.attr_of("type", FERMATA)?,
            shape: c.text(),
        },
        "arpeggiate" => Notation::Arpeggiate {
            number: None,
            direction: None,
        },
        _ => return Err(c.unknown()),
    })
}

fn lyric(c: &mut Cur) -> R<Lyric> {
    let number = c.attr_string("number");
    let mut syllables = Vec::new();
    loop {
        let elision = c.text_of("elision")?;
        let syllabic = c.of_of("syllabic", SYLLABIC)?;
        let text = c.opt("text", |c| Ok((c.attr_string("xml:lang"), c.text())))?;
        match text {
            Some((lang, text)) => syllables.push(Syllable {
                elision,
                syllabic,
                text,
                lang,
            }),
            None if elision.is_none() && syllabic.is_none() => break,
            None => return Err(c.missing("text")),
        }
    }
    Ok(Lyric {
        number,
        syllables,
        extend: c.flag("extend")?,
        ..Lyric::default()
    })
}

fn direction(c: &mut Cur) -> R<Direction> {
    let placement = c.attr_of("placement", PLACEMENT)?;
    let types = c.many("direction-type", |c| {
        let marks = c.each(dir_mark)?;
        if marks.is_empty() {
            return Err(c.fail("nothing in it".into()));
        }
        Ok(marks)
    })?;
    if types.is_empty() {
        return Err(c.missing("direction-type"));
    }
    Ok(Direction {
        placement,
        types,
        offset: c.num_of("offset")?,
        voice: c.text_of("voice")?,
        staff: c.num_of("staff")?,
        sound: c.opt("sound", |c| {
            Ok(Sound {
                tempo: c.attr_string("tempo"),
                dynamics: c.attr_string("dynamics"),
                damper_pedal: c.attr_string("damper-pedal"),
                segno: c.attr_string("segno"),
                coda: c.attr_string("coda"),
                tocoda: c.attr_string("tocoda"),
                fine: c.attr_string("fine"),
                dalsegno: c.attr_string("dalsegno"),
                dacapo: c.attr_string("dacapo"),
                ..Sound::default()
            })
        })?,
        ..Direction::default()
    })
}

fn dir_mark(c: &mut Cur) -> R<DirMark> {
    Ok(match c.name() {
        "dynamics" => DirMark::Dynamics(c.each(|c| {
            match c.name() {
                "other-dynamics" => Ok(Dynamic::Other(c.text())),
                name => named(DYNAMICS, name)
                    .map(Dynamic::Mark)
                    .ok_or_else(|| c.unknown()),
            }
        })?),
        "wedge" => DirMark::Wedge {
            kind: c.attr_of_req("type", WEDGE)?,
            number: c.attr_num("number")?,
            niente: None,
            line_type: None,
        },
        "words" => DirMark::Words {
            font_weight: c.attr_string("font-weight"),
            font_style: c.attr_string("font-style"),
            text: c.text(),
        },
        "dashes" => DirMark::Dashes {
            kind: c.attr_of_req("type", START_STOP_CONTINUE)?,
            number: c.attr_num("number")?,
        },
        "octave-shift" => DirMark::OctaveShift {
            kind: c.attr_of_req("type", OCTAVE_SHIFT)?,
            size: c.attr_num("size")?,
            number: c.attr_num("number")?,
        },
        "pedal" => DirMark::Pedal {
            kind: c.attr_of_req("type", PEDAL)?,
            line: c.attr_yes("line")?,
            sign: c.attr_yes("sign")?,
            abbreviated: None,
        },
        "metronome" => DirMark::Metronome {
            beat_unit: c.req("beat-unit", |c| c.of(NOTE_TYPES))?,
            dots: c.many("beat-unit-dot", |_| Ok(()))?.len() as u32,
            per_minute: c.text_req("per-minute")?,
            second: None,
            parentheses: None,
            print_object: None,
        },
        "rehearsal" => DirMark::Rehearsal(c.text()),
        "segno" => DirMark::Segno(Sign::default()),
        "coda" => DirMark::Coda(Sign::default()),
        _ => return Err(c.unknown()),
    })
}

fn harmony(c: &mut Cur) -> R<Harmony> {
    let alter = |c: &mut Cur, name: &str| c.num_of::<i32>(name);
    Ok(Harmony {
        placement: c.attr_of("placement", PLACEMENT)?,
        root: c.req("root", |c| {
            let (step_text, step) =
                c.req("root-step", |c| Ok((c.attr_string("text"), c.step()?)))?;
            Ok(Root {
                step,
                step_text,
                alter: alter(c, "root-alter")?,
            })
        })?,
        kind: c.req("kind", |c| {
            Ok(HarmonyKind {
                text: c.attr_string("text"),
                value: c.text(),
                ..HarmonyKind::default()
            })
        })?,
        bass: c.opt("bass", |c| {
            Ok((c.req("bass-step", |c| c.step())?, alter(c, "bass-alter")?))
        })?,
        degrees: c.many("degree", |c| {
            Ok(Degree {
                value: c.num_req("degree-value")?,
                alter: c.num_req("degree-alter")?,
                kind: c.req("degree-type", |c| c.of(DEGREE))?,
            })
        })?,
        staff: c.num_of("staff")?,
        ..Harmony::default()
    })
}

fn figured_bass(c: &mut Cur) -> R<FiguredBass> {
    Ok(FiguredBass {
        figures: c.many("figure", |c| {
            Ok(Figure {
                prefix: c.of_of("prefix", FIGURE_SIGN)?,
                number: c.text_of("figure-number")?,
                suffix: c.of_of("suffix", FIGURE_SIGN)?,
                extend: c.opt("extend", |c| c.attr_of("type", START_STOP_CONTINUE))?,
            })
        })?,
        ..FiguredBass::default()
    })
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
        let x = read(&file(NOTE)).unwrap();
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
        assert_eq!(n.duration, Some(4));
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

    fn refused(measure: &str) -> Unread {
        read(&file(measure)).unwrap_err()
    }

    #[test]
    fn an_unknown_element_is_refused_with_its_path() {
        let u = refused(&NOTE.replace("<staccato/>", "<staccato/><foo/>"));
        assert_eq!(
            u.path,
            "part[1]/measure[2]/note[1]/notations/articulations/foo"
        );
        assert_eq!(u.what, "element foo");
        assert_eq!((u.part, u.bar), (Some(0), Some(1)));
        let u = refused(&NOTE.replace("<voice>", "<foo/><voice>"));
        assert_eq!(u.path, "part[1]/measure[2]/note[1]/foo");
        assert_eq!(u.what, "element foo");
        let u = refused(&NOTE.replace("</note>", "</note><sound/>"));
        assert_eq!(u.path, "part[1]/measure[2]/sound[1]");
    }

    #[test]
    fn an_unknown_attribute_is_refused_with_its_path() {
        let u = refused(&NOTE.replace("<duration>", "<duration bar=\"1\">"));
        assert_eq!(u.path, "part[1]/measure[2]/note[1]/duration");
        assert_eq!(u.what, "attribute bar");
        let u = refused(&NOTE.replace(
            "<measure number=\"2\">",
            "<measure number=\"2\" width=\"9\">",
        ));
        assert_eq!(u.path, "part[1]/measure[2]");
        assert_eq!(u.what, "attribute width");
    }

    #[test]
    fn stray_text_is_refused_with_its_path() {
        let u = refused(&NOTE.replace("<pitch>", "<pitch>x"));
        assert_eq!(u.path, "part[1]/measure[2]/note[1]/pitch");
        assert_eq!(u.what, "text \"x\"");
        let u = refused(&NOTE.replace("<staccato/>", "<staccato>y</staccato>"));
        assert_eq!(u.what, "text \"y\"");
    }

    #[test]
    fn a_value_out_of_its_set_is_refused() {
        let u = refused(&NOTE.replace("<type>whole", "<type>wholes"));
        assert_eq!(u.path, "part[1]/measure[2]/note[1]/type");
        assert_eq!(u.what, "text \"wholes\"");
        let u = refused(&NOTE.replace("<duration>4", "<duration>4.5"));
        assert_eq!(u.what, "text \"4.5\"");
        let u = refused(&NOTE.replace("<step>C</step>", ""));
        assert_eq!(u.path, "part[1]/measure[2]/note[1]/pitch/octave");
        assert_eq!(u.what, "element octave");
        let u = refused(&NOTE.replace("<step>C</step><octave>4</octave>", ""));
        assert_eq!(u.path, "part[1]/measure[2]/note[1]/pitch");
        assert_eq!(u.what, "no <step>");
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

    /// A file of the writer's rarer forms.
    pub(super) fn rare_file() -> String {
        file(RARE)
    }

    #[test]
    fn the_writers_rarer_forms_are_read() {
        let x = read(&file(RARE)).unwrap();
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
    fn what_the_lenient_reading_takes_the_strict_still_refuses() {
        let at = |from: &str, to: &str| refused(&NOTE.replace(from, to)).what;
        assert_eq!(
            at("<staccato/>", "<staccato placement=\"above\"/>"),
            "attribute placement"
        );
        assert_eq!(at("<note>", "<note id=\"n1\">"), "attribute id");
        assert_eq!(at("<note>", "<note dynamics=\"80\">"), "attribute dynamics");
        assert_eq!(
            at("<staccato/>", "<staccato/><breath-mark>tick</breath-mark>"),
            "text \"tick\""
        );
        assert_eq!(
            at("<articulations>", "<slide type=\"start\"/><articulations>"),
            "element slide"
        );
        assert_eq!(
            at(
                "<articulations>",
                "<slur type=\"start\" line-type=\"dashed\"/><articulations>"
            ),
            "attribute line-type"
        );
        assert_eq!(
            at(
                "<articulations>",
                "<non-arpeggiate type=\"top\"/><articulations>"
            ),
            "element non-arpeggiate"
        );
        assert_eq!(
            at("<notations>", "<notations print-object=\"no\">"),
            "attribute print-object"
        );
        assert_eq!(
            at("<type>", "<dot placement=\"above\"/><type>"),
            "attribute placement"
        );
        assert_eq!(
            at("</note>", "</note><sound tempo=\"60\"/>"),
            "element sound"
        );
        assert_eq!(at("</note>", "</note><listening/>"), "element listening");
        assert_eq!(
            at("<lyric number=\"1\">", "<lyric number=\"1\" name=\"v\">"),
            "attribute name"
        );
        assert_eq!(
            at("<extend/>", "<extend type=\"start\"/>"),
            "attribute type"
        );
        // (and what it reads has none of the lenient reading's fields)
        let x = read(&file(RARE)).unwrap();
        for m in &x.parts[0].measures {
            assert!(m.gaps.is_empty() && m.text.is_none());
            for i in &m.items {
                if let What::Note(n) = &i.what {
                    assert_eq!(n.playback, Playback::default());
                    assert!(n.id.is_none() && n.dot_placement.is_none());
                }
            }
        }
        assert!(x.header.gaps.is_empty());
    }

    #[test]
    fn a_header_element_no_field_takes_is_passed_over_by_its_name() {
        let t = file("").replace("<part-list>", "<defaults><scaling/></defaults><part-list>");
        let x = read(&t).unwrap();
        assert_eq!(x.header.foreign, vec!["defaults".to_owned()]);
        // (in a measure it is refused)
        let t = file(&NOTE.replace("<note>", "<defaults/><note>"));
        let u = read(&t).unwrap_err();
        assert_eq!(u.path, "part[1]/measure[2]/defaults[1]");
        assert_eq!((u.part, u.bar), (Some(0), Some(1)));
    }
}
