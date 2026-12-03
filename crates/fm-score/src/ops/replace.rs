//! A staff's bar given anew as `.fmn` text ([`super::Op::ReplaceVoices`]): its lines parsed in
//! the bar's place by the parser itself, then reconciled with what was there.
//!
//! A note of the new lines that is in the same voice at the same moment with the same pitches
//! and length as one that was there keeps that note's id, and with it the spans on it; a mark
//! likewise. What the text says of the joins (a tie's `~`, a slur's `(` `)`, a hairpin's `\<`
//! `\!`, a line of dashes', an ottava line's, a glissando's, a trill line's) decides which spans
//! stay: a span whose end here is said again stays; one whose end is not goes; one that crossed
//! the bar line takes the end the text gives it here where one of its kind is said and left
//! over, and is lost otherwise. What is said and left over makes new spans in the bar, and is
//! refused where it makes none (a `(` that closes nowhere). A `~` on the bar's last note ties
//! into the next bar's note where its pitch is there.

use super::find::*;
use super::joins::only_tied;
use super::{refused, Lost, Record, StaffRef};
use crate::fmn::parse::{lyric_text, parse_line, parse_target, strip_comment, OpenBar, Words};
use crate::model::*;
use crate::refusal::{Edit as Refused, Refusal, Result};
use crate::Q;
use std::collections::{BTreeMap, BTreeSet};

type Line = (u8, u8);

/// What a note is, to match it with what was there: its moment, its length, whether it is a
/// grace note, and its pitches (or what kind of rest).
fn note_sig(ev: &NoteEv) -> (Q, Q, bool, String) {
    let kind = match &ev.kind {
        Kind::Pitches(ps) => {
            let keys: Vec<PitchKey> = ps.iter().map(Pitch::key).collect();
            format!("{keys:?}")
        }
        k => format!("{k:?}"),
    };
    (ev.onset, ev.dur, ev.grace.is_some(), kind)
}

/// The refusal of the text given, in its words.
fn text_refusal(s: &Score, bar: usize, e: Refusal) -> Refusal {
    let said = format!("bar {}: {}", number(s, bar), e.sentence());
    refused(Refused::Text(Box::new(e)), said).bar(number(s, bar))
}

/// Where each note and mark of a part's bar is: (line, index).
fn places(s: &Score, part: usize, bar: usize) -> (BTreeMap<EventId, Loc>, BTreeMap<MarkId, Loc>) {
    let mut notes = BTreeMap::new();
    let mut marks = BTreeMap::new();
    for (&line, items) in &s.parts[part].measures[bar].voices {
        for (index, it) in items.iter().enumerate() {
            let loc = Loc {
                part,
                bar,
                line,
                index,
            };
            match it {
                Item::Note(n) => {
                    notes.insert(*n, loc);
                }
                Item::Dir(d) => {
                    marks.insert(d.id, loc);
                }
            }
        }
    }
    (notes, marks)
}

/// The order things stand in in a staff's bar: by time, then line, then place in the line.
fn order(s: &Score, a: &Loc, b: &Loc) -> std::cmp::Ordering {
    let (x, y) = (when(s, a).1, when(s, b).1);
    let time = if x.lt(y) {
        std::cmp::Ordering::Less
    } else if y.lt(x) {
        std::cmp::Ordering::Greater
    } else {
        std::cmp::Ordering::Equal
    };
    time.then((a.line, a.index).cmp(&(b.line, b.index)))
}

