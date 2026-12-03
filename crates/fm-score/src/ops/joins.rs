//! The operations on joins: ties, slurs, hairpins, lines of dashes, ottava lines, trill lines
//! and glissandos, one operation each, the far note named by id.

use super::find::*;
use super::{refused, End, Lost, NewSpan, Record};
use crate::fmn::place::TIED;
use crate::model::*;
use crate::refusal::{Edit as Refused, Refusal, Result};
use crate::Q;
use std::collections::BTreeSet;

/// A moment of the score: a bar, and a time in it.
type Moment = (usize, Q);

/// A tie on or off, on every pitch of a note or one.
pub(super) fn tie(
    s: &mut Score,
    rec: &mut Record,
    ev: EventId,
    note: Option<u8>,
    on: bool,
) -> Result<()> {
    let loc = event(s, ev)?;
    let (ps, which) = pitches(s, &loc, ev, note)?;
    // (each index found is one of the note's pitches)
    let which: Vec<usize> = which.into_iter().filter(|&i| i < ps.len()).collect();
    if !on {
        for i in which {
            let key = ps[i].key();
            let ties: Vec<SpanId> = s
                .spans
                .with_ids()
                .filter(|(_, sp)| {
                    matches!(sp.kind, SpanKind::Tie(_)) && sp.start == Anchor::Pitch(ev, key)
                })
                .map(|(id, _)| id)
                .collect();
            if ties.is_empty() && ps[i].tie {
                // (a grace note's tie that lands nowhere: said, with no span)
                rec.touch(s, loc.part, loc.bar)?;
                clear_tie(s, ev, key);
            }
            for id in ties {
                take_away(s, rec, id, false)?;
            }
        }
        return Ok(());
    }
    if s.notes[ev].grace.is_some() {
        let said = format!(
            "{} is a grace note: its tie is said in its bar's text",
            note_words(s, &loc)
        );
        return Err(at_note(refused(Refused::Tie, said), s, &loc, ev));
    }
    let which: Vec<usize> = which.into_iter().filter(|&i| !ps[i].tie).collect();
    if which.is_empty() {
        return Ok(());
    }
    let Some((far, n)) = next_in_voice(s, &loc) else {
        let said = format!(
            "{} has no note after it in its voice to be tied to",
            note_words(s, &loc)
        );
        return Err(at_note(refused(Refused::Tie, said), s, &loc, ev));
    };
    let Kind::Pitches(theirs) = s.notes[n].kind.clone() else {
        let said = format!(
            "{} cannot be tied to {}: it is a rest",
            note_words(s, &loc),
            note_words(s, &far)
        );
        return Err(at_note(refused(Refused::Tie, said), s, &loc, ev));
    };
    let sounds: Vec<PitchKey> = theirs.iter().map(|p| s.sounding_key(n, p)).collect();
    rec.touch(s, loc.part, loc.bar)?;
    rec.reach(s, far.part, far.bar)?;
    for &i in &which {
        let w = s.sounding_key(ev, &ps[i]);
        if !sounds.contains(&w) {
            let found: Vec<String> = sounds.iter().map(|k| pitch_name(*k)).collect();
            let said = format!(
                "a tie from {} wants {} next, and {} is {}",
                note_words(s, &loc),
                pitch_name(w),
                note_words(s, &far),
                found.join(" ")
            );
            return Err(at_note(refused(Refused::Tie, said), s, &loc, ev));
        }
        let (from, to) = (s.written_key(ev, w), s.written_key(n, w));
        if s.spans.tied_into(n, to, &[TieWay::Next, TieWay::Held]) {
            continue;
        }
        if let Kind::Pitches(ps) = &mut s.notes[ev].kind {
            ps[i].tie = true;
            ps[i].held = false;
        }
        let id = s.spans.push(
            SpanKind::Tie(TieWay::Next),
            Anchor::Pitch(ev, from),
            Anchor::Pitch(n, to),
        );
        rec.new_spans.push(id);
        rec.span = Some(id);
    }
    order_ties(s, ev);
    // the note it lands on, reached by ties alone, sings nothing
    if let Some((verse, syl)) = s.notes[n].lyrics.iter().next() {
        if only_tied(s, n) {
            let said = format!(
                "{} sings '{}'; a tied note sings nothing",
                note_words(s, &far),
                syl.text
            );
            let _ = verse;
            return Err(at_note(refused(Refused::Syllable, said), s, &far, n));
        }
    }
    Ok(())
}

