//! The given hints an edit keeps and those it drops (`docs/design/score-model.md`, section 5,
//! "Given hints in an edited bar"). A draft is compared with the score it was made from, item
//! by item:
//!
//! | Hint | Dropped |
//! | --- | --- |
//! | a stem | when the event's pitch or voice changed, or its staff's number of voices did |
//! | beams | for a beam group one of whose events was added, removed or changed in length |
//! | a tuplet drawn hidden or shown | when the tuplet's members are not the same |
//! | a mark's side, a fermata's shape, a breath mark's or caesura's | when the mark is removed |
//! | a direction's hints (`<sound dynamics>`, its side, ...) | when the direction is removed |
//! | a rest's height | when the rest changed (no longer a rest, its value, its voice) |
//! | an accidental drawn natural-sharp or natural-flat | when the pitch changed |
//! | a hidden syllable | when the syllable is removed |
//! | a grace note's timing and size | when it is no longer a grace note |
//! | a note's `id`, the file's voice numbers, its instrument, its loudness | never: they stay on the item |
//! | a span's number | when one of its ends moved (it is numbered anew) |
//! | a span's side and curve | when the span is removed |
//!
//! An event deleted takes its hints with it.

use super::{HintOf, Lost};
use crate::model::*;
use std::collections::{BTreeMap, BTreeSet};

/// Where each event stands: its bar and its voice (said or implied lines).
fn places(s: &Score) -> BTreeMap<EventId, (usize, VoiceKey)> {
    let mut at = BTreeMap::new();
    for bi in 0..s.bars.len() {
        for (vk, items) in s.voices_placed(bi) {
            for it in items {
                if let Item::Note(n) = it {
                    at.insert(*n, (bi, vk.clone()));
                }
            }
        }
    }
    at
}

/// Every voice's notes, by bar and voice, in order.
fn lines(s: &Score) -> BTreeMap<(usize, VoiceKey), Vec<EventId>> {
    let mut out = BTreeMap::new();
    for bi in 0..s.bars.len() {
        for (vk, items) in s.voices_placed(bi) {
            let ns = items
                .iter()
                .filter_map(|i| match i {
                    Item::Note(n) => Some(*n),
                    Item::Dir(_) => None,
                })
                .collect();
            out.insert((bi, vk), ns);
        }
    }
    out
}

/// How many voices write a note on each staff of each bar (as the stems are derived).
fn voice_counts(s: &Score) -> BTreeMap<(usize, String, u8), usize> {
    let mut out = BTreeMap::new();
    for bi in 0..s.bars.len() {
        for (vk, items) in s.voices_placed(bi) {
            let written = items.iter().any(|i| match i {
                Item::Note(n) => matches!(s.notes.get(*n).map(|e| &e.kind), Some(Kind::Pitches(_))),
                Item::Dir(_) => false,
            });
            if written {
                *out.entry((bi, vk.0.clone(), vk.1)).or_insert(0) += 1;
            }
        }
    }
    out
}

/// Every mark said in a voice's line.
fn marks(s: &Score) -> BTreeSet<MarkId> {
    let mut out = BTreeSet::new();
    for p in &s.parts {
        for m in &p.measures {
            for items in m.voices.values() {
                for it in items {
                    if let Item::Dir(d) = it {
                        out.insert(d.id);
                    }
                }
            }
        }
    }
    out
}

fn keys(ev: &NoteEv) -> Vec<PitchKey> {
    match &ev.kind {
        Kind::Pitches(ps) => ps.iter().map(Pitch::key).collect(),
        _ => Vec::new(),
    }
}

/// The written length of an event as an edit can change it: its value, its tuplets, its
/// share, what it lasts.
type Length = (u32, u32, Vec<(u32, u32)>, Option<(u32, u32)>, crate::Q);

fn length(ev: &NoteEv) -> Length {
    let tuplets = ev.tuplets.iter().map(|t| (t.0, t.1)).collect();
    (ev.base, ev.dots, tuplets, ev.scale, ev.dur)
}

