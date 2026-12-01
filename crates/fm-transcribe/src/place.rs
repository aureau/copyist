use super::*;
use anyhow::{anyhow, bail, Result};
use std::collections::BTreeMap;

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

/// What a bar inherits from the bars before it, and hands on to the next: the times and keys
/// in force, and everything open across the bar line (ties waiting for their notes, slurs,
/// hairpins, lines of dashes, trill lines, glissandos and ottava lines not yet ended, each
/// verse's last syllable, the staves under a percussion clef).
#[derive(Clone)]
pub(crate) struct Carry {
    pub(crate) time: Held<Time>,
    pub(crate) key: Held<i8>,
    pub(crate) ties: BTreeMap<VoiceKey, Tied>,
    pub(crate) held_ties: Vec<HeldTie>,
    pub(crate) grace_ties: BTreeMap<VoiceKey, Vec<(usize, PitchKey)>>,
    pub(crate) slurs: Slurs,
    pub(crate) wedges: Hairpins,
    pub(crate) dashes: Dashes,
    pub(crate) dash_nums: BTreeMap<String, Vec<u8>>,
    pub(crate) verse_langs: BTreeMap<(String, u32), String>,
    pub(crate) lyric_state: LyricState,
    pub(crate) glisses: BTreeMap<VoiceKey, i64>,
    /// The note the last glissando of each voice starts on, as the spans pair them.
    pub(crate) gliss_from: BTreeMap<VoiceKey, usize>,
    /// The trills' wavy lines open, per voice: the note each started on, and its bar's number.
    pub(crate) trills: BTreeMap<VoiceKey, (usize, i64)>,
    /// The ottava lines open as the spans pair them: a voice's own, and a staff's.
    pub(crate) octave_own: BTreeMap<VoiceKey, MarkId>,
    pub(crate) octave_staff: BTreeMap<(String, u8), MarkId>,
    pub(crate) octaves: BTreeMap<(String, u8), (i8, i64)>,
    pub(crate) voice_octaves: BTreeMap<VoiceKey, (i8, i64)>,
    pub(crate) percussion: BTreeMap<(String, u8), bool>,
}

/// Where the placing of a score's bars stands after some of them: what the next bar inherits,
/// and what the bars so far have left to be said once all are placed. `check_and_place` goes
/// bar by bar with it, and can stop after a bar and go on (`Checker`) from a copy.
#[derive(Clone)]
pub(crate) struct PlaceState {
    pub(crate) carry: Carry,
    /// The ties out of grace notes that found no note to land on: (the grace note, its pitch).
    pub(crate) loose_grace_ties: Vec<(usize, PitchKey)>,
}

impl PlaceState {
    pub(crate) fn new(doc: &Score) -> Result<PlaceState> {
        let time = Held::new(
            doc.time
                .ok_or_else(|| anyhow!("no time signature (`time 2/4` before the first bar)"))?,
            &doc.own_times,
        );
        let key = Held::new(doc.key.0, &fifths_of(&doc.own_keys));
        // pending ties per voice: pitches tied out of the last note
        let ties: BTreeMap<VoiceKey, Tied> = BTreeMap::new();
        // the ties held over the notes that follow (`~~`), each waiting for its pitch
        let held_ties: Vec<HeldTie> = Vec::new();
        // the ties out of grace notes waiting for their note, per voice: (the grace note, its
        // pitch); and those that found none
        let grace_ties: BTreeMap<VoiceKey, Vec<(usize, PitchKey)>> = BTreeMap::new();
        let loose_grace_ties: Vec<(usize, PitchKey)> = Vec::new();
        // the slurs open: per voice how many and its numbers (innermost last), per part the
        // numbers in use
        let slurs = Slurs::default();
        let wedges: Hairpins = BTreeMap::new();
        // the lines of dashes open, per voice: (number, above, from the bar numbered); and per
        // part the numbers in use
        let dashes: Dashes = BTreeMap::new();
        let dash_nums: BTreeMap<String, Vec<u8>> = BTreeMap::new();
        // the language each verse of a part is in, once a lyrics line has said one
        let verse_langs: BTreeMap<(String, u32), String> = BTreeMap::new();
        // lyrics: per (part, staff, voice, verse): the note carrying the last
        // syllable, and whether that syllable continues
        let lyric_state: LyricState = BTreeMap::new();
        // glissandos waiting for their note, per voice (from the bar numbered)
        let glisses: BTreeMap<VoiceKey, i64> = BTreeMap::new();
        // the ottava over each staff: (octaves, from the bar numbered); and over one voice alone
        let octaves: BTreeMap<(String, u8), (i8, i64)> = BTreeMap::new();
        let voice_octaves: BTreeMap<VoiceKey, (i8, i64)> = BTreeMap::new();
        // the staves under a percussion clef
        let mut percussion: BTreeMap<(String, u8), bool> = BTreeMap::new();
        for p in doc.parts.iter().filter(|p| p.drums) {
            percussion.insert((p.id.clone(), 1), true);
        }
        for (p, st, clef) in &doc.clefs {
            percussion.insert((p.clone(), *st), clef.sign == "percussion");
        }
        let carry = Carry {
            time,
            key,
            ties,
            held_ties,
            grace_ties,
            slurs,
            wedges,
            dashes,
            dash_nums,
            verse_langs,
            lyric_state,
            glisses,
            gliss_from: BTreeMap::new(),
            trills: BTreeMap::new(),
            octave_own: BTreeMap::new(),
            octave_staff: BTreeMap::new(),
            octaves,
            voice_octaves,
            percussion,
        };
        Ok(PlaceState {
            carry,
            loose_grace_ties,
        })
    }
}

pub(crate) fn check_and_place(doc: &mut Score, warnings: &mut Vec<String>) -> Result<()> {
    let mut st = PlaceState::new(doc)?;
    let last = doc.bars.len() - 1;
    place_bars(doc, &mut st, 0..doc.bars.len(), last)?;
    finish_place(doc, st, warnings)
}

