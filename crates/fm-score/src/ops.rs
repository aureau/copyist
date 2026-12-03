//! Editing: operations on a score that name its notes, marks and spans by id
//! (`docs/design/score-model.md`, section 5).
//!
//! [`Score::edit`] opens a draft, a copy of the score. Each [`Op`] applied changes the draft's
//! said layer and its spans (and the `.fmn` counters beside them: a pitch's tie, a note's
//! glissando and trill-line flags, its slur counts), or is refused in words with a typed kind
//! ([`crate::refusal::Edit`]); a refused operation changes nothing. No operation is refused for
//! the fill: a draft may be short or over while it is made ([`Edit::fill`]). Dropping the draft
//! changes nothing; [`Edit::commit`] puts it in place.
//!
//! Committing writes only what was touched. The bars an operation changed are derived anew
//! from the state stored before them ([`crate::derive::derive_from`]), as far as what they
//! hand on changes; the spans are numbered (a score read from a file keeps the file's numbers,
//! and a new span takes the lowest free: [`crate::derive::number_spans_keeping`]); and a
//! measure is written anew where what the writer gives for it differs from what it gave
//! before. A measure that is its file's bytes again (an edit undone) is its bytes again.

mod find;
mod given;
mod joins;
mod notes;
mod replace;
#[cfg(test)]
mod tests;
mod words;

use crate::derive::{self, Carry};
use crate::fill::{clef_name, Names, VoiceFill};
use crate::model::*;
use crate::refusal::{Edit as Refused, Kind as RefusalKind, Refusal, Result};
use find::*;
use std::collections::{BTreeMap, BTreeSet};

/// Where a note or a mark is put in a voice's line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Place {
    /// Just before this note: a new note goes before the marks that stand before it, a new mark
    /// after them.
    Before(EventId),
    /// Just after this note.
    After(EventId),
    /// The start of a voice's line in a bar (by its index), the line made where the bar has
    /// none.
    Start { bar: usize, voice: VoiceKey },
    /// The end of a voice's line in a bar, the line made where the bar has none.
    End { bar: usize, voice: VoiceKey },
}

/// What [`Op::Insert`] makes: a note (its pitches, untied), a rest, a whole bar's rest or time
/// with nothing written, and its written value (1 whole, 2 half, 4 quarter, ...; dots).
#[derive(Debug, Clone, PartialEq)]
pub struct New {
    pub kind: Kind,
    pub base: u32,
    pub dots: u32,
}

/// A grace note before its note, slashed or not. (A grace note after its note, which takes a
/// share of that note's time, is not made by an operation yet.)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Grace {
    pub slashed: bool,
}

/// How large a note is printed, and whether it sounds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Size {
    Full,
    /// Small, and played (`-cue`).
    Cue,
    /// Small, and not played (`-cue:silent`).
    Silent,
}

/// Which end of a span.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum End {
    Start,
    Stop,
}

/// A staff of a part: (the part's id, the staff from 1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StaffRef {
    pub part: String,
    pub staff: u8,
}

/// A note's mark, by the word `.fmn` says it with after `-`: `.`, `>`, `_`, `fermata`, `tr`,
/// `turn`, `arp`, `string2`, ... (what `-` takes on a note, but for a trill's line, a
/// glissando, a tremolo, a fingering and a head).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MarkKind(pub String);

/// A span an operation makes ([`Op::AddSpan`]). The model's [`SpanKind`] does not say all a
/// new span needs: a hairpin's way, a line of dashes' words, an ottava's octaves; and a tie is
/// made by [`Op::Tie`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NewSpan {
    Slur,
    /// A hairpin opening (`\<` ... `\!`).
    Crescendo,
    /// A hairpin closing (`\>` ... `\!`).
    Diminuendo,
    /// Words with a line of dashes after them (`_"cresc."--` ... `\--`).
    Dashes {
        text: String,
        above: bool,
    },
    /// An ottava line over a staff: the octaves it shifts by (1, 2, -1, -2), to `\loco`.
    Ottava(i8),
    /// A trill's wavy line, from a note with a trill sign.
    TrillLine,
    /// A glissando, to its voice's next note.
    Glissando,
}