/// Whether a mark the file gave a side to is still on the event: an articulation or an
/// ornament by its name, a technical mark (`fingering`, `string`, `fret`, `harmonic` and the
/// rest) by its.
fn has_mark(ev: &NoteEv, name: &str) -> bool {
    match name {
        "fingering" => !ev.fingers.is_empty(),
        "tremolo" => ev.tremolo.is_some(),
        _ => ev
            .articulations
            .iter()
            .any(|a| a == name || a.split(':').next() == Some(name)),
    }
}

/// The members of the tuplet at `level` that event `n` starts, in its voice's line. A grace
/// note among them that is in no tuplet of that level (as a file's grace notes are) is not
/// one of them.
fn tuplet_members(s: &Score, line: &[EventId], n: EventId, level: usize) -> Option<Vec<EventId>> {
    let from = line.iter().position(|&m| m == n)?;
    let ratio = s.notes.get(n)?.tuplets.get(level).map(|t| (t.0, t.1))?;
    let mut out = Vec::new();
    for &m in line.get(from..)? {
        let ev = s.notes.get(m)?;
        let Some(t) = ev.tuplets.get(level) else {
            if ev.grace.is_some() {
                continue;
            }
            return None;
        };
        if (t.0, t.1) != ratio || (m != n && t.2) {
            return None;
        }
        out.push(m);
        if t.3 {
            return Some(out);
        }
    }
    None
}

/// The draft's hints settled against the score it was made from: those an edit drops taken
/// away, and said.
pub(crate) fn settle(before: &Score, d: &mut Score) -> Vec<Lost> {
    let any_event = !d.given.is_empty();
    if !any_event && d.given_marks.is_empty() && d.given_spans.is_empty() {
        return Vec::new();
    }
    let mut lost = Vec::new();
    if any_event {
        events(before, d, &mut lost);
    }
    if !d.given_marks.is_empty() {
        let now = marks(d);
        let was = marks(before);
        let bar_of = |id: MarkId| super::find::find_mark(before, id).map_or(0, |l| l.bar);
        d.given_marks.retain(|id, _| {
            let keep = now.contains(id) || !was.contains(id);
            if !keep {
                lost.push(Lost::Hint {
                    bar: bar_of(*id),
                    of: HintOf::Mark(*id),
                    what: "the direction's hints (it is gone)",
                });
            }
            keep
        });
    }
    if !d.given_spans.is_empty() {
        let bar_of = |s: &Score, a: &Anchor| super::find::anchor_loc(s, a).map_or(0, |l| l.bar);
        let ids: Vec<SpanId> = d.given_spans.keys().copied().collect();
        for id in ids {
            let Some(old) = before.spans.get(id) else {
                continue;
            };
            let bar = bar_of(before, &old.start);
            match d.spans.get(id) {
                None => {
                    d.given_spans.remove(&id);
                    lost.push(Lost::Hint {
                        bar,
                        of: HintOf::Span(id),
                        what: "the span's hints (it is gone)",
                    });
                }
                Some(now) if now.start != old.start || now.end != old.end => {
                    let Some(g) = d.given_spans.get_mut(&id) else {
                        continue;
                    };
                    if g.number.take().is_some() {
                        lost.push(Lost::Hint {
                            bar,
                            of: HintOf::Span(id),
                            what: "the span's number",
                        });
                    }
                    if *g == SpanGiven::default() {
                        d.given_spans.remove(&id);
                    }
                }
                Some(_) => {}
            }
        }
    }
    lost
}

