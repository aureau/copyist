//! What the foreign reader still gives as a given hint and `.fmn` now says, moved into the said
//! layer as a file is read (`read::read_reporting`).
//!
//! A thin passage, for one wave: `foreign.rs` sets these hints until it says the syntax itself;
//! then each step here goes, and so does the writer's reading of the hint (kept meanwhile for
//! `foreign.rs`'s own tests, which read without this). Each step leaves the file's bytes as
//! they were: the writer writes the said form exactly as it wrote the hint.

use crate::model::*;

/// The score's content hints that `.fmn` can say, said.
pub(super) fn lift(score: &mut Score) {
    syllables(score);
    middle_barlines(score);
    hidden_rests(score);
    brackets(score);
    fretboards(score);
    endings(score);
    tidy(score);
}

/// Where each said note is: (part, bar), by its id.
fn places(score: &Score) -> std::collections::BTreeMap<EventId, (usize, usize)> {
    let mut at = std::collections::BTreeMap::new();
    for (pi, p) in score.parts.iter().enumerate() {
        for (bi, m) in p.measures.iter().enumerate() {
            for items in m.voices.values() {
                for it in items {
                    if let Item::Note(n) = it {
                        at.insert(*n, (pi, bi));
                    }
                }
            }
        }
    }
    at
}

/// What a rest not printed whose marks `.fmn` does not say closes its measure with.
pub(crate) const HIDDEN_REST_UNSAID: &str = "rest not printed whose marks are not said";

/// A rest not printed that carries a mark (`Given::rest_hidden`): `-hidden`, first of its marks.
/// One whose marks are none that `.fmn` says closes its measure.
fn hidden_rests(score: &mut Score) {
    let at = places(score);
    let ids: Vec<EventId> = score
        .given
        .iter()
        .filter(|(_, g)| g.rest_hidden)
        .map(|(n, _)| *n)
        .collect();
    for n in ids {
        let Some(&(pi, bi)) = at.get(&n) else {
            continue;
        };
        if score.closed(pi, bi).is_some() {
            continue;
        }
        let ev = &score.notes[n];
        let slurred = !score.spans.on_note(n).is_empty()
            && score.spans.on_note(n).iter().any(|id| {
                score
                    .spans
                    .get(*id)
                    .is_some_and(|s| s.kind == SpanKind::Slur)
            });
        let rest = matches!(ev.kind, Kind::Rest | Kind::BarRest);
        if !rest || !(crate::fmn::parse::hidden_carries(ev) || slurred) {
            let why = Closed {
                why: Why::Gap,
                what: HIDDEN_REST_UNSAID.to_owned(),
                at: Some((ev.onset, 1)),
            };
            score.close(pi, bi, why);
            continue;
        }
        score.notes[n].articulations.insert(0, "hidden".to_owned());
        if let Some(g) = score.given.get_mut(&n) {
            g.rest_hidden = false;
        }
    }
}

/// A line of dashes drawn as a bracket (`MarkGiven::bracket`): said, `--:solid:down` on its
/// words and `\--:down` at its end (`Score::brackets`). One on any other mark, or with no
/// end, stays a hint.
fn brackets(score: &mut Score) {
    let mut dashes = std::collections::BTreeSet::new();
    for p in &score.parts {
        for m in &p.measures {
            for items in m.voices.values() {
                for it in items {
                    if let Item::Dir(d) = it {
                        if matches!(
                            d.kind,
                            DirKind::Words { dashes: true, .. } | DirKind::DashesStop
                        ) {
                            dashes.insert(d.id);
                        }
                    }
                }
            }
        }
    }
    for (id, g) in score.given_marks.iter_mut() {
        if !dashes.contains(id) {
            continue;
        }
        // (one with no end, which MusicXML requires, stays the file's)
        match g.bracket {
            Some(b) if crate::fmn::parse::bracket_said(&b).is_some() => {
                score.brackets.insert(*id, b);
                g.bracket = None;
            }
            _ => {}
        }
    }
    score.given_marks.retain(|_, g| *g != MarkGiven::default());
}

/// A chord symbol's fretboard diagram (`MarkGiven::frame`): said, `\frame:6x5:3,2,0,0,0,3`
/// after it (`Score::fretboards`), where `.fmn` says it (its strings in order, from the lowest).
fn fretboards(score: &mut Score) {
    for (id, g) in score.given_marks.iter_mut() {
        if g.frame
            .as_ref()
            .is_some_and(|f| crate::fmn::parse::fretboard_said(f).is_some())
        {
            let f = g.frame.take().expect("a frame");
            score.fretboards.insert(*id, f);
        }
    }
    score.given_marks.retain(|_, g| *g != MarkGiven::default());
}

