//! The operations on notes: their values, pitches, places, voices, sizes and tuplets.

use super::find::*;
use super::{joins, plain_value, refused, Grace, Lost, New, Place, Record, Size};
use crate::derive::key_alter;
use crate::model::*;
use crate::refusal::{Edit as Refused, Result};
use crate::Q;

const STEPS: &str = "CDEFGAB";

/// A note's written value set.
pub(super) fn set_value(s: &mut Score, rec: &mut Record, ev: EventId, base: u32) -> Result<()> {
    let loc = event(s, ev)?;
    if !plain_value(base, s.notes[ev].dots) {
        let said =
            format!("a note's value is 1, 2, 4, ... 128 (a whole note to a 128th), not {base}");
        return Err(at_note(refused(Refused::Value, said), s, &loc, ev));
    }
    rec.touch(s, loc.part, loc.bar)?;
    s.notes[ev].base = base;
    Ok(())
}

/// A dot on a note with none; none on a dotted note.
pub(super) fn toggle_dot(s: &mut Score, rec: &mut Record, ev: EventId) -> Result<()> {
    let loc = event(s, ev)?;
    rec.touch(s, loc.part, loc.bar)?;
    let n = &mut s.notes[ev];
    n.dots = if n.dots > 0 { 0 } else { 1 };
    Ok(())
}

/// Each pitch named moved `by` steps of the scale, its accidental kept against the key.
pub(super) fn step(
    s: &mut Score,
    rec: &mut Record,
    ev: EventId,
    note: Option<u8>,
    by: i32,
) -> Result<()> {
    let loc = event(s, ev)?;
    let (ps, which) = pitches(s, &loc, ev, note)?;
    let staff = s.notes[ev].on_staff.unwrap_or(loc.line.0);
    let f = fifths(s, loc.bar, &s.parts[loc.part].id.clone(), staff)?;
    if !(-7..=7).contains(&f) {
        let said = format!(
            "{} is in a key of {f} fifths, which no scale has: its steps are not known",
            note_words(s, &loc)
        );
        return Err(at_note(refused(Refused::Pitch, said), s, &loc, ev));
    }
    repitch(s, rec, &loc, ev, &ps, &which, |p| {
        // (a step no scale has stays where it is, and is refused as out of range)
        let Some(i) = STEPS.find(p.step) else {
            return Pitch { step: '?', ..*p };
        };
        let total = i as i64 + i64::from(by) + 7 * i64::from(p.octave);
        let step = char::from(STEPS.as_bytes()[total.rem_euclid(7) as usize]);
        let alter = key_alter(f, step)
            .saturating_add(p.alter)
            .saturating_sub(key_alter(f, p.step));
        Pitch {
            step,
            alter,
            octave: total.div_euclid(7).clamp(-1, 99) as i8,
            ..*p
        }
    })
}

/// Each pitch named sharpened (`by` above 0) or flattened.
pub(super) fn alter(
    s: &mut Score,
    rec: &mut Record,
    ev: EventId,
    note: Option<u8>,
    by: i8,
) -> Result<()> {
    let loc = event(s, ev)?;
    let (ps, which) = pitches(s, &loc, ev, note)?;
    repitch(s, rec, &loc, ev, &ps, &which, |p| Pitch {
        alter: p.alter.saturating_add(by),
        ..*p
    })
}

/// Every pitch of a note moved `by` octaves.
pub(super) fn octave(s: &mut Score, rec: &mut Record, ev: EventId, by: i8) -> Result<()> {
    let loc = event(s, ev)?;
    let (ps, which) = pitches(s, &loc, ev, None)?;
    // (a shift past what an octave can hold is out of range)
    repitch(s, rec, &loc, ev, &ps, &which, |p| {
        match p.octave.checked_add(by) {
            Some(_) => p.shifted(by),
            None => Pitch {
                octave: i8::MAX,
                ..*p
            },
        }
    })
}

