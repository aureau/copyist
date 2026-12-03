//! The compiler's own MusicXML read back into a score: the inverse of [`crate::musicxml::write`],
//! element by element (round 1 of `docs/design/score-model.md`, section 4).
//!
//! [`read`] takes the file as typed data ([`super::xml::read_lenient`], with no gap) and cut into its pieces
//! ([`Source::scan`]), then makes the said layer of the model from it: the header's metadata and
//! parts; the first bar's keys, times, clefs and tempo as the score's header, the later ones as
//! the bars' frames; each part's measures voice by voice (a `<backup>` ends a voice, `<voice>`
//! names it), with chords, rests, whole-bar rests, time with nothing written, grace notes,
//! tuplets and every mark, and the directions where the writer took them from, each before its
//! note. Pitches are kept as written: the file's are where they sound under an ottava line, so
//! the line's shift is taken off once deriving has found it.
//!
//! Spans are linked from the file's starts and stops, each kind by its number, the ends of one
//! number taken in time; ties by their pitch, each stop taking the latest start that reaches it.
//! Each span's `.fmn` marks beside it (a pitch's `~` and `~~`, the slur counts, a hairpin's
//! name) are set as the parser would have them.
//!
//! Then everything derived is derived ([`crate::derive::derive_all`]), and where the file shows
//! what the derivation does not, it was said: an accidental shown that the rule would not show,
//! or shown in parentheses or brackets, is forced (`Pitch::force`, `Pitch::bracket`); beams
//! grouped otherwise are a hand's (`NoteEv::manual_beam`). Last, every measure is written again
//! from what was read and must be the file's bytes: what is not (a stem, an accidental the rule
//! shows and the file does not, anything else no said field explains) was not the compiler's
//! writing, and is an error naming the measure.

use super::source::Source;
use super::xml::{self, DirMark, Notation, Ornament, Technical, What};
use crate::derive::{self, beams_of, spell, written};
use crate::fmn::parse::middle_style_name;
use crate::model::*;
use crate::musicxml::{figure_xml, harmony_xml, write_measure};
use crate::tables::{BREVE, CLEFS, LONG, LYRIC_UNDERSCORE, MAXIMA, META_KEYS};
use crate::Q;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::ops::{Add as _, Mul as _};

/// Why a file is not read: where (the part and the measure, counted from 0 in file order, when
/// it is in one) and what.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReadError {
    pub part: Option<usize>,
    pub bar: Option<usize>,
    pub what: String,
}

impl fmt::Display for ReadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match (self.part, self.bar) {
            (Some(p), Some(b)) => write!(f, "part {}, measure {}: {}", p + 1, b + 1, self.what),
            (Some(p), None) => write!(f, "part {}: {}", p + 1, self.what),
            _ => write!(f, "{}", self.what),
        }
    }
}

impl std::error::Error for ReadError {}

impl From<xml::Unread> for ReadError {
    fn from(u: xml::Unread) -> Self {
        ReadError {
            part: u.part,
            bar: u.bar,
            what: format!("{}: {}", u.path, u.what),
        }
    }
}

type R<T> = Result<T, ReadError>;

fn fail<T>(part: usize, bar: usize, what: impl Into<String>) -> R<T> {
    Err(ReadError {
        part: Some(part),
        bar: Some(bar),
        what: what.into(),
    })
}

fn fail_score<T>(what: impl Into<String>) -> R<T> {
    Err(ReadError {
        part: None,
        bar: None,
        what: what.into(),
    })
}

/// A MusicXML text the compiler wrote, read back into the score it was written from, as far as
/// the file can tell: writing any measure again (`musicxml::write_measure`, into the divisions
/// in force where it stands) gives its bytes. The score keeps the text as its source
/// ([`Score::source`]).
///
/// The divisions are a running value through each part, as MusicXML has them: a measure an
/// edit wrote in its own opens by stating them and closes by stating the file's again
/// (`write_measure`); its lengths are read in its own up to that closing statement, and in the
/// file's after it. What each measure is written into is kept with the source
/// ([`Source::divisions_into`]).
///
/// Where the writer writes two said forms alike, the plainest is taken:
/// - the first bar's key, time, clefs and tempo are the header's, not the bar's;
/// - a key or a time every staff states is the score's (the commonest where they differ), a
///   part's own where its staves agree, else a staff's own;
/// - a bar's `<attributes>` before anything else in it is its frame's (a `key` or `clef` line),
///   not a change at the start of its first voice;
/// - a clef the first bar would write anyway (treble; bass on a second staff; percussion on a
///   part of drums) is not said;
/// - a tempo whose number is not printed is a quarter's;
/// - senza misura is `time none`; a line count its tuning already says is not said;
/// - a staff whose only line rests the whole bar, and would be given that rest unsaid, says
///   nothing;
/// - an accidental is forced only where the rule would not show it as the file does; a beam
///   group is a hand's only where the rule groups otherwise;
/// - an ottava line is the staff's (`\8va`), not one voice's, unless another is open on its staff
///   at once;
/// - a fermata over the note upright is `-fermata`; the figures' double sharp is `##`;
/// - a tuplet's ratio is the least its notes' `<time-modification>` gives, where the file
///   prints none;
/// - a whole bar's rest takes the value of the note before it in its line;
/// - a page break is not also a system break;
/// - a part's language is said where every syllable of the part has the same one;
/// - a tie lands on the next note (`~`) where the parser would land it there, else it is held
///   (`~~`); a hairpin is named only where another is open on its staff;
/// - a bar whose voices do not fill its time is `short` (`free` where one runs over), unless it
///   is a pickup (`implicit`) or under no time;
/// - a drum no note names is placed where no note is.
///
/// What the writer never writes (meta `notes`; the parts' ids, which are `P1`, `P2` ... here) is
/// not in the score read.
///
/// A file the compiler did not write is read by the general front-end (`foreign`) instead:
/// as far as the model can say it, every measure it cannot closed (`Score::gaps`). Only a text
/// that is not a partwise score, or whose parts have measures of different counts, is refused.
///
/// Which reader read it, and why the strict reader refused it, [`read_reporting`] says.
pub fn read(text: &str) -> R<Score> {
    read_reporting(text).map(|(score, _)| score)
}

/// Which reader read a file ([`read_reporting`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReadBy {
    /// The strict reader: the compiler's own MusicXML, every measure its bytes again.
    Strict,
    /// The general front-end (`foreign`): a file the strict reader refused.
    Foreign,
}

/// How a file was read: by which reader, and why the strict reader refused it where it did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReadReport {
    pub reader: ReadBy,
    /// The strict reader's refusal, where the file went to the foreign reader.
    pub strict_refusal: Option<ReadError>,
    /// The file says the compiler wrote it ([`COMPILER_MARK`] in its `<encoding>`).
    pub compiler_mark: bool,
}

impl ReadReport {
    /// The strict reader's refusal of a file that says the compiler wrote it: the compiler's own
    /// file that the strict reader cannot read back (a fault of the reader or of the writer, or
    /// a file edited since). The score is still read, by the foreign reader; this says so.
    pub fn own_file_refused(&self) -> Option<&ReadError> {
        self.strict_refusal.as_ref().filter(|_| self.compiler_mark)
    }
}

/// The mark the writer puts in every file it writes ([`crate::musicxml::write`]'s
/// `<encoding>`).
pub const COMPILER_MARK: &str = "<software>fermata-cli transcribe</software>";

/// [`read`], saying which reader read the file and why the strict reader refused it, where it
/// did. A file the strict reader refuses is read by the foreign reader as ever; a caller that
/// must know when the compiler's own file was refused asks [`ReadReport::own_file_refused`].
pub fn read_reporting(text: &str) -> R<(Score, ReadReport)> {
    let compiler_mark = text.contains(COMPILER_MARK);
    let (mut score, report) = match read_strict(text) {
        Ok(score) => {
            let report = ReadReport {
                reader: ReadBy::Strict,
                strict_refusal: None,
                compiler_mark,
            };
            (score, report)
        }
        Err(refusal) => {
            let score = foreign::read(text)?;
            let report = ReadReport {
                reader: ReadBy::Foreign,
                strict_refusal: Some(refusal),
                compiler_mark,
            };
            (score, report)
        }
    };
    in_list_order(&mut score);
    Ok((score, report))
}

/// The score's parts put in the order of the file's `<part-list>` ([`Source::list_order`]), as
/// MusicXML has a score's parts shown and played (and as its part groups, its braces and
/// brackets, are drawn: never split), where the readers read them as the `<part>` elements
/// stand in the file. Everything kept by a part's place follows it: its measures (their
/// frames' hints, closed or not, written anew or not) in the score; its pieces, divisions,
/// stated program and note trace in the source, which keeps the file's own order of the
/// `<part>`s to write the file back as it was ([`Source::written_order`]). The parts keep their
/// ids (`P1` the first `<part>` written). The compiler's files have the two orders alike: they
/// are unchanged.
fn in_list_order(score: &mut Score) {
    let Some(mut source) = score.source.take() else {
        return;
    };
    let order = source.list_order();
    let moved = order.iter().enumerate().any(|(k, &i)| k != i);
    if moved && order.len() == score.parts.len() {
        let mut old: Vec<Option<Part>> = std::mem::take(&mut score.parts)
            .into_iter()
            .map(Some)
            .collect();
        score.parts = order.iter().filter_map(|&i| old[i].take()).collect();
        source.reorder(&order);
    }
    score.source = Some(source);
}

#[path = "foreign.rs"]
mod foreign;

/// The strict reader: a file the compiler wrote, or a refusal.
fn read_strict(text: &str) -> R<Score> {
    let x = whole(text)?;
    let source = Source::scan(text).map_err(|e| ReadError {
        part: None,
        bar: None,
        what: e,
    })?;
    if source.parts().len() != x.parts.len() {
        return fail_score("the parts read are not the parts scanned");
    }
    let mut r = Reader::new(text, &x)?;
    r.header(&x)?;
    for (pi, p) in x.parts.iter().enumerate() {
        if p.measures.len() != x.parts[0].measures.len() {
            return Err(ReadError {
                part: Some(pi),
                bar: None,
                what: "its measures are not as many as the first part's".into(),
            });
        }
        r.frames.push(Vec::new());
        // (a part whose first measure states no divisions has the first part's)
        r.div = r.first_div;
        let mut into = Vec::with_capacity(p.measures.len());
        for (bi, m) in p.measures.iter().enumerate() {
            let at_start = r.div;
            r.measure(pi, bi, m)?;
            // (the first measure is written into what it leaves in force)
            into.push(if bi == 0 { r.div } else { at_start });
        }
        r.into.push(into);
    }
    r.frames()?;
    r.drums()?;
    r.langs();
    r.written_pitches()?;
    r.link()?;
    r.implied();
    r.differences()?;
    r.check(&source)?;
    let mut score = r.score;
    let mut source = source;
    source.set_divisions(r.first_div, r.into);
    source.set_events(r.events);
    source.set_programs_stated(r.programs);
    score.set_source(source);
    Ok(score)
}

/// The file as typed data, read by the one XML layer both readers share ([`xml::read_lenient`]):
/// a gap it records (in the header or in a measure) or an element of a measure it has no word
/// for refuses the file. What else it takes that the compiler never writes (a layout attribute,
/// a value of MusicXML's larger sets) is refused where each measure is written again
/// ([`Reader::check`]). Public so the law tools (`read_check`, `xml_check`) read as the reader does.
pub fn whole(text: &str) -> R<xml::XScore> {
    let x = xml::read_lenient(text)?;
    let refuse = |part, bar, g: &xml::Gap| ReadError {
        part,
        bar,
        what: format!("{}: {}", g.path, g.what),
    };
    if let Some(g) = x.header.gaps.first() {
        return Err(refuse(None, None, g));
    }
    for (pi, p) in x.parts.iter().enumerate() {
        for (bi, m) in p.measures.iter().enumerate() {
            if let Some(g) = m.gaps.first() {
                return Err(refuse(Some(pi), Some(bi), g));
            }
            if let Some(name) = m.items.iter().find_map(|i| match &i.what {
                What::Unknown(name) => Some(name),
                _ => None,
            }) {
                return fail(pi, bi, format!("element {name}"));
            }
        }
    }
    Ok(x)
}

/// What the file shows of a note that the model derives, or only the file's writing says:
/// compared with what deriving gives once the score is derived.
#[derive(Debug, Default, Clone)]
struct Shown {
    /// Each pitch's accidental: (its alteration, in parentheses, in brackets).
    accidentals: Vec<Option<(i8, bool, bool)>>,
    beams: Vec<&'static str>,
    /// Each pitch as the file has it: where it sounds.
    sounding: Vec<PitchKey>,
    /// The instrument each pitch names, in a part with drums.
    instruments: Vec<Option<String>>,
}

/// The lines numbered in the file.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Line {
    Slur,
    Glissando,
    Trill,
    Hairpin,
    Dashes,
    Ottava,
}

impl Line {
    fn kind(self) -> SpanKind {
        match self {
            Line::Slur => SpanKind::Slur,
            Line::Glissando => SpanKind::Glissando,
            Line::Trill => SpanKind::TrillLine,
            Line::Hairpin => SpanKind::Hairpin,
            Line::Dashes => SpanKind::Dashes,
            Line::Ottava => SpanKind::Ottava,
        }
    }
}

/// Where in the file a span's end is: its bar, its time there, and its place in the file's
/// order.
#[derive(Clone, Copy, Debug)]
struct When {
    bar: usize,
    at: Q,
    seq: usize,
}

fn by_time(a: &When, b: &When) -> std::cmp::Ordering {
    a.bar
        .cmp(&b.bar)
        .then((a.at.n() * b.at.d()).cmp(&(b.at.n() * a.at.d())))
        .then(a.seq.cmp(&b.seq))
}

/// A numbered line's start or stop, as the file has it.
#[derive(Clone, Debug)]
struct End {
    line: Line,
    start: bool,
    number: u8,
    anchor: Anchor,
    part: usize,
    when: When,
}

/// A tie's start or stop on one pitch of a note.
#[derive(Clone, Debug)]
struct TieEnd {
    part: usize,
    note: EventId,
    voice: (u8, u8),
    sounding: PitchKey,
    start: bool,
    when: When,
    grace: bool,
}

/// What a part's measure says of its bar.
#[derive(Clone, Debug, Default)]
struct Frame {
    number: i64,
    implicit: bool,
    new_page: bool,
    new_system: bool,
    repeat_start: bool,
    ending_start: Option<String>,
    ending_stop: Option<String>,
    /// The ending's start's printed text, its stop's kind (`stop`: a hook), and whether either
    /// is not printed.
    ending_text: Option<String>,
    ending_hook: Option<bool>,
    ending_hidden: bool,
    right: Option<&'static str>,
    keys: Vec<Option<(i8, String)>>,
    times: Vec<Option<Time>>,
    clefs: Vec<Option<Clef>>,
    tempo: Option<Tempo>,
    jumps: Vec<Jump>,
    /// Each voice's length in the file.
    totals: BTreeMap<(u8, u8), Q>,
}

