//! What a score sounds like: the facts about the music a player and an analysis table both
//! read, worked out here once so that they agree by construction (`docs/design/score-model.md`,
//! "One reader"). Over a derived [`Score`] (from [`crate::fmn::parse`] or
//! `crate::musicxml::read::read`: `Score::derived` and `Score::carries` filled). No XML here.
//!
//! - [`heard`]: every pitch of every note in written order, with where it stands, what it
//!   lasts, what it lasts with its ties merged, and the MIDI note it sounds.
//! - [`chain`]: a tie chain, pitch by pitch.
//! - [`bar_length`], [`bar_lengths`]: what a bar measures.
//! - [`playing_order`]: the bars as played, repeats, endings and jumps taken.
//! - [`slurred`], [`syllables`]: which notes are under a slur, and each note's syllables with
//!   their place in their word.
//!
//! # Ties, and what each form sounds like
//!
//! A tie is a span ([`SpanKind::Tie`]) from one pitch of a note to one pitch of another
//! ([`Anchor::Pitch`], each end by its key as written on its note). What sounds is what the
//! spans say; `.fmn`'s counters on the pitches ([`Pitch::tie`], [`Pitch::held`]) are not read:
//!
//! - **Onto the next note** ([`TieWay::Next`], `~`, its voice's or another voice's note that
//!   starts where the tied one ends): the note it lands on is not struck again; the first
//!   sounds on through it. Where the voice goes on with time with nothing written (`s`), the
//!   tie waits over it, and the pitch sounds through that time too.
//! - **Held over the notes that follow** ([`TieWay::Held`], `~~`): the same, and the pitch also
//!   sounds through the time between, over the other notes: its whole length runs from its
//!   onset to the end of the note it lands on, not the sum of the two notes' values.
//! - **Out of a grace note** ([`TieWay::FromGrace`]): the grace note's pitch is held into its
//!   note, which is not struck again (it still takes its syllable and its accidental as a new
//!   note, on the page). The grace note's own length is nothing; its whole length is the note's.
//! - **A grace note's tie that lands on no note** ([`Derived::dropped_ties`]: said, with no
//!   span): nothing is merged. The grace note sounds as one with no tie.
//! - **A second tie into a note** (a held tie or one into another voice that finds its pitch
//!   already tied into: said on its start, with no span; or two spans ending on one pitch): the
//!   first tie paired onto the pitch is the one it continues; the second merges nothing, and
//!   its start sounds its own length. (The MusicXML says `<tie type="start">` on it with no
//!   stop to match.)
//! - **A span that ends nowhere** (`end: None`) merges nothing.
//! - A tie into or out of a **silent** cue note ([`NoteEv::silent`]: printed, not played)
//!   merges nothing: nothing of it sounds, so the note before it is not held into it and the
//!   note after it is struck. (The file writes no tie on a silent note either.)
//!
//! Lengths are in quarters ([`Q`]), positions from the start of the note's bar. The whole length
//! of a chain runs across bar lines by the part's own bar lengths ([`bar_lengths`]), from the
//! first note's onset to the last one's end (Fermata's reader today sums the notes' lengths
//! instead, which differs where a tie waits or is held over what follows, and it pairs a tie
//! only within its voice).

use crate::model::*;
use crate::Q;
use std::collections::{BTreeMap, HashMap};

/// A grace note's kind and its place in its group.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Grace {
    /// Slashed (an acciaccatura: before the beat); else plain (an appoggiatura: on it).
    pub slashed: bool,
    /// After its note (a Nachschlag, a trill's closing notes: [`NoteEv::steal`]), not before.
    pub after: bool,
    /// Its place among the grace notes written together in its voice, from 0, and how many
    /// they are.
    pub index: u8,
    pub of: u8,
}

