//! What a score sounds like: the facts about the music a player and an analysis table both
//! read, worked out here once so that they agree by construction (`docs/design/score-model.md`,
//! "One reader"). Over a derived [`Score`] (from [`crate::fmn::parse`] or
//! `crate::musicxml::read::read`: `Score::derived` and `Score::carries` filled). No XML here.
//!
//! - [`heard`]: every pitch of every note in written order, with where it stands, what it
//!   lasts, what it lasts with its ties merged, and the MIDI note it sounds.
//! - [`chain`]: a tie chain, pitch by pitch.
//! - [`bar_length`], [`bar_lengths`], [`local_times`]: what a bar measures, the score's and a
//!   part's own.
//! - [`playing_order`], [`repeat_times`], [`unsaid_repeat_times`]: the bars as played, repeats,
//!   endings and jumps taken.
//! - [`slurred`], [`file_voice`], [`syllables`]: which notes are under a slur (along their
//!   file's voice, whatever staff it is on), and each note's syllables with their place in
//!   their word.
//! - [`loudness_marks`], [`loudness_at`]: the loudness each dynamic and each loudness alone
//!   sets, and the loudness in force at a place.
//!
//! # Loudness
//!
//! A loudness is a percent of a forte's (MusicXML's `<sound dynamics>`, 100 being MIDI velocity
//! 90). A printed dynamic sets the loudness said beside it (`\mf:72`, [`Score::loudness`]),
//! else its own ([`Loudness::of_dynamic`]: `p` 54.44, `f` 106.67, ...); a dynamic with none of
//! its own and none said (words: `\dyn:dolce`) sets nothing. A loudness alone (`\loud:72`,
//! [`DirKind::Loudness`]) sets its own. Each holds in its part from where it stands, in
//! written order (bar, then time; marks at one time in their lines' order), until the part's
//! next one, whatever staff or voice either is written in: a loudness is its part's, as
//! MusicXML's `<sound dynamics>` is (a dynamic between a piano's staves is both hands'), and
//! no part's sets another's. Before a part's first, none is in force (the player's own
//! default). A hairpin is not a loudness here: what it reaches is the next mark's.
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
//! - A tie into or out of a **silent** cue pitch ([`silent()`]: printed, not played) merges
//!   nothing: nothing of it sounds, so the note before it is not held into it and the note
//!   after it is struck. (The file writes no tie on a silent pitch either.) A played pitch of a
//!   chord whose note is a cue ([`PitchDrawn::silent`]) sounds, and its tie with it.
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
    /// A cue pitch that is not played ([`silent()`]).
    pub silent: bool,
}

