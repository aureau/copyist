//! What is worked out from what a score says: the accidentals shown, the beams, the stems, and
//! the numbers MusicXML tells spans apart by.

use crate::all::*;
use anyhow::{anyhow, Result};
use std::collections::BTreeMap;

/// The numbers MusicXML tells apart a part's slurs, hairpins, lines of dashes, ottava lines
/// and glissandos by. A reading program pairs each kind's starts and stops by number, some as
/// they come in the file and some by time, and the two orders differ wherever a part has more
/// than one voice: a voice's whole bar is written before the next voice's. So two of a kind
/// take the same number only where both orders agree that one is over before the other starts.
pub(crate) fn number_spans(doc: &mut Score) -> Result<()> {
    // where each note and each mark is written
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

/// A number for each of `spans` (where each starts and ends), all of one kind: the lowest (1 to
/// 16) that no span of its part has which is not over, both in time and as written, before this
/// one starts or the other way round.
pub(crate) fn numbers_for(
    doc: &Score,
    spans: &[(Written, Written)],
    what: &str,
) -> Result<Vec<u8>> {
    // a mark's moment (bar, time in it) and its place as written (bar, voice, item)
    type Place = ((usize, Q), (usize, usize, usize));
    let place = |id: &Written| -> Place {
        let vi = voices_placed(&doc.parts, id.0)
            .position(|(k, _)| k == id.1)
            .unwrap_or(0);
        let at = match voice_placed(&doc.parts, id.0, &id.1).and_then(|v| v.get(id.2)) {
            Some(Item::Dir(d)) => d.at,
            Some(Item::Note(n)) => doc.notes[*n].onset,
            None => Q::ZERO,
        };
        ((id.0, at), (id.0, vi, id.2))
    };
    let placed: Vec<(Place, Place)> = spans.iter().map(|(a, z)| (place(a), place(z))).collect();
    let no_later = |a: (usize, Q), b: (usize, Q)| a.0 < b.0 || a.0 == b.0 && a.1.le(b.1);
    // `a` is over before `b` starts, by time and as written (on one note an end is written
    // before a start)
    let before = |a: &(Place, Place), b: &(Place, Place)| {
        no_later(a.1 .0, b.0 .0)
            && a.1 .1 <= b.0 .1
            && a.1 .1 < b.1 .1
            && a.0 .1 < b.0 .1.min(b.1 .1)
    };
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
            anyhow!(
                "bar {}: more than 16 {what} open at once",
                doc.bars[placed[i].0 .0 .0].number
            )
        })?;
        numbers[i] = k;
        others.push(i);
    }
    Ok(numbers)
}

/// The alteration the key gives a step.
pub(crate) fn key_alter(fifths: i8, step: char) -> i8 {
    const SHARPS: [char; 7] = ['F', 'C', 'G', 'D', 'A', 'E', 'B'];
    if fifths > 0 {
        if SHARPS[..fifths as usize].contains(&step) {
            return 1;
        }
    } else if fifths < 0 {
        let flats: Vec<char> = SHARPS.iter().rev().copied().collect();
        if flats[..(-fifths) as usize].contains(&step) {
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
            let ev = &mut doc.notes[n];
            while let Some((_, f)) = changes.next_if(|c| c.0.le(ev.onset)) {
                fifths = f;
                state.clear();
            }
            let Kind::Pitches(ps) = &ev.kind else {
                continue;
            };
            let der = &mut doc.derived[n];
            if der.unpitched {
                continue;
            }
            let mut accs = Vec::new();
            let mut sets = Vec::new();
            for p in ps {
                // the line or space it is printed on: as written (under an ottava line, not
                // where it sounds)
                let line = (p.step, p.octave);
                let now = state
                    .get(&line)
                    .copied()
                    .unwrap_or_else(|| key_alter(fifths, p.step));
                let tied_over = doc.spans.tied_into(n, p.key(), TIED);
                let show = if tied_over {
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