/// The ties out of a chord in the order the file has them: a tie is read when its end is, so in
/// the order their ends are written (where they end, and the pitch they end on there), not
/// after those there (one made is put among them).
fn order_ties(s: &mut Score, ev: EventId) {
    let at_pitch = |a: &Anchor| -> usize {
        let Anchor::Pitch(n, k) = a else {
            return usize::MAX;
        };
        match s.notes.get(*n).map(|e| &e.kind) {
            Some(Kind::Pitches(ps)) => ps.iter().position(|p| p.key() == *k).unwrap_or(usize::MAX),
            _ => usize::MAX,
        }
    };
    let ends = |sp: &Span| {
        let end = sp.end.as_ref();
        let loc = end.and_then(|e| anchor_loc(s, e));
        (
            loc.map(|l| (l.bar, l.part, l.line, l.index)),
            end.map_or(usize::MAX, at_pitch),
            at_pitch(&sp.start),
        )
    };
    let ties: Vec<_> = s
        .spans
        .with_ids()
        .filter(|(_, sp)| matches!(sp.kind, SpanKind::Tie(_)) && sp.start.note() == Some(ev))
        .map(|(id, sp)| (ends(sp), id, sp.clone()))
        .collect();
    if ties.windows(2).all(|w| w[0].0 <= w[1].0) {
        return;
    }
    let mut ties = ties;
    ties.sort_by_key(|t| t.0);
    for (_, id, _) in &ties {
        s.spans.remove(*id);
    }
    for (_, id, sp) in ties {
        s.spans.push_as(id, sp);
    }
}

/// Whether every pitch of note `n` only goes on from a tie (so it takes no syllable): reached by
/// a tie, and not by a held one.
pub(super) fn only_tied(s: &Score, n: EventId) -> bool {
    match &s.notes[n].kind {
        Kind::Pitches(ps) => ps.iter().all(|p| {
            s.spans.tied_into(n, p.key(), TIED) && !s.spans.tied_into(n, p.key(), &[TieWay::Held])
        }),
        _ => false,
    }
}

/// A pitch of a note no longer tied.
fn clear_tie(s: &mut Score, ev: EventId, key: PitchKey) {
    if let Kind::Pitches(ps) = &mut s.notes[ev].kind {
        for p in ps.iter_mut().filter(|p| p.key() == key) {
            p.tie = false;
            p.held = false;
            p.respelt = false;
            p.to_grace = false;
        }
    }
}

/// A span taken away, the counters on its notes with it (a slur's counts, a pitch's tie, a
/// glissando's or a trill line's flags); a hairpin's, a line of dashes' or an ottava's marks
/// stay (the caller takes them). `lost`: it went with what it was on.
pub(super) fn take_away(s: &mut Score, rec: &mut Record, id: SpanId, lost: bool) -> Result<()> {
    let Some(span) = s.spans.get(id).cloned() else {
        return Ok(());
    };
    let a = anchor_loc(s, &span.start);
    let z = span.end.as_ref().and_then(|e| anchor_loc(s, e));
    for l in [&a, &z].into_iter().flatten() {
        rec.reach(s, l.part, l.bar)?;
    }
    let (from, to) = (span.start.note(), span.end.as_ref().and_then(Anchor::note));
    match span.kind {
        SpanKind::Slur => {
            if let Some(n) = from {
                let ev = &mut s.notes[n];
                if ev.slur_starts > 0 {
                    ev.slur_starts -= 1;
                } else {
                    ev.named_slur_starts.pop();
                }
            }
            if let Some(n) = to {
                let ev = &mut s.notes[n];
                if ev.slur_stops > 0 {
                    ev.slur_stops -= 1;
                } else {
                    ev.named_slur_stops.pop();
                }
            }
            // (a rest not printed that carried only the slur's end is time with nothing
            // written)
            for n in [from, to].into_iter().flatten() {
                unhide_bare(s, n);
            }
        }
        SpanKind::Tie(_) => {
            if let Anchor::Pitch(n, key) = span.start {
                let others = s.spans.with_ids().any(|(i, sp)| {
                    i != id && matches!(sp.kind, SpanKind::Tie(_)) && sp.start == span.start
                });
                if !others {
                    clear_tie(s, n, key);
                }
            }
        }
        SpanKind::Glissando => {
            if let Some(n) = from {
                s.notes[n].gliss_start = false;
            }
        }
        SpanKind::TrillLine => {
            if let (Some(f), Some(t)) = (from, to) {
                if f == t {
                    s.notes[f].wavy_whole = false;
                } else {
                    s.notes[f].wavy_start = false;
                    s.notes[t].wavy_stop = false;
                }
            }
        }
        SpanKind::Hairpin | SpanKind::Dashes | SpanKind::Ottava => {}
    }
    s.spans.remove(id);
    if lost {
        let bar = |l: &Option<Loc>| l.as_ref().map_or(usize::MAX, |l| l.bar);
        rec.lost.push(Lost::Span {
            span: id,
            kind: span.kind,
            bars: (bar(&a), bar(&z)),
        });
    }
    Ok(())
}