/// How an ending is drawn (`MeasureGiven::ending_*`): said on the bar (`ending 1 "1.-3."
/// hidden open again over=V`), where every part that draws its bracket there draws it alike.
/// `ending_again` stays a hint too: `sound.rs` reads it.
fn endings(score: &mut Score) {
    let parts = score.parts.len();
    let bars = score.bars.len();
    let hint = |score: &Score, pi: usize, bi: usize| -> MeasureGiven {
        score.parts[pi]
            .measures
            .get(bi)
            .and_then(|m| m.given.as_deref())
            .cloned()
            .unwrap_or_default()
    };
    // (drawn anew: as the writer has it, before what it decides)
    for bi in 0..bars {
        if score.bars[bi].ending.is_some() && hint(score, 0, bi).ending_again {
            score.bars[bi].ending_again = true;
        }
    }
    for bi in 0..bars {
        let Some(here) = score.bars[bi].ending.clone() else {
            continue;
        };
        if (0..parts).any(|pi| score.closed(pi, bi).is_some()) {
            continue;
        }
        let again = |b: usize| score.bars.get(b).is_some_and(|f| f.ending_again);
        let starts = bi == 0 || score.bars[bi - 1].ending.as_ref() != Some(&here) || again(bi);
        let ends = score
            .bars
            .get(bi + 1)
            .is_none_or(|n| n.ending.as_ref() != Some(&here))
            || again(bi + 1);
        let gs: Vec<MeasureGiven> = (0..parts).map(|pi| hint(score, pi, bi)).collect();
        let drawn: Vec<usize> = (0..parts).filter(|pi| !gs[*pi].ending_none).collect();
        let marks = starts || ends;
        // the parts drawn over
        let over = if !marks || drawn.len() == parts {
            Some(None)
        } else if drawn.is_empty() {
            // (drawn over no part: an ending left open, the file's)
            None
        } else {
            let ids = drawn.iter().map(|pi| score.parts[*pi].id.clone()).collect();
            Some(Some(ids))
        };
        let Some(over) = over else {
            continue;
        };
        // what every part drawing it draws alike
        let alike = |f: &dyn Fn(&MeasureGiven) -> String| {
            drawn.windows(2).all(|w| f(&gs[w[0]]) == f(&gs[w[1]]))
        };
        let text = alike(&|g| format!("{:?}", g.ending_text));
        let hidden = alike(&|g| format!("{:?}", g.ending_hidden));
        let hook = alike(&|g| format!("{:?}", g.ending_hook));
        let first = drawn.first().map(|pi| gs[*pi].clone()).unwrap_or_default();
        let f = &mut score.bars[bi];
        f.ending_over = over;
        // (where a part draws it)
        let drawing = !drawn.is_empty();
        if text && starts && drawing {
            f.ending_text = first.ending_text.clone();
        }
        if hidden && marks && drawing {
            f.ending_hidden = first.ending_hidden;
        }
        if hook && ends && drawing {
            f.ending_hook = first.ending_hook;
        }
        for pi in 0..parts {
            let Some(g) = score.parts[pi].measures[bi].given.as_deref_mut() else {
                continue;
            };
            g.ending_none = false;
            if text {
                g.ending_text = None;
            }
            if hidden {
                g.ending_hidden = false;
            }
            if hook {
                g.ending_hook = None;
            }
        }
    }
}

/// A measure's hints that are all said now gone.
fn tidy(score: &mut Score) {
    score.given.retain(|_, g| *g != Given::default());
    for p in &mut score.parts {
        for m in &mut p.measures {
            if m.given.as_deref() == Some(&MeasureGiven::default()) {
                m.given = None;
            }
        }
    }
}

/// What a barline inside the bar that `.fmn` cannot place closes its measure with.
pub(crate) const MIDDLE_BARLINE_UNPLACED: &str = "barline inside the bar where no note ends";

