//! The operations on marks and words: a note's marks, its syllables, and the marks of a bar
//! (dynamics, words, chord symbols, ...).

use super::find::*;
use super::joins::only_tied;
use super::{refused, MarkKind, Place, Record};
use crate::fmn::parse::{lyric_text, parse_music};
use crate::fmn::print::{dir_token, lyric_token, marks_text};
use crate::model::*;
use crate::refusal::{Edit as Refused, Result};
use crate::Q;

/// Whether a text holds a character a file cannot: a control character (MusicXML's text is
/// XML's, which holds none of them but a tab and a line's end, and a mark's or a syllable's
/// words are on one line).
pub(super) fn unwritable(text: &str) -> bool {
    text.chars().any(char::is_control)
}

/// The refusal of a text with a character a file cannot hold ([`unwritable`]).
fn unwritable_refusal(text: &str, kind: Refused) -> crate::refusal::Refusal {
    let said = format!("{text:?} holds a character a file cannot hold");
    refused(kind, said)
}

/// Every text a bar's mark says ([`unwritable`]): or the refusal.
fn check_mark_texts(kind: &DirKind) -> Result<()> {
    let texts: Vec<&str> = match kind {
        DirKind::Dynamic(t)
        | DirKind::Words { text: t, .. }
        | DirKind::Harmony(t)
        | DirKind::Rehearsal(t)
        | DirKind::Tempo(t, _)
        | DirKind::Symbol(t) => vec![t.as_str()],
        DirKind::Key(_, mode) => vec![mode.as_str()],
        DirKind::Figures(fs) => fs.iter().map(String::as_str).collect(),
        _ => Vec::new(),
    };
    match texts.into_iter().find(|t| unwritable(t)) {
        Some(t) => Err(unwritable_refusal(t, Refused::Direction)),
        None => Ok(()),
    }
}

/// Words a mark can say: not empty, no quote in them, nothing a file cannot hold.
pub(super) fn check_text(text: &str) -> Result<()> {
    if unwritable(text) {
        return Err(unwritable_refusal(text, Refused::Direction));
    }
    if text.trim().is_empty() || text.contains('"') {
        let said = format!(
            "{text:?} cannot be said as a mark's words: they are not empty and hold no quote"
        );
        return Err(refused(Refused::Direction, said));
    }
    Ok(())
}

/// What `.fmn` makes of a text of music, alone (in a score of its own).
fn parsed(text: &str) -> Option<(Score, Vec<Item>)> {
    let mut scratch = Score::new();
    let items = parse_music(text, 0, &mut scratch).ok()?;
    Some((scratch, items))
}

/// A note's mark, by its `.fmn` word, as the model has it: on a note, or on a rest where `rest`
/// (a rest takes fewer marks).
fn articulation(word: &str, rest: bool) -> Option<String> {
    let note = if rest { "r/4" } else { "c4/4" };
    let (scratch, items) = parsed(&format!("{note}-{word}"))?;
    let [Item::Note(n)] = items.as_slice() else {
        return None;
    };
    let ev = scratch.notes.get(*n)?;
    let alone = ev.articulations.len() == 1
        && ev.fingers.is_empty()
        && ev.tremolo.is_none()
        && ev.notehead.is_none()
        && ev.head_fill.is_none()
        && !(ev.gliss_start || ev.wavy_start || ev.wavy_stop || ev.wavy_whole)
        && !(ev.cue || ev.silent);
    alone.then(|| ev.articulations.first().cloned()).flatten()
}

