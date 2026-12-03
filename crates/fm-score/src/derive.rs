//! What is worked out from what a score says, bar by bar ([`derive_bar`]): where each note and
//! mark stands in its bar and what it lasts, the rest a staff with no line gets, each note's
//! [`Derived`] (its ottava, the accidentals shown, the beams, the stems, its syllables' places in
//! their words) and each mark's [`DerivedMark`]; and, over the whole score, the numbers MusicXML
//! tells spans apart by ([`number_spans`]).
//!
//! Deriving reads the said layer (the said lines, the bars' frames, the header), the spans'
//! ends and what the bar inherits ([`Carry`]), and nothing of how `.fmn` said the spans (its
//! slur counts, its trill and glissando flags, a tie's `~` where a span says where it lands)
//! nor its lines of words. So a score whose spans and syllables came from elsewhere (a MusicXML
//! file) is derived as one compiled from `.fmn` is, and an edited bar is derived alone from
//! the state stored before it ([`derive_from`]).

use crate::all::*;
use crate::fill::VoiceFill;
use crate::refusal::{refuse, Kind as Refused, Ottava, Refusal, Result};
use std::collections::{BTreeMap, BTreeSet};

/// What deriving a bar inherits from the bars before it, and hands on to the next: the times
/// and keys in force, the staves under a percussion clef, the ottava lines over each staff and
/// voice, whether each verse's word goes on, and the lines of dashes open (by the numbers they
/// were given). Nothing the pairing of `.fmn` keeps (ties waiting for their notes, slurs and
/// hairpins open, the verses' languages) is here: that is the text's, and a score that did not
/// come from text has its spans already.
///
/// `Score::carries[i]` is the state at the end of bar `i`, across all the parts. (The design,
/// `docs/design/score-model.md` section 5, has a carry for each part's measure; this keeps one
/// per bar, on purpose: bars are derived a whole bar at a time, every part's together.)
#[derive(Debug, Clone, PartialEq)]
pub struct Carry {
    /// The times in force: the score's, and the parts' and the staves' own.
    pub time: Held<Time>,
    /// The keys in force, as fifths.
    pub key: Held<i8>,
    /// The staves whose last clef said is a percussion clef (`true`) or another (`false`).
    pub percussion: BTreeMap<(String, u8), bool>,
    /// The ottava line open over each staff: the octaves it shifts by (none: no line).
    pub ottava: BTreeMap<(String, u8), i8>,
    /// The ottava line open over one voice alone (`\8va:voice`): its octaves.
    pub voice_ottava: BTreeMap<VoiceKey, i8>,
    /// The verses whose last syllable's word goes on (a hyphen followed it).
    pub words_on: BTreeSet<VerseKey>,
    /// The lines of dashes open, by the voice whose mark opened each and the mark it starts at
    /// (two may be open in one voice, one by a name): its number and its side of the staff
    /// (above). (The mark is an id, not a value: a `\--` is matched to the line it ends by its
    /// span's start.)
    pub dashes: BTreeMap<(VoiceKey, MarkId), (u8, bool)>,
}

impl Carry {
    /// What the first bar inherits: what the score's header says. A score with no time is
    /// refused.
    pub fn new(score: &Score) -> Result<Carry> {
        let time = Held::new(
            score.time.ok_or_else(|| {
                let said = "no time signature (`time 2/4` before the first bar)";
                Refusal::new(Refused::NoTime, said)
            })?,
            &score.own_times,
        );
        let key = Held::new(score.key.0, &fifths_of(&score.own_keys));
        let mut percussion: BTreeMap<(String, u8), bool> = BTreeMap::new();
        for p in score.parts.iter().filter(|p| p.drums) {
            percussion.insert((p.id.clone(), 1), true);
        }
        for (p, st, clef) in &score.clefs {
            percussion.insert((p.clone(), *st), clef.sign == "percussion");
        }
        Ok(Carry {
            time,
            key,
            percussion,
            ottava: BTreeMap::new(),
            voice_ottava: BTreeMap::new(),
            words_on: BTreeSet::new(),
            dashes: BTreeMap::new(),
        })
    }

    /// The times in force in a bar with this frame: those inherited, with what the frame says.
    pub(crate) fn times_in(&self, frame: &BarFrame) -> Held<Time> {
        let mut time = self.time.clone();
        time.take(frame.time.as_ref(), &frame.own_times);
        time
    }

    /// A bar's frame taken: the times and keys it says.
    fn enter(&mut self, frame: &BarFrame) {
        self.time.take(frame.time.as_ref(), &frame.own_times);
        self.key.take(
            frame.key.as_ref().map(|k| &k.0),
            &fifths_of(&frame.own_keys),
        );
    }
}

/// Every bar derived anew from the start: for a score whose said layer and spans did not come
/// through the `.fmn` pairing. Each bar is derived from the state the one before it left
/// ([`derive_bar`]; the first from the header's, [`Carry::new`]), the states are stored
/// (`Score::carries`), and the spans numbered ([`number_spans`]).
pub fn derive_all(score: &mut Score) -> Result<()> {
    let mut carry = Carry::new(score)?;
    score.carries.clear();
    for bi in 0..score.bars.len() {
        derive_bar(score, bi, &mut carry)?;
        score.carries.push(carry.clone());
    }
    number_spans(score)
}

/// Bars derived anew from `from`, each from the stored state of the bar before it
/// (`Score::carries`; the header's for the first bar), stopping after the first bar (at or
/// after `until`) whose state at its end is what was stored: nothing later can change. Returns
/// the bars it derived; their states are stored anew.
///
/// Spans are not numbered again: where one was added or removed, [`number_spans`] numbers them
/// all. Where a span was added or removed, the bars of both its ends are to be derived: a grace
/// note's tie that lands nowhere is the grace note's bar's to say ([`Derived::dropped_ties`]).
pub fn derive_from(score: &mut Score, from: usize, until: usize) -> Result<std::ops::Range<usize>> {
    let mut carry = match from {
        0 => Carry::new(score)?,
        _ => score.carries.get(from - 1).cloned().ok_or_else(|| {
            refuse!(
                Refused::Internal,
                "no state stored for bar {} ({} stored): derive_all first",
                from - 1,
                score.carries.len()
            )
        })?,
    };
    for bi in from..score.bars.len() {
        derive_bar(score, bi, &mut carry)?;
        let same = score.carries.get(bi) == Some(&carry);
        match score.carries.get_mut(bi) {
            Some(stored) => *stored = carry.clone(),
            None => score.carries.push(carry.clone()),
        }
        if same && bi >= until {
            return Ok(from..bi + 1);
        }
    }
    Ok(from..score.bars.len())
}

