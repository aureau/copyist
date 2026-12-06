//! What a score says, as the `.fmn` compiler parses it, and what deriving its bars works out
//! ([`crate::derive`]): for each note ([`Derived`]), for each mark ([`DerivedMark`]), the line a
//! staff the text left empty in a bar rests in ([`Measure::implied`]), and what each bar hands on
//! to the next ([`Score::carries`]).
//!
//! Placing changes nothing the text said: a note keeps its pitches as written, a mark its kind
//! as written, a measure its said lines. What it adds to the said layer is what pairing finds
//! (the [`Spans`]) and the syllables it hands from a bar's lines of words to their notes
//! ([`NoteEv::lyrics`]); [`crate::said::dump`] is the said layer as text. Deriving adds nothing
//! to it.
//!
//! A bar is a [`BarFrame`] (what it is for every part) and each part's [`Measure`] of it (its
//! voices' lines). A note is named by its [`EventId`], a mark by its [`MarkId`]; both survive
//! an insert. The `.fmn` text's line numbers are beside the score ([`TextMap`]).

use crate::Q;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Pitch {
    pub step: char,
    pub alter: i8,
    pub octave: i8,
    /// `!` forces the accidental, `?` shows it in parentheses.
    pub force: Option<bool>,
    /// `??`: the accidental is shown in square brackets (an editor's).
    pub bracket: bool,
    pub tie: bool,
    /// The tie is held over the notes that follow (`~~`): it lands on the part's next note of
    /// its pitch, not on its voice's next note.
    pub held: bool,
    /// Its tie (`~=`) lands on the same sound spelt otherwise (an E flat tied to a D sharp).
    pub respelt: bool,
    /// Its tie (`~g`) lands on the grace note its voice goes on with, not on the note after.
    pub to_grace: bool,
    /// A tie's curve from it that lands on no note (`~:open`): drawn to nothing, as into a
    /// second ending, before a repeat, or where the file's other end is missing. Not
    /// [`Pitch::tie`]: nothing is tied into, and the note is heard as written.
    pub tie_open: bool,
    /// A tie's curve into it from no note (`~:end`): drawn from nothing, as at a second
    /// ending's start. Its accidental is a tied note's (none shown where the bar's is its
    /// own, the bar's unchanged); it is struck, the note it would hold on from being in
    /// another pass, or none.
    pub tie_end: bool,
    /// Its head drawn otherwise than its note's: in parentheses, or, in a chord, of its own
    /// shape, fill or size (`<c4 e4-head:x>`, `<c4 e4-cue>`).
    pub drawn: PitchDrawn,
}

/// How one pitch's head is drawn where its note's head is drawn otherwise
/// (`Pitch::drawn`); the note's own (`NoteEv::notehead`, `head_fill`, `cue`) holds where
/// these are `None`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct PitchDrawn {
    /// Its shape (`-head:x`), or `normal` where the note's is a shape and its is not.
    pub head: Option<&'static str>,
    /// Filled or hollow (`-head:filled`, `-head:hollow`).
    pub fill: Option<bool>,
    /// Printed small, or not (`-cue`, `-cue:no`).
    pub cue: Option<bool>,
    /// The head in parentheses (`-head:paren`: a note that may be left out, a ghost note).
    pub parentheses: bool,
    /// A cue note's pitch, small and not played, or not one (`-cue:silent`, `-cue:played`):
    /// against its note's `NoteEv::silent`.
    pub silent: Option<bool>,
    /// Its accidental not shown where the rules show one (`-acc:none`): as MuseScore leaves
    /// one out after a courtesy accidental on a tied-over note (counted for the bar), or on
    /// one of two notes of a pitch at once.
    pub accidental_hidden: bool,
}