pub(super) fn replace_voices(
    s: &mut Score,
    rec: &mut Record,
    bar: usize,
    staff: StaffRef,
    fmn: &str,
) -> Result<()> {
    let part = s.parts.iter().position(|p| p.id == staff.part);
    let Some(pi) =
        part.filter(|&p| (1..=s.parts[p].staves).contains(&staff.staff) && bar < s.bars.len())
    else {
        let said = format!(
            "there is no staff {}.{} in bar {bar}",
            staff.part, staff.staff
        );
        return Err(refused(Refused::NoSuchPlace, said));
    };
    rec.touch(s, pi, bar)?;
    // (a line's end, and a tab, are the text's own; any other control character a file
    // cannot hold)
    if fmn
        .chars()
        .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
    {
        let said = format!(
            "bar {}: the text holds a character a file cannot hold",
            number(s, bar)
        );
        return Err(refused(Refused::NoSuchPlace, said).bar(number(s, bar)));
    }
    let st = staff.staff;
    // the text parsed, line by line, into a bar of its own
    let mut open = Some(OpenBar::default());
    let mut words = Words::default();
    for (i, raw) in fmn.lines().enumerate() {
        let ln = i + 1;
        let text = strip_comment(raw).trim();
        if text.is_empty() {
            continue;
        }
        let head = text.split(':').next().unwrap_or("");
        let who = head.split_whitespace().next().unwrap_or("");
        let ours = text.contains(':')
            && parse_target(who, s).is_ok_and(|(p, t, _)| p == staff.part && t == st);
        if !ours {
            let said = format!(
                "bar {}: line {ln} is not a line of staff {}.{st}'s voices or words: {text}",
                number(s, bar),
                staff.part
            );
            return Err(refused(Refused::NoSuchPlace, said).bar(number(s, bar)));
        }
        parse_line(text, ln, s, &mut words, &mut open)
            .map_err(|e| text_refusal(s, bar, e.on_line(ln, raw)))?;
    }
    // (the parser closes the bar only at its end, which a staff's lines never reach)
    let Some(open) = open else {
        return Err(not_there("bar being read"));
    };
    let new_lines: BTreeMap<Line, Vec<Item>> = open
        .voices
        .into_iter()
        .map(|((_, t, v), items)| ((t, v), items))
        .collect();
    for (p, t, v, verse) in open.words.lines.keys() {
        if !new_lines.contains_key(&(*t, *v)) {
            let said = format!(
                "bar {}: words for {p}.{t}/{v} (verse {verse}), which has no line",
                number(s, bar)
            );
            return Err(refused(Refused::Syllable, said).bar(number(s, bar)));
        }
    }

    // what was there
    let (old_notes, old_marks) = places(s, pi, bar);
    let old_notes: BTreeMap<EventId, Loc> = old_notes
        .into_iter()
        .filter(|(_, l)| l.line.0 == st)
        .collect();
    let old_marks: BTreeMap<MarkId, Loc> = old_marks
        .into_iter()
        .filter(|(_, l)| l.line.0 == st)
        .collect();
    let old_lines: BTreeMap<Line, Vec<Item>> = s.parts[pi].measures[bar]
        .voices
        .iter()
        .filter(|(k, _)| k.0 == st)
        .map(|(k, v)| (*k, v.clone()))
        .collect();
    let old_sigs: BTreeMap<EventId, (Q, Q, bool, String)> = old_notes
        .keys()
        .map(|&n| (n, note_sig(&s.notes[n])))
        .collect();
    let old_kinds: BTreeMap<MarkId, (String, Q)> = old_lines
        .values()
        .flatten()
        .filter_map(|it| match it {
            Item::Dir(d) => Some((d.id, (format!("{:?}", d.kind), d.at))),
            Item::Note(_) => None,
        })
        .collect();
    let old_lyrics: BTreeMap<EventId, BTreeMap<u32, Syllable>> = old_notes
        .keys()
        .map(|&n| (n, s.notes[n].lyrics.clone()))
        .collect();

    // the verses whose last syllable here is held on into the next bar
    let mut held_out: BTreeSet<(Line, u32)> = BTreeSet::new();
    for (&line, items) in &old_lines {
        let sung_here: Vec<EventId> = notes_in(items)
            .into_iter()
            .filter(|&n| sung(s, n))
            .collect();
        let verses: BTreeSet<u32> = sung_here
            .iter()
            .flat_map(|n| s.notes[*n].lyrics.keys().copied())
            .collect();
        for verse in verses {
            let last = sung_here
                .iter()
                .rposition(|n| s.notes[*n].lyrics.contains_key(&verse));
            if let Some(i) = last {
                let held = s.notes[sung_here[i]]
                    .lyrics
                    .get(&verse)
                    .is_some_and(|l| l.extend);
                if i + 1 == sung_here.len() && held {
                    held_out.insert((line, verse));
                }
            }
        }
    }

    // the new lines in place, laid out
    let m = &mut s.parts[pi].measures[bar];
    m.voices.retain(|k, _| k.0 != st);
    m.voices.extend(new_lines);
    let mut carry = super::carry_before(s, bar)?;
    crate::derive::derive_bar(s, bar, &mut carry).map_err(|e| text_refusal(s, bar, e))?;

    // notes matched: the new keeps the old's id
    let mut alive: BTreeSet<EventId> = BTreeSet::new();
    let lines: Vec<Line> = s.parts[pi].measures[bar]
        .voices
        .keys()
        .copied()
        .filter(|k| k.0 == st)
        .collect();
    for &line in &lines {
        let items = s.parts[pi].measures[bar].voices[&line].clone();
        for (i, it) in items.iter().enumerate() {
            match it {
                Item::Note(n) => {
                    let sig = note_sig(&s.notes[*n]);
                    let old = old_notes
                        .iter()
                        .find(|(o, l)| {
                            l.line == line && !alive.contains(*o) && old_sigs.get(*o) == Some(&sig)
                        })
                        .map(|(o, _)| *o);
                    if let Some(o) = old {
                        s.notes[o] = s.notes[*n].clone();
                        // (its span ends said alone with it)
                        match s.lone_notes.remove(n) {
                            Some(l) => s.lone_notes.insert(o, l),
                            None => s.lone_notes.remove(&o),
                        };
                        if let Some(d) = s.derived.get(*n).cloned() {
                            if let Some(slot) = s.derived.get_mut(o) {
                                *slot = d;
                            }
                        }
                        tombstone(s, *n);
                        let at = Loc {
                            part: pi,
                            bar,
                            line,
                            index: i,
                        };
                        *item_mut(s, &at)? = Item::Note(o);
                        alive.insert(o);
                    }
                }
                Item::Dir(d) => {
                    let key = (format!("{:?}", d.kind), d.at);
                    let here = Loc {
                        part: pi,
                        bar,
                        line,
                        index: i,
                    };
                    let taken: BTreeSet<MarkId> = super::find::line(s, &here)
                        .iter()
                        .filter_map(|it| match it {
                            Item::Dir(d) => Some(d.id),
                            Item::Note(_) => None,
                        })
                        .collect();
                    let old = old_marks
                        .iter()
                        .find(|(o, l)| {
                            l.line == line && !taken.contains(*o) && old_kinds.get(*o) == Some(&key)
                        })
                        .map(|(o, _)| *o);
                    if let Some(o) = old {
                        let new = d.id;
                        if let Item::Dir(d) = item_mut(s, &here)? {
                            d.id = o;
                        }
                        super::find::rename_mark(s, new, o);
                    }
                }
            }
        }
    }
    // the notes gone, and their syllables
    for (&o, loc) in &old_notes {
        if !alive.contains(&o) {
            for (verse, syl) in old_lyrics.get(&o).into_iter().flatten() {
                rec.lost.push(Lost::Syllable {
                    bar: loc.bar,
                    verse: *verse,
                    text: syl.text.clone(),
                });
            }
            tombstone(s, o);
        }
    }

    let (here_notes, here_marks) = places(s, pi, bar);
    let here_notes: BTreeMap<EventId, Loc> = here_notes
        .into_iter()
        .filter(|(_, l)| l.line.0 == st)
        .collect();
    let here_marks: BTreeMap<MarkId, Loc> = here_marks
        .into_iter()
        .filter(|(_, l)| l.line.0 == st)
        .collect();
    // (the marks gone: what is said of them by their ids goes with them)
    for o in old_marks.keys().filter(|o| !here_marks.contains_key(o)) {
        super::find::forget_mark(s, *o);
    }
    let j = Joins {
        bar,
        old_notes: old_notes.keys().copied().collect(),
        old_marks: old_marks.keys().copied().collect(),
        here_notes,
        here_marks,
    };
    j.ties(s, rec)?;
    j.paired(s, rec, SpanKind::Slur)?;
    j.paired(s, rec, SpanKind::TrillLine)?;
    j.glissandos(s, rec)?;
    for kind in [SpanKind::Hairpin, SpanKind::Dashes, SpanKind::Ottava] {
        j.marked(s, rec, kind)?;
    }
    lyrics(
        s,
        rec,
        pi,
        bar,
        &lines,
        &open.words,
        &old_lines,
        &old_lyrics,
        &held_out,
    )?;
    Ok(())
}