/// The pitches at `which` changed by `to`: refused where one is tied, or where one falls out of
/// the language's range or onto a pitch the chord has already.
#[allow(clippy::too_many_arguments)]
fn repitch(
    s: &mut Score,
    rec: &mut Record,
    loc: &Loc,
    ev: EventId,
    ps: &[Pitch],
    which: &[usize],
    to: impl Fn(&Pitch) -> Pitch,
) -> Result<()> {
    let mut new = ps.to_vec();
    for &i in which {
        let (Some(p), Some(slot)) = (ps.get(i), new.get_mut(i)) else {
            return Err(not_there("pitch"));
        };
        if is_tied(s, ev, p) {
            return Err(tied_refusal(s, loc, ev));
        }
        *slot = to(p);
        if !in_range(slot) {
            let said = format!(
                "{} would be out of the range .fmn says (octaves 0 to 9, at most two sharps or flats)",
                note_words(s, loc)
            );
            return Err(at_note(refused(Refused::Pitch, said), s, loc, ev));
        }
    }
    let keys: Vec<PitchKey> = new.iter().map(Pitch::key).collect();
    if (1..keys.len()).any(|i| keys[..i].contains(&keys[i])) {
        let said = format!("{} would have one pitch twice", note_words(s, loc));
        return Err(at_note(refused(Refused::Pitch, said), s, loc, ev));
    }
    rec.touch(s, loc.part, loc.bar)?;
    s.notes[ev].kind = Kind::Pitches(new);
    Ok(())
}

/// A new note, rest or space put at a place. Inside a tuplet (between two of its notes) it is
/// one of the tuplet's.
pub(super) fn insert(s: &mut Score, rec: &mut Record, at: Place, what: New) -> Result<()> {
    let New { kind, base, dots } = what;
    if !plain_value(base, dots) {
        let said = format!("a note's value is 1, 2, 4, ... 128 with up to two dots, not {base}");
        return Err(refused(Refused::Value, said));
    }
    if let Kind::Pitches(ps) = &kind {
        if ps.is_empty() || ps.iter().any(|p| !in_range(p)) {
            let said =
                "a new note has pitches .fmn says (octaves 0 to 9, at most two sharps or flats)";
            return Err(refused(Refused::Pitch, said));
        }
        if ps.iter().any(|p| p.tie || p.held) {
            let said = "a new note comes untied: its tie is made by Tie";
            return Err(refused(Refused::Tie, said));
        }
    }
    let before = s.clone();
    let loc = resolve(s, &at, true)?;
    if let Err(e) = rec.touch(s, loc.part, loc.bar) {
        *s = before;
        return Err(e);
    }
    let mut ev = blank(kind, base, dots);
    // (within a tuplet: between two notes of its group)
    let items = line(s, &loc);
    let cut = loc.index.min(items.len());
    let notes_before: Vec<EventId> = notes_in(&items[..cut]);
    let notes_after: Vec<EventId> = notes_in(&items[cut..]);
    let real = |n: &&EventId| s.notes[**n].grace.is_none();
    if let (Some(&a), Some(&z)) = (
        notes_before.iter().rev().find(real),
        notes_after.iter().find(real),
    ) {
        let (ta, tz) = (&s.notes[a].tuplets, &s.notes[z].tuplets);
        for (x, y) in ta.iter().zip(tz) {
            if (x.0, x.1) != (y.0, y.1) || x.3 || y.2 {
                break;
            }
            ev.tuplets.push((x.0, x.1, false, false));
        }
    }
    let n = new_note(s, ev);
    insert_at(s, &loc, loc.index, Item::Note(n))?;
    rec.event = Some(n);
    Ok(())
}

/// A note taken out of its line, with every span with an end on it (each is lost) and its
/// syllables (lost too). A tie into it goes, and the note before it is no longer tied.
pub(super) fn delete(s: &mut Score, rec: &mut Record, ev: EventId) -> Result<()> {
    let loc = event(s, ev)?;
    rec.touch(s, loc.part, loc.bar)?;
    for id in s.spans.on_note(ev) {
        joins::take_away(s, rec, id, true)?;
    }
    let loc = event(s, ev)?;
    for (verse, syl) in &s.notes[ev].lyrics {
        rec.lost.push(Lost::Syllable {
            bar: loc.bar,
            verse: *verse,
            text: syl.text.clone(),
        });
    }
    remove_at(s, &loc)?;
    drop_if_empty(s, loc.part, loc.bar, loc.line);
    tombstone(s, ev);
    Ok(())
}

/// A pitch added to a note; a rest becomes a note.
pub(super) fn add_note(s: &mut Score, rec: &mut Record, ev: EventId, pitch: Pitch) -> Result<()> {
    let loc = event(s, ev)?;
    if !in_range(&pitch) {
        let said = "a pitch .fmn says has octaves 0 to 9 and at most two sharps or flats";
        return Err(at_note(refused(Refused::Pitch, said), s, &loc, ev));
    }
    if pitch.tie || pitch.held {
        let said = "a new pitch comes untied: its tie is made by Tie";
        return Err(at_note(refused(Refused::Tie, said), s, &loc, ev));
    }
    let new = match &s.notes[ev].kind {
        Kind::Pitches(ps) if ps.iter().any(|p| p.key() == pitch.key()) => {
            let said = format!("{} has {} already", note_words(s, &loc), pitch.name());
            return Err(at_note(refused(Refused::Pitch, said), s, &loc, ev));
        }
        Kind::Pitches(ps) => {
            let mut ps = ps.clone();
            ps.push(pitch);
            ps
        }
        Kind::Rest => vec![pitch],
        Kind::BarRest | Kind::Space => {
            let said = format!(
                "{} is a whole bar's rest or time with nothing written: insert a note instead",
                note_words(s, &loc)
            );
            return Err(at_note(refused(Refused::Pitch, said), s, &loc, ev));
        }
    };
    rec.touch(s, loc.part, loc.bar)?;
    s.notes[ev].kind = Kind::Pitches(new);
    Ok(())
}