impl Pitch {
    /// The pitch as written: what a span's end on it names it by ([`Anchor::Pitch`]).
    pub fn key(&self) -> (char, i8, i8) {
        (self.step, self.alter, self.octave)
    }
    /// The same pitch `octaves` higher (lower where negative).
    pub fn shifted(&self, octaves: i8) -> Pitch {
        Pitch {
            octave: self.octave + octaves,
            ..*self
        }
    }
    /// The pitch as a MIDI note number (C4 is 60): what a tie onto another spelling matches.
    pub fn midi(key: PitchKey) -> i32 {
        let step = match key.0.to_ascii_uppercase() {
            'C' => 0,
            'D' => 2,
            'E' => 4,
            'F' => 5,
            'G' => 7,
            'A' => 9,
            _ => 11,
        };
        12 * (key.2 as i32 + 1) + step + key.1 as i32
    }
    pub fn name(&self) -> String {
        let acc = match self.alter {
            -2 => "ff",
            -1 => "f",
            1 => "s",
            2 => "ss",
            _ => "",
        };
        format!("{}{}{}", self.step.to_ascii_lowercase(), acc, self.octave)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Kind {
    Pitches(Vec<Pitch>),
    Rest,
    /// A whole bar's rest (`R`).
    BarRest,
    /// Time that passes with nothing written (`s`).
    Space,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BeamMark {
    Begin,
    Continue,
    End,
    ForwardHook,
    BackwardHook,
}

/// A syllable on its note, in one verse. Whether it begins, goes on or ends a word is worked
/// out from the syllable before it in the verse ([`Derived::syllabic`]).
#[derive(Debug, Clone, Default)]
pub struct Syllable {
    pub text: String,
    /// A hyphen follows: the word goes on with the verse's next syllable.
    pub continues: bool,
    /// Held over the notes that follow (an extender line).
    pub extend: bool,
    /// The verse's own language, where its line said one (`V lyrics2 lang=en:`).
    pub lang: Option<String>,
}

#[derive(Debug, Clone)]
pub struct NoteEv {
    pub kind: Kind,
    /// 1 whole, 2 half, 4 quarter, 8 eighth, ...
    pub base: u32,
    pub dots: u32,
    /// The tuplets it is in, outermost first: (actual, normal, first of the
    /// group, last of the group).
    pub tuplets: Vec<(u32, u32, bool, bool)>,
    /// Fingering, one number per pitch from the first written (or one for all).
    pub fingers: Vec<u8>,
    /// A tremolo's strokes and its type: `single` on one note, `start` and
    /// `stop` for the two notes of an alternating tremolo (each sounding
    /// half its printed value).
    pub tremolo: Option<(u8, &'static str)>,
    /// A glissando starts here.
    pub gliss_start: bool,
    /// Drawn on another staff of the part than its voice's (cross-staff).
    pub on_staff: Option<u8>,
    /// `Some(slashed)` for a grace note.
    pub grace: Option<bool>,
    /// A grace note after its note (a trill's closing notes, a Nachschlag): the share of that
    /// note's time it takes, in percent. 0 for one before its note.
    pub steal: u32,
    /// The notehead's shape when not the usual (`x`, `diamond`, ...), or `none` for a note
    /// with no head.
    pub notehead: Option<&'static str>,
    /// The head filled or hollow against its value (`-head:filled`, `-head:hollow`).
    pub head_fill: Option<bool>,
    /// Printed small (a cue note: `<type size="cue">`), the time it takes still its own.
    pub cue: bool,
    /// The share of its written value it lasts where that is not the whole of it (`/8*2/3`:
    /// an eighth that lasts two thirds of one, with no tuplet said).
    pub scale: Option<(u32, u32)>,
    /// A trill's wavy line: one starts here (after the trill sign), one that started on an
    /// earlier note ends here, or one is this note's own, from it to its end (`-trline`).
    pub wavy_start: bool,
    pub wavy_stop: bool,
    pub wavy_whole: bool,
    /// A cue note: small and not played (`-cue:silent`, MusicXML's `<cue/>`).
    pub silent: bool,
    pub slur_starts: u32,
    pub slur_stops: u32,
    /// The slurs it starts and ends by name (`(2`, `)2`): each ends the slur of its name,
    /// whichever voice of the part that started in and whatever others are open.
    pub named_slur_starts: Vec<u8>,
    pub named_slur_stops: Vec<u8>,
    pub articulations: Vec<String>,
    /// The syllables it sings, by verse: given to it from its bar's lines of words as the bar
    /// is placed (which notes are sung is known only once the ties are).
    pub lyrics: BTreeMap<u32, Syllable>,
    /// What it lasts: a cache of the said layer (its value, dots, tuplets and share; a whole
    /// bar's rest, the bar's time), worked out as its bar is placed.
    pub dur: Q,
    /// Where it starts in its bar: a cache of the said layer (the sum of the lengths before it in
    /// its voice's line), worked out as its bar is placed.
    pub onset: Q,
    pub manual_beam: Option<u32>,
}

/// What is worked out for a note from what the score says of it and of the notes around it
/// ([`crate::derive::derive_bar`]): never said, and made anew whenever its bar is derived. `Score::derived[n]` is
/// `Score::notes[n]`'s.
#[derive(Debug, Clone, Default)]
pub struct Derived {
    /// A glissando ends here.
    pub gliss_stop: bool,
    /// The octaves an ottava line over it shifts its pitches by: it sounds that much higher (or
    /// lower) than it is written ([`Score::sounding`]). Its pitches stay as written.
    pub ottava: i8,
    /// Under a percussion clef: no pitch, a place on the staff (where a treble clef would put
    /// the pitch written).
    pub unpitched: bool,
    /// Each of its syllables' place in its word, by verse: MusicXML's `single`, `begin`,
    /// `middle` or `end`.
    pub syllabic: BTreeMap<u32, &'static str>,
    pub beams: Vec<BeamMark>,
    pub stem: Option<&'static str>,
    pub accidentals: Vec<Option<(i8, bool)>>,
    /// The pitches (as written) of a grace note whose tie lands on no note: the tie is still
    /// said ([`Pitch::tie`]) but not written, since a tie's start with no end is not MusicXML.
    pub dropped_ties: Vec<PitchKey>,
}

#[derive(Debug, Clone)]
pub enum DirKind {
    Dynamic(String),
    /// A hairpin opens (`crescendo`, `diminuendo`) or closes (`stop`); its number among the
    /// hairpins open at once on its staff (1, unless written `\<2`). 0: alone, paired with
    /// nothing: `\<:open` a hairpin never closed (its span ends nowhere), `\!:end` a close
    /// that closes none (a file's stop with no start).
    Wedge(&'static str, u8),
    Words {
        text: String,
        above: bool,
        /// A dashed line runs on from the words (`cresc. - - -`), to a `\--` (its number is
        /// [`DerivedMark::dashes`]).
        dashes: bool,
    },
    /// The end of a line of dashes (`\--`): its number and its side of the staff are
    /// [`DerivedMark::dashes`] and [`DerivedMark::above`].
    DashesStop,
    Clef(Clef),
    /// A key change inside the bar, on the staff it is written on: fifths and the mode ("" when
    /// not said).
    Key(i8, String),
    /// A chord symbol as printed (`Cm7`, `F#7b9`, `D/F#`, `N.C.`); text that is no chord
    /// symbol (`\chordtext:4`, a numeral) is a chord symbol of text alone.
    Harmony(String),
    /// A rehearsal mark (`A`, `12`, `Verse`).
    Rehearsal(String),
    /// A tempo mark inside the bar (`\tempo:"Più mosso":4=96`).
    Tempo(String, Option<Bpm>),
    /// The damper pedal: `start`, `change` or `stop`; `discontinue` (its mark ends with no
    /// release sign) or `resume` (taken up again with no new press).
    Pedal(&'static str),
    /// An ottava line starts: the octaves the printed notes sound above
    /// (8va 1, 15ma 2) or below (8vb -1, 15mb -2) what is printed; 0 ends it (`\loco`: the
    /// line it ends and its size are [`DerivedMark::ends_ottava`]).
    Octave(i8),
    /// An ottava line over the notes of its own voice alone (`\8va:voice`).
    OctaveVoice(i8),
    /// Figured bass, top figure first (`6`, `#`, `b7`, `4+`).
    Figures(Vec<String>),
    /// A symbol placed by itself: a SMuFL glyph by its name (`\sym:keyboardPedalDot`),
    /// MusicXML's `<other-direction smufl>`. A note's is its articulation `symbol:NAME`
    /// (`-sym:NAME`, `<other-notation type="single" smufl>`).
    Symbol(String),
    /// A barline drawn inside the bar, where it stands in its voice's line (`\barline:dotted`):
    /// MusicXML's `<barline location="middle">` of this `<bar-style>`, written after the note
    /// before it. It divides nothing: the bar's time is the bar's.
    Barline(&'static str),
    /// A loudness played from here on with nothing printed (`\loud:72`): MusicXML's
    /// `<sound dynamics>` standing alone in the measure. (A printed dynamic's own loudness is
    /// [`Score::loudness`].)
    Loudness(Loudness),
}

/// A loudness as MusicXML's `<sound dynamics>` states it: percent of a forte's (MIDI velocity
/// 90), a decimal held as its digits (`units` over ten to the `scale`, no trailing zero after
/// the point), so that it compares and prints exactly as the file writes it, never by a
/// float's rounding: `54.44` is `5444` at scale 2.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Loudness {
    units: u64,
    scale: u8,
}

impl Loudness {
    /// A loudness as `.fmn` and MusicXML write it: digits, and a point with digits after it
    /// (`72`, `54.44`), 18 digits at most. Anything else (a sign, an exponent, a point with no
    /// digit on one side, blanks) is none: it cannot be said.
    pub fn parse(s: &str) -> Option<Loudness> {
        let (int, frac) = match s.split_once('.') {
            Some((i, f)) => (i, Some(f)),
            None => (s, None),
        };
        let digits = |t: &str| !t.is_empty() && t.bytes().all(|b| b.is_ascii_digit());
        if !digits(int) || frac.is_some_and(|f| !digits(f)) {
            return None;
        }
        let frac = frac.unwrap_or("").trim_end_matches('0');
        let all = format!("{}{frac}", int.trim_start_matches('0'));
        if all.len() > 18 {
            return None;
        }
        Some(Loudness {
            units: all.parse().unwrap_or(0),
            scale: frac.len() as u8,
        })
    }

    /// Percent of a forte's loudness.
    pub fn percent(self) -> f64 {
        self.units as f64 / 10f64.powi(self.scale as i32)
    }

    /// The loudness a printed dynamic is played at where none is stated beside it (the table
    /// `LOUDNESS` of `tables.rs`: MuseScore's, its velocity over 90 in percent to two
    /// decimals), or none for a dynamic with no loudness of its own (words: `dolce`, `più`).
    /// A stated loudness equal to its dynamic's is not said: it is derived.
    pub fn of_dynamic(name: &str) -> Option<Loudness> {
        crate::tables::LOUDNESS
            .iter()
            .find(|(n, _)| *n == name)
            .and_then(|(_, v)| Loudness::parse(v))
    }
}

impl std::fmt::Display for Loudness {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let s = self.scale as usize;
        let d = format!("{:0>w$}", self.units, w = s + 1);
        if s == 0 {
            f.write_str(&d)
        } else {
            write!(f, "{}.{}", &d[..d.len() - s], &d[d.len() - s..])
        }
    }
}

/// What is worked out for a mark from what the score says of it and of the marks around it
/// ([`crate::derive::derive_bar`]): never said, and made anew whenever its bar is derived.
/// `Score::derived_marks[id]` is the mark [`MarkId`] `id`'s; a mark with nothing worked out
/// has none.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DerivedMark {
    /// `\loco`: the size (8 or 15) of the ottava line it ends.
    pub ends_ottava: Option<u8>,
    /// A line of dashes' start (words with `--`) or end (`\--`): its number apart from the
    /// lines open in its part at once.
    pub dashes: Option<u8>,
    /// A line of dashes' end: whether the line is above the staff (its start's side).
    pub above: bool,
}

#[derive(Debug, Clone)]
pub struct DirEv {
    pub kind: DirKind,
    /// Where it stands in its bar: a cache of the said layer (the sum of the lengths of the
    /// notes before it in its voice's line), worked out as its bar is placed.
    pub at: Q,
    /// Its name, given as it is parsed: a span that starts or ends on it holds this.
    pub id: MarkId,
}

/// A note's name: its slot in [`Score::notes`]. The notes are an arena: a slot is never reused
/// and the notes are never reordered, so the id names its note whatever is inserted.
pub type EventId = usize;

/// What a voice's line holds, in the order written: a note (by its id) or a mark.
#[derive(Debug, Clone)]
pub enum Item {
    Note(EventId),
    Dir(DirEv),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Clef {
    pub sign: &'static str,
    pub line: u8,
    pub octave: i8,
}

#[derive(Debug, Clone)]
pub struct Part {
    pub id: String,
    pub name: String,
    pub staves: u8,
    pub program: u8,
    pub sound: String,
    pub lang: Option<String>,
    /// Unpitched percussion (`drums`): MIDI channel 10, a percussion clef unless another is
    /// said.
    pub drums: bool,
    /// A transposing part (`in=bf3`: the note that sounds where c4 is written), as MusicXML's
    /// (diatonic, chromatic) steps from written to sounding.
    pub transpose: Option<(i32, i32)>,
    /// Its share of each bar: `measures[i]` is its share of `Score::bars[i]`. Once a bar is
    /// taken in every part has one for it, empty where the part writes nothing.
    pub measures: Vec<Measure>,
}

impl Part {
    /// Its voices' lines in bar `bi` as said, by (staff, voice), each named by its [`VoiceKey`].
    pub fn voices(&self, bi: usize) -> impl Iterator<Item = (VoiceKey, &Vec<Item>)> {
        let id = &self.id;
        self.measures.get(bi).into_iter().flat_map(move |m| {
            m.voices
                .iter()
                .map(move |(&(s, v), items)| ((id.clone(), s, v), items))
        })
    }
    /// Its voices' lines in bar `bi` as placed: the said ones and the [`Measure::implied`]
    /// together, by (staff, voice). What is worked out and written takes these.
    pub fn voices_placed(&self, bi: usize) -> impl Iterator<Item = (VoiceKey, &Vec<Item>)> {
        let id = &self.id;
        self.measures.get(bi).into_iter().flat_map(move |m| {
            m.placed()
                .into_iter()
                .map(move |(&(s, v), items)| ((id.clone(), s, v), items))
        })
    }
}

/// One part's share of a bar: its voices' lines, by (staff, voice).
#[derive(Debug, Clone, Default)]
pub struct Measure {
    /// The lines the text said.
    pub voices: BTreeMap<(u8, u8), Vec<Item>>,
    /// Derived, never said: the line deriving gives a staff the text gave none in the bar (its
    /// first voice, resting the bar). Made anew as the bar is derived (its rest keeping its
    /// slot); its rest is in [`Score::notes`] as any note.
    pub implied: BTreeMap<(u8, u8), Vec<Item>>,
    /// Why it may not be written anew, if it may not ([`Score::gaps`]).
    pub closed: Option<Closed>,
    /// No longer its bytes in [`Score::source`]: an edit reached it, and it is written anew.
    /// False when read.
    pub anew: bool,
    /// What the file read drew for the measure where the writer would draw otherwise
    /// ([`MeasureGiven`]). None for a score from `.fmn`.
    pub given: Option<Box<MeasureGiven>>,
}

impl Measure {
    /// The said lines and the implied together, by (staff, voice).
    fn placed(&self) -> Vec<(&(u8, u8), &Vec<Item>)> {
        let mut all: Vec<_> = self.voices.iter().chain(&self.implied).collect();
        all.sort_by_key(|(k, _)| **k);
        all
    }
    /// A line as placed: said or implied.
    fn placed_voice(&self, k: &(u8, u8)) -> Option<&Vec<Item>> {
        self.voices.get(k).or_else(|| self.implied.get(k))
    }
}

/// The parts in the order their voices are taken across a bar: by id, not as declared (the
/// order the voices had when a bar held them all by (part, staff, voice)).
fn by_id(parts: &[Part]) -> Vec<&Part> {
    let mut sorted: Vec<&Part> = parts.iter().collect();
    sorted.sort_by(|a, b| a.id.cmp(&b.id));
    sorted
}

/// Every voice's line in bar `bi` as said, across the parts: the parts by id, then each
/// measure's by (staff, voice). (What is worked out and written takes [`voices_placed`].)
pub fn voices(parts: &[Part], bi: usize) -> impl Iterator<Item = (VoiceKey, &Vec<Item>)> {
    by_id(parts).into_iter().flat_map(move |p| p.voices(bi))
}

/// [`voices`], to change the lines.
pub fn voices_mut(
    parts: &mut [Part],
    bi: usize,
) -> impl Iterator<Item = (VoiceKey, &mut Vec<Item>)> {
    let mut sorted: Vec<&mut Part> = parts.iter_mut().collect();
    sorted.sort_by(|a, b| a.id.cmp(&b.id));
    sorted.into_iter().flat_map(move |p| {
        let Part { id, measures, .. } = p;
        let id = &*id;
        measures.get_mut(bi).into_iter().flat_map(move |m| {
            m.voices
                .iter_mut()
                .map(move |(&(s, v), items)| ((id.clone(), s, v), items))
        })
    })
}

/// The voices that have a line in bar `bi`, in the order of [`voices`].
pub fn voice_keys(parts: &[Part], bi: usize) -> Vec<VoiceKey> {
    voices(parts, bi).map(|(vk, _)| vk).collect()
}

/// Every voice's line in bar `bi` as placed, said and [`Measure::implied`], in the order of
/// [`voices`]: the parts by id, then each measure's by (staff, voice).
pub fn voices_placed(parts: &[Part], bi: usize) -> impl Iterator<Item = (VoiceKey, &Vec<Item>)> {
    by_id(parts)
        .into_iter()
        .flat_map(move |p| p.voices_placed(bi))
}

/// The voices that have a line in bar `bi` as placed, in the order of [`voices_placed`].
pub fn voice_keys_placed(parts: &[Part], bi: usize) -> Vec<VoiceKey> {
    voices_placed(parts, bi).map(|(vk, _)| vk).collect()
}

/// A voice's line in bar `bi` as placed (said or implied), if it has one.
pub fn voice_placed<'a>(parts: &'a [Part], bi: usize, vk: &VoiceKey) -> Option<&'a Vec<Item>> {
    let p = parts.iter().find(|p| p.id == vk.0)?;
    p.measures.get(bi)?.placed_voice(&(vk.1, vk.2))
}

/// A voice's line in bar `bi`, if it has one.
pub fn voice<'a>(parts: &'a [Part], bi: usize, vk: &VoiceKey) -> Option<&'a Vec<Item>> {
    let p = parts.iter().find(|p| p.id == vk.0)?;
    p.measures.get(bi)?.voices.get(&(vk.1, vk.2))
}

/// [`voice`], to change the line.
pub fn voice_mut<'a>(parts: &'a mut [Part], bi: usize, vk: &VoiceKey) -> Option<&'a mut Vec<Item>> {
    let p = parts.iter_mut().find(|p| p.id == vk.0)?;
    p.measures.get_mut(bi)?.voices.get_mut(&(vk.1, vk.2))
}