/// The staff's bar as the joins see it: the notes and marks that were there, and those that
/// are.
struct Joins {
    bar: usize,
    old_notes: BTreeSet<EventId>,
    old_marks: BTreeSet<MarkId>,
    here_notes: BTreeMap<EventId, Loc>,
    here_marks: BTreeMap<MarkId, Loc>,
}

impl Joins {
    /// Whether an anchor was or is in the staff's bar.
    fn here(&self, a: &Anchor) -> bool {
        match a {
            Anchor::Mark(m) => self.old_marks.contains(m) || self.here_marks.contains_key(m),
            a => a
                .note()
                .is_some_and(|n| self.old_notes.contains(&n) || self.here_notes.contains_key(&n)),
        }
    }
    /// Whether an anchor in the staff's bar is still there.
    fn alive(&self, a: &Anchor) -> bool {
        match a {
            Anchor::Mark(m) => self.here_marks.contains_key(m),
            a => a.note().is_some_and(|n| self.here_notes.contains_key(&n)),
        }
    }
    /// The spans of a kind with an end in the staff's bar.
    fn spans_of(&self, s: &Score, kind: impl Fn(SpanKind) -> bool) -> Vec<(SpanId, Span)> {
        s.spans
            .with_ids()
            .filter(|(_, sp)| kind(sp.kind))
            .filter(|(_, sp)| self.here(&sp.start) || sp.end.as_ref().is_some_and(|e| self.here(e)))
            .map(|(i, sp)| (i, sp.clone()))
            .collect()
    }
    fn where_is(&self, s: &Score, n: EventId) -> Result<Loc> {
        match self.here_notes.get(&n) {
            Some(l) => Ok(l.clone()),
            None => event(s, n),
        }
    }

