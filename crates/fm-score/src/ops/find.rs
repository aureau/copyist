//! Finding what an operation names, and saying where it is.

use super::{refused, Place};
use crate::model::*;
use crate::refusal::{Edit as Refused, Refusal, Result};
use crate::Q;
use std::collections::BTreeMap;

/// Where a note or a mark is in the said lines: its part (by index), its bar, its line (staff,
/// voice) and its place in the line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Loc {
    pub(crate) part: usize,
    pub(crate) bar: usize,
    pub(crate) line: (u8, u8),
    pub(crate) index: usize,
}

impl Loc {
    /// Its voice, by name.
    pub(crate) fn voice(&self, s: &Score) -> VoiceKey {
        let part = s
            .parts
            .get(self.part)
            .map_or_else(String::new, |p| p.id.clone());
        (part, self.line.0, self.line.1)
    }
}

/// The refusal of an operation that finds the score otherwise than it was found a moment
/// before (a line, a note or a mark no longer where it was): the score is not changed.
pub(crate) fn not_there(what: &str) -> Refusal {
    let said = format!("the edit found no {what} where the score had it a moment before");
    refused(Refused::NoSuchPlace, said)
}

/// Where note `ev` is said, if it is in a said line.
pub(crate) fn find_event(s: &Score, ev: EventId) -> Option<Loc> {
    find(s, |it| matches!(it, Item::Note(n) if *n == ev))
}

/// Where mark `id` is said.
pub(crate) fn find_mark(s: &Score, id: MarkId) -> Option<Loc> {
    find(s, |it| matches!(it, Item::Dir(d) if d.id == id))
}

fn find(s: &Score, is: impl Fn(&Item) -> bool) -> Option<Loc> {
    for (pi, p) in s.parts.iter().enumerate() {
        for (bi, m) in p.measures.iter().enumerate() {
            for (&line, items) in &m.voices {
                if let Some(index) = items.iter().position(&is) {
                    return Some(Loc {
                        part: pi,
                        bar: bi,
                        line,
                        index,
                    });
                }
            }
        }
    }
    None
}

/// Where a span's end is said.
pub(crate) fn anchor_loc(s: &Score, a: &Anchor) -> Option<Loc> {
    match a {
        Anchor::Mark(id) => find_mark(s, *id),
        a => find_event(s, a.note()?),
    }
}

/// Note `ev`'s place, or the refusal: no such note.
pub(crate) fn event(s: &Score, ev: EventId) -> Result<Loc> {
    find_event(s, ev).ok_or_else(|| {
        let said = format!("there is no note {ev} in the score");
        refused(Refused::NoSuchEvent { ev }, said)
    })
}

/// Mark `id`'s place, or the refusal: no such mark.
pub(crate) fn mark(s: &Score, id: MarkId) -> Result<Loc> {
    find_mark(s, id).ok_or_else(|| {
        let said = format!("there is no mark {} in the score", id.0);
        refused(Refused::NoSuchMark { mark: id }, said)
    })
}

/// The line a place is in (nothing where there is none).
pub(crate) fn line<'a>(s: &'a Score, loc: &Loc) -> &'a [Item] {
    s.parts
        .get(loc.part)
        .and_then(|p| p.measures.get(loc.bar))
        .and_then(|m| m.voices.get(&loc.line))
        .map_or(&[], Vec::as_slice)
}

/// What stands at a place, if anything.
pub(crate) fn item<'a>(s: &'a Score, loc: &Loc) -> Option<&'a Item> {
    line(s, loc).get(loc.index)
}

/// The line a place is in, to change: or the refusal, where there is none.
pub(crate) fn line_mut<'a>(s: &'a mut Score, loc: &Loc) -> Result<&'a mut Vec<Item>> {
    s.parts
        .get_mut(loc.part)
        .and_then(|p| p.measures.get_mut(loc.bar))
        .and_then(|m| m.voices.get_mut(&loc.line))
        .ok_or_else(|| not_there("voice's line"))
}

/// `it` put in a place's line at `i` (at most its length).
pub(crate) fn insert_at(s: &mut Score, loc: &Loc, i: usize, it: Item) -> Result<()> {
    let items = line_mut(s, loc)?;
    if i > items.len() {
        return Err(not_there("place in a voice's line"));
    }
    items.insert(i, it);
    Ok(())
}