/// A voice's line in bar `bi` set (made where it had none). The part must have a measure for
/// the bar.
pub fn set_voice(parts: &mut [Part], bi: usize, vk: &VoiceKey, items: Vec<Item>) {
    let p = parts
        .iter_mut()
        .find(|p| p.id == vk.0)
        .expect("a voice of a part of the score");
    p.measures[bi].voices.insert((vk.1, vk.2), items);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Time {
    pub beats: u32,
    pub beat_type: u32,
    /// Printed as a sign, not as numbers: `common` (C) or `cut`; `none` where no time is
    /// printed and none kept (beats and beat type 0).
    pub symbol: Option<&'static str>,
    /// The groups of a time printed as a sum (`3+2/8`), 0 after the last; all 0 when plain.
    pub groups: [u8; 6],
}

impl Time {
    pub const fn plain(beats: u32, beat_type: u32, symbol: Option<&'static str>) -> Time {
        Time {
            beats,
            beat_type,
            symbol,
            groups: [0; 6],
        }
    }
    /// No time at all (`time none`): a bar holds what its voices hold.
    pub fn unmeasured(&self) -> bool {
        self.beat_type == 0
    }
    pub fn length(&self) -> Q {
        if self.unmeasured() {
            return Q::ZERO;
        }
        Q::new(4 * self.beats as i64, self.beat_type as i64)
    }
    /// The beats as printed: `3+2`, or the number.
    pub fn beats_text(&self) -> String {
        let groups: Vec<String> = self
            .groups
            .iter()
            .take_while(|g| **g > 0)
            .map(u8::to_string)
            .collect();
        if groups.is_empty() {
            self.beats.to_string()
        } else {
            groups.join("+")
        }
    }
    /// The span one beam group covers.
    pub fn beam_group(&self) -> Q {
        if self.unmeasured() {
            return Q::new(1, 1);
        }
        if self.beat_type >= 8 && self.beats % 3 == 0 {
            // compound: three of the beat's notes (6/8: a dotted quarter;
            // 3/8 and 3/16: the bar)
            Q::new(12, self.beat_type as i64)
        } else if self.beat_type >= 4 {
            // 2/4, 4/4, 2/8, 4/8, 2/16: a quarter
            Q::new(1, 1)
        } else {
            // 2/2, 3/2: a half
            Q::new(4, self.beat_type as i64)
        }
    }
}

/// Whose a `key` or a `time` line is when not the whole score's: a part's, or one staff's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Scope {
    Part(String),
    Staff(String, u8),
}

impl Scope {
    pub fn part(&self) -> &str {
        match self {
            Scope::Part(p) | Scope::Staff(p, _) => p,
        }
    }
    pub fn covers(&self, part: &str, staff: u8) -> bool {
        match self {
            Scope::Part(p) => p == part,
            Scope::Staff(p, s) => p == part && *s == staff,
        }
    }
}

/// A key or a time as it holds staff by staff: the score's, unless a part or a staff has its
/// own.
#[derive(Debug, Clone, PartialEq)]
pub struct Held<T> {
    pub score: T,
    pub own: Vec<(Scope, T)>,
}

impl<T: Clone> Held<T> {
    pub fn new(score: T, own: &[(Scope, T)]) -> Self {
        let mut held = Held {
            score,
            own: Vec::new(),
        };
        held.take(None, own);
        held
    }
    /// A bar's lines: the score's first (every staff's: what a part had of its own ends
    /// there), then the parts' and the staves' own.
    pub fn take(&mut self, score: Option<&T>, own: &[(Scope, T)]) {
        if let Some(v) = score {
            self.score = v.clone();
            self.own.clear();
        }
        for (scope, v) in own {
            self.set(scope, v.clone());
        }
    }
    pub fn set(&mut self, scope: &Scope, v: T) {
        // a part's replaces what its staves had; a staff's is looked for before its part's
        self.own.retain(|(s, _)| match scope {
            Scope::Part(p) => s.part() != p,
            staff => s != staff,
        });
        self.own.push((scope.clone(), v));
    }
    pub fn of(&self, part: &str, staff: u8) -> &T {
        let staffs = |s: &Scope| matches!(s, Scope::Staff(..)) && s.covers(part, staff);
        let parts = |s: &Scope| matches!(s, Scope::Part(_)) && s.covers(part, staff);
        self.own
            .iter()
            .find(|(s, _)| staffs(s))
            .or_else(|| self.own.iter().find(|(s, _)| parts(s)))
            .map_or(&self.score, |(_, v)| v)
    }
}

/// Where a voice line writes: (part, staff, voice).
pub type VoiceKey = (String, u8, u8);
/// A drum's place on a percussion staff: the step and octave a treble clef gives it, and the
/// notehead where the place is that head's alone.
pub type DrumPlace = (char, i8, Option<&'static str>);
/// A verse of a voice: (part, staff, voice, verse).
pub type VerseKey = (String, u8, u8, u32);
/// A pitch as (step, alter, octave): as written on its note where a span's end names it
/// ([`Anchor::Pitch`]), as it sounds where the placing matches a tie to the note it lands on.
pub type PitchKey = (char, i8, i8);
/// A mark's name (a [`DirEv`] in a voice's line): given by [`Score::new_mark_id`] as the mark
/// is made, never given again, so it names the mark wherever bars, voices or marks are inserted
/// around it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct MarkId(pub u32);
/// Two marks: where something starts and where it ends.
pub type MarkPair = (MarkId, MarkId);

/// What a span is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpanKind {
    Slur,
    Tie(TieWay),
    Hairpin,
    Dashes,
    Ottava,
    TrillLine,
    Glissando,
}

/// How a tie reaches the note it lands on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TieWay {
    /// Onto the next note (`~`): its voice's, or where the voice does not go on with the
    /// pitch, another voice's note that starts where the tied note ends.
    Next,
    /// Held over the notes that follow (`~~`): onto the part's next note of its pitch. The
    /// note it lands on is a new one in its voice's line, and takes a lyric token.
    Held,
    /// Out of a grace note. The note it lands on is still a new one (it takes its syllable
    /// and its accidental as any other): only the tie's end is written on it.
    FromGrace,
}

/// One end of a span.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Anchor {
    /// A note or chord.
    Note(EventId),
    /// One pitch of a note (a tie's end), by its key as written on that note: a tie from a
    /// note under an ottava line to one not under it has a different key at each end.
    Pitch(EventId, PitchKey),
    /// A mark in a voice's line (a hairpin's, a line of dashes', an ottava's), by its id.
    Mark(MarkId),
}

impl Anchor {
    /// The note it is on, if it is on one.
    pub fn note(&self) -> Option<EventId> {
        match self {
            Anchor::Note(n) | Anchor::Pitch(n, _) => Some(*n),
            Anchor::Mark(_) => None,
        }
    }
}

/// What starts at one note or mark and ends at another: a slur, a tie, a hairpin, a line of
/// dashes, an ottava line, a trill's wavy line, a glissando. The pairing is made as the bars
/// are placed; the number is MusicXML's, given once every span is known.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Span {
    pub kind: SpanKind,
    pub start: Anchor,
    /// `None`: it ends nowhere. (A compiled score has none such: the compiler refuses them.)
    pub end: Option<Anchor>,
    /// The number that tells it from the others of its kind open at once in its part.
    pub number: u8,
}

/// A span's name: given as the span is made, never given again, so it names the span whatever
/// is added or taken away around it ([`Spans::get`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SpanId(pub u32);

/// Every span of a score, in the order they were paired, with where each starts and ends, each
/// by its [`SpanId`].
#[derive(Debug, Clone, Default)]
pub struct Spans {
    list: Vec<Span>,
    /// `ids[i]` is `list[i]`'s name.
    ids: Vec<SpanId>,
    /// The next name to give.
    next: u32,
    /// By note: the spans that start on it, and those that end on it, in the order paired.
    starts: BTreeMap<usize, Vec<usize>>,
    ends: BTreeMap<usize, Vec<usize>>,
    /// By mark: the span it starts or ends.
    marks: BTreeMap<MarkId, usize>,
}