/// An edit of a score: every operation the design lists (section 5, "The operations"), each
/// naming what it changes by id.
///
/// Where it differs from the design: a mark is a [`MarkId`] (`SetWords`, `RemoveDirection`);
/// `Insert` takes `at`, a [`Place`] before or after a note; `AddSpan` takes a [`NewSpan`] and
/// note anchors (a hairpin's, a line of dashes' or an ottava's marks are put before its first
/// note and after its last); a verse is a `u32`, as the model has it; `ToVoice` names the
/// (staff, voice) in the note's part.
#[derive(Debug, Clone)]
pub enum Op {
    // notes
    SetValue {
        ev: EventId,
        base: u32,
    },
    ToggleDot {
        ev: EventId,
    },
    /// Each pitch (or the one at index `note`) moved `by` steps of the scale, keeping its
    /// accidental against the key: a step up from a sharp is the next step's sharp.
    Step {
        ev: EventId,
        note: Option<u8>,
        by: i32,
    },
    Alter {
        ev: EventId,
        note: Option<u8>,
        by: i8,
    },
    Octave {
        ev: EventId,
        by: i8,
    },
    Insert {
        at: Place,
        what: New,
    },
    Delete {
        ev: EventId,
    },
    /// A pitch added to a note (a rest becomes a note).
    AddNote {
        ev: EventId,
        pitch: Pitch,
    },
    RemoveNote {
        ev: EventId,
        note: u8,
    },
    Tuplet {
        first: EventId,
        last: EventId,
        ratio: (u32, u32),
    },
    Untuplet {
        ev: EventId,
    },
    /// The note moved to another voice of its part, at the same moment: it leaves time with
    /// nothing written behind, and takes the place of a rest or of time with nothing written
    /// there (or the voice's line is made around it).
    ToVoice {
        ev: EventId,
        voice: (u8, u8),
    },
    OnStaff {
        ev: EventId,
        staff: Option<u8>,
    },
    SetGrace {
        ev: EventId,
        grace: Option<Grace>,
    },
    SetSize {
        ev: EventId,
        size: Size,
    },
    // joins
    /// A tie on (to the voice's next note, in this bar or the next) or off, on every pitch or
    /// on the one at index `note`.
    Tie {
        ev: EventId,
        note: Option<u8>,
        on: bool,
    },
    AddSpan {
        kind: NewSpan,
        from: Anchor,
        to: Anchor,
    },
    MoveEnd {
        span: SpanId,
        which: End,
        to: Anchor,
    },
    RemoveSpan {
        span: SpanId,
    },
    // marks and words
    Mark {
        ev: EventId,
        mark: MarkKind,
        on: bool,
    },
    /// A note's syllable in a verse: its text (an empty text takes the syllable away).
    SetSyllable {
        ev: EventId,
        verse: u32,
        text: String,
    },
    JoinSyllable {
        ev: EventId,
        verse: u32,
        continues: bool,
        extends: bool,
    },
    SetWords {
        dir: MarkId,
        text: String,
    },
    AddDirection {
        at: Place,
        dir: DirKind,
    },
    RemoveDirection {
        dir: MarkId,
    },
    // a staff's bar as text
    /// A staff's voice lines (and their lines of words) for one bar, as `fmn::print_bar`
    /// prints them ([`crate::fmn::print_staff`]): parsed in the bar's context and reconciled
    /// with what was there. No lines rests the bar.
    ReplaceVoices {
        bar: usize,
        staff: StaffRef,
        fmn: String,
    },
}

/// What an operation did: the bars it changed (said layer or spans), and what it made.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Applied {
    pub bars: Vec<usize>,
    pub event: Option<EventId>,
    pub mark: Option<MarkId>,
    pub span: Option<SpanId>,
}

/// What a draft drops that was there.
#[derive(Debug, Clone, PartialEq)]
pub enum Lost {
    /// A span whose end went away with its note or mark: its kind and the bars of its ends.
    Span {
        span: SpanId,
        kind: SpanKind,
        bars: (usize, usize),
    },
    /// A syllable whose note went away.
    Syllable {
        bar: usize,
        verse: u32,
        text: String,
    },
    /// A given hint (what the file read drew where the writer would draw otherwise) the edit
    /// drops (`docs/design/score-model.md`, section 5, "Given hints in an edited bar"): the bar
    /// it was in, what it was on, and which hint.
    Hint {
        bar: usize,
        of: HintOf,
        what: &'static str,
    },
}