/// Bar `bi` of every part derived from what the score says, its spans' ends and `carry`, the
/// state at the bar's start, which is left as it stands at the bar's end: every note's onset
/// and length and every mark's place (`lay_out`), the rest of a staff with no line
/// ([`Measure::implied`]), each note's [`Derived`] and each mark's [`DerivedMark`], made anew.
/// (A span's number is the whole score's: [`number_spans`].)
pub fn derive_bar(score: &mut Score, bi: usize, carry: &mut Carry) -> Result<()> {
    carry.enter(&score.bars[bi]);
    lay_out(score, bi, &carry.time);
    score
        .derived
        .resize_with(score.notes.len(), Derived::default);
    let (notes, marks) = bar_items(score, bi);
    for &n in &notes {
        score.derived[n] = Derived::default();
    }
    for id in &marks {
        score.derived_marks.remove(id);
    }
    let lines = carried_ottavas(score, bi, carry);
    set_ottava(score, bi, &lines.shifts);
    for (id, size) in lines.ends {
        score.derived_marks.entry(id).or_default().ends_ottava = Some(size);
    }
    place_unpitched(score, bi, &mut carry.percussion);
    for &n in &notes {
        score.derived[n].gliss_stop = score.spans.ending(n, SpanKind::Glissando).next().is_some();
    }
    place_accidentals(score, bi, &mut carry.key)?;
    place_beams(score, bi, &carry.time);
    place_stems(score, bi);
    place_syllabic(score, bi, &mut carry.words_on);
    // a grace note's tie that lands on no note is left out of what is written: those of the
    // bar's grace notes, and of the grace notes whose ties land in the bar
    let mut graces: BTreeSet<EventId> = notes.iter().copied().collect();
    for &n in &notes {
        let from = score.spans.ending(n, SpanKind::Tie(TieWay::FromGrace));
        graces.extend(from.filter_map(|s| s.start.note()));
    }
    for g in graces {
        score.derived[g].dropped_ties = dropped_ties(score, g);
    }
    number_dashes(score, bi, &mut carry.dashes);
    Ok(())
}

/// The ottava lines over bar `bi` given those `carry` has open, which it is left with at the
/// bar's end.
fn carried_ottavas(score: &Score, bi: usize, carry: &mut Carry) -> Ottavas {
    let mut staff: BTreeMap<(String, u8), (i8, i64)> = carry
        .ottava
        .iter()
        .map(|(k, o)| (k.clone(), (*o, 0)))
        .collect();
    let mut voice: BTreeMap<VoiceKey, (i8, i64)> = carry
        .voice_ottava
        .iter()
        .map(|(k, o)| (k.clone(), (*o, 0)))
        .collect();
    let lines = ottavas(score, bi, &mut staff, &mut voice, false).expect("refuses nothing");
    let open = |s: &(i8, i64)| s.0 != 0;
    carry.ottava = staff
        .into_iter()
        .filter(|(_, s)| open(s))
        .map(|(k, s)| (k, s.0))
        .collect();
    carry.voice_ottava = voice
        .into_iter()
        .filter(|(_, s)| open(s))
        .map(|(k, s)| (k, s.0))
        .collect();
    lines
}

/// The notes and the marks of bar `bi`, every part's, as placed.
fn bar_items(score: &Score, bi: usize) -> (Vec<EventId>, Vec<MarkId>) {
    let (mut notes, mut marks) = (Vec::new(), Vec::new());
    for (_, items) in voices_placed(&score.parts, bi) {
        for it in items {
            match it {
                Item::Note(n) => notes.push(*n),
                Item::Dir(d) => marks.push(d.id),
            }
        }
    }
    (notes, marks)
}

/// The pitches (as written) of grace note `g` whose ties land on no note: its tie is said
/// ([`Pitch::tie`]) and no tie out of a grace note starts on the pitch.
fn dropped_ties(score: &Score, g: EventId) -> Vec<PitchKey> {
    let ev = &score.notes[g];
    let (Some(_), Kind::Pitches(ps)) = (ev.grace, &ev.kind) else {
        return Vec::new();
    };
    let mut dropped: Vec<PitchKey> = Vec::new();
    for p in ps.iter().filter(|p| p.tie) {
        let k = p.key();
        let landed = score
            .spans
            .starting(g, SpanKind::Tie(TieWay::FromGrace))
            .any(|s| s.start == Anchor::Pitch(g, k));
        if !landed && !dropped.contains(&k) {
            dropped.push(k);
        }
    }
    dropped
}

/// The note value (and dots) that lasts `d`, if one does.
pub(crate) fn spell(d: Q) -> Option<(u32, u32)> {
    [1, 2, 4, 8, 16, 32, 64]
        .iter()
        .flat_map(|&b| (0..3).map(move |dots| (b, dots)))
        .find(|&(b, dots)| written(b, dots) == d)
}