/// The note an anchor names, and where it is.
fn note_at(s: &Score, a: &Anchor) -> Result<(Loc, EventId)> {
    let Some(n) = a.note() else {
        let said = "a span is made, and its ends moved, from note to note";
        return Err(refused(Refused::Span, said));
    };
    Ok((event(s, n)?, n))
}

/// The refusal of a slur's end on time with nothing written, which `.fmn` gives no mark.
fn slur_on_space(s: &Score, ends: &[(&Loc, EventId)]) -> Result<()> {
    for &(l, n) in ends {
        if s.notes[n].kind == Kind::Space {
            let said = format!(
                "{} is time with nothing written: a slur does not start or end on it",
                note_words(s, l)
            );
            return Err(at_note(refused(Refused::Span, said), s, l, n));
        }
    }
    Ok(())
}

/// A mark put just before a note, or just after it: its id.
fn put_mark(
    s: &mut Score,
    rec: &mut Record,
    at: &Loc,
    after: bool,
    kind: DirKind,
) -> Result<MarkId> {
    rec.touch(s, at.part, at.bar)?;
    let id = s.new_mark_id();
    let i = at.index + usize::from(after);
    let mark = Item::Dir(DirEv {
        kind,
        at: Q::ZERO,
        id,
    });
    insert_at(s, at, i, mark)?;
    Ok(id)
}

/// A mark taken out of its line.
fn take_mark(s: &mut Score, rec: &mut Record, id: MarkId) -> Result<DirEv> {
    let loc = mark(s, id)?;
    rec.touch(s, loc.part, loc.bar)?;
    let Item::Dir(d) = remove_at(s, &loc)? else {
        return Err(not_there("mark"));
    };
    drop_if_empty(s, loc.part, loc.bar, loc.line);
    Ok(d)
}

/// When a note ends: its bar and the time there.
fn note_end(s: &Score, loc: &Loc, n: EventId) -> (usize, Q) {
    let ev = &s.notes[n];
    (loc.bar, ev.onset + ev.dur)
}

/// The refusal of a span whose end is not after its start.
fn backwards(s: &Score, a: &Loc, z: &Loc) -> Refusal {
    let said = format!(
        "a span runs forward: {} is not after {}",
        note_words(s, z),
        note_words(s, a)
    );
    refused(Refused::Span, said)
        .bar(number(s, a.bar))
        .voice(a.voice(s))
}

/// The staves' marks of a kind as spans: where each starts and stops, for what would overlap.
fn mark_spans(s: &Score, kind: SpanKind, skip: Option<SpanId>) -> Vec<(Loc, Moment, Moment)> {
    let mut out = Vec::new();
    for (id, sp) in s.spans.with_ids().filter(|(_, sp)| sp.kind == kind) {
        if Some(id) == skip {
            continue;
        }
        let (Some(a), Some(z)) = (
            anchor_loc(s, &sp.start),
            sp.end.as_ref().and_then(|e| anchor_loc(s, e)),
        ) else {
            continue;
        };
        let (wa, wz) = (when(s, &a), when(s, &z));
        out.push((a, wa, wz));
    }
    out
}