/// One pitch of one note as it sounds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Heard {
    pub note: EventId,
    /// Which pitch of the note: an index into its [`Kind::Pitches`].
    pub pitch: usize,
    /// The part, as an index into [`Score::parts`], and the bar, into [`Score::bars`].
    pub part: usize,
    pub bar: usize,
    /// The line it is written in: (staff, voice).
    pub voice: (u8, u8),
    /// The staff it is drawn on: its own ([`NoteEv::on_staff`], cross-staff) or its voice's.
    pub staff: u8,
    /// Where it starts in its bar, in quarters (a grace note: where its note starts, or after
    /// its note ends where it comes after).
    pub onset: Q,
    /// What it lasts alone (nothing for a grace note).
    pub len: Q,
    /// What it lasts with every tie it starts merged in: from its onset to the end of the last
    /// note of its chain (its own length where it starts no tie). See the module for each form.
    pub whole: Q,
    /// A tie lands on it, and how: it is not a new attack.
    pub tied_into: Option<TieWay>,
    /// The first pitch of its tie chain: itself where no tie lands on it.
    pub head: (EventId, usize),
    /// The MIDI note it sounds: its written pitch, moved by the ottava line over it
    /// ([`Derived::ottava`]) and by the part's transposition ([`Part::transpose`]); under a
    /// percussion clef the MIDI note of its place's drum ([`Score::drums`]), else of the pitch
    /// its place is written at.
    pub midi: i32,
    /// The pitch as written (on the note, under any ottava line).
    pub written: Pitch,
    pub grace: Option<Grace>,
    /// Under a percussion clef: a place on the staff, not a pitch.
    pub unpitched: bool,
    /// A cue note that is not played ([`NoteEv::silent`]).
    pub silent: bool,
}

/// The semitones above C of a step.
fn step_semitones(step: char) -> i32 {
    match step.to_ascii_uppercase() {
        'C' => 0,
        'D' => 2,
        'E' => 4,
        'F' => 5,
        'G' => 7,
        'A' => 9,
        'B' => 11,
        _ => 0,
    }
}

/// A pitch's MIDI note (middle C, c4, is 60).
pub fn midi_of(p: &Pitch) -> i32 {
    (p.octave as i32 + 1) * 12 + step_semitones(p.step) + p.alter as i32
}

/// The MIDI note pitch `p` of note `n` (in part `part`) sounds (see [`Heard::midi`]).
pub fn sounding_midi(score: &Score, part: usize, n: EventId, p: &Pitch) -> i32 {
    let der = score.derived.get(n);
    let sounding = score.sounding(n, p);
    if der.is_some_and(|d| d.unpitched) {
        let id = &score.parts[part].id;
        let head = score.notes[n].notehead;
        // (as the writer names its instrument: the drum of its head there, then of the place
        // whatever the head; the place as the writer writes it, where it sounds)
        let at = |h: Option<&'static str>| {
            score
                .drums
                .iter()
                .find(|d| &d.0 == id && d.1 == (sounding.step, sounding.octave, h))
        };
        if let Some(d) = head.and_then(|h| at(Some(h))).or_else(|| at(None)) {
            return d.2 as i32;
        }
        return midi_of(&sounding);
    }
    let transpose = score.parts[part].transpose.map_or(0, |t| t.1);
    midi_of(&sounding) + transpose
}

/// The pitch of note `n` whose key as written is `key`, as its index.
fn pitch_index(score: &Score, n: EventId, key: PitchKey) -> Option<usize> {
    match &score.notes.get(n)?.kind {
        Kind::Pitches(ps) => ps.iter().position(|p| p.key() == key),
        _ => None,
    }
}

/// The ties as links between pitches: where each pitch's tie lands, and how a tie lands on it.
/// Of two spans out of one pitch, or into one, the first paired is the one.
#[derive(Default)]
struct Ties {
    out: HashMap<(EventId, usize), (EventId, usize)>,
    into: HashMap<(EventId, usize), TieWay>,
    /// Where the tie into a pitch comes from.
    back: HashMap<(EventId, usize), (EventId, usize)>,
}

impl Ties {
    fn of(score: &Score) -> Ties {
        let mut t = Ties::default();
        for s in score.spans.iter() {
            let SpanKind::Tie(way) = s.kind else { continue };
            let (Anchor::Pitch(a, ka), Some(Anchor::Pitch(b, kb))) = (&s.start, &s.end) else {
                continue;
            };
            let (Some(i), Some(j)) = (pitch_index(score, *a, *ka), pitch_index(score, *b, *kb))
            else {
                continue;
            };
            let (from, to) = ((*a, i), (*b, j));
            let silent = |n: EventId| score.notes[n].silent;
            if silent(*a)
                || silent(*b)
                || from == to
                || t.out.contains_key(&from)
                || t.into.contains_key(&to)
            {
                continue;
            }
            t.out.insert(from, to);
            t.into.insert(to, way);
            t.back.insert(to, from);
        }
        t
    }
    /// The chain from a pitch on: it, then each pitch its ties land on.
    fn chain(&self, from: (EventId, usize)) -> Vec<(EventId, usize)> {
        let mut out = vec![from];
        while let Some(&next) = self.out.get(out.last().expect("one at least")) {
            if out.contains(&next) {
                break;
            }
            out.push(next);
        }
        out
    }
}