    /// Ties: a `~` said keeps the tie that was there, or makes one to the voice's next note; a
    /// tie into the bar whose note went lands on the voice's first note again where its pitch
    /// is there, and is lost otherwise.
    fn ties(&self, s: &mut Score, rec: &mut Record) -> Result<()> {
        for (id, sp) in self.spans_of(s, |k| matches!(k, SpanKind::Tie(_))) {
            let Anchor::Pitch(f, from) = sp.start else {
                continue;
            };
            let end = sp.end.clone();
            if self.here(&sp.start) {
                let said = self.alive(&sp.start)
                    && matches!(&s.notes[f].kind, Kind::Pitches(ps) if ps.iter().any(|p| p.key() == from && p.tie));
                let lands = end.as_ref().is_none_or(|e| !self.here(e) || self.alive(e));
                if !(said && lands) {
                    if let Some(z) = end.as_ref().and_then(|e| anchor_loc(s, e)) {
                        rec.reach(s, z.part, z.bar)?;
                    }
                    s.spans.remove(id);
                    if !self.alive(&sp.start) {
                        let a = end
                            .as_ref()
                            .and_then(|e| anchor_loc(s, e))
                            .map_or(self.bar, |l| l.bar);
                        rec.lost.push(Lost::Span {
                            span: id,
                            kind: sp.kind,
                            bars: (self.bar, a),
                        });
                    }
                }
                continue;
            }
            // into the bar from outside it
            let Some(e) = end else { continue };
            if self.alive(&e) {
                continue;
            }
            let a = event(s, f)?;
            rec.reach(s, a.part, a.bar)?;
            let w = (
                from.0,
                from.1,
                from.2 + s.derived.get(f).map_or(0, |d| d.ottava),
            );
            let next = next_in_voice(s, &a).filter(|(_, t)| match &s.notes[*t].kind {
                Kind::Pitches(ps) => ps.iter().any(|p| s.sounding_key(*t, p) == w),
                _ => false,
            });
            match next {
                Some((_, t)) if sp.kind == SpanKind::Tie(TieWay::Next) => {
                    let to = s.written_key(t, w);
                    s.spans
                        .set_ends(id, sp.start.clone(), Some(Anchor::Pitch(t, to)));
                }
                _ => {
                    rec.touch(s, a.part, a.bar)?;
                    s.spans.remove(id);
                    if let Kind::Pitches(ps) = &mut s.notes[f].kind {
                        for p in ps.iter_mut().filter(|p| p.key() == from) {
                            p.tie = false;
                            p.held = false;
                        }
                    }
                    rec.lost.push(Lost::Span {
                        span: id,
                        kind: sp.kind,
                        bars: (a.bar, self.bar),
                    });
                }
            }
        }
        // the ties said with none made yet
        for (&n, loc) in &self.here_notes {
            let Kind::Pitches(ps) = s.notes[n].kind.clone() else {
                continue;
            };
            for p in ps.iter().filter(|p| p.tie) {
                let key = p.key();
                let made = s.spans.iter().any(|sp| {
                    matches!(sp.kind, SpanKind::Tie(_)) && sp.start == Anchor::Pitch(n, key)
                });
                if made {
                    continue;
                }
                let w = s.sounding_key(n, p);
                let next = next_in_voice(s, loc).filter(|(_, t)| match &s.notes[*t].kind {
                    Kind::Pitches(qs) => qs.iter().any(|q| s.sounding_key(*t, q) == w),
                    _ => false,
                });
                let grace = s.notes[n].grace.is_some();
                match next {
                    Some((z, t)) if !p.held => {
                        rec.reach(s, z.part, z.bar)?;
                        let way = if grace {
                            TieWay::FromGrace
                        } else {
                            TieWay::Next
                        };
                        let to = s.written_key(t, w);
                        let id = s.spans.push(
                            SpanKind::Tie(way),
                            Anchor::Pitch(n, key),
                            Anchor::Pitch(t, to),
                        );
                        rec.new_spans.push(id);
                    }
                    // (a grace note's tie that lands nowhere is said with no span)
                    None if grace && !p.held => {}
                    _ => {
                        let said = if p.held {
                            format!(
                                "the held tie (~~) on {} cannot be made by an edit yet",
                                note_words(s, loc)
                            )
                        } else {
                            match next_in_voice(s, loc) {
                                Some((z, _)) => format!(
                                    "the tie on {} wants {} next, and {} has no {}",
                                    note_words(s, loc),
                                    pitch_name(w),
                                    note_words(s, &z),
                                    pitch_name(w)
                                ),
                                None => format!(
                                    "the tie on {} has no note after it to land on",
                                    note_words(s, loc)
                                ),
                            }
                        };
                        return Err(at_note(refused(Refused::Tie, said), s, loc, n));
                    }
                }
            }
        }
        Ok(())
    }