/// What a given hint is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HintOf {
    Event(EventId),
    Mark(MarkId),
    Span(SpanId),
}

/// A draft of a score's edit ([`Score::edit`]).
pub struct Edit<'a> {
    score: &'a mut Score,
    draft: Score,
    rec: Record,
    /// Why the score cannot be edited at all, where it cannot ([`whole`]).
    broken: Option<Refusal>,
}

impl Score {
    /// A draft: operations on a copy, then [`Edit::commit`] or drop.
    pub fn edit(&mut self) -> Edit<'_> {
        let draft = self.clone();
        let broken = whole(&draft).err();
        Edit {
            score: self,
            draft,
            rec: Record::default(),
            broken,
        }
    }
}

/// Whether a score holds together as the operations take it: every part has a measure for
/// each bar, every note said in a line and every note a span is on is in the score's arena,
/// and each has what is worked out for it. A score read or compiled does; one put together by
/// hand may not, and is not edited (every operation and the commit are refused).
fn whole(s: &Score) -> Result<()> {
    let broken = |what: String| {
        let said = format!("the score cannot be edited: {what}");
        Err(refused(Refused::NoSuchPlace, said))
    };
    let bars = s.bars.len();
    if let Some(p) = s.parts.iter().find(|p| p.measures.len() != bars) {
        return broken(format!(
            "part {} has {} measures for {bars} bars",
            p.id,
            p.measures.len()
        ));
    }
    if s.derived.len() != s.notes.len() {
        return broken(format!(
            "{} notes, and what is worked out for {}",
            s.notes.len(),
            s.derived.len()
        ));
    }
    let said = s
        .parts
        .iter()
        .flat_map(|p| &p.measures)
        .flat_map(|m| m.voices.values())
        .flatten()
        .filter_map(|it| match it {
            Item::Note(n) => Some(*n),
            Item::Dir(_) => None,
        });
    let spanned = s
        .spans
        .iter()
        .flat_map(|sp| [sp.start.note(), sp.end.as_ref().and_then(Anchor::note)])
        .flatten();
    if let Some(n) = said.chain(spanned).find(|&n| n >= s.notes.len()) {
        return broken(format!("note {n} is named, and not in it"));
    }
    Ok(())
}