/// The tie chain from pitch `pitch` of note `note` on: that pitch, then each pitch its ties
/// land on, in order (the pitch alone where it starts no tie). See the module for what each form
/// of tie does.
pub fn chain(score: &Score, note: EventId, pitch: usize) -> Vec<(EventId, usize)> {
    Ties::of(score).chain((note, pitch))
}

/// The times in force in bar `bi` for a part's staff, as far as the bar is derived.
fn time_in(score: &Score, bi: usize, part: &str, staff: u8) -> Option<Time> {
    match score.carries.get(bi) {
        Some(c) => Some(*c.time.of(part, staff)),
        None => score.time,
    }
}

/// How far part `pi`'s voices reach in bar `bi`: the latest end of any note, rest or time
/// passed with nothing written (a grace note takes none).
fn reach(score: &Score, pi: usize, bi: usize) -> Q {
    let mut far = Q::ZERO;
    for (_, items) in score.parts[pi].voices_placed(bi) {
        for it in items {
            if let Item::Note(n) = it {
                let ev = &score.notes[*n];
                if ev.grace.is_none() {
                    let end = ev.onset + ev.dur;
                    if far.lt(end) {
                        far = end;
                    }
                }
            }
        }
    }
    far
}

/// What bar `bi` of part `pi` measures: as far as its voices reach, or where they reach
/// nowhere, the length of its first staff's time.
fn part_bar_length(score: &Score, pi: usize, bi: usize) -> Q {
    let far = reach(score, pi, bi);
    if far != Q::ZERO {
        return far;
    }
    time_in(score, bi, &score.parts[pi].id, 1).map_or(Q::ZERO, |t| t.length())
}

/// What bar `bi` measures, as the player's `Bar.quarters` has it: as far as the first part's
/// voices reach in it (whatever the time says: a pickup, a short bar, a cadenza), or where they
/// reach nowhere, the length of its time. (Fermata's structure reader measures the first part.)
pub fn bar_length(score: &Score, bar: usize) -> Q {
    if score.parts.is_empty() {
        return Q::ZERO;
    }
    part_bar_length(score, 0, bar)
}

/// What each bar of part `part` measures, in its own quarters ([`bar_length`] for that part):
/// for a part whose time is its own (a piano in 6/8 under a voice in 2/4).
pub fn bar_lengths(score: &Score, part: usize) -> Vec<Q> {
    (0..score.bars.len())
        .map(|bi| part_bar_length(score, part, bi))
        .collect()
}