/// Whether `[a, z]` and `[b, y]` overlap (touching is not).
fn overlap(a: (usize, Q), z: (usize, Q), b: (usize, Q), y: (usize, Q)) -> bool {
    earlier(a, y) && earlier(b, z)
}

/// A span made from note to note.
pub(super) fn add_span(
    s: &mut Score,
    rec: &mut Record,
    kind: NewSpan,
    from: Anchor,
    to: Anchor,
) -> Result<()> {
    let (a, f) = note_at(s, &from)?;
    let (z, t) = note_at(s, &to)?;
    let part_of = |l: &Loc| l.part;
    if part_of(&a) != part_of(&z) {
        let said = "a span's ends are in one part";
        return Err(at_note(refused(Refused::Span, said), s, &a, f));
    }
    let (wa, wz) = (when(s, &a), when(s, &z));
    match kind {
        NewSpan::Slur => {
            if !earlier(wa, wz) {
                return Err(backwards(s, &a, &z));
            }
            slur_on_space(s, &[(&a, f), (&z, t)])?;
            rec.reach(s, a.part, a.bar)?;
            rec.reach(s, z.part, z.bar)?;
            s.notes[f].slur_starts += 1;
            s.notes[t].slur_stops += 1;
            let id = s
                .spans
                .push(SpanKind::Slur, Anchor::Note(f), Anchor::Note(t));
            rec.new_spans.push(id);
            rec.span = Some(id);
        }
        NewSpan::Glissando => {
            let next = next_in_voice(s, &a).map(|x| x.1);
            let pitched = |n: EventId| matches!(s.notes[n].kind, Kind::Pitches(_));
            if next != Some(t) || !pitched(f) || !pitched(t) || s.notes[f].gliss_start {
                let said = format!(
                    "a glissando runs from a note to its voice's next note: {} to {} is not that",
                    note_words(s, &a),
                    note_words(s, &z)
                );
                return Err(at_note(refused(Refused::Span, said), s, &a, f));
            }
            rec.touch(s, a.part, a.bar)?;
            rec.reach(s, z.part, z.bar)?;
            s.notes[f].gliss_start = true;
            let id = s
                .spans
                .push(SpanKind::Glissando, Anchor::Note(f), Anchor::Note(t));
            rec.new_spans.push(id);
            rec.span = Some(id);
        }
        NewSpan::TrillLine => {
            let ev = &s.notes[f];
            let has_trill = ev.articulations.iter().any(|m| m == "trill-mark");
            let open = ev.wavy_start || ev.wavy_whole || s.notes[t].wavy_stop;
            if !has_trill || open || a.line != z.line || (f != t && !earlier(wa, wz)) {
                let said = format!(
                    "a trill's line runs from a note with a trill sign (-tr) to a later note of its voice: {} to {} is not that",
                    note_words(s, &a),
                    note_words(s, &z)
                );
                return Err(at_note(refused(Refused::Span, said), s, &a, f));
            }
            rec.touch(s, a.part, a.bar)?;
            rec.touch(s, z.part, z.bar)?;
            if f == t {
                s.notes[f].wavy_whole = true;
            } else {
                s.notes[f].wavy_start = true;
                s.notes[t].wavy_stop = true;
            }
            let id = s
                .spans
                .push(SpanKind::TrillLine, Anchor::Note(f), Anchor::Note(t));
            rec.new_spans.push(id);
            rec.span = Some(id);
        }
        NewSpan::Crescendo | NewSpan::Diminuendo | NewSpan::Dashes { .. } | NewSpan::Ottava(_) => {
            let end = note_end(s, &z, t);
            if a.line.0 != z.line.0 || !earlier(wa, end) {
                let said = format!(
                    "a hairpin, a line of dashes or an ottava line runs forward on one staff: {} to {} does not",
                    note_words(s, &a),
                    note_words(s, &z)
                );
                return Err(at_note(refused(Refused::Span, said), s, &a, f));
            }
            let (span_kind, open, close) = match &kind {
                NewSpan::Crescendo => (
                    SpanKind::Hairpin,
                    DirKind::Wedge("crescendo", 1),
                    DirKind::Wedge("stop", 1),
                ),
                NewSpan::Diminuendo => (
                    SpanKind::Hairpin,
                    DirKind::Wedge("diminuendo", 1),
                    DirKind::Wedge("stop", 1),
                ),
                NewSpan::Dashes { text, above } => {
                    super::words::check_text(text)?;
                    let words = DirKind::Words {
                        text: text.clone(),
                        above: *above,
                        dashes: true,
                    };
                    (SpanKind::Dashes, words, DirKind::DashesStop)
                }
                NewSpan::Ottava(o) => {
                    if ![1, 2, -1, -2].contains(o) {
                        let said =
                            format!("an ottava line shifts by 1 or 2 octaves up or down, not {o}");
                        return Err(refused(Refused::Span, said));
                    }
                    (SpanKind::Ottava, DirKind::Octave(*o), DirKind::Octave(0))
                }
                NewSpan::Slur | NewSpan::TrillLine | NewSpan::Glissando => {
                    return Err(refused(Refused::Span, "a span of notes has no marks"));
                }
            };
            // one at a time: a hairpin and an ottava line on its staff, a line of dashes in
            // its voice
            let clash = mark_spans(s, span_kind, None).into_iter().any(|(l, b, y)| {
                let same = match span_kind {
                    SpanKind::Dashes => l.part == a.part && l.line == a.line,
                    _ => l.part == a.part && l.line.0 == a.line.0,
                };
                same && overlap(wa, end, b, y)
            });
            if clash {
                let said = format!(
                    "one is open already where {} to {} would be",
                    note_words(s, &a),
                    note_words(s, &z)
                );
                return Err(at_note(refused(Refused::Span, said), s, &a, f));
            }
            let start = put_mark(s, rec, &a, false, open)?;
            let z = event(s, t)?;
            let stop = put_mark(s, rec, &z, true, close)?;
            if span_kind == SpanKind::Ottava {
                rec.over.extend(a.bar..=z.bar);
            }
            let id = s
                .spans
                .push(span_kind, Anchor::Mark(start), Anchor::Mark(stop));
            rec.new_spans.push(id);
            rec.span = Some(id);
            rec.mark = Some(start);
        }
    }
    Ok(())
}