    /// Slurs (by their `(` and `)` counts) and trill lines (by their flags): a span whose ends
    /// here are said again stays; one that crossed the bar line takes an end said here and left
    /// over, and is lost where there is none; what is left over pairs in the bar.
    fn paired(&self, s: &mut Score, rec: &mut Record, kind: SpanKind) -> Result<()> {
        let slur = kind == SpanKind::Slur;
        let counts = |s: &Score, n: EventId| -> (u32, u32) {
            let ev = &s.notes[n];
            if slur {
                (
                    ev.slur_starts + ev.named_slur_starts.len() as u32,
                    ev.slur_stops + ev.named_slur_stops.len() as u32,
                )
            } else {
                // (a trill line's end said alone, `:open` `:end`, pairs with nothing)
                let lone = s.lone_notes.get(&n).copied().unwrap_or_default();
                (
                    u32::from(ev.wavy_start && !lone.trill_open),
                    u32::from(ev.wavy_stop && !lone.trill_end),
                )
            }
        };
        let mut starts: BTreeMap<EventId, u32> = BTreeMap::new();
        let mut stops: BTreeMap<EventId, u32> = BTreeMap::new();
        for &n in self.here_notes.keys() {
            let (a, z) = counts(s, n);
            starts.insert(n, a);
            stops.insert(n, z);
        }
        let mut loose: Vec<(SpanId, Span)> = Vec::new();
        for (id, sp) in self.spans_of(s, |k| k == kind) {
            // (a slur or a trill line is from note to note; one that ends nowhere goes)
            let (Some(f), Some(t)) = (sp.start.note(), sp.end.as_ref().and_then(Anchor::note))
            else {
                s.spans.remove(id);
                continue;
            };
            if !slur && f == t {
                // a trill line on one note: its flag
                let keep = self.alive(&sp.start) && s.notes[f].wavy_whole;
                if !keep {
                    s.spans.remove(id);
                }
                continue;
            }
            let left = |m: &BTreeMap<EventId, u32>, n: EventId| m.get(&n).copied().unwrap_or(0);
            let ok_start = !self.here(&sp.start) || (self.alive(&sp.start) && left(&starts, f) > 0);
            let ok_end = !self.here(&Anchor::Note(t))
                || (self.alive(&Anchor::Note(t)) && left(&stops, t) > 0);
            if ok_start && ok_end {
                if self.here(&sp.start) {
                    if let Some(k) = starts.get_mut(&f) {
                        *k = k.saturating_sub(1);
                    }
                }
                if self.here(&Anchor::Note(t)) {
                    if let Some(k) = stops.get_mut(&t) {
                        *k = k.saturating_sub(1);
                    }
                }
                continue;
            }
            loose.push((id, sp));
        }
        // what is left over, in the bar's order
        let mut left_starts: Vec<EventId> = Vec::new();
        let mut left_stops: Vec<EventId> = Vec::new();
        let mut by_time: Vec<(EventId, Loc)> = self
            .here_notes
            .iter()
            .map(|(n, l)| (*n, l.clone()))
            .collect();
        crate::sort_stable(&mut by_time, |a, b| order(s, &a.1, &b.1));
        // within the bar: a stop closes the latest start before it
        let mut pairs: Vec<(EventId, EventId)> = Vec::new();
        for &(n, _) in &by_time {
            for _ in 0..stops.get(&n).copied().unwrap_or(0) {
                match left_starts.pop() {
                    Some(a) => pairs.push((a, n)),
                    None => left_stops.push(n),
                }
            }
            for _ in 0..starts.get(&n).copied().unwrap_or(0) {
                left_starts.push(n);
            }
        }
        for (id, sp) in loose {
            let (Some(f), Some(t)) = (sp.start.note(), sp.end.as_ref().and_then(Anchor::note))
            else {
                continue;
            };
            let (start_here, end_here) = (self.here(&sp.start), self.here(&Anchor::Note(t)));
            let new = match (start_here, end_here) {
                (false, true) if !left_stops.is_empty() => Some((f, left_stops.remove(0))),
                (true, false) if !left_starts.is_empty() => Some((left_starts.remove(0), t)),
                _ => None,
            };
            match new {
                Some((a, z)) => {
                    s.spans.set_ends(id, Anchor::Note(a), Some(Anchor::Note(z)));
                    rec.moved_spans.push(id);
                    for n in [a, z] {
                        let l = self.where_is(s, n)?;
                        if l.bar != self.bar {
                            rec.reach(s, l.part, l.bar)?;
                        }
                    }
                }
                None => {
                    s.spans.remove(id);
                    // the far end, outside the bar, no longer counts it
                    let far = match (start_here, end_here) {
                        (false, _) => Some((f, true)),
                        (_, false) => Some((t, false)),
                        _ => None,
                    };
                    if let Some((n, is_start)) = far {
                        let l = self.where_is(s, n)?;
                        rec.touch(s, l.part, l.bar)?;
                        let ev = &mut s.notes[n];
                        match (slur, is_start) {
                            (true, true) => {
                                if ev.slur_starts > 0 {
                                    ev.slur_starts -= 1;
                                } else {
                                    ev.named_slur_starts.pop();
                                }
                            }
                            (true, false) => {
                                if ev.slur_stops > 0 {
                                    ev.slur_stops -= 1;
                                } else {
                                    ev.named_slur_stops.pop();
                                }
                            }
                            (false, true) => ev.wavy_start = false,
                            (false, false) => ev.wavy_stop = false,
                        }
                    }
                    let gone = !(self.alive(&sp.start) || !start_here)
                        || !(self.alive(&Anchor::Note(t)) || !end_here);
                    if gone && far.is_some() {
                        rec.lost.push(Lost::Span {
                            span: id,
                            kind,
                            bars: (self.bar, self.bar),
                        });
                    }
                }
            }
        }
        if let Some(&n) = left_starts.first().or(left_stops.first()) {
            let loc = &self.where_is(s, n)?;
            let what = if slur { "slur" } else { "trill line" };
            let said = if left_starts.contains(&n) {
                format!(
                    "a {what} opens on {} and closes nowhere",
                    note_words(s, loc)
                )
            } else {
                format!("a {what} closes on {} and none is open", note_words(s, loc))
            };
            return Err(at_note(refused(Refused::Span, said), s, loc, n));
        }
        for (a, z) in pairs {
            let id = s.spans.push(kind, Anchor::Note(a), Anchor::Note(z));
            rec.new_spans.push(id);
        }
        if !slur {
            for &n in self.here_notes.keys() {
                let made = s.spans.iter().any(|sp| {
                    sp.kind == kind
                        && sp.start == Anchor::Note(n)
                        && sp.end == Some(Anchor::Note(n))
                });
                if s.notes[n].wavy_whole && !made {
                    let id = s.spans.push(kind, Anchor::Note(n), Anchor::Note(n));
                    rec.new_spans.push(id);
                }
            }
        }
        Ok(())
    }

