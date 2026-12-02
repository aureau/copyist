//! Why a text, a file or an edit is refused: a kind, a place, and the sentence said.

use crate::fill::VoiceFill;
use crate::model::{EventId, PitchKey, VoiceKey};
use std::fmt;

/// A refusal: what kind it is (with what an outside reader needs of it as data), where it is
/// (the bar as the text numbers it, the voice, the line of the text, the note), and the sentence
/// as `fm-transcribe`'s `compile` has always said it.
///
/// The sentence is the cause. What it was found inside (the line of the text it is on,
/// `line 12: V: c4/4 d4/4`, or what was being read, `voice number`) is its context, said before
/// it as `anyhow` says a context: `{}` gives the outermost context alone (or the sentence where
/// there is none), `{:#}` the contexts and the sentence joined by `: `.
///
/// It is boxed, to be small on the way out of every function that may refuse; its fields are
/// [`Details`]'s, read through it (`refusal.kind`, `refusal.bar`).
#[derive(Debug, Clone, PartialEq)]
pub struct Refusal(Box<Details>);

/// What a [`Refusal`] holds.
#[derive(Debug, Clone, PartialEq)]
pub struct Details {
    pub kind: Kind,
    /// The bar's number as the text says it, where the refusal names one.
    pub bar: Option<i64>,
    /// The voice, where the refusal names one.
    pub voice: Option<VoiceKey>,
    /// The line of the text, where the refusal names one.
    pub line: Option<usize>,
    /// The note it is about, where there is one.
    pub note: Option<EventId>,
    said: String,
    /// What it was found inside, innermost first.
    context: Vec<String>,
}

/// What kind of refusal: by family, with what an outside reader acts on as data. (An editor's
/// own kinds are to come: the enum is non-exhaustive.)
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum Kind {
    /// The text does not read: a line or a token that is not `.fmn`.
    Syntax(Syntax),
    /// A bar's voices do not add up.
    Fill(Fill),
    /// A tie that does not land.
    Tie(Tie),
    /// A slur that does not pair.
    Slur(Slur),
    /// A hairpin that does not pair.
    Hairpin(Hairpin),
    /// A line of dashes after words that does not pair.
    Dashes(Dashes),
    /// An ottava line that does not pair.
    Ottava(Ottava),
    /// A trill's wavy line that does not pair.
    TrillLine(TrillLine),
    /// A glissando that does not land.
    Glissando(Glissando),
    /// A bar's line of words that does not fit its notes.
    Lyrics(Lyrics),
    /// More of a kind of span open at once in a part than can be told apart by number: `what`
    /// as the sentence says it (`slurs`, `lines of dashes`, `hairpins`, ...).
    TooManyOpen { what: &'static str },
    /// A score with no time signature before its first bar.
    NoTime,
    /// What the MusicXML writer refuses.
    Write(Write),
    /// What has no `.fmn` form ([`crate::fmn::print`]).
    Print(Print),
    /// What should not happen: a fault of the program, not of the text.
    Internal,
    /// Not yet given a kind of its own.
    Other,
}

/// The text's syntax, by what was being read.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum Syntax {
    /// A number that does not read (the sentence is Rust's own: `invalid digit found in string`).
    Number,
    /// A quoted text: unclosed, missing, or with something after it.
    Quote,
    /// A line where it does not go (metadata after the parts, music outside a bar, ...).
    Misplaced,
    /// A line that is no line `.fmn` has.
    UnknownLine,
    /// Said twice where once is all (a part, a bar's line for a voice, a verse, a drum).
    Twice,
    /// A part's line (`part V "Voice" voice`): its id or an option.
    Part,
    /// A part named that the text has not declared.
    UnknownPart { id: String },
    /// A staff or a voice of a part that it has not (`P.3` of a part with two staves).
    Target,
    /// A bar's line (`bar 12 short`): its number, its order or an option.
    Bar,
    /// A text with no bar.
    NoBars,
    /// A key (`key -2 major`, `\key:-3`).
    Key,
    /// A time (`time 3/4`).
    Time,
    /// A clef (`clef P.2 bass`, `\clef:treble`).
    Clef,
    /// A tempo (`tempo "Allegro" 4=120`).
    Tempo,
    /// A part's drums.
    Drums,
    /// A staff's lines or tuning (`staff D.1 lines=1`).
    Staff,
    /// A jump (`jump segno`).
    Jump,
    /// An ending's numbers (`ending 1,2`).
    Ending,
    /// A bar line (`barline final`).
    Barline,
    /// A line of words' head (`V lyrics2 lang=de:`).
    LyricsLine,
    /// A pitch (`bf4`).
    Pitch,
    /// A length (`/8`, `/4.`, a share of the written time).
    Duration,
    /// A tuplet (`3:2{ ... }`).
    Tuplet,
    /// A chord (`<c4 e4 g4>/2`).
    Chord,
    /// A beam group (`[ ... ]`).
    Beam,
    /// A grace note.
    Grace,
    /// A tremolo.
    Tremolo,
    /// A note's or a rest's marks: one unknown, or one that what it is on cannot have.
    Mark,
    /// A slur's name (`(2`).
    SlurName,
}

