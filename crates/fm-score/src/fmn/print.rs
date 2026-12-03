//! A score as `.fmn` text: [`print`] the whole of it, [`print_bar`] one bar's lines. The text is
//! in one normal form, whatever text the score was parsed from:
//!
//! - the header first (metadata, the parts with their options, the key, the time, each part's
//!   and staff's own, the clefs, staff lines and tunings, the drums, the tempo), then each bar
//!   after a blank line: its `bar` line, its frame's lines (key, time, clef, tempo, ending,
//!   barline, jump), then each part's voice lines in the order the parts are declared, each
//!   voice line followed by its lines of words, verse by verse;
//! - a voice is named `P` (a part of one staff, its first voice), `P.2` (a staff's first voice)
//!   or `P.1/2`;
//! - a length is said once and carried: a note says its value (and its share, `*2/3`) only where
//!   it differs from the one before it in its line; a grace note always says its own; `R` says
//!   one only where the value it takes from the line is not the one it has;
//! - a tie is said after the duration (`c4/4~`, held `~~`) where every pitch of the note is tied
//!   alike, else after each pitch inside the chord (`<c4~ e4>`);
//! - pitches as written, with `!`, `?` or `??` where they were said; comments are gone.
//!
//! It prints from the said layer and the spans, never from what placing works out
//! ([`Score::derived`], [`Score::derived_marks`], a span's number, [`Measure::implied`]); a
//! note's onset is read only to know which of a bar's slurs the compiler pairs first.
//!
//! Spans, and the counters beside them:
//! - **Slurs are printed from the spans.** A slur is a plain `(` ... `)` where the compiler's
//!   rule for those pairs it so, and named (`(2` ... `)2`, the lowest name free in its part)
//!   only where that rule would pair it otherwise. Where several slurs end on one note they end
//!   in the order the spans hold them (the order MusicXML writes their stops), the named first.
//!   The counters (`slur_starts`, the named slurs' names) are not read.
//! - **Ties are printed from the pitches' own marks** (`Pitch::tie`, `Pitch::held`): every tie
//!   span is one of them, and they also say what no span does (a grace note's tie that lands on
//!   no note, a tie into a note another tie already lands on).
//! - **A glissando and a trill's line are printed from the note's marks** (`gliss_start`, the
//!   trill line's flags): every such span follows from them, and a glissando out of a grace note
//!   that pairs with no landing is said by its mark alone.
//! - Hairpins, lines of dashes and ottava lines are marks in a voice's line, printed as they
//!   stand; their spans follow from them.
//!
//! Words are printed from the syllables on the notes: a bar's line for a verse of a voice has a
//! token for each note the compiler gives one to (not a rest, a grace note or a note reached only
//! by ties; a note a held tie lands on does), the syllable (with `-` where the word goes on,
//! escaped where the format reads a mark), `_` for a note the syllable before is held over, `*`
//! for one with nothing. A verse's line is printed in a bar where a syllable of it is, and where
//! a held syllable's first `_` falls; a verse's language (`lang=`) on the first line of the bar
//! its syllables change to it in.

use crate::fmn::place::{in_order, marks_of, Order};
use crate::model::*;
use crate::refusal::{refuse, Kind as Refused, Print, Result};
use crate::tables::{is_dynamic, BREVE, CLEFS, LONG, LYRIC_UNDERSCORE, MARKS, MAXIMA};
use crate::Q;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

/// The whole score as `.fmn` text, in the printer's normal form (see the module).
pub fn print(score: &Score) -> Result<String> {
    if let Some(g) = score.header_gaps().first() {
        return Err(refuse!(Refused::Print(Print::HeaderGap), "header gap: {g}"));
    }
    // (a score with closed measures: printed as its open measures say it, see [`open_view`])
    let view = open_view(score);
    let score = view.as_ref().unwrap_or(score);
    let mut out = header(score)?;
    for bar in bars(score, score.bars.len())? {
        out.push('\n');
        out.push_str(&bar);
    }
    Ok(out)
}

/// One bar's lines (its `bar` line, its frame lines, its voices' and words' lines), as they
/// stand in [`print`]'s text.
pub fn print_bar(score: &Score, bar: usize) -> Result<String> {
    if bar >= score.bars.len() {
        return Err(refuse!(
            Refused::Print(Print::NoBar),
            "no bar {bar}: the score has {}",
            score.bars.len()
        ));
    }
    let mut bars = bars(score, bar + 1)?;
    Ok(bars.pop().expect("a text for each bar"))
}

/// A staff's lines of one bar as [`print_bar`] prints them: its voices' lines and their lines of
/// words, in order (what [`crate::ops::Op::ReplaceVoices`] takes). Nothing where the staff has
/// no line in the bar.
pub fn print_staff(score: &Score, bar: usize, part: &str, staff: u8) -> Result<String> {
    let text = print_bar(score, bar)?;
    let whos: Vec<String> = (1..=4).map(|v| target(score, part, staff, v)).collect();
    let mut out = String::new();
    for l in text.lines() {
        let head = l.split(':').next().unwrap_or("");
        let who = head.split_whitespace().next().unwrap_or("");
        let words = head
            .strip_prefix(who)
            .is_some_and(|r| r.is_empty() || r.starts_with(" lyrics"));
        if words && whos.iter().any(|w| w == who) {
            out.push_str(l);
            out.push('\n');
        }
    }
    Ok(out)
}

/// The texts of the first `upto` bars.
fn bars(score: &Score, upto: usize) -> Result<Vec<String>> {
    let slurs = plan_slurs(score)?;
    let dashes = plan_dashes(score);
    let mut words = WordsSaid::default();
    (0..upto)
        .map(|bi| bar_text(score, bi, &slurs, &dashes, &mut words))
        .collect()
}

/// A score with closed measures as its open measures say it, or `None` where it has none. A
/// closed part-measure is printed as nothing (each of its staves rests the bar, with no line):
/// what the model holds of it is not what the file says, and its text would not compile. A span
/// with one end in it is printed alone at its other end, a start whose end is not written
/// (`:open`) or an end whose start is not (`:end`); one with both ends in it is not printed. So
/// the open bars around a closed measure compile, and say what the file says there.
fn open_view(score: &Score) -> Option<Score> {
    if score.gaps().is_empty() {
        return None;
    }
    let mut s = score.clone();
    let mut notes: BTreeSet<EventId> = BTreeSet::new();
    let mut marks: BTreeSet<MarkId> = BTreeSet::new();
    let mut closed_marks: ClosedMarks = BTreeMap::new();
    for (pi, p) in s.parts.iter_mut().enumerate() {
        for (bi, m) in p.measures.iter_mut().enumerate() {
            if m.closed.is_none() {
                continue;
            }
            for items in m.voices.values().chain(m.implied.values()) {
                for it in items {
                    match it {
                        Item::Note(n) => notes.insert(*n),
                        Item::Dir(d) => {
                            closed_marks.insert(d.id, (pi, bi, d.kind.clone()));
                            marks.insert(d.id)
                        }
                    };
                }
            }
            m.voices.clear();
        }
    }
    let closed = |a: &Anchor| match a {
        Anchor::Mark(id) => marks.contains(id),
        a => a.note().is_some_and(|n| notes.contains(&n)),
    };
    let crossing: Vec<(SpanId, Span)> = s
        .spans
        .with_ids()
        .filter(|(_, sp)| closed(&sp.start) || sp.end.as_ref().is_some_and(closed))
        .map(|(id, sp)| (id, sp.clone()))
        .collect();
    let mut tie_ends: Vec<(EventId, PitchKey)> = Vec::new();
    for (id, sp) in crossing {
        s.spans.remove(id);
        let open_start = (!closed(&sp.start)).then_some(&sp.start);
        let open_end = sp.end.as_ref().filter(|e| !closed(e));
        match sp.kind {
            SpanKind::Slur => {
                if let Some(n) = open_start.and_then(Anchor::note) {
                    s.lone_notes.entry(n).or_default().slur_opens += 1;
                }
                if let Some(n) = open_end.and_then(Anchor::note) {
                    s.lone_notes.entry(n).or_default().slur_ends += 1;
                }
            }
            SpanKind::Tie(_) => {
                let pitch = |s: &mut Score, a: &Anchor| -> Option<(EventId, PitchKey)> {
                    match a {
                        Anchor::Pitch(n, k) => Some((*n, *k)),
                        _ => None,
                    }
                    .filter(|(n, _)| matches!(s.notes[*n].kind, Kind::Pitches(_)))
                };
                if let Some((n, k)) = open_start.and_then(|a| pitch(&mut s, a)) {
                    if let Kind::Pitches(ps) = &mut s.notes[n].kind {
                        for p in ps.iter_mut().filter(|p| p.key() == k) {
                            (p.tie, p.held, p.respelt, p.to_grace) = (false, false, false, false);
                            p.tie_open = true;
                        }
                    }
                }
                if let Some((n, k)) = open_end.and_then(|a| pitch(&mut s, a)) {
                    tie_ends.push((n, k));
                }
            }
            SpanKind::Hairpin => {
                for a in open_start.into_iter().chain(open_end) {
                    if let Anchor::Mark(id) = a {
                        set_mark(&mut s, *id, |k| {
                            if let DirKind::Wedge(w, _) = k {
                                *k = DirKind::Wedge(w, 0);
                            }
                        });
                    }
                }
            }
            SpanKind::Ottava if reanchor_ottava(&mut s, &sp, &closed_marks) => {}
            SpanKind::Dashes | SpanKind::Ottava => {
                for a in open_start.into_iter().chain(open_end) {
                    if let Anchor::Mark(id) = a {
                        s.lone_marks.insert(*id);
                        s.dash_names.remove(id);
                    }
                }
            }
            SpanKind::TrillLine => {
                if let Some(n) = open_start.and_then(Anchor::note) {
                    s.lone_notes.entry(n).or_default().trill_open = true;
                }
                if let Some(n) = open_end.and_then(Anchor::note) {
                    s.lone_notes.entry(n).or_default().trill_end = true;
                }
            }
            SpanKind::Glissando => {
                if let Some(n) = open_start.and_then(Anchor::note) {
                    s.lone_notes.entry(n).or_default().gliss_open = true;
                }
                if let Some(n) = open_end.and_then(Anchor::note) {
                    s.lone_notes.entry(n).or_default().gliss_end = true;
                }
            }
        }
    }
    lone_tie_ends(&mut s, &tie_ends);
    // (a line's mark the reader paired with none, beside a closed measure that held its other
    // end: said alone)
    let mut unpaired: Vec<(MarkId, bool)> = Vec::new();
    for p in &s.parts {
        for m in p.measures.iter().filter(|m| m.closed.is_none()) {
            for it in m.voices.values().flatten() {
                let Item::Dir(d) = it else { continue };
                if s.spans.of_mark(d.id).is_some() || s.lone_marks.contains(&d.id) {
                    continue;
                }
                match d.kind {
                    DirKind::Octave(_)
                    | DirKind::OctaveVoice(_)
                    | DirKind::DashesStop
                    | DirKind::Words { dashes: true, .. } => unpaired.push((d.id, true)),
                    DirKind::Wedge(_, n) if n != 0 => unpaired.push((d.id, false)),
                    _ => {}
                }
            }
        }
    }
    for (id, line) in unpaired {
        if line {
            s.lone_marks.insert(id);
            s.dash_names.remove(&id);
        } else {
            set_mark(&mut s, id, |k| {
                if let DirKind::Wedge(w, _) = k {
                    *k = DirKind::Wedge(w, 0);
                }
            });
        }
    }
    Some(s)
}