impl Spans {
    /// A span made, at the end of the order: its new name.
    pub fn push(&mut self, kind: SpanKind, start: Anchor, end: Anchor) -> SpanId {
        let id = SpanId(self.next);
        let span = Span {
            kind,
            start,
            end: Some(end),
            number: 1,
        };
        self.put(id, span);
        id
    }
    /// A span that ends nowhere made, at the end of the order: its new name.
    pub fn push_open(&mut self, kind: SpanKind, start: Anchor) -> SpanId {
        let id = SpanId(self.next);
        let span = Span {
            kind,
            start,
            end: None,
            number: 1,
        };
        self.put(id, span);
        id
    }
    /// A span put at the end of the order under a name this table gave it before: a span taken
    /// away and made again keeps its name.
    pub fn push_as(&mut self, id: SpanId, span: Span) {
        debug_assert!(self.index_of(id).is_none(), "a name is one span's");
        self.put(id, span);
    }
    fn put(&mut self, id: SpanId, span: Span) {
        let i = self.list.len();
        self.next = self.next.max(id.0 + 1);
        self.index(i, &span);
        self.list.push(span);
        self.ids.push(id);
    }
    /// The span at place `i` of the order entered in the indexes.
    fn index(&mut self, i: usize, span: &Span) {
        let ends = [Some(&span.start), span.end.as_ref()];
        for (a, by_note) in ends.into_iter().zip([&mut self.starts, &mut self.ends]) {
            match a {
                Some(Anchor::Note(n) | Anchor::Pitch(n, _)) => {
                    by_note.entry(*n).or_default().push(i)
                }
                Some(Anchor::Mark(id)) => {
                    self.marks.insert(*id, i);
                }
                None => {}
            }
        }
    }
    /// The indexes made anew from the list.
    fn reindex(&mut self) {
        (self.starts, self.ends, self.marks) = Default::default();
        let list = std::mem::take(&mut self.list);
        for (i, s) in list.iter().enumerate() {
            self.index(i, s);
        }
        self.list = list;
    }
    pub fn iter(&self) -> impl Iterator<Item = &Span> {
        self.list.iter()
    }
    /// Every span with its name, in the order paired.
    pub fn with_ids(&self) -> impl Iterator<Item = (SpanId, &Span)> {
        self.ids.iter().copied().zip(self.list.iter())
    }
    /// How many spans there are.
    pub fn len(&self) -> usize {
        self.list.len()
    }
    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
    }
    /// The span so named, if it is there.
    pub fn get(&self, id: SpanId) -> Option<&Span> {
        self.index_of(id).map(|i| &self.list[i])
    }
    /// Where the span so named is in the order paired.
    pub fn index_of(&self, id: SpanId) -> Option<usize> {
        self.ids.iter().position(|&i| i == id)
    }
    /// The name of the span at this place in the order paired.
    pub fn id_at(&self, i: usize) -> SpanId {
        self.ids[i]
    }
    /// The span so named taken away; the others keep their names and their order.
    pub fn remove(&mut self, id: SpanId) -> Option<Span> {
        let i = self.index_of(id)?;
        self.ids.remove(i);
        let span = self.list.remove(i);
        self.reindex();
        Some(span)
    }
    /// The span so named given other ends (its kind and number kept), in its place in the
    /// order.
    pub fn set_ends(&mut self, id: SpanId, start: Anchor, end: Option<Anchor>) -> bool {
        let Some(i) = self.index_of(id) else {
            return false;
        };
        self.list[i].start = start;
        self.list[i].end = end;
        self.reindex();
        true
    }
    /// Give the span at this place in the order paired its number.
    pub fn set_number(&mut self, i: usize, number: u8) {
        self.list[i].number = number;
    }
    /// The names of the spans that start or end on a note (any pitch of it), in the order
    /// paired.
    pub fn on_note(&self, note: usize) -> Vec<SpanId> {
        let mut at: Vec<usize> = Vec::new();
        for by_note in [&self.starts, &self.ends] {
            at.extend(by_note.get(&note).into_iter().flatten());
        }
        at.sort_unstable();
        at.dedup();
        at.into_iter().map(|i| self.ids[i]).collect()
    }
    /// The name of the span a mark starts or ends.
    pub fn on_mark(&self, id: MarkId) -> Option<SpanId> {
        self.marks.get(&id).map(|&i| self.ids[i])
    }
    /// The spans of a kind that start on a note, with their names, in the order paired.
    pub fn starting_ids(
        &self,
        note: usize,
        kind: SpanKind,
    ) -> impl Iterator<Item = (SpanId, &Span)> {
        let at = self.starts.get(&note).map_or(&[][..], Vec::as_slice);
        at.iter()
            .map(|&i| (self.ids[i], &self.list[i]))
            .filter(move |s| s.1.kind == kind)
    }
    /// The spans of a kind that end on a note, with their names, in the order paired.
    pub fn ending_ids(&self, note: usize, kind: SpanKind) -> impl Iterator<Item = (SpanId, &Span)> {
        let at = self.ends.get(&note).map_or(&[][..], Vec::as_slice);
        at.iter()
            .map(|&i| (self.ids[i], &self.list[i]))
            .filter(move |s| s.1.kind == kind)
    }
    /// The spans of a kind that start on a note, in the order paired.
    pub fn starting(&self, note: usize, kind: SpanKind) -> impl Iterator<Item = &Span> {
        let at = self.starts.get(&note).map_or(&[][..], Vec::as_slice);
        at.iter()
            .map(|&i| &self.list[i])
            .filter(move |s| s.kind == kind)
    }
    /// The spans of a kind that end on a note, in the order paired.
    pub fn ending(&self, note: usize, kind: SpanKind) -> impl Iterator<Item = &Span> {
        let at = self.ends.get(&note).map_or(&[][..], Vec::as_slice);
        at.iter()
            .map(|&i| &self.list[i])
            .filter(move |s| s.kind == kind)
    }
    /// Whether a tie that reaches its note one of these `ways` lands on this pitch of the note
    /// (its key as written there).
    pub fn tied_into(&self, note: usize, pitch: PitchKey, ways: &[TieWay]) -> bool {
        let at = self.ends.get(&note).map_or(&[][..], Vec::as_slice);
        at.iter().map(|&i| &self.list[i]).any(|s| {
            matches!(s.kind, SpanKind::Tie(w) if ways.contains(&w))
                && s.end == Some(Anchor::Pitch(note, pitch))
        })
    }
    /// The span a mark starts or ends.
    pub fn of_mark(&self, id: MarkId) -> Option<&Span> {
        self.marks.get(&id).map(|&i| &self.list[i])
    }
    /// Only the spans `keep` says, in the order they were paired (their names and numbers as
    /// they were). A span that ends nowhere goes.
    pub fn retain(&mut self, mut keep: impl FnMut(&Span) -> bool) {
        let list = std::mem::take(&mut self.list);
        let ids = std::mem::take(&mut self.ids);
        for (id, s) in ids.into_iter().zip(list) {
            if s.end.is_some() && keep(&s) {
                self.ids.push(id);
                self.list.push(s);
            }
        }
        self.reindex();
    }
}

/// What a bar is for every part: its number, its length's kind, where the page breaks, the
/// keys, times, clefs and tempo it says, its barlines, jumps and ending. Its notes are the
/// parts' ([`Part::measures`]).
#[derive(Debug, Clone, Default)]
pub struct BarFrame {
    pub number: i64,
    pub pickup: bool,
    pub short: bool,
    /// A bar of no fixed length (a cadenza): its voices need not fill the time.
    pub free: bool,
    pub new_system: bool,
    pub new_page: bool,
    pub key: Option<(i8, String)>,
    pub time: Option<Time>,
    /// The keys and times of a part's or a staff's own (`key P -3 major`, `time P.2 6/8`).
    pub own_keys: Vec<(Scope, (i8, String))>,
    pub own_times: Vec<(Scope, Time)>,
    pub clefs: Vec<(String, u8, Clef)>,
    pub tempo: Option<Tempo>,
    pub left: Option<&'static str>,
    pub right: Option<&'static str>,
    /// A fermata over the bar's end barline, in every part (`barline fermata`,
    /// `barline fermata:inverted`): `upright` or `inverted`, over the first staff (on a
    /// second, inverted under it).
    pub fermata: Option<&'static str>,
    /// The jumps marked on the bar, in the order written (`jump ...`).
    pub jumps: Vec<Jump>,
    /// The ending (volta) the bar is in, as its numbers (`ending 1`, `ending 1,2`).
    pub ending: Option<String>,
    /// The ending's printed text where it is not its numbers' (`ending 1,2,3 "1.-3."`): said
    /// on the bar it starts in.
    pub ending_text: Option<String>,
    /// The ending's bracket not printed (`ending 1 hidden`), where it starts or ends in the bar.
    pub ending_hidden: bool,
    /// The ending closed with a hook (`ending 1 hook`, `Some(true)`) or left open (`ending 1
    /// open`), on the bar it ends in, where the rule draws the other (a hook where it repeats).
    pub ending_hook: Option<bool>,
    /// The ending's bracket drawn anew in this bar, the bar before in the same ending, its
    /// bracket ended there (`ending 1 again`): one ending, drawn a bracket a bar.
    pub ending_again: bool,
    /// The parts the ending's bracket is drawn over in this bar, where not every part
    /// (`ending 1 over=V`).
    pub ending_over: Option<Vec<String>>,
}