/// A barline drawn inside the bar (`MeasureGiven::middle_barlines`): a `\barline:STYLE` in the
/// line of its staff's first voice where a note ends at it, after that note, which is where the
/// writer wrote the hint. One where no said line's note ends at it closes its measure.
fn middle_barlines(score: &mut Score) {
    for pi in 0..score.parts.len() {
        for bi in 0..score.parts[pi].measures.len() {
            let m = &score.parts[pi].measures[bi];
            let Some(g) = m.given.as_deref() else {
                continue;
            };
            if g.middle_barlines.is_empty() || m.closed.is_some() {
                continue;
            }
            let wanted = g.middle_barlines.clone();
            // where each goes: (the said line, the index after its note)
            let mut places: Vec<((u8, u8), usize, &'static str)> = Vec::new();
            let mut unplaced = None;
            for (q, staff, style) in &wanted {
                let found = place_of(score, pi, bi, *q, *staff, &places);
                match found {
                    Some((vk, at)) => places.push((vk, at, style)),
                    None => {
                        unplaced = Some((*q, *staff));
                        break;
                    }
                }
            }
            if let Some(at) = unplaced {
                let what = MIDDLE_BARLINE_UNPLACED.to_owned();
                let why = Closed {
                    why: Why::Gap,
                    what,
                    at: Some(at),
                };
                score.close(pi, bi, why);
                continue;
            }
            // (each put in, the later places in a line first, so an index stays right)
            places.sort_by_key(|p| std::cmp::Reverse((p.0, p.1)));
            for (vk, at, style) in places {
                let pos = q_at(score, pi, bi, vk, at);
                let id = score.new_mark_id();
                let line = score.parts[pi].measures[bi]
                    .voices
                    .get_mut(&vk)
                    .expect("found");
                line.insert(
                    at,
                    Item::Dir(DirEv {
                        kind: DirKind::Barline(style),
                        at: pos,
                        id,
                    }),
                );
            }
            if let Some(g) = score.parts[pi].measures[bi].given.as_deref_mut() {
                g.middle_barlines.clear();
            }
        }
    }
}

/// Where the writer wrote a barline inside the bar at `q` on `staff`: after the first note of
/// the staff's lines (by voice, as placed) that ends there and is no grace note. `None` where
/// that is no said line's, or no note ends there; one already taken is passed over.
fn place_of(
    score: &Score,
    pi: usize,
    bi: usize,
    q: crate::Q,
    staff: u8,
    taken: &[((u8, u8), usize, &'static str)],
) -> Option<((u8, u8), usize)> {
    let p = &score.parts[pi];
    for (vk, items) in p.voices_placed(bi) {
        if vk.1 != staff {
            continue;
        }
        let mut pos = crate::Q::ZERO;
        for (k, it) in items.iter().enumerate() {
            let Item::Note(n) = it else {
                continue;
            };
            let ev = &score.notes[*n];
            pos = pos + ev.dur;
            if pos == q && ev.grace.is_none() {
                let key = (vk.1, vk.2);
                if taken.iter().any(|t| t.0 == key && t.1 == k + 1) {
                    continue;
                }
                let said = p.measures[bi].voices.contains_key(&key);
                return said.then_some((key, k + 1));
            }
        }
    }
    None
}

/// Where in its bar a line's item `at` stands (the notes before it).
fn q_at(score: &Score, pi: usize, bi: usize, vk: (u8, u8), at: usize) -> crate::Q {
    let line = &score.parts[pi].measures[bi].voices[&vk];
    line[..at]
        .iter()
        .filter_map(|i| match i {
            Item::Note(n) => Some(score.notes[*n].dur),
            Item::Dir(_) => None,
        })
        .fold(crate::Q::ZERO, |a, d| a + d)
}

/// A syllable's apostrophes drawn curly and the blanks after its text: its text's own
/// characters (`s\’io`, `la\u{A0}`).
fn syllables(score: &mut Score) {
    for (&n, g) in score.given.iter_mut() {
        let Some(ev) = score.notes.get_mut(n) else {
            continue;
        };
        // (each verse's in one pass: `k` counts the apostrophes of the text as read)
        let apostrophes = std::mem::take(&mut g.apostrophes);
        for (verse, l) in ev.lyrics.iter_mut() {
            let mine: Vec<&(u32, u32, Apostrophe)> =
                apostrophes.iter().filter(|a| a.0 == *verse).collect();
            if mine.is_empty() {
                continue;
            }
            let mut seen = 0u32;
            l.text = l
                .text
                .chars()
                .map(|c| {
                    if c != '\'' {
                        return c;
                    }
                    seen += 1;
                    match mine.iter().find(|a| a.1 == seen - 1) {
                        Some(a) => a.2.glyph(),
                        None => c,
                    }
                })
                .collect();
        }
        for (verse, blanks) in std::mem::take(&mut g.blanks) {
            if let Some(l) = ev.lyrics.get_mut(&verse) {
                l.text.extend(blanks.iter().map(|b| b.glyph()));
            }
        }
    }
}