    /// Glissandos: from a note with its flag to its voice's next note.
    fn glissandos(&self, s: &mut Score, rec: &mut Record) -> Result<()> {
        for (id, sp) in self.spans_of(s, |k| k == SpanKind::Glissando) {
            let Some(f) = sp.start.note() else {
                s.spans.remove(id);
                continue;
            };
            let keep_start =
                !self.here(&sp.start) || (self.alive(&sp.start) && s.notes[f].gliss_start);
            if !keep_start {
                s.spans.remove(id);
                if let Some(z) = sp.end.as_ref().and_then(|e| anchor_loc(s, e)) {
                    rec.reach(s, z.part, z.bar)?;
                }
                continue;
            }
            let a = self.where_is(s, f)?;
            let next =
                next_in_voice(s, &a).filter(|(_, t)| matches!(s.notes[*t].kind, Kind::Pitches(_)));
            match next {
                Some((z, t)) => {
                    if sp.end != Some(Anchor::Note(t)) {
                        rec.reach(s, z.part, z.bar)?;
                        s.spans
                            .set_ends(id, sp.start.clone(), Some(Anchor::Note(t)));
                    }
                }
                None => {
                    rec.touch(s, a.part, a.bar)?;
                    s.spans.remove(id);
                    s.notes[f].gliss_start = false;
                    rec.lost.push(Lost::Span {
                        span: id,
                        kind: sp.kind,
                        bars: (a.bar, self.bar),
                    });
                }
            }
        }
        for (&n, loc) in &self.here_notes {
            let made = s
                .spans
                .iter()
                .any(|sp| sp.kind == SpanKind::Glissando && sp.start == Anchor::Note(n));
            // (one said alone, `-gliss:open`, slides to no note)
            let alone = s.lone_notes.get(&n).is_some_and(|l| l.gliss_open);
            if !s.notes[n].gliss_start || made || alone {
                continue;
            }
            let next =
                next_in_voice(s, loc).filter(|(_, t)| matches!(s.notes[*t].kind, Kind::Pitches(_)));
            let Some((z, t)) = next else {
                let said = format!(
                    "the glissando from {} has no note after it to land on",
                    note_words(s, loc)
                );
                return Err(at_note(refused(Refused::Span, said), s, loc, n));
            };
            rec.reach(s, z.part, z.bar)?;
            let id = s
                .spans
                .push(SpanKind::Glissando, Anchor::Note(n), Anchor::Note(t));
            rec.new_spans.push(id);
        }
        Ok(())
    }

    /// Hairpins, lines of dashes and ottava lines: by their marks.
    fn marked(&self, s: &mut Score, rec: &mut Record, kind: SpanKind) -> Result<()> {
        // (a hairpin alone, `\<:open` `\!:end`, pairs with nothing: an open one's span ends
        // nowhere, a close of none has no span)
        let opens = |k: &DirKind| match kind {
            SpanKind::Hairpin => matches!(k, DirKind::Wedge(w, n) if *w != "stop" && *n > 0),
            SpanKind::Dashes => matches!(k, DirKind::Words { dashes: true, .. }),
            _ => matches!(k, DirKind::Octave(o) if *o != 0),
        };
        let closes = |k: &DirKind| match kind {
            SpanKind::Hairpin => matches!(k, DirKind::Wedge("stop", n) if *n > 0),
            SpanKind::Dashes => matches!(k, DirKind::DashesStop),
            _ => matches!(k, DirKind::Octave(0)),
        };
        let open_alone = |k: &DirKind| {
            kind == SpanKind::Hairpin && matches!(k, DirKind::Wedge(w, 0) if *w != "stop")
        };
        let kind_of = |s: &Score, m: MarkId| -> Option<DirKind> {
            let l = find_mark(s, m)?;
            match item(s, &l)? {
                Item::Dir(d) => Some(d.kind.clone()),
                Item::Note(_) => None,
            }
        };
        // (where each of the bar's marks is, and what it is)
        let at = |m: &MarkId| {
            self.here_marks.get(m).cloned().unwrap_or(Loc {
                part: 0,
                bar: self.bar,
                line: (0, 0),
                index: usize::MAX,
            })
        };
        let used: BTreeSet<MarkId> = s
            .spans
            .iter()
            .flat_map(|sp| [Some(&sp.start), sp.end.as_ref()])
            .flatten()
            .filter_map(|a| match a {
                Anchor::Mark(m) => Some(*m),
                _ => None,
            })
            .collect();
        let mut marks: Vec<MarkId> = self
            .here_marks
            .keys()
            .copied()
            .filter(|m| !used.contains(m))
            // (a line said alone pairs with nothing)
            .filter(|m| !s.lone_marks.contains(m))
            .collect();
        crate::sort_stable(&mut marks, |a, b| order(s, &at(a), &at(b)));
        let mut left_opens: Vec<MarkId> = Vec::new();
        let mut left_closes: Vec<MarkId> = Vec::new();
        let mut left_alone: Vec<MarkId> = Vec::new();
        for &m in &marks {
            let Some(k) = kind_of(s, m) else { continue };
            if opens(&k) {
                left_opens.push(m);
            } else if closes(&k) {
                left_closes.push(m);
            } else if open_alone(&k) {
                left_alone.push(m);
            }
        }
        for (id, sp) in self.spans_of(s, |k| k == kind) {
            let Some(end) = sp.end.clone() else {
                // a hairpin never closed: its opening is the bar's next one alone
                if !self.here(&sp.start) || self.alive(&sp.start) {
                    continue;
                }
                if left_alone.is_empty() {
                    s.spans.remove(id);
                    rec.lost.push(Lost::Span {
                        span: id,
                        kind,
                        bars: (self.bar, self.bar),
                    });
                } else {
                    let a = left_alone.remove(0);
                    s.spans.set_ends(id, Anchor::Mark(a), None);
                    rec.moved_spans.push(id);
                }
                continue;
            };
            if (!self.here(&sp.start) || self.alive(&sp.start))
                && (!self.here(&end) || self.alive(&end))
            {
                continue;
            }
            let (Anchor::Mark(a), Anchor::Mark(z)) = (&sp.start, &end) else {
                continue;
            };
            let start = if self.here(&sp.start) && !self.alive(&sp.start) {
                (!left_opens.is_empty()).then(|| left_opens.remove(0))
            } else {
                Some(*a)
            };
            let stop = if self.here(&end) && !self.alive(&end) {
                (!left_closes.is_empty()).then(|| left_closes.remove(0))
            } else {
                Some(*z)
            };
            if kind == SpanKind::Ottava {
                rec.over.insert(self.bar);
            }
            match (start, stop) {
                (Some(a2), Some(z2)) => {
                    s.spans
                        .set_ends(id, Anchor::Mark(a2), Some(Anchor::Mark(z2)));
                    rec.moved_spans.push(id);
                }
                _ => {
                    // lost: its mark outside the bar goes with it
                    s.spans.remove(id);
                    for m in [start, stop].into_iter().flatten() {
                        if let Some(l) = find_mark(s, m) {
                            if self.here_marks.contains_key(&m) {
                                left_opens.retain(|x| *x != m);
                                left_closes.retain(|x| *x != m);
                                // (said in the text, it stays to pair below)
                                if kind_of(s, m).is_some_and(|k| opens(&k)) {
                                    left_opens.insert(0, m);
                                } else {
                                    left_closes.insert(0, m);
                                }
                                continue;
                            }
                            rec.touch(s, l.part, l.bar)?;
                            if kind == SpanKind::Ottava {
                                rec.over.extend(l.bar.min(self.bar)..=l.bar.max(self.bar));
                            }
                            remove_at(s, &l)?;
                            drop_if_empty(s, l.part, l.bar, l.line);
                        }
                    }
                    rec.lost.push(Lost::Span {
                        span: id,
                        kind,
                        bars: (self.bar, self.bar),
                    });
                }
            }
        }
        // what is left pairs in the bar, an opening with the closing after it
        crate::sort_stable(&mut left_opens, |a, b| order(s, &at(a), &at(b)));
        crate::sort_stable(&mut left_closes, |a, b| order(s, &at(a), &at(b)));
        while let Some(&a) = left_opens.first() {
            let from = at(&a);
            let after = |z: &MarkId| order(s, &at(z), &from) == std::cmp::Ordering::Greater;
            let Some(i) = left_closes.iter().position(after) else {
                break;
            };
            let z = left_closes.remove(i);
            left_opens.remove(0);
            let id = s.spans.push(kind, Anchor::Mark(a), Anchor::Mark(z));
            rec.new_spans.push(id);
            if kind == SpanKind::Ottava {
                rec.over.insert(self.bar);
            }
        }
        for a in left_alone {
            let id = s.spans.push_open(kind, Anchor::Mark(a));
            rec.new_spans.push(id);
        }
        if let Some(&m) = left_opens.first().or(left_closes.first()) {
            let what = match kind {
                SpanKind::Hairpin => "hairpin",
                SpanKind::Dashes => "line of dashes",
                _ => "ottava line",
            };
            let how = if left_opens.contains(&m) {
                "opens and closes nowhere"
            } else {
                "closes and none is open"
            };
            let said = format!("bar {}: a {what} {how}", number(s, self.bar));
            let r = refused(Refused::Span, said).bar(number(s, self.bar));
            return Err(match self.here_marks.get(&m) {
                Some(l) => r.voice(l.voice(s)),
                None => r,
            });
        }
        Ok(())
    }
}