/// What stands at a place taken out of its line.
pub(crate) fn remove_at(s: &mut Score, loc: &Loc) -> Result<Item> {
    let items = line_mut(s, loc)?;
    if loc.index >= items.len() {
        return Err(not_there("note or mark"));
    }
    Ok(items.remove(loc.index))
}

/// What stands at a place, to change: or the refusal, where nothing does.
pub(crate) fn item_mut<'a>(s: &'a mut Score, loc: &Loc) -> Result<&'a mut Item> {
    line_mut(s, loc)?
        .get_mut(loc.index)
        .ok_or_else(|| not_there("note or mark"))
}

/// A line taken out of its measure where it holds nothing any more: a staff with no line rests.
pub(crate) fn drop_if_empty(s: &mut Score, part: usize, bar: usize, line: (u8, u8)) {
    let Some(m) = s.parts.get_mut(part).and_then(|p| p.measures.get_mut(bar)) else {
        return;
    };
    if m.voices.get(&line).is_some_and(Vec::is_empty) {
        m.voices.remove(&line);
    }
}

/// The bar's number as its text says it.
pub(crate) fn number(s: &Score, bar: usize) -> i64 {
    s.bars.get(bar).map_or(bar as i64, |f| f.number)
}

/// A refusal at a note: its bar, voice and id.
pub(crate) fn at_note(r: Refusal, s: &Score, loc: &Loc, ev: EventId) -> Refusal {
    r.bar(number(s, loc.bar)).voice(loc.voice(s)).note(ev)
}

/// "first", "second", ... "10th".
pub(crate) fn ordinal(i: usize) -> String {
    const WORDS: [&str; 9] = [
        "first", "second", "third", "fourth", "fifth", "sixth", "seventh", "eighth", "ninth",
    ];
    match WORDS.get(i) {
        Some(w) => (*w).to_owned(),
        None => format!("{}th", i + 1),
    }
}

/// A note as a person names it: "bar 64's first note" (its place among the notes of its
/// voice's line; "last" where it is the last of several).
pub(crate) fn note_words(s: &Score, loc: &Loc) -> String {
    let items = line(s, loc);
    let notes: Vec<usize> = items
        .iter()
        .enumerate()
        .filter(|(_, it)| matches!(it, Item::Note(_)))
        .map(|(i, _)| i)
        .collect();
    let k = notes.iter().position(|&i| i == loc.index).unwrap_or(0);
    let which = if k + 1 == notes.len() && k > 0 {
        "last".to_owned()
    } else {
        ordinal(k)
    };
    format!("bar {}'s {which} note", number(s, loc.bar))
}

/// A pitch's name: `c5`, `fs4`.
pub(crate) fn pitch_name(k: PitchKey) -> String {
    crate::fmn::place::pitch_name(k)
}

/// The notes of a line, by id, in order.
pub(crate) fn notes_in(items: &[Item]) -> Vec<EventId> {
    items
        .iter()
        .filter_map(|it| match it {
            Item::Note(n) => Some(*n),
            Item::Dir(_) => None,
        })
        .collect()
}