/// The bars `range` of the document checked and placed, in order, given the state before them.
/// `last`: the number of the document's last bar (for what is said of a short one).
pub(crate) fn place_bars(
    doc: &mut Score,
    st: &mut PlaceState,
    range: std::ops::Range<usize>,
    last: usize,
) -> Result<()> {
    let PlaceState {
        carry,
        loose_grace_ties,
    } = st;
    let Carry {
        time,
        key,
        ties,
        held_ties,
        grace_ties,
        slurs,
        wedges,
        dashes,
        dash_nums,
        verse_langs,
        lyric_state,
        glisses,
        gliss_from,
        trills,
        octave_own,
        octave_staff,
        octaves,
        voice_octaves,
        percussion,
    } = carry;
    doc.derived.resize_with(doc.notes.len(), Derived::default);
    for bi in range {
        time.take(doc.bars[bi].time.as_ref(), &doc.bars[bi].own_times);
        key.take(
            doc.bars[bi].key.as_ref().map(|k| &k.0),
            &fifths_of(&doc.bars[bi].own_keys),
        );
        let number = doc.bars[bi].number;
        let pickup = doc.bars[bi].pickup;
        // a short bar and a free one are checked alike: their voices agree with each other
        let short = doc.bars[bi].short || doc.bars[bi].free;
        let mut lengths: Vec<(VoiceKey, Q)> = Vec::new();
        // the voices that rest the whole bar (R), by their rest
        let mut resting: Vec<(VoiceKey, usize)> = Vec::new();
        let keys: Vec<VoiceKey> = doc.bars[bi].voices.keys().cloned().collect();
        for vk in &keys {
            let bar_len = time.of(&vk.0, vk.1).length();
            let items = doc.bars[bi].voices.get_mut(vk).unwrap();
            let rests: Vec<usize> = items
                .iter()
                .filter_map(|it| match it {
                    Item::Note(n) => Some(*n),
                    Item::Dir(_) => None,
                })
                .collect();
            if let [n] = rests[..] {
                if doc.notes[n].kind == Kind::BarRest {
                    resting.push((vk.clone(), n));
                }
            }
            let mut pos = Q::ZERO;
            let mut pending_dirs: Vec<usize> = Vec::new();
            for (ii, item) in items.iter_mut().enumerate() {
                match item {
                    Item::Dir(d) => {
                        d.at = pos;
                        pending_dirs.push(ii);
                    }
                    Item::Note(n) => {
                        let ev = &mut doc.notes[*n];
                        ev.onset = pos;
                        if ev.grace.is_some() {
                            ev.dur = Q::ZERO;
                            continue;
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
                        ev.dur = d;
                        pos = pos.add(d);
                    }
                }
            }
            let _ = pending_dirs;
            lengths.push((vk.clone(), pos));
        }
        // every voice the same length, and the bar's. In a pickup or a short bar that is the
        // length of the voices with notes: a voice resting the bar rests that long
        // (each under its own time, where a part or a staff has one)
        let rests_bar = |vk: &VoiceKey| resting.iter().any(|r| r.0 == *vk);
        let voice_times: Vec<Time> = lengths.iter().map(|l| *time.of(&l.0 .0, l.0 .1)).collect();
        let as_written = lengths.clone();
        // (and under no time at all, `time none`, every bar is such a bar)
        let odd = |t: Time| pickup || short || t.unmeasured();
        let want_under = |t: Time| -> Q {
            if odd(t) {
                odd_length(&as_written, &voice_times, &rests_bar, t)
            } else {
                t.length()
            }
        };
        let wants: Vec<Q> = voice_times.iter().map(|&t| want_under(t)).collect();
        {
            for (vk, n) in &resting {
                let want = *time.of(&vk.0, vk.1);
                if !odd(want) {
                    continue;
                }
                let want = want_under(want);
                doc.notes[*n].dur = want;
                if let Some(l) = lengths.iter_mut().find(|l| l.0 == *vk) {
                    l.1 = want;
                }
                // (a mark after the rest stands at the rest's new end)
                let mut after = false;
                for item in doc.bars[bi].voices.get_mut(vk).into_iter().flatten() {
                    match item {
                        Item::Note(m) => after |= m == n,
                        Item::Dir(d) if after => d.at = want,
                        Item::Dir(_) => {}
                    }
                }
            }
        }
        for (i, (vk, len)) in lengths.iter().enumerate() {
            let (want, time) = (wants[i], voice_times[i]);
            let bar_len = time.length();
            if *len != want {
                let who = format!("{}.{}/{}", vk.0, vk.1, vk.2);
                if odd(time) {
                    bail!("bar {number}: {who} lasts {len}, other voices {want}");
                }
                bail!(
                    "bar {number} (line {}): {who} lasts {len}, the bar {bar_len} ({}/{}){}",
                    doc.bars[bi].line,
                    time.beats,
                    time.beat_type,
                    if bi == 0 {
                        "; a pickup bar says `bar 0 pickup`"
                    } else if bi == last {
                        "; a short last bar says `short`"
                    } else {
                        ""
                    }
                );
            }
        }
        if pickup && bi != 0 {
            bail!("bar {number}: only the first bar is a pickup");
        }
        // every staff of every part has something: a missing staff rests
        let parts: Vec<Part> = doc.parts.clone();
        for p in &parts {
            for st in 1..=p.staves {
                let has = doc.bars[bi].voices.keys().any(|k| k.0 == p.id && k.1 == st);
                if !has {
                    let odd = odd(*time.of(&p.id, st));
                    let want = want_under(*time.of(&p.id, st));
                    let idx = doc.notes.len();
                    doc.notes.push(NoteEv {
                        kind: if odd { Kind::Rest } else { Kind::BarRest },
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
                        dur: want,
                        onset: Q::ZERO,
                        manual_beam: None,
                        line: doc.bars[bi].line,
                    });
                    doc.derived.push(Derived::default());
                    if odd {
                        // a short bar's rest is a note value when one fits
                        // its length, else the time passes unwritten
                        match spell(want) {
                            Some((b, d)) => {
                                doc.notes[idx].base = b;
                                doc.notes[idx].dots = d;
                            }
                            None => doc.notes[idx].kind = Kind::Space,
                        }
                    }
                    doc.bars[bi]
                        .voices
                        .insert((p.id.clone(), st, 1), vec![Item::Note(idx)]);
                }
            }
        }
        place_octaves(doc, bi, octaves, voice_octaves)?;
        place_unpitched(doc, bi, percussion);
        // ties and slurs, per voice in order
        let keys: Vec<VoiceKey> = doc.bars[bi].voices.keys().cloned().collect();
        for vk in &keys {
            let items = doc.bars[bi].voices[vk].clone();
            // what the voice lasts in the bar: a tie out of its last note ends in the next bar
            let total = lengths.iter().find(|l| l.0 == *vk).map(|l| l.1);
            for item in items.iter() {
                let Item::Note(n) = item else { continue };
                let ev = &mut doc.notes[*n];
                // a trill's wavy line ends (its own voice's, else one another voice of its
                // part opened), and one starts
                if ev.wavy_stop {
                    let other = || trills.keys().find(|k| k.0 == vk.0).cloned();
                    let from = if trills.contains_key(vk) {
                        Some(vk.clone())
                    } else {
                        other()
                    };
                    let Some((from, _)) = from.and_then(|k| trills.remove(&k)) else {
                        bail!(
                            "bar {number}, line {}: a trill's line ends (-trstop) that never began (-trstart)",
                            ev.line
                        );
                    };
                    doc.spans
                        .push(SpanKind::TrillLine, Anchor::Note(from), Anchor::Note(*n));
                }
                if ev.wavy_whole {
                    doc.spans
                        .push(SpanKind::TrillLine, Anchor::Note(*n), Anchor::Note(*n));
                }
                if ev.wavy_start {
                    if let Some((_, b)) = trills.insert(vk.clone(), (*n, number)) {
                        bail!(
                            "bar {number}, line {}: a trill's line starts (-trstart) while the one from bar {b} is open (-trstop ends it)",
                            ev.line
                        );
                    }
                }
                // a glissando lands on the voice's next note
                if ev.grace.is_none() && ev.kind != Kind::Space {
                    if let Some(from_bar) = glisses.remove(vk) {
                        if !matches!(ev.kind, Kind::Pitches(_)) {
                            bail!(
                                "bar {number}, line {}: the glissando from bar {from_bar} ends on a rest",
                                ev.line
                            );
                        }
                        doc.derived[*n].gliss_stop = true;
                    }
                    if ev.gliss_start {
                        glisses.insert(vk.clone(), number);
                    }
                }
                // a grace note's own tie lands on its voice's next note of its pitch, up to
                // the note it leads to; one that finds none there is not written
                if let Kind::Pitches(ps) = &ev.kind {
                    let has = |w: &PitchKey| ps.iter().any(|p| p.key() == *w);
                    let (landed, waiting): (Vec<_>, Vec<_>) = grace_ties
                        .remove(vk)
                        .unwrap_or_default()
                        .into_iter()
                        .partition(|(_, w)| has(w));
                    for (g, w) in &landed {
                        let way = SpanKind::Tie(TieWay::FromGrace);
                        doc.spans
                            .push(way, Anchor::Pitch(*g, *w), Anchor::Pitch(*n, *w));
                    }
                    let grace = ev.grace.is_some();
                    let own: Vec<(usize, PitchKey)> = ps
                        .iter()
                        .filter(|p| p.tie && grace)
                        .map(|p| (*n, p.key()))
                        .collect();
                    if grace {
                        grace_ties.insert(vk.clone(), waiting.into_iter().chain(own).collect());
                    } else {
                        loose_grace_ties.extend(waiting);
                    }
                } else if ev.kind != Kind::Space {
                    loose_grace_ties.extend(grace_ties.remove(vk).unwrap_or_default());
                }
                let ev = &mut doc.notes[*n];
                // a grace note takes no part in the ties of the notes around it, but its
                // slurs count
                let pend = if ev.grace.is_some() {
                    None
                } else {
                    ties.remove(vk)
                };
                let line = ev.line;
                // the note's pitches, if it is one
                let own: Option<Vec<PitchKey>> = match &ev.kind {
                    Kind::Pitches(ps) => Some(ps.iter().map(|p| p.key()).collect()),
                    _ => None,
                };
                match pend {
                    None => {}
                    // time with nothing written: the tie waits
                    Some(tied) if ev.kind == Kind::Space => {
                        ties.insert(vk.clone(), tied);
                    }
                    Some(tied) => {
                        // each pitch lands on this note, or where the voice does not go on
                        // with it, on the note of another voice that starts where the tie ends
                        for w in &tied.pitches {
                            if own.as_ref().is_some_and(|ps| ps.contains(w)) {
                                doc.spans.push(
                                    SpanKind::Tie(TieWay::Next),
                                    Anchor::Pitch(tied.note, *w),
                                    Anchor::Pitch(*n, *w),
                                );
                            } else if !tie_into_another_voice(doc, vk, tied.note, tied.ends, *w) {
                                let from_bar = tied.from_bar;
                                match &own {
                                    Some(ps) => bail!(
                                        "bar {number}, line {line}: the tie from bar {from_bar} wants {} next, and this note is {}",
                                        pitch_name(*w),
                                        ps.iter().map(|p| pitch_name(*p)).collect::<Vec<_>>().join(" ")
                                    ),
                                    None => bail!(
                                        "bar {number}, line {line}: a tie from bar {from_bar} ends on a rest"
                                    ),
                                }
                            }
                        }
                    }
                }
                let ev = &mut doc.notes[*n];
                if let Kind::Pitches(ps) = &ev.kind {
                    let tied = |held: bool| -> Vec<PitchKey> {
                        let ps = ps.iter().filter(|p| p.tie && p.held == held);
                        ps.map(|p| p.key()).collect()
                    };
                    let out = tied(false);
                    let end = ev.onset.add(ev.dur);
                    let ends = if Some(end) == total {
                        (bi + 1, Q::ZERO)
                    } else {
                        (bi, end)
                    };
                    // a tie held over what follows waits for the part's next note of its pitch
                    for pitch in tied(true).into_iter().filter(|_| ev.grace.is_none()) {
                        held_ties.push(HeldTie {
                            from: vk.clone(),
                            note: *n,
                            pitch,
                            from_bar: number,
                            from_bi: bi,
                            ends,
                        });
                    }
                    if !out.is_empty() && ev.grace.is_none() {
                        ties.insert(
                            vk.clone(),
                            Tied {
                                note: *n,
                                pitches: out,
                                from_bar: number,
                                ends,
                            },
                        );
                    }
                }
            }
        }
        pair_slurs(doc, bi, slurs)?;
        let mut pairs: Vec<MarkPair> = Vec::new();
        pair_hairpins(doc, bi, wedges, &mut pairs)?;
        for (from, to) in pairs.drain(..) {
            doc.spans
                .push(SpanKind::Hairpin, Anchor::Mark(from), Anchor::Mark(to));
        }
        pair_dashes(doc, bi, dashes, dash_nums, &mut pairs)?;
        for (from, to) in pairs {
            doc.spans
                .push(SpanKind::Dashes, Anchor::Mark(from), Anchor::Mark(to));
        }
        // a tie whose own voice has no note where it ends (the voice stops, or goes blank)
        // lands in another voice of its part
        let waiting: Vec<VoiceKey> = ties
            .iter()
            .filter(|(_, t)| t.ends.0 == bi)
            .map(|(vk, _)| vk.clone())
            .collect();
        for vk in waiting {
            let mut tied = ties.remove(&vk).expect("listed");
            let (note, ends) = (tied.note, tied.ends);
            tied.pitches
                .retain(|w| !tie_into_another_voice(doc, &vk, note, ends, *w));
            if !tied.pitches.is_empty() {
                ties.insert(vk, tied);
            }
        }
        land_held_ties(doc, bi, held_ties)?;
        place_accidentals(doc, bi, key)?;
        place_beams(doc, bi, time);
        place_stems(doc, bi);
        place_lyrics(doc, bi, lyric_state, verse_langs)?;
        link_lines(doc, bi, gliss_from, octave_own, octave_staff);
    }
    Ok(())
}

/// What is left to say once every bar is placed: what never landed, never ended or never
/// closed, and the spans numbered.
pub(crate) fn finish_place(
    doc: &mut Score,
    st: PlaceState,
    warnings: &mut Vec<String>,
) -> Result<()> {
    let PlaceState {
        carry,
        mut loose_grace_ties,
    } = st;
    let Carry {
        ties,
        held_ties,
        grace_ties,
        slurs,
        wedges,
        dashes,
        glisses,
        trills,
        octaves,
        voice_octaves,
        ..
    } = carry;
    // a grace note's tie that lands on no note is left out (and said): a start with no end is
    // not MusicXML
    loose_grace_ties.extend(grace_ties.into_values().flatten());
    for (n, w) in loose_grace_ties {
        let ev = &mut doc.notes[n];
        if let Kind::Pitches(ps) = &mut ev.kind {
            for p in ps.iter_mut().filter(|p| p.key() == w) {
                p.tie = false;
            }
        }
        warnings.push(format!(
            "line {}: the tie on the grace note {} lands on no note, and is left out",
            ev.line,
            pitch_name(w)
        ));
    }
    if let Some((vk, tied)) = ties.into_iter().next() {
        let (p, b) = (tied.pitches, tied.from_bar);
        bail!(
            "a tie on {} in {}.{}/{} from bar {b} never lands",
            pitch_name(p[0]),
            vk.0,
            vk.1,
            vk.2
        );
    }
    if let Some(h) = held_ties.first() {
        bail!("{}", h.never_lands());
    }
    if let Some(((p, k), (_, b))) = slurs.named.iter().next() {
        bail!("the slur `({k}` in {p} from bar {b} never ends (`){k}`)");
    }
    for (vk, (open, b)) in slurs.open {
        if open > 0 {
            bail!(
                "a slur in {}.{}/{} from bar {b} never ends",
                vk.0,
                vk.1,
                vk.2
            );
        }
    }
    for ((p, s, k), (w, b, _)) in wedges {
        if w.is_some() {
            let nth = if k > 1 { k.to_string() } else { String::new() };
            bail!("a hairpin on {p}.{s} from bar {b} is never closed (\\!{nth})");
        }
    }
    if let Some((vk, (_, _, b, _))) = dashes.into_iter().next() {
        bail!(
            "a line of dashes in {}.{}/{} from bar {b} is never closed (\\--)",
            vk.0,
            vk.1,
            vk.2
        );
    }
    if let Some((vk, b)) = glisses.into_iter().next() {
        bail!(
            "a glissando in {}.{}/{} from bar {b} has no note to land on",
            vk.0,
            vk.1,
            vk.2
        );
    }
    if let Some((vk, (_, b))) = trills.into_iter().next() {
        bail!(
            "a trill's line in {}.{}/{} from bar {b} never ends (-trstop)",
            vk.0,
            vk.1,
            vk.2
        );
    }
    if let Some(((p, s), (_, b))) = octaves.into_iter().find(|(_, (o, _))| *o != 0) {
        bail!("an ottava on {p}.{s} from bar {b} is never closed (\\loco)");
    }
    if let Some(((p, s, v), (_, b))) = voice_octaves.into_iter().find(|(_, (o, _))| *o != 0) {
        bail!("an ottava on {p}.{s}/{v} from bar {b} is never closed (\\loco)");
    }
    number_spans(doc)
}

/// The numbers MusicXML tells apart a part's slurs, hairpins, lines of dashes, ottava lines
/// and glissandos by. A reading program pairs each kind's starts and stops by number, some as
/// they come in the file and some by time, and the two orders differ wherever a part has more
/// than one voice: a voice's whole bar is written before the next voice's. So two of a kind
/// take the same number only where both orders agree that one is over before the other starts.
pub(crate) fn number_spans(doc: &mut Score) -> Result<()> {
    // where each note is written
    let mut note_at: BTreeMap<usize, MarkId> = BTreeMap::new();
    for (bi, bar) in doc.bars.iter().enumerate() {
        for (vk, items) in &bar.voices {
            for (ii, item) in items.iter().enumerate() {
                if let Item::Note(n) = item {
                    note_at.insert(*n, (bi, vk.clone(), ii));
                }
            }
        }
    }
    let place = |a: &Anchor| -> Option<MarkId> {
        match a {
            Anchor::Mark(id) => Some(id.clone()),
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
        let (which, pairs): (Vec<usize>, Vec<MarkPair>) = doc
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

/// A bar's glissandos and ottava lines as spans, given those open as it starts. A glissando
/// runs from its note to the note it lands on. An ottava line is paired as `place_octaves` took
/// it: a voice's own by its line, a staff's by time across its voices' lines.
pub(crate) fn link_lines(
    doc: &mut Score,
    bi: usize,
    gliss_from: &mut BTreeMap<VoiceKey, usize>,
    own: &mut BTreeMap<VoiceKey, MarkId>,
    staff: &mut BTreeMap<(String, u8), MarkId>,
) {
    let mut gliss: Vec<(usize, usize)> = Vec::new();
    let mut lines: Vec<MarkPair> = Vec::new();
    let bar = &doc.bars[bi];
    for (vk, items) in &bar.voices {
        for item in items {
            let Item::Note(n) = item else { continue };
            if doc.derived[*n].gliss_stop {
                gliss.extend(gliss_from.remove(vk).map(|from| (from, *n)));
            }
            if doc.notes[*n].gliss_start {
                gliss_from.insert(vk.clone(), *n);
            }
        }
    }
    // per staff: (when, the mark, whether it opens a line)
    type StaffMarks = Vec<(Q, MarkId, bool)>;
    let mut marks: BTreeMap<(String, u8), StaffMarks> = BTreeMap::new();
    for (vk, items) in &bar.voices {
        for (ii, item) in items.iter().enumerate() {
            let Item::Dir(d) = item else { continue };
            let id = (bi, vk.clone(), ii);
            let of_staff = marks.entry((vk.0.clone(), vk.1)).or_default();
            match d.kind {
                DirKind::OctaveVoice(_) => {
                    own.insert(vk.clone(), id);
                }
                DirKind::OctaveStop(_) => match own.remove(vk) {
                    Some(from) => lines.push((from, id)),
                    None => of_staff.push((d.at, id, false)),
                },
                DirKind::Octave(_) => of_staff.push((d.at, id, true)),
                _ => {}
            }
        }
    }
    for (st, mut marks) in marks {
        marks.sort_by(|a, b| (a.0.n() * b.0.d()).cmp(&(b.0.n() * a.0.d())));
        for (_, id, starts) in marks {
            if starts {
                staff.insert(st.clone(), id);
            } else {
                lines.extend(staff.remove(&st).map(|from| (from, id)));
            }
        }
    }
    for (from, to) in gliss {
        doc.spans
            .push(SpanKind::Glissando, Anchor::Note(from), Anchor::Note(to));
    }
    for (from, to) in lines {
        doc.spans
            .push(SpanKind::Ottava, Anchor::Mark(from), Anchor::Mark(to));
    }
}

/// A number for each of `spans`, all of one kind: the lowest (1 to 16) that no span of its
/// part has which is not over, both in time and as written, before this one starts or the
/// other way round.
pub(crate) fn numbers_for(doc: &Score, spans: &[MarkPair], what: &str) -> Result<Vec<u8>> {
    // a mark's moment (bar, time in it) and its place as written (bar, voice, item)
    type Place = ((usize, Q), (usize, usize, usize));
    let place = |id: &MarkId| -> Place {
        let bar = &doc.bars[id.0];
        let vi = bar.voices.keys().position(|k| *k == id.1).unwrap_or(0);
        let at = match bar.voices.get(&id.1).and_then(|v| v.get(id.2)) {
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
    for (vk, items) in &doc.bars[bi].voices {
        for it in items {
            if let Item::Dir(DirEv {
                kind: DirKind::Clef(c),
                at,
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
    for (vk, items) in &doc.bars[bi].voices {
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

/// The ties that make the note they land on a continuation, not a new note: the plain and the
/// held, not a grace note's.
pub(crate) const TIED: &[TieWay] = &[TieWay::Next, TieWay::Held];

/// A tie out of a voice's note: its pitches, the bar it is from, and where it ends (the bar's
/// index and the place in it where the tied note stops sounding).
#[derive(Debug, Clone)]
pub(crate) struct Tied {
    /// The note it is out of.
    pub(crate) note: usize,
    pub(crate) pitches: Vec<PitchKey>,
    pub(crate) from_bar: i64,
    pub(crate) ends: (usize, Q),
}

/// The slurs open as a bar starts.
#[derive(Clone, Default)]
pub(crate) struct Slurs {
    /// Per voice: how many it has open, and the bar its outermost is from.
    pub(crate) open: BTreeMap<VoiceKey, (i64, i64)>,
    /// Per voice the numbers of its open slurs, innermost last, each with its turn among all
    /// the slurs opened (the reader pairs a part's slurs by number).
    pub(crate) nums: BTreeMap<VoiceKey, Vec<(u8, u64)>>,
    /// Per part the numbers in use.
    pub(crate) used: BTreeMap<String, Vec<u8>>,
    pub(crate) opened: u64,
    /// The note each slur opened started on, by its turn, and the slurs closed: the notes
    /// they start and end on.
    pub(crate) from: BTreeMap<u64, usize>,
    /// The slurs open by name, per part: the note each started on and its bar's number.
    pub(crate) named: BTreeMap<(String, u8), (usize, i64)>,
}

/// A bar's slurs paired and numbered, by time across the part's voices' lines: `)` ends its
/// own voice's innermost open slur, and with none open there (a slur that starts in one voice
/// and ends in another) the one opened last in another voice of its part, its own staff's
/// before the other's. Slurs open at once in a part take numbers of their own. (Every bar whose
/// slurs pair a voice's line at a time, as they were taken before, pairs so too.)
pub(crate) fn pair_slurs(doc: &mut Score, bi: usize, slurs: &mut Slurs) -> Result<()> {
    let number = doc.bars[bi].number;
    // each note with a slur's mark: (when, its voice's place, (voice, note, ends, starts))
    let mut marks = Vec::new();
    for (vi, (vk, items)) in doc.bars[bi].voices.iter().enumerate() {
        for item in items {
            let Item::Note(n) = item else { continue };
            let ev = &doc.notes[*n];
            let named = !ev.named_slur_starts.is_empty() || !ev.named_slur_stops.is_empty();
            if ev.slur_stops + ev.slur_starts > 0 || named {
                let ends = ev.slur_stops as usize + ev.named_slur_stops.len();
                let mark = (vk.clone(), *n, ev.slur_stops, ev.slur_starts, ends);
                marks.push((ev.onset, vi, mark));
            }
        }
    }
    in_order(
        Order::ByTime,
        marks,
        slurs,
        |m, _| m.4 > 0,
        |(vk, n, stops, starts, _), slurs| {
            // a slur ended by its name: the one so named in the part, wherever it began
            for k in doc.notes[n].named_slur_stops.clone() {
                let Some((start, _)) = slurs.named.remove(&(vk.0.clone(), k)) else {
                    bail!(
                        "bar {number}, line {}: the slur `){k}` ends was never begun (`({k}`)",
                        doc.notes[n].line
                    );
                };
                doc.spans
                    .push(SpanKind::Slur, Anchor::Note(start), Anchor::Note(n));
            }
            for _ in 0..stops {
                // its own voice's innermost, else the one opened last in another voice of the
                // part (its staff's first)
                let has = |k: &VoiceKey| slurs.nums.get(k).is_some_and(|v| !v.is_empty());
                let other = || {
                    let others = slurs
                        .nums
                        .iter()
                        .filter(|(k, v)| k.0 == vk.0 && !v.is_empty());
                    others
                        .max_by_key(|(k, v)| (k.1 == vk.1, v.last().map(|s| s.1)))
                        .map(|(k, _)| k.clone())
                };
                let from = if has(&vk) { Some(vk.clone()) } else { other() };
                let Some(from) = from else {
                    bail!(
                        "bar {number}, line {}: a slur ends that never began",
                        doc.notes[n].line
                    );
                };
                let (k, turn) = slurs
                    .nums
                    .get_mut(&from)
                    .and_then(|v| v.pop())
                    .expect("has one");
                if let Some(start) = slurs.from.remove(&turn) {
                    doc.spans
                        .push(SpanKind::Slur, Anchor::Note(start), Anchor::Note(n));
                }
                slurs.open.entry(from.clone()).or_insert((0, number)).0 -= 1;
                slurs
                    .used
                    .entry(vk.0.clone())
                    .or_default()
                    .retain(|&u| u != k);
            }
            let s = slurs.open.entry(vk.clone()).or_insert((0, number));
            if starts > 0 && s.0 == 0 {
                s.1 = number;
            }
            s.0 += starts as i64;
            for _ in 0..starts {
                let used = slurs.used.entry(vk.0.clone()).or_default();
                let k = (1..=16u8)
                    .find(|k| !used.contains(k))
                    .ok_or_else(|| anyhow!("bar {number}: more than 16 slurs open at once"))?;
                used.push(k);
                slurs.opened += 1;
                slurs.from.insert(slurs.opened, n);
                slurs
                    .nums
                    .entry(vk.clone())
                    .or_default()
                    .push((k, slurs.opened));
            }
            for k in doc.notes[n].named_slur_starts.clone() {
                if let Some((_, b)) = slurs.named.insert((vk.0.clone(), k), (n, number)) {
                    bail!(
                        "bar {number}, line {}: a slur `({k}` begins while the one of that name from bar {b} is open",
                        doc.notes[n].line
                    );
                }
            }
            Ok(())
        },
    )
}

/// The hairpins open, by staff and number (1, or `\<2`'s): what kind, from which bar, and
/// the mark that opened it.
pub(crate) type Hairpins = BTreeMap<(String, u8, u8), (Option<&'static str>, i64, Option<MarkId>)>;
/// The lines of dashes open, by the voice that opened each: (number, above, from the bar, the
/// mark that opened it).
pub(crate) type Dashes = BTreeMap<VoiceKey, (u8, bool, i64, MarkId)>;

/// How a bar's marks that open and close something (hairpins, lines of dashes) are taken.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Order {
    /// A voice's line at a time, as written: how they were always taken, and still are where
    /// that pairs them.
    ByLine,
    /// By time, across the voices' lines they are written on. At one moment a voice's own
    /// marks keep the order written, and of several voices' the one that closes something
    /// open goes first.
    ByTime,
}

/// A bar's marks applied in `order`. `marks` is (when, the voice's place among the bar's
/// voices, the mark), a voice after another and each voice's in the order written; `closes`
/// says whether a mark closes something open.
pub(crate) fn in_order<T, S>(
    order: Order,
    mut marks: Vec<(Q, usize, T)>,
    state: &mut S,
    closes: impl Fn(&T, &S) -> bool,
    mut apply: impl FnMut(T, &mut S) -> Result<()>,
) -> Result<()> {
    if order == Order::ByLine {
        return marks.into_iter().try_for_each(|m| apply(m.2, state));
    }
    marks.sort_by(|a, b| (a.0.n() * b.0.d()).cmp(&(b.0.n() * a.0.d())));
    while !marks.is_empty() {
        let now = marks.iter().take_while(|m| m.0 == marks[0].0).count();
        // each voice's first mark at this moment
        let firsts = (0..now).filter(|&i| !marks[..i].iter().any(|m| m.1 == marks[i].1));
        let pick = firsts
            .into_iter()
            .find(|&i| closes(&marks[i].2, state))
            .unwrap_or(0);
        apply(marks.remove(pick).2, state)?;
    }
    Ok(())
}

/// `pair` run a voice's line at a time, as it always was; where that refuses the bar, by time
/// across the voices' lines, and where that refuses it too, the first refusal stands. So what
/// compiled before compiles as it did, and a staff's marks may also be written on whichever of
/// its voices' lines each stands by.
pub(crate) fn by_line_or_by_time<S: Clone>(
    state: &mut S,
    mut pair: impl FnMut(Order, &mut S) -> Result<()>,
) -> Result<()> {
    let mut by_line = state.clone();
    let refused = match pair(Order::ByLine, &mut by_line) {
        Ok(()) => {
            *state = by_line;
            return Ok(());
        }
        Err(e) => e,
    };
    let mut by_time = state.clone();
    pair(Order::ByTime, &mut by_time).map_err(|_| refused)?;
    *state = by_time;
    Ok(())
}

/// The marks of a bar that `pick` chooses, as [`in_order`] takes them.
pub(crate) fn marks_of<T>(
    doc: &Score,
    bi: usize,
    pick: impl Fn(&VoiceKey, usize, &DirEv) -> Option<T>,
) -> Vec<(Q, usize, T)> {
    let mut out = Vec::new();
    for (vi, (vk, items)) in doc.bars[bi].voices.iter().enumerate() {
        for (ii, item) in items.iter().enumerate() {
            if let Item::Dir(d) = item {
                out.extend(pick(vk, ii, d).map(|t| (d.at, vi, t)));
            }
        }
    }
    out
}

/// A bar's hairpins: each opens on its staff where none of its number is open and is closed
/// by the staff's next `\!` of that number, whichever of the staff's voices' lines either is
/// written on ([`by_line_or_by_time`]).
pub(crate) fn pair_hairpins(
    doc: &Score,
    bi: usize,
    wedges: &mut Hairpins,
    pairs: &mut Vec<MarkPair>,
) -> Result<()> {
    let mut state = (std::mem::take(wedges), std::mem::take(pairs));
    let done = by_line_or_by_time(&mut state, |order, state| {
        hairpins_in(order, doc, bi, state)
    });
    (*wedges, *pairs) = state;
    done
}

pub(crate) fn hairpins_in(
    order: Order,
    doc: &Score,
    bi: usize,
    state: &mut (Hairpins, Vec<MarkPair>),
) -> Result<()> {
    let number = doc.bars[bi].number;
    let marks = marks_of(doc, bi, |vk, ii, d| match d.kind {
        DirKind::Wedge(w, k) => Some((vk.0.clone(), vk.1, k, w, (bi, vk.clone(), ii))),
        _ => None,
    });
    let open = |m: &(String, u8, u8, &str, MarkId), state: &(Hairpins, Vec<MarkPair>)| {
        let key = (m.0.clone(), m.1, m.2);
        state.0.get(&key).is_some_and(|e| e.0.is_some())
    };
    in_order(
        order,
        marks,
        state,
        |m, state| m.3 == "stop" && open(m, state),
        |(part, staff, k, w, id), (wedges, pairs)| {
            // (a second hairpin at once on the staff is `\<2`, closed by `\!2`)
            let nth = if k > 1 { k.to_string() } else { String::new() };
            let e = wedges
                .entry((part.clone(), staff, k))
                .or_insert((None, number, None));
            match (w, e.0) {
                ("stop", None) => bail!("bar {number}: \\!{nth} closes no hairpin on {part}.{staff}"),
                ("stop", Some(_)) => {
                    e.0 = None;
                    pairs.extend(e.2.take().map(|from| (from, id)));
                }
                (_, Some(_)) => bail!("bar {number}: a hairpin opens on {part}.{staff} while one from bar {} is open (close it with \\!{nth})", e.1),
                (w, None) => *e = (Some(w), number, Some(id)),
            }
            Ok(())
        },
    )
}

/// A bar's lines of dashes, in time order: each opens in its voice (one at a time there) and
/// is numbered apart from the others open in the part at that time; `\--` closes its own
/// voice's line, or where that has none open, one another voice of its staff opened. (Every bar
/// whose lines pair a voice's line at a time, as they were taken before, pairs so too.)
pub(crate) fn pair_dashes(
    doc: &mut Score,
    bi: usize,
    dashes: &mut Dashes,
    dash_nums: &mut BTreeMap<String, Vec<u8>>,
    pairs: &mut Vec<MarkPair>,
) -> Result<()> {
    let mut state = (std::mem::take(dashes), std::mem::take(dash_nums));
    let number = doc.bars[bi].number;
    let marks = marks_of(doc, bi, |vk, ii, d| match d.kind {
        DirKind::Words {
            dashes: Some(_), ..
        } => Some((vk.clone(), ii, false)),
        DirKind::DashesStop(..) => Some((vk.clone(), ii, true)),
        _ => None,
    });
    // the voice whose line a `\--` in `vk` closes
    let closed_by = |vk: &VoiceKey, dashes: &Dashes| -> Option<VoiceKey> {
        let staff = |k: &&VoiceKey| k.0 == vk.0 && k.1 == vk.1;
        let own = dashes.contains_key(vk).then(|| vk.clone());
        own.or_else(|| dashes.keys().find(staff).cloned())
    };
    let done = in_order(
        Order::ByTime,
        marks,
        &mut state,
        |m, state| m.2 && closed_by(&m.0, &state.0).is_some(),
        |(vk, ii, _), (dashes, dash_nums)| {
            let who = format!("{}.{}/{}", vk.0, vk.1, vk.2);
            let used = dash_nums.entry(vk.0.clone()).or_default();
            let Some(Item::Dir(d)) = doc.bars[bi].voices.get_mut(&vk).and_then(|v| v.get_mut(ii))
            else {
                return Ok(());
            };
            match &mut d.kind {
                DirKind::Words {
                    dashes: Some(n),
                    above,
                    ..
                } => {
                    if let Some((_, _, from, _)) = dashes.get(&vk) {
                        bail!("bar {number}: a line of dashes opens in {who} while the one from bar {from} is open (close it with \\--)");
                    }
                    *n = (1..=16u8).find(|k| !used.contains(k)).ok_or_else(|| {
                        anyhow!("bar {number}: more than 16 lines of dashes open at once")
                    })?;
                    used.push(*n);
                    dashes.insert(vk.clone(), (*n, *above, number, (bi, vk.clone(), ii)));
                }
                DirKind::DashesStop(n, above) => {
                    let Some((k, up, _, from)) =
                        closed_by(&vk, dashes).and_then(|v| dashes.remove(&v))
                    else {
                        bail!("bar {number}: \\-- ends no line of dashes in {who}");
                    };
                    pairs.push((from, (bi, vk.clone(), ii)));
                    (*n, *above) = (k, up);
                    used.retain(|u| *u != k);
                }
                _ => {}
            }
            Ok(())
        },
    );
    (*dashes, *dash_nums) = state;
    done
}

/// A tie held over the notes that follow it (`~~`): the voice it is in, its note and pitch, the
/// bar it is from, and where its note stops sounding.
#[derive(Debug, Clone)]
pub(crate) struct HeldTie {
    pub(crate) from: VoiceKey,
    pub(crate) note: usize,
    pub(crate) pitch: PitchKey,
    pub(crate) from_bar: i64,
    pub(crate) from_bi: usize,
    pub(crate) ends: (usize, Q),
}

impl HeldTie {
    pub(crate) fn never_lands(&self) -> String {
        format!(
            "a tie on {} in {}.{}/{} from bar {} never lands",
            pitch_name(self.pitch),
            self.from.0,
            self.from.1,
            self.from.2,
            self.from_bar
        )
    }
}

/// The ties held over what follows (`~~`) that land in bar `bi`: each on the part's next note
/// of its pitch that starts where its own note ends or later, in its own bar or the next (the
/// earliest; of several at once its own voice's, then its own staff's). One with no such note
/// by the end of the next bar lands nowhere.
pub(crate) fn land_held_ties(doc: &mut Score, bi: usize, held: &mut Vec<HeldTie>) -> Result<()> {
    let mut waiting = Vec::new();
    for h in std::mem::take(held) {
        // (in its own bar from where its note ends; in the next from the start)
        let from = match h.ends.0 == bi {
            true => Some(h.ends.1),
            false => (h.ends.0 < bi || h.from_bi < bi).then_some(Q::ZERO),
        };
        let mut found: Option<(Q, (bool, bool), usize)> = None;
        for (vk, items) in doc.bars[bi]
            .voices
            .iter()
            .filter(|(vk, _)| vk.0 == h.from.0)
        {
            for it in items {
                let Item::Note(n) = it else { continue };
                let ev = &doc.notes[*n];
                let has =
                    matches!(&ev.kind, Kind::Pitches(ps) if ps.iter().any(|p| p.key() == h.pitch));
                if !has
                    || ev.grace.is_some()
                    || *n == h.note
                    || !from.is_some_and(|f| f.le(ev.onset))
                {
                    continue;
                }
                let far = (*vk != h.from, vk.1 != h.from.1);
                let nearer = found
                    .is_none_or(|(at, was, _)| ev.onset.lt(at) || (ev.onset == at && far < was));
                if nearer {
                    found = Some((ev.onset, far, *n));
                }
            }
        }
        match found {
            Some((_, _, n)) => {
                if !doc.spans.tied_into(n, h.pitch, TIED) {
                    doc.spans.push(
                        SpanKind::Tie(TieWay::Held),
                        Anchor::Pitch(h.note, h.pitch),
                        Anchor::Pitch(n, h.pitch),
                    );
                }
            }
            None if h.from_bi < bi => bail!("{}", h.never_lands()),
            None => waiting.push(h),
        }
    }
    *held = waiting;
    Ok(())
}

/// A tie whose own voice does not go on with its pitch: the note of that pitch that starts
/// where the tied note ends, in another voice of the part (on its staff or another of the
/// part's), is the one it lands on. Whether there is one.
pub(crate) fn tie_into_another_voice(
    doc: &mut Score,
    from: &VoiceKey,
    note: usize,
    ends: (usize, Q),
    w: PitchKey,
) -> bool {
    let Some(bar) = doc.bars.get(ends.0) else {
        return false;
    };
    let found = bar
        .voices
        .iter()
        .filter(|(vk, _)| vk.0 == from.0 && *vk != from)
        .flat_map(|(_, items)| items)
        .find_map(|it| match it {
            Item::Note(n) => {
                let ev = &doc.notes[*n];
                let has = matches!(&ev.kind, Kind::Pitches(ps) if ps.iter().any(|p| p.key() == w));
                (has && ev.grace.is_none() && ev.onset == ends.1).then_some(*n)
            }
            Item::Dir(_) => None,
        });
    match found {
        Some(n) => {
            if !doc.spans.tied_into(n, w, TIED) {
                doc.spans.push(
                    SpanKind::Tie(TieWay::Next),
                    Anchor::Pitch(note, w),
                    Anchor::Pitch(n, w),
                );
            }
            true
        }
        None => false,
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

/// Ottava lines: the notes printed under one sound the line's octaves away,
/// so each is moved to where it sounds (MusicXML's pitches are the sounding
/// ones; the `<octave-shift>` says how they are printed). A line belongs to
/// its staff, whichever of the staff's voices marks it, and runs on across
/// bars until `\loco`. One opened with `:voice` (`\8va:voice`) is over the notes of
/// its own voice only, and that voice's next `\loco` closes it.
pub(crate) fn place_octaves(
    doc: &mut Score,
    bi: usize,
    open: &mut BTreeMap<(String, u8), (i8, i64)>,
    open_voice: &mut BTreeMap<VoiceKey, (i8, i64)>,
) -> Result<()> {
    let number = doc.bars[bi].number;
    // the lines over one voice first: what each of its notes is moved by, and its `\loco`
    // taken from the staff's
    let mut voice_shift: BTreeMap<usize, i8> = BTreeMap::new();
    for (vk, items) in doc.bars[bi].voices.iter_mut() {
        let mut state = open_voice.get(vk).copied().unwrap_or((0, number));
        for it in items.iter_mut() {
            match it {
                Item::Dir(d) => match d.kind {
                    DirKind::OctaveVoice(_) if state.0 != 0 => bail!(
                        "bar {number}: an ottava opens on {}.{}/{} while the one from bar {} is open (close it with \\loco)",
                        vk.0,
                        vk.1,
                        vk.2,
                        state.1
                    ),
                    DirKind::OctaveVoice(o) => state = (o, number),
                    DirKind::Octave(0) if state.0 != 0 => {
                        d.kind = DirKind::OctaveStop(if state.0.abs() == 2 { 15 } else { 8 });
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
        if state.0 != 0 || open_voice.contains_key(vk) {
            open_voice.insert(vk.clone(), state);
        }
    }
    let mut staves: Vec<(String, u8)> = doc.bars[bi]
        .voices
        .keys()
        .map(|k| (k.0.clone(), k.1))
        .collect();
    staves.dedup();
    for st in staves {
        // the staff's lines in the bar, by time
        let mut marks: Vec<(Q, i8)> = Vec::new();
        for (vk, items) in doc.bars[bi].voices.iter() {
            if (vk.0.clone(), vk.1) != st {
                continue;
            }
            for it in items {
                if let Item::Dir(DirEv {
                    kind: DirKind::Octave(o),
                    at,
                }) = it
                {
                    marks.push((*at, *o));
                }
            }
        }
        marks.sort_by(|a, b| (a.0.n() * b.0.d()).cmp(&(b.0.n() * a.0.d())));
        let mut state = open.get(&st).copied().unwrap_or((0, number));
        // each line opens over none and closes one
        for &(_, o) in &marks {
            match (o, state.0) {
                (0, 0) => bail!("bar {number}: \\loco ends no ottava on {}.{}", st.0, st.1),
                (0, _) => state = (0, number),
                (_, 0) => state = (o, number),
                _ => bail!(
                    "bar {number}: an ottava opens on {}.{} while the one from bar {} is open (close it with \\loco)",
                    st.0,
                    st.1,
                    state.1
                ),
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
        let keys: Vec<VoiceKey> = doc.bars[bi]
            .voices
            .keys()
            .filter(|k| (k.0.clone(), k.1) == st)
            .cloned()
            .collect();
        for vk in keys {
            let items = doc.bars[bi].voices.get_mut(&vk).expect("listed");
            for it in items.iter_mut() {
                match it {
                    Item::Note(n) => {
                        let ev = &mut doc.notes[*n];
                        let mut s = shift_at(ev.onset);
                        if let Some(&own) = voice_shift.get(n) {
                            if s != 0 {
                                bail!(
                                    "bar {number}, line {}: an ottava over {}.{}/{} and one over its staff at once",
                                    ev.line,
                                    vk.0,
                                    vk.1,
                                    vk.2
                                );
                            }
                            s = own;
                        }
                        if s != 0 {
                            doc.derived[*n].ottava = s;
                            if let Kind::Pitches(ps) = &mut ev.kind {
                                for p in ps {
                                    p.octave += s;
                                }
                            }
                        }
                    }
                    Item::Dir(d) => {
                        if let DirKind::Octave(0) = d.kind {
                            let size = sizes.iter().find(|(at, _)| *at == d.at).map_or(8, |s| s.1);
                            d.kind = DirKind::OctaveStop(size);
                        }
                    }
                }
            }
        }
        open.insert(st, state);
    }
    Ok(())
}

pub(crate) fn pitch_name(k: (char, i8, i8)) -> String {
    Pitch {
        step: k.0,
        alter: k.1,
        octave: k.2,
        force: None,
        bracket: false,
        tie: false,
        held: false,
    }
    .name()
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
    for (vk, items) in &doc.bars[bi].voices {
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
                // the line or space it is printed on: under an ottava line, not where it sounds
                let line = (p.step, p.octave - der.ottava);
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
    for (vk, items) in &doc.bars[bi].voices {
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
    for (vk, items) in &doc.bars[bi].voices {
        let written = items
            .iter()
            .any(|i| matches!(i, Item::Note(n) if matches!(doc.notes[*n].kind, Kind::Pitches(_))));
        if written {
            count.entry((vk.0.clone(), vk.1)).or_default().push(vk.2);
        }
    }
    for (vk, items) in &doc.bars[bi].voices {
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

pub(crate) fn place_lyrics(
    doc: &mut Score,
    bi: usize,
    state: &mut LyricState,
    langs: &mut BTreeMap<(String, u32), String>,
) -> Result<()> {
    let number = doc.bars[bi].number;
    for (part, verse, lang) in doc.bars[bi].lyric_langs.clone() {
        langs.insert((part, verse), lang);
    }
    let lyrics = doc.bars[bi].lyrics.clone();
    for ((part, staff, voice, verse), (tokens, ln)) in lyrics {
        let vk = (part.clone(), staff, voice);
        let items = doc.bars[bi].voices.get(&vk).cloned().unwrap_or_default();
        let sung: Vec<usize> = items
            .iter()
            .filter_map(|i| {
                if let Item::Note(n) = i {
                    Some(*n)
                } else {
                    None
                }
            })
            .filter(|&n| {
                let ev = &doc.notes[n];
                ev.grace.is_none()
                    && match &ev.kind {
                        // sung unless every pitch only continues a tie
                        // (a note reached by ties alone takes none; one a held tie lands on
                        // does)
                        Kind::Pitches(ps) => ps.iter().any(|p| {
                            !doc.spans.tied_into(n, p.key(), TIED)
                                || doc.spans.tied_into(n, p.key(), &[TieWay::Held])
                        }),
                        _ => false,
                    }
            })
            .collect();
        if sung.len() != tokens.len() {
            let notes: Vec<String> = sung
                .iter()
                .map(|&n| match &doc.notes[n].kind {
                    Kind::Pitches(ps) => ps[0].name(),
                    _ => String::new(),
                })
                .collect();
            bail!(
                "bar {number}, line {ln}: {} lyric token(s) for {} sung note(s) ({}); a note with no new syllable takes `_` (the word held) or `*` (nothing)",
                tokens.len(),
                sung.len(),
                notes.join(" ")
            );
        }
        let st = state
            .entry((part.clone(), staff, voice, verse))
            .or_insert((None, false));
        for (tok, &n) in tokens.iter().zip(&sung) {
            match tok.as_str() {
                "_" => {
                    // the syllable before is held over this note
                    if let Some(prev) = st.0 {
                        let l = doc.notes[prev].lyrics.get_mut(&verse).unwrap();
                        if !st.1 {
                            l.extend = true;
                        }
                    } else {
                        bail!("bar {number}, line {ln}: `_` with no syllable before it");
                    }
                }
                "*" => {}
                _ => {
                    let (text, cont) = lyric_text(tok);
                    if text.is_empty() {
                        bail!("bar {number}, line {ln}: a lyric token {tok:?} has no letters");
                    }
                    let syllabic = match (st.1, cont) {
                        (false, false) => "single",
                        (false, true) => "begin",
                        (true, true) => "middle",
                        (true, false) => "end",
                    };
                    doc.derived[n].syllabic.insert(verse, syllabic);
                    doc.notes[n].lyrics.insert(
                        verse,
                        Syllable {
                            text: straight_apostrophes(&text),
                            continues: cont,
                            extend: false,
                            lang: langs.get(&(part.clone(), verse)).cloned(),
                        },
                    );
                    *st = (Some(n), cont);
                }
            }
        }
    }
    Ok(())
}