/// A jump mark (`jump NAME` in a bar): where the music goes on a later pass.
/// Written as MusicXML's sign or words with its `<sound>` playback hint,
/// which a player follows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Jump {
    /// The segno sign at the bar's start: where a D.S. goes back to.
    Segno,
    /// The coda sign at the bar's start: where "To Coda" goes on to.
    Coda,
    /// "To Coda" at the bar's end: on the pass after the jump, on to the coda.
    ToCoda,
    /// "Fine" at the bar's end: on the pass after the jump, the end.
    Fine,
    /// D.S. at the bar's end: back to the segno (al Coda, al Fine or plain).
    DalSegno(&'static str),
    /// D.C. at the bar's end: back to the start (al Coda, al Fine or plain).
    DaCapo(&'static str),
}

impl Jump {
    pub fn named(w: &str) -> Option<Jump> {
        Some(match w {
            "segno" => Jump::Segno,
            "coda" => Jump::Coda,
            "to-coda" => Jump::ToCoda,
            "fine" => Jump::Fine,
            "ds" => Jump::DalSegno(""),
            "ds-al-coda" => Jump::DalSegno(" al Coda"),
            "ds-al-fine" => Jump::DalSegno(" al Fine"),
            "dc" => Jump::DaCapo(""),
            "dc-al-coda" => Jump::DaCapo(" al Coda"),
            "dc-al-fine" => Jump::DaCapo(" al Fine"),
            _ => return None,
        })
    }

    /// Marked at the bar's start (a sign), or at its end (words).
    pub fn at_start(self) -> bool {
        matches!(self, Jump::Segno | Jump::Coda)
    }
}

#[derive(Default, Clone)]
pub struct Score {
    pub meta: Vec<(String, String)>,
    pub parts: Vec<Part>,
    pub key: (i8, String),
    /// No key stated at the start (`key none`): a file whose first bar has no `<key>`, in C
    /// until one is; the parts' own keys (`own_keys`) are still stated.
    pub key_unstated: bool,
    pub time: Option<Time>,
    pub own_keys: Vec<(Scope, (i8, String))>,
    pub own_times: Vec<(Scope, Time)>,
    pub clefs: Vec<(String, u8, Clef)>,
    /// What a `staff` line says of a staff: (part, staff, its lines, its strings' tuning from
    /// the lowest line up).
    pub staff_details: Vec<(String, u8, Option<u8>, Vec<Pitch>)>,
    /// The drums of a percussion staff's places (`drum D f4 36 "Bass Drum"`, `drum D g5:x 42
    /// "Hi-hat"`): (part, the place as the pitch a treble clef gives it and the head if the
    /// drum is that head's alone, the MIDI note, the name).
    pub drums: Vec<(String, DrumPlace, u8, String)>,
    pub tempo: Option<Tempo>,
    /// One per bar, across the parts.
    pub bars: Vec<BarFrame>,
    /// Every note of every part, by [`EventId`]: an arena, in the order the notes were made
    /// (as their lines were parsed, and the rests placing gives a staff with no line: those
    /// are derived, in a [`Measure::implied`] line).
    pub notes: Vec<NoteEv>,
    /// What deriving worked out for each of `notes` ([`Derived`]), as far as they are derived.
    pub derived: Vec<Derived>,
    /// What starts in one place and ends in another, as far as the bars are placed.
    pub spans: Spans,
    /// A line of dashes drawn as a bracket (a text line), by the mark that opens it (words
    /// with `--:solid:down`) or closes it (`\--:down`): said, as the mark's own shape. A mark
    /// with none is drawn as dashes.
    pub brackets: BTreeMap<MarkId, BracketDrawn>,
    /// A chord symbol's fretboard diagram, by the symbol's mark (`\chord:G
    /// \frame:6x5:3,2,0,0,0,3`): said.
    pub fretboards: BTreeMap<MarkId, Fretboard>,
    /// The marks that open or close a line said alone, its other end not written (`.fmn`'s
    /// `:open` and `:end`): words whose line of dashes runs to nothing (`_"cresc."--:open`), a
    /// line of dashes' end from nothing (`\--:end`), an ottava line opened and never closed
    /// (`\8va:open`, `\8va:voice:open`), a `\loco` that closes none (`\loco:end`). Which end a
    /// mark is, its kind says. Neither pairs with anything: no span is made of it. (A hairpin
    /// alone is its own kind, [`DirKind::Wedge`] numbered 0; a tie's ends alone are its
    /// pitches', [`Pitch::tie_open`] and [`Pitch::tie_end`].)
    pub lone_marks: BTreeSet<MarkId>,
    /// The span ends said alone on a note, by the note ([`LoneNote`]): slurs, a trill's line,
    /// a glissando.
    pub lone_notes: BTreeMap<EventId, LoneNote>,
    /// The loudness said of a printed dynamic, by its mark (`\mf:72`, `\dyn:"più f":100`):
    /// one played otherwise than its dynamic's own ([`Loudness::of_dynamic`]), or one beside a
    /// dynamic that has none. MusicXML's `<sound dynamics>` in the dynamic's direction. One
    /// equal to its dynamic's own is never held: it is derived, and nothing is written for it.
    pub loudness: BTreeMap<MarkId, Loudness>,
    /// The lines of dashes said by a name (`_"dim."--2` ... `\--2`), by the mark that opens or
    /// ends each: ended by the mark of its name, whatever else is open in its staff.
    pub dash_names: BTreeMap<MarkId, u8>,
    /// What deriving worked out for the marks ([`DerivedMark`]), by id, as far as they are
    /// derived.
    pub derived_marks: BTreeMap<MarkId, DerivedMark>,
    /// What deriving inherits at each bar line: `carries[i]` is the state at the end of bar `i`
    /// ([`crate::derive::Carry`]), as far as the bars are derived. A bar is derived anew from
    /// the one before it ([`crate::derive::derive_from`]).
    pub carries: Vec<crate::derive::Carry>,
    /// Where in the `.fmn` text each bar and each note was said, for what is said of them.
    pub text: TextMap,
    /// How many mark ids are given: the next is this one.
    pub(crate) next_mark: u32,
    /// The file the score was read from, when it was read from one: each measure's bytes
    /// ([`crate::musicxml::splice`]). A score parsed from `.fmn` has none.
    #[cfg(feature = "read")]
    pub(crate) source: Option<Box<crate::musicxml::source::Source>>,
    /// The given layer (`docs/design/score-model.md`, section 1, "The layers"): what a file
    /// read drew for a note, a rest or a chord where the derivation would draw otherwise, by
    /// its id. Sparse: an event the file drew as the rule does has none. Empty for a score
    /// from `.fmn`.
    pub given: BTreeMap<EventId, Given>,
    /// The same for a direction (a mark in a voice's line), by its id.
    pub given_marks: BTreeMap<MarkId, MarkGiven>,
    /// The same for a span, by its id.
    pub given_spans: BTreeMap<SpanId, SpanGiven>,
    /// What the score's header says that `.fmn` cannot (a part's name with a line break): gaps
    /// that close no measure ([`Score::header_gaps`]); the printer refuses a score with one.
    pub header_gaps: Vec<String>,
    /// What the foreign reader read but doubts ([`Doubt`], [`Score::doubts`]): a reading kept,
    /// for a person to confirm. Empty for a score from `.fmn` and for a file the compiler
    /// wrote.
    pub doubts: Vec<Doubt>,
}

/// A reading of a file the reader kept but doubts, for a person to confirm. Unlike a closed
/// measure ([`Closed`]) a doubted bar is open: it plays, draws, prints and is written anew as
/// any other. Only the foreign reader doubts (a file the compiler wrote says what its `.fmn`
/// said); [`Score::doubts`] lists them with the bar each is in.
///
/// A doubt stays with its bar until what it names is edited: an edit that takes away its note
/// or mark, or the end it names (the lone end no longer said there, the span gone or its ends
/// moved), drops it ([`Doubt::holds`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Doubt {
    pub what: Doubted,
    /// The line of the file's element the doubt is about (from 1), where it was found.
    pub xml_line: Option<u32>,
}

/// What a [`Doubt`] doubts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Doubted {
    /// A span's end with no partner in the file: a start never stopped, a stop never started.
    /// Well-formed MusicXML pairs every one (unless the file is an excerpt), so an exporter's
    /// fault is likely; the reader keeps its best reading (`how`).
    SpanEnd {
        kind: SpanLine,
        /// Which end the file leaves out.
        missing: SpanSide,
        /// How the reader read it.
        how: ReadAs,
        /// The end the file has: a note (a slur's, a glissando's, a trill line's), a pitch of
        /// one (a tie's) or a mark (a hairpin's, a line of dashes', an ottava line's).
        on: Anchor,
    },
}

/// A kind of span, as a [`Doubted::SpanEnd`] names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum SpanLine {
    Slur,
    Tie,
    Hairpin,
    Dashes,
    Ottava,
    TrillLine,
    Glissando,
}

impl SpanLine {
    /// Its name in a table (`slur`, `tie`, `hairpin`, `dashes`, `ottava`, `trill-line`,
    /// `glissando`).
    pub fn name(self) -> &'static str {
        match self {
            SpanLine::Slur => "slur",
            SpanLine::Tie => "tie",
            SpanLine::Hairpin => "hairpin",
            SpanLine::Dashes => "dashes",
            SpanLine::Ottava => "ottava",
            SpanLine::TrillLine => "trill-line",
            SpanLine::Glissando => "glissando",
        }
    }
}

/// A span's start or its stop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpanSide {
    Start,
    Stop,
}

/// How the reader read a span's end with no partner.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadAs {
    /// Ended on the last note the file marks the span as going on over (`continue`), `last`:
    /// an ordinary span, `span` its id.
    EndedOnContinue { span: SpanId, last: EventId },
    /// Said alone (`(:open`, `):end`, `~:open`, `\<:open`, `\!:end`, ...).
    Alone,
}

impl Doubt {
    /// Whether the doubt still holds of `s`: its note or mark is still in a voice's line, and
    /// what it names still reads as it was read (the end still said alone there, or the span
    /// still there with the same ends).
    pub fn holds(&self, s: &Score) -> bool {
        let Doubted::SpanEnd {
            kind,
            missing,
            how,
            on,
        } = &self.what;
        if s.place_of(on).is_none() {
            return false;
        }
        let start = *missing == SpanSide::Stop;
        match how {
            ReadAs::EndedOnContinue { span, last } => s
                .spans
                .get(*span)
                .is_some_and(|sp| sp.start == *on && sp.end == Some(Anchor::Note(*last))),
            ReadAs::Alone => match (kind, on) {
                (SpanLine::Tie, Anchor::Pitch(n, k)) => match &s.notes[*n].kind {
                    Kind::Pitches(ps) => ps
                        .iter()
                        .any(|p| p.key() == *k && if start { p.tie_open } else { p.tie_end }),
                    _ => false,
                },
                (_, Anchor::Note(n)) => s.lone_notes.get(n).is_some_and(|l| match kind {
                    SpanLine::Slur if start => l.slur_opens > 0,
                    SpanLine::Slur => l.slur_ends > 0,
                    SpanLine::TrillLine if start => l.trill_open,
                    SpanLine::TrillLine => l.trill_end,
                    SpanLine::Glissando if start => l.gliss_open,
                    SpanLine::Glissando => l.gliss_end,
                    _ => false,
                }),
                (SpanLine::Hairpin, Anchor::Mark(id)) => s.parts.iter().any(|p| {
                    p.measures.iter().any(|m| {
                        m.voices.values().flatten().any(|i| {
                            matches!(i, Item::Dir(d) if d.id == *id
                                && matches!(d.kind, DirKind::Wedge(_, 0)))
                        })
                    })
                }),
                (_, Anchor::Mark(id)) => s.lone_marks.contains(id),
                _ => false,
            },
        }
    }
}

/// Why a measure may not be written anew.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Why {
    /// It holds something the model and `.fmn` have no word for yet.
    Gap,
    /// Written anew unedited, it is not what the file says: the reader misread it.
    Misread,
    /// It could not be read at all.
    Unreadable,
}

/// A measure that may not be written anew (`docs/design/score-model.md`, "Gaps"): why, what
/// (said to the person, and counted), and where in the measure, when it has a place (onset,
/// staff). Its bytes are still the file's, so the file is written back whole.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Closed {
    pub why: Why,
    pub what: String,
    pub at: Option<(Q, u8)>,
}