/// A note, rest or space with nothing on it.
pub(crate) fn blank(kind: Kind, base: u32, dots: u32) -> NoteEv {
    NoteEv {
        kind,
        base,
        dots,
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

/// A note put in the score's arena: its new id.
pub(crate) fn new_note(s: &mut Score, ev: NoteEv) -> EventId {
    let n = s.notes.len();
    s.notes.push(ev);
    if s.text.notes.len() == n {
        s.text.notes.push(0);
    }
    s.derived.resize_with(s.notes.len(), Derived::default);
    n
}

/// A note gone from every line: its slot stays (an id is never given again) and lasts nothing,
/// so nothing counts it; its span ends said alone ([`Score::lone_notes`]) go with it.
pub(crate) fn tombstone(s: &mut Score, n: EventId) {
    if let Some(ev) = s.notes.get_mut(n) {
        ev.onset = Q::ZERO;
        ev.dur = Q::ZERO;
    }
    s.lone_notes.remove(&n);
}

/// A rest not printed (`-hidden`) left carrying no mark and no slur's end: time with nothing
/// written (`s`), as `.fmn` has it ("one with none is `s`"), "hidden" dropped.
pub(crate) fn unhide_bare(s: &mut Score, n: EventId) {
    let lone = s
        .lone_notes
        .get(&n)
        .is_some_and(|l| l.slur_opens + l.slur_ends > 0);
    let Some(ev) = s.notes.get_mut(n) else {
        return;
    };
    let hidden = ev.articulations.iter().any(|a| a == "hidden");
    if hidden && ev.kind == Kind::Rest && !lone && !crate::fmn::parse::hidden_carries(ev) {
        ev.articulations.retain(|a| a != "hidden");
        ev.kind = Kind::Space;
    }
}

/// A mark gone from the score: what is said of it by its id goes with it (its bracket, its
/// fretboard, its being said alone, its name, a dynamic's loudness).
pub(crate) fn forget_mark(s: &mut Score, id: MarkId) {
    s.brackets.remove(&id);
    s.fretboards.remove(&id);
    s.lone_marks.remove(&id);
    s.dash_names.remove(&id);
    s.loudness.remove(&id);
}

/// What is said of mark `from` by its id, said of mark `to` instead (a mark of a text parsed
/// anew that takes the id of the mark that was there).
pub(crate) fn rename_mark(s: &mut Score, from: MarkId, to: MarkId) {
    forget_mark(s, to);
    if let Some(b) = s.brackets.remove(&from) {
        s.brackets.insert(to, b);
    }
    if let Some(f) = s.fretboards.remove(&from) {
        s.fretboards.insert(to, f);
    }
    if s.lone_marks.remove(&from) {
        s.lone_marks.insert(to);
    }
    if let Some(k) = s.dash_names.remove(&from) {
        s.dash_names.insert(to, k);
    }
    if let Some(l) = s.loudness.remove(&from) {
        s.loudness.insert(to, l);
    }
}

/// The next note of a voice after `loc` that a tie or a glissando out of it lands on: not a
/// grace note, not time with nothing written; in its own line, else in its voice's line in the
/// next bar.
pub(crate) fn next_in_voice(s: &Score, loc: &Loc) -> Option<(Loc, EventId)> {
    let takes = |n: EventId| {
        s.notes
            .get(n)
            .is_some_and(|ev| ev.grace.is_none() && ev.kind != Kind::Space)
    };
    let items = line(s, loc);
    for (i, it) in items.iter().enumerate().skip(loc.index + 1) {
        if let Item::Note(n) = it {
            if takes(*n) {
                let at = Loc {
                    index: i,
                    ..loc.clone()
                };
                return Some((at, *n));
            }
        }
    }
    let next = s.parts.get(loc.part)?.measures.get(loc.bar + 1)?;
    let items = next.voices.get(&loc.line)?;
    for (i, it) in items.iter().enumerate() {
        if let Item::Note(n) = it {
            if takes(*n) {
                let at = Loc {
                    part: loc.part,
                    bar: loc.bar + 1,
                    line: loc.line,
                    index: i,
                };
                return Some((at, *n));
            }
        }
    }
    None
}

/// When a note or mark is: (its bar, its time in the bar).
pub(crate) fn when(s: &Score, loc: &Loc) -> (usize, Q) {
    let at = match item(s, loc) {
        Some(Item::Note(n)) => s.notes.get(*n).map_or(Q::ZERO, |ev| ev.onset),
        Some(Item::Dir(d)) => d.at,
        None => Q::ZERO,
    };
    (loc.bar, at)
}

/// Whether `a` is earlier than `b`.
pub(crate) fn earlier(a: (usize, Q), b: (usize, Q)) -> bool {
    a.0 < b.0 || a.0 == b.0 && a.1.lt(b.1)
}

/// The fifths of the key in force on a staff as bar `bar` starts.
pub(crate) fn fifths(s: &Score, bar: usize, part: &str, staff: u8) -> Result<i8> {
    let mut key = super::carry_before(s, bar)?.key;
    let frame = s.bars.get(bar).ok_or_else(|| not_there("bar"))?;
    let own = crate::derive::fifths_of(&frame.own_keys);
    key.take(frame.key.as_ref().map(|k| &k.0), &own);
    Ok(*key.of(part, staff))
}

/// Where a place is: (part, bar, line, index to put something at), the line made empty where
/// the bar has none. `note`: a note is put (before a note it goes before the marks that stand
/// before it).
pub(crate) fn resolve(s: &mut Score, at: &Place, note: bool) -> Result<Loc> {
    match at {
        Place::Before(ev) | Place::After(ev) => {
            let mut loc = event(s, *ev)?;
            if matches!(at, Place::After(_)) {
                loc.index += 1;
            } else if note {
                let items = line(s, &loc);
                while loc.index > 0 && matches!(items.get(loc.index - 1), Some(Item::Dir(_))) {
                    loc.index -= 1;
                }
            }
            Ok(loc)
        }
        Place::Start { bar, voice } | Place::End { bar, voice } => {
            let part = s.parts.iter().position(|p| p.id == voice.0);
            let ok = |p: &Part| (1..=p.staves).contains(&voice.1) && (1..=4).contains(&voice.2);
            let part = part
                .filter(|&p| ok(&s.parts[p]) && *bar < s.bars.len())
                .ok_or_else(|| {
                    let said = format!(
                        "there is no voice {}.{}/{} in bar {bar}",
                        voice.0, voice.1, voice.2
                    );
                    refused(Refused::NoSuchPlace, said)
                })?;
            let line = (voice.1, voice.2);
            let m = s.parts[part]
                .measures
                .get_mut(*bar)
                .ok_or_else(|| not_there("measure"))?;
            let items = m.voices.entry(line).or_default();
            let index = match at {
                Place::Start { .. } => 0,
                _ => items.len(),
            };
            Ok(Loc {
                part,
                bar: *bar,
                line,
                index,
            })
        }
    }
}

/// A note's pitches, and those at `note` (all where `None`) by their index there: or the
/// refusal: a rest has none, a chord
/// has no such pitch.
pub(crate) fn pitches(
    s: &Score,
    loc: &Loc,
    ev: EventId,
    note: Option<u8>,
) -> Result<(Vec<Pitch>, Vec<usize>)> {
    let Some(Kind::Pitches(ps)) = s.notes.get(ev).map(|e| &e.kind) else {
        let said = format!("{} is not a note: it has no pitch", note_words(s, loc));
        return Err(at_note(refused(Refused::Pitch, said), s, loc, ev));
    };
    let which = match note {
        None => Ok((0..ps.len()).collect()),
        Some(i) if (i as usize) < ps.len() => Ok(vec![i as usize]),
        Some(i) => {
            let said = format!(
                "{} has {} pitch(es), not a pitch {}",
                note_words(s, loc),
                ps.len(),
                u32::from(i) + 1
            );
            Err(at_note(refused(Refused::NoSuchPlace, said), s, loc, ev))
        }
    };
    Ok((ps.clone(), which?))
}

/// Whether a pitch of a note is an end of a tie (out of it or into it).
pub(crate) fn is_tied(s: &Score, ev: EventId, p: &Pitch) -> bool {
    let key = p.key();
    p.tie
        || s.spans
            .tied_into(ev, key, &[TieWay::Next, TieWay::Held, TieWay::FromGrace])
        || s.spans
            .iter()
            .any(|sp| matches!(sp.kind, SpanKind::Tie(_)) && sp.start == Anchor::Pitch(ev, key))
}

/// The refusal of a change that would part a tied note from its tie.
pub(crate) fn tied_refusal(s: &Score, loc: &Loc, ev: EventId) -> Refusal {
    let said = format!(
        "{} is tied: take its tie off before its pitch or its place changes",
        note_words(s, loc)
    );
    at_note(refused(Refused::Tied, said), s, loc, ev)
}

/// Whether a pitch is one `.fmn` says (octaves 0 to 9, at most two sharps or flats).
pub(crate) fn in_range(p: &Pitch) -> bool {
    (0..=9).contains(&p.octave) && (-2..=2).contains(&p.alter) && "CDEFGAB".contains(p.step)
}