/// A bar whose voices do not add up.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum Fill {
    /// A voice that lasts other than the bar wants: `bar 12: P.1/2 lasts 5/4, other voices 4/4`
    /// where the bar is measured by its voices (`odd`: a pickup, a short or a free bar, or one
    /// in no time), else `bar 12 (line 40): P.1/2 lasts 5/4, the bar 1 (4/4)`.
    Voice { fill: VoiceFill, odd: bool },
    /// A pickup that is not the first bar.
    Pickup,
}

/// A tie that does not land.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum Tie {
    /// The tie from bar `from_bar` wants the pitch `wants` next, and the note there is `found`
    /// (the pitches as they sound).
    WantsPitch {
        from_bar: i64,
        wants: PitchKey,
        found: Vec<PitchKey>,
    },
    /// A tie from bar `from_bar` ends on a rest.
    OnRest { from_bar: i64 },
    /// A tie on `pitch` (as it sounds) from bar `from_bar` lands on no note; `held`: a tie held
    /// over what follows (`~~`).
    NeverLands {
        pitch: PitchKey,
        from_bar: i64,
        held: bool,
    },
}

/// A slur that does not pair.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum Slur {
    /// `)` with no slur open.
    EndsNeverBegan,
    /// `)k` with no slur so named open.
    NamedEndsNeverBegan { name: u8 },
    /// `(k` while the one of that name from bar `from_bar` is open.
    NamedBeginsWhileOpen { name: u8, from_bar: i64 },
    /// A slur from bar `from_bar` that never ends.
    NeverEnds { from_bar: i64 },
    /// The slur `(k` in `part` from bar `from_bar` that never ends.
    NamedNeverEnds {
        name: u8,
        part: String,
        from_bar: i64,
    },
}

/// A hairpin that does not pair. `staff` is (part, staff); `number` is 1 for a plain hairpin,
/// `k` for `\<k`'s.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum Hairpin {
    /// `\!` closes no hairpin on the staff.
    ClosesNone { staff: (String, u8), number: u8 },
    /// A hairpin opens while one from bar `from_bar` is open.
    OpensWhileOpen {
        staff: (String, u8),
        number: u8,
        from_bar: i64,
    },
    /// A hairpin from bar `from_bar` is never closed.
    NeverClosed {
        staff: (String, u8),
        number: u8,
        from_bar: i64,
    },
}

/// A line of dashes after words that does not pair (the voice is the refusal's).
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum Dashes {
    /// A line opens while the one from bar `from_bar` is open.
    OpensWhileOpen { from_bar: i64 },
    /// `\--` ends no line.
    EndsNone,
    /// A line from bar `from_bar` is never closed.
    NeverClosed { from_bar: i64 },
}

/// An ottava line that does not pair: over a staff (part, staff), or over one voice of it.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum Ottava {
    /// A line opens while the one from bar `from_bar` is open.
    OpensWhileOpen {
        staff: (String, u8),
        voice: Option<u8>,
        from_bar: i64,
    },
    /// `\loco` ends no line on the staff.
    EndsNone { staff: (String, u8) },
    /// A line over a voice and one over its staff at once.
    VoiceAndStaff,
    /// A line from bar `from_bar` is never closed.
    NeverClosed {
        staff: (String, u8),
        voice: Option<u8>,
        from_bar: i64,
    },
}

/// A trill's wavy line that does not pair.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum TrillLine {
    /// `-trstop` with no line open.
    EndsNeverBegan,
    /// `-trstart` while the one from bar `from_bar` is open.
    StartsWhileOpen { from_bar: i64 },
    /// A line from bar `from_bar` that never ends.
    NeverEnds { from_bar: i64 },
}

/// A glissando that does not land.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum Glissando {
    /// The glissando from bar `from_bar` ends on a rest.
    OnRest { from_bar: i64 },
    /// A glissando from bar `from_bar` has no note to land on.
    NeverLands { from_bar: i64 },
}

/// A bar's line of words that does not fit its notes.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum Lyrics {
    /// `tokens` tokens for `sung` sung notes.
    Count { tokens: usize, sung: usize },
    /// `_` with no syllable before it to hold.
    HoldsNothing,
    /// A token with no letters.
    NoLetters { token: String },
}

/// What the MusicXML writer refuses.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum Write {
    /// A figure of figured bass it cannot write.
    Figure,
    /// A chord symbol it does not know.
    ChordSymbol,
    /// A note drawn on staff `staff` of a part with `staves`.
    NoSuchStaff { staff: u8, staves: u8 },
}