impl Score {
    /// A score with nothing in it yet: in C major until a `key` line says otherwise.
    pub fn new() -> Score {
        Score {
            key: (0, "major".into()),
            ..Score::default()
        }
    }
    pub fn meta(&self, k: &str) -> Option<&str> {
        self.meta
            .iter()
            .find(|(a, _)| a == k)
            .map(|(_, v)| v.as_str())
    }
    pub fn part(&self, id: &str) -> Option<&Part> {
        self.parts.iter().find(|p| p.id == id)
    }
    /// Every voice's line in bar `bi` ([`voices`]).
    pub fn voices(&self, bi: usize) -> impl Iterator<Item = (VoiceKey, &Vec<Item>)> {
        voices(&self.parts, bi)
    }
    /// The voices with a line in bar `bi` ([`voice_keys`]).
    pub fn voice_keys(&self, bi: usize) -> Vec<VoiceKey> {
        voice_keys(&self.parts, bi)
    }
    /// A voice's line in bar `bi` ([`voice`]).
    pub fn voice(&self, bi: usize, vk: &VoiceKey) -> Option<&Vec<Item>> {
        voice(&self.parts, bi, vk)
    }
    /// Every voice's line in bar `bi` as placed ([`voices_placed`]).
    pub fn voices_placed(&self, bi: usize) -> impl Iterator<Item = (VoiceKey, &Vec<Item>)> {
        voices_placed(&self.parts, bi)
    }
    /// A voice's line in bar `bi` as placed ([`voice_placed`]).
    pub fn voice_placed(&self, bi: usize, vk: &VoiceKey) -> Option<&Vec<Item>> {
        voice_placed(&self.parts, bi, vk)
    }
    /// A pitch of note `n` as it sounds: under an ottava line its octaves away from where it is
    /// written ([`Derived::ottava`]), else as written. MusicXML's `<pitch>` is this one, and so
    /// is the pitch a tie matches and a refusal names. (A note not yet placed sounds as written.)
    pub fn sounding(&self, n: EventId, p: &Pitch) -> Pitch {
        p.shifted(self.derived.get(n).map_or(0, |d| d.ottava))
    }
    /// [`Score::sounding`]'s key.
    pub fn sounding_key(&self, n: EventId, p: &Pitch) -> PitchKey {
        self.sounding(n, p).key()
    }
    /// The key, as written on note `n`, of the pitch that sounds as `sounding` there.
    pub fn written_key(&self, n: EventId, sounding: PitchKey) -> PitchKey {
        let o = self.derived.get(n).map_or(0, |d| d.ottava);
        (sounding.0, sounding.1, sounding.2 - o)
    }
    /// A name for a new mark, one no mark of the score has had.
    pub fn new_mark_id(&mut self) -> MarkId {
        self.next_mark += 1;
        MarkId(self.next_mark - 1)
    }
    /// Part `part`'s measure of bar `bar`, if the score has it.
    pub fn measure(&self, part: usize, bar: usize) -> Option<&Measure> {
        self.parts.get(part)?.measures.get(bar)
    }
    fn measure_mut(&mut self, part: usize, bar: usize) -> Option<&mut Measure> {
        self.parts.get_mut(part)?.measures.get_mut(bar)
    }
    /// Why part `part`'s measure of bar `bar` may not be written anew, if it may not.
    pub fn closed(&self, part: usize, bar: usize) -> Option<&Closed> {
        self.measure(part, bar)?.closed.as_ref()
    }
    /// Part `part`'s measure of bar `bar` closed: it may not be written anew.
    pub fn close(&mut self, part: usize, bar: usize, why: Closed) {
        if let Some(m) = self.measure_mut(part, bar) {
            m.closed = Some(why);
        }
    }
    /// The gaps of the header: what it says that `.fmn` cannot, by name. They close no measure.
    pub fn header_gaps(&self) -> &[String] {
        &self.header_gaps
    }
    /// Every doubt of the reading that still holds ([`Doubt`]), as (part, bar, doubt), by part
    /// and bar: the bars a person is asked to confirm. A doubted bar is open.
    pub fn doubts(&self) -> Vec<(usize, usize, &Doubt)> {
        let mut all: Vec<(usize, usize, &Doubt)> = self
            .doubts
            .iter()
            .filter(|d| d.holds(self))
            .filter_map(|d| {
                let Doubted::SpanEnd { on, .. } = &d.what;
                let (p, b) = self.place_of(on)?;
                Some((p, b, d))
            })
            .collect();
        all.sort_by_key(|(p, b, _)| (*p, *b));
        all
    }
    /// The part and bar of the measure whose voices hold an anchor's note or mark, if one does.
    pub fn place_of(&self, a: &Anchor) -> Option<(usize, usize)> {
        for (pi, p) in self.parts.iter().enumerate() {
            for (bi, m) in p.measures.iter().enumerate() {
                let here = m.voices.values().flatten().any(|i| match (i, a) {
                    (Item::Note(n), Anchor::Note(x) | Anchor::Pitch(x, _)) => n == x,
                    (Item::Dir(d), Anchor::Mark(id)) => d.id == *id,
                    _ => false,
                });
                if here {
                    return Some((pi, bi));
                }
            }
        }
        None
    }
    /// Every closed measure, as (part, bar, why), by part and bar.
    pub fn gaps(&self) -> Vec<(usize, usize, &Closed)> {
        let mut all = Vec::new();
        for (pi, p) in self.parts.iter().enumerate() {
            for (bi, m) in p.measures.iter().enumerate() {
                all.extend(m.closed.as_ref().map(|c| (pi, bi, c)));
            }
        }
        all
    }
    /// Whether part `part`'s measure of bar `bar` is no longer its bytes in the file read (an
    /// edit reached it). Every measure of a score that was not read from a file is written
    /// anew, whatever this says.
    pub fn is_anew(&self, part: usize, bar: usize) -> bool {
        self.measure(part, bar).is_some_and(|m| m.anew)
    }
    /// Part `part`'s measure of bar `bar` to be written anew: an edit reached it.
    pub fn set_anew(&mut self, part: usize, bar: usize) {
        if let Some(m) = self.measure_mut(part, bar) {
            m.anew = true;
        }
    }
    /// Part `part`'s measure of bar `bar` its bytes in the file again: an edit undone.
    pub fn clear_anew(&mut self, part: usize, bar: usize) {
        if let Some(m) = self.measure_mut(part, bar) {
            m.anew = false;
        }
    }
    /// The file the score was read from, if it was read from one.
    #[cfg(feature = "read")]
    pub fn source(&self) -> Option<&crate::musicxml::source::Source> {
        self.source.as_deref()
    }
    #[cfg(feature = "read")]
    pub(crate) fn set_source(&mut self, source: crate::musicxml::source::Source) {
        self.source = Some(Box::new(source));
        for p in &mut self.parts {
            for m in &mut p.measures {
                m.anew = false;
            }
        }
    }
}

/// The line of the `.fmn` text each bar and each note of a score was parsed from (lines count
/// from 1): `bars[i]` is `Score::bars[i]`'s, `notes[n]` is `Score::notes[n]`'s. A rest placing
/// gives a staff with no line in a bar takes its bar's. Empty for a score that did not come
/// from text.
#[derive(Debug, Clone, Default)]
pub struct TextMap {
    pub bars: Vec<usize>,
    pub notes: Vec<usize>,
    /// The grace notes whose slurs were begun `(>`: taken before the marks at their time, so a
    /// slur from one may end on another voice's note at it.
    pub early_slurs: std::collections::BTreeSet<usize>,
    /// Transient PDF reader source tokens attached to parsed pitched events.
    #[doc(hidden)]
    pub pdf_sources: BTreeMap<EventId, usize>,
}

impl TextMap {
    /// The line bar `bi` was said on (0 where it was not said in text).
    pub fn bar(&self, bi: usize) -> usize {
        self.bars.get(bi).copied().unwrap_or(0)
    }
    /// The line note `n` was said on (0 where it was not said in text).
    pub fn note(&self, n: usize) -> usize {
        self.notes.get(n).copied().unwrap_or(0)
    }
}

/// A tempo's number: the beat's note and its count a minute as written, the same in quarter
/// notes a minute, and whether the number is printed (`4=72!`) or ours, for playing only.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bpm {
    pub base: u32,
    pub dotted: bool,
    pub per: f64,
    pub quarters: f64,
    pub shown: bool,
    /// How a printed mark reads where it is more than `base[.]=per`.
    pub mark: MetronomeMark,
}

/// A printed metronome mark beyond a note and a number: a second dot on the beat, a note in
/// the number's place (one note equals another: `4=/4.!`), no number at all (`4=_!`, the
/// number being in words beside it), parentheses (`(4=72)!`). Where no number is printed,
/// `Bpm::per` is 0 and `Bpm::quarters` the tempo played beside it, if any (`unplayed`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MetronomeMark {
    /// The beat's second dot (`4..=132!`).
    pub double_dot: bool,
    /// What the beat equals.
    pub equals: BeatEquals,
    /// In parentheses.
    pub parentheses: bool,
    /// No tempo is played beside a mark without a number.
    pub unplayed: bool,
}

/// What a printed beat equals: a number a minute, another note, or nothing printed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum BeatEquals {
    #[default]
    Number,
    /// One note equals another: the other note's value and dots (`4=/8.!`).
    Note(u32, u8),
    /// Nothing after the `=`: the number is in words beside it (`4=_!`).
    Nothing,
}

impl Bpm {
    /// The quarters a minute its printed number says, where it prints one.
    pub fn number_quarters(&self) -> Option<f64> {
        let dots = if self.mark.double_dot {
            1.75
        } else if self.dotted {
            1.5
        } else {
            1.0
        };
        (self.mark.equals == BeatEquals::Number).then(|| self.per * (4.0 / self.base as f64 * dots))
    }

    /// The tempo played is not the printed number's, or there is a tempo played beside a mark
    /// without a number: what `.fmn` says after the mark (`4=66! 4=72`, `4=_! 4=72`).
    pub fn played_apart(&self) -> bool {
        self.shown
            && match self.number_quarters() {
                Some(q) => (q - self.quarters).abs() > 1e-9 * q.abs().max(1.0),
                None => !self.mark.unplayed,
            }
    }
}

/// A tempo mark: its words as printed, and its number.
pub type Tempo = (String, Option<Bpm>);

// ---- the given layer ----
//
// What an imported file drew where the derivation would draw otherwise, or a playback choice
// beside something the model says (`docs/design/score-model.md`, section 1, "The layers" and
// the four lists; section 5, "Given hints in an edited bar"). Typed, never text of XML: each
// hint is a drawing choice for something the model says, so it has a field. The writer writes
// a hint where there is one and the derived thing where there is none; an edit drops a hint by
// the rules of section 5 (`ops`), and `ops::Edit::loses` says which.

/// A stem as a file draws it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stem {
    Up,
    Down,
    /// No stem (`<stem>none</stem>`).
    None,
    /// Up and down (`<stem>double</stem>`).
    Double,
}

impl Stem {
    /// As MusicXML's `<stem>` says it.
    pub fn name(self) -> &'static str {
        match self {
            Stem::Up => "up",
            Stem::Down => "down",
            Stem::None => "none",
            Stem::Double => "double",
        }
    }
}

/// Above or below (MusicXML's `placement`; for a slur's or a tie's curve, its `orientation`,
/// over or under).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Above,
    Below,
}

impl Side {
    pub fn placement(self) -> &'static str {
        match self {
            Side::Above => "above",
            Side::Below => "below",
        }
    }
    pub fn orientation(self) -> &'static str {
        match self {
            Side::Above => "over",
            Side::Below => "under",
        }
    }
}

/// What a tuplet's number shows (MusicXML's `show-number`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShowNumber {
    Actual,
    Both,
    None,
}

impl ShowNumber {
    pub fn name(self) -> &'static str {
        match self {
            ShowNumber::Actual => "actual",
            ShowNumber::Both => "both",
            ShowNumber::None => "none",
        }
    }
}

/// How a file draws a tuplet an event starts, where that is not what the writer draws.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TupletShown {
    /// Which of the event's tuplets (`NoteEv::tuplets`, outermost first).
    pub level: u8,
    /// The number shown; `None` leaves the writer's.
    pub number: Option<ShowNumber>,
    /// The bracket drawn (`Some(true)`) or not (`Some(false)`); `None` leaves the writer's.
    pub bracket: Option<bool>,
}