/// Which of a line's beam groups are given by hand ([`Reader::beam_by_hand`]).
#[derive(Clone, Copy)]
enum Given {
    /// Those of two notes or more the rule groups otherwise.
    Groups,
    /// And a note the rule beams that the file leaves alone.
    Alone,
    /// Every group, and every note left alone.
    All,
}

/// A tuplet's ratio: (actual, normal).
type Ratio = (u32, u32);

/// Where a note or a mark is: (part, bar, voice, place in the line).
type Place = (usize, usize, (u8, u8), usize);

/// What the reader holds while it reads.
struct Reader<'t> {
    text: &'t str,
    /// The divisions in force as the file is read: a running value through each part.
    div: i64,
    /// The file's first statement of them (the first part's first measure's).
    first_div: i64,
    /// Each part's measures' divisions to write into ([`Source::divisions_into`]).
    into: Vec<Vec<i64>>,
    score: Score,
    shown: BTreeMap<EventId, Shown>,
    ends: Vec<End>,
    ties: Vec<TieEnd>,
    frames: Vec<Vec<Frame>>,
    marks: BTreeMap<MarkId, Place>,
    notes_at: BTreeMap<EventId, Place>,
    /// The parts' channels, as the file gives them.
    channels: Vec<Option<u32>>,
    /// The parts' drums, as the part list names them: (instrument id, name, MIDI note).
    drum_list: Vec<Vec<(String, String, u8)>>,
    /// An ottava line is in the file.
    ottava: bool,
    seq: usize,
    /// Each note's elements in the text: its `<note>`s, or its `<forward>` ([`Source::event_ranges`]).
    events: BTreeMap<EventId, Vec<std::ops::Range<u32>>>,
    /// Each part's MIDI program stated or not.
    programs: Vec<bool>,
}

/// A voice's line being read: the tuplets open, the note a chord's next note joins, the value a
/// whole bar's rest takes.
#[derive(Default)]
struct LineState {
    tuplets: Vec<(u32, u32)>,
    last: Option<EventId>,
    value: Option<(u32, u32)>,
    /// Grace notes with a `<time-modification>` and no tuplet open: in the tuplet the note
    /// after them starts, or the one before them ended.
    graces: Vec<EventId>,
    /// The tuplets of the note before.
    before: Vec<(u32, u32, bool, bool)>,
}

impl LineState {
    /// The grace notes waiting for their tuplets given these (none started or stopped on
    /// them).
    fn graces_in(&mut self, notes: &mut [NoteEv], tuplets: &[(u32, u32, bool, bool)]) {
        let tuplets: Vec<(u32, u32, bool, bool)> =
            tuplets.iter().map(|t| (t.0, t.1, false, false)).collect();
        for g in std::mem::take(&mut self.graces) {
            notes[g].tuplets = tuplets.clone();
        }
    }
}

fn blank_note(kind: Kind) -> NoteEv {
    NoteEv {
        kind,
        base: 4,
        dots: 0,
        tuplets: Vec::new(),
        fingers: Vec::new(),
        tremolo: None,
        gliss_start: false,
        on_staff: None,
        grace: None,
        steal: 0,
        notehead: None,
        head_fill: None,
        cue: false,
        scale: None,
        wavy_start: false,
        wavy_stop: false,
        wavy_whole: false,
        silent: false,
        slur_starts: 0,
        slur_stops: 0,
        named_slur_starts: Vec::new(),
        named_slur_stops: Vec::new(),
        articulations: Vec::new(),
        lyrics: BTreeMap::new(),
        dur: Q::ZERO,
        onset: Q::ZERO,
        manual_beam: None,
    }
}

fn plain_pitch(step: char, alter: i8, octave: i8) -> Pitch {
    Pitch {
        step,
        alter,
        octave,
        force: None,
        bracket: false,
        tie: false,
        held: false,
        respelt: false,
        to_grace: false,
        tie_open: false,
        tie_end: false,
        drawn: PitchDrawn::default(),
    }
}

fn base_of(name: &str) -> u32 {
    match name {
        "whole" => 1,
        "half" => 2,
        "quarter" => 4,
        "eighth" => 8,
        "16th" => 16,
        "32nd" => 32,
        "64th" => 64,
        "128th" => 128,
        "256th" => 256,
        "breve" => BREVE,
        "long" => LONG,
        "maxima" => MAXIMA,
        _ => 0,
    }
}

fn head_of(value: &str) -> Option<&'static str> {
    let name = if value == "circle-x" {
        "circlex"
    } else {
        value
    };
    crate::tables::head_named(name)
}

fn clef_of(c: &xml::Clef) -> Option<Clef> {
    let sign = CLEFS.iter().map(|c| c.1).find(|s| *s == c.sign)?;
    Some(Clef {
        sign,
        line: c.line?,
        octave: c.octave_change.unwrap_or(0) as i8,
    })
}

/// The most beats, or the largest beat's type, a time may have (as the lenient reading has it,
/// `xml::limits::TIME_NUMBER`): no time the compiler writes comes near, and past it the
/// arithmetic of a bar's length overflows.
const TIME_NUMBER: u32 = 1024;

/// A time signature, or none where the compiler would not write it so (a number of beats or a
/// beat's type of none or past [`TIME_NUMBER`] among them: the file goes to the foreign
/// reader).
fn time_of(t: &xml::Time) -> Option<Time> {
    if t.senza_misura {
        return Some(Time::plain(0, 0, Some("none")));
    }
    let [(beats, beat_type)] = t.signatures.as_slice() else {
        return None;
    };
    let bounded = |n: u32| (1..=TIME_NUMBER).contains(&n).then_some(n);
    let mut time = Time::plain(0, bounded(beat_type.parse().ok()?)?, None);
    time.symbol = match t.symbol {
        Some("common") => Some("common"),
        Some("cut") => Some("cut"),
        None => None,
        Some(_) => return None,
    };
    if beats.contains('+') {
        let groups: Vec<u8> = beats
            .split('+')
            .map(|g| g.parse().ok())
            .collect::<Option<_>>()?;
        if groups.len() > 6 {
            return None;
        }
        time.groups[..groups.len()].copy_from_slice(&groups);
        time.beats = bounded(groups.iter().map(|g| *g as u32).sum())?;
    } else {
        time.beats = bounded(beats.parse().ok()?)?;
    }
    Some(time)
}

fn key_of(k: &xml::Key) -> (i8, String) {
    (k.fifths as i8, k.mode.clone().unwrap_or_default())
}

/// What a stated key, time or clef is for each staff: an element with no number is for all.
fn per_staff<T: Clone>(
    staves: u8,
    items: impl Iterator<Item = (Option<u8>, Option<T>)>,
) -> Option<Vec<Option<T>>> {
    let mut out = vec![None; staves as usize];
    for (number, v) in items {
        let v = v?;
        match number {
            None => out.fill(Some(v)),
            Some(n) if n >= 1 && n <= staves => out[n as usize - 1] = Some(v),
            Some(_) => return None,
        }
    }
    Some(out)
}

/// The commonest of some values (the first of the commonest).
fn commonest<T: Clone + PartialEq>(all: &[&T]) -> Option<T> {
    let mut best: Option<(&T, usize)> = None;
    for v in all {
        let n = all.iter().filter(|w| *w == v).count();
        if best.is_none_or(|b| n > b.1) {
            best = Some((v, n));
        }
    }
    best.map(|b| b.0.clone())
}

/// A bar's keys or times, as stated part by part and staff by staff, said: the score's where
/// every staff states one (the commonest), then a part's own where its staves agree, else
/// each staff's.
type Stated<T> = Vec<(String, Vec<Option<T>>)>;

fn scoped<T: Clone + PartialEq>(stated: &Stated<T>) -> (Option<T>, Vec<(Scope, T)>) {
    let all: Vec<&T> = stated
        .iter()
        .flat_map(|(_, v)| v.iter())
        .filter_map(Option::as_ref)
        .collect();
    let every = stated.iter().all(|(_, v)| v.iter().all(Option::is_some));
    let score = if every { commonest(&all) } else { None };
    let mut own = Vec::new();
    for (id, v) in stated {
        let differs: Vec<(u8, &T)> = v
            .iter()
            .enumerate()
            .filter_map(|(i, x)| x.as_ref().map(|x| (i as u8 + 1, x)))
            .filter(|(_, x)| Some(*x) != score.as_ref())
            .collect();
        if differs.is_empty() {
            continue;
        }
        let alike = v.iter().all(|x| x.is_some() && *x == v[0]);
        if alike {
            own.push((Scope::Part(id.clone()), differs[0].1.clone()));
        } else {
            for (st, x) in differs {
                own.push((Scope::Staff(id.clone(), st), x.clone()));
            }
        }
    }
    (score, own)
}

/// A tempo direction's words and number.
fn tempo_of(d: &xml::Direction) -> Option<Tempo> {
    let mut words = None;
    let mut shown = None;
    for t in &d.types {
        for m in t {
            match m {
                DirMark::Words {
                    text, font_weight, ..
                } if font_weight.as_deref() == Some("bold") => words = Some(text.clone()),
                DirMark::Metronome {
                    beat_unit,
                    dots,
                    per_minute,
                    ..
                } => {
                    let per = per_minute.parse::<f64>().ok()?;
                    shown = Some((base_of(beat_unit), *dots == 1, per));
                }
                _ => return None,
            }
        }
    }
    let quarters = match d.sound.as_ref().and_then(|s| s.tempo.as_ref()) {
        Some(t) => Some(t.parse::<f64>().ok()?),
        None => None,
    };
    let bpm = match (shown, quarters) {
        (Some((base, dotted, per)), Some(quarters)) => Some(Bpm {
            base,
            dotted,
            per,
            quarters,
            shown: true,
            mark: Default::default(),
        }),
        (None, Some(quarters)) => Some(Bpm {
            base: 4,
            dotted: false,
            per: quarters,
            quarters,
            shown: false,
            mark: Default::default(),
        }),
        (None, None) => None,
        (Some(_), None) => return None,
    };
    if words.is_none() && shown.is_none() {
        return None;
    }
    Some((words.unwrap_or_default(), bpm))
}

/// A jump direction: its sign or words, with the `<sound>` a player follows.
fn jump_of(d: &xml::Direction) -> Option<Jump> {
    let s = d.sound.as_ref()?;
    let words = match d.types.as_slice() {
        [t] => match t.as_slice() {
            [DirMark::Words { text, .. }] => Some(text.as_str()),
            _ => None,
        },
        _ => None,
    };
    let al = |w: &str, head: &str| -> Option<&'static str> {
        match w.strip_prefix(head)? {
            "" => Some(""),
            " al Coda" => Some(" al Coda"),
            " al Fine" => Some(" al Fine"),
            _ => None,
        }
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
        Jump::DalSegno(al(words?, "D.S.")?)
    } else if s.dacapo.is_some() {
        Jump::DaCapo(al(words?, "D.C.")?)
    } else {
        return None;
    })
}

/// A figure of figured bass as `.fmn` says it (`#6`, `4+`, `_`).
fn figure_text(f: &xml::Figure) -> String {
    if f.extend.is_some() && f.prefix.is_none() && f.number.is_none() && f.suffix.is_none() {
        return "_".into();
    }
    let sign = |s: &str| match s {
        "sharp" => "#",
        "flat" => "b",
        "natural" => "n",
        "double-sharp" => "##",
        "flat-flat" => "bb",
        "cross" => "+",
        "backslash" => "\\",
        "slash" => "/",
        _ => "?",
    };
    let mut g = String::new();
    if let Some(p) = f.prefix {
        g.push_str(sign(p));
    }
    if let Some(n) = &f.number {
        g.push_str(n);
    }
    if let Some(s) = f.suffix {
        g.push_str(sign(s));
    }
    g
}

/// A chord symbol as `.fmn` prints it: root, kind as printed, bass.
fn harmony_text(h: &xml::Harmony) -> String {
    if h.kind.value == "none" {
        return h.kind.text.clone().unwrap_or_default();
    }
    let alter = |a: Option<i32>| match a {
        Some(1) => "#",
        Some(-1) => "b",
        _ => "",
    };
    let mut s = format!("{}{}", h.root.step, alter(h.root.alter));
    s.push_str(h.kind.text.as_deref().unwrap_or(""));
    if let Some((b, a)) = h.bass {
        s.push_str(&format!("/{b}{}", alter(a)));
    }
    s
}

impl<'t> Reader<'t> {
    fn new(text: &'t str, x: &xml::XScore) -> R<Reader<'t>> {
        // the divisions: the first measure of the first part states them
        let div = x
            .parts
            .first()
            .and_then(|p| p.measures.first())
            .and_then(|m| {
                m.items.iter().find_map(|i| match &i.what {
                    What::Attributes(a) => a.divisions,
                    _ => None,
                })
            })
            .filter(|d| *d > 0);
        let Some(div) = div else {
            return fail_score("no <divisions> in the first measure");
        };
        Ok(Reader {
            text,
            div,
            first_div: div,
            into: Vec::new(),
            score: Score::new(),
            shown: BTreeMap::new(),
            ends: Vec::new(),
            ties: Vec::new(),
            frames: Vec::new(),
            marks: BTreeMap::new(),
            notes_at: BTreeMap::new(),
            channels: Vec::new(),
            drum_list: Vec::new(),
            ottava: false,
            seq: 0,
            events: BTreeMap::new(),
            programs: Vec::new(),
        })
    }

    fn next_seq(&mut self) -> usize {
        self.seq += 1;
        self.seq
    }

    /// A length in divisions (`<duration>`), in quarters.
    fn q(&self, d: Q) -> Q {
        d.mul(Q::new(1, self.div))
    }

    /// The metadata and the parts, from the header.
    fn header(&mut self, x: &xml::XScore) -> R<()> {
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
                    Some("lyricist") => "lyricist",
                    Some("arranger") => "arranger",
                    _ => return fail_score(format!("a creator {:?}", c.kind)),
                };
                meta.insert(k, c.text.clone());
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
        // (in the order the header lines are said)
        for k in META_KEYS {
            if let Some(v) = meta.remove(k) {
                self.score.meta.push(((*k).to_owned(), v));
            }
        }
        if x.parts.len() != h.part_list.len() {
            return fail_score("the part list does not name the parts");
        }
        for (pi, sp) in h.part_list.iter().enumerate() {
            let id = format!("P{}", pi + 1);
            if sp.id != id || x.parts[pi].id != id {
                return fail_score(format!("part {} is not {id}", sp.id));
            }
            let i1 = format!("{id}-I1");
            let own = sp.instruments.iter().find(|i| i.id == i1);
            let midi = sp.midi.iter().find(|i| i.id == i1);
            let (Some(own), Some(midi)) = (own, midi) else {
                return fail_score(format!("part {id} has no instrument {i1}"));
            };
            let mut drums = Vec::new();
            for (k, i) in sp.instruments.iter().filter(|i| i.id != i1).enumerate() {
                let did = format!("{id}-D{}", k + 1);
                let m = sp.midi.iter().find(|m| m.id == did);
                let (true, Some(m)) = (i.id == did, m) else {
                    return fail_score(format!("part {id}'s instrument {}", i.id));
                };
                let Some(note) = m.unpitched.filter(|u| (1..=128).contains(u)) else {
                    return fail_score(format!("part {id}'s drum {did} has no MIDI note"));
                };
                drums.push((did, i.name.clone(), (note - 1) as u8));
            }
            self.drum_list.push(drums);
            self.channels.push(midi.channel);
            self.programs.push(midi.program.is_some());
            self.score.parts.push(Part {
                id,
                name: sp.name.clone(),
                staves: 1,
                program: midi.program.unwrap_or(1) as u8,
                sound: own.sound.clone().unwrap_or_default(),
                lang: None,
                drums: false,
                transpose: None,
                measures: Vec::new(),
            });
        }
        Ok(())
    }