/// What has no `.fmn` form.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum Print {
    /// A bar the score has not.
    NoBar,
    /// A part's transposition with no `in=`.
    Transposition,
    /// A clef with no name.
    Clef,
    /// A note's marks: one with no token, or in an order no text gives.
    Marks,
    /// A slur no text gives.
    Slur,
    /// A verse's language that no text gives.
    VerseLanguage,
    /// A syllable no token gives.
    Syllable,
}

impl Refusal {
    /// A refusal of `kind` saying `said`, at no place yet.
    pub fn new(kind: Kind, said: impl Into<String>) -> Refusal {
        Refusal(Box::new(Details {
            kind,
            bar: None,
            voice: None,
            line: None,
            note: None,
            said: said.into(),
            context: Vec::new(),
        }))
    }

    pub(crate) fn other(said: impl Into<String>) -> Refusal {
        Refusal::new(Kind::Other, said)
    }

    /// With the bar it names.
    pub fn bar(mut self, bar: i64) -> Refusal {
        self.bar = Some(bar);
        self
    }

    /// With the voice it names.
    pub fn voice(mut self, voice: VoiceKey) -> Refusal {
        self.voice = Some(voice);
        self
    }

    /// With the line of the text it names.
    pub fn line(mut self, line: usize) -> Refusal {
        self.line = Some(line);
        self
    }

    /// With the note it is about.
    pub fn note(mut self, note: EventId) -> Refusal {
        self.note = Some(note);
        self
    }

    /// The sentence, without its context.
    pub fn sentence(&self) -> &str {
        &self.said
    }

    /// What it was found inside, innermost first (`line 12: V: c4/4 d4/4`).
    pub fn context(&self) -> &[String] {
        &self.context
    }

    /// Found inside `context`: said before what it was said with so far.
    pub fn within(mut self, context: impl fmt::Display) -> Refusal {
        self.context.push(context.to_string());
        self
    }

    /// Found on line `ln` of a text, `raw`: that line (where it names none) and the line as its
    /// context, `line 12: V: c4/4 d4/4`, as the parser says where a refusal is.
    pub fn on_line(mut self, ln: usize, raw: &str) -> Refusal {
        self.line.get_or_insert(ln);
        self.within(format!("line {ln}: {}", raw.trim()))
    }

    /// The same refusal said otherwise (as part of a longer sentence), with no context.
    pub(crate) fn said_as(mut self, said: String) -> Refusal {
        self.said = said;
        self.context.clear();
        self
    }

    /// The same refusal with no context: the sentence alone.
    pub fn without_context(&self) -> Refusal {
        let mut r = self.clone();
        r.context.clear();
        r
    }
}

impl std::ops::Deref for Refusal {
    type Target = Details;
    fn deref(&self) -> &Details {
        &self.0
    }
}

impl std::ops::DerefMut for Refusal {
    fn deref_mut(&mut self) -> &mut Details {
        &mut self.0
    }
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if f.alternate() {
            for c in self.context.iter().rev() {
                write!(f, "{c}: ")?;
            }
            f.write_str(&self.said)
        } else {
            f.write_str(self.context.last().unwrap_or(&self.said))
        }
    }
}

impl std::error::Error for Refusal {}

/// A result refused with a [`Refusal`].
pub type Result<T, E = Refusal> = std::result::Result<T, E>;

/// A context put on a refusal, as `anyhow::Context` puts one on an error.
pub(crate) trait Within<T> {
    fn within(self, context: impl fmt::Display) -> Result<T>;
}

impl<T, E: Into<Refusal>> Within<T> for std::result::Result<T, E> {
    fn within(self, context: impl fmt::Display) -> Result<T> {
        self.map_err(|e| e.into().within(context))
    }
}

impl From<std::num::ParseIntError> for Refusal {
    fn from(e: std::num::ParseIntError) -> Refusal {
        Refusal::other(e.to_string())
    }
}

impl From<std::num::ParseFloatError> for Refusal {
    fn from(e: std::num::ParseFloatError) -> Refusal {
        Refusal::other(e.to_string())
    }
}

/// `anyhow::anyhow!`'s like: a refusal not yet given a kind.
macro_rules! anyhow {
    ($msg:literal $(,)?) => {
        $crate::refusal::Refusal::other(format!($msg))
    };
    ($fmt:literal, $($arg:tt)*) => {
        $crate::refusal::Refusal::other(format!($fmt, $($arg)*))
    };
    ($e:expr $(,)?) => {
        $crate::refusal::Refusal::other(($e).to_string())
    };
}

/// A refusal of a kind, its sentence made as `format!` makes one.
macro_rules! refuse {
    ($kind:expr, $($fmt:tt)*) => {
        $crate::refusal::Refusal::new($kind, format!($($fmt)*))
    };
}

/// `anyhow::bail!`'s like.
macro_rules! bail {
    ($($t:tt)*) => {
        return Err($crate::refusal::anyhow!($($t)*))
    };
}

pub(crate) use {anyhow, bail, refuse};