/// Every pitch of every note as it sounds, in written order: by part, bar, line (staff, voice),
/// the line's order, then the note's pitches as written. Rests and time with nothing written
/// are not in it; grace and silent notes are, marked.
pub fn heard(score: &Score) -> Vec<Heard> {
    let ties = Ties::of(score);
    let mut out: Vec<Heard> = Vec::new();
    // where each part's bars start, from its start
    let starts: Vec<Vec<Q>> = (0..score.parts.len())
        .map(|pi| {
            let mut at = Q::ZERO;
            bar_lengths(score, pi)
                .into_iter()
                .map(|l| {
                    let s = at;
                    at = at + l;
                    s
                })
                .collect()
        })
        .collect();
    for (pi, part) in score.parts.iter().enumerate() {
        for bi in 0..score.bars.len() {
            for (vk, items) in part.voices_placed(bi) {
                let notes: Vec<EventId> = items
                    .iter()
                    .filter_map(|it| match it {
                        Item::Note(n) => Some(*n),
                        Item::Dir(_) => None,
                    })
                    .collect();
                let graces = grace_groups(score, &notes);
                for (i, &n) in notes.iter().enumerate() {
                    let ev = &score.notes[n];
                    let Kind::Pitches(ps) = &ev.kind else {
                        continue;
                    };
                    let der = score.derived.get(n);
                    let len = if ev.grace.is_some() { Q::ZERO } else { ev.dur };
                    for (k, p) in ps.iter().enumerate() {
                        out.push(Heard {
                            note: n,
                            pitch: k,
                            part: pi,
                            bar: bi,
                            voice: (vk.1, vk.2),
                            staff: ev.on_staff.unwrap_or(vk.1),
                            onset: ev.onset,
                            len,
                            whole: len,
                            tied_into: ties.into.get(&(n, k)).copied(),
                            head: (n, k),
                            midi: sounding_midi(score, pi, n, p),
                            written: *p,
                            grace: graces[i],
                            unpitched: der.is_some_and(|d| d.unpitched),
                            silent: ev.silent,
                        });
                    }
                }
            }
        }
    }
    // each pitch's place in the list, its start and its end from its part's start
    let at: HashMap<(EventId, usize), usize> = out
        .iter()
        .enumerate()
        .map(|(i, h)| ((h.note, h.pitch), i))
        .collect();
    let start = |h: &Heard| starts[h.part][h.bar] + h.onset;
    for i in 0..out.len() {
        let me = (out[i].note, out[i].pitch);
        let links = ties.chain(me);
        if links.len() > 1 {
            let from = start(&out[i]);
            let mut whole = out[i].len;
            for l in &links[1..] {
                let Some(&j) = at.get(l) else { break };
                let end = start(&out[j]) + out[j].len;
                let span = end + Q::new(-from.n(), from.d());
                if whole.lt(span) {
                    whole = span;
                }
            }
            out[i].whole = whole;
        }
        if out[i].tied_into.is_some() {
            // the head: back along the ties into it
            let mut head = me;
            let mut seen = vec![me];
            while let Some(&from) = ties.back.get(&head) {
                if seen.contains(&from) {
                    break;
                }
                seen.push(from);
                head = from;
            }
            out[i].head = head;
        }
    }
    out
}

/// The grace notes of a line's notes, each with its place in its group: the grace notes
/// written one after another, before their note or after it.
fn grace_groups(score: &Score, notes: &[EventId]) -> Vec<Option<Grace>> {
    let mut out: Vec<Option<Grace>> = vec![None; notes.len()];
    let mut i = 0;
    while i < notes.len() {
        let ev = &score.notes[notes[i]];
        let Some(slashed) = ev.grace else {
            i += 1;
            continue;
        };
        let after = ev.steal > 0;
        let mut j = i;
        while j < notes.len()
            && score.notes[notes[j]].grace.is_some()
            && (score.notes[notes[j]].steal > 0) == after
        {
            j += 1;
        }
        let of = (j - i).min(u8::MAX as usize) as u8;
        for (k, slot) in out[i..j].iter_mut().enumerate() {
            let slashed = score.notes[notes[i + k]].grace.unwrap_or(slashed);
            *slot = Some(Grace {
                slashed,
                after,
                index: k.min(u8::MAX as usize) as u8,
                of,
            });
        }
        i = j;
    }
    out
}

/// A note's place under the slurs: under one (from its first note to its last, both counted),
/// the first note of one, the last of one.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Slurred {
    pub starts: bool,
    pub ends: bool,
}

