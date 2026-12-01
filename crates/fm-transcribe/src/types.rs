use super::*;
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct Pitch {
    pub(crate) step: char,
    pub(crate) alter: i8,
    pub(crate) octave: i8,
    /// `!` forces the accidental, `?` shows it in parentheses.
    pub(crate) force: Option<bool>,
    /// `??`: the accidental is shown in square brackets (an editor's).
    pub(crate) bracket: bool,
    pub(crate) tie: bool,
    /// The tie is held over the notes that follow (`~~`): it lands on the part's next note of
    /// its pitch, not on its voice's next note.
    pub(crate) held: bool,
}

impl Pitch {
    pub(crate) fn key(&self) -> (char, i8, i8) {
        (self.step, self.alter, self.octave)
    }
    pub(crate) fn name(&self) -> String {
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
pub(crate) enum Kind {
    Pitches(Vec<Pitch>),
    Rest,
    /// A whole bar's rest (`R`).
    BarRest,
    /// Time that passes with nothing written (`s`).
    Space,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BeamMark {
    Begin,
    Continue,
    End,
    ForwardHook,
    BackwardHook,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct Lyric {
    pub(crate) text: String,
    pub(crate) syllabic: &'static str,
    pub(crate) extend: bool,
    /// The verse's own language, where its line said one (`V lyrics2 lang=en:`).
    pub(crate) lang: Option<String>,
}

#[derive(Debug, Clone)]
pub(crate) struct NoteEv {
    pub(crate) kind: Kind,
    /// 1 whole, 2 half, 4 quarter, 8 eighth, ...
    pub(crate) base: u32,
    pub(crate) dots: u32,
    /// The tuplets it is in, outermost first: (actual, normal, first of the
    /// group, last of the group).
    pub(crate) tuplets: Vec<(u32, u32, bool, bool)>,
    /// Fingering, one number per pitch from the first written (or one for all).
    pub(crate) fingers: Vec<u8>,
    /// A tremolo's strokes and its type: `single` on one note, `start` and
    /// `stop` for the two notes of an alternating tremolo (each sounding
    /// half its printed value).
    pub(crate) tremolo: Option<(u8, &'static str)>,
    /// A glissando starts here.
    pub(crate) gliss_start: bool,
    /// Drawn on another staff of the part than its voice's (cross-staff).
    pub(crate) on_staff: Option<u8>,
    /// `Some(slashed)` for a grace note.
    pub(crate) grace: Option<bool>,
    /// A grace note after its note (a trill's closing notes, a Nachschlag): the share of that
    /// note's time it takes, in percent. 0 for one before its note.
    pub(crate) steal: u32,
    /// The notehead's shape when not the usual (`x`, `diamond`, ...), or `none` for a note
    /// with no head.
    pub(crate) notehead: Option<&'static str>,
    /// The head filled or hollow against its value (`-head:filled`, `-head:hollow`).
    pub(crate) head_fill: Option<bool>,
    /// Printed small (a cue note: `<type size="cue">`), the time it takes still its own.
    pub(crate) cue: bool,
    /// The share of its written value it lasts where that is not the whole of it (`/8*2/3`:
    /// an eighth that lasts two thirds of one, with no tuplet said).
    pub(crate) scale: Option<(u32, u32)>,
    /// A trill's wavy line: one starts here (after the trill sign), one that started on an
    /// earlier note ends here, or one is this note's own, from it to its end (`-trline`).
    pub(crate) wavy_start: bool,
    pub(crate) wavy_stop: bool,
    pub(crate) wavy_whole: bool,
    /// A cue note: small and not played (`-cue:silent`, MusicXML's `<cue/>`).
    pub(crate) silent: bool,
    pub(crate) slur_starts: u32,
    pub(crate) slur_stops: u32,
    /// The slurs it starts and ends by name (`(2`, `)2`): each ends the slur of its name,
    /// whichever voice of the part that started in and whatever others are open.
    pub(crate) named_slur_starts: Vec<u8>,
    pub(crate) named_slur_stops: Vec<u8>,
    pub(crate) articulations: Vec<String>,
    pub(crate) dur: Q,
    pub(crate) onset: Q,
    pub(crate) manual_beam: Option<u32>,
    pub(crate) line: usize,
}

/// What is worked out for a note from what the text says of it and of the notes around it
/// (`place`): never said, and made anew whenever the notes are placed. `Doc::derived[n]` is
/// `Doc::notes[n]`'s.
#[derive(Debug, Clone)]
pub(crate) struct Derived {
    /// A glissando ends here.
    pub(crate) gliss_stop: bool,
    /// The numbers of the glissando that ends here and of the one that starts here.
    pub(crate) gliss_nums: (u8, u8),
    /// The octaves an ottava line over it moved its pitches by: it is printed that much lower
    /// (or higher) than it sounds.
    pub(crate) ottava: i8,
    /// Under a percussion clef: no pitch, a place on the staff (where a treble clef would put
    /// the pitch written).
    pub(crate) unpitched: bool,
    /// The numbers of the wavy line that starts here and of the one that ends here.
    pub(crate) wavy_nums: (u8, u8),
    /// The numbers its slurs take, unique among the slurs open at once in
    /// the part (the reader pairs a part's slurs by number).
    pub(crate) slur_start_nums: Vec<u8>,
    pub(crate) slur_stop_nums: Vec<u8>,
    /// The note continues a tie from the note before.
    pub(crate) tie_stop: Vec<(char, i8, i8)>,
    /// Those of `tie_stop` a tie held over other notes (`~~`) lands on: the note is a new one
    /// in its voice's line, and takes a lyric token.
    pub(crate) held_stop: Vec<(char, i8, i8)>,
    /// The pitches a grace note's tie lands on here. The note is still a new one (it takes its
    /// syllable and its accidental as any other): only the tie's end is written on it.
    pub(crate) grace_tie_stop: Vec<(char, i8, i8)>,
    /// The syllables it sings, by verse, each with its place in its word.
    pub(crate) lyrics: BTreeMap<u32, Lyric>,
    pub(crate) beams: Vec<BeamMark>,
    pub(crate) stem: Option<&'static str>,
    pub(crate) accidentals: Vec<Option<(i8, bool)>>,
}

impl Default for Derived {
    fn default() -> Derived {
        Derived {
            gliss_stop: false,
            gliss_nums: (1, 1),
            ottava: 0,
            unpitched: false,
            wavy_nums: (1, 1),
            slur_start_nums: Vec::new(),
            slur_stop_nums: Vec::new(),
            tie_stop: Vec::new(),
            held_stop: Vec::new(),
            grace_tie_stop: Vec::new(),
            lyrics: BTreeMap::new(),
            beams: Vec::new(),
            stem: None,
            accidentals: Vec::new(),
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) enum DirKind {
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
pub(crate) struct DirEv {
    pub(crate) kind: DirKind,
    pub(crate) at: Q,
}

#[derive(Debug, Clone)]
pub(crate) enum Item {
    Note(usize),
    Dir(DirEv),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Clef {
    pub(crate) sign: &'static str,
    pub(crate) line: u8,
    pub(crate) octave: i8,
}

#[derive(Debug, Clone)]
pub(crate) struct Part {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) staves: u8,
    pub(crate) program: u8,
    pub(crate) sound: String,
    pub(crate) lang: Option<String>,
    /// Unpitched percussion (`drums`): MIDI channel 10, a percussion clef unless another is
    /// said.
    pub(crate) drums: bool,
    /// A transposing part (`in=bf3`: the note that sounds where c4 is written), as MusicXML's
    /// (diatonic, chromatic) steps from written to sounding.
    pub(crate) transpose: Option<(i32, i32)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Time {
    pub(crate) beats: u32,
    pub(crate) beat_type: u32,
    /// Printed as a sign, not as numbers: `common` (C) or `cut`; `none` where no time is
    /// printed and none kept (beats and beat type 0).
    pub(crate) symbol: Option<&'static str>,
    /// The groups of a time printed as a sum (`3+2/8`), 0 after the last; all 0 when plain.
    pub(crate) groups: [u8; 6],
}

impl Time {
    pub(crate) const fn plain(beats: u32, beat_type: u32, symbol: Option<&'static str>) -> Time {
        Time {
            beats,
            beat_type,
            symbol,
            groups: [0; 6],
        }
    }
    /// No time at all (`time none`): a bar holds what its voices hold.
    pub(crate) fn unmeasured(&self) -> bool {
        self.beat_type == 0
    }
    pub(crate) fn length(&self) -> Q {
        if self.unmeasured() {
            return Q::ZERO;
        }
        Q::new(4 * self.beats as i64, self.beat_type as i64)
    }
    /// The beats as printed: `3+2`, or the number.
    pub(crate) fn beats_text(&self) -> String {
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
    pub(crate) fn beam_group(&self) -> Q {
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
pub(crate) enum Scope {
    Part(String),
    Staff(String, u8),
}

impl Scope {
    pub(crate) fn part(&self) -> &str {
        match self {
            Scope::Part(p) | Scope::Staff(p, _) => p,
        }
    }
    pub(crate) fn covers(&self, part: &str, staff: u8) -> bool {
        match self {
            Scope::Part(p) => p == part,
            Scope::Staff(p, s) => p == part && *s == staff,
        }
    }
}

/// A key or a time as it holds staff by staff: the score's, unless a part or a staff has its
/// own.
#[derive(Debug, Clone)]
pub(crate) struct Held<T> {
    pub(crate) score: T,
    pub(crate) own: Vec<(Scope, T)>,
}

impl<T: Clone> Held<T> {
    pub(crate) fn new(score: T, own: &[(Scope, T)]) -> Self {
        let mut held = Held {
            score,
            own: Vec::new(),
        };
        held.take(None, own);
        held
    }
    /// A bar's lines: the score's first (every staff's: what a part had of its own ends
    /// there), then the parts' and the staves' own.
    pub(crate) fn take(&mut self, score: Option<&T>, own: &[(Scope, T)]) {
        if let Some(v) = score {
            self.score = v.clone();
            self.own.clear();
        }
        for (scope, v) in own {
            self.set(scope, v.clone());
        }
    }
    pub(crate) fn set(&mut self, scope: &Scope, v: T) {
        // a part's replaces what its staves had; a staff's is looked for before its part's
        self.own.retain(|(s, _)| match scope {
            Scope::Part(p) => s.part() != p,
            staff => s != staff,
        });
        self.own.push((scope.clone(), v));
    }
    pub(crate) fn of(&self, part: &str, staff: u8) -> &T {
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
pub(crate) type VoiceKey = (String, u8, u8);
/// A drum's place on a percussion staff: the step and octave a treble clef gives it, and the
/// notehead where the place is that head's alone.
pub(crate) type DrumPlace = (char, i8, Option<&'static str>);
/// A verse of a voice: (part, staff, voice, verse).
pub(crate) type VerseKey = (String, u8, u8, u32);
/// A pitch as a tie matches it: (step, alter, octave).
pub(crate) type PitchKey = (char, i8, i8);
/// A mark or a note where it is written: the bar (its place among the bars), the voice, and
/// its place in the voice's line.
pub(crate) type MarkId = (usize, VoiceKey, usize);
/// What starts at one mark or note and ends at another (a slur, a hairpin, a line).
pub(crate) type Span = (MarkId, MarkId);
/// A bar's line of words: its tokens and its line in the text.
pub(crate) type LyricLine = (Vec<String>, usize);
/// Per verse: the note with the last syllable, and whether it goes on.
pub(crate) type LyricState = BTreeMap<VerseKey, (Option<usize>, bool)>;

#[derive(Debug, Clone, Default)]
pub(crate) struct Bar {
    pub(crate) number: i64,
    pub(crate) line: usize,
    pub(crate) pickup: bool,
    pub(crate) short: bool,
    /// A bar of no fixed length (a cadenza): its voices need not fill the time.
    pub(crate) free: bool,
    pub(crate) new_system: bool,
    pub(crate) new_page: bool,
    pub(crate) key: Option<(i8, String)>,
    pub(crate) time: Option<Time>,
    /// The keys and times of a part's or a staff's own (`key P -3 major`, `time P.2 6/8`).
    pub(crate) own_keys: Vec<(Scope, (i8, String))>,
    pub(crate) own_times: Vec<(Scope, Time)>,
    pub(crate) clefs: Vec<(String, u8, Clef)>,
    pub(crate) tempo: Option<Tempo>,
    pub(crate) left: Option<&'static str>,
    pub(crate) right: Option<&'static str>,
    /// The jumps marked on the bar, in the order written (`jump ...`).
    pub(crate) jumps: Vec<Jump>,
    /// The ending (volta) the bar is in, as its numbers (`ending 1`, `ending 1,2`).
    pub(crate) ending: Option<String>,
    pub(crate) voices: BTreeMap<VoiceKey, Vec<Item>>,
    /// (part, staff, voice, verse) -> (tokens, line)
    pub(crate) lyrics: BTreeMap<VerseKey, LyricLine>,
    /// The languages lyrics lines name here: (part, verse, language).
    pub(crate) lyric_langs: Vec<(String, u32, String)>,
}

/// A jump mark (`jump NAME` in a bar): where the music goes on a later pass.
/// Written as MusicXML's sign or words with its `<sound>` playback hint,
/// which a player follows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Jump {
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
    pub(crate) fn named(w: &str) -> Option<Jump> {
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
    pub(crate) fn at_start(self) -> bool {
        matches!(self, Jump::Segno | Jump::Coda)
    }
}

#[derive(Default, Clone)]
pub(crate) struct Doc {
    pub(crate) meta: Vec<(String, String)>,
    pub(crate) parts: Vec<Part>,
    pub(crate) key: (i8, String),
    pub(crate) time: Option<Time>,
    pub(crate) own_keys: Vec<(Scope, (i8, String))>,
    pub(crate) own_times: Vec<(Scope, Time)>,
    pub(crate) clefs: Vec<(String, u8, Clef)>,
    /// What a `staff` line says of a staff: (part, staff, its lines, its strings' tuning from
    /// the lowest line up).
    pub(crate) staff_details: Vec<(String, u8, Option<u8>, Vec<Pitch>)>,
    /// The drums of a percussion staff's places (`drum D f4 36 "Bass Drum"`, `drum D g5:x 42
    /// "Hi-hat"`): (part, the place as the pitch a treble clef gives it and the head if the
    /// drum is that head's alone, the MIDI note, the name).
    pub(crate) drums: Vec<(String, DrumPlace, u8, String)>,
    pub(crate) tempo: Option<Tempo>,
    pub(crate) bars: Vec<Bar>,
    pub(crate) notes: Vec<NoteEv>,
    /// What placing worked out for each of `notes` ([`Derived`]), as far as they are placed.
    pub(crate) derived: Vec<Derived>,
    /// The numbers of the ottava lines' marks where not 1 ([`number_spans`]).
    pub(crate) octave_numbers: BTreeMap<MarkId, u8>,
}

impl Doc {
    pub(crate) fn meta(&self, k: &str) -> Option<&str> {
        self.meta
            .iter()
            .find(|(a, _)| a == k)
            .map(|(_, v)| v.as_str())
    }
    pub(crate) fn part(&self, id: &str) -> Option<&Part> {
        self.parts.iter().find(|p| p.id == id)
    }
}

/// A tempo's number: the beat's note and its count a minute as written, the same in quarter
/// notes a minute, and whether the number is printed (`4=72!`) or ours, for playing only.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Bpm {
    pub(crate) base: u32,
    pub(crate) dotted: bool,
    pub(crate) per: f64,
    pub(crate) quarters: f64,
    pub(crate) shown: bool,
}

/// A tempo mark: its words as printed, and its number.
pub(crate) type Tempo = (String, Option<Bpm>);