/// One pitch taken out of a chord, with the ties on it (lost).
pub(super) fn remove_note(s: &mut Score, rec: &mut Record, ev: EventId, note: u8) -> Result<()> {
    let loc = event(s, ev)?;
    let (ps, which) = pitches(s, &loc, ev, Some(note))?;
    if ps.len() == 1 {
        let said = format!(
            "{} has one pitch: delete the note, or make it a rest, instead",
            note_words(s, &loc)
        );
        return Err(at_note(refused(Refused::Pitch, said), s, &loc, ev));
    }
    let Some((i, key)) = which.first().and_then(|&i| Some((i, ps.get(i)?.key()))) else {
        return Err(not_there("pitch"));
    };
    rec.touch(s, loc.part, loc.bar)?;
    let ties: Vec<SpanId> = s
        .spans
        .with_ids()
        .filter(|(_, sp)| {
            matches!(sp.kind, SpanKind::Tie(_))
                && (sp.start == Anchor::Pitch(ev, key) || sp.end == Some(Anchor::Pitch(ev, key)))
        })
        .map(|(id, _)| id)
        .collect();
    for id in ties {
        joins::take_away(s, rec, id, true)?;
    }
    let n = &mut s.notes[ev];
    let Kind::Pitches(ps) = &mut n.kind else {
        return Err(not_there("pitch"));
    };
    if i < ps.len() {
        ps.remove(i);
    }
    if n.fingers.len() == ps.len() + 1 && i < n.fingers.len() {
        n.fingers.remove(i);
    }
    Ok(())
}

/// The notes from `first` to `last` of a line made a tuplet (inside any they are in already).
pub(super) fn tuplet(
    s: &mut Score,
    rec: &mut Record,
    first: EventId,
    last: EventId,
    ratio: (u32, u32),
) -> Result<()> {
    let a = event(s, first)?;
    let z = event(s, last)?;
    let (actual, normal) = ratio;
    if actual == 0 || normal == 0 || actual == normal || actual > 64 || normal > 64 {
        let said = format!("{actual}:{normal} is no tuplet");
        return Err(at_note(refused(Refused::Tuplet, said), s, &a, first));
    }
    if (a.part, a.bar, a.line) != (z.part, z.bar, z.line) || z.index < a.index {
        let said = format!(
            "a tuplet runs forward in one voice's line: {} to {}",
            note_words(s, &a),
            note_words(s, &z)
        );
        return Err(at_note(refused(Refused::Tuplet, said), s, &a, first));
    }
    let members = notes_in(line(s, &a).get(a.index..=z.index).unwrap_or_default());
    let shape =
        |n: EventId| -> Vec<(u32, u32)> { s.notes[n].tuplets.iter().map(|t| (t.0, t.1)).collect() };
    let real: Vec<EventId> = members
        .iter()
        .copied()
        .filter(|&n| s.notes[n].grace.is_none())
        .collect();
    let same = members.iter().all(|&n| shape(n) == shape(first));
    // (the group's ends are notes that take time, and no tuplet it is in begins or ends inside
    // it but at its ends)
    let inner_ends = real.iter().enumerate().any(|(k, &n)| {
        s.notes[n]
            .tuplets
            .iter()
            .any(|t| (t.2 && k > 0) || (t.3 && k + 1 < real.len()))
    });
    if real.is_empty()
        || !same
        || inner_ends
        || s.notes[first].grace.is_some()
        || s.notes[last].grace.is_some()
    {
        let said = format!(
            "{} to {} cannot be one tuplet: they are not all in the same tuplets already",
            note_words(s, &a),
            note_words(s, &z)
        );
        return Err(at_note(refused(Refused::Tuplet, said), s, &a, first));
    }
    rec.touch(s, a.part, a.bar)?;
    for &n in &members {
        let grace = s.notes[n].grace.is_some();
        let t = (actual, normal, !grace && n == first, !grace && n == last);
        s.notes[n].tuplets.push(t);
    }
    Ok(())
}