/// The notes under a slur, each with whether a slur starts or ends on it: from a slur's first
/// note along its line (its part, staff and voice), bar after bar, to its last note (in that
/// line, or where the slur ends in another, to that note's place in time, and that note).
/// Grace notes in the line are under it too.
pub fn slurred(score: &Score) -> BTreeMap<EventId, Slurred> {
    // where each note is: (bar, its line's key, its place in the line)
    let mut place: HashMap<EventId, (usize, VoiceKey, usize)> = HashMap::new();
    for bi in 0..score.bars.len() {
        for (vk, items) in score.voices_placed(bi) {
            let mut k = 0;
            for it in items {
                if let Item::Note(n) = it {
                    place.insert(*n, (bi, vk.clone(), k));
                    k += 1;
                }
            }
        }
    }
    let line = |bi: usize, vk: &VoiceKey| -> Vec<EventId> {
        score
            .voice_placed(bi, vk)
            .map(|items| {
                items
                    .iter()
                    .filter_map(|it| match it {
                        Item::Note(n) => Some(*n),
                        Item::Dir(_) => None,
                    })
                    .collect()
            })
            .unwrap_or_default()
    };
    let mut out: BTreeMap<EventId, Slurred> = BTreeMap::new();
    for s in score.spans.iter().filter(|s| s.kind == SpanKind::Slur) {
        let (Some(a), Some(b)) = (s.start.note(), s.end.as_ref().and_then(Anchor::note)) else {
            continue;
        };
        let (Some((ba, va, ka)), Some((bb, vb, kb))) = (place.get(&a), place.get(&b)) else {
            continue;
        };
        out.entry(a).or_default().starts = true;
        out.entry(b).or_default().ends = true;
        let b_onset = score.notes[b].onset;
        'bars: for bi in *ba..=*bb {
            let notes = line(bi, va);
            let from = if bi == *ba { *ka } else { 0 };
            for (k, &n) in notes.iter().enumerate().skip(from) {
                if va == vb && bi == *bb && k > *kb {
                    break 'bars;
                }
                if va != vb && bi == *bb && b_onset.lt(score.notes[n].onset) {
                    break 'bars;
                }
                out.entry(n).or_default();
            }
        }
    }
    out
}

/// One verse's syllable on a note, with its place in its word.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sung<'a> {
    pub verse: u32,
    pub text: &'a str,
    /// MusicXML's `single`, `begin`, `middle` or `end` ([`Derived::syllabic`]).
    pub syllabic: &'static str,
    /// Held over the notes that follow (an extender line).
    pub extend: bool,
}

/// The syllables note `n` sings, by verse.
pub fn syllables(score: &Score, n: EventId) -> Vec<Sung<'_>> {
    let Some(ev) = score.notes.get(n) else {
        return Vec::new();
    };
    let der = score.derived.get(n);
    ev.lyrics
        .iter()
        .map(|(verse, syl)| Sung {
            verse: *verse,
            text: &syl.text,
            syllabic: der
                .and_then(|d| d.syllabic.get(verse).copied())
                .unwrap_or("single"),
            extend: syl.extend,
        })
        .collect()
}

/// A bar and the marks that decide where the music goes after it, as the playing order reads
/// them (Fermata's `fm_model::Bar`, cut to these).
#[derive(Debug, Clone, Default)]
struct Bar {
    repeat_forward: bool,
    repeat_backward: Option<u32>,
    ending: Option<Vec<u32>>,
    ending_last_bar: bool,
    segno: bool,
    coda: bool,
    to_coda: bool,
    fine: bool,
    da_capo: bool,
    dal_segno: bool,
}

/// "1", "1, 2", "1-3": an ending's numbers.
fn ending_numbers(s: &str) -> Option<Vec<u32>> {
    let mut out = Vec::new();
    for p in s.split([',', ' ']).map(|p| p.trim().trim_end_matches('.')) {
        if p.is_empty() {
            continue;
        }
        if let Some((a, b)) = p.split_once('-') {
            let (a, b): (u32, u32) = (a.trim().parse().ok()?, b.trim().parse().ok()?);
            out.extend(a..=b);
        } else {
            out.push(p.parse().ok()?);
        }
    }
    (!out.is_empty()).then_some(out)
}

/// A jump said only in words, as a player reads one with no `<sound>` for it: "Fine", "D.C.",
/// "Da capo", "D.S.", "Dal segno", "To Coda".
fn jump_words(bar: &mut Bar, text: &str) {
    let t = text.trim().to_lowercase();
    if t == "fine" {
        bar.fine = true;
    } else if t.starts_with("d.c.") || t.starts_with("da capo") {
        bar.da_capo = true;
    } else if t.starts_with("d.s.") || t.starts_with("dal segno") {
        bar.dal_segno = true;
    } else if t.starts_with("to coda") {
        bar.to_coda = true;
    }
}