pub(crate) fn written(base: u32, dots: u32) -> Q {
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

pub(crate) fn fifths_of(own: &[(Scope, (i8, String))]) -> Vec<(Scope, i8)> {
    own.iter().map(|(s, k)| (s.clone(), k.0)).collect()
}

/// What a note lasts in a bar of `bar_len`: its value, dots, tuplets and share; a whole bar's
/// rest the bar; a grace note nothing.
fn length_of(ev: &NoteEv, bar_len: Q) -> Q {
    if ev.grace.is_some() {
        return Q::ZERO;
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
    d
}

/// Whether a bar with this frame is, under time `t`, one whose voices need only agree with each
/// other: a pickup, a short or a free bar, or any bar under no time at all (`time none`).
pub(crate) fn odd_bar(frame: &BarFrame, t: Time) -> bool {
    frame.pickup || frame.short || frame.free || t.unmeasured()
}

/// What a bar's said voices last as written, each with its time, and those that rest the whole
/// bar (an `R` alone in its line).
struct Lengths {
    voices: Vec<(VoiceKey, Q, Time)>,
    resting: Vec<(VoiceKey, EventId)>,
}

impl Lengths {
    fn of(score: &Score, bi: usize, time: &Held<Time>) -> Lengths {
        let mut voices = Vec::new();
        let mut resting = Vec::new();
        for (vk, items) in score.voices(bi) {
            let t = *time.of(&vk.0, vk.1);
            let notes: Vec<EventId> = items
                .iter()
                .filter_map(|it| match it {
                    Item::Note(n) => Some(*n),
                    Item::Dir(_) => None,
                })
                .collect();
            if let [n] = notes[..] {
                if score.notes[n].kind == Kind::BarRest {
                    resting.push((vk.clone(), n));
                }
            }
            let len = notes.iter().fold(Q::ZERO, |a, &n| {
                a.add(length_of(&score.notes[n], t.length()))
            });
            voices.push((vk, len, t));
        }
        Lengths { voices, resting }
    }
    fn rests_bar(&self, vk: &VoiceKey) -> bool {
        self.resting.iter().any(|r| r.0 == *vk)
    }
    /// What the voices under time `t` should last: the time's length, or in an odd bar
    /// ([`odd_bar`]) as long as the others ([`odd_length`]).
    fn want(&self, frame: &BarFrame, t: Time) -> Q {
        if !odd_bar(frame, t) {
            return t.length();
        }
        let lengths: Vec<(VoiceKey, Q)> = self.voices.iter().map(|v| (v.0.clone(), v.1)).collect();
        let times: Vec<Time> = self.voices.iter().map(|v| v.2).collect();
        odd_length(&lengths, &times, &|vk| self.rests_bar(vk), t)
    }
}

/// Every said voice of bar `bi`, what it lasts and what it should, given `carry`, the state at
/// the bar's start (a voice that rests the whole of an odd bar lasts what it should), in the
/// order of [`voices`]. What `.fmn`'s fill check refuses, and what an editor says of a bar.
pub fn fill(score: &Score, bi: usize, carry: &Carry) -> Vec<VoiceFill> {
    let frame = &score.bars[bi];
    let time = carry.times_in(frame);
    let l = Lengths::of(score, bi, &time);
    l.voices
        .iter()
        .map(|(vk, len, t)| {
            let wants = l.want(frame, *t);
            let rests = l.rests_bar(vk) && odd_bar(frame, *t);
            VoiceFill {
                voice: vk.clone(),
                has: if rests { wants } else { *len },
                wants,
            }
        })
        .collect()
}

/// Bar `bi` laid out under the times in force: every note's onset and length and every mark's
/// place, a whole bar's rest as long as the bar wants, and a rest for each staff the bar gives
/// no line, in a line of its own (its measure's [`Measure::implied`]; made anew, in the note's
/// slot where it had one).
pub(crate) fn lay_out(score: &mut Score, bi: usize, time: &Held<Time>) {
    let keys: Vec<VoiceKey> = voice_keys(&score.parts, bi);
    for vk in &keys {
        let bar_len = time.of(&vk.0, vk.1).length();
        let items = voice_mut(&mut score.parts, bi, vk).expect("listed");
        let mut pos = Q::ZERO;
        for item in items.iter_mut() {
            match item {
                Item::Dir(d) => d.at = pos,
                Item::Note(n) => {
                    let ev = &mut score.notes[*n];
                    ev.onset = pos;
                    ev.dur = length_of(ev, bar_len);
                    pos = pos.add(ev.dur);
                }
            }
        }
    }
    let frame = score.bars[bi].clone();
    let l = Lengths::of(score, bi, time);
    // a voice resting the whole of an odd bar rests as long as the bar is
    for (vk, n) in &l.resting {
        let t = *time.of(&vk.0, vk.1);
        if !odd_bar(&frame, t) {
            continue;
        }
        let want = l.want(&frame, t);
        score.notes[*n].dur = want;
        // (a mark after the rest stands at the rest's new end)
        let mut after = false;
        for item in voice_mut(&mut score.parts, bi, vk).into_iter().flatten() {
            match item {
                Item::Note(m) => after |= m == n,
                Item::Dir(d) if after => d.at = want,
                Item::Dir(_) => {}
            }
        }
    }
    // every staff of every part has something: a staff with no line rests, in a line of its
    // own that is derived, not said
    let parts: Vec<(String, u8)> = score
        .parts
        .iter()
        .map(|p| (p.id.clone(), p.staves))
        .collect();
    for (pi, (id, staves)) in parts.iter().enumerate() {
        for st in 1..=*staves {
            let m = &mut score.parts[pi].measures[bi];
            if m.voices.keys().any(|k| k.0 == st) {
                m.implied.retain(|k, _| k.0 != st);
                continue;
            }
            let slot = match m.implied.get(&(st, 1)).map(Vec::as_slice) {
                Some([Item::Note(n)]) => Some(*n),
                _ => None,
            };
            let t = *time.of(id, st);
            let odd = odd_bar(&frame, t);
            let want = l.want(&frame, t);
            let mut rest = implied_rest(if odd { Kind::Rest } else { Kind::BarRest }, want);
            if odd {
                // a short bar's rest is a note value when one fits its length, else the time
                // passes unwritten
                match spell(want) {
                    Some((b, d)) => (rest.base, rest.dots) = (b, d),
                    None => rest.kind = Kind::Space,
                }
            }
            let n = match slot {
                Some(n) => {
                    score.notes[n] = rest;
                    n
                }
                None => {
                    let n = score.notes.len();
                    score.notes.push(rest);
                    if score.text.notes.len() == n {
                        let line = score.text.bar(bi);
                        score.text.notes.push(line);
                    }
                    n
                }
            };
            score
                .derived
                .resize_with(score.notes.len(), Derived::default);
            score.derived[n] = Derived::default();
            let m = &mut score.parts[pi].measures[bi];
            m.implied.insert((st, 1), vec![Item::Note(n)]);
        }
    }
}

/// The rest a staff with no line in a bar is given: a quarter's value until it is spelled.
fn implied_rest(kind: Kind, dur: Q) -> NoteEv {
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
        dur,
        onset: Q::ZERO,
        manual_beam: None,
    }
}

/// What the voices under one time last in a pickup, a short or a free bar: as long as that
/// time's voices with notes; where it has none, as long as the other voices in proportion (a
/// staff resting a pickup of an eighth in 2/4 rests a dotted eighth in 6/8).
pub(crate) fn odd_length(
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
        return l.1.mul(Q::new(a.n() * b.d(), a.d() * b.n()));
    }
    voices()
        .find(|(_, vt)| **vt == t)
        .map_or(t.length(), |(l, _)| l.1)
}