    /// One part's measure: its frame, its voices' lines.
    fn measure(&mut self, pi: usize, bi: usize, xm: &xml::XMeasure) -> R<()> {
        let Ok(number) = xm.number.parse::<i64>() else {
            return fail(pi, bi, format!("the measure's number {:?}", xm.number));
        };
        if bi == 0 {
            // the part's staves first: everything else is read by them
            for i in &xm.items {
                if let What::Attributes(a) = &i.what {
                    if let Some(s) = a.staves {
                        self.score.parts[pi].staves = s;
                    }
                    break;
                }
            }
        }
        let staves = self.score.parts[pi].staves;
        let mut frame = Frame {
            number,
            implicit: xm.implicit == Some(true),
            keys: vec![None; staves as usize],
            times: vec![None; staves as usize],
            clefs: vec![None; staves as usize],
            ..Frame::default()
        };
        // the measure's items: the frame's, then each voice's (a backup between two)
        let mut voices: Vec<Vec<&xml::Item>> = Vec::new();
        let mut began = false;
        for it in &xm.items {
            match &it.what {
                What::Print(p) => {
                    frame.new_page = p.new_page == Some(true);
                    frame.new_system = p.new_system == Some(true) && !frame.new_page;
                }
                // (a barline inside the bar: its voice's, where it stands)
                What::Barline(b) if b.location == Some("middle") => {
                    began = true;
                    if voices.is_empty() {
                        voices.push(Vec::new());
                    }
                    voices.last_mut().expect("one").push(it);
                }
                What::Barline(b) => self.barline(pi, bi, b, &mut frame)?,
                What::Attributes(a) if !began && Self::is_frame(bi, a) => {
                    began = true;
                    self.frame_attributes(pi, bi, a, &mut frame)?;
                }
                What::Direction(d) if d.voice.is_none() => {
                    began = true;
                    if let Some(j) = jump_of(d) {
                        frame.jumps.push(j);
                    } else if let (Some(t), true) = (tempo_of(d), voices.is_empty()) {
                        if frame.tempo.is_some() {
                            return fail(pi, bi, "two tempos in the bar's frame");
                        }
                        frame.tempo = Some(t);
                    } else {
                        return fail(pi, bi, "a direction with no voice");
                    }
                }
                What::Backup(_) => {
                    if voices.is_empty() {
                        return fail(pi, bi, "a backup before any voice");
                    }
                    voices.push(Vec::new());
                }
                _ => {
                    began = true;
                    if voices.is_empty() {
                        voices.push(Vec::new());
                    }
                    voices.last_mut().expect("one").push(it);
                }
            }
        }
        // the jumps at the bar's start before those at its end, as written
        crate::sort_stable(&mut frame.jumps, |a, b| (!a.at_start()).cmp(&!b.at_start()));
        let mut measure = Measure::default();
        for (vi, items) in voices.iter().enumerate() {
            let (key, line, total) = self.voice(pi, bi, vi, items)?;
            if measure.voices.insert(key, line).is_some() {
                return fail(pi, bi, format!("two voices {}/{}", key.0, key.1));
            }
            frame.totals.insert(key, total);
        }
        self.score.parts[pi].measures.push(measure);
        self.frames[pi].push(frame);
        Ok(())
    }

    /// Whether an `<attributes>` before anything else in a measure is the bar's frame's: in the
    /// first measure always; later where it has nothing only the first measure has (but the
    /// divisions a measure written in its own opens with).
    fn is_frame(bi: usize, a: &xml::Attributes) -> bool {
        bi == 0 || (a.staves.is_none() && a.staff_details.is_empty() && a.transposes.is_empty())
    }

    /// Whether an `<attributes>` states the divisions and nothing else.
    fn only_divisions(a: &xml::Attributes) -> bool {
        a.divisions.is_some()
            && a.keys.is_empty()
            && a.times.is_empty()
            && a.staves.is_none()
            && a.clefs.is_empty()
            && a.staff_details.is_empty()
            && a.transposes.is_empty()
    }

    fn barline(&self, pi: usize, bi: usize, b: &xml::Barline, frame: &mut Frame) -> R<()> {
        match b.location {
            Some("left") => {
                match (&b.style, &b.repeat) {
                    (Some("heavy-light"), Some(r)) if r.direction == "forward" => {
                        frame.repeat_start = true
                    }
                    (None, None) => {}
                    _ => return fail(pi, bi, "a left barline"),
                }
                if let Some(e) = &b.ending {
                    if e.kind != "start" {
                        return fail(pi, bi, "an ending's stop at the bar's start");
                    }
                    frame.ending_start = Some(e.number.clone());
                    frame.ending_text = Some(e.text.clone());
                    frame.ending_hidden |= e.print_object == Some(false);
                }
            }
            Some("right") => {
                frame.right = match (b.style, &b.repeat) {
                    (Some("light-heavy"), Some(r)) if r.direction == "backward" => {
                        Some("repeat-end")
                    }
                    (Some("light-heavy"), None) => Some("final"),
                    (Some("light-light"), None) => Some("double"),
                    (None, None) => None,
                    _ => return fail(pi, bi, "a right barline"),
                };
                if let Some(e) = &b.ending {
                    if e.kind == "start" {
                        return fail(pi, bi, "an ending's start at the bar's end");
                    }
                    frame.ending_stop = Some(e.number.clone());
                    frame.ending_hook = Some(e.kind == "stop");
                    frame.ending_hidden |= e.print_object == Some(false);
                }
            }
            _ => return fail(pi, bi, "a barline in the middle"),
        }
        Ok(())
    }

    fn frame_attributes(
        &mut self,
        pi: usize,
        bi: usize,
        a: &xml::Attributes,
        frame: &mut Frame,
    ) -> R<()> {
        let staves = self.score.parts[pi].staves;
        if let Some(d) = a.divisions {
            if d <= 0 {
                return fail(pi, bi, "divisions of no length");
            }
            self.div = d;
        }
        let keys = per_staff(staves, a.keys.iter().map(|k| (k.number, Some(key_of(k)))));
        let times = per_staff(staves, a.times.iter().map(|t| (t.number, time_of(t))));
        let clefs = per_staff(staves, a.clefs.iter().map(|c| (c.number, clef_of(c))));
        let (Some(keys), Some(times), Some(clefs)) = (keys, times, clefs) else {
            return fail(pi, bi, "a key, time or clef in the bar's attributes");
        };
        (frame.keys, frame.times, frame.clefs) = (keys, times, clefs);
        if bi > 0 {
            return Ok(());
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
            // (a line count the tuning already says is not said)
            let lines = d
                .lines
                .filter(|l| tuning.is_empty() || *l as usize != tuning.len());
            self.score
                .staff_details
                .push((id.clone(), st, lines, tuning));
        }
        if let Some(t) = a.transposes.first() {
            let o = t.octave_change.unwrap_or(0);
            self.score.parts[pi].transpose =
                Some((t.diatonic.unwrap_or(0) + 7 * o, t.chromatic + 12 * o));
        }
        Ok(())
    }

    /// A voice's items, from its first to the backup after its last: its key, its line, and
    /// what it lasts in the file.
    fn voice(
        &mut self,
        pi: usize,
        bi: usize,
        vi: usize,
        items: &[&xml::Item],
    ) -> R<((u8, u8), Vec<Item>, Q)> {
        let staves = self.score.parts[pi].staves;
        // the voice: the first item that names one
        let named = items.iter().find_map(|i| match &i.what {
            What::Note(n) => n.voice.as_deref(),
            What::Forward(f) => f.voice.as_deref(),
            What::Direction(d) => d.voice.as_deref(),
            _ => None,
        });
        let Some(mv) = named.and_then(|v| v.parse::<u8>().ok()).filter(|v| *v >= 1) else {
            return fail(pi, bi, format!("voice {} names no voice", vi + 1));
        };
        let key = ((mv - 1) / 4 + 1, (mv - 1) % 4 + 1);
        if key.0 > staves {
            return fail(pi, bi, format!("voice {mv} is on no staff of the part"));
        }
        // the staff a direction of the voice names: none in a part of one staff
        let staff = (staves > 1).then_some(key.0);
        let mv_text = mv.to_string();
        let mut line: Vec<Item> = Vec::new();
        let mut state = LineState::default();
        let mut pos = Q::ZERO;
        for it in items {
            let voice_ok = |v: &Option<String>| v.as_deref() == Some(mv_text.as_str());
            match &it.what {
                What::Note(n) => {
                    if !voice_ok(&n.voice) {
                        return fail(pi, bi, format!("a note of another voice in voice {mv}"));
                    }
                    let at = (pi, bi, key, line.len());
                    let range = it.range.start..it.range.end;
                    if let Some(id) = self.note(at, n, pos, &mut state)? {
                        self.events.entry(id).or_default().push(range);
                        line.push(Item::Note(id));
                        pos = pos.add(self.score.notes[id].dur);
                    } else if let Some(head) = state.last {
                        // (a chord's next note: its head's)
                        self.events.entry(head).or_default().push(range);
                    }
                }
                What::Forward(f) => {
                    if !voice_ok(&f.voice) {
                        return fail(pi, bi, "a forward of another voice");
                    }
                    let d = self.q(f.duration);
                    let mut ev = blank_note(Kind::Space);
                    match spell(d) {
                        Some((b, dots)) => (ev.base, ev.dots) = (b, dots),
                        None => ev.scale = Some((d.n() as u32, d.d() as u32)),
                    }
                    ev.dur = d;
                    ev.onset = pos;
                    let id = self.push_note(ev, (pi, bi, key, line.len()));
                    let range = it.range.start..it.range.end;
                    self.events.entry(id).or_default().push(range);
                    state.last = None;
                    line.push(Item::Note(id));
                    pos = pos.add(d);
                }
                What::Direction(d) => {
                    if !voice_ok(&d.voice) {
                        return fail(pi, bi, "a direction of another voice");
                    }
                    let mark = self.direction((pi, bi, key, line.len()), d, pos)?;
                    line.push(Item::Dir(mark));
                }
                // the divisions a measure written in its own closes with: from here on
                What::Attributes(a) if Self::only_divisions(a) => {
                    let d = a.divisions.unwrap_or(0);
                    if d <= 0 {
                        return fail(pi, bi, "divisions of no length");
                    }
                    self.div = d;
                }
                What::Attributes(a) => {
                    if a.divisions.is_some() {
                        return fail(pi, bi, "divisions with other attributes inside a voice");
                    }
                    let kind = match (a.keys.as_slice(), a.clefs.as_slice()) {
                        ([k], []) if k.number == staff && a.times.is_empty() => {
                            DirKind::Key(k.fifths as i8, k.mode.clone().unwrap_or_default())
                        }
                        ([], [c]) if c.number == staff && a.times.is_empty() => match clef_of(c) {
                            Some(c) => DirKind::Clef(c),
                            None => return fail(pi, bi, "a clef"),
                        },
                        _ => return fail(pi, bi, "attributes inside a voice"),
                    };
                    line.push(Item::Dir(self.mark(kind, pos, (pi, bi, key, line.len()))));
                }
                What::Harmony(h) => {
                    let sym = harmony_text(h);
                    // (with its fretboard diagram, where it has one .fmn says)
                    let board = h.frame.clone();
                    if board
                        .as_ref()
                        .is_some_and(|f| crate::fmn::parse::fretboard_said(f).is_none())
                    {
                        return fail(pi, bi, "a fretboard diagram .fmn does not say");
                    }
                    let mut want = harmony_xml(&sym, staff).ok();
                    if let (Some(w), Some(f)) = (want.as_mut(), &board) {
                        super::fretboard_xml(w, f);
                    }
                    if want.as_deref() != Some(self.slice(&it.range)) {
                        return fail(pi, bi, format!("the chord symbol {sym:?}"));
                    }
                    let kind = DirKind::Harmony(sym);
                    let mark = self.mark(kind, pos, (pi, bi, key, line.len()));
                    if let Some(f) = board {
                        self.score.fretboards.insert(mark.id, f);
                    }
                    line.push(Item::Dir(mark));
                }
                What::FiguredBass(f) => {
                    let figs: Vec<String> = f.figures.iter().map(figure_text).collect();
                    let mut out = String::from("<figured-bass>");
                    for g in &figs {
                        out.push_str(&figure_xml(g).unwrap_or_default());
                    }
                    out.push_str("</figured-bass>");
                    if out != self.slice(&it.range) {
                        return fail(pi, bi, format!("the figures {figs:?}"));
                    }
                    let kind = DirKind::Figures(figs);
                    line.push(Item::Dir(self.mark(kind, pos, (pi, bi, key, line.len()))));
                }
                What::Barline(b)
                    if b.location == Some("middle")
                        && b.ending.is_none()
                        && b.repeat.is_none()
                        && b.fermatas.is_empty()
                        && b.segno.is_none()
                        && b.coda.is_none() =>
                {
                    let style = b
                        .style
                        .and_then(|s| crate::fmn::parse::middle_style(middle_style_name(s)));
                    let Some(style) = style else {
                        return fail(pi, bi, "a barline in the middle");
                    };
                    let kind = DirKind::Barline(style);
                    line.push(Item::Dir(self.mark(kind, pos, (pi, bi, key, line.len()))));
                }
                // (a loudness with nothing printed, `\loud:72`: in the voice it is written in)
                What::Sound(snd) => {
                    let l = snd.dynamics.as_deref().and_then(Loudness::parse);
                    let Some(l) = l else {
                        return fail(pi, bi, "a sound in a voice");
                    };
                    let kind = DirKind::Loudness(l);
                    line.push(Item::Dir(self.mark(kind, pos, (pi, bi, key, line.len()))));
                }
                What::Print(_) | What::Barline(_) | What::Backup(_) => {
                    return fail(pi, bi, "a frame's element inside a voice");
                }
                _ => return fail(pi, bi, "an element the reader does not read"),
            }
        }
        if !state.tuplets.is_empty() {
            return fail(pi, bi, "a tuplet open at the end of a voice");
        }
        let before = std::mem::take(&mut state.before);
        state.graces_in(&mut self.score.notes, &before);
        Ok((key, line, pos))
    }