/// The bars with their repeats, endings and jumps: from the frames, and from the words of the
/// first part (as a player reads a file, which takes its bars from its first part).
fn bars_of(score: &Score) -> Vec<Bar> {
    let n = score.bars.len();
    let mut bars: Vec<Bar> = Vec::with_capacity(n);
    for (bi, f) in score.bars.iter().enumerate() {
        let mut bar = Bar {
            repeat_forward: f.left == Some("repeat-start"),
            ..Bar::default()
        };
        if let Some(numbers) = f.ending.as_deref().and_then(ending_numbers) {
            // (the last bar of the ending: the next is in no ending or another)
            bar.ending_last_bar = score.bars.get(bi + 1).is_none_or(|b| b.ending != f.ending);
            bar.ending = Some(numbers);
        }
        if matches!(f.right, Some(r) if r != "final" && r != "double") {
            // a repeat closing an ending of several passes ("1, 2") is taken that many times
            let last = bar.ending.as_ref().and_then(|e| e.iter().copied().max());
            bar.repeat_backward = Some(last.filter(|&l| l >= 2).map_or(2, |l| l + 1));
        }
        for j in &f.jumps {
            match j {
                Jump::Segno => bar.segno = true,
                Jump::Coda => bar.coda = true,
                Jump::ToCoda => bar.to_coda = true,
                Jump::Fine => bar.fine = true,
                Jump::DalSegno(_) => bar.dal_segno = true,
                Jump::DaCapo(_) => bar.da_capo = true,
            }
        }
        if let Some(first) = score.parts.first() {
            for (_, items) in first.voices_placed(bi) {
                for it in items {
                    match it {
                        Item::Dir(DirEv {
                            kind: DirKind::Words { text, .. } | DirKind::Tempo(text, _),
                            ..
                        }) => jump_words(&mut bar, text),
                        Item::Dir(_) | Item::Note(_) => {}
                    }
                }
            }
        }
        bars.push(bar);
    }
    bars
}

struct EndingRange {
    start: usize,
    end: usize,
    last_in_group: bool,
}

fn ending_ranges(bars: &[Bar]) -> (Vec<EndingRange>, Vec<Option<usize>>) {
    let n = bars.len();
    let mut ranges: Vec<EndingRange> = Vec::new();
    let mut i = 0;
    while i < n {
        if bars[i].ending.is_some() {
            let start = i;
            let numbers = &bars[i].ending;
            while i + 1 < n && !bars[i].ending_last_bar && bars[i + 1].ending == *numbers {
                i += 1;
            }
            ranges.push(EndingRange {
                start,
                end: i,
                last_in_group: true,
            });
        }
        i += 1;
    }
    for k in 1..ranges.len() {
        if ranges[k].start == ranges[k - 1].end + 1 {
            ranges[k - 1].last_in_group = false;
        }
    }
    let mut range_of = vec![None; n];
    for (r, range) in ranges.iter().enumerate() {
        for slot in &mut range_of[range.start..=range.end] {
            *slot = Some(r);
        }
    }
    (ranges, range_of)
}