/// One end of a span moved to another note.
pub(super) fn move_end(
    s: &mut Score,
    rec: &mut Record,
    id: SpanId,
    which: End,
    to: Anchor,
) -> Result<()> {
    let span = s.spans.get(id).cloned().ok_or_else(|| no_span(id))?;
    let (z, t) = note_at(s, &to)?;
    let start_loc = anchor_loc(s, &span.start);
    let end_loc = span.end.as_ref().and_then(|e| anchor_loc(s, e));
    let (Some(sa), Some(sz)) = (start_loc, end_loc) else {
        return Err(no_span(id));
    };
    if sa.part != z.part {
        let said = "a span's ends are in one part";
        return Err(at_note(refused(Refused::Span, said), s, &z, t));
    }
    match span.kind {
        SpanKind::Slur => {
            let (Some(f0), Some(t0)) =
                (span.start.note(), span.end.as_ref().and_then(Anchor::note))
            else {
                return Err(no_span(id));
            };
            let (new_start, new_end) = match which {
                End::Start => ((z.clone(), t), (sz.clone(), t0)),
                End::Stop => ((sa.clone(), f0), (z.clone(), t)),
            };
            if !earlier(when(s, &new_start.0), when(s, &new_end.0)) {
                return Err(backwards(s, &new_start.0, &new_end.0));
            }
            slur_on_space(s, &[(&z, t)])?;
            for l in [&sa, &sz, &z] {
                rec.reach(s, l.part, l.bar)?;
            }
            match which {
                End::Start => {
                    let ev = &mut s.notes[f0];
                    if ev.slur_starts > 0 {
                        ev.slur_starts -= 1;
                    } else {
                        ev.named_slur_starts.pop();
                    }
                    s.notes[t].slur_starts += 1;
                }
                End::Stop => {
                    let ev = &mut s.notes[t0];
                    if ev.slur_stops > 0 {
                        ev.slur_stops -= 1;
                    } else {
                        ev.named_slur_stops.pop();
                    }
                    s.notes[t].slur_stops += 1;
                }
            }
            s.spans
                .set_ends(id, Anchor::Note(new_start.1), Some(Anchor::Note(new_end.1)));
        }
        SpanKind::Hairpin | SpanKind::Dashes | SpanKind::Ottava => {
            let moving = match which {
                End::Start => Some(&span.start),
                End::Stop => span.end.as_ref(),
            };
            let Some(Anchor::Mark(m)) = moving else {
                return Err(no_span(id));
            };
            // where it would stand against the other end
            let here = match which {
                End::Start => when(s, &z),
                End::Stop => note_end(s, &z, t),
            };
            let ok = match which {
                End::Start => earlier(here, when(s, &sz)),
                End::Stop => earlier(when(s, &sa), here),
            };
            let same_staff = match span.kind {
                SpanKind::Dashes => z.line == sa.line,
                _ => z.line.0 == sa.line.0,
            };
            let clash = mark_spans(s, span.kind, Some(id))
                .into_iter()
                .any(|(l, b, y)| {
                    let same = l.part == sa.part && l.line.0 == sa.line.0;
                    let (lo, hi) = match which {
                        End::Start => (here, when(s, &sz)),
                        End::Stop => (when(s, &sa), here),
                    };
                    same && overlap(lo, hi, b, y)
                });
            if !ok || !same_staff || clash {
                let said = format!("its end cannot move to {}", note_words(s, &z));
                return Err(at_note(refused(Refused::Span, said), s, &z, t));
            }
            if span.kind == SpanKind::Ottava {
                rec.over.extend(sa.bar.min(z.bar)..=sz.bar.max(z.bar));
            }
            let d = take_mark(s, rec, *m)?;
            let z = event(s, t)?;
            rec.touch(s, z.part, z.bar)?;
            let i = z.index + usize::from(which == End::Stop);
            insert_at(s, &z, i, Item::Dir(d))?;
            rec.moved_spans.push(id);
        }
        SpanKind::TrillLine => {
            let (Some(f0), Some(t0)) =
                (span.start.note(), span.end.as_ref().and_then(Anchor::note))
            else {
                return Err(no_span(id));
            };
            let (nf, nt) = match which {
                End::Start => (t, t0),
                End::Stop => (f0, t),
            };
            let has_trill = s.notes[nf].articulations.iter().any(|m| m == "trill-mark");
            let (lf, lt) = (event(s, nf)?, event(s, nt)?);
            if f0 == t0
                || nf == nt
                || !has_trill
                || lf.line != lt.line
                || !earlier(when(s, &lf), when(s, &lt))
            {
                let said = format!("its end cannot move to {}", note_words(s, &z));
                return Err(at_note(refused(Refused::Span, said), s, &z, t));
            }
            for l in [&sa, &sz, &z] {
                rec.touch(s, l.part, l.bar)?;
            }
            s.notes[f0].wavy_start = false;
            s.notes[t0].wavy_stop = false;
            s.notes[nf].wavy_start = true;
            s.notes[nt].wavy_stop = true;
            s.spans
                .set_ends(id, Anchor::Note(nf), Some(Anchor::Note(nt)));
        }
        SpanKind::Tie(_) | SpanKind::Glissando => {
            let said = "a tie or a glissando lands on its voice's next note: take it off and make it again instead";
            return Err(refused(Refused::Span, said));
        }
    }
    rec.moved_spans.push(id);
    rec.span = Some(id);
    Ok(())
}