/// A note's mark on or off.
pub(super) fn note_mark(
    s: &mut Score,
    rec: &mut Record,
    ev: EventId,
    word: MarkKind,
    on: bool,
) -> Result<()> {
    let loc = event(s, ev)?;
    // (a rest takes fewer marks than a note: one it has is taken off as a note's)
    let rest = !matches!(s.notes[ev].kind, Kind::Pitches(_));
    let found = articulation(&word.0, rest).or_else(|| {
        let off = !on && rest;
        off.then(|| articulation(&word.0, false)).flatten()
    });
    let Some(a) = found else {
        let said = format!(
            "-{} is no mark of a {} an edit puts on or takes off (a trill's line, a glissando, a tremolo, a fingering and a head are not)",
            word.0,
            if rest { "rest" } else { "note" }
        );
        return Err(at_note(refused(Refused::Mark, said), s, &loc, ev));
    };
    let mut n = s.notes[ev].clone();
    let has = n.articulations.iter().position(|x| *x == a);
    if on && has.is_none() && n.kind == Kind::Space {
        // (time with nothing written is written as nothing: a mark on it would be lost)
        let said = format!(
            "{} is time with nothing written: it takes no mark",
            note_words(s, &loc)
        );
        return Err(at_note(refused(Refused::Mark, said), s, &loc, ev));
    }
    match (on, has) {
        (true, Some(_)) | (false, None) => return Ok(()),
        (true, None) => n.articulations.push(a),
        (false, Some(i)) => {
            if a == "trill-mark" && (n.wavy_start || n.wavy_whole) {
                let said = format!(
                    "{}'s trill sign starts a trill's line: take the line off first",
                    note_words(s, &loc)
                );
                return Err(at_note(refused(Refused::Mark, said), s, &loc, ev));
            }
            n.articulations.remove(i);
            // (a trill's or a mordent's accidental goes with it)
            let acc = format!("accidental-mark@{a}:");
            if n.articulations.get(i).is_some_and(|x| x.starts_with(&acc)) {
                n.articulations.remove(i);
            }
        }
    }
    if marks_text(&n, &mut String::new()).is_err() {
        let said = format!(
            "{} would have marks .fmn cannot say in that order",
            note_words(s, &loc)
        );
        return Err(at_note(refused(Refused::Mark, said), s, &loc, ev));
    }
    rec.touch(s, loc.part, loc.bar)?;
    s.notes[ev].articulations = n.articulations;
    // (a rest not printed whose last mark went: time with nothing written)
    super::find::unhide_bare(s, ev);
    Ok(())
}

/// Whether a note takes a syllable: a note (not a rest, not a grace note) not reached by a
/// tie alone.
fn sung(s: &Score, n: EventId) -> bool {
    let ev = &s.notes[n];
    ev.grace.is_none() && matches!(ev.kind, Kind::Pitches(_)) && !only_tied(s, n)
}

/// The sung notes of a voice from a place on, forward or back, across bar lines (where the
/// next bar has a line for the voice): each with where it is.
fn sung_from(s: &Score, loc: &Loc, forward: bool) -> Vec<(Loc, EventId)> {
    let mut out = Vec::new();
    let mut bar = loc.bar;
    let Some(part) = s.parts.get(loc.part) else {
        return out;
    };
    let measures = &part.measures;
    loop {
        if let Some(items) = measures.get(bar).and_then(|m| m.voices.get(&loc.line)) {
            let mut idx: Vec<usize> = (0..items.len()).collect();
            if bar == loc.bar {
                idx.retain(|&i| {
                    if forward {
                        i > loc.index
                    } else {
                        i < loc.index
                    }
                });
            }
            if !forward {
                idx.reverse();
            }
            for i in idx {
                if let Some(&Item::Note(n)) = items.get(i) {
                    if sung(s, n) {
                        let at = Loc {
                            bar,
                            index: i,
                            ..loc.clone()
                        };
                        out.push((at, n));
                    }
                }
            }
        }
        if forward {
            bar += 1;
            if bar >= measures.len() {
                break;
            }
        } else {
            if bar == 0 {
                break;
            }
            bar -= 1;
        }
    }
    out
}

/// The note's verse's syllable before it in its voice, and whether a sung note is between.
fn syllable_before(s: &Score, loc: &Loc, verse: u32) -> Option<(Loc, EventId, bool)> {
    sung_from(s, loc, false)
        .into_iter()
        .enumerate()
        .find(|(_, (_, n))| s.notes[*n].lyrics.contains_key(&verse))
        .map(|(k, (l, n))| (l, n, k > 0))
}