/// The events' hints settled ([`settle`]).
fn events(before: &Score, d: &mut Score, lost: &mut Vec<Lost>) {
    let (was, now) = (places(before), places(d));
    let (lines_was, lines_now) = (lines(before), lines(d));
    let (count_was, count_now) = (voice_counts(before), voice_counts(d));
    let lose = |lost: &mut Vec<Lost>, bar: usize, n: EventId, what: &'static str| {
        lost.push(Lost::Hint {
            bar,
            of: HintOf::Event(n),
            what,
        });
    };
    // the beam groups as the file drew them, kept whole or dropped whole
    let mut beams_off: BTreeSet<EventId> = BTreeSet::new();
    for (key, line) in &lines_was {
        let mut group: Vec<EventId> = Vec::new();
        let mut groups: Vec<Vec<EventId>> = Vec::new();
        for &n in line {
            let Some(b) = d.given.get(&n).and_then(|g| g.beams.as_ref()) else {
                if !group.is_empty() {
                    groups.push(std::mem::take(&mut group));
                }
                continue;
            };
            if matches!(b.first(), Some(BeamMark::Begin)) && !group.is_empty() {
                groups.push(std::mem::take(&mut group));
            }
            group.push(n);
            if !matches!(b.first(), Some(BeamMark::Begin | BeamMark::Continue)) {
                groups.push(std::mem::take(&mut group));
            }
        }
        if !group.is_empty() {
            groups.push(group);
        }
        for g in groups {
            let same_place = g
                .iter()
                .all(|n| now.get(n) == Some(&(key.0, key.1.clone())));
            let same_length = g.iter().all(|&n| {
                let (a, b) = (before.notes.get(n), d.notes.get(n));
                a.zip(b).is_some_and(|(a, b)| length(a) == length(b))
            });
            // (nothing put among them, nothing taken from among them)
            let together = same_place
                && lines_now.get(key).is_some_and(|l| {
                    let at = g.first().and_then(|g0| l.iter().position(|m| m == g0));
                    at.is_some_and(|at| l[at..].starts_with(&g))
                });
            if !(same_length && together) {
                beams_off.extend(g);
            }
        }
    }
    let ids: Vec<EventId> = d.given.keys().copied().collect();
    for n in ids {
        let Some((bar, vk)) = was.get(&n).cloned() else {
            // (a new event: its hints are its own)
            continue;
        };
        let Some(place) = now.get(&n).cloned() else {
            d.given.remove(&n);
            lose(lost, bar, n, "every hint (the note is gone)");
            continue;
        };
        let (Some(ev0), Some(ev1)) = (before.notes.get(n), d.notes.get(n)) else {
            continue;
        };
        let Some(mut g) = d.given.remove(&n) else {
            continue;
        };
        let pitch_changed = keys(ev0) != keys(ev1) || ev0.kind != ev1.kind;
        let voice_changed = place != (bar, vk.clone());
        let staff = |s: &BTreeMap<(usize, String, u8), usize>, (b, v): &(usize, VoiceKey)| {
            s.get(&(*b, v.0.clone(), v.1)).copied().unwrap_or(0)
        };
        let voices_changed = staff(&count_was, &(bar, vk.clone())) != staff(&count_now, &place);
        if g.stem.is_some() && (pitch_changed || voice_changed || voices_changed) {
            g.stem = None;
            lose(lost, bar, n, "stem");
        }
        if g.beams.is_some() && beams_off.contains(&n) {
            g.beams = None;
            lose(lost, bar, n, "beams");
        }
        if g.rest_at.is_some() {
            let rest = matches!(ev1.kind, Kind::Rest | Kind::BarRest);
            if !rest || ev0.kind != ev1.kind || length(ev0) != length(ev1) || voice_changed {
                g.rest_at = None;
                lose(lost, bar, n, "rest's height");
            }
        }
        if g.rest_hidden && !matches!(ev1.kind, Kind::Rest | Kind::BarRest) {
            g.rest_hidden = false;
            lose(lost, bar, n, "rest not printed");
        }
        if !g.tuplets.is_empty() {
            let line0 = lines_was.get(&(bar, vk.clone()));
            let line1 = lines_now.get(&place);
            let before_n = g.tuplets.len();
            // (where no group is found either side, as for a file's tuplet that does not
            // close in its line, it is the same group where nothing in its line changed)
            let line_kept = line0.is_some()
                && line0 == line1
                && line0.is_some_and(|l| {
                    l.iter().all(|&m| {
                        let (a, b) = (before.notes.get(m), d.notes.get(m));
                        a.zip(b).is_some_and(|(a, b)| length(a) == length(b))
                    })
                });
            g.tuplets.retain(|t| {
                let l = t.level as usize;
                let m0 = line0.and_then(|line| tuplet_members(before, line, n, l));
                let m1 = line1.and_then(|line| tuplet_members(d, line, n, l));
                match (m0, m1) {
                    (Some(a), Some(b)) => a == b,
                    (None, None) => line_kept,
                    _ => false,
                }
            });
            if g.tuplets.len() != before_n {
                lose(lost, bar, n, "tuplet drawn");
            }
        }
        let sides = g.sides.len();
        g.sides.retain(|(name, _)| has_mark(ev1, name));
        if g.sides.len() != sides {
            lose(lost, bar, n, "a mark's side");
        }
        let fermata = |ev: &NoteEv| {
            ev.articulations
                .iter()
                .any(|a| a == "fermata" || a.starts_with("fermata:"))
        };
        if g.fermata.is_some() && !fermata(ev1) {
            g.fermata = None;
            lose(lost, bar, n, "fermata's shape");
        }
        if g.breath.is_some() && !has_mark(ev1, "breath-mark") {
            g.breath = None;
            lose(lost, bar, n, "breath mark's shape");
        }
        if g.caesura.is_some() && !has_mark(ev1, "caesura") {
            g.caesura = None;
            lose(lost, bar, n, "caesura's shape");
        }
        let (k0, k1) = (keys(ev0), keys(ev1));
        let mut natural_lost = false;
        for (k, nat) in g.naturals.iter_mut().enumerate() {
            if nat.is_some() && k0.get(k) != k1.get(k) {
                *nat = None;
                natural_lost = true;
            }
        }
        if natural_lost {
            lose(
                lost,
                bar,
                n,
                "accidental drawn natural-sharp or natural-flat",
            );
        }
        let verses = g.hidden_lyrics.len();
        g.hidden_lyrics.retain(|v| ev1.lyrics.contains_key(v));
        if g.hidden_lyrics.len() != verses {
            lose(lost, bar, n, "hidden syllable");
        }
        if ev1.grace.is_none() && (g.grace.is_some() || g.grace_cue) {
            (g.grace, g.grace_cue) = (None, false);
            lose(lost, bar, n, "grace note's timing");
        }
        // (a note's id and instrument stay on the item; on a pitch taken away they go with it)
        let pitches = k1.len().max(1);
        for (list, what) in [(&mut g.ids, "id"), (&mut g.instruments, "instrument")] {
            if list.len() > pitches && list[pitches..].iter().any(Option::is_some) {
                lose(lost, bar, n, what);
            }
            list.truncate(pitches);
        }
        if g.naturals.len() > pitches {
            g.naturals.truncate(pitches);
        }
        if g.cents.len() > pitches {
            g.cents.truncate(pitches);
        }
        // (a list by pitch the reader keeps has one a pitch: a pitch added says nothing in it)
        for list in [&mut g.ids, &mut g.instruments] {
            if !list.is_empty() && list.len() < pitches {
                list.resize(pitches, None);
            }
        }
        if !g.cents.is_empty() && g.cents.len() < pitches {
            g.cents.resize(pitches, None);
        }
        if !g.naturals.is_empty() && g.naturals.len() < pitches {
            g.naturals.resize(pitches, None);
        }
        if says_nothing(&g) {
            continue;
        }
        if g != Given::default() {
            d.given.insert(n, g);
        }
    }
}