/// The marks of the closed measures: each one's part, bar and kind.
type ClosedMarks = BTreeMap<MarkId, (usize, usize, DirKind)>;

/// An ottava line with one end in a closed measure, its end there moved to the start of the
/// part's next open bar (a `\loco` there; an `\8va` there for a start, before the end), so the
/// notes of the open bars sound where they did: said alone, a line out of a closed measure would
/// shift none, one into it every note after it on its staff. False where there is no such bar.
fn reanchor_ottava(s: &mut Score, sp: &Span, closed: &ClosedMarks) -> bool {
    let (Anchor::Mark(a), Some(Anchor::Mark(z))) = (&sp.start, &sp.end) else {
        return false;
    };
    // (the end in the closed measure, the kind its stand-in takes, and the open end's place)
    let (at, kind, open) = match (closed.get(a), closed.get(z)) {
        (Some(c), None) => (c, Some(c.2.clone()), *z),
        (None, Some(c)) => (c, Some(DirKind::Octave(0)), *a),
        _ => return false,
    };
    let (Some(kind), Some((pi, obi, ovk, _))) = (kind, find_mark(s, open)) else {
        return false;
    };
    let (cpi, cbi) = (at.0, at.1);
    if pi != cpi {
        return false;
    }
    let Some(bi) =
        (cbi + 1..s.parts[pi].measures.len()).find(|&b| s.parts[pi].measures[b].closed.is_none())
    else {
        return false;
    };
    // (a start before its end)
    if closed.contains_key(a) && bi > obi {
        return false;
    }
    let m = &s.parts[pi].measures[bi];
    let Some(vk) = (m.voices.contains_key(&ovk).then_some(ovk))
        .or_else(|| m.voices.keys().find(|k| k.0 == ovk.0).copied())
    else {
        return false;
    };
    let id = s.new_mark_id();
    let dir = DirEv {
        kind,
        at: Q::ZERO,
        id,
    };
    if let Some(items) = s.parts[pi].measures[bi].voices.get_mut(&vk) {
        items.insert(0, Item::Dir(dir));
    }
    let (start, end) = if closed.contains_key(a) {
        (Anchor::Mark(id), Anchor::Mark(*z))
    } else {
        (Anchor::Mark(*a), Anchor::Mark(id))
    };
    s.spans.push(SpanKind::Ottava, start, end);
    true
}

/// Where the mark `id` is written in an open measure: its part, bar and voice, and its kind.
fn find_mark(s: &Score, id: MarkId) -> Option<(usize, usize, (u8, u8), DirKind)> {
    for (pi, p) in s.parts.iter().enumerate() {
        for (bi, m) in p.measures.iter().enumerate() {
            for (vk, items) in &m.voices {
                for it in items {
                    if let Item::Dir(d) = it {
                        if d.id == id {
                            return Some((pi, bi, *vk, d.kind.clone()));
                        }
                    }
                }
            }
        }
    }
    None
}

/// The ends of ties out of a closed measure said alone (`~:end`), but for one a reader would
/// take for the end of a tie said alone before it (`~:open`) on its pitch in its part, which
/// MusicXML cannot tell apart (a tie has no number): that end is said not at all.
fn lone_tie_ends(s: &mut Score, ends: &[(EventId, PitchKey)]) {
    // where each note is: its part, and its bar and onset
    let mut place: BTreeMap<EventId, (usize, usize, Q)> = BTreeMap::new();
    for (pi, p) in s.parts.iter().enumerate() {
        for (bi, m) in p.measures.iter().enumerate() {
            for it in m.voices.values().flatten() {
                if let Item::Note(n) = it {
                    place.insert(*n, (pi, bi, s.notes[*n].onset));
                }
            }
        }
    }
    let before = |a: (usize, Q), b: (usize, Q)| a.0 < b.0 || (a.0 == b.0 && a.1.lt(b.1));
    let mut opens: Vec<(usize, PitchKey, (usize, Q))> = Vec::new();
    for (&n, &(pi, bi, on)) in &place {
        if let Kind::Pitches(ps) = &s.notes[n].kind {
            for p in ps.iter().filter(|p| p.tie_open) {
                opens.push((pi, s.sounding_key(n, p), (bi, on)));
            }
        }
    }
    for &(n, k) in ends {
        let Some(&(pi, bi, on)) = place.get(&n) else {
            continue;
        };
        let Kind::Pitches(ps) = &s.notes[n].kind else {
            continue;
        };
        let Some(w) = ps
            .iter()
            .find(|p| p.key() == k)
            .map(|p| s.sounding_key(n, p))
        else {
            continue;
        };
        let read_as_tie = opens
            .iter()
            .any(|&(pj, wj, at)| (pj, wj) == (pi, w) && before(at, (bi, on)));
        if !read_as_tie {
            if let Kind::Pitches(ps) = &mut s.notes[n].kind {
                for p in ps.iter_mut().filter(|p| p.key() == k) {
                    p.tie_end = true;
                }
            }
        }
    }
}