/// The innermost tuplet a note is in undone: its group's notes are plain again.
pub(super) fn untuplet(s: &mut Score, rec: &mut Record, ev: EventId) -> Result<()> {
    let loc = event(s, ev)?;
    let level = s.notes[ev].tuplets.len();
    if level == 0 {
        let said = format!("{} is in no tuplet", note_words(s, &loc));
        return Err(at_note(refused(Refused::Tuplet, said), s, &loc, ev));
    }
    let l = level - 1;
    let items = line(s, &loc).to_vec();
    if loc.index >= items.len() {
        return Err(not_there("note"));
    }
    let in_it = |n: EventId| s.notes[n].tuplets.len() > l;
    // the group: back to its first note, on to its last
    let mut lo = loc.index;
    while lo > 0 {
        if let Item::Note(n) = items[lo] {
            if s.notes[n].tuplets.get(l).is_some_and(|t| t.2) {
                break;
            }
            if !in_it(n) {
                lo += 1;
                break;
            }
        }
        lo -= 1;
    }
    let mut hi = loc.index;
    while hi + 1 < items.len() {
        if let Item::Note(n) = items[hi] {
            if s.notes[n].tuplets.get(l).is_some_and(|t| t.3) {
                break;
            }
        }
        if let Item::Note(n) = items[hi + 1] {
            if !in_it(n) {
                break;
            }
        }
        hi += 1;
    }
    rec.touch(s, loc.part, loc.bar)?;
    for n in notes_in(items.get(lo..=hi).unwrap_or_default()) {
        if s.notes[n].tuplets.len() == level {
            s.notes[n].tuplets.truncate(l);
        }
    }
    Ok(())
}

/// A note moved to another voice of its part at the same moment.
pub(super) fn to_voice(s: &mut Score, rec: &mut Record, ev: EventId, to: (u8, u8)) -> Result<()> {
    let loc = event(s, ev)?;
    let staves = s.parts[loc.part].staves;
    if !(1..=staves).contains(&to.0) || !(1..=4).contains(&to.1) || to == loc.line {
        let said = format!(
            "there is no other voice {}.{}/{} to move it to",
            s.parts[loc.part].id, to.0, to.1
        );
        return Err(at_note(refused(Refused::Voice, said), s, &loc, ev));
    }
    let note = s.notes[ev].clone();
    let tied = match &note.kind {
        Kind::Pitches(ps) => ps.iter().any(|p| is_tied(s, ev, p)),
        _ => false,
    };
    if tied {
        return Err(tied_refusal(s, &loc, ev));
    }
    if note.grace.is_some() || note.kind == Kind::BarRest {
        let said = format!(
            "{} is a grace note or a whole bar's rest: it cannot change voice",
            note_words(s, &loc)
        );
        return Err(at_note(refused(Refused::Voice, said), s, &loc, ev));
    }
    let (onset, dur) = (note.onset, note.dur);
    // where it goes: a rest or a space of its moment and length, or a line made around it
    let lines = &s.parts[loc.part].measures[loc.bar].voices;
    let taken: Option<(usize, EventId)> = lines.get(&to).and_then(|items| {
        items.iter().enumerate().find_map(|(i, it)| match it {
            Item::Note(n) => {
                let o = &s.notes[*n];
                let free = matches!(o.kind, Kind::Rest | Kind::Space) && o.grace.is_none();
                (free && o.onset == onset && o.dur == dur).then_some((i, *n))
            }
            Item::Dir(_) => None,
        })
    });
    let made = match lines.get(&to) {
        None if note.tuplets.is_empty() && note.scale.is_none() => {
            let after = minus(voice_length(s, &loc), onset + dur);
            spaces(onset).zip(spaces(after))
        }
        _ => None,
    };
    if taken.is_none() && made.is_none() {
        let said = format!(
            "voice {}.{}/{} has no rest or empty time where {} is",
            s.parts[loc.part].id,
            to.0,
            to.1,
            note_words(s, &loc)
        );
        return Err(at_note(refused(Refused::Voice, said), s, &loc, ev));
    }
    rec.touch(s, loc.part, loc.bar)?;
    // what it leaves behind: time with nothing written, as long
    let mut space = blank(Kind::Space, note.base, note.dots);
    space.tuplets = note.tuplets.clone();
    space.scale = note.scale;
    let sp = new_note(s, space);
    *item_mut(s, &loc)? = Item::Note(sp);
    if let Some((i, old)) = taken {
        s.notes[ev].tuplets = s.notes[old].tuplets.clone();
        let dest = Loc {
            line: to,
            index: i,
            ..loc.clone()
        };
        *item_mut(s, &dest)? = Item::Note(ev);
        tombstone(s, old);
    } else if let Some((lead, tail)) = made {
        let mut items = Vec::new();
        for (b, d) in lead {
            items.push(Item::Note(new_note(s, blank(Kind::Space, b, d))));
        }
        items.push(Item::Note(ev));
        for (b, d) in tail {
            items.push(Item::Note(new_note(s, blank(Kind::Space, b, d))));
        }
        s.parts[loc.part].measures[loc.bar].voices.insert(to, items);
    }
    Ok(())
}