/// What the ottava lines over a bar make of it: the octaves each note under one is shifted by,
/// and the size of the line each `\loco` ends.
pub(crate) struct Ottavas {
    pub(crate) shifts: BTreeMap<EventId, i8>,
    pub(crate) ends: BTreeMap<MarkId, u8>,
}

/// Each note of bar `bi` given the shift of the ottava line over it (0 where none is).
pub(crate) fn set_ottava(score: &mut Score, bi: usize, shifts: &BTreeMap<EventId, i8>) {
    let (notes, _) = bar_items(score, bi);
    for n in notes {
        score.derived[n].ottava = shifts.get(&n).copied().unwrap_or(0);
    }
}

/// Ottava lines: the notes printed under one sound the line's octaves away. Each keeps its
/// pitches as written; the shift is its [`Derived::ottava`] ([`Score::sounding`]: MusicXML's
/// pitches are the sounding ones, the `<octave-shift>` says how they are printed). A line
/// belongs to its staff, whichever of the staff's voices marks it, and runs on across bars
/// until `\loco`. One opened with `:voice` (`\8va:voice`) is over the notes of its own voice
/// only, and that voice's next `\loco` closes it.
///
/// `open` and `open_voice` are the lines open as the bar starts (their octaves, and the number
/// of the bar each opened in), and are left as they are at its end. With `refuse`, a line that
/// opens over an open one, a `\loco` that ends none, and a voice's line over its staff's are
/// refused (the `.fmn` pairing's checks; deriving never refuses): without, the later mark
/// stands.
pub(crate) fn ottavas(
    doc: &Score,
    bi: usize,
    open: &mut BTreeMap<(String, u8), (i8, i64)>,
    open_voice: &mut BTreeMap<VoiceKey, (i8, i64)>,
    refuse: bool,
) -> Result<Ottavas> {
    let number = doc.bars[bi].number;
    // the lines over one voice first: what each of its notes is shifted by, and its `\loco`
    // taken from the staff's
    let mut voice_shift: BTreeMap<usize, i8> = BTreeMap::new();
    let mut ends: BTreeMap<MarkId, u8> = BTreeMap::new();
    for (vk, items) in voices_placed(&doc.parts, bi) {
        let mut state = open_voice.get(&vk).copied().unwrap_or((0, number));
        for it in items {
            match it {
                Item::Dir(d) => match d.kind {
                    DirKind::OctaveVoice(_) if state.0 != 0 && refuse => {
                        let kind = Refused::Ottava(Ottava::OpensWhileOpen {
                            staff: (vk.0.clone(), vk.1),
                            voice: Some(vk.2),
                            from_bar: state.1,
                        });
                        return Err(refuse!(
                            kind,
                            "bar {number}: an ottava opens on {}.{}/{} while the one from bar {} is open (close it with \\loco)",
                            vk.0,
                            vk.1,
                            vk.2,
                            state.1
                        )
                        .bar(number)
                        .voice(vk));
                    }
                    DirKind::OctaveVoice(o) => state = (o, number),
                    DirKind::Octave(0) if state.0 != 0 => {
                        ends.insert(d.id, if state.0.abs() == 2 { 15 } else { 8 });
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
        if state.0 != 0 || open_voice.contains_key(&vk) {
            open_voice.insert(vk.clone(), state);
        }
    }
    let mut shifts: BTreeMap<EventId, i8> = BTreeMap::new();
    let mut staves: Vec<(String, u8)> = voice_keys_placed(&doc.parts, bi)
        .into_iter()
        .map(|k| (k.0, k.1))
        .collect();
    staves.dedup();
    for st in staves {
        // the staff's lines in the bar, by time
        let mut marks: Vec<(Q, i8)> = Vec::new();
        for (vk, items) in voices_placed(&doc.parts, bi) {
            if (vk.0.clone(), vk.1) != st {
                continue;
            }
            for it in items {
                if let Item::Dir(DirEv {
                    kind: DirKind::Octave(o),
                    at,
                    id,
                }) = it
                {
                    // (not a `\loco` that ended its voice's own line)
                    if !ends.contains_key(id) {
                        marks.push((*at, *o));
                    }
                }
            }
        }
        marks.sort_by(|a, b| (a.0.n() * b.0.d()).cmp(&(b.0.n() * a.0.d())));
        let mut state = open.get(&st).copied().unwrap_or((0, number));
        // each line opens over none and closes one
        for &(_, o) in &marks {
            match (o, state.0) {
                (0, 0) if refuse => {
                    let kind = Refused::Ottava(Ottava::EndsNone { staff: st.clone() });
                    let said = refuse!(
                        kind,
                        "bar {number}: \\loco ends no ottava on {}.{}",
                        st.0,
                        st.1
                    );
                    return Err(said.bar(number));
                }
                (0, _) => state = (0, number),
                (_, 0) => state = (o, number),
                _ if refuse => {
                    let kind = Refused::Ottava(Ottava::OpensWhileOpen {
                        staff: st.clone(),
                        voice: None,
                        from_bar: state.1,
                    });
                    return Err(refuse!(
                        kind,
                        "bar {number}: an ottava opens on {}.{} while the one from bar {} is open (close it with \\loco)",
                        st.0,
                        st.1,
                        state.1
                    )
                    .bar(number));
                }
                _ => state = (o, number),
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
        let keys: Vec<VoiceKey> = voice_keys_placed(&doc.parts, bi)
            .into_iter()
            .filter(|k| (k.0.clone(), k.1) == st)
            .collect();
        let mut staff_ends: Vec<(MarkId, u8)> = Vec::new();
        for vk in keys {
            let items = voice_placed(&doc.parts, bi, &vk).expect("listed");
            for it in items {
                match it {
                    Item::Note(n) => {
                        let mut s = shift_at(doc.notes[*n].onset);
                        if let Some(&own) = voice_shift.get(n) {
                            if s != 0 && refuse {
                                let line = doc.text.note(*n);
                                return Err(refuse!(
                                    Refused::Ottava(Ottava::VoiceAndStaff),
                                    "bar {number}, line {line}: an ottava over {}.{}/{} and one over its staff at once",
                                    vk.0,
                                    vk.1,
                                    vk.2
                                )
                                .bar(number)
                                .voice(vk)
                                .line(line)
                                .note(*n));
                            }
                            s = own;
                        }
                        if s != 0 {
                            shifts.insert(*n, s);
                        }
                    }
                    Item::Dir(d) => {
                        if let DirKind::Octave(0) = d.kind {
                            if !ends.contains_key(&d.id) {
                                let size =
                                    sizes.iter().find(|(at, _)| *at == d.at).map_or(8, |s| s.1);
                                staff_ends.push((d.id, size));
                            }
                        }
                    }
                }
            }
        }
        open.insert(st, state);
        ends.extend(staff_ends);
    }
    Ok(Ottavas { shifts, ends })
}

/// Under a percussion clef a note has no pitch: it is written by its place on the staff, the
/// one a treble clef would give the pitch written. `percussion` says which staves are under one
/// as the bar starts, and is left as they are at its end.
pub(crate) fn place_unpitched(
    doc: &mut Score,
    bi: usize,
    percussion: &mut BTreeMap<(String, u8), bool>,
) {
    for (p, st, clef) in &doc.bars[bi].clefs {
        percussion.insert((p.clone(), *st), clef.sign == "percussion");
    }
    // the clef changes inside the bar, per staff by time
    let mut changes: BTreeMap<(String, u8), Vec<(Q, bool)>> = BTreeMap::new();
    for (vk, items) in voices_placed(&doc.parts, bi) {
        for it in items {
            if let Item::Dir(DirEv {
                kind: DirKind::Clef(c),
                at,
                ..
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
        v.sort_by(|a, b| (a.0.n() * b.0.d()).cmp(&(b.0.n() * a.0.d())));
    }
    for (vk, items) in voices_placed(&doc.parts, bi) {
        let st = (vk.0.clone(), vk.1);
        let before = percussion.get(&st).copied().unwrap_or(false);
        let mine = changes.get(&st);
        for it in items {
            if let Item::Note(n) = it {
                let onset = doc.notes[*n].onset;
                doc.derived[*n].unpitched = mine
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

/// Each syllable's place in its word (MusicXML's `single`, `begin`, `middle` or `end`): it
/// begins one unless the verse's syllable before it said the word goes on, and ends one unless
/// it says so itself. `words_on` is the verses whose word goes on as the bar starts, and is left
/// as at its end.
pub(crate) fn place_syllabic(score: &mut Score, bi: usize, words_on: &mut BTreeSet<VerseKey>) {
    for (vk, items) in voices_placed(&score.parts, bi) {
        for it in items {
            let Item::Note(n) = it else { continue };
            for (verse, syl) in &score.notes[*n].lyrics {
                let key = (vk.0.clone(), vk.1, vk.2, *verse);
                let syllabic = match (words_on.contains(&key), syl.continues) {
                    (false, false) => "single",
                    (false, true) => "begin",
                    (true, true) => "middle",
                    (true, false) => "end",
                };
                score.derived[*n].syllabic.insert(*verse, syllabic);
                if syl.continues {
                    words_on.insert(key);
                } else {
                    words_on.remove(&key);
                }
            }
        }
    }
}

/// A bar's lines of dashes numbered, in time order: each takes the lowest number no line open
/// in its part has (the number, and a `\--`'s side of the staff, are its marks'
/// [`DerivedMark`]s), and a `\--` ends the line its span starts at. At one moment a voice's
/// `\--` that ends a line its own voice or another of its staff opened goes first.
pub(crate) fn number_dashes(
    score: &mut Score,
    bi: usize,
    open: &mut BTreeMap<(VoiceKey, MarkId), (u8, bool)>,
) {
    type Open = BTreeMap<(VoiceKey, MarkId), (u8, bool)>;
    // (a line said alone, `--:open` or `\--:end`, is numbered apart: it opens and ends none)
    let alone = &score.lone_marks;
    let marks = marks_of(score, bi, |vk, _, d| match d.kind {
        _ if alone.contains(&d.id) => None,
        DirKind::Words {
            dashes: true,
            above,
            ..
        } => Some((vk.clone(), d.id, Some(above))),
        DirKind::DashesStop => Some((vk.clone(), d.id, None)),
        _ => None,
    });
    // the line a `\--` in `vk` would close: its own voice's, else one of its staff's
    let closed_by = |vk: &VoiceKey, open: &Open| -> Option<(VoiceKey, MarkId)> {
        let staff = |k: &&(VoiceKey, MarkId)| k.0 .0 == vk.0 && k.0 .1 == vk.1;
        let own = open.keys().find(|k| &k.0 == vk).cloned();
        own.or_else(|| open.keys().find(staff).cloned())
    };
    let mut derived: Vec<(MarkId, u8, Option<bool>)> = Vec::new();
    let spans = &score.spans;
    let numbered = in_order(
        Order::ByTime,
        marks,
        open,
        |m, open| m.2.is_none() && closed_by(&m.0, open).is_some(),
        |(vk, id, above), open| {
            match above {
                Some(above) => {
                    let used: Vec<u8> = open
                        .iter()
                        .filter(|(k, _)| k.0 .0 == vk.0)
                        .map(|(_, l)| l.0)
                        .collect();
                    if let Some(n) = (1..=16u8).find(|k| !used.contains(k)) {
                        open.insert((vk, id), (n, above));
                        derived.push((id, n, None));
                    }
                }
                None => {
                    // the line its span starts at (with no span, the one it would close)
                    let start = spans.of_mark(id).and_then(|s| match s.start {
                        Anchor::Mark(m) => Some(m),
                        _ => None,
                    });
                    let by_span = open.keys().find(|k| Some(k.1) == start).cloned();
                    let from = by_span.or_else(|| closed_by(&vk, open));
                    if let Some((k, up)) = from.and_then(|v| open.remove(&v)) {
                        derived.push((id, k, Some(up)));
                    }
                }
            }
            Ok(())
        },
    );
    debug_assert!(numbered.is_ok());
    for (id, k, up) in derived {
        let d = score.derived_marks.entry(id).or_default();
        d.dashes = Some(k);
        if let Some(up) = up {
            d.above = up;
        }
    }
}

/// The numbers MusicXML tells apart a part's slurs, hairpins, lines of dashes, ottava lines
/// and glissandos by. A reading program pairs each kind's starts and stops by number, some as
/// they come in the file and some by time, and the two orders differ wherever a part has more
/// than one voice: a voice's whole bar is written before the next voice's. So two of a kind
/// take the same number only where both orders agree that one is over before the other starts.
///
/// It reads the spans' kinds and ends, where each end's note or mark is written (its bar, its
/// voice's line as placed and its place there) and when it sounds (the onsets and the marks'
/// places, so the bars are to be derived first), and the bars' numbers (for its one refusal,
/// more than 16 of a kind open at once); never the numbers the spans have. So it may be run
/// again on a numbered score, and gives the same numbers where nothing it reads changed.
pub fn number_spans(doc: &mut Score) -> Result<()> {
    // where each note and each mark is written
    let (note_at, mark_at) = written_places(doc);
    let place = |a: &Anchor| -> Option<Written> {
        match a {
            Anchor::Mark(id) => mark_at.get(id).cloned(),
            a => note_at.get(&a.note()?).cloned(),
        }
    };
    // each kind apart, its spans in the order they were paired
    for (kind, what) in [
        (SpanKind::Slur, "slurs"),
        (SpanKind::TrillLine, "trill lines"),
        (SpanKind::Glissando, "glissandos"),
        (SpanKind::Hairpin, "hairpins"),
        (SpanKind::Dashes, "lines of dashes"),
        (SpanKind::Ottava, "ottava lines"),
    ] {
        let (which, pairs): (Vec<usize>, Vec<(Written, Written)>) = doc
            .spans
            .iter()
            .enumerate()
            .filter(|(_, s)| s.kind == kind)
            .filter_map(|(i, s)| Some((i, (place(&s.start)?, place(s.end.as_ref()?)?))))
            .unzip();
        let numbers = numbers_for(doc, &pairs, what)?;
        for (i, k) in which.into_iter().zip(numbers) {
            doc.spans.set_number(i, k);
        }
    }
    Ok(())
}

/// Where a note or a mark is written: the bar (its place among the bars), the voice, and its
/// place in the voice's line.
pub(crate) type Written = (usize, VoiceKey, usize);

/// A mark's moment (bar, time in it) and its place as written (bar, voice, item).
type Place = ((usize, Q), (usize, usize, usize));

fn place_of(doc: &Score, id: &Written) -> Place {
    let vi = voices_placed(&doc.parts, id.0)
        .position(|(k, _)| k == id.1)
        .unwrap_or(0);
    let at = match voice_placed(&doc.parts, id.0, &id.1).and_then(|v| v.get(id.2)) {
        Some(Item::Dir(d)) => d.at,
        Some(Item::Note(n)) => doc.notes[*n].onset,
        None => Q::ZERO,
    };
    ((id.0, at), (id.0, vi, id.2))
}

/// Whether the span `a` (its start's place and its end's) is over before `b` starts, by time
/// and as written (on one note an end is written before a start).
fn before(a: &(Place, Place), b: &(Place, Place)) -> bool {
    let no_later = |a: (usize, Q), b: (usize, Q)| a.0 < b.0 || a.0 == b.0 && a.1.le(b.1);
    no_later(a.1 .0, b.0 .0) && a.1 .1 <= b.0 .1 && a.1 .1 < b.1 .1 && a.0 .1 < b.0 .1.min(b.1 .1)
}

/// Where every note and every mark is written, as placed.
fn written_places(doc: &Score) -> (BTreeMap<usize, Written>, BTreeMap<MarkId, Written>) {
    let mut note_at: BTreeMap<usize, Written> = BTreeMap::new();
    let mut mark_at: BTreeMap<MarkId, Written> = BTreeMap::new();
    for bi in 0..doc.bars.len() {
        for (vk, items) in voices_placed(&doc.parts, bi) {
            for (ii, item) in items.iter().enumerate() {
                match item {
                    Item::Note(n) => note_at.insert(*n, (bi, vk.clone(), ii)),
                    Item::Dir(d) => mark_at.insert(d.id, (bi, vk.clone(), ii)),
                };
            }
        }
    }
    (note_at, mark_at)
}

/// The spans a file numbered keep their numbers, and `these` (spans an edit made, or whose
/// ends it moved) are numbered among them: each the lowest number that no other span of its
/// kind in its part holds which is not over, in time and as written, before it starts or the
/// other way round. A moved span keeps its own number where that is still free. Refused where
/// none from 1 to 16 is. ([`number_spans`] is the rule for a score with no file: it numbers
/// every span anew.)
pub fn number_spans_keeping(doc: &mut Score, these: &[SpanId], moved: &[SpanId]) -> Result<()> {
    let (note_at, mark_at) = written_places(doc);
    let place = |a: &Anchor| -> Option<Written> {
        match a {
            Anchor::Mark(id) => mark_at.get(id).cloned(),
            a => note_at.get(&a.note()?).cloned(),
        }
    };
    let ends = |s: &Span| Some((place(&s.start)?, place(s.end.as_ref()?)?));
    for &id in these {
        let Some(i) = doc.spans.index_of(id) else {
            continue;
        };
        let span = doc.spans.iter().nth(i).expect("there").clone();
        if matches!(span.kind, SpanKind::Tie(_)) {
            continue;
        }
        let Some(mine) = ends(&span) else { continue };
        let me = (place_of(doc, &mine.0), place_of(doc, &mine.1));
        let others: Vec<(u8, (Place, Place))> = doc
            .spans
            .iter()
            .enumerate()
            .filter(|(j, s)| *j != i && s.kind == span.kind)
            .filter_map(|(_, s)| {
                let (a, z) = ends(s)?;
                (a.1 .0 == mine.0 .1 .0).then(|| (s.number, (place_of(doc, &a), place_of(doc, &z))))
            })
            .collect();
        let free = |k: u8| {
            others
                .iter()
                .filter(|o| o.0 == k)
                .all(|o| before(&o.1, &me) || before(&me, &o.1))
        };
        let own = moved.contains(&id).then_some(span.number);
        let k = own
            .filter(|&k| free(k))
            .or_else(|| (1..=16u8).find(|&k| free(k)))
            .ok_or_else(|| {
                let number = doc.bars[mine.0 .0].number;
                let what = match span.kind {
                    SpanKind::Slur => "slurs",
                    SpanKind::TrillLine => "trill lines",
                    SpanKind::Glissando => "glissandos",
                    SpanKind::Hairpin => "hairpins",
                    SpanKind::Dashes => "lines of dashes",
                    _ => "ottava lines",
                };
                let kind = Refused::TooManyOpen { what };
                refuse!(kind, "bar {number}: more than 16 {what} open at once").bar(number)
            })?;
        doc.spans.set_number(i, k);
    }
    Ok(())
}

/// A number for each of `spans` (where each starts and ends), all of one kind: the lowest (1 to
/// 16) that no span of its part has which is not over, both in time and as written, before this
/// one starts or the other way round.
pub(crate) fn numbers_for(
    doc: &Score,
    spans: &[(Written, Written)],
    what: &'static str,
) -> Result<Vec<u8>> {
    let placed: Vec<(Place, Place)> = spans
        .iter()
        .map(|(a, z)| (place_of(doc, a), place_of(doc, z)))
        .collect();
    let mut order: Vec<usize> = (0..spans.len()).collect();
    order.sort_by(|&i, &j| {
        let (a, b) = (&placed[i].0, &placed[j].0);
        (a.0 .0)
            .cmp(&b.0 .0)
            .then((a.0 .1.n() * b.0 .1.d()).cmp(&(b.0 .1.n() * a.0 .1.d())))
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
            let number = doc.bars[placed[i].0 .0 .0].number;
            let kind = Refused::TooManyOpen { what };
            refuse!(kind, "bar {number}: more than 16 {what} open at once").bar(number)
        })?;
        numbers[i] = k;
        others.push(i);
    }
    Ok(numbers)
}

/// The alteration the key gives a step.
pub(crate) fn key_alter(fifths: i8, step: char) -> i8 {
    const SHARPS: [char; 7] = ['F', 'C', 'G', 'D', 'A', 'E', 'B'];
    // (a key of more than seven: its every line, as far as it goes; the readers close such a
    // measure, so nothing derived from it is written)
    let k = (fifths.unsigned_abs() as usize).min(SHARPS.len());
    if fifths > 0 {
        if SHARPS[..k].contains(&step) {
            return 1;
        }
    } else if fifths < 0 {
        let flats: Vec<char> = SHARPS.iter().rev().copied().collect();
        if flats[..k].contains(&step) {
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
pub(crate) fn place_accidentals(doc: &mut Score, bi: usize, keys: &mut Held<i8>) -> Result<()> {
    let mut by_staff: BTreeMap<(String, u8), Vec<usize>> = BTreeMap::new();
    let mut changes: BTreeMap<(String, u8), Vec<(Q, i8)>> = BTreeMap::new();
    for (vk, items) in voices_placed(&doc.parts, bi) {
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
                    ..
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
        changes.sort_by(|a, b| (a.0.n() * b.0.d()).cmp(&(b.0.n() * a.0.d())));
        if let Some(last) = changes.last() {
            keys.set(&Scope::Staff(st.0.clone(), st.1), last.1);
        }
        let mut changes = changes.into_iter().peekable();
        ns.sort_by(|a, b| {
            let (x, y) = (&doc.notes[*a], &doc.notes[*b]);
            let o = x.onset.n() * y.onset.d() - y.onset.n() * x.onset.d();
            o.cmp(&0)
                .then_with(|| y.grace.is_some().cmp(&x.grace.is_some()))
                .then(a.cmp(b))
        });
        let mut state: BTreeMap<(char, i8), i8> = BTreeMap::new();
        for n in ns {
            // (a tie onto another spelling, `~=`, lands on a note that shows its own)
            let respelt: Vec<bool> = match &doc.notes[n].kind {
                Kind::Pitches(ps) => ps.iter().map(|p| respelt_into(doc, n, p.key())).collect(),
                _ => Vec::new(),
            };
            let ev = &mut doc.notes[n];
            while let Some((_, f)) = changes.next_if(|c| c.0.le(ev.onset)) {
                fifths = f;
                state.clear();
            }
            let Kind::Pitches(ps) = &ev.kind else {
                continue;
            };
            if fifths.unsigned_abs() > 7 {
                let number = doc.bars[bi].number;
                return Err(refuse!(
                    Refused::Internal,
                    "bar {number}: a key of {fifths} fifths has no accidentals to derive"
                )
                .bar(number));
            }
            let der = &mut doc.derived[n];
            if der.unpitched {
                continue;
            }
            let mut accs = Vec::new();
            let mut sets = Vec::new();
            for (k, p) in ps.iter().enumerate() {
                // the line or space it is printed on: as written (under an ottava line, not
                // where it sounds)
                let line = (p.step, p.octave);
                let now = state
                    .get(&line)
                    .copied()
                    .unwrap_or_else(|| key_alter(fifths, p.step));
                let tied_over = (doc.spans.tied_into(n, p.key(), TIED) && !respelt[k]) || p.tie_end;
                let show = if p.drawn.accidental_hidden {
                    false
                } else if tied_over {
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
            der.accidentals = accs;
        }
    }
    Ok(())
}

/// Whether a tie from another spelling of the pitch (`~=`) lands on this pitch of note `n`.
pub(crate) fn respelt_into(doc: &Score, n: usize, key: PitchKey) -> bool {
    doc.spans
        .ending(n, SpanKind::Tie(TieWay::Next))
        .filter(|s| s.end == Some(Anchor::Pitch(n, key)))
        .any(|s| match s.start {
            Anchor::Pitch(a, k) => match &doc.notes[a].kind {
                Kind::Pitches(ps) => ps.iter().any(|p| p.respelt && p.key() == k) && k.0 != key.0,
                _ => false,
            },
            _ => false,
        })
}

pub(crate) fn beams_of(base: u32) -> usize {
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
pub(crate) fn place_beams(doc: &mut Score, bi: usize, time: &Held<Time>) {
    for (vk, items) in voices_placed(&doc.parts, bi) {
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
                let g_end = Q::new(g * group.n(), group.d()).add(group);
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
                doc.derived[n].beams = std::mem::take(&mut marks[k]);
            }
        }
    }
}

/// Two voices on a staff: the first's stems up, the second's down.
pub(crate) fn place_stems(doc: &mut Score, bi: usize) {
    let mut count: BTreeMap<(String, u8), Vec<u8>> = BTreeMap::new();
    for (vk, items) in voices_placed(&doc.parts, bi) {
        let written = items
            .iter()
            .any(|i| matches!(i, Item::Note(n) if matches!(doc.notes[*n].kind, Kind::Pitches(_))));
        if written {
            count.entry((vk.0.clone(), vk.1)).or_default().push(vk.2);
        }
    }
    for (vk, items) in voices_placed(&doc.parts, bi) {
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
                doc.derived[*n].stem = Some(if up { "up" } else { "down" });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fmn;

    const HEAD: &str = "title: T\npart V \"Voice\" voice\nkey 0 major\ntime 2/4\n";

    fn compiled(body: &str) -> Score {
        let (score, _) = fmn::parse(&format!("{HEAD}{body}")).unwrap_or_else(|e| panic!("{e:#}"));
        score
    }

    /// The `i`th note of the voice's line in bar `bi`.
    fn note(score: &Score, bi: usize, i: usize) -> EventId {
        let vk: VoiceKey = ("V".into(), 1, 1);
        let notes = score
            .voice(bi, &vk)
            .unwrap()
            .iter()
            .filter_map(|it| match it {
                Item::Note(n) => Some(*n),
                Item::Dir(_) => None,
            });
        notes.into_iter().nth(i).unwrap()
    }

    #[test]
    fn a_tie_hides_the_accidental_of_the_note_it_lands_on_while_it_is_there() {
        let mut score = compiled("bar 1\nV: fs4/2~\nbar 2\nV: fs4/2\n");
        let n = note(&score, 1, 0);
        assert_eq!(score.derived[n].accidentals, vec![None]);
        // the tie taken away, and its bar derived again: the sharp shows
        score.spans.retain(|s| !matches!(s.kind, SpanKind::Tie(_)));
        assert_eq!(derive_from(&mut score, 1, 1).unwrap(), 1..2);
        assert_eq!(score.derived[n].accidentals, vec![Some((1, false))]);
    }

    #[test]
    fn a_key_changed_in_the_header_is_derived_through_the_bars_it_reaches() {
        let mut score = compiled("bar 1\nV: c4/2\nbar 2\nV: fs4/2\n");
        let n = note(&score, 1, 0);
        assert_eq!(score.derived[n].accidentals, vec![Some((1, false))]);
        score.key = (1, "major".into());
        // bar 1 hands on another key, so bar 2 is derived too
        assert_eq!(derive_from(&mut score, 0, 0).unwrap(), 0..2);
        assert_eq!(score.derived[n].accidentals, vec![None]);
        assert_eq!(*score.carries[1].key.of("V", 1), 1);
    }

    #[test]
    fn deriving_stops_at_the_first_bar_that_hands_on_what_it_did() {
        let mut score = compiled("bar 1\nV: c4/2\nbar 2\nV: d4/2\nbar 3\nV: e4/2\n");
        let notes = score.notes.len();
        assert_eq!(derive_from(&mut score, 0, 0).unwrap(), 0..1);
        assert_eq!(derive_from(&mut score, 1, 1).unwrap(), 1..2);
        // (unless told to go on)
        assert_eq!(derive_from(&mut score, 0, 1).unwrap(), 0..2);
        // a note changed in bar 2 says nothing bar 3 inherits
        let n = note(&score, 1, 0);
        if let Kind::Pitches(ps) = &mut score.notes[n].kind {
            ps[0].alter = 1;
        }
        assert_eq!(derive_from(&mut score, 1, 1).unwrap(), 1..2);
        assert_eq!(score.derived[n].accidentals, vec![Some((1, false))]);
        assert_eq!(score.notes.len(), notes);
        assert_eq!(score.carries.len(), 3);
    }

    #[test]
    fn the_fill_says_what_each_voice_lasts_and_should() {
        let mut score = compiled("bar 1\nV: c4/2\nbar 2\nV: d4/4 e4/4\n");
        let fills = fill(&score, 1, &score.carries[0]);
        assert_eq!(fills.len(), 1);
        assert_eq!((fills[0].has, fills[0].wants), (Q::new(2, 1), Q::new(2, 1)));
        // a quarter taken out of bar 2: the voice is a quarter short
        let n = note(&score, 1, 1);
        score.notes[n].base = 8;
        let fills = fill(&score, 1, &score.carries[0]);
        assert_eq!(fills[0].voice, ("V".to_string(), 1, 1));
        assert_eq!((fills[0].has, fills[0].wants), (Q::new(3, 2), Q::new(2, 1)));
    }

    #[test]
    fn a_score_derived_from_nothing_derived_is_the_compiled_one() {
        // an ottava line across the bar line with a tie out of it, a syllable held, a grace
        // note's tie that lands
        let body = "bar 1\nV: c5/8( d5) \\8va e5/4~\nV lyrics: glo- ri- a\nbar 2\nV: e5/4 \\loco f5/8 g:a4/16~ a4/8\nV lyrics: _ men\n";
        let score = compiled(body);
        let out = crate::musicxml::write(&score).unwrap();
        let mut anew = score.clone();
        anew.derived = vec![Derived::default(); anew.notes.len()];
        anew.derived_marks.clear();
        anew.carries.clear();
        for n in &mut anew.notes {
            (n.onset, n.dur) = (Q::ZERO, Q::ZERO);
        }
        derive_all(&mut anew).unwrap();
        assert_eq!(crate::musicxml::write(&anew).unwrap(), out);
        assert_eq!(anew.carries, score.carries);
        assert_eq!(crate::said::dump(&anew), crate::said::dump(&score));
    }
}