/// The mark `id`'s kind changed by `f`, wherever it is in a voice's line.
fn set_mark(s: &mut Score, id: MarkId, f: impl Fn(&mut DirKind)) {
    for p in &mut s.parts {
        for m in &mut p.measures {
            for items in m.voices.values_mut() {
                for it in items.iter_mut() {
                    if let Item::Dir(d) = it {
                        if d.id == id {
                            f(&mut d.kind);
                        }
                    }
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------
// The header

/// A line of metadata as said ([`crate::fmn::parse::meta_text`] reads it back): a space at its
/// start or end, a character that shows nothing anywhere, a `#` that would begin a comment and a
/// backslash that would be read as a code point's, each by its code point (`\u{20}`).
fn meta_line(l: &str) -> String {
    let kept = l.trim_matches(char::is_whitespace);
    let from = l.len() - l.trim_start_matches(char::is_whitespace).len();
    let to = from + kept.len();
    let mut s = String::new();
    let mut prev = ' ';
    for (i, c) in l.char_indices() {
        let code = (i < from || i >= to)
            || c.is_control()
            || (c == '#' && prev.is_whitespace())
            || (c == '\\' && crate::fmn::parse::code_point(&l[i + 1..]).is_some());
        if code {
            let _ = write!(s, "\\u{{{:X}}}", c as u32);
        } else {
            s.push(c);
        }
        prev = c;
    }
    s
}

fn header(score: &Score) -> Result<String> {
    let mut x = String::new();
    for (k, v) in &score.meta {
        // (a line more of it, `rights:+ ...`)
        for (i, l) in v.split('\n').enumerate() {
            let more = if i == 0 { "" } else { "+" };
            let _ = writeln!(x, "{}", format!("{k}:{more} {}", meta_line(l)).trim_end());
        }
    }
    for p in &score.parts {
        x.push_str(&part_line(p)?);
        x.push('\n');
    }
    let (fifths, mode) = &score.key;
    if score.key_unstated {
        x.push_str("key none\n");
    } else {
        let _ = writeln!(x, "key {fifths} {mode}");
    }
    for (s, (f, m)) in &score.own_keys {
        let _ = writeln!(x, "key {} {f} {m}", scope(s));
    }
    if let Some(t) = &score.time {
        let _ = writeln!(x, "time {}", time_text(t));
    }
    for (s, t) in &score.own_times {
        let _ = writeln!(x, "time {} {}", scope(s), time_text(t));
    }
    for (p, st, c) in &score.clefs {
        let _ = writeln!(x, "clef {} {}", staff_target(score, p, *st), clef_name(c)?);
    }
    for (p, st, lines, tuning) in &score.staff_details {
        let _ = write!(x, "staff {}", staff_target(score, p, *st));
        if let Some(l) = lines {
            let _ = write!(x, " lines={l}");
        }
        if !tuning.is_empty() {
            let t: Vec<String> = tuning.iter().map(|p| pitch_text(p, true)).collect();
            let _ = write!(x, " tuning={}", t.join(","));
        }
        x.push('\n');
    }
    for (p, (step, octave, head), midi, name) in &score.drums {
        let _ = write!(x, "drum {p} {}{octave}", step.to_ascii_lowercase());
        if let Some(h) = head {
            let _ = write!(x, ":{}", head_word(h));
        }
        let _ = writeln!(x, " {midi} {}", quote(name));
    }
    if let Some(t) = &score.tempo {
        let _ = writeln!(x, "tempo {}", tempo_line(t));
    }
    Ok(x)
}

/// `part P "Piano" piano`: the shortest options that give the part what it has.
fn part_line(p: &Part) -> Result<String> {
    let mut s = format!("part {} {}", p.id, quote(&p.name));
    // what the options said so far give it
    let (mut staves, mut program, mut sound) = (1u8, 1u8, "keyboard.piano");
    if p.drums {
        s.push_str(" drums");
        sound = "drum.group.set";
    } else if p.staves == 2 && p.program == 1 && p.sound == "keyboard.piano" {
        s.push_str(" piano");
        staves = 2;
    } else if p.program == 54 && p.sound == "voice.vocals" {
        s.push_str(" voice");
        (program, sound) = (54, "voice.vocals");
    }
    if p.staves != staves {
        let _ = write!(s, " staves={}", p.staves);
    }
    if p.program != program {
        let _ = write!(s, " program={}", p.program);
    }
    if p.sound != sound {
        let _ = write!(s, " sound={}", p.sound);
    }
    if let Some(l) = &p.lang {
        let _ = write!(s, " lang={l}");
    }
    if let Some((diatonic, chromatic)) = p.transpose {
        // (the note that sounds where c4 is written)
        let octave = 4 + diatonic.div_euclid(7);
        let letter = diatonic.rem_euclid(7) as usize;
        let alter = chromatic - [0, 2, 4, 5, 7, 9, 11][letter] - 12 * (octave - 4);
        if octave < 0 {
            return Err(refuse!(
                Refused::Print(Print::Transposition),
                "part {}: its transposition has no `in=`",
                p.id
            ));
        }
        let _ = write!(
            s,
            " in={}{}{octave}",
            "cdefgab".as_bytes()[letter] as char,
            alter_text(alter)
        );
    }
    Ok(s)
}

/// A part's or a staff's own key or time: `P`, `P.2`.
fn scope(s: &Scope) -> String {
    match s {
        Scope::Part(p) => p.clone(),
        Scope::Staff(p, st) => format!("{p}.{st}"),
    }
}

fn time_text(t: &Time) -> String {
    match t.symbol {
        Some(sign @ ("common" | "cut" | "none")) => sign.to_owned(),
        _ => format!("{}/{}", t.beats_text(), t.beat_type),
    }
}

fn clef_name(c: &Clef) -> Result<&'static str> {
    CLEFS
        .iter()
        .find(|k| (k.1, k.2, k.3) == (c.sign, c.line, c.octave))
        .map(|k| k.0)
        .ok_or_else(|| {
            refuse!(
                Refused::Print(Print::Clef),
                "a clef with no name in .fmn ({c:?})"
            )
        })
}

/// A notehead's word after `-head:` (and after a drum's place).
fn head_word(h: &str) -> &str {
    match h {
        "circle-x" => "circlex",
        h => h,
    }
}

/// `"Andante" 4=72`, as a `tempo` line says it.
fn tempo_line((words, bpm): &Tempo) -> String {
    match bpm {
        Some(b) => format!("{} {}{}", quote(words), bpm_text(b), played_text(b, ' ')),
        None => quote(words),
    }
}

fn bpm_text(b: &Bpm) -> String {
    let m = b.mark;
    let dots = if m.double_dot {
        ".."
    } else if b.dotted {
        "."
    } else {
        ""
    };
    let equals = match m.equals {
        BeatEquals::Number => b.per.to_string(),
        BeatEquals::Note(base, dots) => format!("/{base}{}", ".".repeat(dots as usize)),
        BeatEquals::Nothing => "_".to_owned(),
    };
    let mark = format!("{}{dots}={equals}", b.base);
    let mark = if m.parentheses {
        format!("({mark})")
    } else {
        mark
    };
    format!("{mark}{}", if b.shown { "!" } else { "" })
}

/// The tempo played beside a mark without a number, after `sep` (`4=_! 4=72`).
fn played_text(b: &Bpm, sep: char) -> String {
    if b.played_apart() {
        format!("{sep}4={}", b.quarters)
    } else {
        String::new()
    }
}

/// The name a voice's line goes by: `P` for a part of one staff's first voice, else `P.2` or
/// `P.1/2`.
fn target(score: &Score, part: &str, staff: u8, voice: u8) -> String {
    if voice == 1 {
        staff_target(score, part, staff)
    } else {
        format!("{part}.{staff}/{voice}")
    }
}

fn staff_target(score: &Score, part: &str, staff: u8) -> String {
    let staves = score.part(part).map_or(1, |p| p.staves);
    if staves == 1 && staff == 1 {
        part.to_owned()
    } else {
        format!("{part}.{staff}")
    }
}

// ---------------------------------------------------------------------------------------------
// A bar

fn bar_text(
    score: &Score,
    bi: usize,
    slurs: &BTreeMap<EventId, SlurMarks>,
    dashes: &BTreeMap<MarkId, u8>,
    words: &mut WordsSaid,
) -> Result<String> {
    let f = &score.bars[bi];
    let mut x = format!("bar {}", f.number);
    for (on, w) in [
        (f.pickup, "pickup"),
        (f.short, "short"),
        (f.free, "free"),
        (f.new_system, "system"),
        (f.new_page, "page"),
    ] {
        if on {
            let _ = write!(x, " {w}");
        }
    }
    x.push('\n');
    if let Some((k, m)) = &f.key {
        let _ = writeln!(x, "key {k} {m}");
    }
    for (s, (k, m)) in &f.own_keys {
        let _ = writeln!(x, "key {} {k} {m}", scope(s));
    }
    if let Some(t) = &f.time {
        let _ = writeln!(x, "time {}", time_text(t));
    }
    for (s, t) in &f.own_times {
        let _ = writeln!(x, "time {} {}", scope(s), time_text(t));
    }
    for (p, st, c) in &f.clefs {
        let _ = writeln!(x, "clef {} {}", staff_target(score, p, *st), clef_name(c)?);
    }
    if let Some(t) = &f.tempo {
        let _ = writeln!(x, "tempo {}", tempo_line(t));
    }
    if let Some(e) = &f.ending {
        let mut line = format!("ending {}", e.replace(' ', ""));
        if let Some(t) = &f.ending_text {
            let _ = write!(line, " {}", quote(t));
        }
        if f.ending_hidden {
            line.push_str(" hidden");
        }
        match f.ending_hook {
            Some(true) => line.push_str(" hook"),
            Some(false) => line.push_str(" open"),
            None => {}
        }
        if f.ending_again {
            line.push_str(" again");
        }
        if let Some(over) = &f.ending_over {
            let _ = write!(line, " over={}", over.join(","));
        }
        let _ = writeln!(x, "{line}");
    }
    let fermata = f.fermata.map(|k| {
        if k == "inverted" {
            "fermata:inverted"
        } else {
            "fermata"
        }
    });
    let sides: Vec<&str> = [f.left, f.right, fermata].into_iter().flatten().collect();
    if !sides.is_empty() {
        let _ = writeln!(x, "barline {}", sides.join(" "));
    }
    if !f.jumps.is_empty() {
        let js: Vec<&str> = f.jumps.iter().map(|j| jump_name(*j)).collect();
        let _ = writeln!(x, "jump {}", js.join(" "));
    }
    for p in &score.parts {
        let Some(m) = p.measures.get(bi) else {
            continue;
        };
        let mut langs = verse_langs(score, &p.id, m, &words.langs, f.number)?;
        for (&(staff, voice), items) in &m.voices {
            let who = target(score, &p.id, staff, voice);
            let line = voice_line(score, items, slurs, dashes).map_err(|e| {
                let said = format!("bar {}, {who}: {e}", f.number);
                let vk = (p.id.clone(), staff, voice);
                e.said_as(said).bar(f.number).voice(vk)
            })?;
            let _ = writeln!(x, "{}", format!("{who}: {line}").trim_end());
            let vk = (p.id.clone(), staff, voice);
            for (verse, line) in words.lines(score, &vk, bi, items, &mut langs)? {
                let n = if verse == 1 {
                    String::new()
                } else {
                    verse.to_string()
                };
                let _ = writeln!(x, "{who} lyrics{n}{line}");
            }
        }
    }
    Ok(x)
}

fn jump_name(j: Jump) -> &'static str {
    match j {
        Jump::Segno => "segno",
        Jump::Coda => "coda",
        Jump::ToCoda => "to-coda",
        Jump::Fine => "fine",
        Jump::DalSegno(" al Coda") => "ds-al-coda",
        Jump::DalSegno(" al Fine") => "ds-al-fine",
        Jump::DalSegno(_) => "ds",
        Jump::DaCapo(" al Coda") => "dc-al-coda",
        Jump::DaCapo(" al Fine") => "dc-al-fine",
        Jump::DaCapo(_) => "dc",
    }
}

// ---------------------------------------------------------------------------------------------
// A voice's line

/// A tuplet open as a line is printed: its ratio, whether a note that takes time is in it yet,
/// and whether the last such note ended it (`}`).
struct Open {
    ratio: (u32, u32),
    has_note: bool,
    ended: bool,
}

/// The value a line's notes carry on: (base, dots, share), as the parser holds it.
type Value = (u32, u32, Option<(u32, u32)>);

fn voice_line(
    score: &Score,
    items: &[Item],
    slurs: &BTreeMap<EventId, SlurMarks>,
    dashes: &BTreeMap<MarkId, u8>,
) -> Result<String> {
    let notes: Vec<EventId> = items
        .iter()
        .filter_map(|i| match i {
            Item::Note(n) => Some(*n),
            Item::Dir(_) => None,
        })
        .collect();
    let mut toks: Vec<String> = Vec::new();
    // the marks since the last note: printed after the tuplets that end on it close
    let mut marks: Vec<String> = Vec::new();
    let mut open: Vec<Open> = Vec::new();
    let mut run: Option<Value> = None;
    let mut beam: Option<u32> = None;
    let mut k = 0;
    for item in items {
        let n = match item {
            Item::Dir(d) => {
                let mut tok = dir_token(d)?;
                // (a dynamic's loudness where it is not its own: `\mf:72`)
                if let Some(l) = score.loudness.get(&d.id) {
                    let _ = write!(tok, ":{l}");
                }
                // (a line of dashes by its name, `--2` `\--2`; a mark said alone, `--:open`
                // `\--:end` `\8va:open` `\loco:end`)
                if let Some(k) = dashes.get(&d.id) {
                    let _ = write!(tok, "{k}");
                }
                if score.lone_marks.contains(&d.id) {
                    match d.kind {
                        DirKind::DashesStop | DirKind::Octave(0) => tok.push_str(":end"),
                        DirKind::Words { dashes: true, .. }
                        | DirKind::Octave(_)
                        | DirKind::OctaveVoice(_) => tok.push_str(":open"),
                        _ => {}
                    }
                }
                // (a line of dashes drawn as a bracket: `--:solid:down`, `\--:down`)
                if let Some(b) = score.brackets.get(&d.id) {
                    let Some(said) = crate::fmn::parse::bracket_said(b) else {
                        return Err(refuse!(
                            Refused::Print(Print::Marks),
                            "a bracket with no end has no .fmn"
                        ));
                    };
                    tok.push(':');
                    tok.push_str(&said);
                }
                marks.push(tok);
                // (a chord symbol's fretboard diagram, after it)
                if let Some(f) = score.fretboards.get(&d.id) {
                    let Some(said) = crate::fmn::parse::fretboard_said(f) else {
                        return Err(refuse!(
                            Refused::Print(Print::Marks),
                            "a fretboard diagram .fmn does not say (its strings out of order)"
                        ));
                    };
                    marks.push(format!("\\frame:{said}"));
                }
                continue;
            }
            Item::Note(n) => *n,
        };
        let ev = &score.notes[n];
        let grace = ev.grace.is_some();
        // the tuplets that go on into this note; the others close
        let mut keep = 0;
        while keep < open.len() && keep < ev.tuplets.len() {
            let (a, nn, first, _) = ev.tuplets[keep];
            let o = &open[keep];
            if o.ratio != (a, nn) || (!grace && ((first && o.has_note) || o.ended)) {
                break;
            }
            keep += 1;
        }
        for _ in keep..open.len() {
            toks.push("}".into());
        }
        open.truncate(keep);
        toks.append(&mut marks);
        for &(a, nn, _, _) in &ev.tuplets[keep..] {
            toks.push(format!("{a}:{nn}{{"));
            open.push(Open {
                ratio: (a, nn),
                has_note: false,
                ended: false,
            });
        }
        if !grace {
            for (o, t) in open.iter_mut().zip(&ev.tuplets) {
                o.has_note = true;
                o.ended = t.3;
            }
        }
        // a beam group said by hand: `[` on its first note, `]` on its last
        let mut beams = String::new();
        if let Some(g) = ev.manual_beam {
            if beam != Some(g) {
                beams.push('[');
                beam = Some(g);
            }
            if notes.get(k + 1).map(|&m| score.notes[m].manual_beam) != Some(Some(g)) {
                beams.push(']');
                beam = None;
            }
        }
        let none = SlurMarks::default();
        let alone = score.lone_notes.get(&n).copied().unwrap_or_default();
        toks.push(note_token(
            ev,
            &mut run,
            slurs.get(&n).unwrap_or(&none),
            alone,
            &beams,
        )?);
        k += 1;
    }
    for _ in 0..open.len() {
        toks.push("}".into());
    }
    toks.append(&mut marks);
    Ok(toks.join(" "))
}

fn note_token(
    ev: &NoteEv,
    run: &mut Option<Value>,
    slur: &SlurMarks,
    alone: LoneNote,
    beams: &str,
) -> Result<String> {
    let mut s = String::new();
    s.push_str(match (ev.grace, ev.steal > 0) {
        (None, _) => "",
        (Some(false), false) => "g:",
        (Some(true), false) => "gs:",
        (Some(false), true) => "ga:",
        (Some(true), true) => "gsa:",
    });
    // the ties: after the duration where every pitch is tied alike, else on each pitch
    let mut ties = "";
    let mut lone = "";
    match &ev.kind {
        Kind::Pitches(ps) => {
            let first = (ps[0].tie, ps[0].held, ps[0].respelt, ps[0].to_grace);
            let ends = (ps[0].tie_end, ps[0].tie_open);
            let alike = ps.iter().all(|p| {
                (p.tie, p.held, p.respelt, p.to_grace) == first && (p.tie_end, p.tie_open) == ends
            });
            if alike {
                lone = match ends {
                    (true, true) => "~:end~:open",
                    (true, false) => "~:end",
                    (false, true) => "~:open",
                    (false, false) => "",
                };
            }
            if alike && first.0 {
                ties = match first {
                    (_, true, _, _) => "~~",
                    (_, _, true, _) => "~=",
                    (_, _, _, true) => "~g",
                    _ => "~",
                };
            }
            let each: Vec<String> = ps.iter().map(|p| pitch_text(p, !alike)).collect();
            if ps.len() == 1 {
                s.push_str(&each[0]);
            } else {
                // (a pitch's head drawn otherwise than its note's: after it)
                let paren_all = ps.iter().all(|p| p.drawn.parentheses);
                let hidden_all = ps.iter().all(|p| p.drawn.accidental_hidden);
                let each: Vec<String> = each
                    .into_iter()
                    .zip(ps)
                    .map(|(t, p)| {
                        let hidden = if p.drawn.accidental_hidden && !hidden_all {
                            "-acc:none"
                        } else {
                            ""
                        };
                        t + &drawn_text(p.drawn, !paren_all) + hidden
                    })
                    .collect();
                let _ = write!(s, "<{}>", each.join(" "));
            }
        }
        Kind::Rest => s.push('r'),
        Kind::BarRest => s.push('R'),
        Kind::Space => s.push('s'),
    }
    // the duration, where the line's running one is not the note's
    let own: Value = (ev.base, ev.dots, ev.scale);
    let say = match (ev.grace, &ev.kind) {
        (Some(_), _) => true,
        // (a whole bar's rest takes the running value, or a whole note, and no share)
        (None, Kind::BarRest) => {
            (ev.base, ev.dots) != run.map_or((1, 0), |r| (r.0, r.1)) || ev.scale.is_some()
        }
        (None, _) => Some(own) != *run,
    };
    if say {
        s.push('/');
        s.push_str(match ev.base {
            BREVE => "0",
            LONG => "00",
            MAXIMA => "000",
            _ => "",
        });
        if !matches!(ev.base, BREVE | LONG | MAXIMA) {
            let _ = write!(s, "{}", ev.base);
        }
        s.push_str(&".".repeat(ev.dots as usize));
        if let Some((n, d)) = ev.scale {
            if d == 1 {
                let _ = write!(s, "*{n}");
            } else {
                let _ = write!(s, "*{n}/{d}");
            }
        }
        if ev.grace.is_none() {
            *run = Some(own);
        }
    }
    s.push_str(lone);
    s.push_str(ties);
    // (slurs said alone: into it from nothing, from it to nothing)
    s.push_str(&"):end".repeat(alone.slur_ends as usize));
    for k in &slur.named_stops {
        let _ = write!(s, "){k}");
    }
    s.push_str(&")".repeat(slur.stops as usize));
    // (a grace note's marks taken early: its first start `(>`, or `(2>` where all are named)
    let mut early = slur.early;
    for _ in 0..slur.starts {
        s.push_str(if std::mem::take(&mut early) {
            "(>"
        } else {
            "("
        });
    }
    for k in &slur.named_starts {
        let _ = write!(s, "({k}");
        if std::mem::take(&mut early) {
            s.push('>');
        }
    }
    s.push_str(&"(:open".repeat(alone.slur_opens as usize));
    s.push_str(beams);
    if !ev.fingers.is_empty() {
        s.push_str("-f");
        for f in &ev.fingers {
            let _ = write!(s, "{f}");
        }
    }
    let at = s.len();
    marks_text(ev, &mut s)?;
    // (a trill's line to nothing: `-trstart:open`, before the accidental over the trill)
    if alone.trill_open && ev.wavy_start {
        if let Some(i) = s[at..].find("-trstart") {
            s.insert_str(at + i + "-trstart".len(), ":open");
        }
    }
    match ev.tremolo {
        Some((k, "single")) => {
            let _ = write!(s, "-trem{k}");
        }
        Some((k, "start")) => {
            let _ = write!(s, "-trem{k}=");
        }
        // (the second note of a two-note tremolo is the one after its first)
        _ => {}
    }
    if let Some(h) = ev.notehead {
        let _ = write!(s, "-head:{}", head_word(h));
    }
    match ev.head_fill {
        Some(true) => s.push_str("-head:filled"),
        Some(false) => s.push_str("-head:hollow"),
        None => {}
    }
    if let Kind::Pitches(ps) = &ev.kind {
        if ps.iter().all(|p| p.drawn.parentheses) {
            s.push_str("-head:paren");
        }
        if ps.iter().all(|p| p.drawn.accidental_hidden) {
            s.push_str("-acc:none");
        }
    }
    if ev.cue {
        s.push_str("-cue");
    }
    if ev.silent {
        s.push_str("-cue:silent");
    }
    if ev.wavy_stop {
        s.push_str(if alone.trill_end {
            "-trstop:end"
        } else {
            "-trstop"
        });
    }
    if alone.gliss_end {
        s.push_str("-gliss:end");
    }
    if ev.gliss_start {
        s.push_str(if alone.gliss_open {
            "-gliss:open"
        } else {
            "-gliss"
        });
    }
    if let Some(st) = ev.on_staff {
        let _ = write!(s, "@{st}");
    }
    Ok(s)
}

/// A note's articulations, ornaments and technical marks, in the order said. A trill with its
/// line is said where its trill sign is (`-trline`, `-trstart`); a turn with an accidental says
/// the turn with it.
pub(crate) fn marks_text(ev: &NoteEv, s: &mut String) -> Result<()> {
    let want = &ev.articulations;
    // what the words printed so far give the note
    let mut got: Vec<String> = Vec::new();
    let mut i = 0;
    while i < want.len() {
        if i < got.len() {
            if got[i] != want[i] {
                return Err(refuse!(
                    Refused::Print(Print::Marks),
                    "its marks {want:?} have no .fmn in that order"
                ));
            }
            i += 1;
            continue;
        }
        let a = want[i].as_str();
        let word: String = match a {
            "trill-mark" if ev.wavy_whole => "trline".into(),
            "trill-mark" if ev.wavy_start => "trstart".into(),
            "staccato" => ".".into(),
            "accent" => ">".into(),
            "tenuto" => "_".into(),
            "strong-accent" => "^".into(),
            "staccatissimo" => "'".into(),
            "fermata" => "fermata".into(),
            "fermata:inverted:" => "fermatabelow".into(),
            "fermata:upright:angled" => "shortfermata".into(),
            "fermata:upright:square" => "longfermata".into(),
            "trill-mark" => "tr".into(),
            "turn" => "turn".into(),
            "mordent" => "mordent".into(),
            "inverted-mordent" => "prall".into(),
            "arpeggiate" => "arp".into(),
            "non-arpeggiate" => "nonarp".into(),
            "breath-mark" => "breath".into(),
            "hidden" => "hidden".into(),
            "accidental-mark:below:sharp" => "turnsharp".into(),
            "accidental-mark:below:flat" => "turnflat".into(),
            "accidental-mark:below:natural" => "turnnatural".into(),
            "accidental-mark:above:sharp" => "sharpturn".into(),
            "accidental-mark:above:flat" => "flatturn".into(),
            "accidental-mark:above:natural" => "naturalturn".into(),
            _ => {
                if let Some(d) = a.strip_prefix("string:") {
                    format!("string{d}")
                } else if let Some(d) = a.strip_prefix("fret:") {
                    format!("fret{d}")
                } else if let Some(g) = a.strip_prefix("symbol:") {
                    format!("sym:{g}")
                } else {
                    match MARKS.iter().find(|m| m.1 == a) {
                        Some(m) => m.0.to_owned(),
                        None => {
                            return Err(refuse!(
                                Refused::Print(Print::Marks),
                                "the mark {a:?} has no .fmn"
                            ))
                        }
                    }
                }
            }
        };
        let _ = write!(s, "-{word}");
        got.push(a.to_owned());
        // (a trill's or a mordent's accidental is said with it: `-tr:natural`)
        if matches!(a, "trill-mark" | "inverted-mordent" | "mordent") {
            if let Some(v) = want.get(i + 1).and_then(|n| {
                n.strip_prefix("accidental-mark@")
                    .and_then(|r| r.strip_prefix(a))
                    .and_then(|r| r.strip_prefix(':'))
            }) {
                if crate::tables::ORNAMENT_ACCIDENTALS.contains(&v) {
                    let _ = write!(s, ":{v}");
                    got.push(want[i + 1].clone());
                }
            }
        }
        // (a turn's accidental brings the turn, once)
        if a.starts_with("accidental-mark:") && !got.iter().any(|g| g == "turn") {
            got.push("turn".into());
        }
    }
    if got.len() != want.len() {
        return Err(refuse!(
            Refused::Print(Print::Marks),
            "its marks {want:?} have no .fmn in that order"
        ));
    }
    Ok(())
}

/// A pitch as written: `bf4`, `cs5!`, `e4??`, with its tie where `tie` (inside a chord).
fn pitch_text(p: &Pitch, tie: bool) -> String {
    let mut s = format!(
        "{}{}{}",
        p.step.to_ascii_lowercase(),
        alter_text(p.alter as i32),
        p.octave
    );
    s.push_str(match (p.force, p.bracket) {
        (Some(true), true) => "??",
        (Some(true), false) => "?",
        (Some(false), true) => "??!",
        (Some(false), false) => "!",
        (None, _) => "",
    });
    if tie && p.tie_end {
        s.push_str("~:end");
    }
    if tie && p.tie_open {
        s.push_str("~:open");
    }
    if tie && p.tie {
        s.push_str(match (p.held, p.respelt, p.to_grace) {
            (true, _, _) => "~~",
            (_, true, _) => "~=",
            (_, _, true) => "~g",
            _ => "~",
        });
    }
    s
}

/// A chord's pitch's head drawn otherwise than its note's (`-head:x`, `-cue`, `-head:paren`).
fn drawn_text(d: PitchDrawn, parentheses: bool) -> String {
    let mut s = String::new();
    if let Some(h) = d.head {
        let _ = write!(s, "-head:{}", if h == "normal" { h } else { head_word(h) });
    }
    match d.fill {
        Some(true) => s.push_str("-head:filled"),
        Some(false) => s.push_str("-head:hollow"),
        None => {}
    }
    match d.cue {
        Some(true) => s.push_str("-cue"),
        Some(false) => s.push_str("-cue:no"),
        None => {}
    }
    match d.silent {
        Some(true) => s.push_str("-cue:silent"),
        Some(false) => s.push_str("-cue:played"),
        None => {}
    }
    if parentheses && d.parentheses {
        s.push_str("-head:paren");
    }
    s
}

fn alter_text(alter: i32) -> String {
    if alter >= 0 {
        "s".repeat(alter as usize)
    } else {
        "f".repeat((-alter) as usize)
    }
}

pub(crate) fn dir_token(d: &DirEv) -> Result<String> {
    Ok(match &d.kind {
        DirKind::Dynamic(t) if is_dynamic(t) => format!("\\{t}"),
        // words as a dynamic (`più f`, `dolce`)
        // (quoted where it has a `:`, which a loudness would follow: `\dyn:"a:2":72`)
        DirKind::Dynamic(t) if t.contains(':') => format!("\\dyn:{}", quote(t)),
        DirKind::Dynamic(t) => format!("\\dyn:{}", bare_or_quoted(t)),
        DirKind::Wedge(w, k) => {
            let sign = match *w {
                "crescendo" => "<",
                "diminuendo" => ">",
                _ => "!",
            };
            if *k == 0 {
                // (alone: a hairpin never closed, `:open`, a close that closes none, `:end`;
                // the old spelling `\!:alone` still parses)
                let alone = if sign == "!" { "end" } else { "open" };
                format!("\\{sign}:{alone}")
            } else if *k > 1 {
                format!("\\{sign}{k}")
            } else {
                format!("\\{sign}")
            }
        }
        DirKind::Words {
            text,
            above,
            dashes,
        } => format!(
            "{}{}{}",
            if *above { "^" } else { "_" },
            quote(text),
            if *dashes { "--" } else { "" }
        ),
        DirKind::DashesStop => "\\--".into(),
        DirKind::Clef(c) => format!("\\clef:{}", clef_name(c)?),
        DirKind::Key(f, m) if m.is_empty() => format!("\\key:{f}"),
        DirKind::Key(f, m) => format!("\\key:{f}:{m}"),
        DirKind::Harmony(t) if !crate::musicxml::is_chord_symbol(t) => {
            format!("\\chordtext:{}", bare_or_quoted(t))
        }
        DirKind::Harmony(t) => format!("\\chord:{}", bare_or_quoted(t)),
        DirKind::Rehearsal(t) => format!("\\mark:{}", bare_or_quoted(t)),
        DirKind::Symbol(g) => format!("\\sym:{g}"),
        DirKind::Tempo(w, None) => format!("\\tempo:{}", quote(w)),
        DirKind::Tempo(w, Some(b)) if w.is_empty() => {
            format!("\\tempo:{}{}", bpm_text(b), played_text(b, ':'))
        }
        DirKind::Tempo(w, Some(b)) => {
            format!(
                "\\tempo:{}:{}{}",
                quote(w),
                bpm_text(b),
                played_text(b, ':')
            )
        }
        DirKind::Pedal(p) => match *p {
            "start" => "\\ped".into(),
            "change" => "\\ped^".into(),
            "stop" => "\\ped*".into(),
            other => format!("\\ped:{other}"),
        },
        DirKind::Octave(o) => format!("\\{}", octave_word(*o)),
        DirKind::OctaveVoice(o) => format!("\\{}:voice", octave_word(*o)),
        DirKind::Figures(fs) => format!("\\fig:{}", fs.join("/")),
        DirKind::Barline(s) => format!("\\barline:{}", crate::fmn::parse::middle_style_name(s)),
        DirKind::Loudness(l) => format!("\\loud:{l}"),
    })
}

fn octave_word(o: i8) -> &'static str {
    match o {
        1 => "8va",
        2 => "15ma",
        -1 => "8vb",
        -2 => "15mb",
        _ => "loco",
    }
}

/// A mark's text as it can stand after its `:`: bare where nothing in it reads otherwise.
fn bare_or_quoted(t: &str) -> String {
    let reads_otherwise = |c: char| c.is_whitespace() || "<>\"{".contains(c);
    if t.is_empty() || t.chars().any(reads_otherwise) {
        quote(t)
    } else {
        t.to_owned()
    }
}

/// A text in quotes, a double quote in it `\"` and a line break `\n`.
pub(crate) fn quote(t: &str) -> String {
    format!("\"{}\"", t.replace('"', "\\\"").replace('\n', "\\n"))
}

// ---------------------------------------------------------------------------------------------
// Slurs

/// How a note says the slurs that end and start on it.
#[derive(Debug, Clone, Default)]
struct SlurMarks {
    stops: u32,
    named_stops: Vec<u8>,
    starts: u32,
    named_starts: Vec<u8>,
    /// A grace note's slurs begun `(>`: its marks taken before those at its time.
    early: bool,
}

/// Each note's slur marks, from the slur spans: plain where the compiler's rule for `(` `)` pairs
/// the slur so, named where it would pair it otherwise.
///
/// The rule (`pair_slurs`): a bar's notes with slur marks are taken by time across the part's
/// voices; on each, the named slurs end first, then each `)` ends its voice's innermost open
/// slur or, with none open there, the one opened last in another voice of its part (its own
/// staff's first), then the `(` open. Taking every slur as plain and walking the notes in that
/// order, a slur whose end the rule would not reach is named; naming a slur takes it out of the
/// plain ones open, which changes no earlier pairing (a slur the rule did not take was not the
/// one it took).
fn plan_slurs(score: &Score) -> Result<BTreeMap<EventId, SlurMarks>> {
    // the slurs by their own number: where each starts, and the notes' lists in span order
    let mut start_of: Vec<EventId> = Vec::new();
    let mut starting: BTreeMap<EventId, Vec<usize>> = BTreeMap::new();
    let mut ending: BTreeMap<EventId, Vec<usize>> = BTreeMap::new();
    for s in score.spans.iter().filter(|s| s.kind == SpanKind::Slur) {
        let (Some(a), Some(z)) = (s.start.note(), s.end.as_ref().and_then(Anchor::note)) else {
            return Err(refuse!(
                Refused::Print(Print::Slur),
                "a slur that does not end on a note has no .fmn"
            ));
        };
        starting.entry(a).or_default().push(start_of.len());
        ending.entry(z).or_default().push(start_of.len());
        start_of.push(a);
    }
    if start_of.is_empty() {
        return Ok(BTreeMap::new());
    }
    // the notes with a slur's mark, in the order the compiler takes them, with their voices
    let mut voice_of: BTreeMap<EventId, VoiceKey> = BTreeMap::new();
    let mut bar_of: BTreeMap<EventId, usize> = BTreeMap::new();
    for bi in 0..score.bars.len() {
        for (vk, items) in score.voices_placed(bi) {
            for item in items {
                let Item::Note(n) = item else { continue };
                voice_of.insert(*n, vk.clone());
                bar_of.insert(*n, bi);
            }
        }
    }
    // a grace note (before its note) whose slur ends on another voice's note at its time: its
    // marks taken early, `(>`
    let mut early: BTreeSet<EventId> = BTreeSet::new();
    for (z, list) in &ending {
        for &s in list {
            let a = start_of[s];
            let (ea, ez) = (&score.notes[a], &score.notes[*z]);
            if ea.grace.is_some()
                && ea.steal == 0
                && ez.grace.is_none()
                && ea.onset == ez.onset
                && bar_of.contains_key(&a)
                && bar_of.get(&a) == bar_of.get(z)
                && voice_of.get(&a) != voice_of.get(z)
            {
                early.insert(a);
            }
        }
    }
    let mut order: Vec<EventId> = Vec::new();
    for bi in 0..score.bars.len() {
        let mut marks: Vec<(Q, usize, EventId)> = Vec::new();
        let before = Q::new(-1, 1 << 20);
        for (vi, (_, items)) in score.voices_placed(bi).enumerate() {
            for item in items {
                let Item::Note(n) = item else { continue };
                if starting.contains_key(n) || ending.contains_key(n) {
                    let ev = &score.notes[*n];
                    let at = if early.contains(n) {
                        ev.onset + before
                    } else {
                        ev.onset
                    };
                    marks.push((at, vi, *n));
                }
            }
        }
        marks.sort_by(|a, b| (a.0.n() * b.0.d()).cmp(&(b.0.n() * a.0.d())));
        while !marks.is_empty() {
            let now = marks.iter().take_while(|m| m.0 == marks[0].0).count();
            // each voice's first at this moment; of those, the first that ends a slur
            let firsts = (0..now).filter(|&i| !marks[..i].iter().any(|m| m.1 == marks[i].1));
            let pick = firsts
                .into_iter()
                .find(|&i| ending.contains_key(&marks[i].2))
                .unwrap_or(0);
            order.push(marks.remove(pick).2);
        }
    }
    let voice = |n: EventId| -> Result<&VoiceKey> {
        voice_of.get(&n).ok_or_else(|| {
            refuse!(
                Refused::Print(Print::Slur),
                "a slur on a note in no voice's line"
            )
        })
    };
    // the plain slurs open, per voice: the note each started on and its turn
    type Stacks = BTreeMap<VoiceKey, Vec<(EventId, u64)>>;
    // the open slur the rule's `)` in `vk` ends, taken off
    let pop = |st: &mut Stacks, vk: &VoiceKey| -> Option<EventId> {
        let from = if st.get(vk).is_some_and(|v| !v.is_empty()) {
            vk.clone()
        } else {
            st.iter()
                .filter(|(k, v)| k.0 == vk.0 && !v.is_empty())
                .max_by_key(|(k, v)| (k.1 == vk.1, v.last().map(|s| s.1)))
                .map(|(k, _)| k.clone())?
        };
        st.get_mut(&from)?.pop().map(|s| s.0)
    };
    // a slur from note `a` taken out of the plain ones
    let unplain = |st: &mut Stacks, vk: &VoiceKey, a: EventId| -> bool {
        let Some(v) = st.get_mut(vk) else {
            return false;
        };
        match v.iter().rposition(|s| s.0 == a) {
            Some(i) => {
                v.remove(i);
                true
            }
            None => false,
        }
    };
    let mut stacks: Stacks = BTreeMap::new();
    let mut turn = 0u64;
    let mut named = vec![false; start_of.len()];
    for &n in &order {
        let vk = voice(n)?.clone();
        if let Some(e) = ending.get(&n) {
            // the fewest named (the first ones: the named end before the plain) that leave the
            // rest to the rule, in the order the spans end
            let mut chosen = None;
            for j in 0..=e.len() {
                let mut st = stacks.clone();
                let mut fits = true;
                for &s in &e[..j] {
                    fits &= unplain(&mut st, voice(start_of[s])?, start_of[s]);
                }
                for &s in &e[j..] {
                    fits &= fits && pop(&mut st, &vk) == Some(start_of[s]);
                }
                if fits {
                    chosen = Some((j, st));
                    break;
                }
            }
            let Some((j, st)) = chosen else {
                return Err(refuse!(
                    Refused::Print(Print::Slur),
                    "a slur whose start is not before its end has no .fmn"
                ));
            };
            stacks = st;
            for &s in &e[..j] {
                named[s] = true;
            }
        }
        for _ in starting.get(&n).into_iter().flatten() {
            turn += 1;
            stacks.entry(vk.clone()).or_default().push((n, turn));
        }
    }
    // the names: the lowest free in the part as each named slur starts
    let mut open: BTreeMap<(String, u8), usize> = BTreeMap::new();
    let mut name_of = vec![0u8; start_of.len()];
    let mut out: BTreeMap<EventId, SlurMarks> = BTreeMap::new();
    for &n in &order {
        let part = voice(n)?.0.clone();
        let m = out.entry(n).or_default();
        m.early = early.contains(&n);
        for &s in ending.get(&n).into_iter().flatten() {
            if named[s] {
                open.remove(&(part.clone(), name_of[s]));
                m.named_stops.push(name_of[s]);
            } else {
                m.stops += 1;
            }
        }
        for &s in starting.get(&n).into_iter().flatten() {
            if named[s] {
                let k = (1..=9u8)
                    .find(|k| !open.contains_key(&(part.clone(), *k)))
                    .ok_or_else(|| {
                        refuse!(
                            Refused::Print(Print::Slur),
                            "more than nine named slurs open at once in {part}"
                        )
                    })?;
                open.insert((part.clone(), k), s);
                name_of[s] = k;
                m.named_starts.push(k);
            } else {
                m.starts += 1;
            }
        }
    }
    Ok(out)
}

// ---------------------------------------------------------------------------------------------
// Lines of dashes

/// The lines of dashes said by a name, by their two marks: plain (`--` ... `\--`) where the
/// compiler's rule pairs the line so (`pair_dashes`: one line open at a time in a voice, and
/// `\--` ends its own voice's, else one another voice of its staff opened), named (`--2` ...
/// `\--2`, the lowest name free in its part as it opens) where the rule would pair it
/// otherwise: a line that opens while its voice has one open, or one the rule's `\--` would not
/// end. Naming a line takes it out of the plain ones, which changes no earlier pairing.
fn plan_dashes(score: &Score) -> BTreeMap<MarkId, u8> {
    // each line with both ends on marks: its marks, by index
    let mut ends: Vec<(MarkId, MarkId)> = Vec::new();
    let mut span_of: BTreeMap<MarkId, usize> = BTreeMap::new();
    for sp in score.spans.iter().filter(|s| s.kind == SpanKind::Dashes) {
        if let (Anchor::Mark(a), Some(Anchor::Mark(z))) = (&sp.start, &sp.end) {
            span_of.insert(*a, ends.len());
            span_of.insert(*z, ends.len());
            ends.push((*a, *z));
        }
    }
    let mut out = BTreeMap::new();
    if ends.is_empty() {
        return out;
    }
    type Plain = BTreeMap<VoiceKey, usize>;
    let closed_by = |vk: &VoiceKey, open: &Plain| -> Option<VoiceKey> {
        let staff = |k: &&VoiceKey| k.0 == vk.0 && k.1 == vk.1;
        let own = open.contains_key(vk).then(|| vk.clone());
        own.or_else(|| open.keys().find(staff).cloned())
    };
    let mut named = vec![false; ends.len()];
    // (until the rule pairs every plain line as its span does: the first it pairs otherwise
    // is named, and the rule taken again)
    'again: loop {
        let mut state: (Plain, Option<usize>) = (BTreeMap::new(), None);
        for bi in 0..score.bars.len() {
            let marks = marks_of(score, bi, |vk, _, d| {
                let s = *span_of.get(&d.id)?;
                (!named[s]).then(|| (vk.clone(), s, d.id == ends[s].1))
            });
            let _ = in_order(
                Order::ByTime,
                marks,
                &mut state,
                |m, st| m.2 && closed_by(&m.0, &st.0).is_some(),
                |(vk, s, stop), st| {
                    if st.1.is_some() {
                        return Ok(());
                    }
                    if !stop {
                        match st.0.entry(vk) {
                            std::collections::btree_map::Entry::Vacant(e) => {
                                e.insert(s);
                            }
                            std::collections::btree_map::Entry::Occupied(_) => st.1 = Some(s),
                        }
                    } else {
                        match closed_by(&vk, &st.0) {
                            Some(v) if st.0.get(&v) == Some(&s) => {
                                st.0.remove(&v);
                            }
                            _ => st.1 = Some(s),
                        }
                    }
                    Ok(())
                },
            );
            if let Some(s) = state.1 {
                named[s] = true;
                continue 'again;
            }
        }
        break;
    }
    // the names: the lowest free in the part as each named line opens
    let mut open: BTreeMap<(String, u8), usize> = BTreeMap::new();
    for bi in 0..score.bars.len() {
        let mut marks = marks_of(score, bi, |vk, _, d| {
            let s = *span_of.get(&d.id)?;
            named[s].then(|| (vk.0.clone(), s, d.id == ends[s].1))
        });
        // (by time, and at one moment the ends first)
        marks.sort_by(|a, b| {
            let t = (a.0.n() * b.0.d()).cmp(&(b.0.n() * a.0.d()));
            t.then(b.2 .2.cmp(&a.2 .2))
        });
        for (_, _, (part, s, stop)) in marks {
            if stop {
                if let Some(k) = open.iter().find(|(_, v)| **v == s).map(|(k, _)| k.clone()) {
                    open.remove(&k);
                    out.insert(ends[s].1, k.1);
                }
            } else if let Some(k) = (1..=9u8).find(|k| !open.contains_key(&(part.clone(), *k))) {
                open.insert((part, k), s);
                out.insert(ends[s].0, k);
            }
        }
    }
    out
}

// ---------------------------------------------------------------------------------------------
// Words

/// What the lines of words printed so far leave to the next bar: per verse of a voice, whether
/// its last syllable is held over the notes after it and whether its first `_` is printed yet;
/// per verse of a part, the language its lines said last.
#[derive(Default)]
struct WordsSaid {
    held: BTreeMap<VerseKey, (bool, bool)>,
    langs: BTreeMap<(String, u32), String>,
}

/// The languages a part's verses take in a bar, where they differ from what was said before:
/// said on the first line of the verse printed in the bar.
fn verse_langs(
    score: &Score,
    part: &str,
    m: &Measure,
    said: &BTreeMap<(String, u32), String>,
    number: i64,
) -> Result<BTreeMap<u32, String>> {
    let mut want: BTreeMap<u32, Option<String>> = BTreeMap::new();
    for items in m.voices.values() {
        for item in items {
            let Item::Note(n) = item else { continue };
            for (&verse, syl) in &score.notes[*n].lyrics {
                match want.get(&verse) {
                    Some(l) if *l != syl.lang => {
                        let kind = Refused::Print(Print::VerseLanguage);
                        let said = refuse!(
                            kind,
                            "bar {number}: verse {verse} of {part} is in two languages"
                        );
                        return Err(said.bar(number).note(*n));
                    }
                    _ => {
                        want.insert(verse, syl.lang.clone());
                    }
                }
            }
        }
    }
    let mut out = BTreeMap::new();
    for (verse, lang) in want {
        let before = said.get(&(part.to_owned(), verse));
        match (lang, before) {
            (Some(l), b) if b != Some(&l) => {
                out.insert(verse, l);
            }
            (None, Some(_)) => {
                let kind = Refused::Print(Print::VerseLanguage);
                let said = refuse!(
                    kind,
                    "bar {number}: verse {verse} of {part} has no language after one was said"
                );
                return Err(said.bar(number));
            }
            _ => {}
        }
    }
    Ok(out)
}

impl WordsSaid {
    /// A voice's lines of words in a bar: (verse, what follows `lyrics{N}`).
    fn lines(
        &mut self,
        score: &Score,
        vk: &VoiceKey,
        bi: usize,
        items: &[Item],
        langs: &mut BTreeMap<u32, String>,
    ) -> Result<Vec<(u32, String)>> {
        let sung = sung(score, items);
        // the verses this voice has sung so far, and those it sings here
        let mut verses: Vec<u32> = self
            .held
            .keys()
            .filter(|k| (&k.0, k.1, k.2) == (&vk.0, vk.1, vk.2))
            .map(|k| k.3)
            .collect();
        for &n in &sung {
            verses.extend(score.notes[n].lyrics.keys());
        }
        verses.sort();
        verses.dedup();
        let mut out = Vec::new();
        for verse in verses {
            let key = (vk.0.clone(), vk.1, vk.2, verse);
            let (mut held, mut first) = self.held.get(&key).copied().unwrap_or((false, false));
            let mut toks: Vec<String> = Vec::new();
            let mut print = false;
            for &n in &sung {
                match score.notes[n].lyrics.get(&verse) {
                    Some(syl) => {
                        let mut t = lyric_token(&syl.text)?;
                        // (its extender where no `_` after it says it: the notes it is held
                        // over are reached by ties, or its word goes on)
                        if syl.extend && (syl.continues || !held_by_next(score, vk, bi, n, verse)) {
                            t.push('_');
                        }
                        if syl.continues {
                            t.push('-');
                        }
                        toks.push(t);
                        (held, first) = (syl.extend, syl.extend);
                        print = true;
                    }
                    None if held => {
                        toks.push("_".into());
                        print |= first;
                        first = false;
                    }
                    None => toks.push("*".into()),
                }
            }
            if !print {
                continue;
            }
            self.held.insert(key, (held, first));
            let mut head = String::new();
            if let Some(l) = langs.remove(&verse) {
                let _ = write!(head, " lang={l}");
                self.langs.insert((vk.0.clone(), verse), l);
            }
            out.push((verse, format!("{head}: {}", toks.join(" "))));
        }
        Ok(out)
    }
}

/// Whether the voice's next sung note after `n` (in bar `bi` or later) has no syllable of the
/// verse: a `_` there holds `n`'s syllable over it.
fn held_by_next(score: &Score, vk: &VoiceKey, bi: usize, n: EventId, verse: u32) -> bool {
    let Some(part) = score.parts.iter().find(|p| p.id == vk.0) else {
        return false;
    };
    for (b, m) in part.measures.iter().enumerate().skip(bi) {
        let Some(items) = m.voices.get(&(vk.1, vk.2)) else {
            continue;
        };
        let sung = sung(score, items);
        let from = match b == bi {
            true => sung
                .iter()
                .position(|s| *s == n)
                .map_or(sung.len(), |i| i + 1),
            false => 0,
        };
        if let Some(next) = sung.get(from) {
            return !score.notes[*next].lyrics.contains_key(&verse);
        }
    }
    false
}

/// The notes of a voice's line that take a lyric token: not a rest, not a grace note, not a
/// note every pitch of which is reached by a tie (one a held tie lands on is).
fn sung(score: &Score, items: &[Item]) -> Vec<EventId> {
    const TIED: &[TieWay] = &[TieWay::Next, TieWay::Held];
    items
        .iter()
        .filter_map(|i| match i {
            Item::Note(n) => Some(*n),
            Item::Dir(_) => None,
        })
        .filter(|&n| {
            let ev = &score.notes[n];
            ev.grace.is_none()
                && match &ev.kind {
                    Kind::Pitches(ps) => ps.iter().any(|p| {
                        !score.spans.tied_into(n, p.key(), TIED)
                            || score.spans.tied_into(n, p.key(), &[TieWay::Held])
                    }),
                    _ => false,
                }
        })
        .collect()
}

/// A syllable's text as a lyric token (its hyphen apart): a backslash before what the format
/// reads otherwise (a space, `\`, `#`, a literal `_`, `*` alone, a hyphen at the end).
pub(crate) fn lyric_token(text: &str) -> Result<String> {
    if text == "*" {
        return Ok("\\*".into());
    }
    if text.is_empty() || text == "_" || text.ends_with('_') {
        return Err(refuse!(
            Refused::Print(Print::Syllable),
            "the syllable {text:?} has no .fmn"
        ));
    }
    let mut s = String::new();
    let last = text.chars().count() - 1;
    for (i, c) in text.chars().enumerate() {
        match c {
            c if LYRIC_UNDERSCORE.starts_with(c) => s.push_str("\\_"),
            '\\' | '#' => {
                s.push('\\');
                s.push(c);
            }
            '-' if i == last => s.push_str("\\-"),
            // (an apostrophe drawn curly: escaped, as it stands)
            '\u{2019}' | '\u{02BC}' => {
                s.push('\\');
                s.push(c);
            }
            // (a space inside the syllable; one at its end, or the syllable a space alone, is
            // written by its code point, as a character that shows nothing is: `\u{20}`)
            ' ' if i < last => s.push_str("\\ "),
            c if c.is_whitespace() || c.is_control() => {
                let _ = write!(s, "\\u{{{:X}}}", c as u32);
            }
            c => s.push(c),
        }
    }
    Ok(s)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{fmn, musicxml, said};

    fn parsed(text: &str) -> Score {
        fmn::parse(text)
            .unwrap_or_else(|e| panic!("{e:#}\n{text}"))
            .0
    }

    /// The three laws on a text the compiler takes.
    fn laws(text: &str) {
        let (score, warnings) = fmn::parse(text).unwrap_or_else(|e| panic!("{e:#}\n{text}"));
        let printed = print(&score).unwrap_or_else(|e| panic!("{e:#}\n{text}"));
        let (again, warned) = fmn::parse(&printed).unwrap_or_else(|e| panic!("{e:#}\n{printed}"));
        assert_eq!(
            musicxml::write(&again).unwrap(),
            musicxml::write(&score).unwrap(),
            "{printed}"
        );
        assert_eq!(warned.len(), warnings.len(), "{printed}");
        assert_eq!(said::dump(&again), said::dump(&score), "{printed}");
        assert_eq!(print(&again).unwrap(), printed);
    }

    /// A syllable's extender over notes reached by ties (which take no token), and over the
    /// syllables after it of a word that goes on: said on the syllable, `ser,_` and `sa_-`.
    #[test]
    fn an_extender_no_underscore_after_says_is_said_on_its_syllable() {
        let text = format!(
            "{HEAD}bar 1\nV: g4/8~ g4/16 f4 e4/8 d4\nV lyrics: ser,_ Les fri_- ce\nP.1: R\nP.2: R\n"
        );
        let s = parsed(&text);
        let ex: Vec<bool> = s
            .notes
            .iter()
            .filter_map(|n| n.lyrics.get(&1))
            .map(|l| l.extend)
            .collect();
        assert_eq!(ex, vec![true, false, true, false]);
        laws(&text);
        assert!(
            print(&s).unwrap().contains("V lyrics: ser,_ Les fri_- ce"),
            "{}",
            print(&s).unwrap()
        );
        // (where a `_` after it says it, as before)
        laws(&format!(
            "{HEAD}bar 1\nV: g4/8 g4/16 f4 e4/8 d4\nV lyrics: ser, _ Les la ce\nP.1: R\nP.2: R\n"
        ));
    }

    /// A syllable of a no-break space alone, at the line's end: `\\\u{a0}` is kept, not trimmed.
    #[test]
    fn a_space_alone_as_the_last_syllable_is_kept() {
        let text = format!("{HEAD}bar 1\nV: g4/4 a4\nV lyrics: der. \\\u{a0}\nP.1: R\nP.2: R\n");
        let s = parsed(&text);
        let texts: Vec<&str> = s
            .notes
            .iter()
            .filter_map(|n| n.lyrics.get(&1))
            .map(|l| l.text.as_str())
            .collect();
        assert_eq!(texts, vec!["der.", "\u{a0}"]);
        laws(&text);
    }

    const HEAD: &str = "title: Lied\ncomposer: Anon.\npart V \"Voice\" voice lang=de\npart P \"Piano\" piano\nkey -2 major\ntime 2/4\nclef P.2 bass\ntempo \"Andante\" 4=72\n";

    /// A chord's pitch with a `-` after it that is not its drawing is refused in the words it
    /// was refused in before chords' pitches had drawings: the PDF reader mends from them.
    #[test]
    fn a_chord_pitch_not_drawn_is_refused_as_before() {
        for (pitch, said) in [
            ("e4-x", "\"e4-x\": unexpected '-' after the pitch"),
            (
                "e4-head:zz",
                "\"e4-head:zz\": unexpected '-' after the pitch",
            ),
            ("e4-cue-x", "\"e4-cue-x\": unexpected '-' after the pitch"),
            ("e4~-", "\"e4~-\": unexpected '-' after the pitch"),
            ("e-4", "\"e-4\" has no octave (c4 is middle C)"),
            (
                "x4-cue",
                "\"x4-cue\" is not a pitch (a pitch is like bf4, fs5, c4)",
            ),
        ] {
            let text = format!("{HEAD}\nbar 1\nV: <c4 {pitch}>/2\nP.1: R\nP.2: R\n");
            let e = format!("{:#}", fmn::parse(&text).err().expect(pitch));
            assert!(e.contains(said), "{pitch}: {e}");
        }
        parsed(&format!(
            "{HEAD}\nbar 1\nV: <c4 e4-head:x-cue>/2\nP.1: R\nP.2: R\n"
        ));
    }

    /// What the new forms of a metronome mark, `\chordtext:` and `\dyn:` do not take is refused
    /// in the words it was refused in before there were any.
    #[test]
    fn marks_not_of_the_new_forms_are_refused_as_before() {
        let refused = |line: &str| {
            let text = format!("{HEAD}\nbar 1\n{line}\nP.1: R\nP.2: R\n");
            format!("{:#}", fmn::parse(&text).err().expect(line))
        };
        let unknown = |d: &str| format!("unknown mark \\{d} (dynamics like \\p,");
        for d in ["chordtext:C7", "chordtext:", "dyn:"] {
            let e = refused(&format!("V: \\{d} c4/2"));
            assert!(e.contains(&unknown(d)), "{d}: {e}");
        }
        // (a mark not printed with a tempo beside it; a played tempo beside a printed one)
        for t in ["4=66 4=72", "4=66! 4=72!", "(4=66 4=72"] {
            let e = refused(&format!("tempo \"A\" {t}\nV: c4/2"));
            assert!(!e.contains("beside"), "{t}: {e}");
            let e = refused(&format!("V: \\tempo:\"A\":{} c4/2", t.replace(' ', ":")));
            assert!(!e.contains("beside"), "{t}: {e}");
        }
        // (two dots, not printed: a dotted beat as it always was)
        parsed(&format!(
            "{HEAD}\nbar 1\nV: \\tempo:4..=60 c4/2\nP.1: R\nP.2: R\n"
        ));
        let e = refused("V: \\tempo:(4=60 c4/2");
        assert!(!e.contains("(4=72)!"), "{e}");
    }

    #[test]
    fn a_text_with_most_things_in_the_normal_form() {
        let text = format!(
            "{HEAD}\
bar 0 pickup # a comment\n\
V: f4/8\n\
V lyrics: Ich\n\
P.1: r/8\n\
bar 1 system\n\
V: bf4/8.( c5/16) d5/8 ef5~\n\
V lyrics: hab' im_Traum ge- sehn\n\
V lyrics2 lang=en: I have dreamt\\ of *\n\
P.1: \\p 3:2{{ bf3/16 d4 f4 }} 3:2{{ d4/16 bf3 d4 }} <f4 af4>/4-.->\n\
P.1/2: s/4 <c4~ ef4>/8[ <c4 d4>]\n\
P.2: \\< bf2/4-fermata \\! r/4\n\
bar 2 short\n\
barline final\n\
V: ef5/8 g:f5/16 ef5/8\n\
V lyrics: _\n\
P.1: <g4 bf4>/4\n\
P.2: R\n"
        );
        let score = parsed(&text);
        let printed = print(&score).unwrap();
        let want = "title: Lied
composer: Anon.
part V \"Voice\" voice lang=de
part P \"Piano\" piano
key -2 major
time 2/4
clef P.2 bass
tempo \"Andante\" 4=72

bar 0 pickup
V: f4/8
V lyrics: Ich
P.1: r/8

bar 1 system
V: bf4/8.( c5/16) d5/8 ef5~
V lyrics: hab' im_Traum ge- sehn
V lyrics2 lang=en: I have dreamt\\ of *
P.1: \\p 3:2{ bf3/16 d4 f4 } 3:2{ d4 bf3 d4 } <f4 af4>/4-.->
P.1/2: s/4 <c4~ ef4>/8[ <c4 d4>]
P.2: \\< bf2/4-fermata \\! r

bar 2 short
barline final
V: ef5/8 g:f5/16 ef5
V lyrics: _
P.1: <g4 bf4>/4
P.2: R
";
        assert_eq!(printed, want);
        laws(&text);
    }

    #[test]
    fn a_bar_alone_is_its_lines_in_the_whole() {
        let text = format!("{HEAD}bar 1\nV: c5/2\nV lyrics: la\nP.1: R\nbar 2\nV: d5/4 e5\nV lyrics: _ li\nP.2: c3/2\n");
        let score = parsed(&text);
        let whole = print(&score).unwrap();
        let two = print_bar(&score, 1).unwrap();
        assert_eq!(two, "bar 2\nV: d5/4 e5\nV lyrics: _ li\nP.2: c3/2\n");
        assert!(whole.ends_with(&two), "{whole}");
        assert!(print_bar(&score, 2).is_err());
    }

    #[test]
    fn a_slur_is_named_only_where_the_plain_rule_pairs_it_otherwise() {
        // two that cross, and two that need no names although written with them
        let text = format!("{HEAD}bar 1\nV: c5/8( d5(2 e5) f5)2\nP.1: c4/8(3 d4)3 e4(4 f4)4\n");
        let score = parsed(&text);
        let printed = print(&score).unwrap();
        assert!(printed.contains("V: c5/8(1 d5( e5)1 f5)\n"), "{printed}");
        assert!(printed.contains("P.1: c4/8( d4) e4( f4)\n"), "{printed}");
        laws(&text);
        // one that leaves its voice past another's
        laws(&format!(
            "{HEAD}bar 1\nV: R\nP.1: c5/8( d5)2 e5) f5\nP.1/2: e4/4(2 f4\n"
        ));
    }

    #[test]
    fn the_laws_hold_on_small_texts() {
        for body in [
            // ties: held, into another voice, a grace note's that lands nowhere
            "bar 1\nV: g:g4/16~ f4/2\nV lyrics: Voi\nP.1: a3/16 e4 g4 cs5~~ <e4 g4 cs5>/4\nP.2: c3/2~\nbar 2\nV: R\nP.1: R\nP.1/2: s/4 r\nP.2: c3/4 r\n",
            // an ottava, words with dashes, a hairpin named, a trill's line
            "bar 1\nV: c5/2-trstart\nV lyrics: la\nP.1: \\8va c5/4 c5 \nP.2: _\"dim.\"-- c3/4 \\<2 d3 \\!2\nbar 2\nV: d5/2-trstop\nV lyrics: _\nP.1: \\loco c4/2\nP.2: c3/2 \\--\n",
            // tuplets nested and split round a grace note, a share, a tremolo, escaped words
            "bar 1\nV: 3:2{ c5/8 3:2{ d5/16 e5 f5 } g5/8 } c5/8*2/3 d5 e5\nV lyrics: a\\ b c\\- \\# \\* e\\_f g h i\nP.1: 3:2{ c5/8 } g:e5/16 3:2{ d5/8 e5 } c4/4-trem2= e4\nbar 2\nV: c5/2\nV lyrics: x\nP.1: c4/2\n",
        ] {
            laws(&format!("{HEAD}{body}"));
        }
    }

    #[test]
    fn words_held_across_bars_and_a_verse_in_another_language() {
        let text = format!(
            "{HEAD}bar 1\nV: c5/8~~ d5 c5/4\nV lyrics: a b c\nV lyrics2 lang=en: x y z\n\
bar 2\nV: d5/4 e5\nV lyrics: _ _\nV lyrics2: _ *\n\
bar 3\nV: f5/2\n\
bar 4\nV: g5/4 a5\nV lyrics: * li\nV lyrics2 lang=fr: * le\n"
        );
        laws(&text);
        let printed = print(&parsed(&text)).unwrap();
        // the held tie's note sings; `_` where the hold is said and in a line printed anyway
        assert!(
            printed.contains("V: c5/8~~ d5 c5/4\nV lyrics: a b c\nV lyrics2 lang=en: x y z\n"),
            "{printed}"
        );
        assert!(
            printed.contains("V: d5/4 e5\nV lyrics: _ _\nV lyrics2: _ _\n"),
            "{printed}"
        );
        assert!(printed.contains("bar 3\nV: f5/2\n\n"), "{printed}");
        assert!(
            printed.contains("V: g5/4 a5\nV lyrics: _ li\nV lyrics2 lang=fr: _ le\n"),
            "{printed}"
        );
    }

    #[test]
    fn the_rarer_words_of_the_language_come_back() {
        let text = "title: All\n\
part V \"Voice\" voice\n\
part P \"Piano\" piano\n\
part Cl \"Clarinet\" in=bf3 program=72 sound=wind.reed.clarinet\n\
part D \"Drums\" drums\n\
key 0 major\n\
key Cl 2 major\n\
time 4/4\n\
time P.2 4/4\n\
drum D f4 36 \"Bass Drum\"\n\
drum D g5:x 42 \"Hi-hat\"\n\
staff D.1 lines=1\n\
tempo \"Allegro\" 4.=60!\n\
bar 1 page\n\
ending 1,2\n\
barline repeat-start repeat-end\n\
jump segno to-coda\n\
V: \\mf c5/4-trline d5-turnsharp-flatturn e5/8-string2-fret3 ga:f5/16 gsa:e5/16 f5/8-head:x-head:hollow g5/4-cue:silent\n\
V lyrics: a b c d e\n\
P.1: \\key:2 <c4! e4??>/2-f13 \\clef:alto \\8va:voice d5/4 \\loco e5\n\
P.2: \\chord:F#7b9/C# \\mark:\"Verse 2\" \\tempo:4=96! \\ped c3/4@1 \\ped:resume d3 \\fig:6/4 e3/2 \\ped:discontinue\n\
Cl: c5/2*3/2-gliss d5/4*1/3-lv e5/4*2/3\n\
D: f4/4-trem3 g5-head:x f4 g5\n\
bar 2 system\n\
time 3+2/8\n\
key P 1 minor\n\
V: R\n\
P.1: c4/8 d4 e4 f4 g4\n\
P.2: 3:2{ c3/8 d3 e3 } c3/4.\n\
Cl: R/2\n\
D: s/8 r r r r\n\
bar 3 free\n\
V: c5/0\n\
V lyrics: o\n\
bar 4 short\n\
jump dc-al-fine\n\
V: c5/8\n\
V lyrics: _\n\
P.1: r/8\n";
        laws(text);
        let printed = print(&parsed(text)).unwrap();
        for line in [
            "part Cl \"Clarinet\" program=72 sound=wind.reed.clarinet in=bf3\n",
            "drum D g5:x 42 \"Hi-hat\"\n",
            "tempo \"Allegro\" 4.=60!\n",
            "ending 1,2\nbarline repeat-start repeat-end\njump segno to-coda\n",
            "P.2: \\chord:F#7b9/C# \\mark:\"Verse 2\" \\tempo:4=96! \\ped c3/4@1 \\ped:resume d3 \\fig:6/4 e3/2 \\ped:discontinue\n",
            "Cl: c5/2*3/2-gliss d5/4*1/3-lv e5/4*2/3\n",
            "Cl: R/2\n",
            "V: c5/0\n",
        ] {
            assert!(printed.contains(line), "{line}\n{printed}");
        }
    }
}