fn no_span(id: SpanId) -> Refusal {
    let said = format!("there is no span {} in the score", id.0);
    refused(Refused::NoSuchSpan { span: id }, said)
}

/// A span taken away, with its marks.
pub(super) fn remove(s: &mut Score, rec: &mut Record, id: SpanId) -> Result<()> {
    let span = s.spans.get(id).cloned().ok_or_else(|| no_span(id))?;
    if span.kind == SpanKind::Ottava {
        let bars: Vec<usize> = [Some(&span.start), span.end.as_ref()]
            .into_iter()
            .flatten()
            .filter_map(|a| anchor_loc(s, a).map(|l| l.bar))
            .collect();
        if let (Some(lo), Some(hi)) = (bars.iter().min(), bars.iter().max()) {
            rec.over.extend(*lo..=*hi);
        }
    }
    take_away(s, rec, id, false)?;
    for a in [Some(&span.start), span.end.as_ref()].into_iter().flatten() {
        if let Anchor::Mark(m) = a {
            take_mark(s, rec, *m)?;
            forget_mark(s, *m);
        }
    }
    Ok(())
}

/// The ties (onto a voice's next note) and glissandos with an end in `bars` that the `.fmn`
/// pairing would not land where they land, and the syllables there on notes that sing nothing
/// (a rest, a grace note, a note reached by a tie alone), each with what refuses it, by a name
/// of its own.
pub(super) fn misjoined(s: &Score, bars: &BTreeSet<usize>) -> Vec<(String, Refusal)> {
    let mut out = Vec::new();
    for (id, sp) in s.spans.with_ids() {
        let tie = sp.kind == SpanKind::Tie(TieWay::Next);
        if !tie && sp.kind != SpanKind::Glissando {
            continue;
        }
        let (Some(a), Some(z)) = (
            anchor_loc(s, &sp.start),
            sp.end.as_ref().and_then(|e| anchor_loc(s, e)),
        ) else {
            continue;
        };
        if !bars.contains(&a.bar) && !bars.contains(&z.bar) {
            continue;
        }
        let (Some(f), Some(t)) = (sp.start.note(), sp.end.as_ref().and_then(Anchor::note)) else {
            continue;
        };
        let next = next_in_voice(s, &a).map(|x| x.1);
        // (whether a tie lands on its pitch, written at one octave: a tie misjoined so before
        // and now no longer so is misjoined anew)
        let mut lands_at = true;
        let ok = if tie {
            let Anchor::Pitch(_, key) = sp.start else {
                continue;
            };
            let sounding = |n: EventId, k: PitchKey| {
                let o = s.derived.get(n).map_or(0, |d| d.ottava);
                (k.0, k.1, k.2 + o)
            };
            let w = sounding(f, key);
            let has = |n: EventId| match &s.notes[n].kind {
                Kind::Pitches(ps) => ps.iter().any(|p| s.sounding_key(n, p) == w),
                _ => false,
            };
            // (and written at one octave: a tie over an ottava line's edge, its ends written
            // octaves apart, is no tie the file can say)
            let ottava = |n: EventId| s.derived.get(n).map_or(0, |d| d.ottava);
            let lands = has(t) && ottava(f) == ottava(t);
            lands_at = lands;
            if next == Some(t) {
                lands
            } else {
                // into another voice: where the voice does not go on with the pitch, a note of
                // another voice of the part that starts where the tied note ends
                let ev = &s.notes[f];
                let end = ev.onset + ev.dur;
                let total = notes_in(line(s, &a))
                    .iter()
                    .fold(Q::ZERO, |q, &n| q + s.notes[n].dur);
                let ends = if end == total {
                    (a.bar + 1, Q::ZERO)
                } else {
                    (a.bar, end)
                };
                let other = z.part == a.part && z.line != a.line;
                lands && other && !next.is_some_and(has) && (z.bar, s.notes[t].onset) == ends
            }
        } else {
            next == Some(t)
        };
        if !ok {
            let what = if tie { "tie" } else { "glissando" };
            let said = format!(
                "the {what} from {} would no longer land on {}",
                note_words(s, &a),
                note_words(s, &z)
            );
            let r = at_note(refused(Refused::Tied, said), s, &a, f);
            out.push((format!("span {} {lands_at}", id.0), r));
        }
    }
    for &b in bars {
        for (pi, p) in s.parts.iter().enumerate() {
            let Some(m) = p.measures.get(b) else { continue };
            for (&line, items) in &m.voices {
                for (i, it) in items.iter().enumerate() {
                    let Item::Note(n) = it else { continue };
                    let ev = &s.notes[*n];
                    let Some((verse, syl)) = ev.lyrics.iter().next() else {
                        continue;
                    };
                    let why = if ev.grace.is_some() {
                        "a grace note sings nothing"
                    } else if !matches!(ev.kind, Kind::Pitches(_)) {
                        "a rest sings nothing"
                    } else if only_tied(s, *n) {
                        "a tied note sings nothing"
                    } else {
                        continue;
                    };
                    let loc = Loc {
                        part: pi,
                        bar: b,
                        line,
                        index: i,
                    };
                    let said = format!("{} sings '{}'; {why}", note_words(s, &loc), syl.text);
                    let r = at_note(refused(Refused::Syllable, said), s, &loc, *n);
                    out.push((format!("syllable {n} {verse}"), r));
                }
            }
        }
    }
    out
}