/// A fermata's shape (MusicXML's fermata text).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FermataShape {
    Normal,
    Angled,
    Square,
    DoubleAngled,
    DoubleSquare,
    DoubleDot,
    HalfCurve,
    Curlew,
}

impl FermataShape {
    pub fn name(self) -> &'static str {
        match self {
            FermataShape::Normal => "normal",
            FermataShape::Angled => "angled",
            FermataShape::Square => "square",
            FermataShape::DoubleAngled => "double-angled",
            FermataShape::DoubleSquare => "double-square",
            FermataShape::DoubleDot => "double-dot",
            FermataShape::HalfCurve => "half-curve",
            FermataShape::Curlew => "curlew",
        }
    }
}

/// A fermata as a file draws it, beyond what `.fmn` says: inverted (under the note) or not,
/// and its shape.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FermataGiven {
    pub inverted: bool,
    pub shape: Option<FermataShape>,
}

/// A breath mark's shape.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BreathShape {
    Comma,
    Tick,
    Upbow,
    Salzedo,
}

impl BreathShape {
    pub fn name(self) -> &'static str {
        match self {
            BreathShape::Comma => "comma",
            BreathShape::Tick => "tick",
            BreathShape::Upbow => "upbow",
            BreathShape::Salzedo => "salzedo",
        }
    }
}

/// A caesura's shape.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaesuraShape {
    Normal,
    Thick,
    Short,
    Curved,
    Single,
}

impl CaesuraShape {
    pub fn name(self) -> &'static str {
        match self {
            CaesuraShape::Normal => "normal",
            CaesuraShape::Thick => "thick",
            CaesuraShape::Short => "short",
            CaesuraShape::Curved => "curved",
            CaesuraShape::Single => "single",
        }
    }
}

/// An accidental drawn as a natural with a sharp or a flat after it (`natural-sharp`,
/// `natural-flat`), where the writer draws the sharp or the flat alone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NaturalWith {
    Sharp,
    Flat,
}

/// A grace note's timing as a file states it, where the model does not say it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct GraceGiven {
    /// The share of the next note's time it takes, in percent (`steal-time-following`).
    pub steal_following: Option<u32>,
    /// The time it takes when played, where it takes time of its own (`make-time`), in
    /// quarters.
    pub make_time: Option<Q>,
}

/// What a file drew for a note, a chord or a rest where the derivation draws otherwise, or a
/// playback choice beside what the model says of it (`Score::given`, by the event's id).
/// Every field is `None` (or empty, or false) where the file draws as the writer does.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Given {
    /// The stem as the file has it, where the rule gives another.
    pub stem: Option<Stem>,
    /// The beams as the file has them, by level (empty: no beam, where the rule beams), where
    /// the rule groups otherwise and that is not a hand's `[ ]` (`NoteEv::manual_beam`).
    pub beams: Option<Vec<BeamMark>>,
    /// Each pitch's `<note id>` (one for a rest), in the order of `Kind::Pitches`.
    pub ids: Vec<Option<String>>,
    /// The file's `<voice>` text, where it is not the writer's `(staff-1)*4+voice`.
    pub voice: Option<String>,
    /// A rest's height on the staff (`display-step`, `display-octave`).
    pub rest_at: Option<(char, i8)>,
    /// How the tuplets it starts are drawn.
    pub tuplets: Vec<TupletShown>,
    /// The side of an articulation, an ornament or a technical mark (`fingering` too), by its
    /// element's name, where the file states one the writer would not.
    pub sides: Vec<(String, Side)>,
    /// A fermata's inversion and shape beyond what `.fmn` says.
    pub fermata: Option<FermataGiven>,
    /// A breath mark's shape.
    pub breath: Option<BreathShape>,
    /// A caesura's shape.
    pub caesura: Option<CaesuraShape>,
    /// Each pitch's `<instrument id>`, where the file names one the writer would not.
    pub instruments: Vec<Option<String>>,
    /// The note's own loudness and that at its end, in percent of the default (`dynamics`,
    /// `end-dynamics`).
    pub dynamics: Option<f64>,
    pub end_dynamics: Option<f64>,
    /// Each pitch's accidental drawn as a natural with a sharp or flat after it.
    pub naturals: Vec<Option<NaturalWith>>,
    /// The verses whose syllable on it is not printed (`print-object="no"`).
    pub hidden_lyrics: Vec<u32>,
    /// A grace note's timing the model does not say.
    pub grace: Option<GraceGiven>,
    /// A grace note drawn at a cue's grace size (`size="grace-cue"`).
    pub grace_cue: bool,
    /// A note the file writes with no `<type>`: its value is the one its duration lasts, and
    /// the writer writes none.
    pub type_unwritten: bool,
    /// Each verse's syllable drawn on a grace note before the note (Sibelius's): the verse and
    /// which of the grace notes, from 0.
    pub lyrics_on_grace: Vec<(u32, u8)>,
    /// Each verse's `<lyric number>` as the file writes it, where it is a name and not the
    /// verse's number (Sibelius's `part1verse1`).
    pub lyric_numbers: Vec<(u32, String)>,
    /// A note the file writes with no `<duration>`: it lasts its value, and the writer writes
    /// none.
    pub duration_unwritten: bool,
    /// A space in a tuplet the file writes as a `<forward>` (no ratio, no end of a bracket),
    /// not as the rest not printed the writer writes.
    pub forward: bool,
    /// The `<time-modification>` as the file writes it, where that is not the writer's (the
    /// ratio of its tuplets in lowest terms): MuseScore's sextuplet is `6:4`; `Some(None)`
    /// none, where its tuplets' ratios come to 1:1 (a bracket drawn over notes of their own
    /// length).
    pub time_modification: Option<Option<(u32, u32)>>,
    /// Each verse's syllable's place in its word as the file has it (`<syllabic>`; none where
    /// the file says none), where the words around it would give another.
    pub syllabic: Vec<(u32, Option<&'static str>)>,
    /// Each verse's syllable's apostrophes drawn otherwise than the model's `'`: (verse, which
    /// `'` of its text, from 0, the glyph drawn).
    pub apostrophes: Vec<(u32, u32, Apostrophe)>,
    /// Each verse's extender line as the file draws it, where the writer would draw another
    /// from the syllable's `extend`: `None` none, `Some("")` a bare `<extend/>`, else its
    /// `type` (`start`, `continue`, `stop`).
    pub extends: Vec<(u32, Option<&'static str>)>,
    /// Each pitch's quarter-tone: the cents its `<alter>` lies off the semitone it is read at
    /// (`<alter>0.5</alter>`: +50 off the unaltered note). `.fmn` says none (a gap).
    pub cents: Vec<Option<f64>>,
    /// Each verse's syllable's spaces after its text, which draw nothing (`.fmn` keeps none at
    /// a line's end).
    pub blanks: Vec<(u32, Vec<Blank>)>,
    /// The verses whose syllable the file ends with an empty `<text/>` of no elision, which
    /// draws nothing (as Finale ends a syllable it breaks the line after: `Schmer\n`, then
    /// `<text/>`).
    pub empty_texts: Vec<u32>,
    /// Its ties' ends alone (`~:open`, `~:end`) drawn without their sound (`<tied>` and no
    /// `<tie>`), as Finale writes a curve before a repeat.
    pub lone_ties_unsounded: bool,
    /// The slurs the file marks as going on over this note (`<slur type="continue">`, as
    /// Soundslice writes one on every note under a slur, and Finale on a slur's ends across a
    /// system break), by the file's number, in order: an encoding choice, drawn nothing, and
    /// written again where the note is written anew. (A slur whose stop the file writes as a
    /// `continue` has that one on its span, [`SpanGiven::stop_as_continue`].)
    pub slur_continues: Vec<u8>,
    /// The glyphs of its symbols (`-sym:NAME`) the file draws as an articulation
    /// (`<other-articulation smufl>`), not a notation of its own.
    pub symbols_articulated: Vec<String>,
    /// Its marks sound but are not drawn: every `<notations>` of its elements is
    /// `print-object="no"` (a staccato or an arpeggio for playback only).
    pub notations_hidden: bool,
    /// A rest not printed (`print-object="no"`) that carries a mark: a slur's end, a fermata
    /// (time with nothing written, `s`, carries none).
    pub rest_hidden: bool,
    /// What the file's `<duration>` writes it to last, where it lasts its value and the file
    /// writes another: MuseScore, under a part's own time, writes a duplet's 32nds at twice
    /// their value while its bar's other notes keep theirs. Written so; heard at its value.
    pub duration: Option<Q>,
}

/// A space after a syllable's text, or a line break (which draws nothing after a syllable).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Blank {
    /// ` ` (U+0020).
    Space,
    /// U+00A0, the no-break space.
    NoBreak,
    /// A line break (U+000A), as some files end a syllable.
    LineBreak,
}

impl Blank {
    pub fn of(c: char) -> Option<Blank> {
        match c {
            ' ' => Some(Blank::Space),
            '\u{a0}' => Some(Blank::NoBreak),
            '\n' => Some(Blank::LineBreak),
            _ => None,
        }
    }
    pub fn glyph(self) -> char {
        match self {
            Blank::Space => ' ',
            Blank::NoBreak => '\u{a0}',
            Blank::LineBreak => '\n',
        }
    }
}

/// The glyph an apostrophe of a syllable is drawn with, where it is not `'`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Apostrophe {
    /// `’` (U+2019, the right single quotation mark).
    Curly,
    /// `ʼ` (U+02BC, the modifier letter apostrophe).
    Modifier,
}

impl Apostrophe {
    pub fn glyph(self) -> char {
        match self {
            Apostrophe::Curly => '\u{2019}',
            Apostrophe::Modifier => '\u{02BC}',
        }
    }
}

/// A pedal mark drawn other than the writer draws it: with a line (`line`), and its sign shown
/// or not (`sign`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PedalDrawn {
    pub line: bool,
    pub sign: Option<bool>,
}

