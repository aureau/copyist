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

use std::collections::BTreeMap;
use std::fmt::Write as _;

use anyhow::{anyhow, bail, Context, Result};

mod checker;
#[cfg(feature = "keep")]
pub mod keep;
#[cfg(test)]
mod gap_tests;
mod rewrite;
pub use checker::Checker;
pub use rewrite::{replace_bars, BarText};

/// A duration or a position in quarter notes, exactly.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Q {
    n: i64,
    d: i64,
}

fn gcd(a: i64, b: i64) -> i64 {
    if b == 0 {
        a.abs()
    } else {
        gcd(b, a % b)
    }
}

impl Q {
    pub const ZERO: Q = Q { n: 0, d: 1 };
    pub fn new(n: i64, d: i64) -> Q {
        let g = gcd(n, d).max(1);
        let s = if d < 0 { -1 } else { 1 };
        Q {
            n: s * n / g,
            d: s * d / g,
        }
    }
    fn add(self, o: Q) -> Q {
        Q::new(self.n * o.d + o.n * self.d, self.d * o.d)
    }
    fn mul(self, o: Q) -> Q {
        Q::new(self.n * o.n, self.d * o.d)
    }
    fn floor_div(self, o: Q) -> i64 {
        // floor(self / o) for positive o
        let num = self.n * o.d;
        let den = self.d * o.n;
        num.div_euclid(den)
    }
    fn lt(self, o: Q) -> bool {
        self.n * o.d < o.n * self.d
    }
    fn le(self, o: Q) -> bool {
        self.n * o.d <= o.n * self.d
    }
}