/// A score's slurs, each (the note it starts on, the note it ends on), in order.
fn slur_pairs(s: &Score) -> Vec<(EventId, EventId)> {
    let mut out: Vec<(EventId, EventId)> = s
        .spans
        .iter()
        .filter(|sp| sp.kind == SpanKind::Slur)
        .filter_map(|sp| Some((sp.start.note()?, sp.end.as_ref()?.note()?)))
        .collect();
    out.sort_unstable();
    out
}

/// The slurs the `.fmn` pairing makes of a score's notes' slur marks (`pair_slurs`, bar by bar
/// from the first), in order; `None` where it refuses them.
fn slurs_paired(s: &Score) -> Option<Vec<(EventId, EventId)>> {
    let mut d = s.clone();
    let ids: Vec<SpanId> = d
        .spans
        .with_ids()
        .filter(|(_, sp)| sp.kind == SpanKind::Slur)
        .map(|(i, _)| i)
        .collect();
    for id in ids {
        d.spans.remove(id);
    }
    let mut open = crate::fmn::place::Slurs::default();
    for bi in 0..d.bars.len() {
        crate::fmn::place::pair_slurs(&mut d, bi, &mut open).ok()?;
    }
    Some(slur_pairs(&d))
}

/// The slurs one list has and the other has not, each as often as it is over.
fn slurs_apart(a: &[(EventId, EventId)], b: &[(EventId, EventId)]) -> Vec<(EventId, EventId)> {
    let mut b = b.to_vec();
    let mut out = Vec::new();
    for x in a {
        match b.iter().position(|y| y == x) {
            Some(i) => {
                b.remove(i);
            }
            None => out.push(*x),
        }
    }
    out.extend(b);
    out.sort_unstable();
    out
}