impl Edit<'_> {
    /// One operation on the draft, or why not (and the draft as it was).
    pub fn apply(&mut self, op: Op) -> Result<Applied> {
        if let Some(r) = &self.broken {
            return Err(r.clone());
        }
        let mut d = self.draft.clone();
        let mut rec = Record::default();
        apply(&mut d, op, &mut rec)?;
        refresh(&mut d, &rec)?;
        check_joins(&self.draft, &d, &rec)?;
        joins::check_slurs(&self.draft, &d, &rec.bars())?;
        let applied = Applied {
            bars: rec.bars().into_iter().collect(),
            event: rec.event,
            mark: rec.mark,
            span: rec.span,
        };
        self.draft = d;
        self.rec.merge(rec);
        Ok(applied)
    }

    /// The draft as it stands.
    pub fn score(&self) -> &Score {
        &self.draft
    }

    /// Each said voice of bar `bar` in the draft, what it lasts and what it should.
    pub fn fill(&self, bar: usize) -> Vec<VoiceFill> {
        match carry_before(&self.draft, bar) {
            Ok(c) if bar < self.draft.bars.len() => derive::fill(&self.draft, bar, &c),
            _ => Vec::new(),
        }
    }

    /// What the fill of bar `bar` says, a sentence for each voice that does not fill it.
    pub fn fill_words(&self, bar: usize) -> Vec<String> {
        self.fill(bar)
            .iter()
            .filter(|f| f.has != f.wants)
            .map(|f| f.sentence(&names(&self.draft, bar, &f.voice)))
            .collect()
    }

    /// Every bar the draft changes so far: whose measure of some part would be written
    /// otherwise than before ("Also changes bar 64"). Where the draft cannot be derived as it
    /// stands, the bars its operations changed.
    pub fn reaches(&self) -> Vec<usize> {
        match settle(self.score, &self.draft, &self.rec) {
            Ok(s) => {
                let bars: BTreeSet<usize> = s.measures.iter().map(|m| m.1).collect();
                bars.into_iter().collect()
            }
            Err(_) => self.rec.bars().into_iter().collect(),
        }
    }

    /// What the draft drops that was there: spans whose end went away, syllables whose note
    /// did, and the given hints the edit drops (the hints of a note deleted among them).
    pub fn loses(&self) -> Vec<Lost> {
        let mut lost: Vec<Lost> = self
            .rec
            .lost
            .iter()
            .filter(|l| match l {
                Lost::Span { span, .. } => self.draft.spans.get(*span).is_none(),
                Lost::Syllable { .. } | Lost::Hint { .. } => true,
            })
            .cloned()
            .collect();
        if let Ok(s) = settle(self.score, &self.draft, &self.rec) {
            lost.extend(s.lost);
        }
        lost
    }

    /// The draft put in place: derived, its spans numbered, the measures it reached marked to
    /// be written anew. Refused (and the score left as it was) where a bar it changed does not
    /// fill, where a measure it would write anew is closed, or where one does not pass
    /// `musicxml::splice::check_measure` (which closes it). Returns the bars written anew; for
    /// a score with no file, the bars whose measures changed.
    pub fn commit(self) -> Result<Vec<usize>> {
        let Edit {
            score,
            draft,
            rec,
            broken,
        } = self;
        if let Some(r) = broken {
            return Err(r);
        }
        let settled = settle(score, &draft, &rec)?;
        let mut d = settled.score;
        for &b in &rec.measure_bars() {
            let carry = carry_before(&d, b)?;
            for f in derive::fill(&d, b, &carry) {
                if f.has != f.wants {
                    let said = f.sentence(&names(&d, b, &f.voice));
                    let number = find::number(&d, b);
                    let voice = f.voice.clone();
                    return Err(refused(Refused::Fill(f), said).bar(number).voice(voice));
                }
            }
        }
        let mut listed: BTreeSet<usize> = BTreeSet::new();
        for &(p, b) in &settled.measures {
            if let Some(c) = score.closed(p, b) {
                return Err(closed_refusal(&d, b, c.clone()));
            }
            if !has_source(score) {
                listed.insert(b);
                continue;
            }
            let k = divisions_into(&d, p, b).unwrap_or(settled.whole);
            let text = measure_text(&d, p, b, k)?;
            if source_bytes(score, p, b).as_deref() == Some(text.as_str()) {
                d.clear_anew(p, b);
                continue;
            }
            if !score.is_anew(p, b) {
                if let Err(c) = check_measure(score, p, b) {
                    return Err(closed_refusal(&d, b, c));
                }
            }
            d.set_anew(p, b);
            listed.insert(b);
        }
        // (a doubt goes with what it names: an edit that takes away its note or mark, or the
        // end it names, drops it)
        let holding: Vec<bool> = d.doubts.iter().map(|x| x.holds(&d)).collect();
        let mut keep = holding.into_iter();
        d.doubts.retain(|_| keep.next().unwrap_or(false));
        *score = d;
        Ok(listed.into_iter().collect())
    }
}

/// What the operations of a draft changed: the measures whose said lines changed (by part and
/// bar), the bars of the ends of the spans made, moved or taken away, and what was made and
/// lost.
#[derive(Debug, Default, Clone)]
pub(crate) struct Record {
    pub(crate) measures: BTreeSet<(usize, usize)>,
    pub(crate) span_bars: BTreeSet<usize>,
    /// Bars whose notes' joins (ties, glissandos) are to be checked though nothing said in them
    /// changed: the bars an ottava line made, moved or taken away runs over.
    pub(crate) over: BTreeSet<usize>,
    pub(crate) new_spans: Vec<SpanId>,
    pub(crate) moved_spans: Vec<SpanId>,
    pub(crate) lost: Vec<Lost>,
    pub(crate) event: Option<EventId>,
    pub(crate) mark: Option<MarkId>,
    pub(crate) span: Option<SpanId>,
}

