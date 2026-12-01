use crate::all::*;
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
pub struct PlaceState {
    pub(crate) carry: Carry,
    /// The ties out of grace notes that found no note to land on: (the grace note, its pitch as
    /// it sounds).
    pub(crate) loose_grace_ties: Vec<(usize, PitchKey)>,
}

impl PlaceState {
    pub fn new(doc: &Score) -> Result<PlaceState> {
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

/// Every bar of the document placed, given what its lines of words say, and what is left to
/// say then said ([`finish_place`]).
pub fn check_and_place(doc: &mut Score, words: &Words, warnings: &mut Vec<String>) -> Result<()> {
    let mut st = PlaceState::new(doc)?;
    let last = doc.bars.len() - 1;
    place_bars(doc, words, &mut st, 0..doc.bars.len(), last)?;
    finish_place(doc, st, warnings)
}

/// The bars `range` of the document checked and placed, in order, given the state before them
/// and the words of its text. `last`: the number of the document's last bar (for what is said
/// of a short one).
pub fn place_bars(
    doc: &mut Score,
    words: &Words,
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
        let keys: Vec<VoiceKey> = voice_keys(&doc.parts, bi);
        for vk in &keys {
            let bar_len = time.of(&vk.0, vk.1).length();
            let items = voice_mut(&mut doc.parts, bi, vk).unwrap();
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
                for item in voice_mut(&mut doc.parts, bi, vk).into_iter().flatten() {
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
                    doc.text.bar(bi),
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
        // every staff of every part has something: a missing staff rests, in a line of its own
        // that is derived, not said (the measure's `implied`; once, should the bar be placed
        // again). From here on the bar's voices are taken as placed: said and implied.
        let parts: Vec<(String, u8)> = doc.parts.iter().map(|p| (p.id.clone(), p.staves)).collect();
        for (pi, (id, staves)) in parts.iter().enumerate() {
            for st in 1..=*staves {
                let m = &doc.parts[pi].measures[bi];
                let has = m.voices.keys().chain(m.implied.keys()).any(|k| k.0 == st);
                if !has {
                    let odd = odd(*time.of(id, st));
                    let want = want_under(*time.of(id, st));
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
                    });
                    doc.text.notes.push(doc.text.bar(bi));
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
                    doc.parts[pi].measures[bi]
                        .implied
                        .insert((st, 1), vec![Item::Note(idx)]);
                }
            }
        }
        place_octaves(doc, bi, octaves, voice_octaves)?;
        place_unpitched(doc, bi, percussion);
        // ties and slurs, per voice in order
        let keys: Vec<VoiceKey> = voice_keys_placed(&doc.parts, bi);
        for vk in &keys {
            let items = voice_placed(&doc.parts, bi, vk)
                .cloned()
                .unwrap_or_default();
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
                            doc.text.note(*n)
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
                            doc.text.note(*n)
                        );
                    }
                }
                // a glissando lands on the voice's next note
                if ev.grace.is_none() && ev.kind != Kind::Space {
                    if let Some(from_bar) = glisses.remove(vk) {
                        if !matches!(ev.kind, Kind::Pitches(_)) {
                            bail!(
                                "bar {number}, line {}: the glissando from bar {from_bar} ends on a rest",
                                doc.text.note(*n)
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
                // (ties are matched by the pitches as they sound)
                let sounding: Option<Vec<PitchKey>> = match &doc.notes[*n].kind {
                    Kind::Pitches(ps) => Some(ps.iter().map(|p| doc.sounding_key(*n, p)).collect()),
                    _ => None,
                };
                let ev = &doc.notes[*n];
                if let (Kind::Pitches(ps), Some(sounds)) = (&ev.kind, &sounding) {
                    let has = |w: &PitchKey| sounds.contains(w);
                    let (landed, waiting): (Vec<_>, Vec<_>) = grace_ties
                        .remove(vk)
                        .unwrap_or_default()
                        .into_iter()
                        .partition(|(_, w)| has(w));
                    for (g, w) in &landed {
                        let way = SpanKind::Tie(TieWay::FromGrace);
                        let (from, to) = (doc.written_key(*g, *w), doc.written_key(*n, *w));
                        doc.spans
                            .push(way, Anchor::Pitch(*g, from), Anchor::Pitch(*n, to));
                    }
                    let grace = ev.grace.is_some();
                    let own: Vec<(usize, PitchKey)> = ps
                        .iter()
                        .zip(sounds)
                        .filter(|(p, _)| p.tie && grace)
                        .map(|(_, w)| (*n, *w))
                        .collect();
                    if grace {
                        grace_ties.insert(vk.clone(), waiting.into_iter().chain(own).collect());
                    } else {
                        loose_grace_ties.extend(waiting);
                    }
                } else if ev.kind != Kind::Space {
                    loose_grace_ties.extend(grace_ties.remove(vk).unwrap_or_default());
                }
                let ev = &doc.notes[*n];
                // a grace note takes no part in the ties of the notes around it, but its
                // slurs count
                let pend = if ev.grace.is_some() {
                    None
                } else {
                    ties.remove(vk)
                };
                let line = doc.text.note(*n);
                // the note's pitches as they sound, if it is one
                let own = sounding;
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
                                let (from, to) =
                                    (doc.written_key(tied.note, *w), doc.written_key(*n, *w));
                                doc.spans.push(
                                    SpanKind::Tie(TieWay::Next),
                                    Anchor::Pitch(tied.note, from),
                                    Anchor::Pitch(*n, to),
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
                let ev = &doc.notes[*n];
                if let (Kind::Pitches(ps), Some(sounds)) = (&ev.kind, &own) {
                    let tied = |held: bool| -> Vec<PitchKey> {
                        let ps = ps.iter().zip(sounds);
                        let ps = ps.filter(|(p, _)| p.tie && p.held == held);
                        ps.map(|(_, w)| *w).collect()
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
        place_lyrics(doc, words, bi, lyric_state, verse_langs)?;
        link_lines(doc, bi, gliss_from, octave_own, octave_staff);
    }
    Ok(())
}

/// What is left to say once every bar is placed: what never landed, never ended or never
/// closed, and the spans numbered.
pub fn finish_place(doc: &mut Score, st: PlaceState, warnings: &mut Vec<String>) -> Result<()> {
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
    // a grace note's tie that lands on no note is left out of what is written (and said): a
    // start with no end is not MusicXML
    loose_grace_ties.extend(grace_ties.into_values().flatten());
    for (n, w) in loose_grace_ties {
        let written = doc.written_key(n, w);
        let dropped = &mut doc.derived[n].dropped_ties;
        if !dropped.contains(&written) {
            dropped.push(written);
        }
        warnings.push(format!(
            "line {}: the tie on the grace note {} lands on no note, and is left out",
            doc.text.note(n),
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
    for (vk, items) in voices_placed(&doc.parts, bi) {
        for item in items {
            let Item::Note(n) = item else { continue };
            if doc.derived[*n].gliss_stop {
                gliss.extend(gliss_from.remove(&vk).map(|from| (from, *n)));
            }
            if doc.notes[*n].gliss_start {
                gliss_from.insert(vk.clone(), *n);
            }
        }
    }
    // per staff: (when, the mark, whether it opens a line)
    type StaffMarks = Vec<(Q, MarkId, bool)>;
    let mut marks: BTreeMap<(String, u8), StaffMarks> = BTreeMap::new();
    for (vk, items) in voices_placed(&doc.parts, bi) {
        for item in items {
            let Item::Dir(d) = item else { continue };
            let id = d.id;
            let of_staff = marks.entry((vk.0.clone(), vk.1)).or_default();
            match d.kind {
                DirKind::OctaveVoice(_) => {
                    own.insert(vk.clone(), id);
                }
                DirKind::Octave(0) => match own.remove(&vk) {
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
    for (vk, items) in voices_placed(&doc.parts, bi) {
        for it in items {
            if let Item::Dir(DirEv {
                kind: DirKind::Clef(c),
                at,
                ..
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
    for (vk, items) in voices_placed(&doc.parts, bi) {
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

/// A tie out of a voice's note: its pitches (as they sound: a tie is matched to the note it
/// lands on by them), the bar it is from, and where it ends (the bar's index and the place in it
/// where the tied note stops sounding).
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
    for (vi, (vk, items)) in voices_placed(&doc.parts, bi).enumerate() {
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
                        doc.text.note(n)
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
                        doc.text.note(n)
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
                        doc.text.note(n)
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
    for (vi, (vk, items)) in voices_placed(&doc.parts, bi).enumerate() {
        for (ii, item) in items.iter().enumerate() {
            if let Item::Dir(d) = item {
                out.extend(pick(&vk, ii, d).map(|t| (d.at, vi, t)));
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
    let marks = marks_of(doc, bi, |vk, _, d| match d.kind {
        DirKind::Wedge(w, k) => Some((vk.0.clone(), vk.1, k, w, d.id)),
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
/// is numbered apart from the others open in the part at that time (the number, and a `\--`'s
/// side of the staff, are its marks' [`DerivedMark`]s); `\--` closes its own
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
        DirKind::Words { dashes: true, .. } => Some((vk.clone(), ii, false)),
        DirKind::DashesStop => Some((vk.clone(), ii, true)),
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
            let Some(Item::Dir(d)) = voice_placed(&doc.parts, bi, &vk).and_then(|v| v.get(ii))
            else {
                return Ok(());
            };
            let id = d.id;
            match &d.kind {
                DirKind::Words {
                    dashes: true,
                    above,
                    ..
                } => {
                    if let Some((_, _, from, _)) = dashes.get(&vk) {
                        bail!("bar {number}: a line of dashes opens in {who} while the one from bar {from} is open (close it with \\--)");
                    }
                    let n = (1..=16u8).find(|k| !used.contains(k)).ok_or_else(|| {
                        anyhow!("bar {number}: more than 16 lines of dashes open at once")
                    })?;
                    used.push(n);
                    dashes.insert(vk.clone(), (n, *above, number, id));
                    doc.derived_marks.entry(id).or_default().dashes = Some(n);
                }
                DirKind::DashesStop => {
                    let Some((k, up, _, from)) =
                        closed_by(&vk, dashes).and_then(|v| dashes.remove(&v))
                    else {
                        bail!("bar {number}: \\-- ends no line of dashes in {who}");
                    };
                    pairs.push((from, id));
                    let derived = doc.derived_marks.entry(id).or_default();
                    (derived.dashes, derived.above) = (Some(k), up);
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

/// A tie held over the notes that follow it (`~~`): the voice it is in, its note and pitch (as it
/// sounds), the bar it is from, and where its note stops sounding.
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
        for (vk, items) in voices_placed(&doc.parts, bi).filter(|(vk, _)| vk.0 == h.from.0) {
            for it in items {
                let Item::Note(n) = it else { continue };
                let ev = &doc.notes[*n];
                let has = matches!(&ev.kind, Kind::Pitches(ps)
                    if ps.iter().any(|p| doc.sounding_key(*n, p) == h.pitch));
                if !has
                    || ev.grace.is_some()
                    || *n == h.note
                    || !from.is_some_and(|f| f.le(ev.onset))
                {
                    continue;
                }
                let far = (vk != h.from, vk.1 != h.from.1);
                let nearer = found
                    .is_none_or(|(at, was, _)| ev.onset.lt(at) || (ev.onset == at && far < was));
                if nearer {
                    found = Some((ev.onset, far, *n));
                }
            }
        }
        match found {
            Some((_, _, n)) => {
                let (from, to) = (
                    doc.written_key(h.note, h.pitch),
                    doc.written_key(n, h.pitch),
                );
                if !doc.spans.tied_into(n, to, TIED) {
                    doc.spans.push(
                        SpanKind::Tie(TieWay::Held),
                        Anchor::Pitch(h.note, from),
                        Anchor::Pitch(n, to),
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
/// part's), is the one it lands on. Whether there is one. (`w` is the pitch as it sounds.)
pub(crate) fn tie_into_another_voice(
    doc: &mut Score,
    from: &VoiceKey,
    note: usize,
    ends: (usize, Q),
    w: PitchKey,
) -> bool {
    if ends.0 >= doc.bars.len() {
        return false;
    }
    let found = voices_placed(&doc.parts, ends.0)
        .filter(|(vk, _)| vk.0 == from.0 && vk != from)
        .flat_map(|(_, items)| items)
        .find_map(|it| match it {
            Item::Note(n) => {
                let ev = &doc.notes[*n];
                let has = matches!(&ev.kind, Kind::Pitches(ps)
                    if ps.iter().any(|p| doc.sounding_key(*n, p) == w));
                (has && ev.grace.is_none() && ev.onset == ends.1).then_some(*n)
            }
            Item::Dir(_) => None,
        });
    match found {
        Some(n) => {
            let (from, to) = (doc.written_key(note, w), doc.written_key(n, w));
            if !doc.spans.tied_into(n, to, TIED) {
                doc.spans.push(
                    SpanKind::Tie(TieWay::Next),
                    Anchor::Pitch(note, from),
                    Anchor::Pitch(n, to),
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

/// Ottava lines: the notes printed under one sound the line's octaves away. Each keeps its
/// pitches as written; the shift is its [`Derived::ottava`] ([`Score::sounding`]: MusicXML's
/// pitches are the sounding ones, the `<octave-shift>` says how they are printed). A line belongs to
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
    // the lines over one voice first: what each of its notes is shifted by, and its `\loco`
    // taken from the staff's
    let mut voice_shift: BTreeMap<usize, i8> = BTreeMap::new();
    let mut ends: BTreeMap<MarkId, u8> = BTreeMap::new();
    for (vk, items) in voices_placed(&doc.parts, bi) {
        let mut state = open_voice.get(&vk).copied().unwrap_or((0, number));
        for it in items {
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
                        ends.insert(d.id, if state.0.abs() == 2 { 15 } else { 8 });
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
        if state.0 != 0 || open_voice.contains_key(&vk) {
            open_voice.insert(vk.clone(), state);
        }
    }
    let mut staves: Vec<(String, u8)> = voice_keys_placed(&doc.parts, bi)
        .into_iter()
        .map(|k| (k.0, k.1))
        .collect();
    staves.dedup();
    for st in staves {
        // the staff's lines in the bar, by time
        let mut marks: Vec<(Q, i8)> = Vec::new();
        for (vk, items) in voices_placed(&doc.parts, bi) {
            if (vk.0.clone(), vk.1) != st {
                continue;
            }
            for it in items {
                if let Item::Dir(DirEv {
                    kind: DirKind::Octave(o),
                    at,
                    id,
                }) = it
                {
                    // (not a `\loco` that ended its voice's own line)
                    if !ends.contains_key(id) {
                        marks.push((*at, *o));
                    }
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
        let keys: Vec<VoiceKey> = voice_keys_placed(&doc.parts, bi)
            .into_iter()
            .filter(|k| (k.0.clone(), k.1) == st)
            .collect();
        let mut staff_ends: Vec<(MarkId, u8)> = Vec::new();
        for vk in keys {
            let items = voice_placed(&doc.parts, bi, &vk).expect("listed");
            for it in items {
                match it {
                    Item::Note(n) => {
                        let mut s = shift_at(doc.notes[*n].onset);
                        if let Some(&own) = voice_shift.get(n) {
                            if s != 0 {
                                bail!(
                                    "bar {number}, line {}: an ottava over {}.{}/{} and one over its staff at once",
                                    doc.text.note(*n),
                                    vk.0,
                                    vk.1,
                                    vk.2
                                );
                            }
                            s = own;
                        }
                        if s != 0 {
                            doc.derived[*n].ottava = s;
                        }
                    }
                    Item::Dir(d) => {
                        if let DirKind::Octave(0) = d.kind {
                            if !ends.contains_key(&d.id) {
                                let size =
                                    sizes.iter().find(|(at, _)| *at == d.at).map_or(8, |s| s.1);
                                staff_ends.push((d.id, size));
                            }
                        }
                    }
                }
            }
        }
        open.insert(st, state);
        ends.extend(staff_ends);
    }
    // each `\loco` ends a line, of the size it had
    for (id, size) in ends {
        doc.derived_marks.entry(id).or_default().ends_ottava = Some(size);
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

/// A bar's lines of words given to its notes, syllable by syllable.
pub(crate) fn place_lyrics(
    doc: &mut Score,
    words: &Words,
    bi: usize,
    state: &mut LyricState,
    langs: &mut BTreeMap<(String, u32), String>,
) -> Result<()> {
    let number = doc.bars[bi].number;
    let Some(said) = words.bars.get(bi) else {
        return Ok(());
    };
    for (part, verse, lang) in &said.langs {
        langs.insert((part.clone(), *verse), lang.clone());
    }
    for ((part, staff, voice, verse), (tokens, ln)) in &said.lines {
        let (staff, voice, verse, ln) = (*staff, *voice, *verse, *ln);
        let vk = (part.clone(), staff, voice);
        let items = doc.voice_placed(bi, &vk).cloned().unwrap_or_default();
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
                    Kind::Pitches(ps) => doc.sounding(n, &ps[0]).name(),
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