/// What the `.fmn` pairing would make of the draft's slurs, from their marks: each the slur
/// the draft has. An operation after which one would pair otherwise (a slur added from a note
/// that starts another, whose ends the pairing would swap) is refused, unless it was so
/// before.
pub(super) fn check_slurs(before: &Score, after: &Score, bars: &BTreeSet<usize>) -> Result<()> {
    // (only where a slur was made, moved or taken away, or a bar changed holds a slur's mark)
    let marked = |s: &Score| {
        bars.iter().any(|&b| {
            s.parts.iter().any(|p| {
                p.measures.get(b).is_some_and(|m| {
                    m.voices.values().flatten().any(|it| match it {
                        Item::Note(n) => s.notes.get(*n).is_some_and(|ev| {
                            ev.slur_starts + ev.slur_stops > 0
                                || !ev.named_slur_starts.is_empty()
                                || !ev.named_slur_stops.is_empty()
                        }),
                        Item::Dir(_) => false,
                    })
                })
            })
        })
    };
    if slur_pairs(before) == slur_pairs(after) && !marked(before) && !marked(after) {
        return Ok(());
    }
    let (was, now) = (slur_pairs(before), slur_pairs(after));
    let Some(paired) = slurs_paired(after) else {
        if slurs_paired(before).is_none() {
            return Ok(());
        }
        let said = "the slurs' marks would not pair: a slur would end that never began, or one would never end";
        return Err(refused(Refused::Span, said));
    };
    let apart = slurs_apart(&now, &paired);
    if apart.is_empty() {
        return Ok(());
    }
    let was_apart = slurs_paired(before).map_or_else(Vec::new, |p| slurs_apart(&was, &p));
    let new: Vec<&(EventId, EventId)> = apart.iter().filter(|x| !was_apart.contains(x)).collect();
    let Some(&&(f, t)) = new.first() else {
        return Ok(());
    };
    let (a, z) = (find_event(after, f), find_event(after, t));
    let said = match (&a, &z) {
        (Some(a), Some(z)) => format!(
            "the slur from {} to {} would not pair so: .fmn's slur marks would pair it otherwise",
            note_words(after, a),
            note_words(after, z)
        ),
        _ => "a slur would not pair so: .fmn's slur marks would pair it otherwise".to_owned(),
    };
    let r = refused(Refused::Span, said);
    Err(match a {
        Some(a) => at_note(r, after, &a, f),
        None => r,
    })
}