impl Record {
    /// Every bar changed.
    pub(crate) fn bars(&self) -> BTreeSet<usize> {
        let mut all = self.measure_bars();
        all.extend(&self.span_bars);
        all
    }
    /// The bars whose said lines changed.
    pub(crate) fn measure_bars(&self) -> BTreeSet<usize> {
        self.measures.iter().map(|m| m.1).collect()
    }
    fn merge(&mut self, o: Record) {
        self.measures.extend(o.measures);
        self.span_bars.extend(o.span_bars);
        self.over.extend(o.over);
        self.new_spans.extend(o.new_spans);
        self.moved_spans.extend(o.moved_spans);
        self.lost.extend(o.lost);
    }
    /// Part `part`'s measure of bar `bar` to be changed: refused where it is closed.
    pub(crate) fn touch(&mut self, s: &Score, part: usize, bar: usize) -> Result<()> {
        if let Some(c) = s.closed(part, bar) {
            return Err(closed_refusal(s, bar, c.clone()));
        }
        self.measures.insert((part, bar));
        Ok(())
    }
    /// A span's end in part `part`'s measure of bar `bar`: its number is written there, so the
    /// measure is written anew; refused where it is closed.
    pub(crate) fn reach(&mut self, s: &Score, part: usize, bar: usize) -> Result<()> {
        if let Some(c) = s.closed(part, bar) {
            return Err(closed_refusal(s, bar, c.clone()));
        }
        self.span_bars.insert(bar);
        Ok(())
    }
}

/// The refusal of an edit that would write a closed measure anew, with its reason: "bar 27
/// holds a non-arpeggiate bracket, which cannot be edited yet".
pub(crate) fn closed_refusal(s: &Score, bar: usize, c: Closed) -> Refusal {
    let number = s.bars.get(bar).map_or(bar as i64, |f| f.number);
    let said = match c.why {
        Why::Gap => format!(
            "bar {number} holds a {}, which cannot be edited yet",
            c.what
        ),
        Why::Misread => format!(
            "bar {number} is not read as its file says it ({}), so it cannot be edited",
            c.what
        ),
        Why::Unreadable => format!(
            "bar {number} could not be read ({}), so it cannot be edited",
            c.what
        ),
    };
    refused(Refused::Closed(c), said).bar(number)
}

/// A refusal of an edit.
pub(crate) fn refused(kind: Refused, said: impl Into<String>) -> Refusal {
    Refusal::new(RefusalKind::Edit(kind), said)
}

/// What deriving bar `bar` inherits: the state stored at the end of the bar before, or the
/// header's.
pub(crate) fn carry_before(s: &Score, bar: usize) -> Result<Carry> {
    match bar {
        0 => Carry::new(s),
        _ => s.carries.get(bar - 1).cloned().ok_or_else(|| {
            let said = format!("no state is stored before bar {bar}");
            refused(Refused::NoSuchPlace, said)
        }),
    }
}

/// The bars an operation changed derived again (from the states stored before them, nothing
/// handed on), so the draft's onsets, lengths and what is worked out for its notes stand.
fn refresh(d: &mut Score, rec: &Record) -> Result<()> {
    let mut bars = rec.bars();
    bars.extend(&rec.over);
    for b in bars {
        if b < d.bars.len() {
            let mut carry = carry_before(d, b)?;
            derive::derive_bar(d, b, &mut carry)?;
        }
    }
    Ok(())
}

/// Who a voice is, for what the fill says of it.
fn names(s: &Score, bar: usize, vk: &VoiceKey) -> Names {
    let staff_voices: Vec<u8> = s
        .voice_keys(bar)
        .into_iter()
        .filter(|k| k.0 == vk.0 && k.1 == vk.1)
        .map(|k| k.2)
        .collect();
    let staves = s.part(&vk.0).map_or(1, |p| p.staves);
    let staff = (staves > 1).then(|| {
        let of = |c: &&(String, u8, Clef)| c.0 == vk.0 && c.1 == vk.1;
        let mut clef: Option<&Clef> = s.clefs.iter().rfind(of).map(|c| &c.2);
        for f in s.bars.iter().take(bar.saturating_add(1)) {
            clef = f.clefs.iter().rfind(of).map(|c| &c.2).or(clef);
        }
        let name = clef
            .and_then(|c| {
                crate::tables::CLEFS
                    .iter()
                    .find(|k| (k.1, k.2, k.3) == (c.sign, c.line, c.octave))
            })
            .map_or("treble", |k| k.0);
        clef_name(name).to_owned()
    });
    Names {
        voices: staff_voices.len(),
        place: staff_voices.iter().position(|&v| v == vk.2).unwrap_or(0),
        staff,
    }
}