/// Whether a note's hints say nothing: none but lists by pitch that hold no value (the reader
/// keeps none such).
fn says_nothing(g: &Given) -> bool {
    let bare = Given {
        ids: Vec::new(),
        instruments: Vec::new(),
        naturals: Vec::new(),
        cents: Vec::new(),
        ..g.clone()
    };
    bare == Given::default()
        && g.ids.iter().all(Option::is_none)
        && g.instruments.iter().all(Option::is_none)
        && g.naturals.iter().all(Option::is_none)
        && g.cents.iter().all(Option::is_none)
}

#[cfg(test)]
mod tests {
    use super::super::{Edit, End, New, Op, Place};
    use super::*;
    use crate::musicxml::{self, read::read, splice};
    use crate::ops::find::notes_in;
    use crate::ops::MarkKind;

    const HEAD: &str = "part V \"Voice\" voice\ntime 2/4\n";

    /// The score of a text, compiled and read back from its MusicXML.
    fn read_of(body: &str) -> Score {
        let (s, _) = crate::fmn::parse(&format!("{HEAD}{body}")).unwrap();
        read(&musicxml::write(&s).unwrap()).unwrap()
    }

    fn note(s: &Score, bar: usize, k: usize) -> EventId {
        notes_in(&s.parts[0].measures[bar].voices[&(1, 1)])[k]
    }