/// What a file drew for a direction (a mark in a voice's line) where the writer draws
/// otherwise, or a playback choice beside it (`Score::given_marks`, by the mark's id).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct MarkGiven {
    /// Above or below the staff, where the writer places it otherwise.
    pub side: Option<Side>,
    /// The direction's `<offset>` from where it stands, in quarters, and whether it moves the
    /// sound too (`sound="yes"`).
    pub offset: Option<(Q, bool)>,
    /// A pedal drawn with a line, or its sign shown or hidden.
    pub pedal: Option<PedalDrawn>,
    /// A hairpin from or to nothing (`niente`).
    pub niente: bool,
    /// `<sound tempo>` beside a tempo whose printed number differs: quarters a minute.
    pub sound_tempo: Option<f64>,
    /// The file's `<voice>` text, where it is not the writer's.
    pub voice: Option<String>,
    /// Written in one `<direction>` with the mark written just before it, as the file has
    /// them (`Andante (` ♩ `= 72)` and words after it; several words in one direction).
    pub joined: bool,
    /// A dynamic MusicXML has an element for (`<mf/>`) written as words,
    /// `<other-dynamics>mf</other-dynamics>`.
    pub dynamic_as_words: bool,
    /// A tempo mark the file gives no `<sound tempo>` where another part's mark at its place
    /// does: it is drawn, and the other is played.
    pub tempo_unsounded: bool,
    /// Words written as `<other-direction>` (Sibelius's text of its own style), not printed
    /// (`Some(true)`, `print-object="no"`) or printed.
    pub other_direction: Option<bool>,
    /// A chord symbol's fretboard diagram drawn with it (MusicXML's `<frame>`).
    pub frame: Option<Fretboard>,
    /// A line of dashes' words (empty, `^""--`) not written: the file's line runs on from no
    /// words.
    pub words_unwritten: bool,
    /// A line of dashes drawn as a bracket (MusicXML's `<bracket>`, MuseScore's text line): at
    /// its start (on its words) and at its end (on its `\--`).
    pub bracket: Option<BracketDrawn>,
}

/// A note's span ends said alone (`Score::lone_notes`): the start of a span whose end is not
/// written (`:open`), the end of one whose start is not (`:end`). MusicXML has each as a start
/// or a stop with no other end; a reader pairs it with nothing. As heard, a slur or a trill's
/// line alone is drawn only; a glissando alone slides to nothing (from nothing).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LoneNote {
    /// Slurs from the note to nothing (`c4/4(:open`).
    pub slur_opens: u32,
    /// Slurs into the note from nothing (`c4/4):end`).
    pub slur_ends: u32,
    /// Its trill's wavy line runs to nothing (`-trstart:open`, with [`NoteEv::wavy_start`]).
    pub trill_open: bool,
    /// A trill's wavy line from nothing ends on it (`-trstop:end`, with
    /// [`NoteEv::wavy_stop`]).
    pub trill_end: bool,
    /// Its glissando lands on nothing (`-gliss:open`, with [`NoteEv::gliss_start`]).
    pub gliss_open: bool,
    /// A glissando from nothing lands on it (`-gliss:end`).
    pub gliss_end: bool,
}

impl LoneNote {
    pub fn is_empty(&self) -> bool {
        *self == LoneNote::default()
    }
}

/// How a line of dashes is drawn as a bracket (`Score::brackets`, said; `MarkGiven::bracket`
/// as the foreign reader still gives it): MusicXML's `line-end`
/// (`none`, `up`, `down`, `both`, `arrow`) and, at its start, its `line-type` (`solid`,
/// `dashed`, `dotted`, `wavy`), each as the file writes it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct BracketDrawn {
    pub line_end: Option<&'static str>,
    pub line_type: Option<&'static str>,
}

/// A chord symbol's fretboard diagram: the chord as it is fingered on a fretted instrument,
/// drawn under its symbol (`MarkGiven::frame`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Fretboard {
    /// The strings drawn, and the frets.
    pub strings: u8,
    pub frets: u8,
    /// The fret the diagram starts at, where it is not the nut.
    pub first_fret: Option<FirstFret>,
    /// The strings stopped or played open, in the file's order.
    pub notes: Vec<FretNote>,
    /// What is drawn over a string not played, where not the usual x (`""`: nothing).
    pub unplayed: Option<String>,
}

/// A fretboard diagram's first fret (`<first-fret>`): its number, the text drawn for it, and
/// on which side (`Some(true)` the right).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FirstFret {
    pub fret: u8,
    pub text: Option<String>,
    pub right: Option<bool>,
}

/// One string of a fretboard diagram (`<frame-note>`): its number (1 the highest), the fret
/// stopped (0 open), the finger drawn, and a barre's start (`Some(true)`) or stop.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FretNote {
    pub string: u8,
    pub fret: u8,
    pub fingering: Option<String>,
    pub barre: Option<bool>,
}

/// A key, a time or a clef: which of a measure's signs a hint is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sign {
    Key,
    Time,
    Clef,
}

/// A sound with nothing printed, at a place in a measure: what the player reads.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SoundGiven {
    /// Quarters a minute.
    Tempo(f64),
    /// Swing: the first and second of a pair as a ratio (2:1) and the unit swung, or straight
    /// (`None`).
    Swing(Option<Swing>),
}

/// A swing as `<swing>` gives it: `first`:`second` of each pair of `unit`s.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Swing {
    pub first: u32,
    pub second: u32,
    pub unit: SwingUnit,
}

/// The note value swung: eighths (the default) or 16ths.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SwingUnit {
    Eighth,
    Sixteenth,
}

/// A staff hidden, shown again, or drawn at another size from this bar on.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum StaffDrawn {
    Hidden,
    Shown,
    /// Its size in percent of the usual.
    Size(f64),
}

/// What a file drew for a part's measure where the writer draws otherwise
/// (`Measure::given`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct MeasureGiven {
    /// The file's own measure `number` text, where it is not the frame's.
    pub number: Option<String>,
    /// `implicit` as the file says it, where the model derives otherwise.
    pub implicit: Option<bool>,
    /// The key, time and clef signs not printed (`print-object="no"`), by staff (`None`: the
    /// part's, unnumbered).
    pub hidden: Vec<(Sign, Option<u8>)>,
    /// A backward repeat's `times`, where the writer says another.
    pub repeat_times: Option<u32>,
    /// A backward repeat the file writes no `times` for, where the writer would write one (a
    /// repeat closing an ending of several passes): none is written. What it plays is then
    /// left to the player (`sound::unsaid_repeat_times`).
    pub repeat_times_unsaid: bool,
    /// The bar's tempo (the frame's, written on the first part) written after this many of
    /// the measure's marks at its start, as the file has it; the writer writes it before them.
    pub tempo_after_marks: u8,
    /// An ending's printed text, where it is not the writer's ("1.").
    pub ending_text: Option<String>,
    /// A forward repeat's barline drawn in another style than the writer's `heavy-light`
    /// (`None` inside: no `<bar-style>` written), and a backward repeat's, against its
    /// `light-heavy`: the repeat is the repeat whatever its style.
    pub repeat_start_style: Option<Option<&'static str>>,
    pub repeat_end_style: Option<Option<&'static str>>,
    /// The fermata over the bar's end barline (`BarFrame::fermata`) drawn once, over the
    /// first staff, where the writer draws one a staff.
    pub fermata_once: bool,
    /// The fermata over the bar's end barline (`BarFrame::fermata`) not drawn over this part's
    /// barline: the file draws it over some parts only.
    pub fermata_unwritten: bool,
    /// The fermatas over the bar's end barline as the file draws them, staff by staff, where
    /// the writer would draw others: two upright where it draws the lower inverted, or one
    /// part's inverted where the bar's (`BarFrame::fermata`) is upright.
    pub fermatas_drawn: Option<Vec<&'static str>>,
    /// Barlines drawn inside the bar (MusicXML's `<barline location="middle">`, a dotted line
    /// between a bar's halves): where (quarters from the bar's start), on which staff (after
    /// the note of its first voice there that ends where it stands), and its style.
    pub middle_barlines: Vec<(Q, u8, &'static str)>,
    /// The ending's bracket not printed.
    pub ending_hidden: bool,
    /// The ending closed with a hook (`stop`, `Some(true)`) or left open (`discontinue`,
    /// `Some(false)`), where the writer draws the other.
    pub ending_hook: Option<bool>,
    /// Sounds with nothing printed, at their onsets in the measure.
    pub sounds: Vec<(Q, SoundGiven)>,
    /// A staff hidden or drawn at another size from this bar on.
    pub staves: Vec<(u8, StaffDrawn)>,
    /// No ending's bracket drawn over the part, though the bar is in one (MuseScore draws an
    /// ending over the top part alone).
    pub ending_none: bool,
    /// The bar's jumps drawn otherwise than the writer draws them (the first part's).
    pub jumps: Vec<JumpDrawn>,
    /// The ending's bracket drawn anew in this bar, the bar before in the same ending (its
    /// own bracket closed there): one ending drawn a bracket a bar.
    pub ending_again: bool,
    /// The file writes the measure in the divisions in force though they do not divide its
    /// lengths, those that are not whole numbers of them as decimals (`<duration>7.5</duration>`
    /// in 6 to the quarter: MusicXML's divisions are decimals); the writer writes them so, where
    /// it can, not in divisions of the measure's own.
    pub decimal_lengths: bool,
    /// The divisions the file's measure leaves in force, where it states others than those it
    /// found (a change of divisions for the measures after it): written anew, it closes by
    /// stating these.
    pub divisions_after: Option<i64>,
}

/// How a file drew one of a bar's jumps (`MeasureGiven::jumps`): what it plays is the jump's.
#[derive(Debug, Clone, PartialEq)]
pub struct JumpDrawn {
    pub jump: Jump,
    /// The words drawn for it (`To Vers 4.` for a To Coda, `Da Capo al Fine.`), where they are
    /// not the writer's; for a segno or a coda, words in place of the sign.
    pub words: Option<String>,
    /// At the bar's start (`Some(true)`) or its end (`Some(false)`), where the writer draws
    /// it at the other.
    pub at_start: Option<bool>,
    /// The sign drawn with no `<sound>` saying it (a segno or a coda the player finds by its
    /// sign alone): none is written.
    pub unsounded: bool,
    /// Nothing drawn for it, the player's alone: a `<sound>` of its own, outside a direction
    /// (`<sound fine="yes"/>` as a measure's child); that is all that is written.
    pub undrawn: bool,
}

/// What a file drew for a span where the writer draws otherwise (`Score::given_spans`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SpanGiven {
    /// The file's own number for it.
    pub number: Option<u8>,
    /// Its placement (above or below the notes).
    pub side: Option<Side>,
    /// Its curve's orientation (over or under).
    pub orientation: Option<Side>,
    /// A tie whose sound the file leaves out at this end (`<tied>` with no `<tie>`, as Dorico
    /// and Finale write a tie): (at its start, at its stop).
    pub tie_unsounded: (bool, bool),
    /// A tie whose curve the file leaves out at this end (`<tie>` with no `<tied>`): (at its
    /// start, at its stop).
    pub tie_undrawn: (bool, bool),
    /// Its curve drawn otherwise than solid (`dashed`, `dotted`, `wavy`): MusicXML's
    /// `line-type`.
    pub line_type: Option<&'static str>,
    /// The pitch of a chord (from 0, as `Kind::Pitches` has them) a slur's start and its stop
    /// are drawn from, where not the first.
    pub pitch: (u8, u8),
    /// A slur whose stop the file writes as `<slur type="continue">` (it never writes the
    /// stop: the slur ends on the last note the file marks it as going on over, as Soundslice
    /// leaves one): written so.
    pub stop_as_continue: bool,
}