/// A draft derived and numbered as it would be committed, and the measures (part, bar) the
/// writer gives otherwise than for the score before it.
struct Settled {
    score: Score,
    measures: Vec<(usize, usize)>,
    /// The divisions of a score with no file: one value for every measure.
    whole: i64,
    /// The given hints the draft drops.
    lost: Vec<Lost>,
}

impl Settled {
    /// The divisions part `p`'s measure of bar `b` is written into: for a score read from a
    /// file, those in force there in the file (a measure whose lengths need finer ones is
    /// written in its own, and closes stating these again); else the whole score's.
    fn divisions(&self, s: &Score, p: usize, b: usize) -> i64 {
        divisions_into(s, p, b).unwrap_or(self.whole)
    }
}

fn settle(before: &Score, draft: &Score, rec: &Record) -> Result<Settled> {
    let mut d = draft.clone();
    let bars = rec.bars();
    let mut candidates: BTreeSet<usize> = bars.clone();
    if let (Some(&lo), Some(&hi)) = (bars.first(), bars.last()) {
        candidates.extend(derive::derive_from(&mut d, lo, hi)?);
    }
    if has_source(&d) {
        let live: Vec<SpanId> = rec
            .new_spans
            .iter()
            .chain(&rec.moved_spans)
            .copied()
            .filter(|id| d.spans.get(*id).is_some())
            .collect();
        derive::number_spans_keeping(&mut d, &live, &rec.moved_spans)?;
    } else {
        derive::number_spans(&mut d)?;
    }
    // the given hints an edit drops, by the rules of section 5
    let lost = given::settle(before, &mut d);
    // a span whose number changed is written anew at both ends
    let numbers: BTreeMap<SpanId, u8> = before
        .spans
        .with_ids()
        .map(|(i, s)| (i, s.number))
        .collect();
    for (id, s) in d.spans.with_ids() {
        if numbers.get(&id).is_some_and(|&k| k != s.number) {
            for a in [Some(&s.start), s.end.as_ref()].into_iter().flatten() {
                candidates.extend(anchor_loc(&d, a).map(|l| l.bar));
            }
        }
    }
    let whole = crate::lcm(
        crate::musicxml::divisions(before),
        crate::musicxml::divisions(&d),
    );
    let mut settled = Settled {
        score: d,
        measures: Vec::new(),
        whole,
        lost,
    };
    let d = &settled.score;
    let mut measures = Vec::new();
    for &b in candidates.iter().filter(|&&b| b < d.bars.len()) {
        for p in 0..d.parts.len() {
            let k = settled.divisions(d, p, b);
            if measure_text(before, p, b, k)? != measure_text(d, p, b, k)? {
                measures.push((p, b));
            }
        }
    }
    settled.measures = measures;
    Ok(settled)
}

/// Part `p`'s measure of bar `b` as the writer gives it, in `divisions`.
fn measure_text(s: &Score, p: usize, b: usize, divisions: i64) -> Result<String> {
    let mut x = String::new();
    crate::musicxml::write_measure(&mut x, s, p, b, divisions)?;
    Ok(x)
}

#[cfg(feature = "read")]
fn has_source(s: &Score) -> bool {
    s.source().is_some()
}
#[cfg(not(feature = "read"))]
fn has_source(_: &Score) -> bool {
    false
}
/// The divisions in force where part `p`'s measure of bar `b` stands in the file read (what
/// `splice` writes it into, and `check_measure` checks it in).
#[cfg(feature = "read")]
fn divisions_into(s: &Score, p: usize, b: usize) -> Option<i64> {
    let src = s.source()?;
    Some(src.divisions_into(p, b).unwrap_or(1))
}
#[cfg(not(feature = "read"))]
fn divisions_into(_: &Score, _: usize, _: usize) -> Option<i64> {
    None
}
#[cfg(feature = "read")]
fn source_bytes(s: &Score, p: usize, b: usize) -> Option<String> {
    s.source().and_then(|x| x.measure(p, b)).map(str::to_owned)
}
#[cfg(not(feature = "read"))]
fn source_bytes(_: &Score, _: usize, _: usize) -> Option<String> {
    None
}
#[cfg(feature = "read")]
fn check_measure(s: &mut Score, p: usize, b: usize) -> std::result::Result<(), Closed> {
    crate::musicxml::splice::check_measure(s, p, b)
}
#[cfg(not(feature = "read"))]
fn check_measure(_: &mut Score, _: usize, _: usize) -> std::result::Result<(), Closed> {
    Ok(())
}