/// The language a new syllable of a part's verse takes: the one its verse has where it stands
/// (the last said before it).
fn verse_lang(s: &Score, loc: &Loc, verse: u32) -> Option<String> {
    let part = s.parts.get(loc.part)?;
    for b in (0..=loc.bar).rev() {
        let Some(m) = part.measures.get(b) else {
            continue;
        };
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

/// A note's syllable in a verse: its text set, or (an empty text) taken away.
pub(super) fn set_syllable(
    s: &mut Score,
    rec: &mut Record,
    ev: EventId,
    verse: u32,
    text: String,
) -> Result<()> {
    let loc = event(s, ev)?;
    if verse == 0 {
        let said = "verses are numbered from 1";
        return Err(at_note(refused(Refused::Syllable, said), s, &loc, ev));
    }
    if unwritable(&text) {
        let r = unwritable_refusal(&text, Refused::Syllable);
        return Err(at_note(r, s, &loc, ev));
    }
    if text.is_empty() {
        if s.notes[ev].lyrics.contains_key(&verse) {
            rec.touch(s, loc.part, loc.bar)?;
            s.notes[ev].lyrics.remove(&verse);
        }
        return Ok(());
    }
    let why = if s.notes[ev].grace.is_some() {
        Some("a grace note sings nothing")
    } else if !matches!(s.notes[ev].kind, Kind::Pitches(_)) {
        Some("a rest sings nothing")
    } else if only_tied(s, ev) {
        Some("a tied note sings nothing")
    } else {
        None
    };
    if let Some(why) = why {
        let said = format!("{} cannot sing '{text}': {why}", note_words(s, &loc));
        return Err(at_note(refused(Refused::Syllable, said), s, &loc, ev));
    }
    // (`ser_`: the syllable `ser` with its extender, as `fmn/place.rs` and a replaced voice read
    // a token)
    let typed = text.clone();
    let mut text = text;
    let extend = text.len() > 1 && text.ends_with('_');
    if extend {
        text.pop();
    }
    let token = lyric_token(&text).ok();
    let says = token.as_deref().map(lyric_text);
    if says != Some((text.clone(), false)) {
        let said = format!("'{typed}' cannot be said as a syllable in .fmn");
        return Err(at_note(refused(Refused::Syllable, said), s, &loc, ev));
    }
    rec.touch(s, loc.part, loc.bar)?;
    if let Some(syl) = s.notes[ev].lyrics.get_mut(&verse) {
        syl.text = text;
        syl.extend |= extend;
        return Ok(());
    }
    // a syllable held over the notes after it holds over none now that this one sings
    if let Some((at, prev, between)) = syllable_before(s, &loc, verse) {
        if !between && s.notes[prev].lyrics.get(&verse).is_some_and(|l| l.extend) {
            rec.touch(s, at.part, at.bar)?;
            if let Some(syl) = s.notes[prev].lyrics.get_mut(&verse) {
                syl.extend = false;
            }
        }
    }
    let lang = verse_lang(s, &loc, verse);
    s.notes[ev].lyrics.insert(
        verse,
        Syllable {
            text,
            continues: false,
            extend,
            lang,
        },
    );
    Ok(())
}

/// A syllable joined to the verse's next (a hyphen), held over the notes after it (a line), or
/// neither.
pub(super) fn join_syllable(
    s: &mut Score,
    rec: &mut Record,
    ev: EventId,
    verse: u32,
    continues: bool,
    extends: bool,
) -> Result<()> {
    let loc = event(s, ev)?;
    if !s.notes[ev].lyrics.contains_key(&verse) {
        let said = format!("{} has no syllable in verse {verse}", note_words(s, &loc));
        return Err(at_note(refused(Refused::Syllable, said), s, &loc, ev));
    }
    if continues && extends {
        let said = format!(
            "{}'s syllable cannot both go on with a hyphen and be held by a line: a held syllable ends its word",
            note_words(s, &loc)
        );
        return Err(at_note(refused(Refused::Syllable, said), s, &loc, ev));
    }
    if extends {
        let next = sung_from(s, &loc, true).into_iter().next();
        if next.is_none_or(|(_, n)| s.notes[n].lyrics.contains_key(&verse)) {
            let said = format!(
                "{}'s syllable has no note after it, with no syllable of its own, to be held over",
                note_words(s, &loc)
            );
            return Err(at_note(refused(Refused::Syllable, said), s, &loc, ev));
        }
    }
    rec.touch(s, loc.part, loc.bar)?;
    if let Some(syl) = s.notes[ev].lyrics.get_mut(&verse) {
        syl.continues = continues;
        syl.extend = extends;
    }
    Ok(())
}

/// Whether two marks are the same (the model's marks have no `==`).
fn same_kind(a: &DirKind, b: &DirKind) -> bool {
    format!("{a:?}") == format!("{b:?}")
}

/// A bar's mark as `.fmn` says it, read back as the same mark: or the refusal.
fn sayable(kind: &DirKind) -> Result<()> {
    let probe = DirEv {
        kind: kind.clone(),
        at: Q::ZERO,
        id: MarkId(0),
    };
    let back = dir_token(&probe)
        .ok()
        .and_then(|t| parsed(&format!("{t} c4/4")));
    let ok = back.is_some_and(|(_, items)| match items.first() {
        Some(Item::Dir(d)) => same_kind(&d.kind, kind),
        _ => false,
    });
    if !ok {
        let said = format!("{kind:?} cannot be said as a mark in .fmn");
        return Err(refused(Refused::Direction, said));
    }
    Ok(())
}

/// A mark's words set: words, a rehearsal mark, a chord symbol, a dynamic, a tempo mark's words.
pub(super) fn set_words(s: &mut Score, rec: &mut Record, dir: MarkId, text: String) -> Result<()> {
    let loc = mark(s, dir)?;
    let Some(Item::Dir(d)) = item(s, &loc) else {
        return Err(not_there("mark"));
    };
    let kind = match &d.kind {
        DirKind::Words { above, dashes, .. } => {
            check_text(&text)?;
            DirKind::Words {
                text: text.clone(),
                above: *above,
                dashes: *dashes,
            }
        }
        DirKind::Rehearsal(_) => DirKind::Rehearsal(text.clone()),
        DirKind::Harmony(_) => DirKind::Harmony(text.clone()),
        DirKind::Dynamic(_) => DirKind::Dynamic(text.clone()),
        DirKind::Tempo(_, bpm) => DirKind::Tempo(text.clone(), *bpm),
        _ => {
            let said = format!("the mark {} has no words to set", dir.0);
            let r = refused(Refused::Direction, said);
            return Err(r.bar(number(s, loc.bar)).voice(loc.voice(s)));
        }
    };
    if unwritable(&text) {
        let r = unwritable_refusal(&text, Refused::Direction);
        return Err(r.bar(number(s, loc.bar)).voice(loc.voice(s)));
    }
    if !matches!(kind, DirKind::Words { .. }) && text.contains('"') {
        let said = format!("{text:?} cannot be said as a mark's words: they hold no quote");
        return Err(refused(Refused::Direction, said));
    }
    sayable(&kind).map_err(|r| r.bar(number(s, loc.bar)).voice(loc.voice(s)))?;
    rec.touch(s, loc.part, loc.bar)?;
    // (a dynamic's loudness stays with it; where it is the new dynamic's own, derived)
    if let DirKind::Dynamic(name) = &kind {
        if s.loudness.get(&dir).copied() == Loudness::of_dynamic(name) {
            s.loudness.remove(&dir);
        }
    }
    if let Item::Dir(d) = item_mut(s, &loc)? {
        d.kind = kind;
    }
    Ok(())
}

/// A bar's mark put at a place. Marks that are the ends of spans (a hairpin's, a line of
/// dashes', an ottava line's) are made by [`super::Op::AddSpan`].
pub(super) fn add_direction(
    s: &mut Score,
    rec: &mut Record,
    at: Place,
    dir: DirKind,
) -> Result<()> {
    let span_end = matches!(
        dir,
        DirKind::Wedge(..)
            | DirKind::DashesStop
            | DirKind::Words { dashes: true, .. }
            | DirKind::Octave(_)
            | DirKind::OctaveVoice(_)
    );
    if span_end {
        let said = "a hairpin's, a line of dashes' or an ottava line's mark is made with its span (AddSpan)";
        return Err(refused(Refused::Direction, said));
    }
    check_mark_texts(&dir)?;
    if let DirKind::Words { text, .. } = &dir {
        check_text(text)?;
    }
    sayable(&dir)?;
    let before = s.clone();
    let loc = resolve(s, &at, false)?;
    if let Err(e) = rec.touch(s, loc.part, loc.bar) {
        *s = before;
        return Err(e);
    }
    let id = s.new_mark_id();
    let mark = Item::Dir(DirEv {
        kind: dir,
        at: Q::ZERO,
        id,
    });
    insert_at(s, &loc, loc.index, mark)?;
    rec.mark = Some(id);
    Ok(())
}

/// A bar's mark taken away (not the end of a span: that goes with its span).
pub(super) fn remove_direction(s: &mut Score, rec: &mut Record, dir: MarkId) -> Result<()> {
    let loc = mark(s, dir)?;
    if let Some(sp) = s.spans.on_mark(dir) {
        let said = format!(
            "the mark {} is an end of span {}: take the span away instead",
            dir.0, sp.0
        );
        let r = refused(Refused::Direction, said);
        return Err(r.bar(number(s, loc.bar)).voice(loc.voice(s)));
    }
    rec.touch(s, loc.part, loc.bar)?;
    remove_at(s, &loc)?;
    drop_if_empty(s, loc.part, loc.bar, loc.line);
    super::find::forget_mark(s, dir);
    Ok(())
}