/// What a voice's line lasts.
fn voice_length(s: &Score, loc: &Loc) -> Q {
    notes_in(line(s, loc))
        .iter()
        .fold(Q::ZERO, |a, &n| a + s.notes[n].dur)
}

/// `a - b`.
fn minus(a: Q, b: Q) -> Q {
    Q::new(a.n() * b.d() - b.n() * a.d(), a.d() * b.d())
}

/// A length as spaces of plain values, longest first, if plain values make it.
fn spaces(mut q: Q) -> Option<Vec<(u32, u32)>> {
    let mut out = Vec::new();
    for base in [1u32, 2, 4, 8, 16, 32, 64, 128] {
        let v = Q::new(4, base as i64);
        while v.le(q) && q != Q::ZERO {
            out.push((base, 0));
            q = minus(q, v);
        }
    }
    (q == Q::ZERO).then_some(out)
}

/// A note drawn on another staff of its part, or on its own again.
pub(super) fn on_staff(
    s: &mut Score,
    rec: &mut Record,
    ev: EventId,
    staff: Option<u8>,
) -> Result<()> {
    let loc = event(s, ev)?;
    let staves = s.parts[loc.part].staves;
    if staff.is_some_and(|st| !(1..=staves).contains(&st)) {
        let said = format!("part {} has {staves} staff(s)", s.parts[loc.part].id);
        return Err(at_note(refused(Refused::NoSuchPlace, said), s, &loc, ev));
    }
    rec.touch(s, loc.part, loc.bar)?;
    s.notes[ev].on_staff = staff.filter(|&st| st != loc.line.0);
    Ok(())
}

/// A note made a grace note before its note, or a grace note a note.
pub(super) fn set_grace(
    s: &mut Score,
    rec: &mut Record,
    ev: EventId,
    grace: Option<Grace>,
) -> Result<()> {
    let loc = event(s, ev)?;
    let n = &s.notes[ev];
    let tied = match &n.kind {
        Kind::Pitches(ps) => ps.iter().any(|p| is_tied(s, ev, p)),
        _ => false,
    };
    if tied {
        return Err(tied_refusal(s, &loc, ev));
    }
    let what = if n.steal > 0 {
        Some("is a grace note after its note, which an edit cannot change yet")
    } else if grace.is_some() && !matches!(n.kind, Kind::Pitches(_)) {
        Some("is not a note: a grace note has pitches")
    } else if grace.is_some() && !n.lyrics.is_empty() {
        Some("sings a syllable, and a grace note sings nothing")
    } else if grace.is_some() && n.tuplets.iter().any(|t| t.2 || t.3) {
        Some("begins or ends a tuplet, which a grace note does not")
    } else if grace.is_some() && n.tremolo.is_some() {
        Some("has a tremolo, which a grace note has not")
    } else {
        None
    };
    if let Some(what) = what {
        let said = format!("{} {what}", note_words(s, &loc));
        return Err(at_note(refused(Refused::Grace, said), s, &loc, ev));
    }
    rec.touch(s, loc.part, loc.bar)?;
    let n = &mut s.notes[ev];
    n.grace = grace.map(|g| g.slashed);
    n.steal = 0;
    Ok(())
}

/// A note printed full size, small, or small and not played.
pub(super) fn set_size(s: &mut Score, rec: &mut Record, ev: EventId, size: Size) -> Result<()> {
    let loc = event(s, ev)?;
    if size != Size::Full && matches!(s.notes[ev].kind, Kind::Space | Kind::BarRest) {
        let said = format!(
            "{}: only a note or a rest is printed small",
            note_words(s, &loc)
        );
        return Err(at_note(refused(Refused::Value, said), s, &loc, ev));
    }
    rec.touch(s, loc.part, loc.bar)?;
    let n = &mut s.notes[ev];
    (n.cue, n.silent) = match size {
        Size::Full => (false, false),
        Size::Cue => (true, false),
        Size::Silent => (false, true),
    };
    Ok(())
}