    fn pitch(step: char, octave: i8) -> Pitch {
        Pitch {
            step,
            alter: 0,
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

    fn new(kind: Kind, base: u32) -> New {
        New {
            kind,
            base,
            dots: 0,
        }
    }

    /// The hints `edit` drops, said before the commit; the score committed.
    fn edited(s: &mut Score, edit: impl Fn(&mut Edit)) -> Vec<(HintOf, &'static str)> {
        let mut e = s.edit();
        edit(&mut e);
        let lost = e
            .loses()
            .into_iter()
            .filter_map(|l| match l {
                Lost::Hint { of, what, .. } => Some((of, what)),
                _ => None,
            })
            .collect();
        e.commit().unwrap_or_else(|r| panic!("{r}"));
        lost
    }

    fn step(e: &mut Edit, ev: EventId) {
        e.apply(Op::Step {
            ev,
            note: None,
            by: 1,
        })
        .unwrap();
    }

    /// The score written with part 0's measure `bar` written anew (and marked back as it was).
    fn anew(s: &mut Score, bar: usize) -> String {
        let was = s.is_anew(0, bar);
        s.set_anew(0, bar);
        let out = splice::write(s).unwrap();
        if !was {
            s.clear_anew(0, bar);
        }
        out
    }

    #[test]
    fn a_stem_stays_on_a_note_not_changed_and_goes_with_its_pitch() {
        let mut s = read_of("bar 1\nV: c5/4 d5\n");
        let (a, b) = (note(&s, 0, 0), note(&s, 0, 1));
        for n in [a, b] {
            s.given.entry(n).or_default().stem = Some(Stem::Down);
        }
        let x = splice::write(&s).unwrap();
        assert!(!x.contains("<stem>"), "untouched, the measure is its bytes");
        assert_eq!(anew(&mut s, 0).matches("<stem>down</stem>").count(), 2);
        let lost = edited(&mut s, |e| step(e, b));
        assert_eq!(lost, vec![(HintOf::Event(b), "stem")]);
        assert_eq!(s.given[&a].stem, Some(Stem::Down));
        assert!(!s.given.contains_key(&b));
        // written anew: the stem kept is written, the other is the rule's (none)
        let out = splice::write(&s).unwrap();
        assert_eq!(out.matches("<stem>down</stem>").count(), 1, "{out}");
    }

    #[test]
    fn a_stem_goes_when_its_staff_gains_a_voice() {
        let mut s = read_of("bar 1\nV: c5/2\n");
        let a = note(&s, 0, 0);
        s.given.entry(a).or_default().stem = Some(Stem::Up);
        let voice = (s.parts[0].id.clone(), 1, 2);
        let lost = edited(&mut s, |e| {
            let at = Place::Start {
                bar: 0,
                voice: voice.clone(),
            };
            let what = new(Kind::Pitches(vec![pitch('G', 4)]), 2);
            e.apply(Op::Insert { at, what }).unwrap();
        });
        assert_eq!(lost, vec![(HintOf::Event(a), "stem")]);
    }

    #[test]
    fn a_beam_group_is_kept_whole_or_dropped_whole() {
        let mut s = read_of("bar 1\nV: c5/8 d5 e5 f5\n");
        let ns: Vec<EventId> = (0..4).map(|k| note(&s, 0, k)).collect();
        // the file beams the first two and the last two apart: two groups
        let marks = [
            BeamMark::Begin,
            BeamMark::End,
            BeamMark::Begin,
            BeamMark::End,
        ];
        for (k, b) in marks.into_iter().enumerate() {
            s.given.entry(ns[k]).or_default().beams = Some(vec![b]);
        }
        let lost = edited(&mut s, |e| step(e, ns[3]));
        assert!(
            lost.is_empty(),
            "a pitch changed: the group stays ({lost:?})"
        );
        let lost = edited(&mut s, |e| {
            e.apply(Op::SetValue {
                ev: ns[2],
                base: 16,
            })
            .unwrap();
            e.apply(Op::Insert {
                at: Place::After(ns[2]),
                what: new(Kind::Rest, 16),
            })
            .unwrap();
        });
        assert_eq!(
            lost,
            vec![
                (HintOf::Event(ns[2]), "beams"),
                (HintOf::Event(ns[3]), "beams")
            ]
        );
        assert!(s.given[&ns[0]].beams.is_some() && s.given[&ns[1]].beams.is_some());
        let out = splice::write(&s).unwrap();
        // the first two as the file drew them; the others by the rule (a rest between: none)
        assert_eq!(
            out.matches("<beam number=\"1\">end</beam>").count(),
            1,
            "{out}"
        );
        // a note put among a group's notes breaks it
        let mut s = read_of("bar 1\nV: c5/8 d5 e5 f5\n");
        let ns: Vec<EventId> = (0..4).map(|k| note(&s, 0, k)).collect();
        let marks = [
            BeamMark::Begin,
            BeamMark::Continue,
            BeamMark::Continue,
            BeamMark::End,
        ];
        for (k, b) in marks.into_iter().enumerate() {
            s.given.entry(ns[k]).or_default().beams = Some(vec![b]);
        }
        let lost = edited(&mut s, |e| {
            e.apply(Op::SetValue {
                ev: ns[1],
                base: 16,
            })
            .unwrap();
            e.apply(Op::Insert {
                at: Place::After(ns[1]),
                what: new(Kind::Rest, 16),
            })
            .unwrap();
        });
        assert_eq!(lost.len(), 4, "{lost:?}");
        assert!(s.given.is_empty());
    }

    #[test]
    fn a_tuplet_drawn_stays_while_its_members_are_the_same() {
        let mut s = read_of("bar 1\nV: 3:2{ c5/8 d5 e5 } f5/4\n");
        let a = note(&s, 0, 0);
        s.given.entry(a).or_default().tuplets = vec![TupletShown {
            level: 0,
            number: Some(ShowNumber::None),
            bracket: Some(true),
        }];
        let b = note(&s, 0, 1);
        assert!(edited(&mut s, |e| step(e, b)).is_empty());
        let out = splice::write(&s).unwrap();
        assert!(
            out.contains("<tuplet type=\"start\" bracket=\"yes\" show-number=\"none\"/>"),
            "{out}"
        );
        let f = note(&s, 0, 3);
        let lost = edited(&mut s, |e| {
            e.apply(Op::Untuplet { ev: a }).unwrap();
            e.apply(Op::SetValue { ev: f, base: 8 }).unwrap();
        });
        assert!(
            lost.contains(&(HintOf::Event(a), "tuplet drawn")),
            "{lost:?}"
        );
    }

    #[test]
    fn a_tuplet_drawn_with_a_grace_note_in_no_tuplet_among_its_members_stays() {
        let (t, _) = crate::fmn::parse(&format!(
            "{HEAD}bar 1
V: 3:2{{ c5/8 g:d5/16 d5/8 e5 }} f5/4
"
        ))
        .unwrap();
        // (as a file's grace note is: in no tuplet)
        let x = musicxml::write(&t).unwrap().replacen(
            "<type>16th</type><time-modification><actual-notes>3</actual-notes><normal-notes>2</normal-notes></time-modification>",
            "<type>16th</type>",
            1,
        );
        let mut s = read(&x).unwrap();
        let (a, g, f) = (note(&s, 0, 0), note(&s, 0, 1), note(&s, 0, 4));
        assert!(s.notes[g].grace.is_some() && s.notes[g].tuplets.is_empty());
        s.given.entry(a).or_default().tuplets = vec![TupletShown {
            level: 0,
            number: Some(ShowNumber::None),
            bracket: Some(true),
        }];
        assert!(edited(&mut s, |_| {}).is_empty());
        assert!(edited(&mut s, |e| step(e, f)).is_empty());
        assert_eq!(s.given[&a].tuplets.len(), 1);
    }

    #[test]
    fn a_hint_left_saying_nothing_goes_and_a_pitch_added_says_nothing_in_the_lists() {
        let mut s = read_of(
            "bar 1
V: c5/4 d5
",
        );
        let (a, b) = (note(&s, 0, 0), note(&s, 0, 1));
        let g = s.given.entry(a).or_default();
        g.stem = Some(Stem::Down);
        g.ids = vec![None];
        s.given.entry(b).or_default().ids = vec![Some("n2".into())];
        let lost = edited(&mut s, |e| {
            step(e, a);
            e.apply(Op::AddNote {
                ev: b,
                pitch: pitch('F', 5),
            })
            .unwrap();
        });
        assert_eq!(lost, vec![(HintOf::Event(a), "stem")]);
        assert!(!s.given.contains_key(&a), "{:?}", s.given.get(&a));
        assert_eq!(s.given[&b].ids, vec![Some("n2".into()), None]);
    }

    #[test]
    fn a_marks_side_and_a_fermatas_shape_go_with_the_mark() {
        let mut s = read_of("bar 1\nV: c5/4-.-fermata d5-.\n");
        let (a, b) = (note(&s, 0, 0), note(&s, 0, 1));
        {
            let g = s.given.entry(a).or_default();
            g.sides = vec![("staccato".into(), Side::Above)];
            g.fermata = Some(FermataGiven {
                inverted: false,
                shape: Some(FermataShape::Square),
            });
        }
        s.given.entry(b).or_default().sides = vec![("staccato".into(), Side::Below)];
        let anew = anew(&mut s, 0);
        assert!(anew.contains("<staccato placement=\"above\"/>"), "{anew}");
        assert!(anew.contains("<staccato placement=\"below\"/>"), "{anew}");
        assert!(
            anew.contains("<fermata type=\"upright\">square</fermata>"),
            "{anew}"
        );
        let lost = edited(&mut s, |e| {
            for mark in [".", "fermata"] {
                e.apply(Op::Mark {
                    ev: a,
                    mark: MarkKind(mark.into()),
                    on: false,
                })
                .unwrap();
            }
        });
        assert_eq!(
            lost,
            vec![
                (HintOf::Event(a), "a mark's side"),
                (HintOf::Event(a), "fermata's shape")
            ]
        );
        assert!(!s.given.contains_key(&a));
        assert_eq!(s.given[&b].sides, vec![("staccato".into(), Side::Below)]);
    }

    #[test]
    fn a_directions_hints_go_when_it_is_removed() {
        let mut s = read_of("bar 1\nV: c5/4 ^\"dolce\" d5\n");
        let id = match &s.parts[0].measures[0].voices[&(1, 1)][1] {
            Item::Dir(d) => d.id,
            Item::Note(_) => panic!("a note"),
        };
        s.given_marks.insert(
            id,
            MarkGiven {
                side: Some(Side::Below),
                sound_dynamics: Some(80.0),
                offset: Some((crate::Q::new(1, 2), false)),
                ..MarkGiven::default()
            },
        );
        let anew = anew(&mut s, 0);
        let want = "<direction placement=\"below\"><direction-type><words font-style=\"italic\">dolce</words></direction-type><offset>1</offset><voice>1</voice><sound dynamics=\"80\"/></direction>";
        assert!(anew.contains(want), "{anew}");
        // (the offset's half a quarter needs two divisions: the measure states its own)
        assert!(anew.contains("<divisions>2</divisions>"), "{anew}");
        let a = note(&s, 0, 0);
        assert!(edited(&mut s, |e| step(e, a)).is_empty());
        let lost = edited(&mut s, |e| {
            e.apply(Op::RemoveDirection { dir: id }).unwrap();
        });
        assert_eq!(
            lost,
            vec![(HintOf::Mark(id), "the direction's hints (it is gone)")]
        );
        assert!(s.given_marks.is_empty());
    }

    #[test]
    fn an_id_and_a_voice_number_stay_and_a_deleted_note_takes_its_hints() {
        let mut s = read_of("bar 1\nV: c5/4 d5\nbar 2\nV: e5/4 f5\n");
        let (a, b) = (note(&s, 0, 0), note(&s, 0, 1));
        for (n, id) in [(a, "n1"), (b, "n2")] {
            let g = s.given.entry(n).or_default();
            g.ids = vec![Some(id.into())];
            g.voice = Some("5".into());
        }
        let lost = edited(&mut s, |e| {
            step(e, a);
            e.apply(Op::Delete { ev: b }).unwrap();
            e.apply(Op::Insert {
                at: Place::After(a),
                what: new(Kind::Rest, 4),
            })
            .unwrap();
        });
        assert_eq!(
            lost,
            vec![(HintOf::Event(b), "every hint (the note is gone)")]
        );
        assert_eq!(s.given[&a].ids, vec![Some("n1".to_owned())]);
        let out = splice::write(&s).unwrap();
        let want = "<note id=\"n1\"><pitch><step>D</step><octave>5</octave></pitch><duration>1</duration><voice>5</voice>";
        assert!(out.contains(want), "{out}");
    }

    #[test]
    fn a_rests_height_stays_on_a_rest_not_changed() {
        let mut s = read_of("bar 1\nV: r/4 r/8 c5/8\n");
        let (a, b, c) = (note(&s, 0, 0), note(&s, 0, 1), note(&s, 0, 2));
        for n in [a, b] {
            s.given.entry(n).or_default().rest_at = Some(('B', 4));
        }
        assert!(edited(&mut s, |e| step(e, c)).is_empty());
        let out = splice::write(&s).unwrap();
        assert!(out.contains(
            "<rest><display-step>B</display-step><display-octave>4</display-octave></rest>"
        ));
        let lost = edited(&mut s, |e| {
            e.apply(Op::SetValue { ev: b, base: 16 }).unwrap();
            e.apply(Op::Insert {
                at: Place::After(b),
                what: new(Kind::Rest, 16),
            })
            .unwrap();
        });
        assert_eq!(lost, vec![(HintOf::Event(b), "rest's height")]);
        assert_eq!(s.given[&a].rest_at, Some(('B', 4)));
    }

    #[test]
    fn a_spans_number_goes_when_it_moves_and_its_hints_when_it_goes() {
        let mut s = read_of("bar 1\nV: c5/4( d5)\nbar 2\nV: e5/4 f5\n");
        let (id, _) = s.spans.with_ids().next().unwrap();
        s.given_spans.insert(
            id,
            SpanGiven {
                number: Some(3),
                side: Some(Side::Above),
                orientation: None,
                ..SpanGiven::default()
            },
        );
        let anew = anew(&mut s, 0);
        assert!(
            anew.contains("<slur type=\"start\" number=\"3\" placement=\"above\"/>"),
            "{anew}"
        );
        let to = note(&s, 1, 0);
        let lost = edited(&mut s, |e| {
            e.apply(Op::MoveEnd {
                span: id,
                which: End::Stop,
                to: Anchor::Note(to),
            })
            .unwrap();
        });
        assert_eq!(lost, vec![(HintOf::Span(id), "the span's number")]);
        assert_eq!(s.given_spans[&id].side, Some(Side::Above));
        let lost = edited(&mut s, |e| {
            e.apply(Op::RemoveSpan { span: id }).unwrap();
        });
        assert_eq!(
            lost,
            vec![(HintOf::Span(id), "the span's hints (it is gone)")]
        );
    }

    #[test]
    fn an_edit_of_a_score_with_no_hints_loses_none() {
        let mut s = read_of("bar 1\nV: c5/4 d5\n");
        let a = note(&s, 0, 0);
        assert!(edited(&mut s, |e| step(e, a)).is_empty());
        assert!(s.given.is_empty() && s.given_marks.is_empty() && s.given_spans.is_empty());
    }
}