/// One operation on the draft `d`, what it changed recorded in `rec`.
fn apply(d: &mut Score, op: Op, rec: &mut Record) -> Result<()> {
    match op {
        Op::SetValue { ev, base } => notes::set_value(d, rec, ev, base),
        Op::ToggleDot { ev } => notes::toggle_dot(d, rec, ev),
        Op::Step { ev, note, by } => notes::step(d, rec, ev, note, by),
        Op::Alter { ev, note, by } => notes::alter(d, rec, ev, note, by),
        Op::Octave { ev, by } => notes::octave(d, rec, ev, by),
        Op::Insert { at, what } => notes::insert(d, rec, at, what),
        Op::Delete { ev } => notes::delete(d, rec, ev),
        Op::AddNote { ev, pitch } => notes::add_note(d, rec, ev, pitch),
        Op::RemoveNote { ev, note } => notes::remove_note(d, rec, ev, note),
        Op::Tuplet { first, last, ratio } => notes::tuplet(d, rec, first, last, ratio),
        Op::Untuplet { ev } => notes::untuplet(d, rec, ev),
        Op::ToVoice { ev, voice } => notes::to_voice(d, rec, ev, voice),
        Op::OnStaff { ev, staff } => notes::on_staff(d, rec, ev, staff),
        Op::SetGrace { ev, grace } => notes::set_grace(d, rec, ev, grace),
        Op::SetSize { ev, size } => notes::set_size(d, rec, ev, size),
        Op::Tie { ev, note, on } => joins::tie(d, rec, ev, note, on),
        Op::AddSpan { kind, from, to } => joins::add_span(d, rec, kind, from, to),
        Op::MoveEnd { span, which, to } => joins::move_end(d, rec, span, which, to),
        Op::RemoveSpan { span } => joins::remove(d, rec, span),
        Op::Mark { ev, mark, on } => words::note_mark(d, rec, ev, mark, on),
        Op::SetSyllable { ev, verse, text } => words::set_syllable(d, rec, ev, verse, text),
        Op::JoinSyllable {
            ev,
            verse,
            continues,
            extends,
        } => words::join_syllable(d, rec, ev, verse, continues, extends),
        Op::SetWords { dir, text } => words::set_words(d, rec, dir, text),
        Op::AddDirection { at, dir } => words::add_direction(d, rec, at, dir),
        Op::RemoveDirection { dir } => words::remove_direction(d, rec, dir),
        Op::ReplaceVoices { bar, staff, fmn } => replace::replace_voices(d, rec, bar, staff, &fmn),
    }
}

/// What the `.fmn` pairing would make of the draft's ties and glissandos where an operation
/// changed something: each lands on the note the pairing would land it on. One that would land
/// elsewhere (a note put between a tie and its note, a length changed under a tie into another
/// voice, an ottava line over one end of a tie) refuses the operation, unless it was so before.
fn check_joins(before: &Score, after: &Score, rec: &Record) -> Result<()> {
    let mut bars = rec.bars();
    bars.extend(&rec.over);
    let was: BTreeSet<String> = joins::misjoined(before, &bars)
        .into_iter()
        .map(|m| m.0)
        .collect();
    let now = joins::misjoined(after, &bars);
    match now.into_iter().find(|m| !was.contains(&m.0)) {
        Some((_, r)) => Err(r),
        None => Ok(()),
    }
}

/// A written value with no tuplet or share, as `.fmn` has them: a whole note to a 128th (and
/// the breve, long and maxima), with up to two dots.
pub(crate) fn plain_value(base: u32, dots: u32) -> bool {
    use crate::tables::{BREVE, LONG, MAXIMA};
    let base_ok = matches!(
        base,
        1 | 2 | 4 | 8 | 16 | 32 | 64 | 128 | BREVE | LONG | MAXIMA
    );
    base_ok && dots <= 2
}