/// The bars (indexes into [`Score::bars`]) in the order they are played, from the repeats,
/// endings and jumps (Fermata's `fm_model::expand`, as its player has it, which `readback`'s
/// `expand.rs` was taken from):
///
/// - A backward repeat with no forward repeat before it goes back to the start, or to the bar
///   after the last repeat section; it is taken once more than the last number of an ending
///   it closes that is 2 or more, else twice.
/// - An ending is chosen by the pass.
/// - After a D.C. or D.S., repeats are not taken again and the last ending of each bracket
///   group is played, up to the coda: the coda is music not played before, and its repeats and
///   endings are taken.
/// - "To Coda" and "Fine" apply only after a D.C. or D.S.
///
/// The jumps are the frames' ([`BarFrame::jumps`]), and as a player reads a file, the first
/// part's words that say one ("Fine", "D.C. ...", "D.S. ...", "To Coda"). An error where a D.S.
/// has no segno or the order does not end.
pub fn playing_order(score: &Score) -> Result<Vec<usize>, String> {
    let bars = bars_of(score);
    let n = bars.len();
    let (ranges, range_of) = ending_ranges(&bars);
    let segno = bars.iter().position(|b| b.segno);
    let coda = bars.iter().position(|b| b.coda);
    let limit = n.saturating_mul(16).max(64);

    let mut out = Vec::with_capacity(n);
    let mut i = 0usize;
    let mut section_start = 0usize;
    let mut pass = 1u32;
    let mut jumped = false;
    // repeats passed by after a D.C. or D.S. (not in the coda)
    let mut skip_repeats = false;

    while i < n {
        if out.len() > limit {
            return Err(format!(
                "the bars did not end (more than {limit} played): check the repeats and jumps"
            ));
        }
        let bar = &bars[i];

        if bar.repeat_forward && i != section_start {
            section_start = i;
            pass = 1;
        }

        if let (Some(r), Some(numbers)) = (range_of[i], bar.ending.as_ref()) {
            let play = if skip_repeats {
                ranges[r].last_in_group
            } else {
                numbers.contains(&pass)
            };
            if !play {
                i = ranges[r].end + 1;
                continue;
            }
        }

        out.push(i);

        if jumped && bar.fine {
            break;
        }
        if jumped && bar.to_coda {
            if let Some(c) = coda.filter(|&c| c > i) {
                i = c;
                skip_repeats = false;
                section_start = c;
                pass = 1;
                continue;
            }
        }

        if let Some(times) = bar.repeat_backward {
            if !skip_repeats && pass < times.max(2) {
                pass += 1;
                i = section_start;
                continue;
            }
            pass = 1;
            section_start = i + 1;
        } else if let Some(r) = range_of[i] {
            // leaving a bracket group's last ending: the next backward repeat counts afresh
            if ranges[r].end == i && ranges[r].last_in_group {
                pass = 1;
                section_start = i + 1;
            }
        }

        if !jumped && bar.da_capo {
            jumped = true;
            skip_repeats = true;
            i = 0;
            section_start = 0;
            pass = 1;
            continue;
        }
        if !jumped && bar.dal_segno {
            let target = segno.ok_or(format!("D.S. in bar {i} but the score has no segno"))?;
            jumped = true;
            skip_repeats = true;
            i = target;
            section_start = target;
            pass = 1;
            continue;
        }

        i += 1;
    }

    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fmn;

    const HEAD: &str = "part P \"Piano\" piano\n\nkey 0 major\ntime 2/4\nclef P treble\n\n";

    fn score(text: &str) -> Score {
        fmn::parse(text).expect("compiles").0
    }

    #[test]
    fn a_tie_merges_across_the_bar_line_and_the_next_is_no_new_attack() {
        let s = score(&format!(
            "{HEAD}bar 1\nP: c4/4 e4/4~\n\nbar 2\nP: e4/4 g4/4\n"
        ));
        let h = heard(&s);
        let row: Vec<(usize, i32, Q, Q, bool)> = h
            .iter()
            .map(|h| (h.bar, h.midi, h.onset, h.whole, h.tied_into.is_some()))
            .collect();
        let q = |n| Q::new(n, 1);
        assert_eq!(
            row,
            [
                (0, 60, q(0), q(1), false),
                (0, 64, q(1), q(2), false),
                (1, 64, q(0), q(1), true),
                (1, 67, q(1), q(1), false),
            ]
        );
        assert_eq!(h[2].head, (h[1].note, 0));
        assert_eq!(chain(&s, h[1].note, 0), [(h[1].note, 0), (h[2].note, 0)]);
    }

    fn q(n: i64, d: i64) -> Q {
        Q::new(n, d)
    }

    #[test]
    fn a_held_tie_sounds_through_the_notes_between() {
        let s = score(&format!("{HEAD}bar 1\nP: c4/8~~ e4/8 g4/8 c4/8\n"));
        let h = heard(&s);
        assert_eq!((h[0].whole, h[3].tied_into), (q(2, 1), Some(TieWay::Held)));
        assert_eq!(h[3].head, (h[0].note, 0));
    }

    #[test]
    fn a_grace_notes_tie_holds_it_into_its_note() {
        let s = score(&format!(
            "{HEAD}bar 1\nP: g:c5/8~ c5/4 gs:d5/16 gs:e5/16 f5/4\n"
        ));
        let h = heard(&s);
        let g = |h: &Heard| h.grace.map(|g| (g.slashed, g.index, g.of));
        assert_eq!(
            (h[0].len, h[0].whole, g(&h[0])),
            (Q::ZERO, q(1, 1), Some((false, 0, 1)))
        );
        assert_eq!(h[1].tied_into, Some(TieWay::FromGrace));
        assert_eq!(
            (g(&h[2]), g(&h[3]), g(&h[4])),
            (Some((true, 0, 2)), Some((true, 1, 2)), None)
        );
    }

    #[test]
    fn a_note_sounds_with_its_parts_transposition_and_its_ottava() {
        let text = "part C \"Clarinet\" in=bf3\npart P \"Piano\" piano\n\nkey 0 major\ntime 2/4\nclef C treble\nclef P treble\n\nbar 1\nC: d5/2\nP: \\8va c5/4 \\loco c5/4\n";
        let h = heard(&score(text));
        let midi: Vec<i32> = h.iter().map(|h| h.midi).collect();
        assert_eq!(midi, [72, 84, 72]);
        assert_eq!(h[1].written.octave, 5);
    }

    #[test]
    fn a_drum_sounds_its_places_midi_note() {
        let text = "part D \"Drums\" drums\n\ntime 2/4\nkey 0 major\ndrum D f4 36 \"Bass Drum\"\ndrum D c5 38 \"Snare\"\ndrum D g5:x 42 \"Hi-hat\"\n\nbar 1\nD: f4/8 g5/8-head:x c5/8-head:diamond c5/8\n";
        let h = heard(&score(text));
        let midi: Vec<(i32, bool)> = h.iter().map(|h| (h.midi, h.unpitched)).collect();
        assert_eq!(midi, [(36, true), (42, true), (38, true), (38, true)]);
    }

    #[test]
    fn a_pickup_measures_what_its_voices_reach() {
        let s = score(&format!(
            "{HEAD}bar 0 pickup\nP: c4/8\n\nbar 1\nP: c4/2\n\nbar 2\nP: R\n"
        ));
        assert_eq!(bar_lengths(&s, 0), [q(1, 2), q(2, 1), q(2, 1)]);
        assert_eq!(bar_length(&s, 0), q(1, 2));
    }

    #[test]
    fn slurs_cover_their_notes_and_syllables_know_their_place() {
        let text = "part V \"Voice\" voice\n\nkey 0 major\ntime 2/4\nclef V treble\n\nbar 1\nV: c4/8( d4/8 e4/8) f4/8\nV lyrics: Hal- le- lu- jah\n";
        let s = score(text);
        let h = heard(&s);
        let sl = slurred(&s);
        let under: Vec<Option<Slurred>> = h.iter().map(|h| sl.get(&h.note).copied()).collect();
        let at = |starts, ends| Some(Slurred { starts, ends });
        assert_eq!(
            under,
            [at(true, false), at(false, false), at(false, true), None]
        );
        let words: Vec<(&str, &str)> = h
            .iter()
            .flat_map(|h| syllables(&s, h.note))
            .map(|w| (w.text, w.syllabic))
            .collect();
        assert_eq!(
            words,
            [
                ("Hal", "begin"),
                ("le", "middle"),
                ("lu", "middle"),
                ("jah", "end")
            ]
        );
    }

    /// A two-four score of rests, each bar with what it says.
    fn bars(said: &[&str]) -> Score {
        let mut t = String::from(HEAD);
        for (i, s) in said.iter().enumerate() {
            t.push_str(&format!("bar {}\n{s}\nP: R\n\n", i + 1));
        }
        score(&t)
    }

    #[test]
    fn a_repeat_plays_its_first_ending_then_its_second() {
        let s = bars(&[
            "",
            "barline repeat-start",
            "ending 1\nbarline repeat-end",
            "ending 2",
            "",
        ]);
        assert_eq!(playing_order(&s).unwrap(), [0, 1, 2, 1, 3, 4]);
        // a repeat closing an ending of two passes goes back after each, then on to the third
        let s = bars(&["ending 1,2\nbarline repeat-end", "ending 3"]);
        assert_eq!(playing_order(&s).unwrap(), [0, 0, 1]);
    }

    #[test]
    fn a_ds_al_coda_goes_to_the_segno_then_the_coda() {
        let s = bars(&[
            "",
            "jump segno",
            "jump to-coda",
            "jump ds-al-coda",
            "jump coda",
        ]);
        assert_eq!(playing_order(&s).unwrap(), [0, 1, 2, 3, 1, 2, 4]);
        assert!(playing_order(&bars(&["", "jump ds"])).is_err());
    }
}