/// Whether a note takes a syllable.
fn sung(s: &Score, n: EventId) -> bool {
    let ev = &s.notes[n];
    ev.grace.is_none() && matches!(ev.kind, Kind::Pitches(_)) && !only_tied(s, n)
}

/// The last sung note of a voice's line before bar `bar` (in the bars before it), whether it
/// has a syllable in `verse`, and whether a sung note without one is between it and the bar.
fn last_syllable_before(
    s: &Score,
    part: usize,
    bar: usize,
    line: Line,
    verse: u32,
) -> Option<(usize, EventId, bool)> {
    let mut between = false;
    for b in (0..bar).rev() {
        let Some(items) = s
            .parts
            .get(part)
            .and_then(|p| p.measures.get(b))
            .and_then(|m| m.voices.get(&line))
        else {
            continue;
        };
        for n in notes_in(items).into_iter().rev() {
            if !sung(s, n) {
                continue;
            }
            if s.notes[n].lyrics.contains_key(&verse) {
                return Some((b, n, between));
            }
            between = true;
        }
    }
    None
}

/// The first sung note of a voice after bar `bar`, if any.
fn first_sung_after(s: &Score, part: usize, bar: usize, line: Line) -> Option<EventId> {
    for m in s.parts.get(part)?.measures.iter().skip(bar + 1) {
        let Some(items) = m.voices.get(&line) else {
            continue;
        };
        if let Some(n) = notes_in(items).into_iter().find(|&n| sung(s, n)) {
            return Some(n);
        }
    }
    None
}