/// Whether pitch `pitch` of note `n` is printed and not played: a cue note's
/// ([`NoteEv::silent`]), unless the pitch says otherwise ([`PitchDrawn::silent`]: a chord's pitch
/// drawn apart, `<c4 e4-cue:silent>` or `-cue:played`).
pub fn silent(score: &Score, n: EventId, pitch: usize) -> bool {
    let Some(ev) = score.notes.get(n) else {
        return false;
    };
    match &ev.kind {
        Kind::Pitches(ps) => ps
            .get(pitch)
            .and_then(|p| p.drawn.silent)
            .unwrap_or(ev.silent),
        _ => ev.silent,
    }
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
            if silent(score, *a, i)
                || silent(score, *b, j)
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

/// The selected successor of each tied pitch, using the same pairing as [heard].
pub fn tie_successors(score: &Score) -> HashMap<(EventId, usize), (EventId, usize)> {
    Ties::of(score).out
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

/// Whether bar `bi`'s staves are in times of different lengths at once: a part or a staff in a
/// time of its own (`docs/local-time-signatures.md`). A staff under no time is not counted.
pub fn local_times(score: &Score, bi: usize) -> bool {
    let mut lengths = score
        .parts
        .iter()
        .flat_map(|p| (1..=p.staves.max(1)).map(move |st| time_in(score, bi, &p.id, st)))
        .flatten()
        .filter(|t| !t.unmeasured())
        .map(|t| t.length());
    let first = lengths.next();
    lengths.any(|l| Some(l) != first)
}

/// What bar `bi` measures, as the player's `Bar.quarters` has it: the score's bar. That is as
/// far as the first part's voices reach in it (whatever the time says: a pickup, a short bar, a
/// cadenza), or where they reach nowhere, the length of its time.
///
/// In a bar of local times ([`local_times`]) the bar lasts as the score's time, not a part's
/// own: as far as the first part in the score's time reaches (or that time's length, where no
/// part is in it). A part in a time of its own keeps its notes where they are read, from the
/// bar's start (`docs/design/score-model.md`, "The stretched rests"): its own bar may end before
/// the score's or after it ([`bar_lengths`]).
pub fn bar_length(score: &Score, bar: usize) -> Q {
    if score.parts.is_empty() {
        return Q::ZERO;
    }
    let theirs = score
        .carries
        .get(bar)
        .map(|c| c.time.score)
        .filter(|t| !t.unmeasured() && local_times(score, bar));
    if let Some(t) = theirs {
        let length = |pi: usize| time_in(score, bar, &score.parts[pi].id, 1).map(|t| t.length());
        return match (0..score.parts.len()).find(|&pi| length(pi) == Some(t.length())) {
            Some(pi) => part_bar_length(score, pi, bar),
            None => t.length(),
        };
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
                            silent: p.drawn.silent.unwrap_or(ev.silent),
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

/// The voice a line of a part's measure is in the file it was read from: its notes' `<voice>`
/// ([`Given::voice`]), else the writer's `(staff - 1) * 4 + voice`; none for a line that writes
/// nothing (deriving's rest for a staff with no line, [`Measure::implied`], or only time with
/// nothing written, [`Kind::Space`]). A voice may change staff from
/// one bar to the next (a line (1, 1), then (2, 1)): its notes are still one voice's.
pub fn file_voice(score: &Score, part: usize, bar: usize, line: (u8, u8)) -> Option<String> {
    let m = score.parts.get(part)?.measures.get(bar)?;
    let written: Vec<EventId> = m
        .voices
        .get(&line)?
        .iter()
        .filter_map(|it| match it {
            Item::Note(n) if score.notes[*n].kind != Kind::Space => Some(*n),
            _ => None,
        })
        .collect();
    if written.is_empty() {
        return None;
    }
    let given = written
        .iter()
        .find_map(|n| score.given.get(n).and_then(|g| g.voice.as_deref()));
    Some(match given {
        Some(v) => v.trim().to_owned(),
        None => ((line.0 as u32).saturating_sub(1) * 4 + line.1 as u32).to_string(),
    })
}

/// The notes under a slur, each with whether a slur starts or ends on it: from a slur's first
/// note along its voice, bar after bar, to its last note (in that voice, or where the slur ends
/// in another, to that note's place in time, and that note). The voice is its part's and its
/// file's ([`file_voice`]), whichever staff it is written on in a bar: in a bar where no line
/// of the part is in it (it writes nothing there, or only time with nothing written), none of
/// the bar's notes, whatever line they are in. Grace notes in the voice are under it too.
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
    let part_of: HashMap<&str, usize> = score
        .parts
        .iter()
        .enumerate()
        .map(|(i, p)| (p.id.as_str(), i))
        .collect();
    let voice_of = |bi: usize, vk: &VoiceKey| {
        file_voice(score, *part_of.get(vk.0.as_str())?, bi, (vk.1, vk.2))
    };
    // the line of the part that is in voice `fv` in bar `bi` (none where no line is), or
    // where the voice is not known, `vk`
    let follow = |bi: usize, vk: &VoiceKey, fv: &Option<String>| -> Option<VoiceKey> {
        let Some(fv) = fv else {
            return Some(vk.clone());
        };
        let &pi = part_of.get(vk.0.as_str())?;
        score.parts[pi].measures[bi]
            .voices
            .keys()
            .find(|&&line| file_voice(score, pi, bi, line).as_ref() == Some(fv))
            .map(|&(st, v)| (vk.0.clone(), st, v))
    };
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
        let fv = voice_of(*ba, va);
        // the slur ends in its own voice
        let same = va.0 == vb.0 && fv.is_some() && voice_of(*bb, vb) == fv;
        let b_onset = score.notes[b].onset;
        'bars: for bi in *ba..=*bb {
            let here = if bi == *ba {
                va.clone()
            } else if same && bi == *bb {
                vb.clone()
            } else {
                // (the voice writes nothing in the bar: nothing of it is under the slur)
                let Some(here) = follow(bi, va, &fv) else {
                    continue;
                };
                here
            };
            let notes = line(bi, &here);
            let from = if bi == *ba { *ka } else { 0 };
            let ends_here = bi == *bb && here == *vb;
            for (k, &n) in notes.iter().enumerate().skip(from) {
                if ends_here && k > *kb {
                    break 'bars;
                }
                if !ends_here && bi == *bb && b_onset.lt(score.notes[n].onset) {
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

/// A mark that sets a loudness ([`loudness_marks`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoudnessMark {
    pub mark: MarkId,
    /// The part, as an index into [`Score::parts`], and the bar, into [`Score::bars`].
    pub part: usize,
    pub bar: usize,
    /// The line it is written in: (staff, voice). It holds in the whole part, on every staff.
    pub voice: (u8, u8),
    /// Where it stands in its bar.
    pub at: Q,
    pub loudness: Loudness,
    /// Said in the score (`\mf:72`, `\loud:72`), not its dynamic's own.
    pub said: bool,
    /// The printed dynamic (`mf`, `più f`), where one is: none for a loudness alone.
    pub dynamic: Option<String>,
}

/// Every mark that sets a loudness, by part, then bar, then time (in its lines' order at one
/// time): each dynamic with its loudness, said or its own, and each loudness alone. A dynamic
/// with no loudness (said or its own) is not one.
pub fn loudness_marks(score: &Score) -> Vec<LoudnessMark> {
    let mut out = Vec::new();
    for (pi, part) in score.parts.iter().enumerate() {
        let mut here = Vec::new();
        for (bi, m) in part.measures.iter().enumerate() {
            for (&voice, items) in &m.voices {
                for it in items {
                    let Item::Dir(d) = it else { continue };
                    let said = score.loudness.get(&d.id).copied();
                    let (loudness, dynamic) = match &d.kind {
                        DirKind::Dynamic(name) => (
                            said.or_else(|| Loudness::of_dynamic(name)),
                            Some(name.clone()),
                        ),
                        DirKind::Loudness(l) => (Some(*l), None),
                        _ => continue,
                    };
                    let Some(loudness) = loudness else { continue };
                    here.push(LoudnessMark {
                        mark: d.id,
                        part: pi,
                        bar: bi,
                        voice,
                        at: d.at,
                        loudness,
                        said: said.is_some() || dynamic.is_none(),
                        dynamic,
                    });
                }
            }
        }
        crate::sort_stable(&mut here, |a, b| a.bar.cmp(&b.bar).then(q_cmp(a.at, b.at)));
        out.extend(here);
    }
    out
}

/// The loudness in force in part `part` at time `at` of bar `bar`: that of the part's last
/// mark at or before it in written order ([`loudness_marks`]; one standing there is in force
/// there, the last written of several at one time), whatever staff or voice it is written in,
/// or none where the part has no mark before. A loudness is its part's, as MusicXML's
/// `<sound dynamics>` is: a dynamic under a piano's upper staff sets the lower staff's too, and
/// a dynamic in one part never sets another part's.
pub fn loudness_at(score: &Score, part: usize, bar: usize, at: Q) -> Option<Loudness> {
    loudness_marks(score)
        .into_iter()
        .filter(|m| m.part == part)
        .take_while(|m| m.bar < bar || (m.bar == bar && !at.lt(m.at)))
        .last()
        .map(|m| m.loudness)
}

fn q_cmp(a: Q, b: Q) -> std::cmp::Ordering {
    if a.lt(b) {
        std::cmp::Ordering::Less
    } else if b.lt(a) {
        std::cmp::Ordering::Greater
    } else {
        std::cmp::Ordering::Equal
    }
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

/// Whether bar `f` ends in a backward repeat: a repeat's end, not a bar's end in another style
/// (`final`, `double`, `dashed`, `heavy`, `none`, ...: [`BarFrame::right`]).
fn ends_in_repeat(f: &BarFrame) -> bool {
    f.right == Some("repeat-end")
}

/// Whether the file writes no `times` on the backward repeat at the end of a bar whose measure
/// (of the first part) gives `given`, where the writer would write one.
///
/// The model cannot say it yet: until the reader gives `MeasureGiven::repeat_times_unsaid`,
/// every repeat with no `times` given is played as the writer's says. With it, the body is
/// `given.is_some_and(|g| g.repeat_times_unsaid)`.
fn times_unsaid(given: Option<&MeasureGiven>) -> bool {
    given.is_some_and(|g| g.repeat_times_unsaid)
}

/// The times the section a backward repeat at the end of bar `bar` closes is played (MusicXML's
/// `<repeat times>`), or none where the bar ends in no backward repeat (a repeat's end: a bar's
/// end in another style is none): what the file says ([`MeasureGiven::repeat_times`], the first
/// part's); where it writes none, what that means ([`unsaid_repeat_times`]); else what the writer
/// writes. That is 2, or for a repeat closing an ending of several passes ("1, 2") one more than
/// its last number: the music goes back after each of its passes and on to the next ending
/// (corpus B's ending 31 says 32).
///
/// The model cannot yet say that a file writes no `times` where the writer would write one; such
/// a repeat is played as the writer's says.
pub fn repeat_times(score: &Score, bar: usize) -> Option<u32> {
    let f = score.bars.get(bar)?;
    if !ends_in_repeat(f) {
        return None;
    }
    let given = score
        .parts
        .first()
        .and_then(|p| p.measures.get(bar))
        .and_then(|m| m.given.as_deref());
    if let Some(times) = given.and_then(|g| g.repeat_times) {
        return Some(times);
    }
    if times_unsaid(given) {
        return Some(endings_ask(&endings_of(score), bar));
    }
    // (as the writer reads an ending's numbers)
    let written = f
        .ending
        .as_deref()
        .and_then(|n| n.split(", ").filter_map(|n| n.parse::<u32>().ok()).max())
        .filter(|&last| last >= 2)
        .map_or(2, |last| last + 1);
    Some(written)
}

/// The times a backward repeat at the end of bar `bar` with no `times` written is taken
/// (MusicXML says `times` is how often the section is played, and gives no default): twice, or
/// at the end of an ending, as often as the endings of its group of brackets ask, the highest
/// number among them. So after an ending "2, 4" that follows "1, 3" the music goes back once
/// (after the second pass) and on after the fourth; after a last ending "2" it goes on. The
/// writer's own number ([`repeat_times`]) is one more than its ending's last, which adds a pass
/// at a group's last ending: no ending is left to play on it, and the music before the endings
/// is heard again. None where the bar ends in no backward repeat.
pub fn unsaid_repeat_times(score: &Score, bar: usize) -> Option<u32> {
    if !ends_in_repeat(score.bars.get(bar)?) {
        return None;
    }
    Some(endings_ask(&endings_of(score), bar))
}

/// What the endings of bar `bar`'s group of brackets ask of a repeat at its end with no `times`
/// ([`unsaid_repeat_times`]), over `bars` with their endings.
fn endings_ask(bars: &[Bar], bar: usize) -> u32 {
    let (ranges, range_of) = ending_ranges(bars);
    let Some(r) = range_of[bar] else {
        return 2;
    };
    // the group of brackets: the endings that follow one another with no bar between
    let mut first = r;
    while first > 0 && ranges[first].start == ranges[first - 1].end + 1 {
        first -= 1;
    }
    let mut last = r;
    while last + 1 < ranges.len() && ranges[last + 1].start == ranges[last].end + 1 {
        last += 1;
    }
    let highest = ranges[first..=last]
        .iter()
        .filter_map(|g| bars[g.start].ending.as_ref())
        .flatten()
        .copied()
        .max()
        .unwrap_or(2);
    highest.max(2)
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

/// The bars with their endings alone, from the frames. One ending drawn a bracket a bar
/// (`ending 1 again`, [`BarFrame::ending_again`]) is one ending: its bars are in the same
/// ending, as they are where its bracket is drawn across them. (So neither the said field nor
/// the foreign reader's hint, [`MeasureGiven::ending_again`], is read here.)
fn endings_of(score: &Score) -> Vec<Bar> {
    score
        .bars
        .iter()
        .enumerate()
        .map(|(bi, f)| {
            let mut bar = Bar::default();
            if let Some(numbers) = f.ending.as_deref().and_then(ending_numbers) {
                // (the last bar of the ending: the next is in no ending or another)
                bar.ending_last_bar = score.bars.get(bi + 1).is_none_or(|b| b.ending != f.ending);
                bar.ending = Some(numbers);
            }
            bar
        })
        .collect()
}

/// The bars with their repeats, endings and jumps: from the frames, and from the words of the
/// first part (as a player reads a file, which takes its bars from its first part).
fn bars_of(score: &Score) -> Vec<Bar> {
    let mut bars = endings_of(score);
    for (bi, f) in score.bars.iter().enumerate() {
        let bar = &mut bars[bi];
        bar.repeat_forward = f.left == Some("repeat-start");
        bar.repeat_backward = repeat_times(score, bi);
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
                        }) => jump_words(bar, text),
                        Item::Dir(_) | Item::Note(_) => {}
                    }
                }
            }
        }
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
///   after the last repeat section; its section is played [`repeat_times`] times.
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

    /// A dynamic sets its own loudness, or the one said beside it; a loudness alone sets its
    /// own; words as a dynamic with none set nothing; each holds from where it stands.
    #[test]
    fn the_loudness_in_force_is_the_last_marks() {
        let s = score(&format!(
            "{HEAD}bar 1\nP: \\p c4/4 \\mf:72 e4/4\n\nbar 2\nP: \\dyn:dolce c4/4 \\loud:61.11 e4/4\n\nbar 3\nP: \\dyn:\"più f\":100 c4/4 \\f e4/4\n"
        ));
        let marks: Vec<(usize, Q, String, bool)> = loudness_marks(&s)
            .into_iter()
            .map(|m| (m.bar, m.at, m.loudness.to_string(), m.said))
            .collect();
        let s1 = |b, at: i64, l: &str, said| (b, q(at, 1), l.to_owned(), said);
        assert_eq!(
            marks,
            [
                s1(0, 0, "54.44", false),
                s1(0, 1, "72", true),
                s1(1, 1, "61.11", true),
                s1(2, 0, "100", true),
                s1(2, 1, "106.67", false),
            ]
        );
        let at = |b, t: i64| loudness_at(&s, 0, b, q(t, 2)).map(|l| l.to_string());
        assert_eq!(at(0, 0).as_deref(), Some("54.44"));
        assert_eq!(at(0, 1).as_deref(), Some("54.44"));
        assert_eq!(at(0, 2).as_deref(), Some("72"));
        // (`dolce` sets nothing: the bar before's holds until the loudness alone)
        assert_eq!(at(1, 1).as_deref(), Some("72"));
        assert_eq!(at(1, 2).as_deref(), Some("61.11"));
        assert_eq!(at(2, 3).as_deref(), Some("106.67"));
        assert!((loudness_marks(&s)[1].loudness.percent() - 72.0).abs() < 1e-9);
    }

    /// A loudness is its part's, as MusicXML's `<sound dynamics>` is: a dynamic on one staff
    /// of a piano sets the other staff's too, the last written of two at one time holding;
    /// a dynamic in one part sets nothing in another.
    #[test]
    fn a_loudness_is_its_parts_whatever_staff_it_is_on() {
        let s = score(
            "part V \"Voice\" voice\npart P \"Piano\" piano\n\nkey 0 major\ntime 2/4\n\nbar 1\nV: c5/2\nP.1: \\p c4/4 e4/4\nP.2: c3/4 \\f e3/4\n\nbar 2\nV: \\mf c5/2\nP.1: \\pp c4/2\nP.2: \\ff c3/2\n",
        );
        let at = |p, b, t: i64| loudness_at(&s, p, b, q(t, 2)).map(|l| l.to_string());
        // (the voice has no mark of its own in bar 1: the piano's are not its)
        assert_eq!(at(0, 0, 0), None);
        assert_eq!(at(0, 0, 3), None);
        assert_eq!(at(0, 1, 0).as_deref(), Some("88.89"));
        // (the piano: the upper staff's `p` is the part's until the lower staff's `f`)
        assert_eq!(at(1, 0, 0).as_deref(), Some("54.44"));
        assert_eq!(at(1, 0, 1).as_deref(), Some("54.44"));
        assert_eq!(at(1, 0, 2).as_deref(), Some("106.67"));
        assert_eq!(at(1, 0, 3).as_deref(), Some("106.67"));
        // (two at one time: the last written, the lower staff's line after the upper's; the
        // voice's `mf` at that time is not the piano's)
        assert_eq!(at(1, 1, 0).as_deref(), Some("124.44"));
        // each mark still says the line it is written in
        let staves: Vec<u8> = loudness_marks(&s)
            .iter()
            .filter(|m| m.part == 1)
            .map(|m| m.voice.0)
            .collect();
        assert_eq!(staves, [1, 2, 1, 2]);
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

    /// A MusicXML file another program wrote (divisions 2): each part's time (beats, beat type)
    /// and its measures' bodies.
    fn foreign(parts: &[((u32, u32), &[&str])]) -> Score {
        foreign_staves(&parts.iter().map(|&(t, ms)| (t, 1, ms)).collect::<Vec<_>>())
    }

    /// The same, each part with its number of staves.
    fn foreign_staves(parts: &[((u32, u32), u8, &[&str])]) -> Score {
        let mut x = String::from(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<score-partwise version=\"4.0\">\n<part-list>\n",
        );
        for pi in 0..parts.len() {
            x.push_str(&format!(
                "<score-part id=\"P{0}\"><part-name>Part {0}</part-name></score-part>\n",
                pi + 1
            ));
        }
        x.push_str("</part-list>\n");
        for (pi, ((beats, beat_type), staves, ms)) in parts.iter().enumerate() {
            x.push_str(&format!("<part id=\"P{}\">\n", pi + 1));
            for (bi, m) in ms.iter().enumerate() {
                x.push_str(&format!("<measure number=\"{}\">\n", bi + 1));
                if bi == 0 {
                    let clefs = if *staves == 2 {
                        "<staves>2</staves><clef number=\"1\"><sign>G</sign><line>2</line></clef><clef number=\"2\"><sign>F</sign><line>4</line></clef>"
                    } else {
                        "<clef><sign>G</sign><line>2</line></clef>"
                    };
                    x.push_str(&format!("<attributes><divisions>2</divisions><key><fifths>0</fifths></key><time><beats>{beats}</beats><beat-type>{beat_type}</beat-type></time>{clefs}</attributes>\n"));
                }
                x.push_str(m);
                x.push_str("\n</measure>\n");
            }
            x.push_str("</part>\n");
        }
        x.push_str("</score-partwise>\n");
        crate::musicxml::read::read(&x).expect("read")
    }

    /// A note of `<voice>` `voice` (divisions 2), with what more it says.
    fn n(step: char, dur: u32, kind: &str, voice: u8, more: &str) -> String {
        format!("<note><pitch><step>{step}</step><octave>4</octave></pitch><duration>{dur}</duration><voice>{voice}</voice><type>{kind}</type>{more}</note>")
    }

    #[test]
    fn a_bar_of_local_times_lasts_as_the_scores_bar() {
        // MuseScore's: a voice in 2/4 over two parts in 6/8 (the score's time); the voice's
        // whole-bar rest lasts the score's bar in the file, its notes their written values
        let rest = "<note><rest measure=\"yes\"/><duration>6</duration><voice>1</voice></note>";
        let eighths: String = (0..6).map(|_| n('C', 1, "eighth", 1, "")).collect();
        let sung = format!(
            "{}{}",
            n('E', 2, "quarter", 1, ""),
            n('F', 2, "quarter", 1, "")
        );
        let s = foreign(&[
            ((2, 4), &[rest, &sung]),
            ((6, 8), &[&eighths, &eighths]),
            ((6, 8), &[&eighths, &eighths]),
        ]);
        assert!(local_times(&s, 0) && local_times(&s, 1));
        assert_eq!((bar_length(&s, 0), bar_length(&s, 1)), (q(3, 1), q(3, 1)));
        // the voice's own bars, its notes where they are read
        assert_eq!(bar_lengths(&s, 0), [q(2, 1), q(2, 1)]);
        let onsets: Vec<Q> = heard(&s)
            .iter()
            .filter(|h| h.part == 0)
            .map(|h| h.onset)
            .collect();
        assert_eq!(onsets, [q(0, 1), q(1, 1)]);
    }

    #[test]
    fn a_slur_follows_its_voice_onto_another_staff() {
        // the file's voice 1 starts a slur on the upper staff, goes down to the lower one for a
        // bar (MuseScore keeps its `<voice>`), and ends the slur back on the upper one
        let on = |st: u8, more: &str| format!("<staff>{st}</staff>{more}");
        let slur = |t: &str| format!("<notations><slur type=\"{t}\" number=\"1\"/></notations>");
        let low = |b: &str| {
            format!("{b}<backup><duration>4</duration></backup><note><rest/><duration>4</duration><voice>5</voice><type>half</type><staff>2</staff></note>")
        };
        let b1 = low(&format!(
            "{}{}",
            n('C', 2, "quarter", 1, &on(1, &slur("start"))),
            n('D', 2, "quarter", 1, &on(1, ""))
        ));
        let b2 = format!(
            "{}{}",
            n('E', 2, "quarter", 1, &on(2, "")),
            n('F', 2, "quarter", 1, &on(2, ""))
        );
        let b3 = low(&format!(
            "{}{}",
            n('G', 2, "quarter", 1, &on(1, &slur("stop"))),
            n('A', 2, "quarter", 1, &on(1, ""))
        ));
        let s = foreign_staves(&[((2, 4), 2, &[&b1, &b2, &b3])]);
        let sl = slurred(&s);
        let under: Vec<(char, Option<Slurred>)> = heard(&s)
            .iter()
            .map(|h| (h.written.step, sl.get(&h.note).copied()))
            .collect();
        let at = |starts, ends| Some(Slurred { starts, ends });
        assert_eq!(
            under,
            [
                ('C', at(true, false)),
                ('D', at(false, false)),
                ('E', at(false, false)),
                ('F', at(false, false)),
                ('G', at(false, true)),
                ('A', None),
            ]
        );
    }

    #[test]
    fn a_bar_of_one_time_measures_its_first_part() {
        let s = score(&format!(
            "part V \"Voice\" voice\n{}bar 0 pickup\nV: c4/8\nP: c4/8\n\nbar 1\nV: c4/2\nP: R\n",
            HEAD.replace("clef P treble", "clef P treble\nclef V treble")
        ));
        assert!(!local_times(&s, 0));
        assert_eq!((bar_length(&s, 0), bar_length(&s, 1)), (q(1, 2), q(2, 1)));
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
    fn a_repeats_times_are_the_files_where_it_says_them() {
        let bar = |right: &str| format!("{}{right}", n('C', 4, "half", 1, ""));
        let back = |times: &str| {
            bar(&format!("<barline location=\"right\"><bar-style>light-heavy</bar-style><repeat direction=\"backward\"{times}/></barline>"))
        };
        // three times, though the writer would write none
        let s = foreign(&[((2, 4), &[&bar(""), &back(" times=\"3\""), &bar("")])]);
        assert_eq!(repeat_times(&s, 1), Some(3));
        assert_eq!(playing_order(&s).unwrap(), [0, 1, 0, 1, 0, 1, 2]);
        let s = foreign(&[((2, 4), &[&bar(""), &back(""), &bar("")])]);
        assert_eq!((repeat_times(&s, 0), repeat_times(&s, 1)), (None, Some(2)));
        assert_eq!(unsaid_repeat_times(&s, 1), Some(2));
    }

    #[test]
    fn a_repeat_with_no_times_is_taken_as_its_endings_ask() {
        // four verses: "1, 3." and "2, 4.", each closed by a repeat
        let s = bars(&[
            "",
            "ending 1,3\nbarline repeat-end",
            "ending 2,4\nbarline repeat-end",
            "",
        ]);
        assert_eq!(unsaid_repeat_times(&s, 1), Some(4));
        assert_eq!(unsaid_repeat_times(&s, 2), Some(4));
        // the writer's number for the last ending adds a fifth pass (the bars before the
        // endings, then none of them): what the compiler's own files say and play
        assert_eq!(repeat_times(&s, 2), Some(5));
        // a last ending "2" closed by a repeat: on, not back
        let s = bars(&[
            "",
            "ending 1\nbarline repeat-end",
            "ending 2\nbarline repeat-end",
            "",
        ]);
        assert_eq!(
            (unsaid_repeat_times(&s, 1), unsaid_repeat_times(&s, 2)),
            (Some(2), Some(2))
        );
        assert_eq!(unsaid_repeat_times(&s, 0), None);
    }

    /// A note of `<voice>` `voice` (divisions 2: a quarter, or a half) at `octave`: `head` at its
    /// start (`<chord/>`, `<cue/>`), `tie` before its `<voice>`, `more` after its `<type>`.
    fn note(
        step: char,
        octave: u8,
        dur: u32,
        voice: u8,
        head: &str,
        tie: &str,
        more: &str,
    ) -> String {
        let kind = if dur == 4 { "half" } else { "quarter" };
        format!("<note>{head}<pitch><step>{step}</step><octave>{octave}</octave></pitch><duration>{dur}</duration>{tie}<voice>{voice}</voice><type>{kind}</type>{more}</note>")
    }

    #[test]
    fn a_bar_ends_in_a_repeat_only_where_it_says_one() {
        // a bar's end in another style is no repeat (MusicXML's `<bar-style>` alone)
        for style in [
            "dashed",
            "dotted",
            "heavy",
            "heavy-heavy",
            "tick",
            "short",
            "none",
        ] {
            let end = format!(
                "{}<barline location=\"right\"><bar-style>{style}</bar-style></barline>",
                n('C', 4, "half", 1, "")
            );
            let s = foreign(&[((2, 4), &[&end, &n('D', 4, "half", 1, "")])]);
            assert_eq!(s.bars[0].right, Some(style), "{style}");
            assert_eq!(repeat_times(&s, 0), None, "{style}");
            assert_eq!(unsaid_repeat_times(&s, 0), None, "{style}");
            assert_eq!(playing_order(&s).unwrap(), [0, 1], "{style}");
        }
        let s = bars(&["barline dashed", "barline final"]);
        assert_eq!((repeat_times(&s, 0), repeat_times(&s, 1)), (None, None));
        assert_eq!(playing_order(&s).unwrap(), [0, 1]);
    }

    #[test]
    fn a_chords_played_pitch_under_a_cue_head_sounds_and_holds_its_tie() {
        // a cue C (small, not played) with a played G, tied to the same chord
        let tied = |t: &str| format!("<notations><tied type=\"{t}\"/></notations>");
        let tie = |t: &str| format!("<tie type=\"{t}\"/>");
        let bar = |t: &str| {
            format!(
                "{}{}",
                note('C', 4, 4, 1, "<cue/>", "", &tied(t)),
                note('G', 4, 4, 1, "<chord/>", &tie(t), &tied(t))
            )
        };
        let s = foreign(&[((2, 4), &[&bar("start"), &bar("stop")])]);
        let h = heard(&s);
        let row: Vec<(usize, char, bool, Q, bool)> = h
            .iter()
            .map(|h| {
                (
                    h.bar,
                    h.written.step,
                    h.silent,
                    h.whole,
                    h.tied_into.is_some(),
                )
            })
            .collect();
        assert_eq!(
            row,
            [
                (0, 'C', true, q(2, 1), false),
                (0, 'G', false, q(4, 1), false),
                (1, 'C', true, q(2, 1), false),
                (1, 'G', false, q(2, 1), true),
            ]
        );
    }

    #[test]
    fn a_tie_onto_a_sung_note_is_held_and_sounds_as_one() {
        let sung = "<lyric number=\"1\"><syllabic>single</syllabic><text>la</text></lyric>";
        let a = note(
            'C',
            4,
            4,
            1,
            "",
            "<tie type=\"start\"/>",
            &format!("<notations><tied type=\"start\"/></notations>{sung}"),
        );
        let b = note(
            'C',
            4,
            4,
            1,
            "",
            "<tie type=\"stop\"/>",
            &format!("<notations><tied type=\"stop\"/></notations>{sung}"),
        );
        let s = foreign(&[((2, 4), &[&a, &b])]);
        let h = heard(&s);
        assert_eq!(h[1].tied_into, Some(TieWay::Held));
        assert_eq!((h[0].whole, h[1].head), (q(4, 1), (h[0].note, 0)));
    }

    #[test]
    fn a_hidden_rest_is_time_in_its_bar() {
        // a quarter, then a rest not printed (with a fermata on it: still a rest, given)
        let rest = "<note print-object=\"no\"><rest/><duration>4</duration><voice>1</voice><type>half</type><notations><fermata/></notations></note>";
        let s = foreign(&[((3, 4), &[&format!("{}{rest}", n('C', 2, "quarter", 1, ""))])]);
        assert_eq!(bar_length(&s, 0), q(3, 1));
    }

    #[test]
    fn one_ending_drawn_a_bracket_a_bar_is_played_as_one() {
        let ending = |number: &str, start: &str, stop: &str, more: &str| {
            format!(
                "<barline location=\"left\"><ending number=\"{number}\" type=\"{start}\"/></barline>{}<barline location=\"right\">{more}<ending number=\"{number}\" type=\"{stop}\"/></barline>",
                n('C', 4, "half", 1, "")
            )
        };
        let back = "<bar-style>light-heavy</bar-style>";
        let s = foreign(&[(
            (2, 4),
            &[
                &n('C', 4, "half", 1, ""),
                &ending("1", "start", "stop", ""),
                &ending(
                    "1",
                    "start",
                    "stop",
                    &format!("{back}<repeat direction=\"backward\"/>"),
                ),
                &ending("2", "start", "discontinue", ""),
            ],
        )]);
        // (said on the bar: `ending 1 again`)
        let again = |s: &Score, b: usize| s.bars[b].ending_again;
        assert!(again(&s, 2) && !again(&s, 1));
        assert_eq!(playing_order(&s).unwrap(), [0, 1, 2, 0, 3]);
        // the `.fmn` that says it plays as the file it came from, its brackets drawn so
        let text = crate::fmn::print(&s).unwrap();
        assert_eq!(text.matches("ending 1 \"\" again").count(), 1, "{text}");
        let (parsed, _) = crate::fmn::parse(&text).unwrap();
        assert!(again(&parsed, 2) && !again(&parsed, 1));
        assert!(parsed.parts[0].measures.iter().all(|m| m.given.is_none()));
        assert_eq!(playing_order(&parsed).unwrap(), [0, 1, 2, 0, 3]);
        let x = crate::musicxml::write(&parsed).unwrap();
        assert_eq!(
            x.matches("<ending number=\"1\" type=\"start\"").count(),
            2,
            "{x}"
        );
        assert_eq!(
            x.matches("<ending number=\"1\" type=\"stop\"").count(),
            2,
            "{x}"
        );
    }

    #[test]
    fn a_slur_takes_no_notes_of_another_voice_where_its_own_writes_nothing() {
        // the file's voice 5 starts a slur on the lower staff; in the next bar it writes only a
        // rest not printed (time with nothing written) while voice 1 comes down to that staff;
        // the slur ends in voice 5 the bar after
        let on = |st: u8, more: &str| format!("<staff>{st}</staff>{more}");
        let slur = |t: &str| format!("<notations><slur type=\"{t}\" number=\"1\"/></notations>");
        let back = "<backup><duration>4</duration></backup>";
        let up = |a: char, b: char| {
            format!(
                "{}{}",
                n(a, 2, "quarter", 1, &on(1, "")),
                n(b, 2, "quarter", 1, &on(1, ""))
            )
        };
        let b1 = format!(
            "{}{back}{}{}",
            up('C', 'D'),
            note('E', 3, 2, 5, "", "", &on(2, &slur("start"))),
            note('F', 3, 2, 5, "", "", &on(2, ""))
        );
        let b2 = format!(
            "{}{}{back}<note print-object=\"no\"><rest/><duration>4</duration><voice>5</voice><type>half</type><staff>2</staff></note>",
            n('G', 2, "quarter", 1, &on(2, "")),
            n('A', 2, "quarter", 1, &on(2, ""))
        );
        let b3 = format!(
            "{}{back}{}{}",
            up('E', 'F'),
            note('G', 3, 2, 5, "", "", &on(2, &slur("stop"))),
            note('A', 3, 2, 5, "", "", &on(2, ""))
        );
        let s = foreign_staves(&[((2, 4), 2, &[&b1, &b2, &b3])]);
        let sl = slurred(&s);
        let under: Vec<(usize, char, u8, bool)> = heard(&s)
            .iter()
            .filter(|h| sl.contains_key(&h.note))
            .map(|h| (h.bar, h.written.step, h.written.octave as u8, true))
            .collect();
        assert_eq!(
            under,
            [(0, 'E', 3, true), (0, 'F', 3, true), (2, 'G', 3, true)]
        );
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