impl std::fmt::Display for Q {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.d == 1 {
            write!(f, "{} quarter(s)", self.n)
        } else {
            write!(f, "{}/{} quarter(s)", self.n, self.d)
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct Pitch {
    step: char,
    alter: i8,
    octave: i8,
    /// `!` forces the accidental, `?` shows it in parentheses.
    force: Option<bool>,
    /// `??`: the accidental is shown in square brackets (an editor's).
    bracket: bool,
    tie: bool,
    /// The tie is held over the notes that follow (`~~`): it lands on the part's next note of
    /// its pitch, not on its voice's next note.
    held: bool,
}

impl Pitch {
    fn key(&self) -> (char, i8, i8) {
        (self.step, self.alter, self.octave)
    }
    fn name(&self) -> String {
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
enum Kind {
    Pitches(Vec<Pitch>),
    Rest,
    /// A whole bar's rest (`R`).
    BarRest,
    /// Time that passes with nothing written (`s`).
    Space,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BeamMark {
    Begin,
    Continue,
    End,
    ForwardHook,
    BackwardHook,
}

#[derive(Debug, Clone, Default)]
struct Lyric {
    text: String,
    syllabic: &'static str,
    extend: bool,
    /// The verse's own language, where its line said one (`V lyrics2 lang=en:`).
    lang: Option<String>,
}

#[derive(Debug, Clone)]
struct NoteEv {
    kind: Kind,
    /// 1 whole, 2 half, 4 quarter, 8 eighth, ...
    base: u32,
    dots: u32,
    /// The tuplets it is in, outermost first: (actual, normal, first of the
    /// group, last of the group).
    tuplets: Vec<(u32, u32, bool, bool)>,
    /// Fingering, one number per pitch from the first written (or one for all).
    fingers: Vec<u8>,
    /// A tremolo's strokes and its type: `single` on one note, `start` and
    /// `stop` for the two notes of an alternating tremolo (each sounding
    /// half its printed value).
    tremolo: Option<(u8, &'static str)>,
    /// A glissando starts here, and one ends here.
    gliss_start: bool,
    gliss_stop: bool,
    /// The numbers of the glissando that ends here and of the one that starts here.
    gliss_nums: (u8, u8),
    /// Drawn on another staff of the part than its voice's (cross-staff).
    on_staff: Option<u8>,
    /// The octaves an ottava line over it moved its pitches by: it is printed that much lower
    /// (or higher) than it sounds.
    ottava: i8,
    /// Under a percussion clef: no pitch, a place on the staff (where a treble clef would put
    /// the pitch written).
    unpitched: bool,
    /// `Some(slashed)` for a grace note.
    grace: Option<bool>,
    /// A grace note after its note (a trill's closing notes, a Nachschlag): the share of that
    /// note's time it takes, in percent. 0 for one before its note.
    steal: u32,
    /// The notehead's shape when not the usual (`x`, `diamond`, ...), or `none` for a note
    /// with no head.
    notehead: Option<&'static str>,
    /// The head filled or hollow against its value (`-head:filled`, `-head:hollow`).
    head_fill: Option<bool>,
    /// Printed small (a cue note: `<type size="cue">`), the time it takes still its own.
    cue: bool,
    /// The share of its written value it lasts where that is not the whole of it (`/8*2/3`:
    /// an eighth that lasts two thirds of one, with no tuplet said).
    scale: Option<(u32, u32)>,
    /// A trill's wavy line: one starts here (after the trill sign), one that started on an
    /// earlier note ends here, or one is this note's own, from it to its end (`-trline`).
    wavy_start: bool,
    wavy_stop: bool,
    wavy_whole: bool,
    /// The numbers of the wavy line that starts here and of the one that ends here.
    wavy_nums: (u8, u8),
    /// A cue note: small and not played (`-cue:silent`, MusicXML's `<cue/>`).
    silent: bool,
    slur_starts: u32,
    slur_stops: u32,
    /// The slurs it starts and ends by name (`(2`, `)2`): each ends the slur of its name,
    /// whichever voice of the part that started in and whatever others are open.
    named_slur_starts: Vec<u8>,
    named_slur_stops: Vec<u8>,
    /// The numbers its slurs take, unique among the slurs open at once in
    /// the part (the reader pairs a part's slurs by number).
    slur_start_nums: Vec<u8>,
    slur_stop_nums: Vec<u8>,
    articulations: Vec<String>,
    dur: Q,
    onset: Q,
    /// The note continues a tie from the note before.
    tie_stop: Vec<(char, i8, i8)>,
    /// Those of `tie_stop` a tie held over other notes (`~~`) lands on: the note is a new one
    /// in its voice's line, and takes a lyric token.
    held_stop: Vec<(char, i8, i8)>,
    /// The pitches a grace note's tie lands on here. The note is still a new one (it takes its
    /// syllable and its accidental as any other): only the tie's end is written on it.
    grace_tie_stop: Vec<(char, i8, i8)>,
    lyrics: BTreeMap<u32, Lyric>,
    beams: Vec<BeamMark>,
    manual_beam: Option<u32>,
    stem: Option<&'static str>,
    accidentals: Vec<Option<(i8, bool)>>,
    line: usize,
}

#[derive(Debug, Clone)]
enum DirKind {
    Dynamic(String),
    /// A hairpin opens (`crescendo`, `diminuendo`) or closes (`stop`); its number among the
    /// hairpins open at once on its staff (1, unless written `\<2`).
    Wedge(&'static str, u8),
    Words {
        text: String,
        above: bool,
        /// A dashed line runs on from the words (`cresc. - - -`), with its number once given.
        dashes: Option<u8>,
    },
    /// The end of a line of dashes: its number, and whether it is above the staff.
    DashesStop(u8, bool),
    Clef(Clef),
    /// A key change inside the bar, on the staff it is written on: fifths and the mode ("" when
    /// not said).
    Key(i8, String),
    /// A chord symbol as printed (`Cm7`, `F#7b9`, `D/F#`, `N.C.`).
    Harmony(String),
    /// A rehearsal mark (`A`, `12`, `Verse`).
    Rehearsal(String),
    /// A tempo mark inside the bar (`\tempo:"Più mosso":4=96`).
    Tempo(String, Option<Bpm>),
    /// The damper pedal: `start`, `change` or `stop`; `discontinue` (its mark ends with no
    /// release sign) or `resume` (taken up again with no new press).
    Pedal(&'static str),
    /// An ottava line starts: the octaves the printed notes sound above
    /// (8va 1, 15ma 2) or below (8vb -1, 15mb -2) what is printed; 0 ends it.
    Octave(i8),
    /// An ottava line over the notes of its own voice alone (`\8va:voice`).
    OctaveVoice(i8),
    /// The end of an ottava line, with the line's size (8 or 15), once known.
    OctaveStop(u8),
    /// Figured bass, top figure first (`6`, `#`, `b7`, `4+`).
    Figures(Vec<String>),
}

#[derive(Debug, Clone)]
struct DirEv {
    kind: DirKind,
    at: Q,
}

#[derive(Debug, Clone)]
enum Item {
    Note(usize),
    Dir(DirEv),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Clef {
    sign: &'static str,
    line: u8,
    octave: i8,
}

/// The clefs by name: (name, sign, line, the octaves its 8 or 15 moves it).
const CLEFS: &[(&str, &str, u8, i8)] = &[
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

fn clef_named(name: &str) -> Result<Clef> {
    let Some(&(_, sign, line, octave)) = CLEFS.iter().find(|c| c.0 == name) else {
        let names: Vec<&str> = CLEFS
            .iter()
            .map(|c| c.0)
            .filter(|n| !matches!(*n, "G" | "F" | "tenorG"))
            .collect();
        bail!("unknown clef {name:?} ({})", names.join(", "));
    };
    Ok(Clef { sign, line, octave })
}

#[derive(Debug, Clone)]
struct Part {
    id: String,
    name: String,
    staves: u8,
    program: u8,
    sound: String,
    lang: Option<String>,
    /// Unpitched percussion (`drums`): MIDI channel 10, a percussion clef unless another is
    /// said.
    drums: bool,
    /// A transposing part (`in=bf3`: the note that sounds where c4 is written), as MusicXML's
    /// (diatonic, chromatic) steps from written to sounding.
    transpose: Option<(i32, i32)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Time {
    beats: u32,
    beat_type: u32,
    /// Printed as a sign, not as numbers: `common` (C) or `cut`; `none` where no time is
    /// printed and none kept (beats and beat type 0).
    symbol: Option<&'static str>,
    /// The groups of a time printed as a sum (`3+2/8`), 0 after the last; all 0 when plain.
    groups: [u8; 6],
}

impl Time {
    const fn plain(beats: u32, beat_type: u32, symbol: Option<&'static str>) -> Time {
        Time {
            beats,
            beat_type,
            symbol,
            groups: [0; 6],
        }
    }
    /// No time at all (`time none`): a bar holds what its voices hold.
    fn unmeasured(&self) -> bool {
        self.beat_type == 0
    }
    fn length(&self) -> Q {
        if self.unmeasured() {
            return Q::ZERO;
        }
        Q::new(4 * self.beats as i64, self.beat_type as i64)
    }
    /// The beats as printed: `3+2`, or the number.
    fn beats_text(&self) -> String {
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
    fn beam_group(&self) -> Q {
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
enum Scope {
    Part(String),
    Staff(String, u8),
}

impl Scope {
    fn part(&self) -> &str {
        match self {
            Scope::Part(p) | Scope::Staff(p, _) => p,
        }
    }
    fn covers(&self, part: &str, staff: u8) -> bool {
        match self {
            Scope::Part(p) => p == part,
            Scope::Staff(p, s) => p == part && *s == staff,
        }
    }
}

/// A key or a time as it holds staff by staff: the score's, unless a part or a staff has its
/// own.
#[derive(Debug, Clone)]
struct Held<T> {
    score: T,
    own: Vec<(Scope, T)>,
}

impl<T: Clone> Held<T> {
    fn new(score: T, own: &[(Scope, T)]) -> Self {
        let mut held = Held {
            score,
            own: Vec::new(),
        };
        held.take(None, own);
        held
    }
    /// A bar's lines: the score's first (every staff's: what a part had of its own ends
    /// there), then the parts' and the staves' own.
    fn take(&mut self, score: Option<&T>, own: &[(Scope, T)]) {
        if let Some(v) = score {
            self.score = v.clone();
            self.own.clear();
        }
        for (scope, v) in own {
            self.set(scope, v.clone());
        }
    }
    fn set(&mut self, scope: &Scope, v: T) {
        // a part's replaces what its staves had; a staff's is looked for before its part's
        self.own.retain(|(s, _)| match scope {
            Scope::Part(p) => s.part() != p,
            staff => s != staff,
        });
        self.own.push((scope.clone(), v));
    }
    fn of(&self, part: &str, staff: u8) -> &T {
        let staffs = |s: &Scope| matches!(s, Scope::Staff(..)) && s.covers(part, staff);
        let parts = |s: &Scope| matches!(s, Scope::Part(_)) && s.covers(part, staff);
        self.own
            .iter()
            .find(|(s, _)| staffs(s))
            .or_else(|| self.own.iter().find(|(s, _)| parts(s)))
            .map_or(&self.score, |(_, v)| v)
    }
}

/// What a bar states for each staff of a part (a key, a time): at the first bar what holds
/// there, later only what the bar's own lines say.
fn stated<T: Clone>(
    header: Option<&Held<T>>,
    score: Option<&T>,
    own: &[(Scope, T)],
    p: &Part,
) -> Vec<Option<T>> {
    let mut out: Vec<Option<T>> = (1..=p.staves)
        .map(|st| header.map(|h| h.of(&p.id, st).clone()))
        .collect();
    if let Some(v) = score {
        out.fill(Some(v.clone()));
    }
    for (scope, v) in own {
        for st in 1..=p.staves {
            if scope.covers(&p.id, st) {
                out[st as usize - 1] = Some(v.clone());
            }
        }
    }
    out
}

/// What [`stated`] found as MusicXML: one element for the part where its staves agree, else
/// one a staff, numbered.
fn per_staff<T: PartialEq>(vals: &[Option<T>], xml: impl Fn(&T, Option<u8>) -> String) -> String {
    if let Some(Some(first)) = vals.first() {
        if vals.iter().all(|v| v.as_ref() == Some(first)) {
            return xml(first, None);
        }
    }
    let mut out = String::new();
    for (i, v) in vals.iter().enumerate() {
        if let Some(v) = v {
            out.push_str(&xml(v, Some(i as u8 + 1)));
        }
    }
    out
}

/// `P` or `P.2` before a key or a time: the part or the staff it is the own of.
fn parse_scope(s: &str, doc: &Doc) -> Result<Scope> {
    if s.contains('/') {
        bail!("{s:?}: a key or a time is a part's (`P`) or a staff's (`P.2`), not a voice's");
    }
    let (part, staff, _) = parse_target(s, doc)?;
    Ok(if s.contains('.') {
        Scope::Staff(part, staff)
    } else {
        Scope::Part(part)
    })
}

/// Where a voice line writes: (part, staff, voice).
type VoiceKey = (String, u8, u8);
/// A drum's place on a percussion staff: the step and octave a treble clef gives it, and the
/// notehead where the place is that head's alone.
type DrumPlace = (char, i8, Option<&'static str>);
/// A verse of a voice: (part, staff, voice, verse).
type VerseKey = (String, u8, u8, u32);
/// A pitch as a tie matches it: (step, alter, octave).
type PitchKey = (char, i8, i8);
/// A mark or a note where it is written: the bar (its place among the bars), the voice, and
/// its place in the voice's line.
type MarkId = (usize, VoiceKey, usize);
/// What starts at one mark or note and ends at another (a slur, a hairpin, a line).
type Span = (MarkId, MarkId);
/// A bar's line of words: its tokens and its line in the text.
type LyricLine = (Vec<String>, usize);
/// Per verse: the note with the last syllable, and whether it goes on.
type LyricState = BTreeMap<VerseKey, (Option<usize>, bool)>;

#[derive(Debug, Clone, Default)]
struct Bar {
    number: i64,
    line: usize,
    pickup: bool,
    short: bool,
    /// A bar of no fixed length (a cadenza): its voices need not fill the time.
    free: bool,
    new_system: bool,
    new_page: bool,
    key: Option<(i8, String)>,
    time: Option<Time>,
    /// The keys and times of a part's or a staff's own (`key P -3 major`, `time P.2 6/8`).
    own_keys: Vec<(Scope, (i8, String))>,
    own_times: Vec<(Scope, Time)>,
    clefs: Vec<(String, u8, Clef)>,
    tempo: Option<Tempo>,
    left: Option<&'static str>,
    right: Option<&'static str>,
    /// The jumps marked on the bar, in the order written (`jump ...`).
    jumps: Vec<Jump>,
    /// The ending (volta) the bar is in, as its numbers (`ending 1`, `ending 1,2`).
    ending: Option<String>,
    voices: BTreeMap<VoiceKey, Vec<Item>>,
    /// (part, staff, voice, verse) -> (tokens, line)
    lyrics: BTreeMap<VerseKey, LyricLine>,
    /// The languages lyrics lines name here: (part, verse, language).
    lyric_langs: Vec<(String, u32, String)>,
}

/// A jump mark (`jump NAME` in a bar): where the music goes on a later pass.
/// Written as MusicXML's sign or words with its `<sound>` playback hint,
/// which a player follows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Jump {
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
    fn named(w: &str) -> Option<Jump> {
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
    fn at_start(self) -> bool {
        matches!(self, Jump::Segno | Jump::Coda)
    }

    fn xml(self) -> String {
        let (mark, sound) = match self {
            Jump::Segno => ("<segno/>".to_owned(), "segno=\"s1\""),
            Jump::Coda => ("<coda/>".to_owned(), "coda=\"c1\""),
            Jump::ToCoda => ("<words>To Coda</words>".to_owned(), "tocoda=\"c1\""),
            Jump::Fine => ("<words>Fine</words>".to_owned(), "fine=\"yes\""),
            Jump::DalSegno(al) => (format!("<words>D.S.{al}</words>"), "dalsegno=\"s1\""),
            Jump::DaCapo(al) => (format!("<words>D.C.{al}</words>"), "dacapo=\"yes\""),
        };
        format!(
            "      <direction placement=\"above\"><direction-type>{mark}</direction-type><sound {sound}/></direction>\n"
        )
    }
}

/// What the compiler made, with what is worth saying about it.
pub struct Compiled {
    pub musicxml: String,
    pub bars: usize,
    pub notes: usize,
    pub syllables: usize,
    pub warnings: Vec<String>,
}

#[derive(Default, Clone)]
struct Doc {
    meta: Vec<(String, String)>,
    parts: Vec<Part>,
    key: (i8, String),
    time: Option<Time>,
    own_keys: Vec<(Scope, (i8, String))>,
    own_times: Vec<(Scope, Time)>,
    clefs: Vec<(String, u8, Clef)>,
    /// What a `staff` line says of a staff: (part, staff, its lines, its strings' tuning from
    /// the lowest line up).
    staff_details: Vec<(String, u8, Option<u8>, Vec<Pitch>)>,
    /// The drums of a percussion staff's places (`drum D f4 36 "Bass Drum"`, `drum D g5:x 42
    /// "Hi-hat"`): (part, the place as the pitch a treble clef gives it and the head if the
    /// drum is that head's alone, the MIDI note, the name).
    drums: Vec<(String, DrumPlace, u8, String)>,
    tempo: Option<Tempo>,
    bars: Vec<Bar>,
    notes: Vec<NoteEv>,
    /// The numbers of the ottava lines' marks where not 1 ([`number_spans`]).
    octave_numbers: BTreeMap<MarkId, u8>,
}

impl Doc {
    fn meta(&self, k: &str) -> Option<&str> {
        self.meta
            .iter()
            .find(|(a, _)| a == k)
            .map(|(_, v)| v.as_str())
    }
    fn part(&self, id: &str) -> Option<&Part> {
        self.parts.iter().find(|p| p.id == id)
    }
}

const META_KEYS: &[&str] = &[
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

/// Compile `.fmn` text to MusicXML.
pub fn compile(text: &str) -> Result<Compiled> {
    let made = compile_text(text);
    #[cfg(feature = "keep")]
    keep::compiled(text, &made);
    made
}

fn compile_text(text: &str) -> Result<Compiled> {
    let mut doc = Doc {
        key: (0, "major".into()),
        ..Doc::default()
    };
    parse(text, &mut doc)?;
    let mut warnings = Vec::new();
    check_and_place(&mut doc, &mut warnings)?;
    let musicxml = write(&doc)?;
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

fn quoted(s: &str) -> Result<(String, &str)> {
    let s = s.trim_start();
    let rest = s
        .strip_prefix('"')
        .ok_or_else(|| anyhow!("expected a quoted name, found {s:?}"))?;
    let end = rest.find('"').ok_or_else(|| anyhow!("unclosed quote"))?;
    Ok((rest[..end].to_owned(), &rest[end + 1..]))
}

/// A tempo's number: the beat's note and its count a minute as written, the same in quarter
/// notes a minute, and whether the number is printed (`4=72!`) or ours, for playing only.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Bpm {
    base: u32,
    dotted: bool,
    per: f64,
    quarters: f64,
    shown: bool,
}

/// A tempo mark: its words as printed, and its number.
type Tempo = (String, Option<Bpm>);

/// `4=72` or `4.=60`: the beat's note and its count a minute; `4=72!` where the score prints
/// the number.
fn parse_bpm(s: &str) -> Result<Bpm> {
    let (unit, n) = s
        .split_once('=')
        .ok_or_else(|| anyhow!("tempo {s:?} is not like 4=72"))?;
    let dotted = unit.ends_with('.');
    let base: u32 = unit.trim_end_matches('.').parse()?;
    let shown = n.ends_with('!');
    let per: f64 = n.trim_end_matches('!').parse()?;
    if shown && ![1, 2, 4, 8, 16, 32, 64].contains(&base) {
        bail!("tempo {s:?}: a printed beat is a note, 1 2 4 8 16 32 or 64");
    }
    // the count in quarter notes a minute, for <sound tempo>
    let quarters = 4.0 / base as f64 * if dotted { 1.5 } else { 1.0 };
    Ok(Bpm {
        base,
        dotted,
        per,
        quarters: per * quarters,
        shown,
    })
}

/// A tempo mark as MusicXML: its words, the metronome mark where the number is printed, then
/// `tail` (the voice and staff it is on) and the tempo to play at.
fn tempo_xml(words: &str, bpm: Option<Bpm>, tail: &str) -> String {
    let shown = bpm.filter(|b| b.shown);
    let mut marks = String::new();
    if !(words.is_empty() && shown.is_some()) {
        let _ = write!(
            marks,
            "<direction-type><words font-weight=\"bold\">{}</words></direction-type>",
            esc(words)
        );
    }
    if let Some(b) = shown {
        let _ = write!(
            marks,
            "<direction-type><metronome><beat-unit>{}</beat-unit>{}<per-minute>{}</per-minute></metronome></direction-type>",
            type_name(b.base),
            if b.dotted { "<beat-unit-dot/>" } else { "" },
            trim_float(b.per)
        );
    }
    let sound = bpm
        .map(|b| format!("<sound tempo=\"{}\"/>", trim_float(b.quarters)))
        .unwrap_or_default();
    format!("      <direction placement=\"above\">{marks}{tail}{sound}</direction>\n")
}

fn parse_tempo(rest: &str) -> Result<Tempo> {
    let (words, after) = quoted(rest)?;
    let after = after.trim();
    let bpm = if after.is_empty() {
        None
    } else {
        Some(parse_bpm(after)?)
    };
    Ok((words, bpm))
}

/// `V`, `P.2`, `P.1/2` -> (part, staff, voice)
fn parse_target(s: &str, doc: &Doc) -> Result<VoiceKey> {
    let (head, voice) = match s.split_once('/') {
        Some((h, v)) => (h, v.parse::<u8>().context("voice number")?),
        None => (s, 1),
    };
    let (id, staff) = match head.split_once('.') {
        Some((p, st)) => (p, st.parse::<u8>().context("staff number")?),
        None => (head, 1),
    };
    let part = doc
        .part(id)
        .ok_or_else(|| anyhow!("no part {id:?} (declare it with `part {id} \"Name\" ...`)"))?;
    if staff == 0 || staff > part.staves {
        bail!("part {id} has {} staff(s), not staff {staff}", part.staves);
    }
    if voice == 0 || voice > 4 {
        bail!("voices are numbered 1 to 4 on a staff");
    }
    Ok((id.to_owned(), staff, voice))
}

fn parse(text: &str, doc: &mut Doc) -> Result<()> {
    let mut bar: Option<Bar> = None;
    for (i, raw) in text.lines().enumerate() {
        let ln = i + 1;
        let line = strip_comment(raw);
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let r = parse_line(line, ln, doc, &mut bar);
        r.with_context(|| format!("line {ln}: {}", raw.trim()))?;
    }
    if let Some(b) = bar.take() {
        doc.bars.push(b);
    }
    if doc.bars.is_empty() {
        bail!("no bars");
    }
    Ok(())
}

/// `#` starts a comment at the line's start or after a space, except inside
/// quotes; inside a word it is a sharp (`\chord:F#7`, `\fig:#6`).
fn strip_comment(s: &str) -> &str {
    let mut quoted = false;
    let mut prev = ' ';
    for (i, c) in s.char_indices() {
        match c {
            '"' => quoted = !quoted,
            '#' if !quoted && prev.is_whitespace() => return &s[..i],
            _ => {}
        }
        prev = c;
    }
    s
}

fn parse_line(line: &str, ln: usize, doc: &mut Doc, bar: &mut Option<Bar>) -> Result<()> {
    let (word, rest) = match line.find(char::is_whitespace) {
        Some(i) => (&line[..i], line[i..].trim()),
        None => (line, ""),
    };
    // metadata: `title: ...` before the first part
    if let Some(k) = word.strip_suffix(':') {
        if META_KEYS.contains(&k) {
            if bar.is_some() || !doc.parts.is_empty() {
                bail!("metadata ({k}:) goes before the parts");
            }
            doc.meta.push((k.to_owned(), rest.to_owned()));
            return Ok(());
        }
    }
    match word {
        "part" => {
            if bar.is_some() {
                bail!("parts are declared before the first bar");
            }
            let mut it = rest.splitn(2, char::is_whitespace);
            let id = it.next().unwrap_or("").to_owned();
            if id.is_empty() || id.contains(['.', '/', ':']) {
                bail!("a part's id is a short name with no . / or :");
            }
            let (name, after) = quoted(it.next().unwrap_or(""))?;
            let mut part = Part {
                id,
                name,
                staves: 1,
                program: 1,
                sound: "keyboard.piano".into(),
                lang: None,
                drums: false,
                transpose: None,
            };
            for opt in after.split_whitespace() {
                match opt.split_once('=') {
                    None if opt == "voice" => {
                        part.program = 54;
                        part.sound = "voice.vocals".into();
                    }
                    None if opt == "piano" => {
                        part.program = 1;
                        part.sound = "keyboard.piano".into();
                        part.staves = 2;
                    }
                    Some(("staves", n)) => part.staves = n.parse()?,
                    Some(("program", n)) => part.program = n.parse()?,
                    Some(("sound", s)) => part.sound = s.to_owned(),
                    Some(("lang", l)) => part.lang = Some(l.to_owned()),
                    None if opt == "drums" => {
                        part.sound = "drum.group.set".into();
                        part.drums = true;
                    }
                    // a transposing part, by the note that sounds where c4 is written
                    Some(("in", p)) => {
                        let p = parse_pitch(p).context("in= takes the note that sounds for a written c4, like in=bf3")?;
                        let letter = "CDEFGAB".find(p.step).unwrap_or(0) as i32;
                        let semis = [0, 2, 4, 5, 7, 9, 11][letter as usize];
                        part.transpose = Some((
                            letter + 7 * (p.octave as i32 - 4),
                            semis + p.alter as i32 + 12 * (p.octave as i32 - 4),
                        ));
                    }
                    _ => bail!("unknown part option {opt:?} (voice, piano, drums, staves=, program=, sound=, lang=, in=)"),
                }
            }
            if doc.part(&part.id).is_some() {
                bail!("part {} declared twice", part.id);
            }
            doc.parts.push(part);
        }
        "bar" => {
            if doc.parts.is_empty() {
                bail!("declare the parts before the first bar");
            }
            if let Some(b) = bar.take() {
                doc.bars.push(b);
            }
            let mut words = rest.split_whitespace();
            let number: i64 = words
                .next()
                .ok_or_else(|| anyhow!("bar needs its number"))?
                .parse()
                .context("bar number")?;
            let mut b = Bar {
                number,
                line: ln,
                ..Bar::default()
            };
            for w in words {
                match w {
                    "pickup" => b.pickup = true,
                    "short" => b.short = true,
                    "free" => b.free = true,
                    "system" => b.new_system = true,
                    "page" => b.new_page = true,
                    _ => bail!("unknown bar option {w:?} (pickup, short, free, system, page)"),
                }
            }
            let expected = doc.bars.last().map(|p| p.number + 1);
            if let Some(e) = expected {
                if number != e {
                    bail!("bar {number} follows bar {}: expected bar {e}", e - 1);
                }
            } else if number != 0 && number != 1 {
                bail!("the first bar is 1 (or 0 for a pickup)");
            }
            *bar = Some(b);
        }
        "key" => {
            // `key P -3 major`, `key P.2 0 major`: a part's own, a staff's own
            let (scope, rest) = own_scope(rest, doc)?;
            let mut w = rest.split_whitespace();
            let fifths: i8 = w
                .next()
                .ok_or_else(|| anyhow!("key needs its fifths, e.g. `key -2 major`"))?
                .parse()
                .context("key fifths (-7 to 7: flats negative)")?;
            if !(-7..=7).contains(&fifths) {
                bail!("key fifths run from -7 to 7");
            }
            let mode = w.next().unwrap_or("major").to_owned();
            if mode != "major" && mode != "minor" {
                bail!("mode is major or minor");
            }
            match (scope, bar) {
                (None, Some(b)) => b.key = Some((fifths, mode)),
                (None, None) => doc.key = (fifths, mode),
                (Some(s), Some(b)) => b.own_keys.push((s, (fifths, mode))),
                (Some(s), None) => doc.own_keys.push((s, (fifths, mode))),
            }
        }
        "time" => {
            // `time P 6/8`, `time P.2 6/8`: a part's own, a staff's own
            let (scope, rest) = own_scope(rest, doc)?;
            let t = match rest.trim() {
                // the signs: C is 4/4, the cut C 2/2
                "common" => Time::plain(4, 4, Some("common")),
                "cut" => Time::plain(2, 2, Some("cut")),
                // no time printed, and none kept: every bar holds what it holds
                "none" => Time::plain(0, 0, Some("none")),
                _ => {
                    let (a, b2) = rest
                        .split_once('/')
                        .ok_or_else(|| anyhow!("time is like 2/4 (or `common`, `cut`, `none`)"))?;
                    let mut t = Time::plain(0, b2.trim().parse()?, None);
                    match a.split_once('+') {
                        // printed as a sum: 3+2/8
                        Some(_) => {
                            let groups: Vec<u8> = a
                                .split('+')
                                .map(|g| g.trim().parse::<u8>())
                                .collect::<Result<_, _>>()
                                .map_err(|_| anyhow!("time is like 2/4 or 3+2/8"))?;
                            if groups.len() > 6 || groups.contains(&0) {
                                bail!("a time's sum has six numbers at most, each above 0");
                            }
                            t.groups[..groups.len()].copy_from_slice(&groups);
                            t.beats = groups.iter().map(|g| *g as u32).sum();
                        }
                        None => t.beats = a.trim().parse()?,
                    }
                    if (scope.is_some() || t.groups[0] > 0) && (t.beats == 0 || t.beat_type == 0) {
                        bail!("time is like 2/4");
                    }
                    t
                }
            };
            match (scope, bar) {
                (None, Some(b)) => b.time = Some(t),
                (None, None) => doc.time = Some(t),
                (Some(s), Some(b)) => b.own_times.push((s, t)),
                (Some(s), None) => doc.own_times.push((s, t)),
            }
        }
        "clef" => {
            let mut w = rest.split_whitespace();
            let target = w
                .next()
                .ok_or_else(|| anyhow!("clef needs a staff, e.g. `clef P.2 bass`"))?;
            let (part, staff, _) = parse_target(target, doc)?;
            let clef = clef_named(w.next().ok_or_else(|| anyhow!("clef needs its name"))?)?;
            match bar {
                Some(b) => b.clefs.push((part, staff, clef)),
                None => doc.clefs.push((part, staff, clef)),
            }
        }
        "drum" => {
            // `drum D f4 36 "Bass Drum"`: the drum a place of the part's percussion staves is
            if bar.is_some() {
                bail!("a part's drums are said before the first bar");
            }
            let mut w = rest.splitn(4, char::is_whitespace);
            let usage =
                "drum is a part, a place, its MIDI note and its name: `drum D f4 36 \"Bass Drum\"`";
            let part = w
                .next()
                .filter(|p| !p.is_empty())
                .ok_or_else(|| anyhow!(usage))?;
            if doc.part(part).is_none() {
                bail!("no part {part:?}");
            }
            // (`g5:x`: the notes with that head there)
            let place = w.next().ok_or_else(|| anyhow!(usage))?;
            let (place, head) = match place.split_once(':') {
                Some((p, h)) => (p, Some(head_named(h).ok_or_else(|| {
                    anyhow!("unknown notehead {h:?} (x diamond triangle slash square cross circlex)")
                })?)),
                None => (place, None),
            };
            let place = parse_pitch(place)?;
            let midi: u8 = w
                .next()
                .and_then(|m| m.parse().ok())
                .filter(|m| *m < 128)
                .ok_or_else(|| anyhow!(usage))?;
            let name = match w.next().map(str::trim).filter(|n| !n.is_empty()) {
                Some(n) => quoted(n)?.0,
                None => format!("Drum {midi}"),
            };
            let at = (place.step, place.octave, head);
            if doc.drums.iter().any(|d| d.0 == part && d.1 == at) {
                bail!("two drums on {} in part {part}", place.name());
            }
            doc.drums.push((part.to_owned(), at, midi, name));
        }
        "staff" => {
            // `staff D.1 lines=1`, `staff G.1 tuning=e2,a2,d3,g3,b3,e4`
            if bar.is_some() {
                bail!("a staff's lines and tuning are said before the first bar");
            }
            let mut w = rest.split_whitespace();
            let target = w
                .next()
                .ok_or_else(|| anyhow!("staff needs a staff, e.g. `staff D.1 lines=1`"))?;
            let (part, staff, _) = parse_target(target, doc)?;
            let (mut lines, mut tuning) = (None, Vec::new());
            for opt in w {
                match opt.split_once('=') {
                    Some(("lines", n)) => lines = Some(n.parse::<u8>().context("lines=")?),
                    Some(("tuning", t)) => {
                        tuning = t.split(',').map(parse_pitch).collect::<Result<_>>()?;
                    }
                    _ => bail!("unknown staff option {opt:?} (lines=, tuning=)"),
                }
            }
            if lines.is_none() && tuning.is_empty() {
                bail!("staff says its lines (lines=1) or its strings (tuning=e2,a2,d3,g3,b3,e4)");
            }
            doc.staff_details.push((part, staff, lines, tuning));
        }
        "tempo" => {
            let t = parse_tempo(rest)?;
            match bar {
                Some(b) => b.tempo = Some(t),
                None => doc.tempo = Some(t),
            }
        }
        "jump" => {
            let b = bar
                .as_mut()
                .ok_or_else(|| anyhow!("jump goes inside a bar"))?;
            for w in rest.split_whitespace() {
                let j = Jump::named(w).ok_or_else(|| {
                    anyhow!(
                        "unknown jump {w:?} (segno, coda, to-coda, fine, ds, ds-al-coda, \
                         ds-al-fine, dc, dc-al-coda, dc-al-fine)"
                    )
                })?;
                b.jumps.push(j);
            }
        }
        "ending" => {
            let b = bar
                .as_mut()
                .ok_or_else(|| anyhow!("ending goes inside a bar"))?;
            let nums: Vec<u32> = rest
                .split(',')
                .map(|n| n.trim().parse::<u32>())
                .collect::<Result<_, _>>()
                .map_err(|_| anyhow!("ending is its numbers, e.g. `ending 1` or `ending 1,2`"))?;
            if nums.contains(&0) {
                bail!("ending numbers start at 1");
            }
            b.ending = Some(
                nums.iter()
                    .map(u32::to_string)
                    .collect::<Vec<_>>()
                    .join(", "),
            );
        }
        "barline" => {
            let b = bar
                .as_mut()
                .ok_or_else(|| anyhow!("barline goes inside a bar"))?;
            for w in rest.split_whitespace() {
                match w {
                    "final" => b.right = Some("final"),
                    "double" => b.right = Some("double"),
                    "repeat-end" => b.right = Some("repeat-end"),
                    "repeat-start" => b.left = Some("repeat-start"),
                    _ => bail!("unknown barline {w:?} (final, double, repeat-start, repeat-end)"),
                }
            }
        }
        _ => {
            // `TARGET: tokens` or `TARGET lyrics[N]: tokens`
            let colon = line
                .find(':')
                .ok_or_else(|| anyhow!("unknown line (a voice line is `V: ...`)"))?;
            let head = line[..colon].trim();
            let body = line[colon + 1..].trim();
            let b = bar
                .as_mut()
                .ok_or_else(|| anyhow!("music goes inside a bar (`bar 1`)"))?;
            if let Some((target, verse)) = head.split_once(char::is_whitespace) {
                // `lyrics2`, then what the line says of itself: `lang=en`
                let mut words = verse.split_whitespace();
                let verse = words.next().unwrap_or("");
                let n: u32 = match verse.strip_prefix("lyrics") {
                    Some("") => 1,
                    Some(n) => n.parse().context("verse number after lyrics")?,
                    None => bail!("expected `{target} lyrics:` or `{target} lyrics2:`"),
                };
                let (part, staff, voice) = parse_target(target, doc)?;
                for w in words {
                    match w.split_once('=') {
                        Some(("lang", l)) if !l.is_empty() => {
                            b.lyric_langs.push((part.clone(), n, l.to_owned()));
                        }
                        _ => bail!("unknown lyrics option {w:?} (lang=en)"),
                    }
                }
                let tokens = lyric_tokens(body);
                if b.lyrics
                    .insert((part, staff, voice, n), (tokens, ln))
                    .is_some()
                {
                    bail!("two lyrics lines for {target} verse {n} in one bar");
                }
            } else {
                let key = parse_target(head, doc)?;
                if b.voices.contains_key(&key) {
                    bail!("two lines for {head} in one bar");
                }
                let items = parse_music(body, ln, &mut doc.notes)?;
                b.voices.insert(key, items);
            }
        }
    }
    Ok(())
}

/// The part or staff a `key` or `time` line names before its value, if it names one (a first
/// word that starts with a letter): `P -3 major`, `P.2 6/8`.
fn own_scope<'a>(rest: &'a str, doc: &Doc) -> Result<(Option<Scope>, &'a str)> {
    let first = rest.split_whitespace().next().unwrap_or("");
    if !first.starts_with(|c: char| c.is_alphabetic()) {
        return Ok((None, rest));
    }
    // (a mode with no fifths before it is no part's name: the old words for that)
    if doc.part(first.split('.').next().unwrap_or("")).is_none()
        && matches!(first, "major" | "minor" | "common" | "cut" | "none")
    {
        return Ok((None, rest));
    }
    Ok((
        Some(parse_scope(first, doc)?),
        rest[first.len()..].trim_start(),
    ))
}

fn lex(body: &str) -> Result<Vec<String>> {
    let mut out = Vec::new();
    let chars: Vec<char> = body.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i].is_whitespace() {
            i += 1;
            continue;
        }
        let start = i;
        let mut depth = 0;
        let mut quoted = false;
        while i < chars.len() {
            let c = chars[i];
            if c == '"' {
                quoted = !quoted;
            } else if !quoted && c == '<' && (i == start || chars[i - 1] == ':') {
                depth += 1;
            } else if !quoted && c == '>' && depth > 0 && !(i > 0 && chars[i - 1] == '-') {
                depth -= 1;
            } else if !quoted && depth == 0 && c.is_whitespace() {
                break;
            }
            i += 1;
        }
        if quoted {
            bail!("unclosed quote");
        }
        out.push(chars[start..i].iter().collect());
    }
    Ok(out)
}

fn parse_pitch(s: &str) -> Result<Pitch> {
    let mut cs = s.chars().peekable();
    let step = cs
        .next()
        .filter(|c| ('a'..='g').contains(c))
        .ok_or_else(|| anyhow!("{s:?} is not a pitch (a pitch is like bf4, fs5, c4)"))?;
    let mut alter = 0i8;
    while let Some(&c) = cs.peek() {
        match c {
            's' => alter += 1,
            'f' => alter -= 1,
            'n' => {}
            _ => break,
        }
        cs.next();
    }
    let mut digits = String::new();
    while let Some(&c) = cs.peek() {
        if c.is_ascii_digit() {
            digits.push(c);
            cs.next();
        } else {
            break;
        }
    }
    if digits.is_empty() {
        bail!("{s:?} has no octave (c4 is middle C)");
    }
    let mut force = None;
    let mut bracket = false;
    let mut tie = false;
    let mut held = false;
    for c in cs {
        match c {
            '!' => force = Some(false),
            // (`??`: in square brackets)
            '?' if force == Some(true) && !bracket => bracket = true,
            '?' if force == Some(true) => bail!("{s:?}: `?` is parentheses, `??` square brackets"),
            '?' => force = Some(true),
            // (`~~`: the tie is held over the notes that follow)
            '~' if tie => held = true,
            '~' => tie = true,
            _ => bail!("{s:?}: unexpected {c:?} after the pitch"),
        }
    }
    Ok(Pitch {
        step: step.to_ascii_uppercase(),
        alter,
        octave: digits.parse()?,
        force,
        bracket,
        tie,
        held,
    })
}

/// The dynamics MusicXML has an element for; any other is written as `<other-dynamics>`.
const DYNAMICS: &[&str] = &[
    "pppppp", "ppppp", "pppp", "ppp", "pp", "p", "mp", "mf", "f", "ff", "fff", "ffff", "fffff",
    "ffffff", "sf", "sfz", "sfp", "fp", "fz", "rfz", "rf", "sffz", "pf", "sfpp", "sfzp", "n",
];

/// A dynamic is any run of the letters dynamics are printed in.
fn is_dynamic(d: &str) -> bool {
    !d.is_empty() && d.chars().all(|c| "pmfszrn".contains(c))
}

/// A notehead's shape by its name (`-head:x`), as MusicXML calls it.
fn head_named(w: &str) -> Option<&'static str> {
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
const MARKS: &[(&str, &str)] = &[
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

const TECHNICAL: &[&str] = &[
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

const ARTICULATIONS: &[&str] = &[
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

const ORNAMENTS: &[&str] = &[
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

/// Whether a note has its trill sign already.
fn has_trill(ev: &NoteEv) -> bool {
    ev.articulations.iter().any(|a| a == "trill-mark")
}

fn parse_music(body: &str, ln: usize, notes: &mut Vec<NoteEv>) -> Result<Vec<Item>> {
    let mut items = Vec::new();
    let mut base: Option<(u32, u32)> = None;
    // the share of that value the notes last, where one was written with it (`/8*2/3`)
    let mut base_scale: Option<(u32, u32)> = None;
    // the tuplets open, outermost first: (actual, normal, the next note is
    // its first, its last note so far, whether it holds anything yet)
    let mut tuplets: Vec<(u32, u32, bool, Option<usize>, bool)> = Vec::new();
    // an alternating tremolo waiting for its second note
    let mut trem_open: Option<u8> = None;
    // the line's last note that takes time, and the after-grace notes written since it
    let mut after_of: Option<(usize, Vec<usize>)> = None;
    let mut beam_group = 0u32;
    let mut in_manual: Option<u32> = None;
    for tok in lex(body)? {
        let t = tok.as_str();
        // tuplets: `3:2{` ... `}`, one inside another as printed
        if let Some(r) = t.strip_suffix('{') {
            let (a, n) = r
                .split_once(':')
                .ok_or_else(|| anyhow!("a tuplet opens like 3:2{{"))?;
            let (a, n): (u32, u32) = (a.parse()?, n.parse()?);
            if a == 0 || n == 0 {
                bail!("a tuplet's numbers are above 0 ({t})");
            }
            tuplets.push((a, n, true, None, false));
            continue;
        }
        if t == "}" {
            let (_, _, _, last, holds) = tuplets
                .pop()
                .ok_or_else(|| anyhow!("`}}` with no tuplet open"))?;
            if !holds {
                bail!("an empty tuplet");
            }
            // (one of grace notes alone has no bracket to end)
            if let Some(last) = last {
                let level = tuplets.len();
                notes[last].tuplets[level].3 = true;
            }
            continue;
        }
        if let Some(d) = t.strip_prefix('\\') {
            let text_of = |v: &str| -> Result<String> {
                if v.starts_with('"') {
                    let (text, rest) = quoted(v)?;
                    if !rest.is_empty() {
                        bail!("text after the closing quote of {t}");
                    }
                    Ok(text)
                } else if v.is_empty() {
                    bail!("{t} needs its text")
                } else {
                    Ok(v.to_owned())
                }
            };
            let kind = match d {
                "<" => DirKind::Wedge("crescendo", 1),
                ">" => DirKind::Wedge("diminuendo", 1),
                "!" => DirKind::Wedge("stop", 1),
                // a hairpin beside another on its staff: `\<2 ... \!2`
                "<2" | "<3" | "<4" => DirKind::Wedge("crescendo", d.as_bytes()[1] - b'0'),
                ">2" | ">3" | ">4" => DirKind::Wedge("diminuendo", d.as_bytes()[1] - b'0'),
                "!2" | "!3" | "!4" => DirKind::Wedge("stop", d.as_bytes()[1] - b'0'),
                "--" => DirKind::DashesStop(0, false),
                "ped" => DirKind::Pedal("start"),
                "ped^" => DirKind::Pedal("change"),
                "ped*" => DirKind::Pedal("stop"),
                "ped:discontinue" => DirKind::Pedal("discontinue"),
                "ped:resume" => DirKind::Pedal("resume"),
                "8va" => DirKind::Octave(1),
                "15ma" => DirKind::Octave(2),
                "8vb" => DirKind::Octave(-1),
                "15mb" => DirKind::Octave(-2),
                "loco" => DirKind::Octave(0),
                "8va:voice" => DirKind::OctaveVoice(1),
                "15ma:voice" => DirKind::OctaveVoice(2),
                "8vb:voice" => DirKind::OctaveVoice(-1),
                "15mb:voice" => DirKind::OctaveVoice(-2),
                _ if is_dynamic(d) => DirKind::Dynamic(d.to_owned()),
                _ => {
                    if let Some(c) = d.strip_prefix("clef:") {
                        DirKind::Clef(clef_named(c)?)
                    } else if let Some(k) = d.strip_prefix("key:") {
                        // `\key:-3`, `\key:2:minor`
                        let (f, mode) = k.split_once(':').unwrap_or((k, ""));
                        let fifths: i8 = f
                            .parse()
                            .ok()
                            .filter(|f| (-7..=7).contains(f))
                            .ok_or_else(|| {
                                anyhow!("{t}: a key is its fifths, -7 to 7 (\\key:-3)")
                            })?;
                        if !matches!(mode, "" | "major" | "minor") {
                            bail!("{t}: mode is major or minor (\\key:-3:minor)");
                        }
                        DirKind::Key(fifths, mode.to_owned())
                    } else if let Some(c) = d.strip_prefix("chord:") {
                        let c = text_of(c)?;
                        harmony_xml(&c, None)?;
                        DirKind::Harmony(c)
                    } else if let Some(m) = d.strip_prefix("mark:") {
                        DirKind::Rehearsal(text_of(m)?)
                    } else if let Some(m) = d.strip_prefix("tempo:") {
                        // `\tempo:"Più mosso"`, `\tempo:"Più mosso":4=96`, `\tempo:4=96!`
                        let (words, bpm) = if m.starts_with('"') {
                            let (words, rest) = quoted(m)?;
                            (words, rest.strip_prefix(':'))
                        } else {
                            (String::new(), Some(m))
                        };
                        match bpm {
                            Some(b) => DirKind::Tempo(words, Some(parse_bpm(b)?)),
                            None => DirKind::Tempo(words, None),
                        }
                    } else if let Some(f) = d.strip_prefix("fig:") {
                        let figs: Vec<String> = f.split('/').map(str::to_owned).collect();
                        for g in &figs {
                            figure_xml(g)?;
                        }
                        DirKind::Figures(figs)
                    } else {
                        bail!(
                                "unknown mark \\{d} (dynamics like \\p, \\< \\> \\!, \\clef:bass, \
                             \\key:2, \\tempo:4=96, \\chord:Cm7, \\mark:A, \\ped \\ped^ \\ped* \\ped:discontinue \\ped:resume, \
                             \\8va \\8vb \\15ma \\15mb \\loco, \\8va:voice, \\--, \\fig:6/4)"
                            )
                    }
                }
            };
            items.push(Item::Dir(DirEv { kind, at: Q::ZERO }));
            continue;
        }
        if let Some(w) = t.strip_prefix('^').or_else(|| t.strip_prefix('_')) {
            if w.starts_with('"') {
                let (text, rest) = quoted(w)?;
                // `--` after the words: a line of dashes runs on from them, to `\--`
                if !rest.is_empty() && rest != "--" {
                    bail!("text after the closing quote of {t}");
                }
                items.push(Item::Dir(DirEv {
                    kind: DirKind::Words {
                        text,
                        above: t.starts_with('^'),
                        dashes: (rest == "--").then_some(0),
                    },
                    at: Q::ZERO,
                }));
                continue;
            }
        }
        let mut s = t;
        let mut grace = None;
        let mut after = false;
        if let Some(r) = s.strip_prefix("gsa:") {
            grace = Some(true);
            after = true;
            s = r;
        } else if let Some(r) = s.strip_prefix("ga:") {
            grace = Some(false);
            after = true;
            s = r;
        } else if let Some(r) = s.strip_prefix("gs:") {
            grace = Some(true);
            s = r;
        } else if let Some(r) = s.strip_prefix("g:") {
            grace = Some(false);
            s = r;
        }
        // the body: chord, rest or pitch, up to the duration's slash
        let (head, tail) = if s.starts_with('<') {
            let end = s.find('>').ok_or_else(|| anyhow!("unclosed chord {t}"))?;
            (&s[..=end], &s[end + 1..])
        } else {
            let end = s
                .find(['/', '(', ')', '-', '[', ']', '@'])
                .unwrap_or(s.len());
            // a pitch's own ! ? ~ stay with it; `~` after the duration is the note's
            (&s[..end], &s[end..])
        };
        let kind = if head.starts_with('<') {
            let inner = &head[1..head.len() - 1];
            let ps: Vec<Pitch> = inner
                .split_whitespace()
                .map(parse_pitch)
                .collect::<Result<_>>()?;
            if ps.len() < 2 {
                bail!("a chord {t} needs two pitches or more");
            }
            Kind::Pitches(ps)
        } else if head == "r" {
            Kind::Rest
        } else if head == "R" {
            Kind::BarRest
        } else if head == "s" {
            Kind::Space
        } else {
            Kind::Pitches(vec![parse_pitch(head)?])
        };
        // duration
        let mut rest = tail;
        let mut own: Option<(u32, u32)> = None;
        let mut own_scale: Option<(u32, u32)> = None;
        if let Some(r) = rest.strip_prefix('/') {
            let digits: String = r.chars().take_while(|c| c.is_ascii_digit()).collect();
            let after = &r[digits.len()..];
            let dots = after.chars().take_while(|&c| c == '.').count() as u32;
            let b: u32 = match digits.as_str() {
                "0" => BREVE,
                "00" => LONG,
                "000" => MAXIMA,
                d => d.parse().context("duration after /")?,
            };
            if ![1, 2, 4, 8, 16, 32, 64, 128, 256, BREVE, LONG, MAXIMA].contains(&b) {
                bail!(
                    "{t}: a duration is /1 /2 /4 /8 /16 /32 /64 /128 or /256, /0 (a double whole \
                     note), /00 (a long) or /000"
                );
            }
            own = Some((b, dots));
            rest = &after[dots as usize..];
            // `*2/3`, `*2`: the note lasts that share of the value written
            if let Some(r) = rest.strip_prefix('*') {
                let n: String = r.chars().take_while(|c| c.is_ascii_digit()).collect();
                let mut r = &r[n.len()..];
                let mut d = String::from("1");
                if let Some(q) = r.strip_prefix('/') {
                    d = q.chars().take_while(|c| c.is_ascii_digit()).collect();
                    r = &q[d.len()..];
                }
                let share = n.parse::<u32>().ok().zip(d.parse::<u32>().ok());
                let Some((n, d)) = share.filter(|&(n, d)| n > 0 && d > 0 && n != d) else {
                    bail!(
                        "{t}: after `*` comes the share of its value the note lasts, like /8*2/3 or /4*3/2"
                    );
                };
                if grace.is_some() || kind == Kind::BarRest {
                    bail!("{t}: only what takes its written time can last a share of it");
                }
                own_scale = Some((n, d));
                rest = r;
            }
        } else if grace.is_some() {
            bail!("{t}: a grace note gives its own duration (like g:d5/16)");
        } else if kind == Kind::BarRest {
            // R takes the bar's length later
        } else if base.is_none() {
            bail!("{t}: the line's first note needs its duration (like /8)");
        }
        // a grace note's value is its own and leaves the line's running one
        if grace.is_none() && own.is_some() {
            base = own;
            base_scale = own_scale;
        }
        // (the share goes with the value: it carries on with it, and a new value ends it)
        let scale = match (own, grace) {
            (Some(_), _) => own_scale,
            (None, None) if kind != Kind::BarRest => base_scale,
            _ => None,
        };
        let (b, dots) = own.or(base).unwrap_or((1, 0));
        let mut ev = NoteEv {
            kind,
            base: b,
            dots,
            tuplets: Vec::new(),
            fingers: Vec::new(),
            tremolo: None,
            gliss_start: false,
            gliss_stop: false,
            gliss_nums: (1, 1),
            on_staff: None,
            ottava: 0,
            unpitched: false,
            grace,
            steal: 0,
            notehead: None,
            head_fill: None,
            cue: false,
            scale,
            wavy_start: false,
            wavy_stop: false,
            wavy_whole: false,
            wavy_nums: (1, 1),
            silent: false,
            slur_starts: 0,
            slur_stops: 0,
            named_slur_starts: Vec::new(),
            named_slur_stops: Vec::new(),
            slur_start_nums: Vec::new(),
            slur_stop_nums: Vec::new(),
            articulations: Vec::new(),
            dur: Q::ZERO,
            onset: Q::ZERO,
            tie_stop: Vec::new(),
            grace_tie_stop: Vec::new(),
            held_stop: Vec::new(),
            lyrics: BTreeMap::new(),
            beams: Vec::new(),
            manual_beam: in_manual,
            stem: None,
            accidentals: Vec::new(),
            line: ln,
        };
        // suffixes
        let mut cs = rest;
        let mut ends_manual = false;
        while !cs.is_empty() {
            if let Some(r) = cs.strip_prefix('~') {
                // (`~~`: held over the notes that follow, to the part's next note of the pitch)
                let held = r.starts_with('~');
                if let Kind::Pitches(ps) = &mut ev.kind {
                    for p in ps {
                        p.tie = true;
                        p.held |= held;
                    }
                } else {
                    bail!("{t}: a rest cannot be tied");
                }
                cs = r.strip_prefix('~').unwrap_or(r);
            } else if let Some(r) = cs.strip_prefix('(') {
                // (`(2`: a slur with a name, ended by `)2`)
                match r.chars().next().and_then(|c| c.to_digit(10)) {
                    Some(0) => bail!("{t}: a slur's name is 1 to 9"),
                    Some(k) => {
                        ev.named_slur_starts.push(k as u8);
                        cs = &r[1..];
                    }
                    None => {
                        ev.slur_starts += 1;
                        cs = r;
                    }
                }
            } else if let Some(r) = cs.strip_prefix(')') {
                match r.chars().next().and_then(|c| c.to_digit(10)) {
                    Some(0) => bail!("{t}: a slur's name is 1 to 9"),
                    Some(k) => {
                        ev.named_slur_stops.push(k as u8);
                        cs = &r[1..];
                    }
                    None => {
                        ev.slur_stops += 1;
                        cs = r;
                    }
                }
            } else if let Some(r) = cs.strip_prefix('[') {
                if in_manual.is_some() {
                    bail!("{t}: a beam group is already open");
                }
                beam_group += 1;
                in_manual = Some(beam_group);
                ev.manual_beam = in_manual;
                cs = r;
            } else if let Some(r) = cs.strip_prefix(']') {
                if in_manual.is_none() {
                    bail!("{t}: `]` with no beam group open");
                }
                ends_manual = true;
                cs = r;
            } else if let Some(r) = cs.strip_prefix('@') {
                // drawn on another staff of the part: `@2`
                let d: String = r.chars().take_while(|c| c.is_ascii_digit()).collect();
                let st: u8 = d.parse().map_err(|_| {
                    anyhow!("{t}: `@` names the staff the note is drawn on, like @2")
                })?;
                if st == 0 {
                    bail!("{t}: staves count from 1");
                }
                ev.on_staff = Some(st);
                cs = &r[d.len()..];
            } else if let Some(r) = cs
                .strip_prefix("-f")
                .filter(|r| r.starts_with(|c: char| c.is_ascii_digit()))
            {
                // fingering: `-f3`, or one per chord note `-f135`
                let d: String = r.chars().take_while(|c| c.is_ascii_digit()).collect();
                ev.fingers = d.bytes().map(|b| b - b'0').collect();
                if ev.fingers.iter().any(|&f| !(1..=5).contains(&f)) {
                    bail!("{t}: fingers are 1 to 5");
                }
                let n = match &ev.kind {
                    Kind::Pitches(ps) => ps.len(),
                    _ => bail!("{t}: a rest has no fingering"),
                };
                if ev.fingers.len() != 1 && ev.fingers.len() != n {
                    bail!("{t}: one finger, or one for each of the chord's {n} notes");
                }
                cs = &r[d.len()..];
            } else if let Some(r) = cs.strip_prefix("-trem") {
                // tremolo strokes: `-trem3`, `-trem3=` with the next note
                let d: String = r.chars().take_while(|c| c.is_ascii_digit()).collect();
                let k: u8 = d
                    .parse()
                    .map_err(|_| anyhow!("{t}: a tremolo gives its strokes, like -trem3"))?;
                if !(1..=4).contains(&k) {
                    bail!("{t}: a tremolo has 1 to 4 strokes");
                }
                let r = &r[d.len()..];
                if let Some(r) = r.strip_prefix('=') {
                    ev.tremolo = Some((k, "start"));
                    cs = r;
                } else {
                    ev.tremolo = Some((k, "single"));
                    cs = r;
                }
                if !matches!(ev.kind, Kind::Pitches(_)) {
                    bail!("{t}: a rest has no tremolo");
                }
            } else if let Some(r) = cs.strip_prefix("-head:") {
                let w: String = r.chars().take_while(|c| c.is_ascii_alphabetic()).collect();
                // filled or hollow against its value, whatever its shape; else the shape
                match w.as_str() {
                    "filled" => ev.head_fill = Some(true),
                    "hollow" => ev.head_fill = Some(false),
                    _ => {
                        ev.notehead = Some(head_named(&w).ok_or_else(|| {
                            anyhow!(
                                "{t}: unknown notehead -head:{w} (x diamond triangle slash square cross circlex none, filled hollow)"
                            )
                        })?)
                    }
                }
                if !matches!(ev.kind, Kind::Pitches(_)) {
                    bail!("{t}: a rest has no notehead");
                }
                cs = &r[w.len()..];
            } else if let Some(r) = cs
                .strip_prefix("-cue")
                .filter(|r| !r.starts_with(|c: char| c.is_ascii_alphanumeric()))
            {
                // printed small, taking its time (a second verse's other rhythm, an ossia)
                if matches!(ev.kind, Kind::Space | Kind::BarRest) {
                    bail!("{t}: only a note or a rest is printed small");
                }
                // `-cue:silent`: a cue note, small and not played
                match r.strip_prefix(":silent") {
                    Some(r) => {
                        ev.silent = true;
                        cs = r;
                    }
                    None => {
                        ev.cue = true;
                        cs = r;
                    }
                }
            } else if let Some((w, r)) = ["-trline", "-trstart", "-trstop"]
                .iter()
                .find_map(|w| Some((*w, cs.strip_prefix(w)?)))
                .filter(|(_, r)| !r.starts_with(|c: char| c.is_ascii_alphabetic()))
            {
                // a trill with its wavy line: over this note alone (`-trline`), or from this
                // note (`-trstart`) to the end of a later one (`-trstop`)
                if !matches!(ev.kind, Kind::Pitches(_)) {
                    bail!("{t}: a trill's line starts and ends on a note");
                }
                match w {
                    "-trline" => ev.wavy_whole = true,
                    "-trstart" => ev.wavy_start = true,
                    _ => ev.wavy_stop = true,
                }
                if (ev.wavy_whole && ev.wavy_start) || (w != "-trstop" && has_trill(&ev)) {
                    bail!("{t}: one trill a note (-tr, -trline or -trstart)");
                }
                if w != "-trstop" {
                    ev.articulations.push("trill-mark".to_owned());
                }
                cs = r;
            } else if let Some(r) = cs.strip_prefix("-gliss") {
                ev.gliss_start = true;
                cs = r;
            } else if let Some(r) = cs
                .strip_prefix("-string")
                .filter(|r| r.starts_with(|c: char| c.is_ascii_digit()))
            {
                // the string a note is played on: `-string2`, or one per chord note `-string432`
                let d: String = r.chars().take_while(|c| c.is_ascii_digit()).collect();
                let n = match &ev.kind {
                    Kind::Pitches(ps) => ps.len(),
                    _ => bail!("{t}: a rest is on no string"),
                };
                if d.contains('0') || (d.len() != 1 && d.len() != n) {
                    bail!("{t}: one string (from 1), or one for each of the chord's {n} notes");
                }
                ev.articulations.push(format!("string:{d}"));
                cs = &r[d.len()..];
            } else if let Some(r) = cs
                .strip_prefix("-fret")
                .filter(|r| r.starts_with(|c: char| c.is_ascii_digit()))
            {
                // the fret: `-fret3`, a chord's low to high `-fret0,2,2`
                let d: String = r
                    .chars()
                    .take_while(|c| c.is_ascii_digit() || *c == ',')
                    .collect();
                let d = d.trim_end_matches(',');
                let n = match &ev.kind {
                    Kind::Pitches(ps) => ps.len(),
                    _ => bail!("{t}: a rest has no fret"),
                };
                let frets = d.split(',').count();
                if d.split(',').any(|f| f.parse::<u8>().is_err()) || (frets != 1 && frets != n) {
                    bail!("{t}: one fret, or one for each of the chord's {n} notes (-fret0,2,2)");
                }
                ev.articulations.push(format!("fret:{d}"));
                cs = &r[d.len()..];
            } else if let Some(r) = cs.strip_prefix('-') {
                let (name, len) = match r.chars().next() {
                    Some('.') => ("staccato", 1),
                    Some('>') => ("accent", 1),
                    Some('_') => ("tenuto", 1),
                    Some('^') => ("strong-accent", 1),
                    Some('\'') => ("staccatissimo", 1),
                    Some(c) if c.is_ascii_alphabetic() => {
                        let w: String = r.chars().take_while(|c| c.is_ascii_alphabetic()).collect();
                        // a turn with an accidental printed under it (its lower note) or over it (its upper)
                        let turn_mark = match w.as_str() {
                            "turnsharp" => Some("below:sharp"),
                            "turnflat" => Some("below:flat"),
                            "turnnatural" => Some("below:natural"),
                            "sharpturn" => Some("above:sharp"),
                            "flatturn" => Some("above:flat"),
                            "naturalturn" => Some("above:natural"),
                            _ => None,
                        };
                        if let Some(mark) = turn_mark {
                            ev.articulations.push(format!("accidental-mark:{mark}"));
                        }
                        // a harmonic is a note's; an artificial one a chord's: the stopped
                        // note, the one touched, and the one that sounds if printed
                        let pitches = match &ev.kind {
                            Kind::Pitches(ps) => ps.len(),
                            _ => 0,
                        };
                        if w == "harm" && pitches == 0 {
                            bail!("{t}: a rest has no harmonic");
                        }
                        if w == "lv" && pitches == 0 {
                            bail!("{t}: a rest does not ring on");
                        }
                        if w == "aharm" && !(2..=3).contains(&pitches) {
                            bail!(
                                "{t}: an artificial harmonic is a chord of the stopped note and the one touched (and the one that sounds)"
                            );
                        }
                        let n = match w.as_str() {
                            "fermata" => "fermata",
                            "fermatabelow" => "fermata:inverted:",
                            "shortfermata" => "fermata:upright:angled",
                            "longfermata" => "fermata:upright:square",
                            "tr" => "trill-mark",
                            "turn" => "turn",
                            _ if turn_mark.is_some() => "turn",
                            "mordent" => "mordent",
                            "prall" => "inverted-mordent",
                            "arp" => "arpeggiate",
                            "breath" => "breath-mark",
                            _ => match MARKS.iter().find(|m| m.0 == w) {
                                Some(m) => m.1,
                                None => bail!("{t}: unknown mark -{w} (-. -> -_ -^ -' -fermata -tr -turn -turnsharp -turnflat -turnnatural -sharpturn -flatturn -naturalturn -mordent -prall -arp -breath -upbow -downbow -harm -aharm -open -stopped -snap ...)"),
                            },
                        };
                        (n, w.len())
                    }
                    _ => bail!("{t}: `-` must be followed by a mark"),
                };
                if name == "trill-mark" && has_trill(&ev) {
                    bail!("{t}: one trill a note (-tr, -trline or -trstart)");
                }
                // one turn, however many accidentals it carries
                if !(name == "turn" && ev.articulations.iter().any(|a| a == "turn")) {
                    ev.articulations.push(name.to_owned());
                }
                cs = &r[len..];
            } else {
                bail!("{t}: cannot read {cs:?}");
            }
        }
        // a mark that could not be written is refused, not dropped: time with nothing written
        // carries none, and a rest none that is a note's alone
        match &ev.kind {
            Kind::Space
                if !ev.articulations.is_empty()
                    || ev.slur_starts + ev.slur_stops > 0
                    || !ev.named_slur_starts.is_empty()
                    || !ev.named_slur_stops.is_empty()
                    || ev.gliss_start =>
            {
                bail!("{t}: time with nothing written (`s`) carries no mark; a rest (`r`) can");
            }
            Kind::Rest | Kind::BarRest => {
                let of_notes = |a: &&String| TECHNICAL.contains(&a.as_str()) || *a == "arpeggiate";
                if let Some(a) = ev.articulations.iter().find(of_notes) {
                    bail!("{t}: a rest has no {a}");
                }
            }
            _ => {}
        }
        let idx = notes.len();
        if after {
            let Some((main, graces)) = after_of.as_mut() else {
                bail!("{t}: a grace note after its note (ga:) follows a note in its line");
            };
            if !matches!(ev.kind, Kind::Pitches(_)) {
                bail!("{t}: a grace note is a note, not a rest");
            }
            graces.push(idx);
            let main_len = written(notes[*main].base, notes[*main].dots);
            let mut taken = written(ev.base, ev.dots);
            for &g in graces.iter().filter(|&&g| g != idx) {
                taken = taken.add(written(notes[g].base, notes[g].dots));
            }
            // (a share of the note: at most half of it)
            let pct = (taken.n * 100 * main_len.d) / (taken.d * main_len.n).max(1);
            ev.steal = pct.clamp(1, 50) as u32;
            for &g in graces.iter().filter(|&&g| g != idx) {
                notes[g].steal = ev.steal;
            }
        } else if ev.grace.is_some() {
            after_of = None;
        } else if matches!(ev.kind, Kind::Pitches(_)) {
            after_of = Some((idx, Vec::new()));
        } else {
            after_of = None;
        }
        if ev.grace.is_none() {
            // the second note of an alternating tremolo
            if let Some(k) = trem_open.take() {
                if ev.tremolo.is_some() {
                    bail!("{t}: the tremolo before pairs with this note, which has its own");
                }
                if !matches!(ev.kind, Kind::Pitches(_)) {
                    bail!("{t}: a tremolo's second note is a note, not a rest");
                }
                ev.tremolo = Some((k, "stop"));
            } else if let Some((k, "start")) = ev.tremolo {
                trem_open = Some(k);
            }
        } else if ev.tremolo.is_some() {
            bail!("{t}: a grace note has no tremolo");
        }
        // a tuplet's bracket starts and ends on what takes its time: a note, a rest, or time
        // with nothing written (which MusicXML gets as a rest that is not printed, so that the
        // tuplet is whole); a grace note is no end of it
        let ends = ev.grace.is_none();
        for tp in tuplets.iter_mut() {
            ev.tuplets.push((tp.0, tp.1, tp.2 && ends, false));
            tp.4 = true;
            if ends {
                tp.2 = false;
                tp.3 = Some(idx);
            }
        }
        notes.push(ev);
        items.push(Item::Note(idx));
        if ends_manual {
            in_manual = None;
        }
    }
    if !tuplets.is_empty() {
        bail!("a tuplet is still open at the end of the line");
    }
    if trem_open.is_some() {
        bail!("a tremolo (`-trem…=`) has no second note in its line");
    }
    if in_manual.is_some() {
        bail!("a beam group is still open at the end of the line");
    }
    join_split_tuplets(&items, notes);
    Ok(items)
}

/// A tuplet written as pieces around its grace notes (`3:2{ c5/8 } g:e5/16 3:2{ d5/8 e5 }`) is
/// one tuplet: where a piece is short of its members (its notes are no whole number of the
/// tuplet's units), a grace note follows it, and the next piece has its ratio, the
/// two take one bracket. A piece left short is written as it is; a reading program then makes
/// of it what it can.
fn join_split_tuplets(items: &[Item], notes: &mut [NoteEv]) {
    // whether notes worth `w` quarters as written fill `a` equal units of a note value
    let whole = |w: Q, a: u32| {
        let unit = Q::new(w.n, w.d * a as i64);
        let power = |v: i64| v > 0 && v & (v - 1) == 0;
        (unit.n == 1 && power(unit.d)) || (unit.d == 1 && power(unit.n))
    };
    // the piece just closed while short: its ratio, what it holds, its last note
    let mut short: Option<(u32, u32, Q, usize)> = None;
    let mut held = Q::ZERO;
    // whether a grace note came after it
    let mut graced = false;
    for item in items {
        let Item::Note(n) = item else { continue };
        if notes[*n].grace.is_some() {
            graced = short.is_some();
            continue;
        }
        let &[(a, normal, first, last)] = notes[*n].tuplets.as_slice() else {
            short = None;
            continue;
        };
        if first {
            held = Q::ZERO;
            let joins = |s: &&(u32, u32, Q, usize)| graced && (s.0, s.1) == (a, normal);
            if let Some((_, _, before, end)) = short.as_ref().filter(joins).copied() {
                notes[end].tuplets[0].3 = false;
                notes[*n].tuplets[0].2 = false;
                held = before;
            }
        }
        held = held.add(written(notes[*n].base, notes[*n].dots));
        short = (last && !whole(held, a)).then_some((a, normal, held, *n));
        graced = false;
    }
}

/// The note value (and dots) that lasts `d`, if one does.
fn spell(d: Q) -> Option<(u32, u32)> {
    [1, 2, 4, 8, 16, 32, 64]
        .iter()
        .flat_map(|&b| (0..3).map(move |dots| (b, dots)))
        .find(|&(b, dots)| written(b, dots) == d)
}

/// The lengths longer than a whole note, as a note's `base`: a double whole note (a breve), a
/// long and a maxima (`/0`, `/00`, `/000`).
const BREVE: u32 = 1_000_002;
const LONG: u32 = 1_000_004;
const MAXIMA: u32 = 1_000_008;

fn written(base: u32, dots: u32) -> Q {
    let mut d = match base {
        BREVE => Q::new(8, 1),
        LONG => Q::new(16, 1),
        MAXIMA => Q::new(32, 1),
        _ => Q::new(4, base as i64),
    };
    let mut add = d;
    for _ in 0..dots {
        add = add.mul(Q::new(1, 2));
        d = d.add(add);
    }
    d
}

fn fifths_of(own: &[(Scope, (i8, String))]) -> Vec<(Scope, i8)> {
    own.iter().map(|(s, k)| (s.clone(), k.0)).collect()
}

/// What `check_and_place` carries from bar to bar, so that it can stop after a bar and go on
/// (`Checker`) from a copy of where it stopped.
#[derive(Clone)]
struct PlaceState {
    time: Held<Time>,
    key: Held<i8>,
    ties: BTreeMap<VoiceKey, Tied>,
    held_ties: Vec<HeldTie>,
    grace_ties: BTreeMap<VoiceKey, Vec<(usize, PitchKey)>>,
    loose_grace_ties: Vec<(usize, PitchKey)>,
    slurs: Slurs,
    wedges: Hairpins,
    wedge_pairs: Vec<Span>,
    dash_pairs: Vec<Span>,
    dashes: Dashes,
    dash_nums: BTreeMap<String, Vec<u8>>,
    verse_langs: BTreeMap<(String, u32), String>,
    lyric_state: LyricState,
    glisses: BTreeMap<VoiceKey, i64>,
    /// The trills' wavy lines open, per voice: the note each started on, and its bar's number.
    trills: BTreeMap<VoiceKey, (MarkId, i64)>,
    trill_pairs: Vec<Span>,
    octaves: BTreeMap<(String, u8), (i8, i64)>,
    voice_octaves: BTreeMap<VoiceKey, (i8, i64)>,
    percussion: BTreeMap<(String, u8), bool>,
}

impl PlaceState {
    fn new(doc: &Doc) -> Result<PlaceState> {
        let time = Held::new(
            doc.time
                .ok_or_else(|| anyhow!("no time signature (`time 2/4` before the first bar)"))?,
            &doc.own_times,
        );
        let key = Held::new(doc.key.0, &fifths_of(&doc.own_keys));
        // pending ties per voice: pitches tied out of the last note
        let ties: BTreeMap<VoiceKey, Tied> = BTreeMap::new();
        // the ties held over the notes that follow (`~~`), each waiting for its pitch
        let held_ties: Vec<HeldTie> = Vec::new();
        // the ties out of grace notes waiting for their note, per voice: (the grace note, its
        // pitch); and those that found none
        let grace_ties: BTreeMap<VoiceKey, Vec<(usize, PitchKey)>> = BTreeMap::new();
        let loose_grace_ties: Vec<(usize, PitchKey)> = Vec::new();
        // the slurs open: per voice how many and its numbers (innermost last), per part the
        // numbers in use
        let slurs = Slurs::default();
        let wedges: Hairpins = BTreeMap::new();
        // what starts at one mark and ends at another, to be numbered once all is paired
        let wedge_pairs: Vec<Span> = Vec::new();
        let dash_pairs: Vec<Span> = Vec::new();
        // the lines of dashes open, per voice: (number, above, from the bar numbered); and per
        // part the numbers in use
        let dashes: Dashes = BTreeMap::new();
        let dash_nums: BTreeMap<String, Vec<u8>> = BTreeMap::new();
        // the language each verse of a part is in, once a lyrics line has said one
        let verse_langs: BTreeMap<(String, u32), String> = BTreeMap::new();
        // lyrics: per (part, staff, voice, verse): the note carrying the last
        // syllable, and whether that syllable continues
        let lyric_state: LyricState = BTreeMap::new();
        // glissandos waiting for their note, per voice (from the bar numbered)
        let glisses: BTreeMap<VoiceKey, i64> = BTreeMap::new();
        // the ottava over each staff: (octaves, from the bar numbered); and over one voice alone
        let octaves: BTreeMap<(String, u8), (i8, i64)> = BTreeMap::new();
        let voice_octaves: BTreeMap<VoiceKey, (i8, i64)> = BTreeMap::new();
        // the staves under a percussion clef
        let mut percussion: BTreeMap<(String, u8), bool> = BTreeMap::new();
        for p in doc.parts.iter().filter(|p| p.drums) {
            percussion.insert((p.id.clone(), 1), true);
        }
        for (p, st, clef) in &doc.clefs {
            percussion.insert((p.clone(), *st), clef.sign == "percussion");
        }
        Ok(PlaceState {
            time,
            key,
            ties,
            held_ties,
            grace_ties,
            loose_grace_ties,
            slurs,
            wedges,
            wedge_pairs,
            dash_pairs,
            dashes,
            dash_nums,
            verse_langs,
            lyric_state,
            glisses,
            trills: BTreeMap::new(),
            trill_pairs: Vec::new(),
            octaves,
            voice_octaves,
            percussion,
        })
    }
}

fn check_and_place(doc: &mut Doc, warnings: &mut Vec<String>) -> Result<()> {
    let mut st = PlaceState::new(doc)?;
    let last = doc.bars.len() - 1;
    place_bars(doc, &mut st, 0..doc.bars.len(), last)?;
    finish_place(doc, st, warnings)
}

/// The bars `range` of the document checked and placed, in order, given the state before them.
/// `last`: the number of the document's last bar (for what is said of a short one).
fn place_bars(
    doc: &mut Doc,
    st: &mut PlaceState,
    range: std::ops::Range<usize>,
    last: usize,
) -> Result<()> {
    let PlaceState {
        time,
        key,
        ties,
        held_ties,
        grace_ties,
        loose_grace_ties,
        slurs,
        wedges,
        wedge_pairs,
        dash_pairs,
        dashes,
        dash_nums,
        verse_langs,
        lyric_state,
        glisses,
        trills,
        trill_pairs,
        octaves,
        voice_octaves,
        percussion,
    } = st;
    for bi in range {
        time.take(doc.bars[bi].time.as_ref(), &doc.bars[bi].own_times);
        key.take(
            doc.bars[bi].key.as_ref().map(|k| &k.0),
            &fifths_of(&doc.bars[bi].own_keys),
        );
        let number = doc.bars[bi].number;
        let pickup = doc.bars[bi].pickup;
        // a short bar and a free one are checked alike: their voices agree with each other
        let short = doc.bars[bi].short || doc.bars[bi].free;
        let mut lengths: Vec<(VoiceKey, Q)> = Vec::new();
        // the voices that rest the whole bar (R), by their rest
        let mut resting: Vec<(VoiceKey, usize)> = Vec::new();
        let keys: Vec<VoiceKey> = doc.bars[bi].voices.keys().cloned().collect();
        for vk in &keys {
            let bar_len = time.of(&vk.0, vk.1).length();
            let items = doc.bars[bi].voices.get_mut(vk).unwrap();
            let rests: Vec<usize> = items
                .iter()
                .filter_map(|it| match it {
                    Item::Note(n) => Some(*n),
                    Item::Dir(_) => None,
                })
                .collect();
            if let [n] = rests[..] {
                if doc.notes[n].kind == Kind::BarRest {
                    resting.push((vk.clone(), n));
                }
            }
            let mut pos = Q::ZERO;
            let mut pending_dirs: Vec<usize> = Vec::new();
            for (ii, item) in items.iter_mut().enumerate() {
                match item {
                    Item::Dir(d) => {
                        d.at = pos;
                        pending_dirs.push(ii);
                    }
                    Item::Note(n) => {
                        let ev = &mut doc.notes[*n];
                        ev.onset = pos;
                        if ev.grace.is_some() {
                            ev.dur = Q::ZERO;
                            continue;
                        }
                        let mut d = if ev.kind == Kind::BarRest {
                            bar_len
                        } else {
                            written(ev.base, ev.dots)
                        };
                        for &(a, nn, _, _) in &ev.tuplets {
                            d = d.mul(Q::new(nn as i64, a as i64));
                        }
                        // (a length that is not its value's: the share written with it)
                        if let Some((n, of)) = ev.scale {
                            d = d.mul(Q::new(n as i64, of as i64));
                        }
                        // an alternating tremolo's two notes share the time of one
                        if matches!(ev.tremolo, Some((_, "start" | "stop"))) {
                            d = d.mul(Q::new(1, 2));
                        }
                        ev.dur = d;
                        pos = pos.add(d);
                    }
                }
            }
            let _ = pending_dirs;
            lengths.push((vk.clone(), pos));
        }
        // every voice the same length, and the bar's. In a pickup or a short bar that is the
        // length of the voices with notes: a voice resting the bar rests that long
        // (each under its own time, where a part or a staff has one)
        let rests_bar = |vk: &VoiceKey| resting.iter().any(|r| r.0 == *vk);
        let voice_times: Vec<Time> = lengths.iter().map(|l| *time.of(&l.0 .0, l.0 .1)).collect();
        let as_written = lengths.clone();
        // (and under no time at all, `time none`, every bar is such a bar)
        let odd = |t: Time| pickup || short || t.unmeasured();
        let want_under = |t: Time| -> Q {
            if odd(t) {
                odd_length(&as_written, &voice_times, &rests_bar, t)
            } else {
                t.length()
            }
        };
        let wants: Vec<Q> = voice_times.iter().map(|&t| want_under(t)).collect();
        {
            for (vk, n) in &resting {
                let want = *time.of(&vk.0, vk.1);
                if !odd(want) {
                    continue;
                }
                let want = want_under(want);
                doc.notes[*n].dur = want;
                if let Some(l) = lengths.iter_mut().find(|l| l.0 == *vk) {
                    l.1 = want;
                }
                // (a mark after the rest stands at the rest's new end)
                let mut after = false;
                for item in doc.bars[bi].voices.get_mut(vk).into_iter().flatten() {
                    match item {
                        Item::Note(m) => after |= m == n,
                        Item::Dir(d) if after => d.at = want,
                        Item::Dir(_) => {}
                    }
                }
            }
        }
        for (i, (vk, len)) in lengths.iter().enumerate() {
            let (want, time) = (wants[i], voice_times[i]);
            let bar_len = time.length();
            if *len != want {
                let who = format!("{}.{}/{}", vk.0, vk.1, vk.2);
                if odd(time) {
                    bail!("bar {number}: {who} lasts {len}, other voices {want}");
                }
                bail!(
                    "bar {number} (line {}): {who} lasts {len}, the bar {bar_len} ({}/{}){}",
                    doc.bars[bi].line,
                    time.beats,
                    time.beat_type,
                    if bi == 0 {
                        "; a pickup bar says `bar 0 pickup`"
                    } else if bi == last {
                        "; a short last bar says `short`"
                    } else {
                        ""
                    }
                );
            }
        }
        if pickup && bi != 0 {
            bail!("bar {number}: only the first bar is a pickup");
        }
        // every staff of every part has something: a missing staff rests
        let parts: Vec<Part> = doc.parts.clone();
        for p in &parts {
            for st in 1..=p.staves {
                let has = doc.bars[bi].voices.keys().any(|k| k.0 == p.id && k.1 == st);
                if !has {
                    let odd = odd(*time.of(&p.id, st));
                    let want = want_under(*time.of(&p.id, st));
                    let idx = doc.notes.len();
                    doc.notes.push(NoteEv {
                        kind: if odd { Kind::Rest } else { Kind::BarRest },
                        base: 4,
                        dots: 0,
                        tuplets: Vec::new(),
                        fingers: Vec::new(),
                        tremolo: None,
                        gliss_start: false,
                        gliss_stop: false,
                        gliss_nums: (1, 1),
                        on_staff: None,
                        ottava: 0,
                        unpitched: false,
                        grace: None,
                        steal: 0,
                        notehead: None,
                        head_fill: None,
                        cue: false,
                        scale: None,
                        wavy_start: false,
                        wavy_stop: false,
                        wavy_whole: false,
                        wavy_nums: (1, 1),
                        silent: false,
                        slur_starts: 0,
                        slur_stops: 0,
                        named_slur_starts: Vec::new(),
                        named_slur_stops: Vec::new(),
                        slur_start_nums: Vec::new(),
                        slur_stop_nums: Vec::new(),
                        articulations: Vec::new(),
                        dur: want,
                        onset: Q::ZERO,
                        tie_stop: Vec::new(),
                        grace_tie_stop: Vec::new(),
                        held_stop: Vec::new(),
                        lyrics: BTreeMap::new(),
                        beams: Vec::new(),
                        manual_beam: None,
                        stem: None,
                        accidentals: Vec::new(),
                        line: doc.bars[bi].line,
                    });
                    if odd {
                        // a short bar's rest is a note value when one fits
                        // its length, else the time passes unwritten
                        match spell(want) {
                            Some((b, d)) => {
                                doc.notes[idx].base = b;
                                doc.notes[idx].dots = d;
                            }
                            None => doc.notes[idx].kind = Kind::Space,
                        }
                    }
                    doc.bars[bi]
                        .voices
                        .insert((p.id.clone(), st, 1), vec![Item::Note(idx)]);
                }
            }
        }
        place_octaves(doc, bi, octaves, voice_octaves)?;
        place_unpitched(doc, bi, percussion);
        // ties and slurs, per voice in order
        let keys: Vec<VoiceKey> = doc.bars[bi].voices.keys().cloned().collect();
        for vk in &keys {
            let items = doc.bars[bi].voices[vk].clone();
            // what the voice lasts in the bar: a tie out of its last note ends in the next bar
            let total = lengths.iter().find(|l| l.0 == *vk).map(|l| l.1);
            for (ii, item) in items.iter().enumerate() {
                let Item::Note(n) = item else { continue };
                let ev = &mut doc.notes[*n];
                // a trill's wavy line ends (its own voice's, else one another voice of its
                // part opened), and one starts
                let here: MarkId = (bi, vk.clone(), ii);
                if ev.wavy_stop {
                    let other = || trills.keys().find(|k| k.0 == vk.0).cloned();
                    let from = if trills.contains_key(vk) {
                        Some(vk.clone())
                    } else {
                        other()
                    };
                    let Some((from, _)) = from.and_then(|k| trills.remove(&k)) else {
                        bail!(
                            "bar {number}, line {}: a trill's line ends (-trstop) that never began (-trstart)",
                            ev.line
                        );
                    };
                    trill_pairs.push((from, here.clone()));
                }
                if ev.wavy_whole {
                    trill_pairs.push((here.clone(), here.clone()));
                }
                if ev.wavy_start {
                    if let Some((_, b)) = trills.insert(vk.clone(), (here, number)) {
                        bail!(
                            "bar {number}, line {}: a trill's line starts (-trstart) while the one from bar {b} is open (-trstop ends it)",
                            ev.line
                        );
                    }
                }
                // a glissando lands on the voice's next note
                if ev.grace.is_none() && ev.kind != Kind::Space {
                    if let Some(from_bar) = glisses.remove(vk) {
                        if !matches!(ev.kind, Kind::Pitches(_)) {
                            bail!(
                                "bar {number}, line {}: the glissando from bar {from_bar} ends on a rest",
                                ev.line
                            );
                        }
                        ev.gliss_stop = true;
                    }
                    if ev.gliss_start {
                        glisses.insert(vk.clone(), number);
                    }
                }
                // a grace note's own tie lands on its voice's next note of its pitch, up to
                // the note it leads to; one that finds none there is not written
                if let Kind::Pitches(ps) = &ev.kind {
                    let has = |w: &PitchKey| ps.iter().any(|p| p.key() == *w);
                    let (landed, waiting): (Vec<_>, Vec<_>) = grace_ties
                        .remove(vk)
                        .unwrap_or_default()
                        .into_iter()
                        .partition(|(_, w)| has(w));
                    ev.grace_tie_stop.extend(landed.iter().map(|(_, w)| *w));
                    let grace = ev.grace.is_some();
                    let own: Vec<(usize, PitchKey)> = ps
                        .iter()
                        .filter(|p| p.tie && grace)
                        .map(|p| (*n, p.key()))
                        .collect();
                    if grace {
                        grace_ties.insert(vk.clone(), waiting.into_iter().chain(own).collect());
                    } else {
                        loose_grace_ties.extend(waiting);
                    }
                } else if ev.kind != Kind::Space {
                    loose_grace_ties.extend(grace_ties.remove(vk).unwrap_or_default());
                }
                let ev = &mut doc.notes[*n];
                // a grace note takes no part in the ties of the notes around it, but its
                // slurs count
                let pend = if ev.grace.is_some() {
                    None
                } else {
                    ties.remove(vk)
                };
                let line = ev.line;
                // the note's pitches, if it is one
                let own: Option<Vec<PitchKey>> = match &ev.kind {
                    Kind::Pitches(ps) => Some(ps.iter().map(|p| p.key()).collect()),
                    _ => None,
                };
                match pend {
                    None => {}
                    // time with nothing written: the tie waits
                    Some(tied) if ev.kind == Kind::Space => {
                        ties.insert(vk.clone(), tied);
                    }
                    Some(tied) => {
                        // each pitch lands on this note, or where the voice does not go on
                        // with it, on the note of another voice that starts where the tie ends
                        for w in &tied.pitches {
                            if own.as_ref().is_some_and(|ps| ps.contains(w)) {
                                doc.notes[*n].tie_stop.push(*w);
                            } else if !tie_into_another_voice(doc, vk, tied.ends, *w) {
                                let from_bar = tied.from_bar;
                                match &own {
                                    Some(ps) => bail!(
                                        "bar {number}, line {line}: the tie from bar {from_bar} wants {} next, and this note is {}",
                                        pitch_name(*w),
                                        ps.iter().map(|p| pitch_name(*p)).collect::<Vec<_>>().join(" ")
                                    ),
                                    None => bail!(
                                        "bar {number}, line {line}: a tie from bar {from_bar} ends on a rest"
                                    ),
                                }
                            }
                        }
                    }
                }
                let ev = &mut doc.notes[*n];
                if let Kind::Pitches(ps) = &ev.kind {
                    let tied = |held: bool| -> Vec<PitchKey> {
                        let ps = ps.iter().filter(|p| p.tie && p.held == held);
                        ps.map(|p| p.key()).collect()
                    };
                    let out = tied(false);
                    let end = ev.onset.add(ev.dur);
                    let ends = if Some(end) == total {
                        (bi + 1, Q::ZERO)
                    } else {
                        (bi, end)
                    };
                    // a tie held over what follows waits for the part's next note of its pitch
                    for pitch in tied(true).into_iter().filter(|_| ev.grace.is_none()) {
                        held_ties.push(HeldTie {
                            from: vk.clone(),
                            note: *n,
                            pitch,
                            from_bar: number,
                            from_bi: bi,
                            ends,
                        });
                    }
                    if !out.is_empty() && ev.grace.is_none() {
                        ties.insert(
                            vk.clone(),
                            Tied {
                                pitches: out,
                                from_bar: number,
                                ends,
                            },
                        );
                    }
                }
            }
        }
        pair_slurs(doc, bi, slurs)?;
        pair_hairpins(doc, bi, wedges, wedge_pairs)?;
        pair_dashes(doc, bi, dashes, dash_nums, dash_pairs)?;
        // a tie whose own voice has no note where it ends (the voice stops, or goes blank)
        // lands in another voice of its part
        let waiting: Vec<VoiceKey> = ties
            .iter()
            .filter(|(_, t)| t.ends.0 == bi)
            .map(|(vk, _)| vk.clone())
            .collect();
        for vk in waiting {
            let mut tied = ties.remove(&vk).expect("listed");
            let ends = tied.ends;
            tied.pitches
                .retain(|w| !tie_into_another_voice(doc, &vk, ends, *w));
            if !tied.pitches.is_empty() {
                ties.insert(vk, tied);
            }
        }
        land_held_ties(doc, bi, held_ties)?;
        place_accidentals(doc, bi, key)?;
        place_beams(doc, bi, time);
        place_stems(doc, bi);
        place_lyrics(doc, bi, lyric_state, verse_langs)?;
    }
    Ok(())
}

/// What is left to say once every bar is placed: what never landed, never ended or never
/// closed, and the spans numbered.
fn finish_place(doc: &mut Doc, st: PlaceState, warnings: &mut Vec<String>) -> Result<()> {
    let PlaceState {
        ties,
        held_ties,
        grace_ties,
        mut loose_grace_ties,
        slurs,
        wedges,
        wedge_pairs,
        dash_pairs,
        dashes,
        glisses,
        trills,
        trill_pairs,
        octaves,
        voice_octaves,
        ..
    } = st;
    // a grace note's tie that lands on no note is left out (and said): a start with no end is
    // not MusicXML
    loose_grace_ties.extend(grace_ties.into_values().flatten());
    for (n, w) in loose_grace_ties {
        let ev = &mut doc.notes[n];
        if let Kind::Pitches(ps) = &mut ev.kind {
            for p in ps.iter_mut().filter(|p| p.key() == w) {
                p.tie = false;
            }
        }
        warnings.push(format!(
            "line {}: the tie on the grace note {} lands on no note, and is left out",
            ev.line,
            pitch_name(w)
        ));
    }
    if let Some((vk, tied)) = ties.into_iter().next() {
        let (p, b) = (tied.pitches, tied.from_bar);
        bail!(
            "a tie on {} in {}.{}/{} from bar {b} never lands",
            pitch_name(p[0]),
            vk.0,
            vk.1,
            vk.2
        );
    }
    if let Some(h) = held_ties.first() {
        bail!("{}", h.never_lands());
    }
    if let Some(((p, k), (_, b))) = slurs.named.iter().next() {
        bail!("the slur `({k}` in {p} from bar {b} never ends (`){k}`)");
    }
    for (vk, (open, b)) in slurs.open {
        if open > 0 {
            bail!(
                "a slur in {}.{}/{} from bar {b} never ends",
                vk.0,
                vk.1,
                vk.2
            );
        }
    }
    for ((p, s, k), (w, b, _)) in wedges {
        if w.is_some() {
            let nth = if k > 1 { k.to_string() } else { String::new() };
            bail!("a hairpin on {p}.{s} from bar {b} is never closed (\\!{nth})");
        }
    }
    if let Some((vk, (_, _, b, _))) = dashes.into_iter().next() {
        bail!(
            "a line of dashes in {}.{}/{} from bar {b} is never closed (\\--)",
            vk.0,
            vk.1,
            vk.2
        );
    }
    if let Some((vk, b)) = glisses.into_iter().next() {
        bail!(
            "a glissando in {}.{}/{} from bar {b} has no note to land on",
            vk.0,
            vk.1,
            vk.2
        );
    }
    if let Some((vk, (_, b))) = trills.into_iter().next() {
        bail!(
            "a trill's line in {}.{}/{} from bar {b} never ends (-trstop)",
            vk.0,
            vk.1,
            vk.2
        );
    }
    if let Some(((p, s), (_, b))) = octaves.into_iter().find(|(_, (o, _))| *o != 0) {
        bail!("an ottava on {p}.{s} from bar {b} is never closed (\\loco)");
    }
    if let Some(((p, s, v), (_, b))) = voice_octaves.into_iter().find(|(_, (o, _))| *o != 0) {
        bail!("an ottava on {p}.{s}/{v} from bar {b} is never closed (\\loco)");
    }
    number_spans(doc, &slurs.pairs, &wedge_pairs, &dash_pairs, &trill_pairs)
}

/// The numbers MusicXML tells apart a part's slurs, hairpins, lines of dashes, ottava lines
/// and glissandos by. A reading program pairs each kind's starts and stops by number, some as
/// they come in the file and some by time, and the two orders differ wherever a part has more
/// than one voice: a voice's whole bar is written before the next voice's. So two of a kind
/// take the same number only where both orders agree that one is over before the other starts.
fn number_spans(
    doc: &mut Doc,
    slurs: &[(usize, usize)],
    wedges: &[Span],
    dashes: &[Span],
    trills: &[Span],
) -> Result<()> {
    // where each note is written, and the glissandos (each from its note to its voice's next)
    let mut note_at: BTreeMap<usize, MarkId> = BTreeMap::new();
    let mut gliss: Vec<Span> = Vec::new();
    let mut gliss_from: BTreeMap<VoiceKey, MarkId> = BTreeMap::new();
    for (bi, bar) in doc.bars.iter().enumerate() {
        for (vk, items) in &bar.voices {
            for (ii, item) in items.iter().enumerate() {
                let Item::Note(n) = item else { continue };
                let id = (bi, vk.clone(), ii);
                if doc.notes[*n].gliss_stop {
                    gliss.extend(gliss_from.remove(vk).map(|from| (from, id.clone())));
                }
                if doc.notes[*n].gliss_start {
                    gliss_from.insert(vk.clone(), id.clone());
                }
                note_at.insert(*n, id);
            }
        }
    }
    let slur_spans: Vec<Span> = slurs
        .iter()
        .filter_map(|(a, z)| Some((note_at.get(a)?.clone(), note_at.get(z)?.clone())))
        .collect();
    let note_of = |doc: &Doc, id: &MarkId| match doc.bars[id.0].voices[&id.1][id.2] {
        Item::Note(n) => Some(n),
        Item::Dir(_) => None,
    };
    // slurs: each note's numbers anew
    let numbers = numbers_for(doc, &slur_spans, "slurs")?;
    for ev in doc.notes.iter_mut() {
        ev.slur_start_nums.clear();
        ev.slur_stop_nums.clear();
    }
    for ((from, to), k) in slur_spans.iter().zip(&numbers) {
        if let (Some(a), Some(z)) = (note_of(doc, from), note_of(doc, to)) {
            doc.notes[a].slur_start_nums.push(*k);
            doc.notes[z].slur_stop_nums.push(*k);
        }
    }
    // trills' wavy lines: the number on the note each starts on and on the one it ends on
    let numbers = numbers_for(doc, trills, "trill lines")?;
    for ((from, to), k) in trills.iter().zip(&numbers) {
        if let (Some(a), Some(z)) = (note_of(doc, from), note_of(doc, to)) {
            doc.notes[a].wavy_nums.0 = *k;
            doc.notes[z].wavy_nums.1 = *k;
        }
    }
    let numbers = numbers_for(doc, &gliss, "glissandos")?;
    for ((from, to), k) in gliss.iter().zip(&numbers) {
        if let (Some(a), Some(z)) = (note_of(doc, from), note_of(doc, to)) {
            doc.notes[a].gliss_nums.1 = *k;
            doc.notes[z].gliss_nums.0 = *k;
        }
    }
    // hairpins and lines of dashes: the number on each mark
    let dir_at = |doc: &mut Doc, id: &MarkId, set: &mut dyn FnMut(&mut DirKind)| {
        let item = doc.bars[id.0]
            .voices
            .get_mut(&id.1)
            .and_then(|v| v.get_mut(id.2));
        if let Some(Item::Dir(d)) = item {
            set(&mut d.kind);
        }
    };
    let numbers = numbers_for(doc, wedges, "hairpins")?;
    for ((from, to), k) in wedges.iter().zip(&numbers) {
        for id in [from, to] {
            dir_at(doc, id, &mut |kind| {
                if let DirKind::Wedge(_, n) = kind {
                    *n = *k;
                }
            });
        }
    }
    let numbers = numbers_for(doc, dashes, "lines of dashes")?;
    for ((from, to), k) in dashes.iter().zip(&numbers) {
        for id in [from, to] {
            dir_at(doc, id, &mut |kind| match kind {
                DirKind::Words {
                    dashes: Some(n), ..
                }
                | DirKind::DashesStop(n, _) => *n = *k,
                _ => {}
            });
        }
    }
    // ottava lines, paired again as `place_octaves` took them: a voice's own by its line, a
    // staff's by time across its voices' lines
    let mut lines: Vec<Span> = Vec::new();
    let mut own: BTreeMap<VoiceKey, MarkId> = BTreeMap::new();
    let mut staff: BTreeMap<(String, u8), MarkId> = BTreeMap::new();
    for (bi, bar) in doc.bars.iter().enumerate() {
        // per staff: (when, the mark, whether it opens a line)
        type StaffMarks = Vec<(Q, MarkId, bool)>;
        let mut marks: BTreeMap<(String, u8), StaffMarks> = BTreeMap::new();
        for (vk, items) in &bar.voices {
            for (ii, item) in items.iter().enumerate() {
                let Item::Dir(d) = item else { continue };
                let id = (bi, vk.clone(), ii);
                let of_staff = marks.entry((vk.0.clone(), vk.1)).or_default();
                match d.kind {
                    DirKind::OctaveVoice(_) => {
                        own.insert(vk.clone(), id);
                    }
                    DirKind::OctaveStop(_) => match own.remove(vk) {
                        Some(from) => lines.push((from, id)),
                        None => of_staff.push((d.at, id, false)),
                    },
                    DirKind::Octave(_) => of_staff.push((d.at, id, true)),
                    _ => {}
                }
            }
        }
        for (st, mut marks) in marks {
            marks.sort_by(|a, b| (a.0.n * b.0.d).cmp(&(b.0.n * a.0.d)));
            for (_, id, starts) in marks {
                if starts {
                    staff.insert(st.clone(), id);
                } else {
                    lines.extend(staff.remove(&st).map(|from| (from, id)));
                }
            }
        }
    }
    let numbers = numbers_for(doc, &lines, "ottava lines")?;
    for ((from, to), k) in lines.into_iter().zip(numbers) {
        if k != 1 {
            doc.octave_numbers.insert(from, k);
            doc.octave_numbers.insert(to, k);
        }
    }
    Ok(())
}

/// A number for each of `spans`, all of one kind: the lowest (1 to 16) that no span of its
/// part has which is not over, both in time and as written, before this one starts or the
/// other way round.
fn numbers_for(doc: &Doc, spans: &[Span], what: &str) -> Result<Vec<u8>> {
    // a mark's moment (bar, time in it) and its place as written (bar, voice, item)
    type Place = ((usize, Q), (usize, usize, usize));
    let place = |id: &MarkId| -> Place {
        let bar = &doc.bars[id.0];
        let vi = bar.voices.keys().position(|k| *k == id.1).unwrap_or(0);
        let at = match bar.voices.get(&id.1).and_then(|v| v.get(id.2)) {
            Some(Item::Dir(d)) => d.at,
            Some(Item::Note(n)) => doc.notes[*n].onset,
            None => Q::ZERO,
        };
        ((id.0, at), (id.0, vi, id.2))
    };
    let placed: Vec<(Place, Place)> = spans.iter().map(|(a, z)| (place(a), place(z))).collect();
    let no_later = |a: (usize, Q), b: (usize, Q)| a.0 < b.0 || a.0 == b.0 && a.1.le(b.1);
    // `a` is over before `b` starts, by time and as written (on one note an end is written
    // before a start)
    let before = |a: &(Place, Place), b: &(Place, Place)| {
        no_later(a.1 .0, b.0 .0)
            && a.1 .1 <= b.0 .1
            && a.1 .1 < b.1 .1
            && a.0 .1 < b.0 .1.min(b.1 .1)
    };
    let mut order: Vec<usize> = (0..spans.len()).collect();
    order.sort_by(|&i, &j| {
        let (a, b) = (&placed[i].0, &placed[j].0);
        (a.0 .0)
            .cmp(&b.0 .0)
            .then((a.0 .1.n * b.0 .1.d).cmp(&(b.0 .1.n * a.0 .1.d)))
            .then(a.1.cmp(&b.1))
    });
    let mut numbers = vec![1u8; spans.len()];
    // per part, the spans that may still stand in a later one's way
    let mut live: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for i in order {
        let part = spans[i].0 .1 .0.as_str();
        let others = live.entry(part).or_default();
        // (one that ended in an earlier bar is over, by time and as written)
        others.retain(|&o| placed[o].1 .0 .0 >= placed[i].0 .0 .0);
        let free = |k: u8| {
            others
                .iter()
                .filter(|&&o| numbers[o] == k)
                .all(|&o| before(&placed[o], &placed[i]) || before(&placed[i], &placed[o]))
        };
        let k = (1..=16u8).find(|&k| free(k)).ok_or_else(|| {
            anyhow!(
                "bar {}: more than 16 {what} open at once",
                doc.bars[placed[i].0 .0 .0].number
            )
        })?;
        numbers[i] = k;
        others.push(i);
    }
    Ok(numbers)
}

/// Under a percussion clef a note has no pitch: it is written by its place on the staff, the
/// one a treble clef would give the pitch written. `percussion` says which staves are under one
/// as the bar starts, and is left as they are at its end.
fn place_unpitched(doc: &mut Doc, bi: usize, percussion: &mut BTreeMap<(String, u8), bool>) {
    for (p, st, clef) in &doc.bars[bi].clefs {
        percussion.insert((p.clone(), *st), clef.sign == "percussion");
    }
    // the clef changes inside the bar, per staff by time
    let mut changes: BTreeMap<(String, u8), Vec<(Q, bool)>> = BTreeMap::new();
    for (vk, items) in &doc.bars[bi].voices {
        for it in items {
            if let Item::Dir(DirEv {
                kind: DirKind::Clef(c),
                at,
            }) = it
            {
                changes
                    .entry((vk.0.clone(), vk.1))
                    .or_default()
                    .push((*at, c.sign == "percussion"));
            }
        }
    }
    for v in changes.values_mut() {
        v.sort_by(|a, b| (a.0.n * b.0.d).cmp(&(b.0.n * a.0.d)));
    }
    for (vk, items) in &doc.bars[bi].voices {
        let st = (vk.0.clone(), vk.1);
        let before = percussion.get(&st).copied().unwrap_or(false);
        let mine = changes.get(&st);
        for it in items {
            if let Item::Note(n) = it {
                let onset = doc.notes[*n].onset;
                doc.notes[*n].unpitched = mine
                    .and_then(|cs| cs.iter().rev().find(|c| c.0.le(onset)))
                    .map_or(before, |c| c.1);
            }
        }
    }
    for (st, cs) in changes {
        if let Some(last) = cs.last() {
            percussion.insert(st, last.1);
        }
    }
}

/// A tie out of a voice's note: its pitches, the bar it is from, and where it ends (the bar's
/// index and the place in it where the tied note stops sounding).
#[derive(Debug, Clone)]
struct Tied {
    pitches: Vec<PitchKey>,
    from_bar: i64,
    ends: (usize, Q),
}

/// The slurs open as a bar starts.
#[derive(Clone, Default)]
struct Slurs {
    /// Per voice: how many it has open, and the bar its outermost is from.
    open: BTreeMap<VoiceKey, (i64, i64)>,
    /// Per voice the numbers of its open slurs, innermost last, each with its turn among all
    /// the slurs opened (the reader pairs a part's slurs by number).
    nums: BTreeMap<VoiceKey, Vec<(u8, u64)>>,
    /// Per part the numbers in use.
    used: BTreeMap<String, Vec<u8>>,
    opened: u64,
    /// The note each slur opened started on, by its turn, and the slurs closed: the notes
    /// they start and end on.
    from: BTreeMap<u64, usize>,
    pairs: Vec<(usize, usize)>,
    /// The slurs open by name, per part: the note each started on and its bar's number.
    named: BTreeMap<(String, u8), (usize, i64)>,
}

/// A bar's slurs paired and numbered, by time across the part's voices' lines: `)` ends its
/// own voice's innermost open slur, and with none open there (a slur that starts in one voice
/// and ends in another) the one opened last in another voice of its part, its own staff's
/// before the other's. Slurs open at once in a part take numbers of their own. (Every bar whose
/// slurs pair a voice's line at a time, as they were taken before, pairs so too.)
fn pair_slurs(doc: &mut Doc, bi: usize, slurs: &mut Slurs) -> Result<()> {
    let number = doc.bars[bi].number;
    // each note with a slur's mark: (when, its voice's place, (voice, note, ends, starts))
    let mut marks = Vec::new();
    for (vi, (vk, items)) in doc.bars[bi].voices.iter().enumerate() {
        for item in items {
            let Item::Note(n) = item else { continue };
            let ev = &doc.notes[*n];
            let named = !ev.named_slur_starts.is_empty() || !ev.named_slur_stops.is_empty();
            if ev.slur_stops + ev.slur_starts > 0 || named {
                let ends = ev.slur_stops as usize + ev.named_slur_stops.len();
                let mark = (vk.clone(), *n, ev.slur_stops, ev.slur_starts, ends);
                marks.push((ev.onset, vi, mark));
            }
        }
    }
    in_order(
        Order::ByTime,
        marks,
        slurs,
        |m, _| m.4 > 0,
        |(vk, n, stops, starts, _), slurs| {
            // a slur ended by its name: the one so named in the part, wherever it began
            for k in doc.notes[n].named_slur_stops.clone() {
                let Some((start, _)) = slurs.named.remove(&(vk.0.clone(), k)) else {
                    bail!(
                        "bar {number}, line {}: the slur `){k}` ends was never begun (`({k}`)",
                        doc.notes[n].line
                    );
                };
                slurs.pairs.push((start, n));
            }
            for _ in 0..stops {
                // its own voice's innermost, else the one opened last in another voice of the
                // part (its staff's first)
                let has = |k: &VoiceKey| slurs.nums.get(k).is_some_and(|v| !v.is_empty());
                let other = || {
                    let others = slurs
                        .nums
                        .iter()
                        .filter(|(k, v)| k.0 == vk.0 && !v.is_empty());
                    others
                        .max_by_key(|(k, v)| (k.1 == vk.1, v.last().map(|s| s.1)))
                        .map(|(k, _)| k.clone())
                };
                let from = if has(&vk) { Some(vk.clone()) } else { other() };
                let Some(from) = from else {
                    bail!(
                        "bar {number}, line {}: a slur ends that never began",
                        doc.notes[n].line
                    );
                };
                let (k, turn) = slurs
                    .nums
                    .get_mut(&from)
                    .and_then(|v| v.pop())
                    .expect("has one");
                if let Some(start) = slurs.from.remove(&turn) {
                    slurs.pairs.push((start, n));
                }
                slurs.open.entry(from.clone()).or_insert((0, number)).0 -= 1;
                slurs
                    .used
                    .entry(vk.0.clone())
                    .or_default()
                    .retain(|&u| u != k);
                doc.notes[n].slur_stop_nums.push(k);
            }
            let s = slurs.open.entry(vk.clone()).or_insert((0, number));
            if starts > 0 && s.0 == 0 {
                s.1 = number;
            }
            s.0 += starts as i64;
            for _ in 0..starts {
                let used = slurs.used.entry(vk.0.clone()).or_default();
                let k = (1..=16u8)
                    .find(|k| !used.contains(k))
                    .ok_or_else(|| anyhow!("bar {number}: more than 16 slurs open at once"))?;
                used.push(k);
                slurs.opened += 1;
                slurs.from.insert(slurs.opened, n);
                slurs
                    .nums
                    .entry(vk.clone())
                    .or_default()
                    .push((k, slurs.opened));
                doc.notes[n].slur_start_nums.push(k);
            }
            for k in doc.notes[n].named_slur_starts.clone() {
                if let Some((_, b)) = slurs.named.insert((vk.0.clone(), k), (n, number)) {
                    bail!(
                        "bar {number}, line {}: a slur `({k}` begins while the one of that name from bar {b} is open",
                        doc.notes[n].line
                    );
                }
            }
            Ok(())
        },
    )
}

/// The hairpins open, by staff and number (1, or `\<2`'s): what kind, from which bar, and
/// the mark that opened it.
type Hairpins = BTreeMap<(String, u8, u8), (Option<&'static str>, i64, Option<MarkId>)>;
/// The lines of dashes open, by the voice that opened each: (number, above, from the bar, the
/// mark that opened it).
type Dashes = BTreeMap<VoiceKey, (u8, bool, i64, MarkId)>;

/// How a bar's marks that open and close something (hairpins, lines of dashes) are taken.
#[derive(Clone, Copy, PartialEq)]
enum Order {
    /// A voice's line at a time, as written: how they were always taken, and still are where
    /// that pairs them.
    ByLine,
    /// By time, across the voices' lines they are written on. At one moment a voice's own
    /// marks keep the order written, and of several voices' the one that closes something
    /// open goes first.
    ByTime,
}

/// A bar's marks applied in `order`. `marks` is (when, the voice's place among the bar's
/// voices, the mark), a voice after another and each voice's in the order written; `closes`
/// says whether a mark closes something open.
fn in_order<T, S>(
    order: Order,
    mut marks: Vec<(Q, usize, T)>,
    state: &mut S,
    closes: impl Fn(&T, &S) -> bool,
    mut apply: impl FnMut(T, &mut S) -> Result<()>,
) -> Result<()> {
    if order == Order::ByLine {
        return marks.into_iter().try_for_each(|m| apply(m.2, state));
    }
    marks.sort_by(|a, b| (a.0.n * b.0.d).cmp(&(b.0.n * a.0.d)));
    while !marks.is_empty() {
        let now = marks.iter().take_while(|m| m.0 == marks[0].0).count();
        // each voice's first mark at this moment
        let firsts = (0..now).filter(|&i| !marks[..i].iter().any(|m| m.1 == marks[i].1));
        let pick = firsts
            .into_iter()
            .find(|&i| closes(&marks[i].2, state))
            .unwrap_or(0);
        apply(marks.remove(pick).2, state)?;
    }
    Ok(())
}

/// `pair` run a voice's line at a time, as it always was; where that refuses the bar, by time
/// across the voices' lines, and where that refuses it too, the first refusal stands. So what
/// compiled before compiles as it did, and a staff's marks may also be written on whichever of
/// its voices' lines each stands by.
fn by_line_or_by_time<S: Clone>(
    state: &mut S,
    mut pair: impl FnMut(Order, &mut S) -> Result<()>,
) -> Result<()> {
    let mut by_line = state.clone();
    let refused = match pair(Order::ByLine, &mut by_line) {
        Ok(()) => {
            *state = by_line;
            return Ok(());
        }
        Err(e) => e,
    };
    let mut by_time = state.clone();
    pair(Order::ByTime, &mut by_time).map_err(|_| refused)?;
    *state = by_time;
    Ok(())
}

/// The marks of a bar that `pick` chooses, as [`in_order`] takes them.
fn marks_of<T>(
    doc: &Doc,
    bi: usize,
    pick: impl Fn(&VoiceKey, usize, &DirEv) -> Option<T>,
) -> Vec<(Q, usize, T)> {
    let mut out = Vec::new();
    for (vi, (vk, items)) in doc.bars[bi].voices.iter().enumerate() {
        for (ii, item) in items.iter().enumerate() {
            if let Item::Dir(d) = item {
                out.extend(pick(vk, ii, d).map(|t| (d.at, vi, t)));
            }
        }
    }
    out
}

/// A bar's hairpins: each opens on its staff where none of its number is open and is closed
/// by the staff's next `\!` of that number, whichever of the staff's voices' lines either is
/// written on ([`by_line_or_by_time`]).
fn pair_hairpins(doc: &Doc, bi: usize, wedges: &mut Hairpins, pairs: &mut Vec<Span>) -> Result<()> {
    let mut state = (std::mem::take(wedges), std::mem::take(pairs));
    let done = by_line_or_by_time(&mut state, |order, state| {
        hairpins_in(order, doc, bi, state)
    });
    (*wedges, *pairs) = state;
    done
}

fn hairpins_in(
    order: Order,
    doc: &Doc,
    bi: usize,
    state: &mut (Hairpins, Vec<Span>),
) -> Result<()> {
    let number = doc.bars[bi].number;
    let marks = marks_of(doc, bi, |vk, ii, d| match d.kind {
        DirKind::Wedge(w, k) => Some((vk.0.clone(), vk.1, k, w, (bi, vk.clone(), ii))),
        _ => None,
    });
    let open = |m: &(String, u8, u8, &str, MarkId), state: &(Hairpins, Vec<Span>)| {
        let key = (m.0.clone(), m.1, m.2);
        state.0.get(&key).is_some_and(|e| e.0.is_some())
    };
    in_order(
        order,
        marks,
        state,
        |m, state| m.3 == "stop" && open(m, state),
        |(part, staff, k, w, id), (wedges, pairs)| {
            // (a second hairpin at once on the staff is `\<2`, closed by `\!2`)
            let nth = if k > 1 { k.to_string() } else { String::new() };
            let e = wedges
                .entry((part.clone(), staff, k))
                .or_insert((None, number, None));
            match (w, e.0) {
                ("stop", None) => bail!("bar {number}: \\!{nth} closes no hairpin on {part}.{staff}"),
                ("stop", Some(_)) => {
                    e.0 = None;
                    pairs.extend(e.2.take().map(|from| (from, id)));
                }
                (_, Some(_)) => bail!("bar {number}: a hairpin opens on {part}.{staff} while one from bar {} is open (close it with \\!{nth})", e.1),
                (w, None) => *e = (Some(w), number, Some(id)),
            }
            Ok(())
        },
    )
}

/// A bar's lines of dashes, in time order: each opens in its voice (one at a time there) and
/// is numbered apart from the others open in the part at that time; `\--` closes its own
/// voice's line, or where that has none open, one another voice of its staff opened. (Every bar
/// whose lines pair a voice's line at a time, as they were taken before, pairs so too.)
fn pair_dashes(
    doc: &mut Doc,
    bi: usize,
    dashes: &mut Dashes,
    dash_nums: &mut BTreeMap<String, Vec<u8>>,
    pairs: &mut Vec<Span>,
) -> Result<()> {
    let mut state = (std::mem::take(dashes), std::mem::take(dash_nums));
    let number = doc.bars[bi].number;
    let marks = marks_of(doc, bi, |vk, ii, d| match d.kind {
        DirKind::Words {
            dashes: Some(_), ..
        } => Some((vk.clone(), ii, false)),
        DirKind::DashesStop(..) => Some((vk.clone(), ii, true)),
        _ => None,
    });
    // the voice whose line a `\--` in `vk` closes
    let closed_by = |vk: &VoiceKey, dashes: &Dashes| -> Option<VoiceKey> {
        let staff = |k: &&VoiceKey| k.0 == vk.0 && k.1 == vk.1;
        let own = dashes.contains_key(vk).then(|| vk.clone());
        own.or_else(|| dashes.keys().find(staff).cloned())
    };
    let done = in_order(
        Order::ByTime,
        marks,
        &mut state,
        |m, state| m.2 && closed_by(&m.0, &state.0).is_some(),
        |(vk, ii, _), (dashes, dash_nums)| {
            let who = format!("{}.{}/{}", vk.0, vk.1, vk.2);
            let used = dash_nums.entry(vk.0.clone()).or_default();
            let Some(Item::Dir(d)) = doc.bars[bi].voices.get_mut(&vk).and_then(|v| v.get_mut(ii))
            else {
                return Ok(());
            };
            match &mut d.kind {
                DirKind::Words {
                    dashes: Some(n),
                    above,
                    ..
                } => {
                    if let Some((_, _, from, _)) = dashes.get(&vk) {
                        bail!("bar {number}: a line of dashes opens in {who} while the one from bar {from} is open (close it with \\--)");
                    }
                    *n = (1..=16u8).find(|k| !used.contains(k)).ok_or_else(|| {
                        anyhow!("bar {number}: more than 16 lines of dashes open at once")
                    })?;
                    used.push(*n);
                    dashes.insert(vk.clone(), (*n, *above, number, (bi, vk.clone(), ii)));
                }
                DirKind::DashesStop(n, above) => {
                    let Some((k, up, _, from)) =
                        closed_by(&vk, dashes).and_then(|v| dashes.remove(&v))
                    else {
                        bail!("bar {number}: \\-- ends no line of dashes in {who}");
                    };
                    pairs.push((from, (bi, vk.clone(), ii)));
                    (*n, *above) = (k, up);
                    used.retain(|u| *u != k);
                }
                _ => {}
            }
            Ok(())
        },
    );
    (*dashes, *dash_nums) = state;
    done
}

/// A tie held over the notes that follow it (`~~`): the voice it is in, its note and pitch, the
/// bar it is from, and where its note stops sounding.
#[derive(Debug, Clone)]
struct HeldTie {
    from: VoiceKey,
    note: usize,
    pitch: PitchKey,
    from_bar: i64,
    from_bi: usize,
    ends: (usize, Q),
}

impl HeldTie {
    fn never_lands(&self) -> String {
        format!(
            "a tie on {} in {}.{}/{} from bar {} never lands",
            pitch_name(self.pitch),
            self.from.0,
            self.from.1,
            self.from.2,
            self.from_bar
        )
    }
}

/// The ties held over what follows (`~~`) that land in bar `bi`: each on the part's next note
/// of its pitch that starts where its own note ends or later, in its own bar or the next (the
/// earliest; of several at once its own voice's, then its own staff's). One with no such note
/// by the end of the next bar lands nowhere.
fn land_held_ties(doc: &mut Doc, bi: usize, held: &mut Vec<HeldTie>) -> Result<()> {
    let mut waiting = Vec::new();
    for h in std::mem::take(held) {
        // (in its own bar from where its note ends; in the next from the start)
        let from = match h.ends.0 == bi {
            true => Some(h.ends.1),
            false => (h.ends.0 < bi || h.from_bi < bi).then_some(Q::ZERO),
        };
        let mut found: Option<(Q, (bool, bool), usize)> = None;
        for (vk, items) in doc.bars[bi]
            .voices
            .iter()
            .filter(|(vk, _)| vk.0 == h.from.0)
        {
            for it in items {
                let Item::Note(n) = it else { continue };
                let ev = &doc.notes[*n];
                let has =
                    matches!(&ev.kind, Kind::Pitches(ps) if ps.iter().any(|p| p.key() == h.pitch));
                if !has
                    || ev.grace.is_some()
                    || *n == h.note
                    || !from.is_some_and(|f| f.le(ev.onset))
                {
                    continue;
                }
                let far = (*vk != h.from, vk.1 != h.from.1);
                let nearer = found
                    .is_none_or(|(at, was, _)| ev.onset.lt(at) || (ev.onset == at && far < was));
                if nearer {
                    found = Some((ev.onset, far, *n));
                }
            }
        }
        match found {
            Some((_, _, n)) => {
                if !doc.notes[n].tie_stop.contains(&h.pitch) {
                    doc.notes[n].tie_stop.push(h.pitch);
                    doc.notes[n].held_stop.push(h.pitch);
                }
            }
            None if h.from_bi < bi => bail!("{}", h.never_lands()),
            None => waiting.push(h),
        }
    }
    *held = waiting;
    Ok(())
}

/// A tie whose own voice does not go on with its pitch: the note of that pitch that starts
/// where the tied note ends, in another voice of the part (on its staff or another of the
/// part's), is the one it lands on. Whether there is one.
fn tie_into_another_voice(doc: &mut Doc, from: &VoiceKey, ends: (usize, Q), w: PitchKey) -> bool {
    let Some(bar) = doc.bars.get(ends.0) else {
        return false;
    };
    let found = bar
        .voices
        .iter()
        .filter(|(vk, _)| vk.0 == from.0 && *vk != from)
        .flat_map(|(_, items)| items)
        .find_map(|it| match it {
            Item::Note(n) => {
                let ev = &doc.notes[*n];
                let has = matches!(&ev.kind, Kind::Pitches(ps) if ps.iter().any(|p| p.key() == w));
                (has && ev.grace.is_none() && ev.onset == ends.1).then_some(*n)
            }
            Item::Dir(_) => None,
        });
    match found {
        Some(n) => {
            if !doc.notes[n].tie_stop.contains(&w) {
                doc.notes[n].tie_stop.push(w);
            }
            true
        }
        None => false,
    }
}

/// What the voices under one time last in a pickup, a short or a free bar: as long as that
/// time's voices with notes; where it has none, as long as the other voices in proportion (a
/// staff resting a pickup of an eighth in 2/4 rests a dotted eighth in 6/8).
fn odd_length(
    lengths: &[(VoiceKey, Q)],
    times: &[Time],
    rests_bar: &dyn Fn(&VoiceKey) -> bool,
    t: Time,
) -> Q {
    let voices = || lengths.iter().zip(times);
    if let Some((l, _)) = voices().find(|(l, vt)| **vt == t && !rests_bar(&l.0)) {
        return l.1;
    }
    if let Some((l, vt)) = voices().find(|(l, vt)| **vt != t && !rests_bar(&l.0)) {
        let (a, b) = (t.length(), vt.length());
        if a == Q::ZERO || b == Q::ZERO {
            // (under no time there is no proportion: as long as the others)
            return l.1;
        }
        return l.1.mul(Q::new(a.n * b.d, a.d * b.n));
    }
    voices()
        .find(|(_, vt)| **vt == t)
        .map_or(t.length(), |(l, _)| l.1)
}

/// Ottava lines: the notes printed under one sound the line's octaves away,
/// so each is moved to where it sounds (MusicXML's pitches are the sounding
/// ones; the `<octave-shift>` says how they are printed). A line belongs to
/// its staff, whichever of the staff's voices marks it, and runs on across
/// bars until `\loco`. One opened with `:voice` (`\8va:voice`) is over the notes of
/// its own voice only, and that voice's next `\loco` closes it.
fn place_octaves(
    doc: &mut Doc,
    bi: usize,
    open: &mut BTreeMap<(String, u8), (i8, i64)>,
    open_voice: &mut BTreeMap<VoiceKey, (i8, i64)>,
) -> Result<()> {
    let number = doc.bars[bi].number;
    // the lines over one voice first: what each of its notes is moved by, and its `\loco`
    // taken from the staff's
    let mut voice_shift: BTreeMap<usize, i8> = BTreeMap::new();
    for (vk, items) in doc.bars[bi].voices.iter_mut() {
        let mut state = open_voice.get(vk).copied().unwrap_or((0, number));
        for it in items.iter_mut() {
            match it {
                Item::Dir(d) => match d.kind {
                    DirKind::OctaveVoice(_) if state.0 != 0 => bail!(
                        "bar {number}: an ottava opens on {}.{}/{} while the one from bar {} is open (close it with \\loco)",
                        vk.0,
                        vk.1,
                        vk.2,
                        state.1
                    ),
                    DirKind::OctaveVoice(o) => state = (o, number),
                    DirKind::Octave(0) if state.0 != 0 => {
                        d.kind = DirKind::OctaveStop(if state.0.abs() == 2 { 15 } else { 8 });
                        state = (0, number);
                    }
                    _ => {}
                },
                Item::Note(n) if state.0 != 0 => {
                    voice_shift.insert(*n, state.0);
                }
                Item::Note(_) => {}
            }
        }
        if state.0 != 0 || open_voice.contains_key(vk) {
            open_voice.insert(vk.clone(), state);
        }
    }
    let mut staves: Vec<(String, u8)> = doc.bars[bi]
        .voices
        .keys()
        .map(|k| (k.0.clone(), k.1))
        .collect();
    staves.dedup();
    for st in staves {
        // the staff's lines in the bar, by time
        let mut marks: Vec<(Q, i8)> = Vec::new();
        for (vk, items) in doc.bars[bi].voices.iter() {
            if (vk.0.clone(), vk.1) != st {
                continue;
            }
            for it in items {
                if let Item::Dir(DirEv {
                    kind: DirKind::Octave(o),
                    at,
                }) = it
                {
                    marks.push((*at, *o));
                }
            }
        }
        marks.sort_by(|a, b| (a.0.n * b.0.d).cmp(&(b.0.n * a.0.d)));
        let mut state = open.get(&st).copied().unwrap_or((0, number));
        // each line opens over none and closes one
        for &(_, o) in &marks {
            match (o, state.0) {
                (0, 0) => bail!("bar {number}: \\loco ends no ottava on {}.{}", st.0, st.1),
                (0, _) => state = (0, number),
                (_, 0) => state = (o, number),
                _ => bail!(
                    "bar {number}: an ottava opens on {}.{} while the one from bar {} is open (close it with \\loco)",
                    st.0,
                    st.1,
                    state.1
                ),
            }
        }
        let before = open.get(&st).map_or(0, |s| s.0);
        let shift_at = |onset: Q| -> i8 {
            marks
                .iter()
                .rev()
                .find(|(at, _)| at.le(onset))
                .map_or(before, |m| m.1)
        };
        // each closing mark carries the size of the line it closes
        let mut sizes: Vec<(Q, u8)> = Vec::new();
        let mut cur = before;
        for &(at, o) in &marks {
            if o == 0 {
                sizes.push((at, if cur.abs() == 2 { 15 } else { 8 }));
            }
            cur = o;
        }
        let keys: Vec<VoiceKey> = doc.bars[bi]
            .voices
            .keys()
            .filter(|k| (k.0.clone(), k.1) == st)
            .cloned()
            .collect();
        for vk in keys {
            let items = doc.bars[bi].voices.get_mut(&vk).expect("listed");
            for it in items.iter_mut() {
                match it {
                    Item::Note(n) => {
                        let ev = &mut doc.notes[*n];
                        let mut s = shift_at(ev.onset);
                        if let Some(&own) = voice_shift.get(n) {
                            if s != 0 {
                                bail!(
                                    "bar {number}, line {}: an ottava over {}.{}/{} and one over its staff at once",
                                    ev.line,
                                    vk.0,
                                    vk.1,
                                    vk.2
                                );
                            }
                            s = own;
                        }
                        if s != 0 {
                            ev.ottava = s;
                            if let Kind::Pitches(ps) = &mut ev.kind {
                                for p in ps {
                                    p.octave += s;
                                }
                            }
                        }
                    }
                    Item::Dir(d) => {
                        if let DirKind::Octave(0) = d.kind {
                            let size = sizes.iter().find(|(at, _)| *at == d.at).map_or(8, |s| s.1);
                            d.kind = DirKind::OctaveStop(size);
                        }
                    }
                }
            }
        }
        open.insert(st, state);
    }
    Ok(())
}

fn pitch_name(k: (char, i8, i8)) -> String {
    Pitch {
        step: k.0,
        alter: k.1,
        octave: k.2,
        force: None,
        bracket: false,
        tie: false,
        held: false,
    }
    .name()
}

/// The alteration the key gives a step.
fn key_alter(fifths: i8, step: char) -> i8 {
    const SHARPS: [char; 7] = ['F', 'C', 'G', 'D', 'A', 'E', 'B'];
    if fifths > 0 {
        if SHARPS[..fifths as usize].contains(&step) {
            return 1;
        }
    } else if fifths < 0 {
        let flats: Vec<char> = SHARPS.iter().rev().copied().collect();
        if flats[..(-fifths) as usize].contains(&step) {
            return -1;
        }
    }
    0
}

/// The accidentals a reader sees: per staff, in time order across its
/// voices, an accidental wherever the pitch differs from what the key and
/// the bar so far make of its line; a tied-over note shows none.
///
/// A key change inside the bar (`\key:2`) is its staff's from the note it stands before: the
/// new signature says every line anew, so what the bar had altered before it is forgotten.
fn place_accidentals(doc: &mut Doc, bi: usize, keys: &mut Held<i8>) -> Result<()> {
    let mut by_staff: BTreeMap<(String, u8), Vec<usize>> = BTreeMap::new();
    let mut changes: BTreeMap<(String, u8), Vec<(Q, i8)>> = BTreeMap::new();
    for (vk, items) in &doc.bars[bi].voices {
        for it in items {
            match it {
                // (a note drawn on the part's other staff shows its accidental by that staff's
                // notes, and they theirs by it)
                Item::Note(n) => {
                    let drawn_on = doc.notes[*n].on_staff.unwrap_or(vk.1);
                    by_staff
                        .entry((vk.0.clone(), drawn_on))
                        .or_default()
                        .push(*n);
                }
                Item::Dir(DirEv {
                    kind: DirKind::Key(f, _),
                    at,
                }) => changes
                    .entry((vk.0.clone(), vk.1))
                    .or_default()
                    .push((*at, *f)),
                Item::Dir(_) => {}
            }
        }
    }
    for (st, mut ns) in by_staff {
        let mut fifths = *keys.of(&st.0, st.1);
        let mut changes = changes.remove(&st).unwrap_or_default();
        changes.sort_by(|a, b| (a.0.n * b.0.d).cmp(&(b.0.n * a.0.d)));
        if let Some(last) = changes.last() {
            keys.set(&Scope::Staff(st.0.clone(), st.1), last.1);
        }
        let mut changes = changes.into_iter().peekable();
        ns.sort_by(|a, b| {
            let (x, y) = (&doc.notes[*a], &doc.notes[*b]);
            let o = x.onset.n * y.onset.d - y.onset.n * x.onset.d;
            o.cmp(&0)
                .then_with(|| y.grace.is_some().cmp(&x.grace.is_some()))
                .then(a.cmp(b))
        });
        let mut state: BTreeMap<(char, i8), i8> = BTreeMap::new();
        for n in ns {
            let ev = &mut doc.notes[n];
            while let Some((_, f)) = changes.next_if(|c| c.0.le(ev.onset)) {
                fifths = f;
                state.clear();
            }
            let Kind::Pitches(ps) = &ev.kind else {
                continue;
            };
            if ev.unpitched {
                continue;
            }
            let mut accs = Vec::new();
            let mut sets = Vec::new();
            for p in ps {
                // the line or space it is printed on: under an ottava line, not where it sounds
                let line = (p.step, p.octave - ev.ottava);
                let now = state
                    .get(&line)
                    .copied()
                    .unwrap_or_else(|| key_alter(fifths, p.step));
                let tied_over = ev.tie_stop.contains(&p.key());
                let show = if tied_over {
                    p.force.is_some()
                } else {
                    p.alter != now || p.force.is_some()
                };
                accs.push(show.then_some((p.alter, p.force == Some(true))));
                if !tied_over {
                    sets.push((line, p.alter));
                }
            }
            for (l, a) in sets {
                state.insert(l, a);
            }
            ev.accidentals = accs;
        }
    }
    Ok(())
}

fn beams_of(base: u32) -> usize {
    match base {
        8 => 1,
        16 => 2,
        32 => 3,
        64 => 4,
        128 => 5,
        256 => 6,
        _ => 0,
    }
}

/// Beams by the beat: eighths and shorter in one beam group of the time
/// signature, broken by rests, a group given by `[` `]` kept as written;
/// grace notes beam among themselves.
fn place_beams(doc: &mut Doc, bi: usize, time: &Held<Time>) {
    for (vk, items) in &doc.bars[bi].voices {
        let group = time.of(&vk.0, vk.1).beam_group();
        let ns: Vec<usize> = items
            .iter()
            .filter_map(|i| {
                if let Item::Note(n) = i {
                    Some(*n)
                } else {
                    None
                }
            })
            .collect();
        let mut groups: Vec<Vec<usize>> = Vec::new();
        let mut cur: Vec<usize> = Vec::new();
        let mut cur_key: Option<(bool, i64, Option<u32>)> = None;
        // the notes first, as if no grace note stood among them
        for &n in ns.iter().filter(|&&n| doc.notes[n].grace.is_none()) {
            let ev = &doc.notes[n];
            let beamable = matches!(ev.kind, Kind::Pitches(_)) && beams_of(ev.base) > 0;
            if !beamable {
                if !cur.is_empty() {
                    groups.push(std::mem::take(&mut cur));
                }
                cur_key = None;
                continue;
            }
            let key = if let Some(m) = ev.manual_beam {
                (false, -1, Some(m))
            } else {
                let g = ev.onset.floor_div(group);
                let end = ev.onset.add(ev.dur);
                let g_end = Q::new(g * group.n, group.d).add(group);
                if !end.le(g_end) {
                    // a note that crosses its group's end stands alone
                    if !cur.is_empty() {
                        groups.push(std::mem::take(&mut cur));
                    }
                    cur_key = None;
                    continue;
                }
                (false, g, None)
            };
            if cur_key.is_some() && cur_key != Some(key) {
                groups.push(std::mem::take(&mut cur));
            }
            cur_key = Some(key);
            cur.push(n);
        }
        if !cur.is_empty() {
            groups.push(cur);
        }
        // then each run of grace notes written together, beamed on its own
        let mut run: Vec<usize> = Vec::new();
        for &n in &ns {
            let ev = &doc.notes[n];
            if ev.grace.is_some() && matches!(ev.kind, Kind::Pitches(_)) && beams_of(ev.base) > 0 {
                run.push(n);
            } else if !run.is_empty() {
                groups.push(std::mem::take(&mut run));
            }
        }
        if !run.is_empty() {
            groups.push(run);
        }
        for g in groups {
            if g.len() < 2 {
                continue;
            }
            let levels: Vec<usize> = g.iter().map(|&n| beams_of(doc.notes[n].base)).collect();
            let max = *levels.iter().max().unwrap();
            let mut marks: Vec<Vec<BeamMark>> = vec![Vec::new(); g.len()];
            for (i, m) in marks.iter_mut().enumerate() {
                m.push(if i == 0 {
                    BeamMark::Begin
                } else if i == g.len() - 1 {
                    BeamMark::End
                } else {
                    BeamMark::Continue
                });
            }
            for level in 2..=max {
                let mut i = 0;
                while i < g.len() {
                    if levels[i] < level {
                        i += 1;
                        continue;
                    }
                    let start = i;
                    while i < g.len() && levels[i] >= level {
                        i += 1;
                    }
                    let run = start..i;
                    if run.len() == 1 {
                        marks[start].push(if start == 0 {
                            BeamMark::ForwardHook
                        } else {
                            BeamMark::BackwardHook
                        });
                    } else {
                        for j in run.clone() {
                            marks[j].push(if j == run.start {
                                BeamMark::Begin
                            } else if j == run.end - 1 {
                                BeamMark::End
                            } else {
                                BeamMark::Continue
                            });
                        }
                    }
                }
                // a note with fewer beams leaves a gap at this level: fine
            }
            for (k, &n) in g.iter().enumerate() {
                doc.notes[n].beams = std::mem::take(&mut marks[k]);
            }
        }
    }
}

/// Two voices on a staff: the first's stems up, the second's down.
fn place_stems(doc: &mut Doc, bi: usize) {
    let mut count: BTreeMap<(String, u8), Vec<u8>> = BTreeMap::new();
    for (vk, items) in &doc.bars[bi].voices {
        let written = items
            .iter()
            .any(|i| matches!(i, Item::Note(n) if matches!(doc.notes[*n].kind, Kind::Pitches(_))));
        if written {
            count.entry((vk.0.clone(), vk.1)).or_default().push(vk.2);
        }
    }
    for (vk, items) in &doc.bars[bi].voices {
        let vs = &count
            .get(&(vk.0.clone(), vk.1))
            .cloned()
            .unwrap_or_default();
        if vs.len() < 2 {
            continue;
        }
        let up = vk.2 % 2 == 1;
        for it in items {
            if let Item::Note(n) = it {
                doc.notes[*n].stem = Some(if up { "up" } else { "down" });
            }
        }
    }
}

fn place_lyrics(
    doc: &mut Doc,
    bi: usize,
    state: &mut LyricState,
    langs: &mut BTreeMap<(String, u32), String>,
) -> Result<()> {
    let number = doc.bars[bi].number;
    for (part, verse, lang) in doc.bars[bi].lyric_langs.clone() {
        langs.insert((part, verse), lang);
    }
    let lyrics = doc.bars[bi].lyrics.clone();
    for ((part, staff, voice, verse), (tokens, ln)) in lyrics {
        let vk = (part.clone(), staff, voice);
        let items = doc.bars[bi].voices.get(&vk).cloned().unwrap_or_default();
        let sung: Vec<usize> = items
            .iter()
            .filter_map(|i| {
                if let Item::Note(n) = i {
                    Some(*n)
                } else {
                    None
                }
            })
            .filter(|&n| {
                let ev = &doc.notes[n];
                ev.grace.is_none()
                    && match &ev.kind {
                        // sung unless every pitch only continues a tie
                        // (a note reached by ties alone takes none; one a held tie lands on
                        // does)
                        Kind::Pitches(ps) => ps.iter().any(|p| {
                            !ev.tie_stop.contains(&p.key()) || ev.held_stop.contains(&p.key())
                        }),
                        _ => false,
                    }
            })
            .collect();
        if sung.len() != tokens.len() {
            let notes: Vec<String> = sung
                .iter()
                .map(|&n| match &doc.notes[n].kind {
                    Kind::Pitches(ps) => ps[0].name(),
                    _ => String::new(),
                })
                .collect();
            bail!(
                "bar {number}, line {ln}: {} lyric token(s) for {} sung note(s) ({}); a note with no new syllable takes `_` (the word held) or `*` (nothing)",
                tokens.len(),
                sung.len(),
                notes.join(" ")
            );
        }
        let st = state
            .entry((part.clone(), staff, voice, verse))
            .or_insert((None, false));
        for (tok, &n) in tokens.iter().zip(&sung) {
            match tok.as_str() {
                "_" => {
                    // the syllable before is held over this note
                    if let Some(prev) = st.0 {
                        let l = doc.notes[prev].lyrics.get_mut(&verse).unwrap();
                        if !st.1 {
                            l.extend = true;
                        }
                    } else {
                        bail!("bar {number}, line {ln}: `_` with no syllable before it");
                    }
                }
                "*" => {}
                _ => {
                    let (text, cont) = lyric_text(tok);
                    if text.is_empty() {
                        bail!("bar {number}, line {ln}: a lyric token {tok:?} has no letters");
                    }
                    let syllabic = match (st.1, cont) {
                        (false, false) => "single",
                        (false, true) => "begin",
                        (true, true) => "middle",
                        (true, false) => "end",
                    };
                    doc.notes[n].lyrics.insert(
                        verse,
                        Lyric {
                            text: straight_apostrophes(&text),
                            syllabic,
                            extend: false,
                            lang: langs.get(&(part.clone(), verse)).cloned(),
                        },
                    );
                    *st = (Some(n), cont);
                }
            }
        }
    }
    Ok(())
}

/// A syllable with its apostrophes straight: the right single quote and
/// the modifier letter apostrophe (`s’io`, what an OCR or a model copying
/// it writes) become `'`, so a transcription spells them one way whatever
/// it was read from.
/// A line of words as its tokens: apart at spaces, but for a space with a backslash before it
/// (`to\ the`: two words under one note).
fn lyric_tokens(body: &str) -> Vec<String> {
    let mut out = vec![String::new()];
    let mut escaped = false;
    for c in body.chars() {
        if c.is_whitespace() && !escaped {
            out.push(String::new());
        } else if let Some(t) = out.last_mut() {
            t.push(c);
        }
        escaped = c == '\\' && !escaped;
    }
    out.retain(|t| !t.is_empty());
    out
}

/// A literal `_` inside a syllable's text (written `\_`), kept apart from the `_` that joins two
/// syllables on one note until the text is written.
const LYRIC_UNDERSCORE: &str = "\u{E000}";

/// A lyric token's text, and whether its word goes on (a `-` at its end). A backslash takes the
/// character after it as it stands: `\ ` a space, `\_` `\*` `\#` `\-` `\\` the marks the format
/// reads otherwise.
fn lyric_text(tok: &str) -> (String, bool) {
    let mut text = String::new();
    // (the hyphens at its end that are the format's, not the text's)
    let mut hyphens = 0;
    let mut cs = tok.chars();
    while let Some(c) = cs.next() {
        match (c, cs.clone().next()) {
            ('\\', Some(next)) => {
                cs.next();
                match next {
                    '_' => text.push_str(LYRIC_UNDERSCORE),
                    c => text.push(c),
                }
                hyphens = 0;
            }
            ('-', _) => {
                text.push('-');
                hyphens += 1;
            }
            _ => {
                text.push(c);
                hyphens = 0;
            }
        }
    }
    text.truncate(text.len() - hyphens);
    (text, hyphens > 0)
}

fn straight_apostrophes(s: &str) -> String {
    s.replace(['\u{2019}', '\u{02BC}'], "'")
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn type_name(base: u32) -> &'static str {
    match base {
        1 => "whole",
        2 => "half",
        4 => "quarter",
        8 => "eighth",
        16 => "16th",
        32 => "32nd",
        64 => "64th",
        128 => "128th",
        256 => "256th",
        BREVE => "breve",
        LONG => "long",
        MAXIMA => "maxima",
        _ => "64th",
    }
}

fn lcm(a: i64, b: i64) -> i64 {
    a / gcd(a, b) * b
}

fn write(doc: &Doc) -> Result<String> {
    let divisions = doc
        .notes
        .iter()
        .map(|n| n.dur.d)
        .chain(doc.notes.iter().map(|n| n.onset.d))
        .fold(1, lcm);
    let dur = |q: Q| -> i64 { q.n * (divisions / q.d) };
    let mut x = String::new();
    x.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    x.push_str("<!DOCTYPE score-partwise PUBLIC \"-//Recordare//DTD MusicXML 4.0 Partwise//EN\" \"http://www.musicxml.org/dtds/partwise.dtd\">\n");
    x.push_str("<score-partwise version=\"4.0\">\n");
    if let Some(w) = doc.meta("work") {
        let _ = writeln!(x, "  <work><work-title>{}</work-title></work>", esc(w));
    }
    if let Some(n) = doc.meta("number") {
        let _ = writeln!(x, "  <movement-number>{}</movement-number>", esc(n));
    }
    if let Some(t) = doc.meta("title") {
        let _ = writeln!(x, "  <movement-title>{}</movement-title>", esc(t));
    }
    x.push_str("  <identification>\n");
    for (k, ty) in [
        ("composer", "composer"),
        ("lyricist", "lyricist"),
        ("arranger", "arranger"),
    ] {
        if let Some(v) = doc.meta(k) {
            let _ = writeln!(x, "    <creator type=\"{ty}\">{}</creator>", esc(v));
        }
    }
    if let Some(r) = doc.meta("rights") {
        let _ = writeln!(x, "    <rights>{}</rights>", esc(r));
    }
    x.push_str("    <encoding>\n");
    x.push_str("      <software>fermata-cli transcribe</software>\n");
    if let Some(d) = doc.meta("transcribed") {
        let _ = writeln!(x, "      <encoding-date>{}</encoding-date>", esc(d));
    }
    if let Some(t) = doc.meta("transcriber") {
        let _ = writeln!(x, "      <encoder>{}</encoder>", esc(t));
    }
    x.push_str("      <supports element=\"accidental\" type=\"yes\"/>\n");
    x.push_str("      <supports element=\"beam\" type=\"yes\"/>\n");
    x.push_str("      <supports element=\"stem\" type=\"yes\"/>\n");
    x.push_str("    </encoding>\n");
    if let Some(s) = doc.meta("source") {
        let _ = writeln!(x, "    <source>{}</source>", esc(s));
    }
    x.push_str("  </identification>\n");
    // the page's head: title, subtitle, composer, lyricist
    let mut credit = |ty: &str, words: &str, just: &str, valign: &str, size: u32| {
        let _ = writeln!(
            x,
            "  <credit page=\"1\"><credit-type>{ty}</credit-type><credit-words justify=\"{just}\" valign=\"{valign}\" font-size=\"{size}\">{}</credit-words></credit>",
            esc(words)
        );
    };
    if let Some(t) = doc.meta("title") {
        credit("title", t, "center", "top", 22);
    }
    if let Some(t) = doc.meta("subtitle") {
        credit("subtitle", t, "center", "top", 14);
    }
    if let Some(t) = doc.meta("composer") {
        credit("composer", t, "right", "bottom", 11);
    }
    if let Some(t) = doc.meta("lyricist") {
        credit("lyricist", t, "left", "bottom", 11);
    }
    x.push_str("  <part-list>\n");
    if doc.parts.len() > 1 {
        // nothing grouped: a voice over a piano reads as two systems' parts
    }
    for (pi, p) in doc.parts.iter().enumerate() {
        let id = format!("P{}", pi + 1);
        let _ = writeln!(x, "    <score-part id=\"{id}\">");
        let _ = writeln!(x, "      <part-name>{}</part-name>", esc(&p.name));
        let _ = writeln!(
            x,
            "      <score-instrument id=\"{id}-I1\"><instrument-name>{}</instrument-name><instrument-sound>{}</instrument-sound></score-instrument>",
            esc(&p.name),
            esc(&p.sound)
        );
        // the drums of a percussion staff's places, an instrument each
        let channel = if p.drums { 10 } else { pi + 1 };
        let drums = || doc.drums.iter().filter(|d| d.0 == p.id).enumerate();
        for (k, (_, _, _, name)) in drums() {
            let _ = writeln!(
                x,
                "      <score-instrument id=\"{id}-D{}\"><instrument-name>{}</instrument-name></score-instrument>",
                k + 1,
                esc(name)
            );
        }
        let _ = writeln!(
            x,
            "      <midi-instrument id=\"{id}-I1\"><midi-channel>{channel}</midi-channel><midi-program>{}</midi-program></midi-instrument>",
            p.program
        );
        for (k, (_, _, midi, _)) in drums() {
            // (MusicXML counts the unpitched notes from 1)
            let _ = writeln!(
                x,
                "      <midi-instrument id=\"{id}-D{}\"><midi-channel>{channel}</midi-channel><midi-program>{}</midi-program><midi-unpitched>{}</midi-unpitched></midi-instrument>",
                k + 1,
                p.program,
                *midi as u32 + 1
            );
        }
        x.push_str("    </score-part>\n");
    }
    x.push_str("  </part-list>\n");

    let header_keys = Held::new(doc.key.clone(), &doc.own_keys);
    let header_times = doc.time.map(|t| Held::new(t, &doc.own_times));
    for (pi, p) in doc.parts.iter().enumerate() {
        let _ = writeln!(x, "  <part id=\"P{}\">", pi + 1);
        // the part's drums by place, as the instruments its notes name
        let drums: Vec<(DrumPlace, String)> = doc
            .drums
            .iter()
            .filter(|d| d.0 == p.id)
            .enumerate()
            .map(|(k, d)| (d.1, format!("P{}-D{}", pi + 1, k + 1)))
            .chain(
                doc.drums
                    .iter()
                    .any(|d| d.0 == p.id)
                    .then(|| (('-', 0, None), format!("P{}-I1", pi + 1))),
            )
            .collect();
        for (bi, bar) in doc.bars.iter().enumerate() {
            let implicit = if bar.pickup { " implicit=\"yes\"" } else { "" };
            let _ = writeln!(x, "    <measure number=\"{}\"{implicit}>", bar.number);
            if bar.new_page {
                x.push_str("      <print new-page=\"yes\"/>\n");
            } else if bar.new_system {
                x.push_str("      <print new-system=\"yes\"/>\n");
            }
            // an ending starts where the bar before is in no ending or another,
            // and ends where the bar after is
            let ending_starts =
                bar.ending.is_some() && (bi == 0 || doc.bars[bi - 1].ending != bar.ending);
            let ending_ends =
                bar.ending.is_some() && doc.bars.get(bi + 1).is_none_or(|n| n.ending != bar.ending);
            let start_mark = match (&bar.ending, ending_starts) {
                (Some(n), true) => format!("<ending number=\"{n}\" type=\"start\">{n}.</ending>"),
                _ => String::new(),
            };
            if bar.left == Some("repeat-start") {
                let _ = writeln!(x, "      <barline location=\"left\"><bar-style>heavy-light</bar-style>{start_mark}<repeat direction=\"forward\"/></barline>");
            } else if !start_mark.is_empty() {
                let _ = writeln!(x, "      <barline location=\"left\">{start_mark}</barline>");
            }
            // attributes
            let mut attrs = String::new();
            if bi == 0 {
                let _ = write!(attrs, "<divisions>{divisions}</divisions>");
            }
            // the key and the time: the part's, or each staff's where they have their own
            let first = bi == 0;
            let keys = stated(
                first.then_some(&header_keys),
                bar.key.as_ref(),
                &bar.own_keys,
                p,
            );
            attrs.push_str(&per_staff(&keys, |(f, m), n| key_xml(*f, m, n)));
            let times = stated(
                header_times.as_ref().filter(|_| first),
                bar.time.as_ref(),
                &bar.own_times,
                p,
            );
            attrs.push_str(&per_staff(&times, |t, n| {
                let symbol = t
                    .symbol
                    .map(|s| format!(" symbol=\"{s}\""))
                    .unwrap_or_default();
                if t.unmeasured() {
                    return format!("<time{}><senza-misura/></time>", number_attr(n));
                }
                format!(
                    "<time{}{symbol}><beats>{}</beats><beat-type>{}</beat-type></time>",
                    number_attr(n),
                    t.beats_text(),
                    t.beat_type
                )
            }));
            if bi == 0 && p.staves > 1 {
                let _ = write!(attrs, "<staves>{}</staves>", p.staves);
            }
            for st in 1..=p.staves {
                let c = if bi == 0 {
                    bar.clefs
                        .iter()
                        .chain(doc.clefs.iter())
                        .find(|c| c.0 == p.id && c.1 == st)
                        .map(|c| c.2)
                        .or(Some(if p.drums {
                            clef_named("percussion")?
                        } else if p.staves > 1 && st == 2 {
                            clef_named("bass")?
                        } else {
                            clef_named("treble")?
                        }))
                } else {
                    bar.clefs
                        .iter()
                        .find(|c| c.0 == p.id && c.1 == st)
                        .map(|c| c.2)
                };
                if let Some(c) = c {
                    attrs.push_str(&clef_xml(c, if p.staves > 1 { Some(st) } else { None }));
                }
            }
            if bi == 0 {
                // the staves' lines and strings, then what a transposing part sounds
                for (_, st, lines, tuning) in doc.staff_details.iter().filter(|d| d.0 == p.id) {
                    let _ = write!(
                        attrs,
                        "<staff-details{}><staff-lines>{}</staff-lines>",
                        number_attr((p.staves > 1).then_some(*st)),
                        lines.unwrap_or(tuning.len() as u8)
                    );
                    for (i, t) in tuning.iter().enumerate() {
                        let alter = if t.alter != 0 {
                            format!("<tuning-alter>{}</tuning-alter>", t.alter)
                        } else {
                            String::new()
                        };
                        let _ = write!(
                            attrs,
                            "<staff-tuning line=\"{}\"><tuning-step>{}</tuning-step>{alter}<tuning-octave>{}</tuning-octave></staff-tuning>",
                            i + 1,
                            t.step,
                            t.octave
                        );
                    }
                    attrs.push_str("</staff-details>");
                }
                if let Some((diatonic, chromatic)) = p.transpose {
                    // (whole octaves apart, as MusicXML has them)
                    let octaves = chromatic / 12;
                    let _ = write!(
                        attrs,
                        "<transpose><diatonic>{}</diatonic><chromatic>{}</chromatic>",
                        diatonic - 7 * octaves,
                        chromatic - 12 * octaves
                    );
                    if octaves != 0 {
                        let _ = write!(attrs, "<octave-change>{octaves}</octave-change>");
                    }
                    attrs.push_str("</transpose>");
                }
            }
            if !attrs.is_empty() {
                let _ = writeln!(x, "      <attributes>{attrs}</attributes>");
            }
            // the signs on the first part (the score's structure is the first part's)
            if pi == 0 {
                for j in bar.jumps.iter().filter(|j| j.at_start()) {
                    x.push_str(&j.xml());
                }
            }
            // tempo on the first part's first staff
            let tempo = if bi == 0 {
                bar.tempo.clone().or(doc.tempo.clone())
            } else {
                bar.tempo.clone()
            };
            if pi == 0 {
                if let Some((words, bpm)) = tempo {
                    let staff = if p.staves > 1 { "<staff>1</staff>" } else { "" };
                    x.push_str(&tempo_xml(&words, bpm, staff));
                }
            }
            let voices: Vec<(&VoiceKey, &Vec<Item>)> =
                bar.voices.iter().filter(|(k, _)| k.0 == p.id).collect();
            let mut first = true;
            let mut prev_total = Q::ZERO;
            for (vk, items) in voices {
                let mv = (vk.1 as u32 - 1) * 4 + vk.2 as u32;
                let staff = if p.staves > 1 { Some(vk.1) } else { None };
                let total: Q = items.iter().fold(Q::ZERO, |a, i| match i {
                    Item::Note(n) => a.add(doc.notes[*n].dur),
                    _ => a,
                });
                if !first {
                    // back to the bar's start for the next voice (over what the voice before
                    // lasted: staves with times of their own differ)
                    let _ = writeln!(
                        x,
                        "      <backup><duration>{}</duration></backup>",
                        dur(prev_total)
                    );
                }
                first = false;
                prev_total = total;
                let mut pos = Q::ZERO;
                for (ii, it) in items.iter().enumerate() {
                    match it {
                        Item::Dir(d) => {
                            if d.at != pos {
                                bail!("internal: a mark out of place");
                            }
                            let number = doc.octave_numbers.get(&(bi, vk.clone(), ii));
                            write_dir(&mut x, d, mv, staff, number.copied());
                        }
                        Item::Note(n) => {
                            let ev = &doc.notes[*n];
                            write_note(&mut x, ev, mv, staff, &dur, p, &drums)?;
                            pos = pos.add(ev.dur);
                        }
                    }
                }
                if pos.lt(total) {
                    bail!("internal: a voice short of its length");
                }
            }
            if pi == 0 {
                for j in bar.jumps.iter().filter(|j| !j.at_start()) {
                    x.push_str(&j.xml());
                }
            }
            // an ending closed with a hook where it repeats, open where it does not
            let end_mark = match (&bar.ending, ending_ends) {
                (Some(n), true) => {
                    let kind = if bar.right == Some("repeat-end") {
                        "stop"
                    } else {
                        "discontinue"
                    };
                    format!("<ending number=\"{n}\" type=\"{kind}\"/>")
                }
                _ => String::new(),
            };
            // a repeat closing an ending of several passes ("1, 2") is taken
            // that many times, and the music goes on to the next ending after
            let times = bar
                .ending
                .as_deref()
                .and_then(|n| n.split(", ").filter_map(|n| n.parse::<u32>().ok()).max())
                .filter(|&last| last >= 2)
                .map(|last| format!(" times=\"{}\"", last + 1))
                .unwrap_or_default();
            if let Some(r) = bar.right {
                let inner = match r {
                    "final" => format!("<bar-style>light-heavy</bar-style>{end_mark}"),
                    "double" => format!("<bar-style>light-light</bar-style>{end_mark}"),
                    _ => format!(
                        "<bar-style>light-heavy</bar-style>{end_mark}<repeat direction=\"backward\"{times}/>"
                    ),
                };
                let _ = writeln!(x, "      <barline location=\"right\">{inner}</barline>");
            } else if !end_mark.is_empty() {
                let _ = writeln!(x, "      <barline location=\"right\">{end_mark}</barline>");
            }
            x.push_str("    </measure>\n");
        }
        x.push_str("  </part>\n");
    }
    x.push_str("</score-partwise>\n");
    Ok(x)
}

fn trim_float(v: f64) -> String {
    let s = format!("{v:.2}");
    s.trim_end_matches('0').trim_end_matches('.').to_owned()
}

/// ` number="2"`: the staff an attribute is for, where it is not the whole part's.
fn number_attr(number: Option<u8>) -> String {
    number
        .map(|n| format!(" number=\"{n}\""))
        .unwrap_or_default()
}

fn key_xml(fifths: i8, mode: &str, number: Option<u8>) -> String {
    let mode = if mode.is_empty() {
        String::new()
    } else {
        format!("<mode>{mode}</mode>")
    };
    format!(
        "<key{}><fifths>{fifths}</fifths>{mode}</key>",
        number_attr(number)
    )
}

fn clef_xml(c: Clef, number: Option<u8>) -> String {
    let n = number_attr(number);
    let oct = if c.octave != 0 {
        format!("<clef-octave-change>{}</clef-octave-change>", c.octave)
    } else {
        String::new()
    };
    format!(
        "<clef{n}><sign>{}</sign><line>{}</line>{oct}</clef>",
        c.sign, c.line
    )
}

fn write_dir(x: &mut String, d: &DirEv, mv: u32, staff: Option<u8>, number: Option<u8>) {
    let st = staff
        .map(|s| format!("<staff>{s}</staff>"))
        .unwrap_or_default();
    let vo = format!("<voice>{mv}</voice>");
    match &d.kind {
        DirKind::Dynamic(dy) => {
            let mark = if DYNAMICS.contains(&dy.as_str()) {
                format!("<{dy}/>")
            } else {
                format!("<other-dynamics>{dy}</other-dynamics>")
            };
            let _ = writeln!(
                x,
                "      <direction placement=\"below\"><direction-type><dynamics>{mark}</dynamics></direction-type>{vo}{st}</direction>"
            );
        }
        DirKind::Wedge(w, k) => {
            let number = if *k > 1 {
                format!(" number=\"{k}\"")
            } else {
                String::new()
            };
            let _ = writeln!(
                x,
                "      <direction placement=\"below\"><direction-type><wedge type=\"{w}\"{number}/></direction-type>{vo}{st}</direction>"
            );
        }
        DirKind::Words {
            text,
            above,
            dashes,
        } => {
            let pl = if *above { "above" } else { "below" };
            let line = dashes
                .map(|n| {
                    format!(
                        "<direction-type><dashes type=\"start\" number=\"{n}\"/></direction-type>"
                    )
                })
                .unwrap_or_default();
            let _ = writeln!(
                x,
                "      <direction placement=\"{pl}\"><direction-type><words font-style=\"italic\">{}</words></direction-type>{line}{vo}{st}</direction>",
                esc(text)
            );
        }
        DirKind::DashesStop(n, above) => {
            let pl = if *above { "above" } else { "below" };
            let _ = writeln!(
                x,
                "      <direction placement=\"{pl}\"><direction-type><dashes type=\"stop\" number=\"{n}\"/></direction-type>{vo}{st}</direction>"
            );
        }
        DirKind::Clef(c) => {
            let _ = writeln!(x, "      <attributes>{}</attributes>", clef_xml(*c, staff));
        }
        DirKind::Key(f, m) => {
            let _ = writeln!(
                x,
                "      <attributes>{}</attributes>",
                key_xml(*f, m, staff)
            );
        }
        DirKind::Harmony(h) => {
            // checked when read
            if let Ok(h) = harmony_xml(h, staff) {
                let _ = writeln!(x, "      {h}");
            }
        }
        DirKind::Tempo(words, bpm) => x.push_str(&tempo_xml(words, *bpm, &format!("{vo}{st}"))),
        DirKind::Rehearsal(m) => {
            let _ = writeln!(
                x,
                "      <direction placement=\"above\"><direction-type><rehearsal>{}</rehearsal></direction-type>{vo}{st}</direction>",
                esc(m)
            );
        }
        DirKind::Pedal(t) => {
            // (a mark left open or taken up again says nothing of the pedal itself: no sign is
            // printed where it is left, and no <sound>, as MuseScore writes them)
            let (sign, sound) = match *t {
                "stop" => ("", "<sound damper-pedal=\"no\"/>"),
                "discontinue" => (" sign=\"no\"", ""),
                "resume" => (" sign=\"yes\"", ""),
                _ => ("", "<sound damper-pedal=\"yes\"/>"),
            };
            let _ = writeln!(
                x,
                "      <direction placement=\"below\"><direction-type><pedal type=\"{t}\" line=\"no\"{sign}/></direction-type>{vo}{st}{sound}</direction>"
            );
        }
        DirKind::Octave(o) | DirKind::OctaveVoice(o) => {
            // printed lower than it sounds (8va) is a shift `down` from the pitches
            let ty = if *o > 0 { "down" } else { "up" };
            let size = if o.abs() == 2 { 15 } else { 8 };
            let pl = if *o > 0 { "above" } else { "below" };
            let number = number_attr(number);
            let _ = writeln!(
                x,
                "      <direction placement=\"{pl}\"><direction-type><octave-shift type=\"{ty}\" size=\"{size}\"{number}/></direction-type>{vo}{st}</direction>"
            );
        }
        DirKind::OctaveStop(size) => {
            let number = number_attr(number);
            let _ = writeln!(
                x,
                "      <direction><direction-type><octave-shift type=\"stop\" size=\"{size}\"{number}/></direction-type>{vo}{st}</direction>"
            );
        }
        DirKind::Figures(fs) => {
            let mut f = String::from("<figured-bass>");
            for g in fs {
                if let Ok(g) = figure_xml(g) {
                    f.push_str(&g);
                }
            }
            f.push_str("</figured-bass>");
            let _ = writeln!(x, "      {f}");
        }
    }
}

/// A figure of figured bass as MusicXML: `6`, `#6`, `b`, `4+`, `6\`, `_`
/// (an extension line), with its accidental before or after the number.
fn figure_xml(g: &str) -> Result<String> {
    let acc = |s: &str| -> Option<&'static str> {
        Some(match s {
            "#" => "sharp",
            "b" => "flat",
            "n" => "natural",
            "##" | "x" => "double-sharp",
            "bb" => "flat-flat",
            "+" => "cross",
            "\\" => "backslash",
            "/" => "slash",
            _ => return None,
        })
    };
    if g == "_" {
        return Ok("<figure><extend type=\"continue\"/></figure>".into());
    }
    let start = g.find(|c: char| c.is_ascii_digit()).unwrap_or(g.len());
    let end = g[start..]
        .find(|c: char| !c.is_ascii_digit())
        .map_or(g.len(), |e| start + e);
    let (pre, num, suf) = (&g[..start], &g[start..end], &g[end..]);
    let mut out = String::from("<figure>");
    if !pre.is_empty() {
        let p = acc(pre).ok_or_else(|| anyhow!("figure {g:?}: {pre:?} is not # b n ## bb"))?;
        let _ = write!(out, "<prefix>{p}</prefix>");
    }
    if !num.is_empty() {
        let _ = write!(out, "<figure-number>{num}</figure-number>");
    }
    if !suf.is_empty() {
        let s = acc(suf).ok_or_else(|| anyhow!("figure {g:?}: {suf:?} is not # b n + \\"))?;
        let _ = write!(out, "<suffix>{s}</suffix>");
    }
    if pre.is_empty() && num.is_empty() && suf.is_empty() {
        bail!("an empty figure (figures are like 6, #6, b, 4+, _)");
    }
    out.push_str("</figure>");
    Ok(out)
}

/// Whether a text is a chord symbol the format writes (`\chord:...`): a root and a kind it
/// knows (`C`, `Cm7`, `F#7b9`, `Bb/D`, `N.C.`).
pub fn is_chord_symbol(text: &str) -> bool {
    harmony_xml(text, None).is_ok()
}

/// A chord symbol as MusicXML's `<harmony>`: its root, its kind (with the
/// printed text kept), any added or altered degrees, and its bass.
fn harmony_xml(sym: &str, staff: Option<u8>) -> Result<String> {
    let st = staff
        .map(|s| format!("<staff>{s}</staff>"))
        .unwrap_or_default();
    let norm = sym
        .replace('♭', "b")
        .replace('♯', "#")
        .replace('Δ', "maj")
        .replace('°', "dim")
        .replace('ø', "m7b5")
        .replace('−', "-");
    if matches!(norm.as_str(), "N.C." | "NC" | "N.C") {
        return Ok(format!(
            "<harmony placement=\"above\"><root><root-step text=\"\">C</root-step></root><kind text=\"N.C.\">none</kind>{st}</harmony>"
        ));
    }
    let bad = || {
        anyhow!("chord {sym:?}: a chord symbol is a root and its kind, like C, Cm7, F#7b9, Bb/D")
    };
    let step_alter = |s: &str| -> Option<(char, i8, usize)> {
        let mut cs = s.chars();
        let step = cs.next().filter(|c| ('A'..='G').contains(c))?;
        let alter = match cs.next() {
            Some('#') => 1,
            Some('b') => -1,
            _ => 0,
        };
        Some((step, alter, if alter == 0 { 1 } else { 2 }))
    };
    let (step, alter, used) = step_alter(&norm).ok_or_else(bad)?;
    let rest = &norm[used..];
    // the bass: after a slash, a note name (not 6/9)
    let (suffix, bass) = match rest.rfind('/') {
        Some(i) if step_alter(&rest[i + 1..]).is_some_and(|b| b.2 == rest.len() - i - 1) => {
            (&rest[..i], step_alter(&rest[i + 1..]))
        }
        _ => (rest, None),
    };
    const KINDS: &[(&str, &str)] = &[
        ("", "major"),
        ("M", "major"),
        ("maj", "major"),
        ("m", "minor"),
        ("min", "minor"),
        ("-", "minor"),
        ("aug", "augmented"),
        ("+", "augmented"),
        ("dim", "diminished"),
        ("o", "diminished"),
        ("7", "dominant"),
        ("maj7", "major-seventh"),
        ("M7", "major-seventh"),
        ("ma7", "major-seventh"),
        ("m7", "minor-seventh"),
        ("min7", "minor-seventh"),
        ("-7", "minor-seventh"),
        ("dim7", "diminished-seventh"),
        ("o7", "diminished-seventh"),
        ("m7b5", "half-diminished"),
        ("-7b5", "half-diminished"),
        ("min7b5", "half-diminished"),
        ("m7(b5)", "half-diminished"),
        ("aug7", "augmented-seventh"),
        ("+7", "augmented-seventh"),
        ("7#5", "augmented-seventh"),
        ("7+5", "augmented-seventh"),
        ("mmaj7", "major-minor"),
        ("mM7", "major-minor"),
        ("m(maj7)", "major-minor"),
        ("-maj7", "major-minor"),
        ("minmaj7", "major-minor"),
        ("6", "major-sixth"),
        ("maj6", "major-sixth"),
        ("m6", "minor-sixth"),
        ("-6", "minor-sixth"),
        ("min6", "minor-sixth"),
        ("9", "dominant-ninth"),
        ("maj9", "major-ninth"),
        ("M9", "major-ninth"),
        ("m9", "minor-ninth"),
        ("-9", "minor-ninth"),
        ("min9", "minor-ninth"),
        ("11", "dominant-11th"),
        ("maj11", "major-11th"),
        ("m11", "minor-11th"),
        ("-11", "minor-11th"),
        ("13", "dominant-13th"),
        ("maj13", "major-13th"),
        ("m13", "minor-13th"),
        ("-13", "minor-13th"),
        ("sus2", "suspended-second"),
        ("sus", "suspended-fourth"),
        ("sus4", "suspended-fourth"),
        ("5", "power"),
    ];
    let kind_of = |s: &str| KINDS.iter().find(|k| k.0 == s).map(|k| k.1);
    // whole, or a known kind followed by its added and altered degrees
    let mut degrees: Vec<(u32, i8, &str)> = Vec::new();
    let kind = match kind_of(suffix) {
        Some(k) => k,
        None => {
            let mut base = suffix;
            loop {
                let b = base.trim_end_matches(')');
                let mut found = None;
                for (pat, value, alt, ty) in [
                    ("add13", 13, 0, "add"),
                    ("add11", 11, 0, "add"),
                    ("add9", 9, 0, "add"),
                    ("add2", 2, 0, "add"),
                    ("add4", 4, 0, "add"),
                    ("#11", 11, 1, "add"),
                    ("b13", 13, -1, "add"),
                    ("#9", 9, 1, "add"),
                    ("b9", 9, -1, "add"),
                    ("#5", 5, 1, "alter"),
                    ("+5", 5, 1, "alter"),
                    ("b5", 5, -1, "alter"),
                    ("/9", 9, 0, "add"),
                    ("sus4", 4, 0, "sus"),
                    ("sus", 4, 0, "sus"),
                ] {
                    if let Some(r) = b.strip_suffix(pat) {
                        found = Some((r.trim_end_matches('('), value, alt, ty));
                        break;
                    }
                }
                let Some((r, value, alt, ty)) = found else {
                    break;
                };
                degrees.push((value, alt, ty));
                base = r;
                if kind_of(base).is_some() {
                    break;
                }
            }
            // a suspension written after the seventh: 7sus4 is a suspended
            // fourth with the seventh added
            if let Some(i) = degrees.iter().position(|d| d.2 == "sus") {
                degrees.remove(i);
                let seventh = kind_of(base).ok_or_else(bad)?;
                if seventh != "dominant" {
                    return Err(bad());
                }
                degrees.push((7, 0, "add"));
                "suspended-fourth"
            } else {
                kind_of(base).ok_or_else(bad)?
            }
        }
    };
    let alter_xml = |a: i8| {
        if a != 0 {
            format!("<root-alter>{a}</root-alter>")
        } else {
            String::new()
        }
    };
    let mut h = format!(
        "<harmony placement=\"above\"><root><root-step>{step}</root-step>{}</root><kind text=\"{}\">{kind}</kind>",
        alter_xml(alter),
        esc(suffix)
    );
    if let Some((b, a, _)) = bass {
        let ba = if a != 0 {
            format!("<bass-alter>{a}</bass-alter>")
        } else {
            String::new()
        };
        let _ = write!(h, "<bass><bass-step>{b}</bass-step>{ba}</bass>");
    }
    for (value, alt, ty) in degrees.iter().rev() {
        let _ = write!(
            h,
            "<degree><degree-value>{value}</degree-value><degree-alter>{alt}</degree-alter><degree-type>{ty}</degree-type></degree>"
        );
    }
    h.push_str(&st);
    h.push_str("</harmony>");
    Ok(h)
}

/// A note's `<time-modification>`: its tuplets' ratios multiplied, and an alternating
/// tremolo's halving.
fn time_modification(ev: &NoteEv) -> String {
    let (mut a, mut n) = ev
        .tuplets
        .iter()
        .fold((1u32, 1u32), |(a, n), t| (a * t.0, n * t.1));
    if matches!(ev.tremolo, Some((_, "start" | "stop"))) {
        a *= 2;
    }
    let g = gcd(a as i64, n as i64).max(1) as u32;
    (a, n) = (a / g, n / g);
    if (a, n) == (1, 1) && ev.tuplets.is_empty() {
        return String::new();
    }
    format!(
        "<time-modification><actual-notes>{a}</actual-notes><normal-notes>{n}</normal-notes></time-modification>"
    )
}

/// The ends of the tuplets' brackets on a note: outer tuplets open first, inner ones close
/// first; one of a single note opens and closes on it, in that order.
fn tuplet_marks(ev: &NoteEv) -> String {
    let mut no = String::new();
    let nested = ev.tuplets.len() > 1;
    for (lvl, &(a, n, first, _)) in ev.tuplets.iter().enumerate() {
        if first && nested {
            let _ = write!(
                no,
                "<tuplet type=\"start\" number=\"{}\" bracket=\"no\"><tuplet-actual><tuplet-number>{a}</tuplet-number></tuplet-actual><tuplet-normal><tuplet-number>{n}</tuplet-number></tuplet-normal></tuplet>",
                lvl + 1
            );
        } else if first {
            no.push_str("<tuplet type=\"start\" bracket=\"no\"/>");
        }
    }
    for (lvl, &(_, _, _, last)) in ev.tuplets.iter().enumerate().rev() {
        if last && nested {
            let _ = write!(no, "<tuplet type=\"stop\" number=\"{}\"/>", lvl + 1);
        } else if last {
            no.push_str("<tuplet type=\"stop\"/>");
        }
    }
    no
}

fn write_note(
    x: &mut String,
    ev: &NoteEv,
    mv: u32,
    staff: Option<u8>,
    dur: &dyn Fn(Q) -> i64,
    part: &Part,
    // the part's drums by place, the part's own instrument last (empty where it has no drums)
    drums: &[(DrumPlace, String)],
) -> Result<()> {
    let (lang, max_staff) = (part.lang.as_deref(), part.staves);
    if let Some(on) = ev.on_staff {
        match staff {
            Some(_) if on <= max_staff => {}
            _ => bail!(
                "line {}: the note is drawn on staff {on}, and its part has {max_staff}",
                ev.line
            ),
        }
    }
    let st = ev
        .on_staff
        .or(staff)
        .map(|s| format!("<staff>{s}</staff>"))
        .unwrap_or_default();
    match &ev.kind {
        // time with nothing written inside a tuplet: a rest that is not printed, which has
        // the tuplet's ratio and may be an end of its bracket (a <forward> has neither, and a
        // tuplet short of its members is read as another rhythm)
        Kind::Space if !ev.tuplets.is_empty() => {
            let marks = tuplet_marks(ev);
            let notations = if marks.is_empty() {
                String::new()
            } else {
                format!("<notations>{marks}</notations>")
            };
            let _ = writeln!(
                x,
                "      <note print-object=\"no\"><rest/><duration>{}</duration><voice>{mv}</voice><type>{}</type>{}{}{st}{notations}</note>",
                dur(ev.dur),
                type_name(ev.base),
                "<dot/>".repeat(ev.dots as usize),
                time_modification(ev)
            );
            return Ok(());
        }
        Kind::Space => {
            let _ = writeln!(
                x,
                "      <forward><duration>{}</duration><voice>{mv}</voice>{st}</forward>",
                dur(ev.dur)
            );
            return Ok(());
        }
        _ => {}
    }
    // the whole bar's rest: no value of its own, its marks (a fermata, a slur's end) as any rest's
    let bar_rest = ev.kind == Kind::BarRest;
    let pitches: Vec<Option<&Pitch>> = match &ev.kind {
        Kind::Pitches(ps) => ps.iter().map(Some).collect(),
        _ => vec![None],
    };
    for (k, p) in pitches.iter().enumerate() {
        let mut s = String::from("      <note>");
        if let Some(sl) = ev.grace {
            let slash = if sl { " slash=\"yes\"" } else { "" };
            if ev.steal > 0 {
                // after its note: the time it takes is that note's
                let _ = write!(s, "<grace{slash} steal-time-previous=\"{}\"/>", ev.steal);
            } else {
                let _ = write!(s, "<grace{slash}/>");
            }
        }
        if ev.silent {
            s.push_str("<cue/>");
        }
        if k > 0 {
            s.push_str("<chord/>");
        }
        match p {
            Some(p) if ev.unpitched => {
                let _ = write!(
                    s,
                    "<unpitched><display-step>{}</display-step><display-octave>{}</display-octave></unpitched>",
                    p.step, p.octave
                );
            }
            Some(p) => {
                let alter = if p.alter != 0 {
                    format!("<alter>{}</alter>", p.alter)
                } else {
                    String::new()
                };
                let _ = write!(
                    s,
                    "<pitch><step>{}</step>{alter}<octave>{}</octave></pitch>",
                    p.step, p.octave
                );
            }
            None if bar_rest => s.push_str("<rest measure=\"yes\"/>"),
            None => s.push_str("<rest/>"),
        }
        if ev.grace.is_none() {
            let _ = write!(s, "<duration>{}</duration>", dur(ev.dur));
        }
        let (tie_start, tie_stop) = match p {
            Some(p) => (
                p.tie,
                ev.tie_stop.contains(&p.key()) || ev.grace_tie_stop.contains(&p.key()),
            ),
            None => (false, false),
        };
        // (a cue note does not sound, so it has the tie's curve and not its sound)
        if tie_stop && !ev.silent {
            s.push_str("<tie type=\"stop\"/>");
        }
        if tie_start && !ev.silent {
            s.push_str("<tie type=\"start\"/>");
        }
        // in a part with drums each note names its instrument: its place's drum, or the part's
        if let (Some(p), Some(own)) = (p, drums.last()) {
            // (the drum of its head there first, then the place's whatever the head)
            let at = |head| {
                let place = (p.step, p.octave, head);
                drums.iter().find(|d| ev.unpitched && d.0 == place)
            };
            let drum = ev
                .notehead
                .and_then(|h| at(Some(h)))
                .or_else(|| at(None))
                .unwrap_or(own);
            let _ = write!(s, "<instrument id=\"{}\"/>", drum.1);
        }
        let size = if ev.cue { " size=\"cue\"" } else { "" };
        let _ = write!(s, "<voice>{mv}</voice>");
        if !bar_rest {
            let _ = write!(s, "<type{size}>{}</type>", type_name(ev.base));
            for _ in 0..ev.dots {
                s.push_str("<dot/>");
            }
        }
        if let Some(Some((alter, paren))) = ev.accidentals.get(k) {
            let name = match alter {
                -2 => "flat-flat",
                -1 => "flat",
                1 => "sharp",
                2 => "double-sharp",
                _ => "natural",
            };
            let par = match (p.is_some_and(|p| p.bracket), *paren) {
                (true, _) => " bracket=\"yes\"",
                (false, true) => " parentheses=\"yes\"",
                (false, false) => "",
            };
            let _ = write!(s, "<accidental{par}>{name}</accidental>");
        }
        s.push_str(&time_modification(ev));
        if let Some(stem) = ev.stem {
            if p.is_some() {
                let _ = write!(s, "<stem>{stem}</stem>");
            }
        }
        let artificial = ev.articulations.iter().any(|a| a == "harmonic:artificial");
        let filled = match ev.head_fill {
            Some(true) => " filled=\"yes\"",
            Some(false) => " filled=\"no\"",
            None => "",
        };
        if let (Some(h), Some(_)) = (ev.notehead, p) {
            let _ = write!(s, "<notehead{filled}>{h}</notehead>");
        } else if ev.head_fill.is_some() && p.is_some() {
            let _ = write!(s, "<notehead{filled}>normal</notehead>");
        } else if artificial && k == 1 {
            // the note touched is printed as a diamond
            s.push_str("<notehead>diamond</notehead>");
        }
        s.push_str(&st);
        if k == 0 {
            for (lvl, b) in ev.beams.iter().enumerate() {
                let t = match b {
                    BeamMark::Begin => "begin",
                    BeamMark::Continue => "continue",
                    BeamMark::End => "end",
                    BeamMark::ForwardHook => "forward hook",
                    BeamMark::BackwardHook => "backward hook",
                };
                let _ = write!(s, "<beam number=\"{}\">{t}</beam>", lvl + 1);
            }
        }
        // notations
        let mut no = String::new();
        if tie_stop {
            no.push_str("<tied type=\"stop\"/>");
        }
        if tie_start {
            no.push_str("<tied type=\"start\"/>");
        }
        // (left to ring: a tie's curve from each of its notes, landing on none)
        if p.is_some() && ev.articulations.iter().any(|a| a == "let-ring") {
            no.push_str("<tied type=\"let-ring\"/>");
        }
        if k == 0 {
            no.push_str(&tuplet_marks(ev));
            if ev.gliss_stop {
                let _ = write!(
                    no,
                    "<glissando type=\"stop\" number=\"{}\"/>",
                    ev.gliss_nums.0
                );
            }
            if ev.gliss_start {
                let _ = write!(
                    no,
                    "<glissando type=\"start\" number=\"{}\" line-type=\"wavy\">gliss.</glissando>",
                    ev.gliss_nums.1
                );
            }
            for n in &ev.slur_stop_nums {
                let _ = write!(no, "<slur type=\"stop\" number=\"{n}\"/>");
            }
            for n in &ev.slur_start_nums {
                let _ = write!(no, "<slur type=\"start\" number=\"{n}\"/>");
            }
            let arts: Vec<&str> = ev
                .articulations
                .iter()
                .map(String::as_str)
                .filter(|a| ARTICULATIONS.contains(a))
                .collect();
            if !arts.is_empty() {
                no.push_str("<articulations>");
                for a in arts {
                    let _ = write!(no, "<{a}/>");
                }
                no.push_str("</articulations>");
            }
            let orns: Vec<&str> = ev
                .articulations
                .iter()
                .map(String::as_str)
                .filter(|a| ORNAMENTS.contains(a))
                .collect();
            let trem = ev
                .tremolo
                .map(|(k, ty)| format!("<tremolo type=\"{ty}\">{k}</tremolo>"))
                .unwrap_or_default();
            // a trill's wavy line: the end of one from an earlier note first, then after the
            // trill sign the start of this note's, and its end where it is this note's alone
            let wavy = |ty: &str, k: u8| format!("<wavy-line type=\"{ty}\" number=\"{k}\"/>");
            let wavy_end = if ev.wavy_stop {
                wavy("stop", ev.wavy_nums.1)
            } else {
                String::new()
            };
            if orns.is_empty() && !(trem.is_empty() && wavy_end.is_empty()) {
                let _ = write!(no, "<ornaments>{trem}{wavy_end}</ornaments>");
            }
            if !orns.is_empty() {
                no.push_str("<ornaments>");
                no.push_str(&trem);
                no.push_str(&wavy_end);
                // an accidental-mark belongs to the ornament before it: the turn's go right after the turn
                for a in orns {
                    let _ = write!(no, "<{a}/>");
                    if a == "trill-mark" && (ev.wavy_start || ev.wavy_whole) {
                        no.push_str(&wavy("start", ev.wavy_nums.0));
                    }
                    if a == "trill-mark" && ev.wavy_whole {
                        no.push_str(&wavy("stop", ev.wavy_nums.1));
                    }
                    if a != "turn" {
                        continue;
                    }
                    for mark in ev
                        .articulations
                        .iter()
                        .filter_map(|a| a.strip_prefix("accidental-mark:"))
                    {
                        if let Some((place, what)) = mark.split_once(':') {
                            let _ = write!(
                                no,
                                "<accidental-mark placement=\"{place}\">{what}</accidental-mark>"
                            );
                        }
                    }
                }
                no.push_str("</ornaments>");
            }
            if ev.articulations.iter().any(|a| a == "fermata") {
                no.push_str("<fermata type=\"upright\"/>");
            }
            // (under the note, or of another shape: `fermata:TYPE:SHAPE`)
            for f in ev
                .articulations
                .iter()
                .filter_map(|a| a.strip_prefix("fermata:"))
            {
                let (ty, shape) = f.split_once(':').unwrap_or((f, ""));
                if shape.is_empty() {
                    let _ = write!(no, "<fermata type=\"{ty}\"/>");
                } else {
                    let _ = write!(no, "<fermata type=\"{ty}\">{shape}</fermata>");
                }
            }
        }
        // fingering: one for the note, or the chord note's own
        let finger = match ev.fingers.as_slice() {
            [] => None,
            [f] if k == 0 => Some(*f),
            [_] => None,
            fs => fs.get(k).copied(),
        };
        let mut tech = String::new();
        if let Some(f) = finger {
            let _ = write!(tech, "<fingering>{f}</fingering>");
        }
        // one for the note, or the chord note's own (a chord's low to high)
        let own = |all: &str, sep: Option<char>| -> Option<String> {
            let each: Vec<&str> = match sep {
                Some(c) => all.split(c).collect(),
                None => all.split("").filter(|d| !d.is_empty()).collect(),
            };
            match each.as_slice() {
                [one] => (k == 0).then(|| (*one).to_owned()),
                many => many.get(k).map(|d| (*d).to_owned()),
            }
        };
        for a in ev.articulations.iter().filter(|_| p.is_some()) {
            if TECHNICAL.contains(&a.as_str()) {
                if k == 0 {
                    let _ = write!(tech, "<{a}/>");
                }
            } else if a == "harmonic" {
                tech.push_str("<harmonic><natural/></harmonic>");
            } else if a == "harmonic:artificial" {
                let which = ["base-pitch", "touching-pitch", "sounding-pitch"][k.min(2)];
                let _ = write!(tech, "<harmonic><artificial/><{which}/></harmonic>");
            } else if let Some(n) = a.strip_prefix("string:").and_then(|d| own(d, None)) {
                let _ = write!(tech, "<string>{n}</string>");
            } else if let Some(n) = a.strip_prefix("fret:").and_then(|d| own(d, Some(','))) {
                let _ = write!(tech, "<fret>{n}</fret>");
            }
        }
        if !tech.is_empty() {
            let _ = write!(no, "<technical>{tech}</technical>");
        }
        if ev.articulations.iter().any(|a| a == "arpeggiate") && p.is_some() {
            no.push_str("<arpeggiate/>");
        }
        if !no.is_empty() {
            let _ = write!(s, "<notations>{no}</notations>");
        }
        if k == 0 {
            for (verse, l) in &ev.lyrics {
                // the verse's own language, else its part's: said on each <text> (the schema has
                // no language on <lyric>)
                let lang = l
                    .lang
                    .as_deref()
                    .or(lang)
                    .map(|l| format!(" xml:lang=\"{}\"", esc(l)))
                    .unwrap_or_default();
                let _ = write!(s, "<lyric number=\"{verse}\">");
                let parts: Vec<&str> = l.text.split('_').collect();
                for (i, t) in parts.iter().enumerate() {
                    if i > 0 {
                        s.push_str("<elision>\u{203F}</elision>");
                    } else {
                        let _ = write!(s, "<syllabic>{}</syllabic>", l.syllabic);
                    }
                    let t = t.replace(LYRIC_UNDERSCORE, "_");
                    let _ = write!(s, "<text{lang}>{}</text>", esc(&t));
                }
                if l.extend {
                    s.push_str("<extend/>");
                }
                s.push_str("</lyric>");
            }
        }
        s.push_str("</note>\n");
        x.push_str(&s);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEAD: &str = "title: Test\ncomposer: Nobody\npart V \"Voice\" voice lang=it\npart P \"Piano\" piano\nkey -2 major\ntime 2/4\n";

    fn ok(body: &str) -> String {
        compile(&format!("{HEAD}{body}"))
            .map(|c| c.musicxml)
            .unwrap_or_else(|e| panic!("{e:#}"))
    }

    /// With `FMN_KEEP` naming a folder, every score the tests compile is kept there with its
    /// MusicXML, for `tools/validate` to check (the structure, and the trip through MuseScore).
    pub(super) fn keep(text: &str, musicxml: &str) {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static N: AtomicUsize = AtomicUsize::new(0);
        let Some(dir) = std::env::var_os("FMN_KEEP") else {
            return;
        };
        let dir = std::path::PathBuf::from(dir);
        let name = std::thread::current()
            .name()
            .unwrap_or("test")
            .replace("::", ".");
        let k = N.fetch_add(1, Ordering::Relaxed);
        let _ = std::fs::write(dir.join(format!("{name}.{k}.fmn")), text);
        let _ = std::fs::write(dir.join(format!("{name}.{k}.musicxml")), musicxml);
    }

    fn err(body: &str) -> String {
        match compile(&format!("{HEAD}{body}")) {
            Ok(_) => panic!("compiled"),
            Err(e) => format!("{e:#}"),
        }
    }

    #[test]
    fn jumps_and_endings_play_in_their_order() {
        let bar = |n: u32, extra: &str| format!("bar {n}\n{extra}V: R\nP.1: R\nP.2: R\n");
        // 1 |: 2 [1. 3 :|] [2. 4] segno 5, To Coda 6, D.S. al Coda 7 || coda 8, 9
        let body = [
            bar(1, ""),
            bar(2, "barline repeat-start\n"),
            bar(3, "ending 1\nbarline repeat-end\n"),
            bar(4, "ending 2\n"),
            bar(5, "jump segno\n"),
            bar(6, "jump to-coda\n"),
            bar(7, "jump ds-al-coda\nbarline double\n"),
            bar(8, "jump coda\n"),
            bar(9, "barline final\n"),
        ]
        .concat();
        let x = ok(&body);
        assert!(x.contains("<words>D.S. al Coda</words>"));
        assert!(x.contains("<ending number=\"1\" type=\"stop\"/>"));
        assert!(x.contains("<ending number=\"2\" type=\"discontinue\"/>"));
        let score = readback::parse_str(&x).unwrap();
        let b = &score.bars;
        assert!(b[4].segno && b[5].to_coda && b[6].dal_segno && b[7].coda);
        assert_eq!(b[2].ending, Some(vec![1]));
        let order: Vec<usize> = score
            .playback_order()
            .unwrap()
            .iter()
            .map(|i| i + 1)
            .collect();
        assert_eq!(order, [1, 2, 3, 2, 4, 5, 6, 7, 5, 6, 8, 9]);
        assert!(err("bar 1\njump dsx\nV: R\nP.1: R\nP.2: R\n").contains("unknown jump"));
    }

    #[test]
    fn chord_symbols_rehearsal_marks_and_figures_are_written() {
        let x = ok("bar 1\nV: \\mark:A \\chord:Cm7 f4/4 \\chord:F#7b9/C# g4\nV lyrics: a b\nP.1: \\chord:Bb/D <d4 f4>/4 \\chord:C6/9 <d4 f4>\nP.2: \\fig:6/4 bf2/4 \\fig:#6/_ bf2\n");
        assert!(x.contains("<rehearsal>A</rehearsal>"));
        assert!(x.contains("<kind text=\"m7\">minor-seventh</kind>"));
        assert!(
            x.contains("<figure><prefix>sharp</prefix><figure-number>6</figure-number></figure>")
        );
        let score = readback::parse_str(&x).unwrap();
        assert_eq!(score.bars[0].rehearsal.as_deref(), Some("A"));
        let h = &score.bars[0].harmonies;
        let c = h
            .iter()
            .find(|h| h.beat == 0.0 && h.kind == "minor-seventh")
            .unwrap();
        assert_eq!(c.root, 0);
        let f = h.iter().find(|h| h.kind == "dominant").unwrap();
        assert_eq!((f.root, f.bass, f.beat), (6, Some(1), 1.0));
        assert!(x.contains("<degree><degree-value>9</degree-value><degree-alter>-1</degree-alter><degree-type>add</degree-type></degree>"));
        // 6/9 is a sixth chord with the ninth, not over a bass
        assert!(x.contains("<kind text=\"6/9\">major-sixth</kind>"));
        assert!(
            err("bar 1\nV: \\chord:H7 f4/2\nV lyrics: a\nP.1: R\nP.2: R\n")
                .contains("chord symbol")
        );
        assert!(
            err("bar 1\nV: \\chord:Cxyz f4/2\nV lyrics: a\nP.1: R\nP.2: R\n")
                .contains("chord symbol")
        );
    }

    #[test]
    fn the_pedal_goes_down_and_up() {
        let x = ok("bar 1\nV: R\nP.1: R\nP.2: \\ped bf2/4 \\ped^ bf2\nbar 2\nV: R\nP.1: R\nP.2: bf2/4 \\ped* r\n");
        assert!(x.contains("<pedal type=\"start\" line=\"no\"/>"));
        assert!(x.contains("<pedal type=\"change\" line=\"no\"/>"));
        let ev = readback::parse_events(&x).unwrap();
        let downs: Vec<(usize, bool)> = ev.pedals.iter().map(|p| (p.bar, p.down)).collect();
        assert_eq!(downs, [(0, true), (0, false), (0, true), (1, false)]);
    }

    #[test]
    fn an_ottava_sounds_where_it_says() {
        // printed c5 under 8va sounds c6; the line runs into the next bar
        let x = ok("bar 1\nV: R\nP.1: c5/4 \\8va c5\nP.2: R\nbar 2\nV: R\nP.1: c5/4 \\loco c5\nP.2: \\8vb c3/2 \\loco\n");
        assert!(x.contains("<octave-shift type=\"down\" size=\"8\"/>"));
        // (the second line at once in the part takes a number of its own)
        assert!(x.contains("<octave-shift type=\"up\" size=\"8\" number=\"2\"/>"));
        assert!(x.contains("<octave-shift type=\"stop\" size=\"8\"/>"));
        assert!(x.contains("<octave-shift type=\"stop\" size=\"8\" number=\"2\"/>"));
        let ev = readback::parse_events(&x).unwrap();
        let mut top: Vec<(usize, u8)> = ev
            .notes
            .iter()
            .filter(|n| n.part == 1 && n.staff == 1)
            .map(|n| (n.bar, n.pitch))
            .collect();
        top.sort();
        assert_eq!(top, [(0, 72), (0, 84), (1, 72), (1, 84)]);
        let low: Vec<u8> = ev
            .notes
            .iter()
            .filter(|n| n.part == 1 && n.staff == 2)
            .map(|n| n.pitch)
            .collect();
        assert_eq!(low, [36]);
        assert!(err("bar 1\nV: R\nP.1: \\8va c5/2\nP.2: R\n").contains("never closed"));
        assert!(err("bar 1\nV: R\nP.1: \\loco c5/2\nP.2: R\n").contains("ends no ottava"));
    }

    #[test]
    fn fingering_tremolos_glissandos_and_cross_staff_notes() {
        let x = ok("bar 1\nV: f4/4-gliss f5\nV lyrics: a b\nP.1: <d4 f4>/4-f13 c5-trem3-f2\nP.2: bf2/4-trem2= d3 c3/4@1\nbar 2\nV: f4/2\nV lyrics: c\nP.1: R\nP.2: R\n");
        assert!(x.contains("<technical><fingering>1</fingering></technical>"));
        assert!(x.contains("<technical><fingering>3</fingering></technical>"));
        assert!(x.contains("<tremolo type=\"single\">3</tremolo>"));
        assert!(x.contains("<tremolo type=\"start\">2</tremolo>"));
        assert!(x.contains("<tremolo type=\"stop\">2</tremolo>"));
        assert!(x.contains(
            "<glissando type=\"start\" number=\"1\" line-type=\"wavy\">gliss.</glissando>"
        ));
        assert!(x.contains("<glissando type=\"stop\" number=\"1\"/>"));
        let ev = readback::parse_events(&x).unwrap();
        // the cross-staff note is in the lower staff's voice, drawn on the upper
        assert!(ev
            .notes
            .iter()
            .any(|n| n.part == 1 && n.pitch == 48 && n.staff == 1));
        // the alternating tremolo's two quarters share one quarter's time
        let bf: Vec<&_> = ev
            .notes
            .iter()
            .filter(|n| n.part == 1 && n.pitch == 46)
            .collect();
        let d: Vec<_> = ev
            .notes
            .iter()
            .filter(|n| n.part == 1 && n.pitch == 50)
            .collect();
        assert_eq!(bf[0].duration, d[0].duration);
        assert_eq!(d[0].onset, bf[0].duration);
        assert!(err("bar 1\nV: f4/2-gliss\nV lyrics: a\nP.1: R\nP.2: R\n").contains("glissando"));
        assert!(err("bar 1\nV: f4/2@2\nV lyrics: a\nP.1: R\nP.2: R\n").contains("drawn on staff 2"));
        assert!(err("bar 1\nV: R\nP.1: <d4 f4>/2-f123\nP.2: R\n").contains("one finger"));
    }

    #[test]
    fn tuplets_nest() {
        // a triplet of quarters, its middle one a triplet of eighths
        let x = ok("bar 1\nV: R\nP.1: 3:2{ c5/4 3:2{ d5/8 e5 f5 } g5/4 }\nP.2: R\n");
        assert!(x.contains("<actual-notes>9</actual-notes><normal-notes>4</normal-notes>"));
        assert!(x.contains("<tuplet type=\"start\" number=\"2\" bracket=\"no\">"));
        let ev = readback::parse_events(&x).unwrap();
        let mut ns: Vec<(i64, i64)> = ev
            .notes
            .iter()
            .filter(|n| n.part == 1 && n.staff == 1)
            .map(|n| (n.onset, n.duration))
            .collect();
        ns.sort();
        let q = ns[0].1 * 3 / 2; // a quarter
                                 // 2/3 + three of 2/9 + 2/3 = 2 quarters
        assert!((ns.iter().map(|n| n.1).sum::<i64>() - 2 * q).abs() <= 3);
        assert!((ns[1].1 * 3 - ns[0].1).abs() <= 3);
        assert!(
            err("bar 1\nV: R\nP.1: 3:2{ c5/4 3:2{ d5/8 e5 f5 g5/4 }\nP.2: R\n")
                .contains("still open")
        );
    }

    #[test]
    fn a_bar_compiles_and_reads_back() {
        let x = ok("bar 1\nV: f4/8 g4 a4 bf4\nV lyrics: Voi che sa- pe-\nP.1: <d4 f4>/4 <d4 f4>\nP.2: bf2/2\n");
        let score = readback::parse_str(&x).unwrap();
        assert_eq!(score.bars.len(), 1);
        let events = readback::parse_events(&x).unwrap();
        assert_eq!(events.parts, 2);
        assert!(x.contains("<syllabic>begin</syllabic><text xml:lang=\"it\">sa</text>"));
        assert!(x.contains("<syllabic>middle</syllabic><text xml:lang=\"it\">pe</text>"));
        assert!(x.contains("xml:lang=\"it\""));
        // in B flat a bf shows nothing
        assert!(!x.contains("<accidental>"));
        assert!(x.contains("<beam number=\"1\">begin</beam>"));
    }

    #[test]
    fn a_turn_carries_the_accidental_printed_under_or_over_it() {
        let x =
            ok("bar 1\nV: f4/4-turnsharp g4-flatturn\nV lyrics: a b\nP.1: <d4 f4>/2\nP.2: bf2/2\n");
        assert!(x.contains("<ornaments><turn/><accidental-mark placement=\"below\">sharp</accidental-mark></ornaments>"));
        assert!(x.contains("<ornaments><turn/><accidental-mark placement=\"above\">flat</accidental-mark></ornaments>"));
        // the accidental is the ornament's: the note itself shows none
        assert!(!x.contains("<accidental>"));
        // both accidentals on one turn; and a trill beside it keeps clear of the turn's mark
        let y =
            ok("bar 1\nV: f4/2-turnsharp-flatturn-tr\nV lyrics: a\nP.1: <d4 f4>/2\nP.2: bf2/2\n");
        assert!(y.contains("<ornaments><turn/><accidental-mark placement=\"below\">sharp</accidental-mark><accidental-mark placement=\"above\">flat</accidental-mark><trill-mark/></ornaments>"));
        assert!(
            err("bar 1\nV: f4/2-turnsharpish\nP.1: <d4 f4>/2\nP.2: bf2/2\n")
                .contains("unknown mark")
        );
    }

    #[test]
    fn a_bar_too_long_is_refused_with_its_number() {
        let e = err("bar 1\nV: f4/4 g4 a4\n");
        assert!(e.contains("bar 1"), "{e}");
        assert!(e.contains("lasts 3 quarter(s)"), "{e}");
    }

    #[test]
    fn lyrics_must_fit_the_sung_notes() {
        let e = err("bar 1\nV: f4/4 g4\nV lyrics: Voi che sa-\n");
        assert!(e.contains("3 lyric token(s) for 2 sung note(s)"), "{e}");
    }

    #[test]
    fn a_tie_must_land_on_its_pitch() {
        let e = err("bar 1\nV: f4/2~\nbar 2\nV: g4/2\n");
        assert!(e.contains("wants f4"), "{e}");
        let x = ok("bar 1\nV: f4/2~\nV lyrics: Voi\nbar 2\nV: f4/4 g4\nV lyrics: che\n");
        assert!(x.contains("<tie type=\"stop\"/>"));
    }

    #[test]
    fn accidentals_follow_the_key_and_the_bar() {
        // B natural in B flat shows, the second B natural in the bar does not,
        // and the B flat after it shows its flat again
        let x = ok("bar 1\nV: b4/8 b4 bf4 bf4\n");
        assert_eq!(x.matches("<accidental>natural</accidental>").count(), 1);
        assert_eq!(x.matches("<accidental>flat</accidental>").count(), 1);
        // and a new bar starts from the key again
        let x = ok("bar 1\nV: e4/2\nbar 2\nV: e4/2\n");
        assert_eq!(x.matches("<accidental>natural</accidental>").count(), 2);
    }

    #[test]
    fn sixteenths_get_two_beams_and_triplets_fit() {
        let x = ok("bar 1\nV: f4/16 g4 a4 bf4 3:2{ c5/8 d5 ef5 }\n");
        assert!(x.contains("<beam number=\"2\">begin</beam>"));
        assert!(x.contains("<actual-notes>3</actual-notes>"));
    }

    #[test]
    fn apostrophes_are_straight() {
        let x = ok("bar 1\nV: f4/8 g4 a4 bf4\nV lyrics: s\u{2019}io l\u{02BC}ho ch'io nel\n");
        assert!(x.contains("<text xml:lang=\"it\">s'io</text>"));
        assert!(x.contains("<text xml:lang=\"it\">l'ho</text>"));
        assert!(x.contains("<text xml:lang=\"it\">ch'io</text>"));
        assert!(!x.contains('\u{2019}'));
    }

    #[test]
    fn melisma_and_elision() {
        let x = ok("bar 1\nV: f4/8 g4 a4 bf4\nV lyrics: co- sa_è a- mor\nbar 2\nV: c5/8( d5) r/4\nV lyrics: Voi _\n");
        assert!(x.contains("<text xml:lang=\"it\">sa</text><elision>\u{203F}</elision><text xml:lang=\"it\">è</text>"));
        assert!(x.contains("<text xml:lang=\"it\">Voi</text><extend/>"));
    }

    #[test]
    fn a_syllable_holds_the_marks_the_format_reads_after_a_backslash() {
        // two words under one note, a literal underscore, asterisk, sharp and hyphen
        let x = ok("bar 1\nV: f4/8 g4 a4 bf4\nV lyrics: to\\ the a\\_b \\* \\#1\nbar 2\nV: c5/4 d5\nV lyrics: x\\- y\\\\z-\nbar 3\nV: c5/2\nV lyrics: end\n");
        for text in ["to the", "a_b", "*", "#1", "x-", "y\\z"] {
            assert!(
                x.contains(&format!("<text xml:lang=\"it\">{text}</text>")),
                "{text}: {x}"
            );
        }
        assert!(!x.contains("<elision>"));
        // `x\-` ends its word, `y\\z-` goes on
        assert!(x.contains("<syllabic>single</syllabic><text xml:lang=\"it\">x-</text>"));
        assert!(x.contains("<syllabic>begin</syllabic><text xml:lang=\"it\">y\\z</text>"));
        // without a backslash every token is as it was
        let x = ok("bar 1\nV: f4/8 g4 a4 bf4\nV lyrics: co- sa_è * mor\n");
        assert!(x.contains("<text xml:lang=\"it\">sa</text><elision>\u{203F}</elision><text xml:lang=\"it\">è</text>"));
        assert_eq!(x.matches("<lyric ").count(), 3);
    }

    #[test]
    fn a_note_left_to_ring() {
        // a tie's curve after a note that lands on no other (laissez vibrer): as MuseScore
        // writes it, `<tied type="let-ring"/>` with no `<tie>`, on each note of a chord
        let x = ok("bar 1\nP.1: c5/4-lv <d4 f4>/4-lv\nP.2: R\n");
        assert_eq!(
            x.matches("<notations><tied type=\"let-ring\"/></notations>")
                .count(),
            3
        );
        assert!(!x.contains("<tie "));
        // the bar after is free of it: nothing is tied over, and the note after rings anew
        ok("bar 1\nP.1: c5/2-lv\nP.2: R\nbar 2\nP.1: d5/2\nP.2: R\n");
        assert!(err("bar 1\nP.1: r/2-lv\n").contains("a rest does not ring on"));
    }

    #[test]
    fn a_missing_staff_rests_and_a_pickup_is_short() {
        let x = ok("bar 0 pickup\nV: f4/8\nV lyrics: Voi\nbar 1\nV: f4/2\n");
        assert!(x.contains("<measure number=\"0\" implicit=\"yes\">"));
        assert!(x.contains("<rest measure=\"yes\"/>"));
    }

    #[test]
    fn a_mark_after_a_bar_s_rest_in_a_short_bar_stands_at_its_end() {
        // the voice rests a bar that the piano makes a quarter long: the pedal's end
        // after the rest is at one quarter, not at the time's two
        let x = ok("bar 1\nV: c5/2\nP.1: c4/2\nP.2: c3/2\nbar 2 short\nV: \\ped R \\ped*\nP.1: c4/4\nP.2: c3/4\n");
        assert_eq!(x.matches("<pedal ").count(), 2);
    }

    #[test]
    fn hairpins_and_slurs_must_close() {
        assert!(err("bar 1\nV: \\< f4/2\n").contains("never closed"));
        assert!(err("bar 1\nV: f4/4( g4\n").contains("never ends"));
    }

    #[test]
    fn slurs_open_together_take_their_own_numbers() {
        let x = ok("bar 1\nP.1: c5/4 d5(\nP.2: c3/4 e3(\nbar 2\nP.1: f5/2)\nP.2: c3/2)\n");
        assert!(x.contains("<slur type=\"start\" number=\"1\"/>"));
        assert!(x.contains("<slur type=\"start\" number=\"2\"/>"));
        assert_eq!(x.matches("<slur ").count(), 4);
    }

    #[test]
    fn a_grace_note_neither_splits_a_beam_nor_sets_the_duration() {
        let x = ok("bar 1\nV: c5/8 g:e5/16 d5 ef5 f5\n");
        // the four eighths still beam as two pairs, and d5 stays an eighth
        assert_eq!(x.matches("<beam number=\"1\">begin</beam>").count(), 2);
        assert_eq!(x.matches("<type>eighth</type>").count(), 4);
        assert!(
            err("bar 1\nV: c5/8 g:e5 d5 ef5 f5\n").contains("grace note gives its own duration")
        );
    }

    #[test]
    fn grace_notes_after_their_note_take_a_share_of_it() {
        // a trilled half note and its two closing sixteenths, then the next bar's
        let x = ok("bar 1\nV: d5/2-tr ga:c5/16 ga:d5/16\nbar 2\nV: e5/2\n");
        assert_eq!(x.matches("<grace steal-time-previous=\"25\"/>").count(), 2);
        // written after the half note, before the next
        let half = x.find("<type>half</type>").unwrap();
        let grace = x.find("<grace steal").unwrap();
        let last = x.rfind("<step>E</step>").unwrap();
        assert!(half < grace && grace < last);
        // the bar's last note may have them too
        let x = ok("bar 1\nV: c5/2-tr gsa:b4/16\n");
        assert!(x.contains("<grace slash=\"yes\" steal-time-previous=\"12\"/>"));
        assert!(err("bar 1\nV: ga:c5/16 c5/2\n").contains("follows a note"));
        assert!(err("bar 1\nV: r/4 ga:c5/16 c5/4\n").contains("follows a note"));
    }

    #[test]
    fn a_bar_s_rest_in_a_pickup_lasts_as_long_as_its_other_voices() {
        let x = ok("bar 0 pickup\nV: c5/8\nP.1: R\nP.2: c3/8\nbar 1\nV: c5/2\nP.1: R\nP.2: R\n");
        // the pickup is an eighth long in every voice, the rest's too
        assert!(x.contains("<rest measure=\"yes\"/><duration>"));
        assert!(err("bar 0 pickup\nV: c5/8\nP.1: c4/4\nP.2: R\n").contains("other voices"));
    }

    #[test]
    fn a_note_or_rest_may_be_printed_small() {
        let x = ok("bar 1
V: c5/8-cue <d5 f5>/8-cue r/4-cue
bar 2
V: e5/4 g5/4-cue
");
        assert_eq!(x.matches("<type size=\"cue\">eighth</type>").count(), 3);
        assert_eq!(x.matches("<type size=\"cue\">quarter</type>").count(), 2);
        assert_eq!(x.matches("<type>quarter</type>").count(), 1);
        assert!(x.contains(
            "<rest/><duration>2</duration><voice>1</voice><type size=\"cue\">quarter</type>"
        ));
        assert!(err("bar 1
V: c5/4 s/4-cue
")
        .contains("only a note or a rest"));
    }

    #[test]
    fn a_notehead_may_be_an_x() {
        let x = ok("bar 1\nV: c5/8-head:x d5-head:diamond <e5 g5>/4-head:x\n");
        assert_eq!(x.matches("<notehead>x</notehead>").count(), 3);
        assert_eq!(x.matches("<notehead>diamond</notehead>").count(), 1);
        assert!(err("bar 1\nV: c5/2-head:blob\n").contains("unknown notehead"));
        assert!(err("bar 1\nV: r/2-head:x\n").contains("no notehead"));
    }

    #[test]
    fn a_slur_from_an_appoggiatura_to_its_note() {
        let x = ok("bar 1\nV: g:bf4/8( a4/4) r\nV lyrics: rò\n");
        assert_eq!(x.matches("<slur ").count(), 2);
    }

    #[test]
    fn eighths_beam_in_four_eight_and_three_sixteen() {
        let c = compile("part V \"V\" voice\ntime 4/8\nbar 1\nV: c5/8 d5 e5 f5\n").unwrap();
        assert_eq!(
            c.musicxml
                .matches("<beam number=\"1\">begin</beam>")
                .count(),
            2
        );
        let c = compile("part V \"V\" voice\ntime 3/16\nbar 1\nV: c5/16 d5 e5\n").unwrap();
        assert_eq!(
            c.musicxml
                .matches("<beam number=\"1\">begin</beam>")
                .count(),
            1
        );
    }

    #[test]
    fn a_chord_partly_tied_over_takes_a_syllable() {
        ok("bar 1\nV: <c5 e5~>/4 <d5 e5>\nV lyrics: Voi che\n");
    }

    #[test]
    fn a_pickup_bars_empty_staff_shows_its_rest() {
        let x = ok("bar 0 pickup\nV: f4/8\nV lyrics: Voi\nbar 1\nV: f4/2\n");
        assert!(!x.contains("<forward>"));
    }

    /// A score in C with the parts the tests of own keys and times need.
    fn own(head: &str, body: &str) -> Result<String> {
        compile(&format!(
            "part V \"Voice\" voice\npart P \"Piano\" piano\n{head}{body}"
        ))
        .map(|c| c.musicxml)
    }

    /// The part's MusicXML: `part(&x, 2)` is the second part's.
    fn part(x: &str, n: usize) -> &str {
        let from = x.find(&format!("<part id=\"P{n}\">")).unwrap();
        &x[from..from + x[from..].find("</part>").unwrap()]
    }

    #[test]
    fn a_part_has_a_time_of_its_own() {
        // a piano in 6/8 under a voice in 2/4: each part's bars are its own time's length
        let x = own(
            "time 2/4\ntime P 6/8\n",
            "bar 1\nV: c5/4 d5\nP.1: c4/8 d4 e4 f4 g4 a4\nP.2: c3/4. c3\n\
             bar 2\ntime P.2 2/4\nV: c5/2\nP.1: c4/4. c4\nP.2: c3/4 c3\n",
        )
        .unwrap();
        assert!(part(&x, 1).contains("<time><beats>2</beats><beat-type>4</beat-type></time>"));
        assert!(!part(&x, 1).contains("<beats>6</beats>"));
        assert!(part(&x, 2).contains(
            "<key><fifths>0</fifths><mode>major</mode></key><time><beats>6</beats><beat-type>8</beat-type></time><staves>2</staves>"
        ));
        // from bar 2 the lower staff alone is in 2/4
        assert!(part(&x, 2).contains(
            "<attributes><time number=\"2\"><beats>2</beats><beat-type>4</beat-type></time></attributes>"
        ));
        // 6/8 beams in threes
        assert_eq!(
            part(&x, 2)
                .matches("<beam number=\"1\">begin</beam>")
                .count(),
            2
        );
        // read back, the piano's bar lasts as long as the voice's: its fourth eighth is on
        // the second quarter
        let ev = readback::parse_events(&x).unwrap();
        let f4 = ev
            .notes
            .iter()
            .find(|n| n.part == 1 && n.pitch == 65)
            .unwrap();
        let d5 = ev
            .notes
            .iter()
            .find(|n| n.part == 0 && n.pitch == 74)
            .unwrap();
        assert_eq!((f4.onset, d5.onset), (960, 960));
        assert_eq!(ev.bar_ticks, [1920, 1920]);
        // each voice is checked against its own part's (or staff's) time
        let e = own("time 2/4\ntime P 6/8\n", "bar 1\nV: c5/4 d5 e5\n").unwrap_err();
        assert!(format!("{e:#}").contains("V.1/1 lasts 3 quarter(s), the bar 2 quarter(s) (2/4)"));
        let e = own("time 2/4\ntime P 6/8\n", "bar 1\nP.1: c5/4 d5\n").unwrap_err();
        assert!(format!("{e:#}").contains("P.1/1 lasts 2 quarter(s), the bar 3 quarter(s) (6/8)"));
        // a pickup: the voices under one time agree, and a staff with no line rests in
        // proportion (an eighth of 2/4 is a dotted eighth of 6/8)
        let x = own(
            "time 2/4\ntime P 6/8\n",
            "bar 0 pickup\nV: c5/8\nP.1: c4/8.\nbar 1\nV: c5/2\n",
        )
        .unwrap();
        assert!(part(&x, 2)
            .contains("<rest/><duration>3</duration><voice>5</voice><type>eighth</type><dot/>"));
        let e = own(
            "time 2/4\ntime P 6/8\n",
            "bar 0 pickup\nV: c5/8\nP.1: c4/8.\nP.2: c3/8\nbar 1\nV: c5/2\n",
        )
        .unwrap_err();
        assert!(format!("{e:#}").contains("other voices"));
        // the score's time in a bar is every part's again
        let x = own(
            "time 2/4\ntime P 6/8\n",
            "bar 1\nV: c5/2\nbar 2\ntime 3/4\nV: c5/2.\nP.1: c4/2.\n",
        )
        .unwrap();
        assert!(part(&x, 2).contains("<time><beats>3</beats><beat-type>4</beat-type></time>"));
        assert!(format!(
            "{:#}",
            own("time 2/4\ntime X 6/8\n", "bar 1\nV: c5/2\n").unwrap_err()
        )
        .contains("no part \"X\""));
    }

    #[test]
    fn the_signs_for_common_and_cut_time() {
        let x = own(
            "time common\n",
            "bar 1\nV: c5/1\nbar 2\ntime cut\nV: c5/1\n",
        )
        .unwrap();
        assert!(
            x.contains("<time symbol=\"common\"><beats>4</beats><beat-type>4</beat-type></time>")
        );
        assert!(x.contains("<time symbol=\"cut\"><beats>2</beats><beat-type>2</beat-type></time>"));
    }

    #[test]
    fn a_part_and_a_staff_have_a_key_of_their_own() {
        // a clarinet in B flat reads two sharps more; the piano's lower staff has no signature
        let x = compile(
            "part C \"Clarinet\"\npart P \"Piano\" piano\nkey -3 major\nkey C -1 major\nkey P.2 0 major\ntime 2/4\n\
             bar 1\nC: bf4/4 ef5\nP.1: ef4/4 e4\nP.2: ef3/4 e3\n\
             bar 2\nkey 2 major\nkey C 4 major\nC: gs4/2\nP.1: fs4/2\nP.2: fs3/2\n",
        )
        .unwrap()
        .musicxml;
        assert!(part(&x, 1).contains("<key><fifths>-1</fifths><mode>major</mode></key>"));
        assert!(part(&x, 2).contains(
            "<key number=\"1\"><fifths>-3</fifths><mode>major</mode></key><key number=\"2\"><fifths>0</fifths><mode>major</mode></key><time>"
        ));
        // each staff's accidentals are by its own key: the clarinet's E flat shows its flat,
        // the piano's upper E flat none and its E a natural, the lower staff's E flat a flat
        // (and the E after it a natural)
        let accidentals = |s: &str| -> Vec<String> {
            s.split("<accidental>")
                .skip(1)
                .map(|a| a[..a.find('<').unwrap()].to_owned())
                .collect()
        };
        assert_eq!(accidentals(part(&x, 1)), ["flat"]);
        assert_eq!(accidentals(part(&x, 2)), ["natural", "flat", "natural"]);
        // bar 2: the score's new key is every staff's, then the clarinet's own
        assert!(part(&x, 1)
            .contains("<attributes><key><fifths>4</fifths><mode>major</mode></key></attributes>"));
        assert!(part(&x, 2)
            .contains("<attributes><key><fifths>2</fifths><mode>major</mode></key></attributes>"));
        assert!(format!(
            "{:#}",
            compile("part V \"V\" voice\ntime 2/4\nkey V/2 1 major\nbar 1\nV: c5/2\n")
                .err()
                .unwrap()
        )
        .contains("not a voice's"));
    }

    #[test]
    fn a_key_changes_inside_a_bar() {
        // B flat to D on the upper staff at the second quarter: the F sharp after it shows
        // nothing, in this bar and the next; the lower staff stays in B flat
        let x = ok("bar 1\nV: f4/4 \\key:-3:minor af4\nP.1: ef4/4 \\key:2 fs4\nP.2: bf2/4 fs3\nbar 2\nV: af4/2\nP.1: fs4/4 f4\nP.2: bf2/2\n");
        assert!(part(&x, 1)
            .contains("<attributes><key><fifths>-3</fifths><mode>minor</mode></key></attributes>"));
        assert!(part(&x, 2)
            .contains("<attributes><key number=\"1\"><fifths>2</fifths></key></attributes>"));
        assert_eq!(part(&x, 1).matches("<accidental>").count(), 0);
        // the piano: fs3 on the lower staff (still B flat) a sharp, f4 in bar 2 a natural
        assert_eq!(
            part(&x, 2)
                .matches("<accidental>sharp</accidental>")
                .count(),
            1
        );
        assert_eq!(
            part(&x, 2)
                .matches("<accidental>natural</accidental>")
                .count(),
            1
        );
        // the new signature says every line anew: what the bar altered before it is forgotten
        let x = ok("bar 1\nV: b4/4 \\key:0 b4\n");
        assert_eq!(x.matches("<accidental>").count(), 1);
        assert!(err("bar 1\nV: \\key:9 f4/2\n").contains("fifths"));
    }

    #[test]
    fn long_and_short_lengths_and_three_dots() {
        let c = |t: &str| {
            compile(&format!("part V \"V\" voice\ntime 4/2\n{t}"))
                .map(|c| c.musicxml)
                .map_err(|e| format!("{e:#}"))
        };
        // a double whole note fills 4/2; so do a whole note with three dots and what is left
        // in ever shorter notes; a long fills two such bars' time
        let x = c("bar 1\nV: c5/0\nbar 2\nV: c5/1... d5/16 e5/32 f5/64 g5/128 a5/256 a5\nbar 3\nV: r/0\nbar 4\ntime 8/2\nV: c5/00\nbar 5\nV: c5/0. d5/1\n").unwrap();
        assert!(x.contains("<duration>512</duration><voice>1</voice><type>breve</type>"));
        assert!(x.contains("<type>whole</type><dot/><dot/><dot/>"));
        assert!(x.contains("<type>128th</type>") && x.contains("<type>256th</type>"));
        assert!(x.contains("<beam number=\"6\">"));
        assert!(x.contains("<rest/><duration>512</duration><voice>1</voice><type>breve</type>"));
        assert!(x.contains("<duration>1024</duration><voice>1</voice><type>long</type>"));
        assert!(x.contains("<type>breve</type><dot/>"));
        assert!(c("bar 1\nV: c5/3\n").unwrap_err().contains("a duration is"));
    }

    #[test]
    fn every_clef_has_its_name() {
        let x = compile(
            "part V \"V\" voice\npart P \"P\" piano\ntime 4/4\nclef V treble8va\nclef P.2 baritone\n\
             bar 1\nV: c5/4 \\clef:french c5 \\clef:treble15ma c5 \\clef:treble15 c5\n\
             P.1: c4/4 \\clef:soprano c4 \\clef:mezzo c4 \\clef:baritoneC c4\n\
             P.2: c3/4 \\clef:bass8 c3 \\clef:bass8va c3 \\clef:subbass c3\n\
             bar 2\nclef V percussion\nclef P.1 tab\nclef P.2 bass15\nV: c5/1\nP.1: c4/1\nP.2: \\clef:bass15ma c3/1\n",
        )
        .unwrap()
        .musicxml;
        for clef in [
            "<clef><sign>G</sign><line>2</line><clef-octave-change>1</clef-octave-change></clef>",
            "<clef number=\"2\"><sign>F</sign><line>3</line></clef>",
            "<clef><sign>G</sign><line>1</line></clef>",
            "<clef><sign>G</sign><line>2</line><clef-octave-change>2</clef-octave-change></clef>",
            "<clef><sign>G</sign><line>2</line><clef-octave-change>-2</clef-octave-change></clef>",
            "<clef number=\"1\"><sign>C</sign><line>1</line></clef>",
            "<clef number=\"1\"><sign>C</sign><line>2</line></clef>",
            "<clef number=\"1\"><sign>C</sign><line>5</line></clef>",
            "<clef number=\"2\"><sign>F</sign><line>4</line><clef-octave-change>-1</clef-octave-change></clef>",
            "<clef number=\"2\"><sign>F</sign><line>4</line><clef-octave-change>1</clef-octave-change></clef>",
            "<clef number=\"2\"><sign>F</sign><line>5</line></clef>",
            "<clef><sign>percussion</sign><line>2</line></clef>",
            "<clef number=\"1\"><sign>TAB</sign><line>5</line></clef>",
            "<clef number=\"2\"><sign>F</sign><line>4</line><clef-octave-change>-2</clef-octave-change></clef>",
            "<clef number=\"2\"><sign>F</sign><line>4</line><clef-octave-change>2</clef-octave-change></clef>",
        ] {
            assert!(x.contains(clef), "{clef}");
        }
        assert!(err("bar 1\nV: \\clef:violin f4/2\n").contains("unknown clef"));
    }

    #[test]
    fn every_dynamic_is_written() {
        let x = ok("bar 1\nV: \\pppppp f4/8 \\n f4 \\sfzp f4 \\ffffff f4\nbar 2\nV: \\mfp f4/8 \\sfffz f4 \\fffffff f4 \\rfz f4\n");
        for d in ["<pppppp/>", "<n/>", "<sfzp/>", "<ffffff/>", "<rfz/>"] {
            assert!(x.contains(&format!("<dynamics>{d}</dynamics>")), "{d}");
        }
        // one MusicXML has no element for is an other-dynamics
        for d in ["mfp", "sfffz", "fffffff"] {
            assert!(
                x.contains(&format!(
                    "<dynamics><other-dynamics>{d}</other-dynamics></dynamics>"
                )),
                "{d}"
            );
        }
        assert!(err("bar 1\nV: \\pizz f4/2\n").contains("unknown mark"));
    }

    #[test]
    fn a_tie_lands_in_another_voice() {
        // over the barline from the second voice, which then stops, into the first's chord;
        // and from the lower staff into the upper
        let x =
            ok("bar 1\nP.1: c5/2\nP.1/2: e4/2~\nP.2: c4/2~\nbar 2\nP.1: <c4 e4 c5>/2\nP.2: r/2\n");
        let ties = |x: &str, ty: &str| x.matches(&format!("<tied type=\"{ty}\"/>")).count();
        assert_eq!((ties(&x, "start"), ties(&x, "stop")), (2, 2));
        let landed = "<pitch><step>E</step><octave>4</octave></pitch><duration>2</duration><tie type=\"stop\"/><voice>1</voice>";
        assert!(x.contains(landed));
        // the note tied to shows no accidental (the one after it does) and, sung, takes no
        // syllable
        let x = ok("bar 1\nV: c5/2\nV/2: e4/2~\nbar 2\nV: <e4 c5>/2\nV lyrics: la\nbar 3\nV/2: b4/2~\nbar 4\nV: b4/4 b4\nV lyrics: la\n");
        assert_eq!(x.matches("<accidental>natural</accidental>").count(), 3);
        // inside a bar: the voice goes blank where the other takes the note over
        let x = ok("bar 1\nP.1: c5/4 e4\nP.1/2: e4/4~ s/4\n");
        assert_eq!((ties(&x, "start"), ties(&x, "stop")), (1, 1));
        // the voice's own next note is still the first place looked
        let x = ok("bar 1\nP.1: e4/2\nP.1/2: e4/4~ e4\n");
        assert!(x.contains("<tie type=\"stop\"/><voice>2</voice>"));
        // and a tie that lands nowhere is still refused
        assert!(err("bar 1\nP.1: c5/2\nP.1/2: e4/2~\nbar 2\nP.1: c5/2\n").contains("never lands"));
        assert!(
            err("bar 1\nP.1: c5/2\nP.1/2: e4/2~\nbar 2\nP.1: r/4 e4\nP.1/2: r/2\n")
                .contains("ends on a rest")
        );
        assert!(err("bar 1\nP.1: e4/4~ f4 \nP.1/2: c4/4 d4\n").contains("wants e4"));
    }

    #[test]
    fn a_tie_held_over_the_notes_that_follow() {
        // an arpeggio whose notes are each held into the next bar's chord: every tie starts on
        // its note and stops on the chord's note of its pitch, which shows no accidental
        let x = ok("bar 1\ntime 3/4\nkey 0 major\nP.1: R\nP.2: a2/8 e3 g3 cs4~~ g3~~ e3~\nbar 2\nP.1: R\nP.2: <e3 g3 cs4>/2.\n");
        let ties = |x: &str, ty: &str| x.matches(&format!("<tied type=\"{ty}\"/>")).count();
        assert_eq!((ties(&x, "start"), ties(&x, "stop")), (3, 3));
        let m2 = x.split("<measure number=\"2\">").nth(2).unwrap();
        for step in ["E", "G", "C"] {
            let alter = if step == "C" { "<alter>1</alter>" } else { "" };
            let landed = format!("<pitch><step>{step}</step>{alter}<octave>{}</octave></pitch><duration>6</duration><tie type=\"stop\"/>", if step == "C" { 4 } else { 3 });
            assert!(m2.contains(&landed), "{step}: {m2}");
        }
        assert_eq!(x.matches("<accidental>sharp</accidental>").count(), 1);
        // the earlier g3 is not tied (it has no mark), and the first g3~~ does not land on a
        // note that starts before its own ends
        assert!(x.contains(
            "<pitch><step>G</step><octave>3</octave></pitch><duration>1</duration><voice>5</voice>"
        ));
        // inside a chord, a pitch at a time; into another voice or staff of the part, in the
        // same bar; the nearest note of the pitch is the one
        let x = ok(
            "bar 1\ntime 3/4\nkey 0 major\nP.1: r/4 c4/4 c4/4\nP.2: <c3 c4~~>/8 e3 g3 e3 g3 e3\n",
        );
        assert_eq!((ties(&x, "start"), ties(&x, "stop")), (1, 1));
        assert!(x.contains("<duration>2</duration><tie type=\"stop\"/><voice>1</voice>"));
        // a sung note it lands on is a new note of its line: it takes a token, and may have a
        // syllable of its own
        let x = ok(
            "bar 1\ntime 3/4\nkey 0 major\nV: c5/4~~ d5 c5\nV lyrics: la _ la\nP.1: R\nP.2: R\n",
        );
        let sung = "<tie type=\"stop\"/><voice>1</voice><type>quarter</type><notations><tied type=\"stop\"/></notations><lyric number=\"1\"";
        assert!(x.contains(sung), "{x}");
        // one that lands nowhere by the end of the next bar is refused
        let e = err("bar 1\ntime 3/4\nkey 0 major\nP.1: R\nP.2: e3/4~~ g3 c4\nbar 2\nP.1: R\nP.2: g3/2.\nbar 3\nP.1: R\nP.2: e3/2.\n");
        assert!(
            e.contains("a tie on e3 in P.2/1 from bar 1 never lands"),
            "{e}"
        );
        let e = err("bar 1\ntime 3/4\nkey 0 major\nP.1: R\nP.2: e3/4 g3 c4~~\n");
        assert!(
            e.contains("a tie on c4 in P.2/1 from bar 1 never lands"),
            "{e}"
        );
        // nor does it land on a note sounding before its own has ended
        let e = err("bar 1\ntime 3/4\nkey 0 major\nP.1: c4/2.\nP.2: e3/4 g3 c4~~\n");
        assert!(e.contains("never lands"), "{e}");
    }

    #[test]
    fn an_ottava_over_one_voice_of_a_staff() {
        // the upper voice under 8va, the lower as printed; the line runs into the next bar
        let x = ok("bar 1\nP.1: \\8va:voice c5/4 c5\nP.1/2: c4/4 c4\nbar 2\nP.1: c5/4 \\loco c5\nP.1/2: c4/2\n");
        assert!(
            x.contains("<octave-shift type=\"down\" size=\"8\"/></direction-type><voice>1</voice>")
        );
        assert!(
            x.contains("<octave-shift type=\"stop\" size=\"8\"/></direction-type><voice>1</voice>")
        );
        let ev = readback::parse_events(&x).unwrap();
        let mut ps: Vec<(usize, i64, u8)> = ev
            .notes
            .iter()
            .filter(|n| n.part == 1 && n.staff == 1)
            .map(|n| (n.bar, n.onset, n.pitch))
            .collect();
        ps.sort();
        assert_eq!(
            ps,
            [
                (0, 0, 60),
                (0, 0, 84),
                (0, 960, 60),
                (0, 960, 84),
                (1, 0, 60),
                (1, 0, 84),
                (1, 960, 72)
            ]
        );
        // the staff's line is still every voice's
        let x = ok("bar 1\nP.1: \\8va c5/2 \\loco\nP.1/2: c4/2\n");
        let ev = readback::parse_events(&x).unwrap();
        assert!(ev.notes.iter().any(|n| n.pitch == 72) && ev.notes.iter().any(|n| n.pitch == 84));
        assert!(err("bar 1\nP.1: \\8va:voice c5/2\n")
            .contains("an ottava on P.1/1 from bar 1 is never closed"));
        assert!(err("bar 1\nP.1: \\8va:voice c5/4 \\8vb:voice c5 \\loco\n")
            .contains("while the one from bar 1 is open"));
        assert!(
            err("bar 1\nP.1: \\8va:voice c5/2 \\loco\nP.1/2: \\8va c4/2 \\loco\n")
                .contains("at once")
        );
    }

    #[test]
    fn a_free_bar_holds_what_it_holds() {
        // a cadenza: five quarters in 2/4, the voices agreeing with each other
        let x = ok(
            "bar 1\nV: f4/2\nbar 2 free\nV: f4/4 g4 a4 bf4 c5\nP.1: d4/1 d4/4\nbar 3\nV: f4/2\n",
        );
        assert!(!x.contains("implicit"));
        let ev = readback::parse_events(&x).unwrap();
        assert_eq!(ev.bar_ticks, [1920, 4800, 1920]);
        // the staff with no line passes the same time
        assert!(part(&x, 2)
            .contains("<forward><duration>5</duration><voice>5</voice><staff>2</staff></forward>"));
        assert!(err("bar 1 free\nV: f4/4 g4 a4\nP.1: d4/1\n").contains("other voices"));
        assert!(err("bar 1\nV: f4/4 g4 a4\n").contains("lasts 3 quarter(s)"));
    }

    #[test]
    fn harmonics_bowings_and_the_other_marks_of_a_string_part() {
        let x = ok("bar 1\nV: f4/8-upbow g4-downbow a5-harm bf4-open-f1\nbar 2\nV: <d4 g4>/4-aharm <d4 g4 d6>/8-aharm c5-snap-stopped-thumb\nbar 3\nV: <e4 b4>/4-string21-fret2,0 a4/8-string3-fret2 a4-doubletongue-heel\n");
        assert!(x.contains("<notations><technical><up-bow/></technical></notations>"));
        assert!(x.contains("<technical><down-bow/></technical>"));
        assert!(x.contains("<technical><harmonic><natural/></harmonic></technical>"));
        assert!(x.contains("<technical><fingering>1</fingering><open-string/></technical>"));
        // an artificial harmonic: the stopped note, the note touched (a diamond), the sounding
        assert_eq!(
            x.matches("<technical><harmonic><artificial/><base-pitch/></harmonic></technical>")
                .count(),
            2
        );
        assert_eq!(
            x.matches("<notehead>diamond</notehead><notations><technical><harmonic><artificial/><touching-pitch/></harmonic></technical>").count(),
            2
        );
        assert_eq!(
            x.matches("<harmonic><artificial/><sounding-pitch/></harmonic>")
                .count(),
            1
        );
        assert!(x.contains("<technical><snap-pizzicato/><stopped/><thumb-position/></technical>"));
        assert!(x.contains("<technical><string>2</string><fret>2</fret></technical>"));
        assert!(x.contains("<technical><string>1</string><fret>0</fret></technical>"));
        assert!(x.contains("<technical><string>3</string><fret>2</fret></technical>"));
        assert!(x.contains("<technical><double-tongue/><heel/></technical>"));
        assert!(err("bar 1\nV: f4/2-aharm\n").contains("artificial harmonic"));
        assert!(err("bar 1\nV: r/2-harm\n").contains("no harmonic"));
        assert!(err("bar 1\nV: <d4 g4>/2-string123\n").contains("one string"));
    }

    #[test]
    fn more_articulations_ornaments_and_fermatas() {
        let x = ok("bar 1\nV: f4/8-caesura g4-spiccato a4-portato bf4-softaccent\nbar 2\nV: f4/8-invturn g4-shake a4-schleifer bf4-haydn\nbar 3\nV: f4/8-fermatabelow g4-shortfermata a4-longfermata bf4-fermata\n");
        assert!(x.contains("<articulations><caesura/></articulations>"));
        assert!(x.contains("<articulations><spiccato/></articulations>"));
        assert!(x.contains("<articulations><detached-legato/></articulations>"));
        assert!(x.contains("<articulations><soft-accent/></articulations>"));
        for o in ["inverted-turn", "shake", "schleifer", "haydn"] {
            assert!(x.contains(&format!("<ornaments><{o}/></ornaments>")), "{o}");
        }
        assert!(x.contains("<fermata type=\"inverted\"/>"));
        assert!(x.contains("<fermata type=\"upright\">angled</fermata>"));
        assert!(x.contains("<fermata type=\"upright\">square</fermata>"));
        assert!(x.contains("<fermata type=\"upright\"/>"));
    }

    #[test]
    fn words_run_on_as_a_line_of_dashes() {
        let x = ok("bar 1\nV: _\"cresc.\"-- f4/4 g4\nP.1: ^\"rit.\"-- d4/2\nbar 2\nV: f4/4 \\-- g4\nP.1: d4/2 \\--\n");
        assert!(x.contains("<direction placement=\"below\"><direction-type><words font-style=\"italic\">cresc.</words></direction-type><direction-type><dashes type=\"start\" number=\"1\"/></direction-type><voice>1</voice></direction>"));
        assert!(x.contains("<direction placement=\"below\"><direction-type><dashes type=\"stop\" number=\"1\"/></direction-type><voice>1</voice></direction>"));
        // each part numbers its own; two open at once in a part take two numbers
        assert!(part(&x, 2).contains("<direction placement=\"above\"><direction-type><dashes type=\"stop\" number=\"1\"/></direction-type><voice>1</voice><staff>1</staff></direction>"));
        let x = ok("bar 1\nP.1: ^\"rit.\"-- d4/2\nP.2: _\"dim.\"-- d3/2\nbar 2\nP.1: d4/2 \\--\nP.2: d3/2 \\--\n");
        assert!(
            x.contains("<dashes type=\"start\" number=\"2\"/>")
                && x.contains("<dashes type=\"stop\" number=\"2\"/>")
        );
        assert!(err("bar 1\nV: _\"cresc.\"-- f4/2\n")
            .contains("a line of dashes in V.1/1 from bar 1 is never closed"));
        assert!(err("bar 1\nV: f4/2 \\--\n").contains("ends no line of dashes"));
        assert!(err("bar 1\nV: _\"cresc.\"-- f4/4 _\"molto\"-- f4 \\--\n")
            .contains("while the one from bar 1 is open"));
    }

    #[test]
    fn a_verse_has_a_language_of_its_own() {
        // the part's words are Italian; its second line of words is the English singing text
        let x = ok("bar 1\nV: f4/4 g4\nV lyrics: Voi che\nV lyrics2 lang=en: You who\nbar 2\nV: f4/2\nV lyrics: sa\nV lyrics2: know\n");
        assert!(x.contains(
            "<lyric number=\"1\"><syllabic>single</syllabic><text xml:lang=\"it\">Voi</text>"
        ));
        assert!(x.contains(
            "<lyric number=\"2\"><syllabic>single</syllabic><text xml:lang=\"en\">You</text>"
        ));
        // said once, it holds for the verse
        assert!(x.contains(
            "<lyric number=\"2\"><syllabic>single</syllabic><text xml:lang=\"en\">know</text>"
        ));
        assert!(
            err("bar 1\nV: f4/2\nV lyrics2 language=en: You\n").contains("unknown lyrics option")
        );
    }

    #[test]
    fn two_hairpins_at_once_on_a_staff() {
        let x = ok("bar 1\nP.1: \\< c5/4 c5 \\!\nP.1/2: \\>2 c4/4 c4 \\!2\n");
        assert!(x.contains("<wedge type=\"crescendo\"/>"));
        assert!(x.contains("<wedge type=\"diminuendo\" number=\"2\"/>"));
        assert!(x.contains("<wedge type=\"stop\" number=\"2\"/>"));
        assert!(err("bar 1\nP.1: \\<2 c5/2\n").contains("never closed (\\!2)"));
        assert!(err("bar 1\nP.1: c5/2 \\!2\n").contains("\\!2 closes no hairpin on P.1"));
        // as before, one number cannot open twice
        assert!(err("bar 1\nP.1: \\< c5/4 \\> c5 \\!\n")
            .contains("a hairpin opens on P.1 while one from bar 1 is open"));
    }

    #[test]
    fn a_staffs_hairpins_and_dashes_pair_in_time_order_across_its_voices() {
        // opened on the second voice's line, closed later on the first's: one staff's hairpin
        let x = ok("bar 1\nP.1: c5/4 c5 \\!\nP.1/2: \\< c4/4 c4\n");
        let wedge =
            |ty: &str, v: u8| format!("<wedge type=\"{ty}\"/></direction-type><voice>{v}</voice>");
        assert!(x.contains(&wedge("crescendo", 2)) && x.contains(&wedge("stop", 1)));
        // at one moment the mark that closes goes before the one that opens, whichever line
        // each is on; on one line they keep the order written
        ok("bar 1\nP.1: \\< c5/4 \\> c5 \\!\nP.1/2: c4/4 \\! c4\n");
        ok("bar 1\nP.1: \\< c5/4 c5\nP.1/2: c4/4 c4 \\!\nbar 2\nP.1: c5/4 c5 \\!\nP.1/2: \\> c4/4 c4\n");
        // one closed before it opens is refused as ever, and so is a second opened over it
        assert!(err("bar 1\nP.1: c5/4 \\! c5\nP.1/2: c4/4 c4 \\< \\!\n")
            .contains("bar 1: \\! closes no hairpin on P.1"));
        assert!(
            err("bar 1\nP.1: c5/4 \\< c5\nP.1/2: \\< c4/4 c4 \\! \\!\n").contains(
                "bar 1: a hairpin opens on P.1 while one from bar 1 is open (close it with \\!)"
            )
        );
        // (and lines that pair each taken on its own do so still: two hairpins at once, one
        // on each voice's line, though a second at once is rightly `\<2`)
        ok("bar 1\nP.1: \\< c5/4 c5 \\!\nP.1/2: \\> c4/4 c4 \\!\n");
        // the other staff's are its own
        assert!(err("bar 1\nP.1: \\< c5/2\nP.2: c3/2 \\!\n").contains("closes no hairpin on P.2"));
        // a line of dashes: `\--` ends its own voice's, or with none open there the staff's
        let x = ok("bar 1\nP.1: c5/4 c5 \\--\nP.1/2: _\"cresc.\"-- c4/4 c4\n");
        assert!(
            x.contains("<dashes type=\"start\" number=\"1\"/></direction-type><voice>2</voice>")
        );
        assert!(x.contains("<dashes type=\"stop\" number=\"1\"/></direction-type><voice>1</voice>"));
        let x = ok("bar 1\nP.1: ^\"rit.\"-- c5/4 c5 \\--\nP.1/2: _\"cresc.\"-- c4/4 c4 \\--\n");
        assert_eq!(x.matches("<direction placement=\"above\"><direction-type><dashes type=\"stop\" number=\"1\"/>").count(), 1);
        assert_eq!(x.matches("<direction placement=\"below\"><direction-type><dashes type=\"stop\" number=\"2\"/>").count(), 1);
        assert!(err("bar 1\nP.1: c5/2 \\--\nP.2: _\"cresc.\"-- c3/2\n")
            .contains("\\-- ends no line of dashes in P.1/1"));
        // an ottava line is its staff's in the same way (and a pedal mark pairs with none)
        ok("bar 1\nP.1: c5/4 c5 \\loco\nP.1/2: \\8va c4/4 c4\nP.2: \\ped* c3/2 \\ped\n");
    }

    #[test]
    fn a_slur_starts_in_one_voice_and_ends_in_another() {
        let slur = |ty: &str, n: u8, v: u8| {
            format!("<voice>{v}</voice><type>quarter</type><stem>{}</stem><staff>1</staff><notations><slur type=\"{ty}\" number=\"{n}\"/>", if v == 1 { "up" } else { "down" })
        };
        // from the second voice's first note to the first voice's second, in one bar
        let x = ok("bar 1\nP.1: c5/4 d5)\nP.1/2: g4/4( f4\n");
        assert!(
            x.contains(&slur("start", 1, 2)) && x.contains(&slur("stop", 1, 1)),
            "{x}"
        );
        // over the barline, from the staff's one voice into the second of the two it then has;
        // and into the part's other staff
        let x = ok(
            "bar 1\nP.1: c5/4( d5\nP.2: c3/4( d3\nbar 2\nP.1: e5/2\nP.1/2: c4/4) c4\nP.2: c3/2)\n",
        );
        assert_eq!(x.matches("<slur type=\"start\"").count(), 2);
        assert!(x.contains("<voice>2</voice><type>quarter</type><stem>down</stem><staff>1</staff><notations><slur type=\"stop\" number=\"1\"/>"), "{x}");
        assert!(err("bar 1\nP.1: c5/4( d5\nP.2: c3/4 d3\nbar 2\nP.1: e5/2\nP.2: c3/2)\nbar 3\nP.1: R\nP.2: c3/2)\n")
            .contains("bar 3, line 15: a slur ends that never began"));
        ok("bar 1\nP.1: c5/2\nP.2: c3/4( d3\nbar 2\nP.1: e5/2)\nP.2: R\n");
        // its own voice's first: two slurs open, each ended in its voice
        let x = ok("bar 1\nP.1: c5/4( d5)\nP.1/2: g4/4( f4)\n");
        assert!(x.contains(&slur("start", 1, 1)) && x.contains(&slur("start", 2, 2)));
        // one that ends before any begins, or begins and never ends, is refused as ever
        assert!(
            err("bar 1\nP.1: c5/4) d5\nP.1/2: g4/4 f4(\nbar 2\nP.1: c5/2)\n")
                .contains("bar 1, line 8: a slur ends that never began")
        );
        assert!(err("bar 1\nP.1: c5/4( d5\nP.1/2: g4/4( f4)\n")
            .contains("a slur in P.1/1 from bar 1 never ends"));
        // another part's slur is not this part's to end
        assert!(err("bar 1\nV: c5/4( d5\nP.1: c5/4 d5)\n").contains("a slur ends that never began"));
    }

    #[test]
    fn a_voice_of_rests_alone() {
        // a second voice that holds only rests, the first of them hidden (time with nothing
        // written, then the rests as printed), beside a voice of notes; and one alone on its
        // staff under the other staff's notes
        let x = ok("bar 1\nP.1: c5/8 d5 e5 f5\nP.1/2: s/4 r/16 r/16 r/8\nP.2: s/4 r/4\n");
        let p = part(&x, 2);
        let second = "<backup><duration>8</duration></backup>\n      <forward><duration>4</duration><voice>2</voice><staff>1</staff></forward>\n      <note><rest/><duration>1</duration><voice>2</voice><type>16th</type><staff>1</staff></note>\n      <note><rest/><duration>1</duration><voice>2</voice><type>16th</type><staff>1</staff></note>\n      <note><rest/><duration>2</duration><voice>2</voice><type>eighth</type><staff>1</staff></note>";
        assert!(p.contains(second), "{p}");
        assert!(p.contains("<forward><duration>4</duration><voice>5</voice><staff>2</staff></forward>\n      <note><rest/><duration>4</duration><voice>5</voice><type>quarter</type><staff>2</staff></note>"), "{p}");
        // (the notes' stems are left to the engraver beside it: only two voices of notes set
        // them)
        assert!(!p.contains("<stem>"));
        // it fills the bar like any voice
        assert!(err("bar 1\nP.1: c5/2\nP.1/2: s/4 r/8\n").contains("P.1/2 lasts"));
        // blank time may be a tuplet's: a voice that enters on a triplet's second eighth
        // (written as a rest that is not printed, so that the triplet is whole)
        let x = ok("bar 1\nP.1: c5/2\nP.1/2: 3:2{ s/8 g4/4 } f4/4\n");
        assert!(
            x.contains("<note print-object=\"no\"><rest/><duration>1</duration><voice>2</voice><type>eighth</type><time-modification>"),
            "{x}"
        );
    }

    #[test]
    fn a_time_printed_as_a_sum_and_no_time_at_all() {
        let c = |t: &str| {
            compile(&format!("part V \"V\" voice\npart P \"P\" piano\n{t}"))
                .map(|c| c.musicxml)
                .map_err(|e| format!("{e:#}"))
        };
        let x = c("time 3+2/8\nbar 1\nV: c5/8 d5 e5 f5 g5\n").unwrap();
        assert!(x.contains("<time><beats>3+2</beats><beat-type>8</beat-type></time>"));
        assert!(c("time 3+2/8\nbar 1\nV: c5/8 d5 e5 f5\n")
            .unwrap_err()
            .contains("(5/8)"));
        // under no time every bar holds what its voices hold, and they agree
        let x = c("time none\nbar 1\nV: c5/4 d5 e5\nP.1: R\nbar 2\nV: c5/1 d5/4\nP.1: c4/1 d4/4\nbar 3\ntime 2/4\nV: c5/2\n").unwrap();
        assert!(x.contains("<time><senza-misura/></time>"));
        let ev = readback::parse_events(&x).unwrap();
        assert_eq!(ev.bar_ticks, [2880, 4800, 1920]);
        assert!(part(&x, 2).contains("<rest measure=\"yes\"/><duration>3</duration>"));
        assert!(c("time none\nbar 1\nV: c5/4 d5 e5\nP.1: c4/2\n")
            .unwrap_err()
            .contains("other voices"));
        // a part's own: the piano unmeasured under a voice in 2/4 lasts as long as the voice
        let x = c("time 2/4\ntime P none\nbar 1\nV: c5/2\nP.1: c4/8 d4 e4 f4\n").unwrap();
        assert!(
            part(&x, 2).contains("<senza-misura/>") && !part(&x, 1).contains("<senza-misura/>")
        );
    }

    #[test]
    fn a_drum_part_is_unpitched_and_a_staff_says_its_lines() {
        let x = compile(
            "part D \"Drums\" drums\npart G \"Guitar\"\ntime 2/4\nstaff D.1 lines=1\nclef G.1 tab\nstaff G.1 tuning=e2,a2,d3,g3,b3,e4\n\
             bar 1\nD: e4/4-head:x <e4 g5>\nG: e2/4-string6-fret0 \\clef:percussion c5 \n\
             bar 2\nD: \\clef:treble e4/4~ e4\nG: c5/4 \\clef:treble c5\n",
        )
        .unwrap()
        .musicxml;
        // channel 10, a percussion clef unless another is said, a staff of one line
        assert!(x.contains("<midi-channel>10</midi-channel>"));
        assert!(part(&x, 1).contains(
            "<clef><sign>percussion</sign><line>2</line></clef><staff-details><staff-lines>1</staff-lines></staff-details></attributes>"
        ));
        assert!(part(&x, 1).contains(
            "<note><unpitched><display-step>E</display-step><display-octave>4</display-octave></unpitched><duration>1</duration><voice>1</voice><type>quarter</type><notehead>x</notehead></note>"
        ));
        assert_eq!(part(&x, 1).matches("<unpitched>").count(), 3);
        // under another clef from bar 2 the notes are pitches again
        assert_eq!(part(&x, 1).matches("<pitch>").count(), 2);
        // a clef change inside a bar is followed too, into the next bar
        assert_eq!(part(&x, 2).matches("<unpitched>").count(), 2);
        assert_eq!(part(&x, 2).matches("<pitch>").count(), 2);
        // the tablature staff's six strings, from the lowest line up
        assert!(part(&x, 2).contains("<staff-details><staff-lines>6</staff-lines><staff-tuning line=\"1\"><tuning-step>E</tuning-step><tuning-octave>2</tuning-octave></staff-tuning>"));
        assert!(part(&x, 2).contains("<staff-tuning line=\"6\"><tuning-step>E</tuning-step><tuning-octave>4</tuning-octave></staff-tuning></staff-details>"));
        assert!(err("staff V.1\nbar 1\nV: f4/2\n").contains("lines"));
        // the drums of the staff's places: an instrument each, named by the notes there
        let x = compile(
            "part D \"Drums\" drums\ntime 2/4\ndrum D f4 36 \"Bass Drum\"\ndrum D c5 38\ndrum D c5:x 37 \"Side Stick\"\n\
             bar 1\nD: f4/4 <f4 c5>/16 c5-head:x c5-head:diamond g5-head:x\n",
        )
        .unwrap()
        .musicxml;
        assert!(x.contains(
            "<score-instrument id=\"P1-D1\"><instrument-name>Bass Drum</instrument-name></score-instrument>\n      <score-instrument id=\"P1-D2\"><instrument-name>Drum 38</instrument-name></score-instrument>\n      <score-instrument id=\"P1-D3\"><instrument-name>Side Stick</instrument-name></score-instrument>\n      <midi-instrument id=\"P1-I1\">"
        ));
        assert!(x.contains("<midi-instrument id=\"P1-D1\"><midi-channel>10</midi-channel><midi-program>1</midi-program><midi-unpitched>37</midi-unpitched></midi-instrument>"));
        assert_eq!(
            x.matches("</unpitched><duration>4</duration><instrument id=\"P1-D1\"/><voice>")
                .count(),
            1
        );
        assert_eq!(x.matches("<instrument id=\"P1-D1\"/>").count(), 2);
        // a place's drum by the head: the x there is the side stick, any other head the snare
        assert_eq!(x.matches("<instrument id=\"P1-D2\"/>").count(), 2);
        assert_eq!(x.matches("<instrument id=\"P1-D3\"/>").count(), 1);
        // a place with no drum said is the part's own instrument
        assert_eq!(x.matches("<instrument id=\"P1-I1\"/>").count(), 1);
        assert!(compile(
            "part D \"Drums\" drums\ntime 2/4\ndrum D f4 36\ndrum D f4 38\nbar 1\nD: f4/2\n"
        )
        .is_err());
    }

    #[test]
    fn a_transposing_part_sounds_where_it_says() {
        // a clarinet in B flat (a written c4 sounds bf3), a guitar an octave down, a piccolo
        // an octave up; each is written as printed, in its own key
        let x = compile(
            "part C \"Clarinet in B flat\" in=bf3\npart G \"Guitar\" in=c3\npart K \"Piccolo\" in=c5\npart H \"Horn in F\" in=f3\n\
             key 0 major\nkey C 2 major\nkey H 1 major\ntime 2/4\nbar 1\nC: d4/2\nG: c4/2\nK: c5/2\nH: g4/2\n",
        )
        .unwrap()
        .musicxml;
        assert!(part(&x, 1)
            .contains("<transpose><diatonic>-1</diatonic><chromatic>-2</chromatic></transpose>"));
        assert!(part(&x, 2).contains("<transpose><diatonic>0</diatonic><chromatic>0</chromatic><octave-change>-1</octave-change></transpose>"));
        assert!(part(&x, 3).contains("<transpose><diatonic>0</diatonic><chromatic>0</chromatic><octave-change>1</octave-change></transpose>"));
        assert!(part(&x, 4)
            .contains("<transpose><diatonic>-4</diatonic><chromatic>-7</chromatic></transpose>"));
        // read back, the notes are where they sound: all four a C
        let ev = readback::parse_events(&x).unwrap();
        let ps: Vec<u8> = ev.notes.iter().map(|n| n.pitch).collect();
        assert_eq!(ps, [60, 48, 84, 60]);
    }

    #[test]
    fn a_printed_metronome_mark_and_a_tempo_inside_a_bar() {
        // ours, for playing only: no mark; printed (`!`): the mark, dotted where the beat is
        let x = ok("tempo \"Andante\" 4=72\nbar 1\nV: f4/2\nbar 2\ntempo \"Allegro\" 4.=60!\nV: f4/2\nbar 3\ntempo \"\" 2=50!\nV: f4/4 \\tempo:\"Più mosso\":8=96! f4\nP.1: d4/4 \\tempo:\"a tempo\" d4\n");
        assert!(x.contains("<direction placement=\"above\"><direction-type><words font-weight=\"bold\">Andante</words></direction-type><sound tempo=\"72\"/></direction>"));
        assert!(x.contains("<direction-type><words font-weight=\"bold\">Allegro</words></direction-type><direction-type><metronome><beat-unit>quarter</beat-unit><beat-unit-dot/><per-minute>60</per-minute></metronome></direction-type><sound tempo=\"90\"/>"));
        // the number alone
        assert!(x.contains("<direction placement=\"above\"><direction-type><metronome><beat-unit>half</beat-unit><per-minute>50</per-minute></metronome></direction-type><sound tempo=\"100\"/></direction>"));
        // inside the bar, before its note
        assert!(x.contains("<words font-weight=\"bold\">Più mosso</words></direction-type><direction-type><metronome><beat-unit>eighth</beat-unit><per-minute>96</per-minute></metronome></direction-type><voice>1</voice><sound tempo=\"48\"/></direction>"));
        assert!(x.contains("<words font-weight=\"bold\">a tempo</words></direction-type><voice>1</voice><staff>1</staff></direction>"));
        assert!(err("bar 1\nV: \\tempo:\"Lento\":x f4/2\n").contains("not like 4=72"));
    }

    /// The marks of a kind in the order written: `(type, number)` of each `<TAG .../>`.
    fn marks(x: &str, tag: &str) -> Vec<(String, String)> {
        let attr = |el: &str, name: &str| {
            let from = el.find(&format!("{name}=\"")).map(|i| i + name.len() + 2);
            from.map(|i| el[i..i + el[i..].find('"').unwrap()].to_owned())
        };
        x.match_indices(&format!("<{tag} "))
            .map(|(i, _)| &x[i..i + x[i..].find('>').unwrap()])
            .map(|el| {
                let number = attr(el, "number").unwrap_or_else(|| "1".into());
                (attr(el, "type").unwrap_or_default(), number)
            })
            .collect()
    }

    fn pairs(list: &[(&str, &str)]) -> Vec<(String, String)> {
        list.iter()
            .map(|(a, b)| ((*a).to_owned(), (*b).to_owned()))
            .collect()
    }

    #[test]
    fn a_tuplet_starts_and_ends_on_a_note_or_a_rest() {
        // one note alone: its bracket opens and then closes on it
        let x = ok("bar 1\nV: 3:2{ c5/4 } 3:2{ d5/4 e5 }\n");
        assert_eq!(
            marks(&x, "tuplet"),
            pairs(&[("start", "1"), ("stop", "1"), ("start", "1"), ("stop", "1")])
        );
        // time with nothing written in a tuplet is a rest not printed, so the tuplet is whole
        // and its bracket has both ends; outside one it is time passed over
        let x = ok("bar 1\nP.1: c5/2\nP.1/2: 3:2{ s/8 g4/4 } s/4\n");
        assert_eq!(marks(&x, "tuplet"), pairs(&[("start", "1"), ("stop", "1")]));
        assert!(x.contains("<note print-object=\"no\"><rest/><duration>1</duration><voice>2</voice><type>eighth</type><time-modification><actual-notes>3</actual-notes><normal-notes>2</normal-notes></time-modification><staff>1</staff><notations><tuplet type=\"start\" bracket=\"no\"/></notations></note>"), "{x}");
        assert_eq!(x.matches("<forward>").count(), 1);
        let x = ok("bar 1\nP.1: c5/2\nP.1/2: 3:2{ f4/8 r s/16. s/32 } s/4\n");
        assert_eq!(marks(&x, "tuplet"), pairs(&[("start", "1"), ("stop", "1")]));
        assert!(x.contains("<voice>2</voice><type>16th</type><dot/><time-modification>"));
        assert!(x.contains("<type>32nd</type><time-modification><actual-notes>3</actual-notes><normal-notes>2</normal-notes></time-modification><staff>1</staff><notations><tuplet type=\"stop\"/></notations></note>"));
        assert_eq!(x.matches("print-object=\"no\"").count(), 2);
        // a grace note is no end of a bracket
        let x = ok("bar 1\nV: 3:2{ g:d5/16 c5/4 d5 e5 g:d5/16 }\n");
        assert_eq!(marks(&x, "tuplet"), pairs(&[("start", "1"), ("stop", "1")]));
        let grace = x.find("<grace/>").unwrap();
        assert!(!x[grace..grace + x[grace..].find("</note>").unwrap()].contains("<tuplet"));
        // nested: the outer opens first and closes last, on the same notes as the inner
        let x = ok("bar 1\nV: 3:2{ 3:2{ c5/8 d5 e5 } f5/4 3:2{ g5/8 f5 s } }\n");
        assert_eq!(
            marks(&x, "tuplet"),
            pairs(&[
                ("start", "1"),
                ("start", "2"),
                ("stop", "2"),
                ("start", "2"),
                ("stop", "2"),
                ("stop", "1")
            ])
        );
        assert!(err("bar 1\nV: 3:2{ } c5/2\n").contains("an empty tuplet"));
        // a triplet written as pieces around its grace notes is one triplet; a piece that is
        // whole, or has another note after it, stays as written
        let x =
            ok("bar 1\nV: 3:2{ c5/8 } g:e5/16 3:2{ d5/8 } gs:f5/8 3:2{ e5/8 } 3:2{ c5/8 d5 e5 }\n");
        assert_eq!(
            marks(&x, "tuplet"),
            pairs(&[("start", "1"), ("stop", "1"), ("start", "1"), ("stop", "1")])
        );
        let x = ok("bar 1\nV: 3:2{ c5/4 } g:e5/16 3:2{ d5/2 }\n");
        assert_eq!(marks(&x, "tuplet"), pairs(&[("start", "1"), ("stop", "1")]));
        let x = ok("bar 0 short\nV: 3:2{ c5/8 } d5/8 3:2{ d5/8 e5 }\n");
        assert_eq!(marks(&x, "tuplet").len(), 4);
    }

    #[test]
    fn a_grace_notes_tie_lands_on_its_note() {
        // the tie ends on the note the grace note leads to, which is still sung and counted
        let x = ok("bar 1\nV: gs:f4/8~ f4/2\nV lyrics: Voi\n");
        assert_eq!(marks(&x, "tie"), pairs(&[("start", "1"), ("stop", "1")]));
        assert_eq!(marks(&x, "tied"), pairs(&[("start", "1"), ("stop", "1")]));
        assert!(x.contains("<text xml:lang=\"it\">Voi</text>"));
        // over another grace note, onto a chord, and out of the bar before
        let x = ok("bar 1\nP.1: g:ef4/16~ g:f4/16 <c4 ef4>/4 r g:d4/8~\nbar 2\nP.1: d4/2\n");
        assert_eq!(
            marks(&x, "tie"),
            pairs(&[("start", "1"), ("stop", "1"), ("start", "1"), ("stop", "1")])
        );
        // one that lands on no note is left out, and said
        let c = compile(&format!("{HEAD}bar 1\nV: g:g4/16~ f4/2\nV lyrics: Voi\n")).unwrap();
        assert!(marks(&c.musicxml, "tie").is_empty() && marks(&c.musicxml, "tied").is_empty());
        assert!(c.warnings[0].contains("the tie on the grace note g4 lands on no note"));
        // a tie of the notes around a grace note still passes over it
        let x = ok("bar 1\nV: f4/4~ g:g4/16 f4/4\nV lyrics: Voi\n");
        assert_eq!(marks(&x, "tie"), pairs(&[("start", "1"), ("stop", "1")]));
    }

    #[test]
    fn what_is_open_at_once_in_a_part_takes_a_number_of_its_own() {
        // a hairpin on each staff of the piano at once; then one after the other on one staff
        let x = ok("bar 1\nP.1: \\< c5/4 c5 \\!\nP.2: \\> c3/4 c3 \\!\nbar 2\nP.1: \\< c5/4 \\! \\> c5 \\!\n");
        assert_eq!(
            marks(&x, "wedge"),
            pairs(&[
                ("crescendo", "1"),
                ("stop", "1"),
                ("diminuendo", "2"),
                ("stop", "2"),
                ("crescendo", "1"),
                ("stop", "1"),
                ("diminuendo", "1"),
                ("stop", "1")
            ])
        );
        // two on one staff, each written in its own voice's line
        let x = ok("bar 1\nP.1: \\< c5/4 c5 \\!\nP.1/2: \\> c4/4 c4 \\!\n");
        assert_eq!(
            marks(&x, "wedge"),
            pairs(&[
                ("crescendo", "1"),
                ("stop", "1"),
                ("diminuendo", "2"),
                ("stop", "2")
            ])
        );
        // one that ends in the second voice's line where the next starts in the first's: by
        // time the first is over, as written it is not, so the next takes another number
        let x = ok("bar 1\nP.1: \\< c5/4 \\> c5 \\!\nP.1/2: c4/4 \\! c4\n");
        assert_eq!(
            marks(&x, "wedge"),
            pairs(&[
                ("crescendo", "1"),
                ("diminuendo", "2"),
                ("stop", "2"),
                ("stop", "1")
            ])
        );
        // slurs: the left hand's ends on the beat where the right hand's starts, and the left
        // hand is written after the right
        let x = ok("bar 1\nP.1: c5/2\nP.2: c3/4( d3\nbar 2\nP.1: c5/4( d5)\nP.2: e3/2)\n");
        assert_eq!(
            marks(&x, "slur"),
            pairs(&[("start", "1"), ("start", "2"), ("stop", "2"), ("stop", "1")])
        );
        // one after another in a voice, and a slur that ends where the next starts
        let x = ok("bar 1\nV: c5/8( d5) e5( f5)(\nbar 2\nV: g5/2)\n");
        assert!(marks(&x, "slur").iter().all(|m| m.1 == "1"));
        // glissandos in two voices at once
        let x = ok("bar 1\nP.1: c5/4-gliss c6\nP.1/2: c4/4-gliss e4\n");
        assert_eq!(
            marks(&x, "glissando"),
            pairs(&[("start", "1"), ("stop", "1"), ("start", "2"), ("stop", "2")])
        );
        // lines of dashes and ottava lines likewise
        let x =
            ok("bar 1\nP.1: _\"cresc.\"-- c5/2 \\--\nP.2: _\"dim.\"-- \\8vb c3/2 \\-- \\loco\n");
        assert_eq!(
            marks(&x, "dashes"),
            pairs(&[("start", "1"), ("stop", "1"), ("start", "2"), ("stop", "2")])
        );
        let x = ok("bar 1\nP.1: \\8va c5/2 \\loco\nP.2: \\8vb:voice c3/2 \\loco\nP.2/2: \\8vb:voice c2/2 \\loco\n");
        assert_eq!(
            marks(&x, "octave-shift"),
            pairs(&[
                ("down", "1"),
                ("stop", "1"),
                ("up", "2"),
                ("stop", "2"),
                ("up", "3"),
                ("stop", "3")
            ])
        );
    }

    #[test]
    fn accidentals_go_by_the_staff_and_the_line_a_note_is_printed_on() {
        let naturals = |x: &str| x.matches("<accidental>natural</accidental>").count();
        // in B flat: a B natural drawn on the lower staff, then one on its own staff: each
        // staff shows its own; two on one staff show one
        let x = ok("bar 1\nP.1: b3/4@2 b3/4\nP.2: R\n");
        assert_eq!(naturals(&x), 2, "{x}");
        let x = ok("bar 1\nP.1: b3/4 b3/4\nP.2: R\n");
        assert_eq!(naturals(&x), 1);
        // and the lower staff's own note after it needs none
        let x = ok("bar 1\nP.1: b3/4@2 r\nP.2: r/4 b3\n");
        assert_eq!(naturals(&x), 1);
        // under an ottava line a C sharp printed in the third space, then with the line over a
        // C printed there: a natural, though they sound an octave apart; and a C sharp printed
        // an octave higher that sounds as the first did shows its own sharp
        let x = ok("bar 1\nP.1: \\8va cs5/4 \\loco c5\nP.2: R\n");
        assert_eq!(naturals(&x), 1, "{x}");
        let x = ok("bar 1\nP.1: \\8va cs5/4 \\loco cs6\nP.2: R\n");
        assert_eq!(x.matches("<accidental>sharp</accidental>").count(), 2);
    }

    #[test]
    fn the_output_is_the_texts_alone() {
        let a = ok("bar 1\nV: f4/2\n");
        let b = ok("bar 1\nV: f4/2\n");
        assert_eq!(a, b);
    }
}