/// The bar's words given to the notes of the new lines, as the parser gives them: `_` holds
/// the syllable before over its note, `*` gives nothing.
#[allow(clippy::too_many_arguments)]
fn lyrics(
    s: &mut Score,
    rec: &mut Record,
    pi: usize,
    bar: usize,
    lines: &[Line],
    words: &crate::fmn::BarWords,
    old_lines: &BTreeMap<Line, Vec<Item>>,
    old_lyrics: &BTreeMap<EventId, BTreeMap<u32, Syllable>>,
    held_out: &BTreeSet<(Line, u32)>,
) -> Result<()> {
    let part = s.parts[pi].id.clone();
    let number = number(s, bar);
    // every verse a line sings here, or sang, or holds into the bar
    let mut verses: BTreeSet<(Line, u32)> = words
        .lines
        .keys()
        .map(|(_, t, v, verse)| ((*t, *v), *verse))
        .collect();
    for (&line, items) in old_lines {
        for n in notes_in(items) {
            for &verse in old_lyrics
                .get(&n)
                .map(|l| l.keys().copied().collect::<Vec<_>>())
                .unwrap_or_default()
                .iter()
            {
                verses.insert((line, verse));
            }
        }
    }
    for (line, verse) in verses {
        if !lines.contains(&line) {
            continue;
        }
        let here = Loc {
            part: pi,
            bar,
            line,
            index: 0,
        };
        let items = super::find::line(s, &here).to_vec();
        let sung_here: Vec<EventId> = notes_in(&items)
            .into_iter()
            .filter(|&n| sung(s, n))
            .collect();
        let tokens: Vec<String> = words
            .lines
            .get(&(part.clone(), line.0, line.1, verse))
            .map(|l| l.0.clone())
            .unwrap_or_else(|| vec!["*".into(); sung_here.len()]);
        if tokens.len() != sung_here.len() {
            let said = format!(
                "bar {number}: {} lyric token(s) for {} sung note(s); a note with no new syllable takes `_` (the word held) or `*` (nothing)",
                tokens.len(),
                sung_here.len()
            );
            return Err(refused(Refused::Syllable, said).bar(number).voice((
                part.clone(),
                line.0,
                line.1,
            )));
        }
        let before = last_syllable_before(s, pi, bar, line, verse);
        let lang = words
            .langs
            .iter()
            .rev()
            .find(|(p, v, _)| *p == part && *v == verse)
            .map(|l| l.2.clone())
            .or_else(|| {
                let loc = Loc {
                    part: pi,
                    bar,
                    line,
                    index: 0,
                };
                verse_lang_before(s, &loc, verse)
            });
        // the syllable before: (its note, whether it is in this bar, whether it goes on)
        let mut prev: Option<(EventId, bool, bool)> = before.map(|(_, n, _)| {
            let cont = s.notes[n].lyrics.get(&verse).is_some_and(|l| l.continues);
            (n, false, cont)
        });
        let mut first = true;
        let mut last_syl: Option<EventId> = None;
        let mut after_last = 0;
        for (tok, &n) in tokens.iter().zip(&sung_here) {
            match tok.as_str() {
                "_" => {
                    let Some((p, in_bar, cont)) = prev else {
                        let said = format!("bar {number}: `_` with no syllable before it");
                        return Err(refused(Refused::Syllable, said).bar(number).note(n));
                    };
                    if !cont {
                        let held = s.notes[p].lyrics.get(&verse).is_some_and(|l| l.extend);
                        if !in_bar && !held {
                            let l = event(s, p)?;
                            rec.touch(s, l.part, l.bar)?;
                        }
                        if let Some(l) = s.notes[p].lyrics.get_mut(&verse) {
                            l.extend = true;
                        }
                    }
                    after_last += 1;
                }
                "*" => {
                    // a syllable held into the bar over no note here holds no more
                    if let (true, Some((p, false, _)), Some((_, _, false))) = (first, prev, before)
                    {
                        if s.notes[p].lyrics.get(&verse).is_some_and(|l| l.extend) {
                            let l = event(s, p)?;
                            rec.touch(s, l.part, l.bar)?;
                            if let Some(l) = s.notes[p].lyrics.get_mut(&verse) {
                                l.extend = false;
                            }
                        }
                    }
                    after_last += 1;
                }
                _ => {
                    let (mut text, cont) = lyric_text(tok);
                    // (`ser,_`: its extender drawn over the notes after it that take no token)
                    let extend = text.len() > 1 && text.ends_with('_');
                    if extend {
                        text.pop();
                    }
                    if text.is_empty() {
                        let said = format!("bar {number}: a lyric token {tok:?} has no letters");
                        return Err(refused(Refused::Syllable, said).bar(number).note(n));
                    }
                    s.notes[n].lyrics.insert(
                        verse,
                        Syllable {
                            text,
                            continues: cont,
                            extend,
                            lang: lang.clone(),
                        },
                    );
                    prev = Some((n, true, cont));
                    last_syl = Some(n);
                    after_last = 0;
                }
            }
            first = false;
        }
        // the bar's last syllable, with no note after it here, held on into the next bar as it
        // was (the next bar's `_` says so)
        if let Some(n) = last_syl {
            let continues = s.notes[n].lyrics.get(&verse).is_some_and(|l| l.continues);
            let next_bare = first_sung_after(s, pi, bar, line)
                .is_some_and(|m| !s.notes[m].lyrics.contains_key(&verse));
            let was_held = held_out.contains(&(line, verse));
            if after_last == 0 && !continues && next_bare && was_held {
                if let Some(l) = s.notes[n].lyrics.get_mut(&verse) {
                    l.extend = true;
                }
            }
        }
    }
    Ok(())
}

/// The language of a part's verse said last before a place's bar, or in it on another staff.
fn verse_lang_before(s: &Score, loc: &Loc, verse: u32) -> Option<String> {
    let p = s.parts.get(loc.part)?;
    for b in (0..=loc.bar).rev() {
        let Some(m) = p.measures.get(b) else { continue };
        for items in m.voices.values() {
            for n in notes_in(items) {
                if let Some(syl) = s.notes[n].lyrics.get(&verse) {
                    return syl.lang.clone();
                }
            }
        }
    }
    None
}