    fn slice(&self, r: &xml::Span) -> &'t str {
        &self.text[r.start as usize..r.end as usize]
    }

    fn mark(&mut self, kind: DirKind, at: Q, place: Place) -> DirEv {
        let id = self.score.new_mark_id();
        self.marks.insert(id, place);
        DirEv { kind, at, id }
    }

    fn push_note(&mut self, ev: NoteEv, place: Place) -> EventId {
        let id = self.score.notes.len();
        self.score.notes.push(ev);
        self.notes_at.insert(id, place);
        id
    }

    /// A direction in a voice: its mark, and the line it starts or ends, if it does.
    fn direction(&mut self, place: Place, d: &xml::Direction, pos: Q) -> R<DirEv> {
        let (pi, bi) = (place.0, place.1);
        let bad = || fail(pi, bi, format!("a direction {:?}", d.types));
        let types: Vec<&[DirMark]> = d.types.iter().map(Vec::as_slice).collect();
        let mut line: Option<(Line, bool, u8)> = None;
        // (a line of dashes drawn as a bracket: `--:solid:down`, `\--:down`)
        let mut drawn: Option<BracketDrawn> = None;
        let kind = match types.as_slice() {
            [[DirMark::Dynamics(ds)]] => match ds.as_slice() {
                [xml::Dynamic::Mark(m)] => DirKind::Dynamic((*m).to_owned()),
                [xml::Dynamic::Other(m)] => DirKind::Dynamic(m.clone()),
                _ => return bad(),
            },
            [[DirMark::Wedge { kind, number, .. }]] => {
                let k: &'static str = match *kind {
                    "crescendo" => "crescendo",
                    "diminuendo" => "diminuendo",
                    "stop" => "stop",
                    _ => return bad(),
                };
                line = Some((Line::Hairpin, k != "stop", number.unwrap_or(1)));
                DirKind::Wedge(k, 1)
            }
            [[DirMark::Words {
                text,
                font_style,
                font_weight: None,
            }], rest @ ..]
                if font_style.as_deref() == Some("italic") =>
            {
                let dashes = match rest {
                    [] => false,
                    [[DirMark::Dashes {
                        kind: "start",
                        number,
                    }]] => {
                        line = Some((Line::Dashes, true, number.unwrap_or(1)));
                        true
                    }
                    [[DirMark::Bracket {
                        kind: "start",
                        number,
                        line_end,
                        line_type,
                    }]] => {
                        line = Some((Line::Dashes, true, number.unwrap_or(1)));
                        drawn = Some(BracketDrawn {
                            line_end: *line_end,
                            line_type: *line_type,
                        });
                        true
                    }
                    _ => return bad(),
                };
                DirKind::Words {
                    text: text.clone(),
                    above: d.placement == Some("above"),
                    dashes,
                }
            }
            [[DirMark::Dashes {
                kind: "stop",
                number,
            }]] => {
                line = Some((Line::Dashes, false, number.unwrap_or(1)));
                DirKind::DashesStop
            }
            [[DirMark::Bracket {
                kind: "stop",
                number,
                line_end,
                line_type,
            }]] => {
                line = Some((Line::Dashes, false, number.unwrap_or(1)));
                drawn = Some(BracketDrawn {
                    line_end: *line_end,
                    line_type: *line_type,
                });
                DirKind::DashesStop
            }
            [[DirMark::OctaveShift { kind, size, number }]] => {
                let size = if *size == Some(15) { 2 } else { 1 };
                let o = match *kind {
                    "down" => size,
                    "up" => -size,
                    "stop" => 0,
                    _ => return bad(),
                };
                self.ottava = true;
                line = Some((Line::Ottava, o != 0, number.unwrap_or(1)));
                DirKind::Octave(o)
            }
            [[DirMark::Pedal { kind, .. }]] => DirKind::Pedal(match *kind {
                "start" => "start",
                "stop" => "stop",
                "change" => "change",
                "discontinue" => "discontinue",
                "resume" => "resume",
                _ => return bad(),
            }),
            [[DirMark::Rehearsal(m)]] => DirKind::Rehearsal(m.clone()),
            _ => match tempo_of(d) {
                Some((words, bpm)) => DirKind::Tempo(words, bpm),
                None => return bad(),
            },
        };
        // (a dynamic's loudness, where it is not its own: `\mf:72`)
        let loud = match (&kind, d.sound.as_ref().and_then(|s| s.dynamics.as_deref())) {
            (DirKind::Dynamic(_), Some(v)) => match Loudness::parse(v) {
                Some(l) => Some(l),
                None => return fail(pi, bi, format!("a loudness {v:?}")),
            },
            _ => None,
        };
        let mark = self.mark(kind, pos, place);
        if let Some(l) = loud {
            self.score.loudness.insert(mark.id, l);
        }
        if let Some(b) = drawn {
            if crate::fmn::parse::bracket_said(&b).is_none() {
                return fail(pi, bi, "a bracket with no end");
            }
            self.score.brackets.insert(mark.id, b);
        }
        if let Some((line, start, number)) = line {
            let seq = self.next_seq();
            self.ends.push(End {
                line,
                start,
                number,
                anchor: Anchor::Mark(mark.id),
                part: pi,
                when: When {
                    bar: bi,
                    at: pos,
                    seq,
                },
            });
        }
        Ok(mark)
    }

    /// A `<note>`: a new note in the line, or (`<chord/>`) another pitch of the one before.
    fn note(
        &mut self,
        place: Place,
        n: &xml::Note,
        pos: Q,
        state: &mut LineState,
    ) -> R<Option<EventId>> {
        let (pi, bi, key, _) = place;
        let staves = self.score.parts[pi].staves;
        let pitch = match &n.sound {
            xml::Sounding::Pitch {
                step,
                alter,
                octave,
            } => Some((*step, alter.unwrap_or(0) as i8, *octave as i8)),
            xml::Sounding::Unpitched { step, octave } => Some((*step, 0, *octave as i8)),
            xml::Sounding::Rest { .. } => None,
        };
        let accidental = match &n.accidental {
            None => None,
            Some(a) => {
                let alter = match a.value {
                    "flat-flat" => -2,
                    "flat" => -1,
                    "natural" => 0,
                    "sharp" => 1,
                    "double-sharp" => 2,
                    _ => return fail(pi, bi, format!("the accidental {}", a.value)),
                };
                Some((alter, a.parentheses == Some(true), a.bracket == Some(true)))
            }
        };
        let mut tie_marks: Vec<&'static str> = Vec::new();
        let mut technical: Vec<&Technical> = Vec::new();
        for no in &n.notations {
            for item in &no.items {
                match item {
                    Notation::Tied { kind, .. } => tie_marks.push(kind),
                    Notation::Technical(ts) => technical.extend(ts),
                    _ => {}
                }
            }
        }
        if n.chord {
            let Some(last) = state.last else {
                return fail(pi, bi, "a chord's note with no note before it");
            };
            let Some(p) = pitch else {
                return fail(pi, bi, "a rest in a chord");
            };
            let ev = &mut self.score.notes[last];
            let Kind::Pitches(ps) = &mut ev.kind else {
                return fail(pi, bi, "a chord's note after a rest");
            };
            ps.push(plain_pitch(p.0, p.1, p.2));
            let k = ps.len() - 1;
            // the chord's note's own fingering, string and fret
            for t in technical {
                match t {
                    Technical::Fingering { text: f, .. } => {
                        let Ok(f) = f.parse::<u8>() else {
                            return fail(pi, bi, format!("the fingering {f:?}"));
                        };
                        // (the first note's alone was the chord's, until this one)
                        while ev.fingers.len() < k {
                            ev.fingers.push(0);
                        }
                        ev.fingers.push(f);
                    }
                    Technical::String(s) => {
                        if let Some(a) = ev
                            .articulations
                            .iter_mut()
                            .find(|a| a.starts_with("string:"))
                        {
                            a.push_str(&s.to_string());
                        }
                    }
                    Technical::Fret(f) => {
                        if let Some(a) =
                            ev.articulations.iter_mut().find(|a| a.starts_with("fret:"))
                        {
                            a.push(',');
                            a.push_str(&f.to_string());
                        }
                    }
                    _ => {}
                }
            }
            let (grace, onset) = (ev.grace.is_some(), ev.onset);
            let shown = self.shown.get_mut(&last).expect("a note's");
            shown.accidentals.push(accidental);
            shown.sounding.push(p);
            shown.instruments.push(n.instrument.clone());
            self.tie_marks(place, last, p, &tie_marks, onset, grace);
            return Ok(None);
        }
        let print = n.print_object != Some(false);
        let kind = match (pitch, &n.sound) {
            (Some(p), _) => Kind::Pitches(vec![plain_pitch(p.0, p.1, p.2)]),
            (
                None,
                xml::Sounding::Rest {
                    measure: Some(true),
                    ..
                },
            ) => Kind::BarRest,
            (None, _) if !print => Kind::Space,
            (None, _) => Kind::Rest,
        };
        let mut ev = blank_note(kind.clone());
        ev.grace = n.grace.as_ref().map(|g| g.slash == Some(true));
        if let Some(s) = n
            .grace
            .as_ref()
            .and_then(|g| g.steal_time_previous.as_ref())
        {
            let Ok(s) = s.parse() else {
                return fail(pi, bi, format!("steal-time-previous {s:?}"));
            };
            ev.steal = s;
        }
        ev.silent = n.cue;
        match &n.kind {
            Some(t) => {
                ev.base = base_of(t.value);
                ev.cue = t.size == Some("cue");
                ev.dots = n.dots;
            }
            None if kind == Kind::BarRest => {
                (ev.base, ev.dots) = state.value.unwrap_or((1, 0));
            }
            None => return fail(pi, bi, "a note with no <type>"),
        }
        if staves > 1 {
            match n.staff {
                Some(s) if s == key.0 => {}
                Some(s) if s >= 1 && s <= staves => ev.on_staff = Some(s),
                _ => return fail(pi, bi, "a note on no staff of the part"),
            }
        }
        // the marks, in the order the writer writes them
        // (each start's number and ratio, where written)
        let mut tuplet_starts: Vec<(Option<u8>, Option<Ratio>)> = Vec::new();
        let mut tuplet_stops: Vec<Option<u8>> = Vec::new();
        let mut lines: Vec<(Line, bool, u8)> = Vec::new();
        let mut arts: Vec<String> = Vec::new();
        for no in &n.notations {
            for item in &no.items {
                match item {
                    Notation::Tied { .. } | Notation::Technical(_) => {}
                    Notation::Slur { kind, number, .. } => match *kind {
                        "start" | "stop" => {
                            lines.push((Line::Slur, *kind == "start", number.unwrap_or(1)))
                        }
                        _ => return fail(pi, bi, "a slur's continue"),
                    },
                    Notation::Tuplet {
                        kind,
                        number,
                        actual,
                        normal,
                        ..
                    } => {
                        if *kind == "start" {
                            tuplet_starts.push((*number, actual.zip(*normal)));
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
                    Notation::Articulations(a) => {
                        arts.extend(a.iter().map(|a| a.name.to_owned()));
                    }
                    Notation::Ornaments(os) => {
                        let mut trill = false;
                        // (the trill or mordent an accidental after it belongs to)
                        let mut ornament: Option<&'static str> = None;
                        for o in os {
                            match o {
                                Ornament::Tremolo { kind, marks } => {
                                    let ty: &'static str = match *kind {
                                        Some("single") => "single",
                                        Some("start") => "start",
                                        Some("stop") => "stop",
                                        _ => return fail(pi, bi, "a tremolo's type"),
                                    };
                                    ev.tremolo = Some((*marks, ty));
                                }
                                Ornament::WavyLine { kind, number } => {
                                    match (*kind, trill) {
                                        ("stop", false) => ev.wavy_stop = true,
                                        ("start", true) => ev.wavy_start = true,
                                        ("stop", true) if ev.wavy_start => {
                                            ev.wavy_start = false;
                                            ev.wavy_whole = true;
                                        }
                                        _ => return fail(pi, bi, "a trill's wavy line"),
                                    }
                                    lines.push((
                                        Line::Trill,
                                        *kind == "start",
                                        number.unwrap_or(1),
                                    ));
                                }
                                Ornament::Mark(m) => {
                                    trill = m.name == "trill-mark";
                                    ornament = matches!(
                                        m.name,
                                        "trill-mark" | "inverted-mordent" | "mordent"
                                    )
                                    .then_some(m.name);
                                    arts.push(m.name.to_owned());
                                }
                                Ornament::AccidentalMark(xml::AccidentalMark {
                                    placement,
                                    value,
                                    ..
                                }) => {
                                    // a trill's or a mordent's: `-tr:natural`
                                    if let Some(o) = ornament.take() {
                                        if arts.last().is_some_and(|a| a == o) {
                                            arts.push(crate::tables::ornament_accidental(o, value));
                                            continue;
                                        }
                                    }
                                    trill = false;
                                    let place = placement.unwrap_or("above");
                                    let mark = format!("accidental-mark:{place}:{value}");
                                    // (said once, written after every turn)
                                    if !arts.contains(&mark) {
                                        arts.push(mark);
                                    }
                                }
                            }
                        }
                    }
                    Notation::Fermata { kind, shape } => {
                        let kind = kind.unwrap_or("upright");
                        if kind == "upright" && shape.is_empty() {
                            arts.push("fermata".into());
                        } else {
                            arts.push(format!("fermata:{kind}:{shape}"));
                        }
                    }
                    Notation::Arpeggiate { .. } => arts.push("arpeggiate".into()),
                    _ => return fail(pi, bi, "a notation the reader does not read"),
                }
            }
        }
        if tie_marks.contains(&"let-ring") {
            arts.push("let-ring".into());
        }
        for t in &technical {
            match t {
                Technical::Fingering { text: f, .. } => {
                    let Ok(f) = f.parse::<u8>() else {
                        return fail(pi, bi, format!("the fingering {f:?}"));
                    };
                    ev.fingers.push(f);
                }
                Technical::Mark(m) => arts.push(m.name.to_owned()),
                Technical::Harmonic {
                    kind: Some("natural"),
                    ..
                } => arts.push("harmonic".into()),
                Technical::Harmonic {
                    kind: Some("artificial"),
                    ..
                } => arts.push("harmonic:artificial".into()),
                Technical::String(s) => arts.push(format!("string:{s}")),
                Technical::Fret(f) => arts.push(format!("fret:{f}")),
                Technical::Harmonic { .. } => return fail(pi, bi, "a harmonic"),
                _ => return fail(pi, bi, "a technical mark the reader does not read"),
            }
        }
        ev.articulations = arts;
        // a rest not printed that carries a mark (a slur's end, a fermata) is `-hidden`; with
        // none it is time with nothing written
        let slurred = lines.iter().any(|l| matches!(l.0, Line::Slur));
        if !print && pitch.is_none() && (!ev.articulations.is_empty() || slurred) {
            if ev.kind == Kind::Space {
                ev.kind = Kind::Rest;
            }
            ev.articulations.insert(0, "hidden".to_owned());
        }
        // the notehead (a chord's first note says it for all)
        if let Some(h) = &n.notehead {
            ev.head_fill = h.filled;
            if h.value != "normal" || h.filled.is_none() {
                let Some(head) = head_of(&h.value) else {
                    return fail(pi, bi, format!("the notehead {:?}", h.value));
                };
                ev.notehead = Some(head);
            }
        }
        let grace = ev.grace.is_some();
        // the tuplets it is in: those open, then those it starts (a grace note is in none, unless
        // its value is changed)
        let alternating = matches!(ev.tremolo, Some((_, "start" | "stop")));
        if grace && n.time_modification.is_some() && state.tuplets.is_empty() {
            // (in the tuplet the next note starts)
            state.graces.push(self.score.notes.len());
        } else if !grace || n.time_modification.is_some() {
            let mut ratio = n
                .time_modification
                .as_ref()
                .map_or(Q::new(1, 1), |t| Q::new(t.actual as i64, t.normal as i64));
            if alternating {
                ratio = ratio.mul(Q::new(1, 2));
            }
            let mut started: Vec<bool> = vec![false; state.tuplets.len()];
            for (number, given) in &tuplet_starts {
                let level = state.tuplets.len() + 1;
                if number.is_some_and(|k| k as usize != level) {
                    return fail(pi, bi, "a tuplet's start");
                }
                let r = match given {
                    Some(r) => *r,
                    None => {
                        // (what the note's ratio leaves of those open)
                        let open = state
                            .tuplets
                            .iter()
                            .fold(Q::new(1, 1), |a, t| a.mul(Q::new(t.0 as i64, t.1 as i64)));
                        let left = ratio.mul(Q::new(open.d(), open.n()));
                        (left.n() as u32, left.d() as u32)
                    }
                };
                state.tuplets.push(r);
                started.push(true);
            }
            let mut stopped = vec![false; state.tuplets.len()];
            for number in &tuplet_stops {
                let level = match number {
                    Some(k) => *k as usize,
                    None => state.tuplets.len(),
                };
                if level == 0 || level > state.tuplets.len() {
                    return fail(pi, bi, "a tuplet's stop");
                }
                stopped[level - 1] = true;
            }
            ev.tuplets = state
                .tuplets
                .iter()
                .enumerate()
                .map(|(i, t)| (t.0, t.1, started[i], stopped[i]))
                .collect();
            while stopped.last() == Some(&true) {
                stopped.pop();
                state.tuplets.pop();
            }
            if stopped.contains(&true) {
                return fail(pi, bi, "an outer tuplet stops before an inner one");
            }
        }
        // what it lasts: its value, its tuplets, an alternating tremolo's half, and a share
        // where the file's duration is another
        let dur = n.duration.map(|d| self.q(d));
        match (&kind, grace) {
            (_, true) => {
                if dur.is_some() {
                    return fail(pi, bi, "a grace note with a duration");
                }
            }
            (Kind::BarRest, _) => {}
            _ => {
                let Some(dur) = dur else {
                    return fail(pi, bi, "a note with no duration");
                };
                let mut want = written(ev.base, ev.dots);
                for t in &ev.tuplets {
                    want = want.mul(Q::new(t.1 as i64, t.0 as i64));
                }
                if alternating {
                    want = want.mul(Q::new(1, 2));
                }
                if want != dur && want != Q::ZERO {
                    let s = dur.mul(Q::new(want.d(), want.n()));
                    ev.scale = Some((s.n() as u32, s.d() as u32));
                }
            }
        }
        ev.dur = dur.unwrap_or(Q::ZERO);
        ev.onset = pos;
        // the words it sings
        for l in &n.lyrics {
            let Some(verse) = l.number.as_ref().and_then(|v| v.parse::<u32>().ok()) else {
                return fail(pi, bi, "a lyric with no verse");
            };
            let Some(first) = l.syllables.first() else {
                return fail(pi, bi, "a lyric with no text");
            };
            let text: Vec<String> = l
                .syllables
                .iter()
                .map(|s| s.text.replace('_', LYRIC_UNDERSCORE))
                .collect();
            ev.lyrics.insert(
                verse,
                Syllable {
                    text: text.join("_"),
                    continues: matches!(first.syllabic, Some("begin" | "middle")),
                    extend: l.extend,
                    lang: first.lang.clone(),
                },
            );
        }
        if !grace {
            state.value = Some((ev.base, ev.dots));
            let given = if ev.tuplets.is_empty() {
                std::mem::take(&mut state.before)
            } else {
                ev.tuplets.clone()
            };
            state.graces_in(&mut self.score.notes, &given);
            state.before = ev.tuplets.clone();
        }
        let id = self.push_note(ev, place);
        state.last = matches!(kind, Kind::Pitches(_)).then_some(id);
        let shown = Shown {
            accidentals: if pitch.is_some() {
                vec![accidental]
            } else {
                Vec::new()
            },
            beams: n.beams.iter().map(|b| b.value).collect(),
            sounding: pitch.into_iter().collect(),
            instruments: vec![n.instrument.clone()],
        };
        self.shown.insert(id, shown);
        for (line, start, number) in lines {
            let seq = self.next_seq();
            self.ends.push(End {
                line,
                start,
                number,
                anchor: Anchor::Note(id),
                part: pi,
                when: When {
                    bar: bi,
                    at: pos,
                    seq,
                },
            });
        }
        if let Some(p) = pitch {
            self.tie_marks(place, id, p, &tie_marks, pos, grace);
        }
        Ok(Some(id))
    }

    fn tie_marks(
        &mut self,
        place: Place,
        note: EventId,
        sounding: PitchKey,
        marks: &[&'static str],
        pos: Q,
        grace: bool,
    ) {
        for m in marks {
            if !matches!(*m, "start" | "stop") {
                continue;
            }
            let seq = self.next_seq();
            self.ties.push(TieEnd {
                part: place.0,
                note,
                voice: place.2,
                sounding,
                start: *m == "start",
                when: When {
                    bar: place.1,
                    at: pos,
                    seq,
                },
                grace,
            });
        }
    }

    /// The bars' frames and the score's header from what each part's measures stated.
    fn frames(&mut self) -> R<()> {
        let parts = self.score.parts.len();
        let bars = self.frames.first().map_or(0, Vec::len);
        if bars == 0 {
            return fail_score("no measures");
        }
        let ids: Vec<String> = self.score.parts.iter().map(|p| p.id.clone()).collect();
        let mut ending: Option<String> = None;
        for bi in 0..bars {
            let f0 = self.frames[0][bi].clone();
            // (the ending's marks as the parts that draw them have them: every part, or those
            // said, `ending 1 over=V`)
            let marked = |f: &Frame| f.ending_start.is_some() || f.ending_stop.is_some();
            let drawn: Vec<usize> = (0..parts)
                .filter(|pi| marked(&self.frames[*pi][bi]))
                .collect();
            let fe = drawn
                .first()
                .map_or(f0.clone(), |pi| self.frames[*pi][bi].clone());
            let ending_of = |f: &Frame| {
                (
                    f.ending_start.clone(),
                    f.ending_stop.clone(),
                    f.ending_text.clone(),
                    f.ending_hook,
                    f.ending_hidden,
                )
            };
            for &pi in &drawn {
                if ending_of(&self.frames[pi][bi]) != ending_of(&fe) {
                    return fail(pi, bi, "an ending drawn otherwise than over the first part");
                }
            }
            for pi in 1..parts {
                let f = &self.frames[pi][bi];
                let same = (
                    f.number,
                    f.implicit,
                    f.new_page,
                    f.new_system,
                    f.repeat_start,
                ) == (
                    f0.number,
                    f0.implicit,
                    f0.new_page,
                    f0.new_system,
                    f0.repeat_start,
                ) && f.right == f0.right;
                if !same {
                    return fail(pi, bi, "a bar's frame other than the first part's");
                }
                if f.tempo.is_some() || !f.jumps.is_empty() {
                    return fail(pi, bi, "a tempo or a jump on a part but the first");
                }
            }
            let keys: Stated<(i8, String)> = (0..parts)
                .map(|pi| (ids[pi].clone(), self.frames[pi][bi].keys.clone()))
                .collect();
            let times: Stated<Time> = (0..parts)
                .map(|pi| (ids[pi].clone(), self.frames[pi][bi].times.clone()))
                .collect();
            let (key, own_keys) = scoped(&keys);
            let (time, own_times) = scoped(&times);
            let mut frame = BarFrame {
                number: f0.number,
                pickup: f0.implicit,
                new_system: f0.new_system,
                new_page: f0.new_page,
                left: f0.repeat_start.then_some("repeat-start"),
                right: f0.right,
                jumps: f0.jumps.clone(),
                ..BarFrame::default()
            };
            if let Some(n) = &fe.ending_start {
                // (drawn anew where the bar before is in the same ending: `again`)
                frame.ending_again = bi > 0 && self.score.bars[bi - 1].ending.as_ref() == Some(n);
                ending = Some(n.clone());
                if fe.ending_text.as_deref() != Some(&format!("{n}.")) {
                    frame.ending_text = fe.ending_text.clone();
                }
            }
            frame.ending = ending.clone();
            if let Some(hook) = fe.ending_hook {
                if hook != (f0.right == Some("repeat-end")) {
                    frame.ending_hook = Some(hook);
                }
                ending = None;
            }
            frame.ending_hidden = fe.ending_hidden;
            if !drawn.is_empty() && drawn.len() < parts {
                frame.ending_over = Some(drawn.iter().map(|pi| ids[*pi].clone()).collect());
            }
            if bi == 0 {
                let Some(key) = key else {
                    return fail(0, 0, "no key for every staff in the first measure");
                };
                self.score.key = key;
                self.score.own_keys = own_keys;
                let Some(t) = time else {
                    return fail(0, 0, "no time for every staff in the first measure");
                };
                self.score.time = Some(t);
                self.score.own_times = own_times;
                self.score.tempo = f0.tempo.clone();
                for (pi, id) in ids.iter().enumerate() {
                    let staves = self.score.parts[pi].staves;
                    let first = self.frames[pi][0].clefs[0];
                    let drums = self.channels[pi] == Some(10)
                        && (pi != 9 || first.is_some_and(|c| c.sign == "percussion"));
                    self.score.parts[pi].drums = drums;
                    for st in 1..=staves {
                        let Some(c) = self.frames[pi][0].clefs[st as usize - 1] else {
                            return fail(pi, 0, format!("no clef for staff {st}"));
                        };
                        let default = if drums {
                            "percussion"
                        } else if staves > 1 && st == 2 {
                            "bass"
                        } else {
                            "treble"
                        };
                        let default = crate::tables::clef_named(default).expect("a clef");
                        // (a drums part's first staff is under a percussion clef unsaid)
                        let carried = drums && st == 1;
                        if c != default || (c.sign == "percussion") != carried {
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
            self.score.bars.push(frame);
        }
        // an ending whose end no part draws: the compiler draws every ending's end
        for bi in 0..bars {
            let here = &self.score.bars[bi].ending;
            let next = self.score.bars.get(bi + 1);
            let ends = here.is_some() && next.is_none_or(|n| n.ending != *here || n.ending_again);
            if ends && !(0..parts).any(|pi| self.frames[pi][bi].ending_stop.is_some()) {
                return fail(0, bi, "an ending left open");
            }
        }
        // a bar whose voices do not fill its time, where nothing else says so
        let t = self.score.time.expect("read");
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
                for (key, total) in &self.frames[pi][bi].totals {
                    let t = times.of(&ids[pi], key.0);
                    if t.unmeasured() {
                        continue;
                    }
                    short |= total.lt(t.length());
                    long |= t.length().lt(*total);
                }
            }
            let frame = &mut self.score.bars[bi];
            frame.free = long;
            frame.short = short && !long;
        }
        Ok(())
    }

    /// Each drum's place: where the notes that name it are, with their head where another
    /// instrument is named there too.
    fn drums(&mut self) -> R<()> {
        for pi in 0..self.score.parts.len() {
            let list = self.drum_list[pi].clone();
            // every note naming an instrument: (its instrument, its place, its head)
            type Named = (String, (char, i8), Option<&'static str>);
            let named: Vec<Named> = self
                .shown
                .iter()
                .filter(|(n, _)| self.notes_at[n].0 == pi)
                .flat_map(|(n, s)| {
                    let head = self.score.notes[*n].notehead;
                    s.instruments
                        .iter()
                        .zip(&s.sounding)
                        .filter_map(move |(i, p)| Some((i.clone()?, (p.0, p.2), head)))
                })
                .collect();
            if list.is_empty() {
                continue;
            }
            for (did, name, midi) in &list {
                let mine: Vec<&Named> = named.iter().filter(|n| n.0 == *did).collect();
                let place = match mine.first() {
                    None => ('B', 9, None),
                    Some(first) => {
                        let at = first.1;
                        if mine.iter().any(|m| m.1 != at) {
                            return fail_score(format!("the drum {did} is in two places"));
                        }
                        let head = first.2;
                        let others = named.iter().any(|n| n.0 != *did && n.1 == at);
                        (at.0, at.1, if others { head } else { None })
                    }
                };
                self.score.drums.push((
                    self.score.parts[pi].id.clone(),
                    place,
                    *midi,
                    name.clone(),
                ));
            }
        }
        Ok(())
    }

    /// A part's language where every syllable of the part has the same one.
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

    /// The pitches as written: the file's are where they sound under an ottava line, so the
    /// shift deriving finds over each note is taken off.
    fn written_pitches(&mut self) -> R<()> {
        if !self.ottava {
            return Ok(());
        }
        self.voice_ottavas();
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

    /// Ottava lines open at once on one staff: each its voice's own (`\8va:voice`), since a
    /// staff's line may not open while another is.
    fn voice_ottavas(&mut self) {
        let mut ends: Vec<&End> = self
            .ends
            .iter()
            .filter(|e| e.line == Line::Ottava)
            .collect();
        crate::sort_stable(&mut ends, |a, b| by_time(&a.when, &b.when));
        let mut open: BTreeMap<(usize, u8), &End> = BTreeMap::new();
        // (part, staff, start, end, the start's mark)
        let mut lines: Vec<(usize, u8, When, When, MarkId)> = Vec::new();
        for e in ends {
            if e.start {
                open.insert((e.part, e.number), e);
            } else if let Some(s) = open.remove(&(e.part, e.number)) {
                if let Anchor::Mark(id) = s.anchor {
                    let staff = self.marks[&id].2 .0;
                    lines.push((s.part, staff, s.when, e.when, id));
                }
            }
        }
        let before = |a: &When, b: &When| by_time(a, b).is_lt();
        let mut voiced: BTreeSet<MarkId> = BTreeSet::new();
        for a in &lines {
            for b in &lines {
                let overlap = before(&a.2, &b.3) && before(&b.2, &a.3);
                if a.4 != b.4 && (a.0, a.1) == (b.0, b.1) && overlap {
                    voiced.insert(a.4);
                }
            }
        }
        for id in voiced {
            let (pi, bi, vk, ii) = self.marks[&id];
            let item = self.score.parts[pi].measures[bi]
                .voices
                .get_mut(&vk)
                .and_then(|l| l.get_mut(ii));
            if let Some(Item::Dir(d)) = item {
                if let DirKind::Octave(o) = d.kind {
                    d.kind = DirKind::OctaveVoice(o);
                }
            }
        }
    }

    /// The spans, linked from the file's starts and stops, and the `.fmn` marks beside them.
    fn link(&mut self) -> R<()> {
        // (each span with the place of its end, to push them in the order the parser pairs
        // them: by where they end)
        let mut spans: Vec<(When, SpanKind, Anchor, Anchor)> = Vec::new();
        // the numbered lines: per part and kind, by number, their ends in time
        let mut ends = self.ends.clone();
        crate::sort_stable(&mut ends, |a, b| by_time(&a.when, &b.when));
        let mut open: BTreeMap<(usize, Line, u8), End> = BTreeMap::new();
        for e in ends {
            // (a start numbered 16 or a stop numbered 15: the compiler's end said alone, its
            // other end not written, `:open` or `:end`)
            let lone = match e.start {
                true => e.number == crate::musicxml::LONE_START,
                false => e.number == crate::musicxml::LONE_END,
            };
            if lone {
                self.alone(&e);
                continue;
            }
            let k = (e.part, e.line, e.number);
            if e.start {
                if let Some(was) = open.insert(k, e.clone()) {
                    // (a glissando out of a grace note may land nowhere)
                    if e.line != Line::Glissando {
                        let what = format!("a {:?} that never ends", was.line);
                        return fail(was.part, was.when.bar, what);
                    }
                }
            } else {
                let Some(s) = open.remove(&k) else {
                    let what = format!("a {:?} that never began", e.line);
                    return fail(e.part, e.when.bar, what);
                };
                spans.push((e.when, e.line.kind(), s.anchor, e.anchor));
            }
        }
        if let Some(((p, l, _), e)) = open.into_iter().find(|(k, _)| k.1 != Line::Glissando) {
            return fail(p, e.when.bar, format!("a {l:?} that never ends"));
        }
        // ties: each stop takes the latest start of its pitch in the part that reaches it
        let mut starts: Vec<TieEnd> = self.ties.iter().filter(|t| t.start).cloned().collect();
        let mut stops: Vec<TieEnd> = self.ties.iter().filter(|t| !t.start).cloned().collect();
        crate::sort_stable(&mut stops, |a, b| by_time(&a.when, &b.when));
        crate::sort_stable(&mut starts, |a, b| by_time(&a.when, &b.when));
        let mut used = vec![false; starts.len()];
        let mut held: Vec<(EventId, PitchKey)> = Vec::new();
        let mut to_grace: Vec<(EventId, PitchKey)> = Vec::new();
        for z in &stops {
            let mut best: Option<(usize, (usize, Q))> = None;
            for (i, a) in starts.iter().enumerate() {
                if used[i] || a.part != z.part || a.sounding != z.sounding || a.note == z.note {
                    continue;
                }
                let end = self.end_of(a);
                let at = self.stop_at(z);
                let reaches = end.0 < at.0 || (end.0 == at.0 && end.1.le(at.1));
                if !reaches {
                    continue;
                }
                let better = match &best {
                    None => true,
                    Some((b, eb)) => {
                        let later = eb.0 < end.0 || (eb.0 == end.0 && eb.1.lt(end.1));
                        let same = *eb == end && a.voice == z.voice && starts[*b].voice != z.voice;
                        later || same
                    }
                };
                if better {
                    best = Some((i, end));
                }
            }
            // (one from no note: `~:end`)
            let Some((i, _)) = best else {
                let to = self.score.written_key(z.note, z.sounding);
                if let Kind::Pitches(ps) = &mut self.score.notes[z.note].kind {
                    for p in ps.iter_mut().filter(|p| p.key() == to) {
                        p.tie_end = true;
                    }
                }
                continue;
            };
            used[i] = true;
            let a = &starts[i];
            // (onto the grace note its voice goes on with: `~g`)
            let onto_grace = !a.grace
                && self.score.notes[z.note].grace.is_some()
                && a.voice == z.voice
                && self.next_or_grace(a, z.when.bar) == Some(z.note);
            // (a tie onto a note that sings, whose syllable no other pitch or voice explains, is
            // held, `~~`, though it lands on its voice's next note: `~` lands on a note that
            // takes no lyric token, as the general front-end reads it)
            let sings = !onto_grace && self.sings(z, &stops);
            let way = if a.grace {
                TieWay::FromGrace
            } else if onto_grace || (self.lands_next(a, z) && !sings) {
                TieWay::Next
            } else {
                TieWay::Held
            };
            let from = self.score.written_key(a.note, a.sounding);
            let to = self.score.written_key(z.note, z.sounding);
            spans.push((
                z.when,
                SpanKind::Tie(way),
                Anchor::Pitch(a.note, from),
                Anchor::Pitch(z.note, to),
            ));
            if way == TieWay::Held {
                held.push((a.note, from));
            }
            if onto_grace {
                to_grace.push((a.note, from));
            }
        }
        // every tie's start is said on its pitch: one landing on no note, `~:open`
        for (i, a) in starts.iter().enumerate() {
            let from = self.score.written_key(a.note, a.sounding);
            if let Kind::Pitches(ps) = &mut self.score.notes[a.note].kind {
                for p in ps.iter_mut().filter(|p| p.key() == from) {
                    if !used[i] {
                        p.tie_open = true;
                        continue;
                    }
                    p.tie = true;
                    p.held |= held.contains(&(a.note, from));
                    p.to_grace |= to_grace.contains(&(a.note, from));
                }
            }
        }
        crate::sort_stable(&mut spans, |a, b| by_time(&a.0, &b.0));
        for (_, kind, start, end) in spans {
            if kind == SpanKind::Slur {
                if let (Some(a), Some(z)) = (start.note(), end.note()) {
                    self.score.notes[a].slur_starts += 1;
                    self.score.notes[z].slur_stops += 1;
                }
            }
            self.score.spans.push(kind, start, end);
        }
        self.name_hairpins();
        Ok(())
    }

    /// A span's end said alone (`:open`, `:end`): a slur's, a trill line's or a glissando's on
    /// its note ([`Score::lone_notes`]), a line of dashes' or an ottava line's on its mark
    /// ([`Score::lone_marks`]), a hairpin's as its kind (numbered 0). It pairs with nothing.
    fn alone(&mut self, e: &End) {
        match (e.line, e.anchor.clone()) {
            (Line::Slur | Line::Trill | Line::Glissando, Anchor::Note(n)) => {
                let l = self.score.lone_notes.entry(n).or_default();
                match (e.line, e.start) {
                    (Line::Slur, true) => l.slur_opens += 1,
                    (Line::Slur, false) => l.slur_ends += 1,
                    (Line::Trill, true) => l.trill_open = true,
                    (Line::Trill, false) => l.trill_end = true,
                    (_, true) => l.gliss_open = true,
                    (_, false) => l.gliss_end = true,
                }
            }
            (Line::Dashes | Line::Ottava, Anchor::Mark(id)) => {
                self.score.lone_marks.insert(id);
            }
            (Line::Hairpin, Anchor::Mark(id)) => {
                let (pi, bi, vk, ii) = self.marks[&id];
                let item = self.score.parts[pi].measures[bi]
                    .voices
                    .get_mut(&vk)
                    .and_then(|l| l.get_mut(ii));
                if let Some(Item::Dir(d)) = item {
                    if let DirKind::Wedge(w, _) = d.kind {
                        d.kind = DirKind::Wedge(w, 0);
                    }
                }
                // (one never closed, `\<:open`, ends nowhere, as the parser has it)
                if e.start {
                    self.score
                        .spans
                        .push_open(SpanKind::Hairpin, Anchor::Mark(id));
                }
            }
            _ => {}
        }
    }

    /// Where a tie's note stops sounding: its bar, and its place there (the next bar's start
    /// where it ends its voice's bar).
    fn end_of(&self, a: &TieEnd) -> (usize, Q) {
        let ev = &self.score.notes[a.note];
        let end = a.when.at.add(ev.dur);
        let total = self.frames[a.part][a.when.bar]
            .totals
            .get(&a.voice)
            .copied();
        if !a.grace && Some(end) == total {
            (a.when.bar + 1, Q::ZERO)
        } else {
            (a.when.bar, end)
        }
    }

    /// Where a tie's stop stands, as [`Reader::end_of`] has a note's end: its bar and place,
    /// the next bar's start for a grace note written at its voice's bar's end (after a note
    /// that fills the bar, which ends there).
    fn stop_at(&self, z: &TieEnd) -> (usize, Q) {
        let total = self.frames[z.part][z.when.bar]
            .totals
            .get(&z.voice)
            .copied();
        if z.grace && Some(z.when.at) == total {
            (z.when.bar + 1, Q::ZERO)
        } else {
            (z.when.bar, z.when.at)
        }
    }

    /// The next note of `a`'s voice after it, grace notes counted (time with nothing written
    /// passed over, and bars where the voice has no line), up to bar `last`.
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

    /// Whether the parser would land a plain tie (`~`) from `a` on `z`: on its voice's next note
    /// (time with nothing written passed over, and bars where the voice has no line), or on
    /// a note of another voice of the part that starts where it ends.
    /// Whether the note a tie stops on (`z`) sings a syllable of its own: it has one, every
    /// pitch of it is tied into, and no other voice has a note of the pitch starting with it.
    fn sings(&self, z: &TieEnd, stops: &[TieEnd]) -> bool {
        let ev = &self.score.notes[z.note];
        let Kind::Pitches(ps) = &ev.kind else {
            return false;
        };
        if ev.lyrics.is_empty() || stops.iter().filter(|s| s.note == z.note).count() < ps.len() {
            return false;
        }
        let score = &self.score;
        let m = &score.parts[z.part].measures[z.when.bar];
        !m.voices.values().flatten().any(|i| match i {
            Item::Note(o) if *o != z.note => {
                let o_ev = &score.notes[*o];
                o_ev.onset == z.when.at
                    && match &o_ev.kind {
                        Kind::Pitches(ps) => {
                            ps.iter().any(|p| score.sounding_key(*o, p) == z.sounding)
                        }
                        _ => false,
                    }
            }
            _ => false,
        })
    }

    fn lands_next(&self, a: &TieEnd, z: &TieEnd) -> bool {
        let end = self.end_of(a);
        if z.voice != a.voice {
            return z.when.bar == end.0 && z.when.at == end.1;
        }
        let (_, bi, vk, ii) = self.notes_at[&a.note];
        // (bars where the voice has no line, or nothing written, are passed over)
        for bar in bi..=z.when.bar {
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
                return *n == z.note;
            }
        }
        false
    }

    /// Each hairpin named as `.fmn` would: 1, unless another is open on its staff (the lowest
    /// free).
    fn name_hairpins(&mut self) {
        // (by time: each start and each end)
        let mut events: Vec<(When, MarkId, Option<MarkId>)> = Vec::new();
        for s in self
            .score
            .spans
            .iter()
            .filter(|s| s.kind == SpanKind::Hairpin)
        {
            let (Anchor::Mark(a), Some(Anchor::Mark(z))) = (&s.start, &s.end) else {
                continue;
            };
            events.push((self.mark_when(*a), *a, Some(*z)));
            events.push((self.mark_when(*z), *z, None));
        }
        crate::sort_stable(&mut events, |a, b| by_time(&a.0, &b.0));
        let mut open: BTreeMap<(usize, u8), Vec<(MarkId, u8)>> = BTreeMap::new();
        let mut names: BTreeMap<MarkId, u8> = BTreeMap::new();
        for (_, id, ends_at) in events {
            let (pi, _, vk, _) = self.marks[&id];
            let staff = open.entry((pi, vk.0)).or_default();
            match ends_at {
                Some(z) => {
                    let k = (1..=16u8)
                        .find(|k| !staff.iter().any(|u| u.1 == *k))
                        .unwrap_or(1);
                    staff.push((z, k));
                    names.insert(id, k);
                    names.insert(z, k);
                }
                None => staff.retain(|u| u.0 != id),
            }
        }
        for (id, k) in names {
            let (pi, bi, vk, ii) = self.marks[&id];
            let item = self.score.parts[pi].measures[bi]
                .voices
                .get_mut(&vk)
                .and_then(|l| l.get_mut(ii));
            if let Some(Item::Dir(d)) = item {
                if let DirKind::Wedge(w, _) = d.kind {
                    d.kind = DirKind::Wedge(w, k);
                }
            }
        }
    }

    fn mark_when(&self, id: MarkId) -> When {
        let (pi, bi, vk, ii) = self.marks[&id];
        let at = match self.score.parts[pi].measures[bi]
            .voices
            .get(&vk)
            .and_then(|l| l.get(ii))
        {
            Some(Item::Dir(d)) => d.at,
            _ => Q::ZERO,
        };
        When {
            bar: bi,
            at,
            seq: id.0 as usize,
        }
    }

    /// A staff whose only line is a whole bar's rest with nothing on it, in a bar its voices
    /// fill, says nothing: deriving gives it that rest.
    fn implied(&mut self) {
        let mut times = Held::new(self.score.time.expect("read"), &self.score.own_times);
        for bi in 0..self.score.bars.len() {
            let frame = self.score.bars[bi].clone();
            if bi > 0 {
                times.take(frame.time.as_ref(), &frame.own_times);
            }
            for pi in 0..self.score.parts.len() {
                let id = self.score.parts[pi].id.clone();
                for st in 1..=self.score.parts[pi].staves {
                    if derive::odd_bar(&frame, *times.of(&id, st)) {
                        continue;
                    }
                    let m = &self.score.parts[pi].measures[bi];
                    if m.voices.keys().any(|k| k.0 == st && k.1 != 1) {
                        continue;
                    }
                    let Some([Item::Note(n)]) = m.voices.get(&(st, 1)).map(Vec::as_slice) else {
                        continue;
                    };
                    let n = *n;
                    let ev = &self.score.notes[n];
                    let bare = ev.kind == Kind::BarRest
                        && ev.tuplets.is_empty()
                        && ev.articulations.is_empty()
                        && ev.lyrics.is_empty()
                        && !ev.cue
                        && !ev.silent
                        && ev.notehead.is_none()
                        && self.ends.iter().all(|e| e.anchor != Anchor::Note(n));
                    if bare {
                        self.score.parts[pi].measures[bi].voices.remove(&(st, 1));
                        self.shown.remove(&n);
                        self.notes_at.remove(&n);
                    }
                }
            }
        }
    }

    /// The score derived, and what the file shows that deriving does not said: forced
    /// accidentals, beams by hand.
    fn differences(&mut self) -> R<()> {
        self.derive()?;
        let ids: Vec<EventId> = self.shown.keys().copied().collect();
        let mut forced = false;
        for &n in &ids {
            let shown = &self.shown[&n];
            let der = &self.score.derived[n];
            if let Kind::Pitches(ps) = &mut self.score.notes[n].kind {
                for (k, p) in ps.iter_mut().enumerate() {
                    let file = shown.accidentals.get(k).copied().flatten();
                    let rule = der.accidentals.get(k).copied().flatten();
                    match (file, rule) {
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
        let lines = |r: &Self| -> BTreeSet<(usize, usize, (u8, u8))> {
            ids.iter()
                .filter(|n| r.notes_at.contains_key(n) && !r.beams_agree(**n))
                .map(|n| {
                    let (pi, bi, vk, _) = r.notes_at[n];
                    (pi, bi, vk)
                })
                .collect()
        };
        if forced {
            self.derive()?;
        }
        // the groups the rule makes otherwise given by hand: first those of two notes or more,
        // then a note the file leaves alone, then (where the groups given still leave the rule's
        // around them otherwise) every group of the line
        for given in [Given::Groups, Given::Alone, Given::All] {
            let wrong = lines(self);
            if wrong.is_empty() {
                break;
            }
            for (pi, bi, vk) in &wrong {
                self.beam_by_hand(*pi, *bi, *vk, given);
            }
            self.derive()?;
        }
        Ok(())
    }

    fn derive(&mut self) -> R<()> {
        derive::derive_all(&mut self.score).map_err(|e| ReadError {
            part: None,
            bar: None,
            what: format!("deriving: {e}"),
        })
    }

    fn beams_agree(&self, n: EventId) -> bool {
        let names: Vec<&str> = self.score.derived[n]
            .beams
            .iter()
            .map(|b| match b {
                BeamMark::Begin => "begin",
                BeamMark::Continue => "continue",
                BeamMark::End => "end",
                BeamMark::ForwardHook => "forward hook",
                BeamMark::BackwardHook => "backward hook",
            })
            .collect();
        names == self.shown[&n].beams
    }

    /// A voice's line in a bar beamed as the file beams it: the groups `given` says given by
    /// hand.
    fn beam_by_hand(&mut self, pi: usize, bi: usize, vk: (u8, u8), given: Given) {
        let Some(line) = self.score.parts[pi].measures[bi].voices.get(&vk) else {
            return;
        };
        let in_line: Vec<EventId> = line
            .iter()
            .filter_map(|i| match i {
                Item::Note(n) => Some(*n),
                Item::Dir(_) => None,
            })
            .collect();
        let notes: Vec<EventId> = in_line
            .iter()
            .copied()
            .filter(|n| self.score.notes[*n].grace.is_none())
            .collect();
        // the file's groups of the notes that take time
        let mut groups: Vec<Vec<EventId>> = Vec::new();
        let mut cur: Vec<EventId> = Vec::new();
        for &n in &notes {
            let first = self.shown.get(&n).and_then(|s| s.beams.first().copied());
            match first {
                Some("begin") => {
                    if !cur.is_empty() {
                        groups.push(std::mem::take(&mut cur));
                    }
                    cur.push(n);
                }
                Some("continue") => cur.push(n),
                Some("end") => {
                    cur.push(n);
                    groups.push(std::mem::take(&mut cur));
                }
                _ => {
                    if !cur.is_empty() {
                        groups.push(std::mem::take(&mut cur));
                    }
                    let ev = &self.score.notes[n];
                    if matches!(ev.kind, Kind::Pitches(_)) && beams_of(ev.base) > 0 {
                        groups.push(vec![n]);
                    }
                }
            }
        }
        if !cur.is_empty() {
            groups.push(cur);
        }
        let mut k = notes
            .iter()
            .filter_map(|n| self.score.notes[*n].manual_beam)
            .max()
            .unwrap_or(0);
        for g in groups {
            let wrong = g.iter().any(|n| !self.beams_agree(*n));
            let done = g.iter().all(|n| self.score.notes[*n].manual_beam.is_some());
            let take = match given {
                Given::Groups => wrong && g.len() > 1,
                Given::Alone => wrong,
                Given::All => true,
            };
            if !take || done {
                continue;
            }
            k += 1;
            // (and the grace notes among them, as `[ ]` takes them in)
            let at = |n: EventId| in_line.iter().position(|m| *m == n).expect("in the line");
            let (a, z) = (at(g[0]), at(*g.last().expect("a group")));
            for &n in &in_line[a..=z] {
                self.score.notes[n].manual_beam = Some(k);
            }
        }
    }

    /// Every measure written again from what was read, into the divisions in force where it
    /// stands: it must be the file's bytes.
    fn check(&self, source: &Source) -> R<()> {
        for pi in 0..self.score.parts.len() {
            for bi in 0..self.score.bars.len() {
                let mut x = String::new();
                let div = self.into[pi][bi];
                if let Err(e) = write_measure(&mut x, &self.score, pi, bi, div) {
                    return fail(pi, bi, format!("written again: {e}"));
                }
                let file = source.measure(pi, bi).unwrap_or_default();
                if x != file {
                    return fail(
                        pi,
                        bi,
                        format!("written again otherwise: {}", first_difference(file, &x)),
                    );
                }
            }
        }
        Ok(())
    }
}

/// Where two texts first differ, with a little of each from there.
pub(crate) fn first_difference(a: &str, b: &str) -> String {
    let at = a
        .char_indices()
        .zip(b.chars())
        .find(|((_, x), y)| x != y)
        .map_or(a.len().min(b.len()), |((i, _), _)| i);
    let start = a[..at].rfind('\n').map_or(0, |i| i + 1);
    let show = |s: &str| -> String {
        let s = s.get(start..).unwrap_or("");
        s.chars().take(160 + at - start).collect()
    };
    format!("the file has {:?}, written {:?}", show(a), show(b))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{fmn, musicxml, said};

    const HEAD: &str = "title: T\ncomposer: C\npart P1 \"Voice\" voice\npart P2 \"Piano\" piano\nkey -2 major\ntime 2/4\n";

    /// A text compiled, its MusicXML read back: the score read, the one parsed, the file.
    fn both(body: &str) -> (Score, Score, String) {
        let text = format!("{HEAD}{body}");
        let (parsed, _) = fmn::parse(&text).unwrap_or_else(|e| panic!("{e:#}"));
        let x = musicxml::write(&parsed).unwrap();
        let read = read(&x).unwrap_or_else(|e| panic!("{e}\n{x}"));
        assert_eq!(super::super::splice::write(&read).unwrap(), x, "R1");
        assert_eq!(musicxml::write(&read).unwrap(), x, "R2");
        (read, parsed, x)
    }

    /// The lines where two dumps differ, each `read | parsed`.
    fn differences(a: &str, b: &str) -> Vec<String> {
        let (la, lb): (Vec<&str>, Vec<&str>) = (a.lines().collect(), b.lines().collect());
        (0..la.len().max(lb.len()))
            .filter(|&i| la.get(i) != lb.get(i))
            .map(|i| {
                format!(
                    "{} | {}",
                    la.get(i).unwrap_or(&""),
                    lb.get(i).unwrap_or(&"")
                )
            })
            .collect()
    }

    #[test]
    fn a_score_of_two_parts_reads_back_as_it_was_said() {
        // ties and slurs across the bar line, a word across it, an ottava line, a tuplet, two
        // staves with two voices, a hairpin, a chord
        let body = "bar 1\n\
P1: c5/8( d5 e5/4~\n\
P1 lyrics: glo- ri- a\n\
P2.1: \\p <c4 e4>/4 \\< 3:2{ d4/8 e4 f4 } \\!\n\
P2.1/2: g3/2\n\
P2.2: \\8vb c3/4 d3~\n\
bar 2\n\
P1: e5/4) f5/8. g5/16\n\
P1 lyrics: a- men\n\
P2.1: c4/2\n\
P2.2: d3/4 \\loco e3\n";
        let (read, parsed, _) = both(body);
        let (r, p) = (said::dump(&read), said::dump(&parsed));
        assert_eq!(differences(&r, &p), Vec::<String>::new());
    }

    /// A tie onto a grace note written at the bar's end, after a note that fills its voice's
    /// bar (`c5/2~g g:c5/8`): the grace note is the tie's end, not a tie's end alone.
    #[test]
    fn a_tie_onto_a_grace_note_at_the_bars_end_is_read_as_one() {
        let body = "bar 1
P1: c5/2~g g:c5/8
P2.1: c4/2
P2.2: c3/2

bar 2
P1: d5/2
P2.1: c4/2
P2.2: c3/2
";
        let (read, parsed, _) = both(body);
        let (r, p) = (said::dump(&read), said::dump(&parsed));
        assert_eq!(differences(&r, &p), Vec::<String>::new());
        let text = fmn::print(&read).expect("printed");
        assert!(text.contains("c5/2~g g:c5/8"), "{text}");
        assert!(!text.contains(":open") && !text.contains(":end"), "{text}");
    }

    /// A held tie (`~~`) onto its voice's next note, which sings a syllable of its own, is read
    /// held: a plain `~` lands on a note that takes no lyric token.
    #[test]
    fn a_held_tie_onto_the_next_note_that_sings_is_read_held() {
        let body = "bar 1
P1: b4/4( c5/8)~~ c5/8
P1 lyrics: bin- _ den
P2.1: c4/2
P2.2: c3/2
";
        let (read, parsed, _) = both(body);
        let (r, p) = (said::dump(&read), said::dump(&parsed));
        assert_eq!(differences(&r, &p), Vec::<String>::new());
    }

    /// A hairpin's end alone, the compiler's numbers 16 (a start) and 15 (a stop): `\<:open`
    /// and `\>:open` a hairpin never closed, `\!:end` a close that closes none, each beside
    /// a hairpin paired on its staff: read back by the strict reader as itself.
    #[test]
    fn a_hairpins_end_alone_is_read_as_itself() {
        let body = r"bar 1
P1: \<:open c5/4 \< d5/4 \!
P2.1: c4/4 \>:open d4/4
P2.2: \!:alone c3/4 \> d3/4 \!

bar 2
P1: e5/2
P2.1: \!:alone c4/2
P2.2: c3/2
";
        let (read, parsed, x) = both(body);
        let (r, p) = (said::dump(&read), said::dump(&parsed));
        assert_eq!(differences(&r, &p), Vec::<String>::new());
        assert!(x.contains("number=\"16\""), "{x}");
        assert!(x.contains("number=\"15\""), "{x}");
        let text = fmn::print(&read).expect("printed");
        for said in [r"\<:open", r"\>:open", r"\!:end"] {
            assert!(text.contains(said), "{said}\n{text}");
        }
        assert_eq!(text.matches(r"\!:end").count(), 2, "{text}");
    }

    /// A tie's end alone, `~:open` from a note to none, `~:end` into one from none, a chord's
    /// pitch's or the note's: written as a tie's start or stop, read back as itself.
    #[test]
    fn a_ties_end_alone_is_read_as_itself() {
        let body = "bar 1
P1: c5/4 e5/4~:open
P2.1: <c4 e4>/4 <c4 g4~:open>/4
P2.2: c3/2

bar 2
P1: e4/4~:end d5/4
P2.1: <c4 a4~:end>/4~ <c4 a4>/4
P2.2: c3/2~:end
";
        let (read, parsed, x) = both(body);
        let (r, p) = (said::dump(&read), said::dump(&parsed));
        assert_eq!(differences(&r, &p), Vec::<String>::new());
        assert_eq!(x.matches("<tie type=\"start\"/>").count(), 4, "{x}");
        assert_eq!(x.matches("<tied type=\"stop\"/>").count(), 5, "{x}");
        let text = fmn::print(&read).expect("printed");
        assert!(text.contains("e5~:open"), "{text}");
        assert!(text.contains("<c4~ a4~:end~>/4"), "{text}");
    }

    /// A tie's end alone where a reader would pair it with another of its pitch is refused:
    /// written, nothing tells the two from a tie.
    #[test]
    fn a_ties_end_alone_a_reader_would_pair_is_refused() {
        for body in [
            "bar 1
P1: e4/4~:open r/4
P2.1: c4/2
P2.2: c3/2

bar 2
P1: e4/4~:end r/4
P2.1: c4/2
P2.2: c3/2
",
            "bar 1
P1: e4/8~~ r/8 e4/4~:end
P2.1: c4/2
P2.2: c3/2

bar 2
P1: e4/4 r/4
P2.1: c4/2
P2.2: c3/2
",
            "bar 1
P1: c5/2
P2.1: e4/8~~ r/8 r/4
P2.1/2: e4/4~:open r/4
P2.2: c3/2

bar 2
P1: c5/2
P2.1: e4/4 r/4
P2.2: c3/2
",
        ] {
            let text = format!("{HEAD}{body}");
            let e = fmn::parse(&text)
                .err()
                .unwrap_or_else(|| panic!("not refused: {body}"));
            assert!(
                matches!(
                    e.kind,
                    crate::refusal::Kind::Tie(crate::refusal::Tie::AloneReached { .. })
                ),
                "{body}: {e:#}"
            );
        }
    }

    #[test]
    fn what_the_file_cannot_say_is_read_in_its_plainest_form() {
        // each: a text, how it is printed once read back (the same bytes, said otherwise), and
        // what the printed text no longer says
        let cases = [
            // an accidental forced where the rule shows it anyway
            (
                "bar 1\nP1: fs4!/4 g4\nP2.1: c4/2\nP2.2: c3/2\n",
                "fs4/4 g4",
                "!",
            ),
            // a voice's own ottava line where the staff has no other voice
            (
                "bar 1\nP1: c5/2\nP2.1: \\8va:voice c5/4 \\loco d5\nP2.2: c3/2\n",
                "\\8va c5/4",
                ":voice",
            ),
            // a hairpin named where no other is open
            (
                "bar 1\nP1: c5/2\nP2.1: \\<2 c4/4 d4 \\!2\nP2.2: c3/2\n",
                "\\< c4/4 d4 \\!",
                "\\<2",
            ),
            // a staff that rests the whole bar, said
            (
                "bar 1\nP1: c5/2\nP2.1: c4/2\nP2.2: R\n",
                "P2.1: c4/2",
                "P2.2",
            ),
            // a beam group the rule makes anyway
            (
                "bar 1\nP1: c5/8[ d5] e5/4\nP2.1: c4/2\nP2.2: c3/2\n",
                "P1: c5/8 d5 e5/4",
                "[",
            ),
        ];
        for (body, printed, gone) in cases {
            let (read, parsed, _) = both(body);
            assert_ne!(said::dump(&read), said::dump(&parsed), "{body}");
            let text = fmn::print(&read).unwrap();
            let bar = &text[text.find("bar 1").unwrap()..];
            assert!(
                bar.contains(printed) && !bar.contains(gone),
                "{body}\n{text}"
            );
        }
    }

    #[test]
    fn an_accidental_and_a_beam_the_rule_would_not_give_are_said() {
        let body = "bar 1\nP1: fs4/8 fs4!/8 c5?/8 d5/8\nP2.1: c4/8 d4/8[ e4/8] f4/8\nP2.2: c3/2\n";
        let (read, parsed, _) = both(body);
        assert_eq!(said::dump(&read), said::dump(&parsed));
    }

    /// A time of no beats, or of more beats or a larger beat's type than any time has, is
    /// refused by the strict reader, whatever the lenient reading lets by: the file is the
    /// foreign reader's.
    #[test]
    fn a_time_past_any_times_numbers_is_refused_by_the_strict_reader() {
        let (_, _, x) = both(
            "bar 1
P1: c5/2
P2.1: c4/2
P2.2: c3/2
",
        );
        let said = "<beats>2</beats><beat-type>4</beat-type>";
        assert!(x.contains(said), "{x}");
        for (beats, beat_type) in [
            ("1025", "4"),
            ("2", "1025"),
            ("0", "4"),
            ("2", "0"),
            ("+2000", "4"),
        ] {
            let t = xml::Time {
                signatures: vec![(beats.to_owned(), beat_type.to_owned())],
                ..xml::Time::default()
            };
            assert_eq!(time_of(&t), None, "{beats}/{beat_type}");
            let odd = x.replace(
                said,
                &format!("<beats>{beats}</beats><beat-type>{beat_type}</beat-type>"),
            );
            assert!(read_strict(&odd).is_err(), "{beats}/{beat_type}");
            let (score, report) = read_reporting(&odd).unwrap();
            assert_eq!(report.reader, ReadBy::Foreign);
            let _ = crate::sound::heard(&score);
        }
        let t = |beats: &str| xml::Time {
            signatures: vec![(beats.to_owned(), "1024".to_owned())],
            ..xml::Time::default()
        };
        assert_eq!(time_of(&t("1024")).map(|t| t.beats), Some(1024));
        assert_eq!(time_of(&t("3+2")).map(|t| t.beats), Some(5));
    }

    #[test]
    fn a_file_the_compiler_did_not_write_is_refused_by_the_strict_reader_naming_the_measure() {
        let (_, _, x) = both(
            "bar 1\nP1: c5/2\nP2.1: c4/2\nP2.2: c3/2\nbar 2\nP1: d5/2\nP2.1: d4/2\nP2.2: d3/2\n",
        );
        // a stem no rule gives, in the second measure of the first part
        let at = x
            .find("<step>D</step><octave>5</octave></pitch><duration>")
            .unwrap();
        let end = at + x[at..].find("</type>").unwrap() + "</type>".len();
        let mut odd = x.clone();
        odd.insert_str(end, "<stem>down</stem>");
        let Err(e) = read_strict(&odd) else {
            panic!("read");
        };
        assert_eq!((e.part, e.bar), (Some(0), Some(1)), "{e}");
        assert!(e.to_string().starts_with("part 1, measure 2: "), "{e}");
    }

    // ---- parts written out of the order of the part list ----

    /// Three parts listed Flute, Oboe (the two in a bracket), Cello, and written Oboe, Cello,
    /// Flute (a comment before the first): no file of the corpus has its parts so.
    const OUT_OF_ORDER: &str = include_str!("testdata/parts-out-of-list-order.musicxml");

    fn names(score: &Score) -> Vec<&str> {
        score.parts.iter().map(|p| p.name.as_str()).collect()
    }

    /// The MIDI notes heard in each part, in the model's order.
    fn heard_by_part(score: &Score) -> Vec<Vec<i32>> {
        let mut out = vec![Vec::new(); score.parts.len()];
        for h in crate::sound::heard(score) {
            out[h.part].push(h.midi);
        }
        out
    }

    #[test]
    fn parts_written_out_of_the_lists_order_are_the_lists_in_the_model_and_in_sound() {
        let (score, report) = read_reporting(OUT_OF_ORDER).unwrap();
        assert_eq!(report.reader, ReadBy::Foreign);
        assert!(score.gaps().is_empty(), "{:?}", score.gaps());
        assert_eq!(names(&score), ["Flute", "Oboe", "Cello"]);
        // (the parts keep the ids of their places in the file)
        let ids: Vec<&str> = score.parts.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(ids, ["P3", "P1", "P2"]);
        let programs: Vec<u8> = score.parts.iter().map(|p| p.program).collect();
        assert_eq!(programs, [74, 69, 43]);
        assert_eq!(
            heard_by_part(&score),
            [vec![84, 86, 88], vec![76, 77, 79], vec![48, 43]]
        );
        // the source: each part's pieces and what the reader found of it, by the model's place
        let src = score.source().unwrap();
        let file_ids: Vec<&str> = src.parts().iter().map(|p| p.id.as_str()).collect();
        assert_eq!(file_ids, ["P1", "P2", "P3"]);
        assert_eq!(src.written_order(), [1, 2, 0]);
        assert_eq!(
            (0..3).map(|p| src.file_place(p)).collect::<Vec<_>>(),
            [Some(2), Some(0), Some(1)]
        );
        assert!((0..3).all(|p| src.program_stated(p)));
        assert!(src.measure(0, 0).unwrap().contains("<octave>6</octave>"));
        assert!(src.measure(2, 1).unwrap().contains("<octave>2</octave>"));
        assert_eq!(src.divisions_into(0, 1), Some(2));
        let traced: Vec<usize> = (0..3).map(|p| src.note_trace(p).len()).collect();
        assert_eq!(traced, [3, 3, 2]);
        let first = src.note_trace(0)[0].unwrap().0;
        assert!(matches!(&score.notes[first].kind, Kind::Pitches(ps) if ps[0].octave == 6));
        // a scan of the text counts its parts so too once put in the list's order
        let scanned = Source::scan(OUT_OF_ORDER).unwrap();
        assert_eq!(scanned.written_order(), [0, 1, 2]);
        let listed = scanned.in_list_order();
        assert_eq!(listed.measure(0, 0), src.measure(0, 0));
        assert_eq!(listed.whole(), OUT_OF_ORDER);
    }

    #[test]
    fn parts_written_out_of_the_lists_order_are_written_back_as_the_file_has_them() {
        let score = read(OUT_OF_ORDER).unwrap();
        assert_eq!(
            super::super::splice::write(&score).unwrap(),
            OUT_OF_ORDER,
            "R1"
        );
        // every measure may be written anew: the reader read it as the file says
        let mut checked = score.clone();
        for pi in 0..3 {
            for bi in 0..2 {
                let c = super::super::splice::check_measure(&mut checked, pi, bi);
                assert_eq!(c, Ok(()), "{pi} {bi}");
            }
        }
        // written anew whole, the parts are the list's, as the compiler writes them
        let anew = super::super::splice::write_anew(&score).unwrap();
        let again = read(&anew).unwrap();
        assert_eq!(names(&again), ["Flute", "Oboe", "Cello"]);
        assert_eq!(heard_by_part(&again), heard_by_part(&score));
    }

    #[test]
    fn an_edit_in_a_part_written_out_of_order_writes_that_measure_alone() {
        let mut score = read(OUT_OF_ORDER).unwrap();
        // the oboe's second bar: its first note an A
        let oboe = 1;
        let n = score.parts[oboe].measures[1].voices[&(1, 1)]
            .iter()
            .find_map(|i| match i {
                Item::Note(n) => Some(*n),
                Item::Dir(_) => None,
            })
            .unwrap();
        if let Kind::Pitches(ps) = &mut score.notes[n].kind {
            assert_eq!(ps[0].step, 'F');
            ps[0].step = 'A';
        }
        score.set_anew(oboe, 1);
        let out = super::super::splice::write(&score).unwrap();
        let (before, after) = (
            Source::scan(OUT_OF_ORDER).unwrap(),
            Source::scan(&out).unwrap(),
        );
        // (as written: the oboe first)
        for w in 0..3 {
            assert_eq!(after.parts()[w].id, before.parts()[w].id);
            for bi in 0..2 {
                if (w, bi) != (0, 1) {
                    assert_eq!(after.measure(w, bi), before.measure(w, bi), "{w} {bi}");
                }
            }
        }
        let m = after.measure(0, 1).unwrap();
        assert!(
            m.contains("<step>A</step>") && !m.contains("<step>F</step>"),
            "{m}"
        );
        let again = read(&out).unwrap();
        assert_eq!(names(&again), ["Flute", "Oboe", "Cello"]);
        assert_eq!(heard_by_part(&again)[1], [76, 81, 79]);
        assert_eq!(super::super::splice::write(&again).unwrap(), out, "R1");
    }

    #[test]
    fn parts_written_out_of_the_lists_order_printed_and_compiled_are_the_lists() {
        let score = read(OUT_OF_ORDER).unwrap();
        let text = fmn::print(&score).expect("printed");
        let flute = text.find("\"Flute\"").unwrap();
        let (oboe, cello) = (
            text.find("\"Oboe\"").unwrap(),
            text.find("\"Cello\"").unwrap(),
        );
        assert!(flute < oboe && oboe < cello, "{text}");
        let (parsed, _) = fmn::parse(&text).unwrap_or_else(|e| panic!("{e:#}\n{text}"));
        let x = musicxml::write(&parsed).unwrap();
        let compiled = read_reporting(&x).unwrap();
        assert_eq!(compiled.1.reader, ReadBy::Strict);
        assert_eq!(names(&compiled.0), ["Flute", "Oboe", "Cello"]);
        assert_eq!(heard_by_part(&compiled.0), heard_by_part(&score));
        let src = compiled.0.source().unwrap();
        assert_eq!(src.written_order(), [0, 1, 2]);
    }

    /// `OUT_OF_ORDER` with `from` replaced by `to` (each once).
    fn altered(edits: &[(&str, &str)]) -> String {
        // A checkout may give the fixture CRLF line ends; the edits are written with LF.
        let mut x = OUT_OF_ORDER.replace("\r\n", "\n");
        for (from, to) in edits {
            assert_eq!(x.matches(from).count(), 1, "{from}");
            x = x.replace(from, to);
        }
        x
    }

    #[test]
    fn where_the_list_does_not_name_each_part_once_the_parts_stay_as_written() {
        // a <part> whose id the list does not give (the foreign reader names it by its place)
        let x = altered(&[("<part id=\"P1\">", "<part id=\"P9\">")]);
        let score = read(&x).unwrap();
        assert_eq!(names(&score)[..2], ["Oboe", "Cello"]);
        assert_eq!(heard_by_part(&score)[2], [84, 86, 88]);
        assert_eq!(score.source().unwrap().written_order(), [0, 1, 2]);
        assert_eq!(super::super::splice::write(&score).unwrap(), x);
        // two <part>s of one id
        let x = altered(&[("<part id=\"P3\">", "<part id=\"P2\">")]);
        let score = read(&x).unwrap();
        assert_eq!(score.parts.len(), 3);
        assert_eq!(score.source().unwrap().written_order(), [0, 1, 2]);
        assert_eq!(super::super::splice::write(&score).unwrap(), x);
        // two <score-part>s of one id
        let x = altered(&[("<score-part id=\"P3\">", "<score-part id=\"P1\">")]);
        let score = read(&x).unwrap();
        assert_eq!(score.source().unwrap().written_order(), [0, 1, 2]);
        assert_eq!(super::super::splice::write(&score).unwrap(), x);
    }

    #[test]
    fn a_listed_part_with_no_part_written_is_passed_over() {
        // a fourth listed first, never written: the three in the list's order still
        let x = altered(&[(
            "  <part-list>\n",
            "  <part-list>\n    <score-part id=\"P4\">\n      <part-name>Horn</part-name>\n    </score-part>\n",
        )]);
        let score = read(&x).unwrap();
        assert_eq!(names(&score), ["Flute", "Oboe", "Cello"]);
        assert_eq!(super::super::splice::write(&score).unwrap(), x);
    }

    #[test]
    fn a_group_over_parts_written_apart_is_not_split() {
        // the bracket's two parts (the flute and the oboe) are written first and last; in the
        // model they are side by side, as listed, and the group stays the header's bytes
        let score = read(OUT_OF_ORDER).unwrap();
        let src = score.source().unwrap();
        assert_eq!(src.file_place(0), Some(2));
        assert_eq!(src.file_place(1), Some(0));
        assert_eq!(names(&score)[..2], ["Flute", "Oboe"]);
        assert!(src
            .header()
            .contains("<part-group type=\"start\" number=\"1\">"));
        // a group started after the first part, the second listed: the order is the list's
        let x = altered(&[
            (
                "    <part-group type=\"start\" number=\"1\">\n      <group-symbol>bracket</group-symbol>\n    </part-group>\n",
                "",
            ),
            (
                "    <part-group type=\"stop\" number=\"1\"/>\n",
                "    <part-group type=\"start\" number=\"1\"><group-symbol>brace</group-symbol></part-group>\n",
            ),
            (
                "  </part-list>",
                "    <part-group type=\"stop\" number=\"1\"/>\n  </part-list>",
            ),
        ]);
        let score = read(&x).unwrap();
        assert_eq!(names(&score), ["Flute", "Oboe", "Cello"]);
        assert_eq!(super::super::splice::write(&score).unwrap(), x);
    }
}
