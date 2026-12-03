//! Pairing: what the `.fmn` text's counts and tokens say, made into spans and syllables bar by
//! bar, and what does not add up refused. Each bar is checked (its voices fill it), paired, and
//! then derived ([`derive_bar`]) before the next is looked at, so the first refusal is the
//! first bar's.

use crate::all::*;
use crate::fill::VoiceFill;
use crate::refusal::{
    refuse, Dashes as DashesRefused, Fill as FillRefused, Glissando, Hairpin, Kind as Refused,
    Lyrics, Ottava, Refusal, Result, Slur, Tie, TrillLine,
};
use std::collections::BTreeMap;

/// Per verse: the note with the last syllable, and whether its word goes on.
pub(crate) type LyricState = BTreeMap<VerseKey, (Option<usize>, bool)>;

/// What pairing keeps from one bar to the next, beside what deriving inherits ([`Carry`]):
/// everything open across the bar line as the text said it (ties waiting for their notes,
/// slurs, hairpins, lines of dashes, trill lines, glissandos and ottava lines not yet ended,
/// with the bars they are from, for what is said of them), each verse's last syllable and its
/// language.
#[derive(Clone)]
pub(crate) struct Book {
    pub(crate) ties: BTreeMap<VoiceKey, Tied>,
    pub(crate) held_ties: Vec<HeldTie>,
    pub(crate) grace_ties: BTreeMap<VoiceKey, Vec<(usize, PitchKey)>>,
    pub(crate) slurs: Slurs,
    pub(crate) wedges: Hairpins,
    pub(crate) dashes: Dashes,
    /// The lines of dashes open by name (`--2`), per part: (from the bar, the mark).
    pub(crate) dash_names: BTreeMap<(String, u8), (i64, MarkId)>,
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
    /// The ottava lines open, as they are checked: over each staff and over one voice alone,
    /// (octaves, from the bar numbered).
    pub(crate) octaves: BTreeMap<(String, u8), (i8, i64)>,
    pub(crate) voice_octaves: BTreeMap<VoiceKey, (i8, i64)>,
    /// The same as heard, the lines said alone in them (`\8va:open`).
    pub(crate) octaves_heard: OttavasOpen,
}

/// The ottava lines open over each staff and over one voice alone: (octaves, from the bar).
pub(crate) type OttavasOpen = (
    BTreeMap<(String, u8), (i8, i64)>,
    BTreeMap<VoiceKey, (i8, i64)>,
);

/// Bar `bi`'s ottava marks said alone (`\8va:open`, `\loco:end`) set aside, each made a mark
/// of no line, for the checks of the lines that pair: where each was, and what it was.
fn set_aside_lone_ottavas(doc: &mut Score, bi: usize) -> Vec<(usize, (u8, u8), usize, DirKind)> {
    let mut aside = Vec::new();
    if doc.lone_marks.is_empty() {
        return aside;
    }
    let lone = &doc.lone_marks;
    for (pi, p) in doc.parts.iter_mut().enumerate() {
        let Some(m) = p.measures.get_mut(bi) else {
            continue;
        };
        for (k, items) in m.voices.iter_mut() {
            for (ii, it) in items.iter_mut().enumerate() {
                if let Item::Dir(d) = it {
                    let ottava = matches!(d.kind, DirKind::Octave(_) | DirKind::OctaveVoice(_));
                    if ottava && lone.contains(&d.id) {
                        let was = std::mem::replace(&mut d.kind, DirKind::Symbol(String::new()));
                        aside.push((pi, *k, ii, was));
                    }
                }
            }
        }
    }
    aside
}

/// The marks [`set_aside_lone_ottavas`] set aside, put back.
fn put_back(doc: &mut Score, bi: usize, aside: Vec<(usize, (u8, u8), usize, DirKind)>) {
    for (pi, k, ii, was) in aside {
        if let Some(Item::Dir(d)) = doc.parts[pi].measures[bi]
            .voices
            .get_mut(&k)
            .and_then(|v| v.get_mut(ii))
        {
            d.kind = was;
        }
    }
}

/// Where the placing of a score's bars stands after some of them: what the next bar inherits
/// for deriving, what pairing has open, and what the bars so far have left to be said once all
/// are placed. `check_and_place` goes bar by bar with it, and can stop after a bar and go on
/// (`Checker`) from a copy.
#[derive(Clone)]
pub struct PlaceState {
    pub(crate) carry: Carry,
    pub(crate) book: Book,
    /// The ties out of grace notes that found no note to land on: (the grace note, its pitch as
    /// it sounds).
    pub(crate) loose_grace_ties: Vec<(usize, PitchKey)>,
}

impl PlaceState {
    pub fn new(doc: &Score) -> Result<PlaceState> {
        let carry = Carry::new(doc)?;
        let book = Book {
            // pending ties per voice: pitches tied out of the last note
            ties: BTreeMap::new(),
            // the ties held over the notes that follow (`~~`), each waiting for its pitch
            held_ties: Vec::new(),
            // the ties out of grace notes waiting for their note, per voice: (the grace note,
            // its pitch)
            grace_ties: BTreeMap::new(),
            // the slurs open: per voice how many and its numbers (innermost last), per part the
            // numbers in use
            slurs: Slurs::default(),
            wedges: BTreeMap::new(),
            // the lines of dashes open, per voice: (above, from the bar numbered, its mark)
            dashes: BTreeMap::new(),
            dash_names: BTreeMap::new(),
            // the language each verse of a part is in, once a lyrics line has said one
            verse_langs: BTreeMap::new(),
            // lyrics: per (part, staff, voice, verse): the note carrying the last
            // syllable, and whether that syllable continues
            lyric_state: BTreeMap::new(),
            // glissandos waiting for their note, per voice (from the bar numbered)
            glisses: BTreeMap::new(),
            gliss_from: BTreeMap::new(),
            trills: BTreeMap::new(),
            octave_own: BTreeMap::new(),
            octave_staff: BTreeMap::new(),
            octaves: BTreeMap::new(),
            voice_octaves: BTreeMap::new(),
            octaves_heard: (BTreeMap::new(), BTreeMap::new()),
        };
        Ok(PlaceState {
            carry,
            book,
            loose_grace_ties: Vec::new(),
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

/// The bars `range` of the document checked, paired and derived, in order, given the state
/// before them and the words of its text; the state after each bar is stored
/// (`Score::carries`). `last`: the number of the document's last bar (for what is said of a
/// short one).
///
/// Each bar in turn: its voices' fill checked ([`fill`]); its lines laid out (`lay_out`) and
/// the ottava lines over it checked and its notes' shifts set (`ottavas`), which pairing
/// needs (it matches a tie by the pitches as they sound); its ties, trill lines, glissandos,
/// slurs, hairpins, lines of dashes and ottava lines paired into spans and its lines of words
/// given to its notes; then the bar derived ([`derive_bar`]).
pub fn place_bars(
    doc: &mut Score,
    words: &Words,
    st: &mut PlaceState,
    range: std::ops::Range<usize>,
    last: usize,
) -> Result<()> {
    let PlaceState {
        carry,
        book,
        loose_grace_ties,
    } = st;
    doc.derived.resize_with(doc.notes.len(), Derived::default);
    for bi in range {
        let frame = &doc.bars[bi];
        let number = frame.number;
        let time = carry.times_in(frame);
        // every voice the same length, and the bar's. In a pickup or a short bar that is the
        // length of the voices with notes: a voice resting the bar rests that long
        // (each under its own time, where a part or a staff has one)
        let fills = fill(doc, bi, carry);
        for f in &fills {
            let (vk, len, want) = (&f.voice, f.has, f.wants);
            let time = *time.of(&vk.0, vk.1);
            let bar_len = time.length();
            if len != want {
                let who = format!("{}.{}/{}", vk.0, vk.1, vk.2);
                let odd = odd_bar(frame, time);
                let kind = Refused::Fill(FillRefused::Voice {
                    fill: f.clone(),
                    odd,
                });
                if odd {
                    return Err(refuse!(
                        kind,
                        "bar {number}: {who} lasts {len}, other voices {want}"
                    )
                    .bar(number)
                    .voice(vk.clone()));
                }
                return Err(refuse!(
                    kind,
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
                )
                .bar(number)
                .voice(vk.clone())
                .line(doc.text.bar(bi)));
            }
        }
        if frame.pickup && bi != 0 {
            let kind = Refused::Fill(FillRefused::Pickup);
            return Err(refuse!(kind, "bar {number}: only the first bar is a pickup").bar(number));
        }
        // what pairing needs worked out: where the notes stand, the rests of the staves with
        // no line (from here on the bar's voices are taken as placed: said and implied), and
        // the ottava lines' shifts
        lay_out(doc, bi, &time);
        // (checked with the lines said alone set aside, `\8va:open` `\loco:end`, which pair
        // with nothing; heard with them: a line to nothing shifts what follows it on its
        // staff up to its next ottava mark, as a reader takes a start with no stop)
        let aside = set_aside_lone_ottavas(doc, bi);
        let checked = ottavas(doc, bi, &mut book.octaves, &mut book.voice_octaves, true);
        put_back(doc, bi, aside);
        checked?;
        let (staff, voice) = &mut book.octaves_heard;
        let lines = ottavas(doc, bi, staff, voice, false)?;
        set_ottava(doc, bi, &lines.shifts);
        pair_bar(doc, bi, &fills, book, loose_grace_ties)?;
        place_lyrics(doc, words, bi, &mut book.lyric_state, &mut book.verse_langs)?;
        derive_bar(doc, bi, carry)?;
        doc.carries.truncate(bi);
        doc.carries.push(carry.clone());
    }
    Ok(())
}

/// A bar's ties, trill lines, glissandos, slurs, hairpins, lines of dashes and ottava lines
/// paired into spans, given what is open as it starts and what each said voice lasts.
fn pair_bar(
    doc: &mut Score,
    bi: usize,
    fills: &[VoiceFill],
    book: &mut Book,
    loose_grace_ties: &mut Vec<(usize, PitchKey)>,
) -> Result<()> {
    let Book {
        ties,
        held_ties,
        grace_ties,
        slurs,
        wedges,
        dashes,
        dash_names,
        glisses,
        gliss_from,
        trills,
        octave_own,
        octave_staff,
        ..
    } = book;
    let number = doc.bars[bi].number;
    // the notes the bar's glissandos land on
    let mut landed: Vec<usize> = Vec::new();
    // ties and slurs, per voice in order
    let keys: Vec<VoiceKey> = voice_keys_placed(&doc.parts, bi);
    for vk in &keys {
        let items = voice_placed(&doc.parts, bi, vk)
            .cloned()
            .unwrap_or_default();
        // what the voice lasts in the bar: a tie out of its last note ends in the next bar
        let total = fills.iter().find(|f| f.voice == *vk).map(|f| f.has);
        for item in items.iter() {
            let Item::Note(n) = item else { continue };
            let alone = doc.lone_notes.get(n).copied().unwrap_or_default();
            let ev = &mut doc.notes[*n];
            // a trill's wavy line ends (its own voice's, else one another voice of its
            // part opened), and one starts (one said alone, `-trstop:end`, `-trstart:open`,
            // pairs with nothing)
            if ev.wavy_stop && !alone.trill_end {
                let other = || trills.keys().find(|k| k.0 == vk.0).cloned();
                let from = if trills.contains_key(vk) {
                    Some(vk.clone())
                } else {
                    other()
                };
                let Some((from, _)) = from.and_then(|k| trills.remove(&k)) else {
                    let line = doc.text.note(*n);
                    return Err(refuse!(
                        Refused::TrillLine(TrillLine::EndsNeverBegan),
                        "bar {number}, line {line}: a trill's line ends (-trstop) that never began (-trstart)"
                    )
                    .bar(number)
                    .voice(vk.clone())
                    .line(line)
                    .note(*n));
                };
                doc.spans
                    .push(SpanKind::TrillLine, Anchor::Note(from), Anchor::Note(*n));
            }
            if ev.wavy_whole {
                doc.spans
                    .push(SpanKind::TrillLine, Anchor::Note(*n), Anchor::Note(*n));
            }
            if ev.wavy_start && !alone.trill_open {
                if let Some((_, b)) = trills.insert(vk.clone(), (*n, number)) {
                    let line = doc.text.note(*n);
                    return Err(refuse!(
                        Refused::TrillLine(TrillLine::StartsWhileOpen { from_bar: b }),
                        "bar {number}, line {line}: a trill's line starts (-trstart) while the one from bar {b} is open (-trstop ends it)"
                    )
                    .bar(number)
                    .voice(vk.clone())
                    .line(line)
                    .note(*n));
                }
            }
            // a glissando lands on the voice's next note
            if ev.grace.is_none() && ev.kind != Kind::Space {
                if let Some(from_bar) = glisses.remove(vk) {
                    if !matches!(ev.kind, Kind::Pitches(_)) {
                        let line = doc.text.note(*n);
                        return Err(refuse!(
                            Refused::Glissando(Glissando::OnRest { from_bar }),
                            "bar {number}, line {line}: the glissando from bar {from_bar} ends on a rest"
                        )
                        .bar(number)
                        .voice(vk.clone())
                        .line(line)
                        .note(*n));
                    }
                    landed.push(*n);
                }
                if ev.gliss_start && !alone.gliss_open {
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
            let line = doc.text.note(*n);
            // a tie `~g` lands on the grace note its voice goes on with, of its pitch
            if let (Some(_), Some(own), Some(tied)) = (ev.grace, &sounding, ties.get_mut(vk)) {
                let on: Vec<PitchKey> = tied
                    .to_grace
                    .iter()
                    .copied()
                    .filter(|w| own.contains(w))
                    .collect();
                for w in &on {
                    let (from, to) = (doc.written_key(tied.note, *w), doc.written_key(*n, *w));
                    doc.spans.push(
                        SpanKind::Tie(TieWay::Next),
                        Anchor::Pitch(tied.note, from),
                        Anchor::Pitch(*n, to),
                    );
                }
                tied.pitches.retain(|w| !on.contains(w));
                tied.to_grace.retain(|w| !on.contains(w));
                if tied.pitches.is_empty() {
                    ties.remove(vk);
                }
            }
            let ev = &doc.notes[*n];
            // a grace note takes no part in the ties of the notes around it, but its
            // slurs count
            let pend = if ev.grace.is_some() {
                None
            } else {
                ties.remove(vk)
            };
            // the note's pitches as they sound, if it is one
            let own = sounding;
            match pend {
                None => {}
                // time with nothing written: the tie waits
                Some(tied) if ev.kind == Kind::Space => {
                    ties.insert(vk.clone(), tied);
                }
                Some(tied) => {
                    // (`~g` with no grace note of its pitch before this note)
                    if let Some(w) = tied.to_grace.first() {
                        let from_bar = tied.from_bar;
                        return Err(refuse!(
                            Refused::Tie(Tie::NoGrace { pitch: *w, from_bar }),
                            "bar {number}, line {line}: the tie `~g` on {} from bar {from_bar} finds no grace note of its pitch before this note",
                            pitch_name(*w)
                        )
                        .bar(number)
                        .voice(vk.clone())
                        .line(line)
                        .note(*n));
                    }
                    // each pitch lands on this note, or where the voice does not go on
                    // with it, on the note of another voice that starts where the tie ends
                    for w in &tied.pitches {
                        // (`~=`: onto the same sound spelt otherwise)
                        let respelt = || {
                            let Kind::Pitches(ps) = &doc.notes[tied.note].kind else {
                                return None;
                            };
                            let respelt = ps
                                .iter()
                                .any(|p| p.respelt && doc.sounding_key(tied.note, p) == *w);
                            let own = own.as_ref()?;
                            let to = own.iter().find(|k| Pitch::midi(**k) == Pitch::midi(*w));
                            to.copied().filter(|_| respelt)
                        };
                        if own.as_ref().is_some_and(|ps| ps.contains(w)) {
                            let (from, to) =
                                (doc.written_key(tied.note, *w), doc.written_key(*n, *w));
                            doc.spans.push(
                                SpanKind::Tie(TieWay::Next),
                                Anchor::Pitch(tied.note, from),
                                Anchor::Pitch(*n, to),
                            );
                        } else if let Some(k) = respelt() {
                            let (from, to) =
                                (doc.written_key(tied.note, *w), doc.written_key(*n, k));
                            doc.spans.push(
                                SpanKind::Tie(TieWay::Next),
                                Anchor::Pitch(tied.note, from),
                                Anchor::Pitch(*n, to),
                            );
                        } else if !tie_into_another_voice(doc, vk, tied.note, tied.ends, *w) {
                            let from_bar = tied.from_bar;
                            let refused = match &own {
                                Some(ps) => refuse!(
                                    Refused::Tie(Tie::WantsPitch {
                                        from_bar,
                                        wants: *w,
                                        found: ps.clone(),
                                    }),
                                    "bar {number}, line {line}: the tie from bar {from_bar} wants {} next, and this note is {}",
                                    pitch_name(*w),
                                    ps.iter().map(|p| pitch_name(*p)).collect::<Vec<_>>().join(" ")
                                ),
                                None => refuse!(
                                    Refused::Tie(Tie::OnRest { from_bar }),
                                    "bar {number}, line {line}: a tie from bar {from_bar} ends on a rest"
                                ),
                            };
                            return Err(refused.bar(number).voice(vk.clone()).line(line).note(*n));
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
                    let to_grace: Vec<PitchKey> = ps
                        .iter()
                        .zip(sounds)
                        .filter(|(p, _)| p.tie && !p.held && p.to_grace)
                        .map(|(_, w)| *w)
                        .collect();
                    ties.insert(
                        vk.clone(),
                        Tied {
                            note: *n,
                            pitches: out,
                            to_grace,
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
    // a hairpin never closed (`\<:open`): its span ends nowhere
    let open: Vec<MarkId> = marks_of(doc, bi, |_, _, d| match d.kind {
        DirKind::Wedge(w, 0) if w != "stop" => Some(d.id),
        _ => None,
    })
    .into_iter()
    .map(|m| m.2)
    .collect();
    for id in open {
        doc.spans.push_open(SpanKind::Hairpin, Anchor::Mark(id));
    }
    pair_dashes(doc, bi, dashes, dash_names, &mut pairs)?;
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
        let to_grace = tied.to_grace.clone();
        tied.pitches
            .retain(|w| to_grace.contains(w) || !tie_into_another_voice(doc, &vk, note, ends, *w));
        if !tied.pitches.is_empty() {
            ties.insert(vk, tied);
        }
    }
    land_held_ties(doc, bi, held_ties)?;
    link_lines(doc, bi, &landed, gliss_from, octave_own, octave_staff);
    Ok(())
}

/// What is left to say once every bar is placed: what never landed, never ended or never
/// closed, and the spans numbered.
pub fn finish_place(doc: &mut Score, st: PlaceState, warnings: &mut Vec<String>) -> Result<()> {
    let PlaceState {
        book,
        mut loose_grace_ties,
        ..
    } = st;
    let Book {
        ties,
        held_ties,
        grace_ties,
        slurs,
        wedges,
        dashes,
        dash_names,
        glisses,
        trills,
        octaves,
        voice_octaves,
        ..
    } = book;
    // a grace note's tie that lands on no note is left out of what is written (deriving finds
    // it so: no span starts on it), and said
    loose_grace_ties.extend(grace_ties.into_values().flatten());
    for (n, w) in loose_grace_ties {
        warnings.push(format!(
            "line {}: the tie on the grace note {} lands on no note, and is left out",
            doc.text.note(n),
            pitch_name(w)
        ));
    }
    if let Some((vk, tied)) = ties.into_iter().next() {
        let (p, b) = (tied.pitches, tied.from_bar);
        let kind = Refused::Tie(Tie::NeverLands {
            pitch: p[0],
            from_bar: b,
            held: false,
        });
        return Err(refuse!(
            kind,
            "a tie on {} in {}.{}/{} from bar {b} never lands",
            pitch_name(p[0]),
            vk.0,
            vk.1,
            vk.2
        )
        .bar(b)
        .voice(vk)
        .note(tied.note));
    }
    if let Some(h) = held_ties.first() {
        return Err(h.never_lands());
    }
    if let Some(((p, k), (n, b))) = slurs.named.iter().next() {
        let kind = Refused::Slur(Slur::NamedNeverEnds {
            name: *k,
            part: p.clone(),
            from_bar: *b,
        });
        let said = refuse!(
            kind,
            "the slur `({k}` in {p} from bar {b} never ends (`){k}`)"
        );
        return Err(said.bar(*b).note(*n));
    }
    for (vk, (open, b)) in slurs.open {
        if open > 0 {
            return Err(refuse!(
                Refused::Slur(Slur::NeverEnds { from_bar: b }),
                "a slur in {}.{}/{} from bar {b} never ends",
                vk.0,
                vk.1,
                vk.2
            )
            .bar(b)
            .voice(vk));
        }
    }
    for ((p, s, k), (w, b, _)) in wedges {
        if w.is_some() {
            let nth = if k > 1 { k.to_string() } else { String::new() };
            let said = format!("a hairpin on {p}.{s} from bar {b} is never closed (\\!{nth})");
            let kind = Refused::Hairpin(Hairpin::NeverClosed {
                staff: (p, s),
                number: k,
                from_bar: b,
            });
            return Err(Refusal::new(kind, said).bar(b));
        }
    }
    if let Some((vk, (b, _))) = dashes.into_iter().next() {
        return Err(refuse!(
            Refused::Dashes(DashesRefused::NeverClosed { from_bar: b }),
            "a line of dashes in {}.{}/{} from bar {b} is never closed (\\--)",
            vk.0,
            vk.1,
            vk.2
        )
        .bar(b)
        .voice(vk));
    }
    if let Some(((p, k), (b, _))) = dash_names.into_iter().next() {
        return Err(refuse!(
            Refused::Dashes(DashesRefused::NeverClosed { from_bar: b }),
            "the line of dashes `--{k}` in {p} from bar {b} is never closed (\\--{k})"
        )
        .bar(b));
    }
    if let Some((vk, b)) = glisses.into_iter().next() {
        return Err(refuse!(
            Refused::Glissando(Glissando::NeverLands { from_bar: b }),
            "a glissando in {}.{}/{} from bar {b} has no note to land on",
            vk.0,
            vk.1,
            vk.2
        )
        .bar(b)
        .voice(vk));
    }
    if let Some((vk, (n, b))) = trills.into_iter().next() {
        return Err(refuse!(
            Refused::TrillLine(TrillLine::NeverEnds { from_bar: b }),
            "a trill's line in {}.{}/{} from bar {b} never ends (-trstop)",
            vk.0,
            vk.1,
            vk.2
        )
        .bar(b)
        .voice(vk)
        .note(n));
    }
    if let Some(((p, s), (_, b))) = octaves.into_iter().find(|(_, (o, _))| *o != 0) {
        let said = format!("an ottava on {p}.{s} from bar {b} is never closed (\\loco)");
        let kind = Refused::Ottava(Ottava::NeverClosed {
            staff: (p, s),
            voice: None,
            from_bar: b,
        });
        return Err(Refusal::new(kind, said).bar(b));
    }
    if let Some(((p, s, v), (_, b))) = voice_octaves.into_iter().find(|(_, (o, _))| *o != 0) {
        let said = format!("an ottava on {p}.{s}/{v} from bar {b} is never closed (\\loco)");
        let kind = Refused::Ottava(Ottava::NeverClosed {
            staff: (p.clone(), s),
            voice: Some(v),
            from_bar: b,
        });
        return Err(Refusal::new(kind, said).bar(b).voice((p, s, v)));
    }
    lone_ties(doc)?;
    number_spans(doc)
}

/// Each tie's end alone (`~:end`, `~:open`) checked: as MusicXML has it, a tie's start and its
/// stop, nothing tells it from a tie's, so none may be where a reader would pair it with
/// another: a `~:end` where a tie of its pitch in its part (or a `~:open`) has ended and not
/// yet landed, a `~:open` that ends while a tie of its pitch is between its ends.
fn lone_ties(doc: &Score) -> Result<()> {
    // (each pitch: its part, as it sounds, where its note starts and ends, by bar and time,
    // a note that fills its voice's bar ending at the next bar's start)
    type At = (usize, Q);
    let mut at: BTreeMap<(usize, PitchKey), (usize, PitchKey, At, At)> = BTreeMap::new();
    let (mut opens, mut ends) = (Vec::new(), Vec::new());
    for (pi, part) in doc.parts.iter().enumerate() {
        for (bi, m) in part.measures.iter().enumerate() {
            for items in m.voices.values() {
                let notes = || {
                    items.iter().filter_map(|i| match i {
                        Item::Note(n) => Some(*n),
                        Item::Dir(_) => None,
                    })
                };
                let total = notes()
                    .filter(|n| doc.notes[*n].grace.is_none())
                    .fold(Q::ZERO, |t, n| t.add(doc.notes[n].dur));
                for n in notes() {
                    let ev = &doc.notes[n];
                    let Kind::Pitches(ps) = &ev.kind else {
                        continue;
                    };
                    let stop = ev.onset.add(ev.dur);
                    let end = if ev.grace.is_none() && stop == total {
                        (bi + 1, Q::ZERO)
                    } else {
                        (bi, stop)
                    };
                    for p in ps {
                        let w = doc.sounding_key(n, p);
                        at.insert((n, p.key()), (pi, w, (bi, ev.onset), end));
                        if p.tie_open {
                            opens.push((n, p.key()));
                        }
                        if p.tie_end {
                            ends.push((n, p.key()));
                        }
                    }
                }
            }
        }
    }
    if opens.is_empty() && ends.is_empty() {
        return Ok(());
    }
    let le = |x: At, y: At| x.0 < y.0 || (x.0 == y.0 && x.1.le(y.1));
    // (the ties: each one's part and pitch, where its start ends and where it lands)
    let ties: Vec<(usize, PitchKey, At, At)> = doc
        .spans
        .iter()
        .filter(|s| matches!(s.kind, SpanKind::Tie(_)))
        .filter_map(|s| match (&s.start, &s.end) {
            (Anchor::Pitch(a, ka), Some(Anchor::Pitch(z, kz))) => {
                let (pi, w, _, end) = *at.get(&(*a, *ka))?;
                let (_, _, on, _) = *at.get(&(*z, *kz))?;
                Some((pi, w, end, on))
            }
            _ => None,
        })
        .collect();
    let refused = |n: usize, w: PitchKey, said: &str| {
        let bar = doc.bars[at[&(n, doc.written_key(n, w))].2 .0].number;
        let kind = Refused::Tie(Tie::AloneReached { pitch: w, bar });
        refuse!(
            kind,
            "bar {bar}, line {}: the tie's end {said} on {} would be read as a tie's: write the tie",
            doc.text.note(n),
            pitch_name(w)
        )
        .bar(bar)
        .note(n)
    };
    for k in &ends {
        let (pi, w, on, _) = at[k];
        let open = opens.iter().any(|o| {
            let (pj, wj, _, end) = at[o];
            (pj, wj) == (pi, w) && le(end, on)
        });
        let tied = ties
            .iter()
            .any(|&(pj, wj, end, lands)| (pj, wj) == (pi, w) && le(end, on) && le(on, lands));
        if open || tied {
            return Err(refused(k.0, w, "`~:end`"));
        }
    }
    for k in &opens {
        let (pi, w, _, end) = at[k];
        let tied = ties
            .iter()
            .any(|&(pj, wj, from, lands)| (pj, wj) == (pi, w) && le(from, end) && le(end, lands));
        if tied {
            return Err(refused(k.0, w, "`~:open`"));
        }
    }
    Ok(())
}

/// A bar's glissandos and ottava lines as spans, given those open as it starts. A glissando
/// runs from its note to the note it lands on (`landed`: those the bar's glissandos land on).
/// An ottava line is paired as [`ottavas`] took it: a voice's own by its line, a staff's by
/// time across its voices' lines.
pub(crate) fn link_lines(
    doc: &mut Score,
    bi: usize,
    landed: &[usize],
    gliss_from: &mut BTreeMap<VoiceKey, usize>,
    own: &mut BTreeMap<VoiceKey, MarkId>,
    staff: &mut BTreeMap<(String, u8), MarkId>,
) {
    let mut gliss: Vec<(usize, usize)> = Vec::new();
    let mut lines: Vec<MarkPair> = Vec::new();
    for (vk, items) in voices_placed(&doc.parts, bi) {
        for item in items {
            let Item::Note(n) = item else { continue };
            if landed.contains(n) {
                gliss.extend(gliss_from.remove(&vk).map(|from| (from, *n)));
            }
            let alone = doc.lone_notes.get(n).is_some_and(|l| l.gliss_open);
            if doc.notes[*n].gliss_start && !alone {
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
            // (a line said alone pairs with nothing)
            if doc.lone_marks.contains(&id) {
                continue;
            }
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
    /// Those of them that land on the grace note the voice goes on with (`~g`).
    pub(crate) to_grace: Vec<PitchKey>,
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
                // (a grace note's slur begun `(>`: its marks a moment before its time)
                let at = match doc.text.early_slurs.contains(n) {
                    true => ev.onset + Q::new(-1, 1 << 20),
                    false => ev.onset,
                };
                marks.push((at, vi, mark));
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
                    let line = doc.text.note(n);
                    return Err(refuse!(
                        Refused::Slur(Slur::NamedEndsNeverBegan { name: k }),
                        "bar {number}, line {line}: the slur `){k}` ends was never begun (`({k}`)"
                    )
                    .bar(number)
                    .voice(vk)
                    .line(line)
                    .note(n));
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
                    let line = doc.text.note(n);
                    return Err(refuse!(
                        Refused::Slur(Slur::EndsNeverBegan),
                        "bar {number}, line {line}: a slur ends that never began"
                    )
                    .bar(number)
                    .voice(vk)
                    .line(line)
                    .note(n));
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
                let k = (1..=16u8).find(|k| !used.contains(k)).ok_or_else(|| {
                    let kind = Refused::TooManyOpen { what: "slurs" };
                    refuse!(kind, "bar {number}: more than 16 slurs open at once").bar(number)
                })?;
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
                    let line = doc.text.note(n);
                    return Err(refuse!(
                        Refused::Slur(Slur::NamedBeginsWhileOpen {
                            name: k,
                            from_bar: b
                        }),
                        "bar {number}, line {line}: a slur `({k}` begins while the one of that name from bar {b} is open"
                    )
                    .bar(number)
                    .voice(vk)
                    .line(line)
                    .note(n));
                }
            }
            Ok(())
        },
    )
}

/// The hairpins open, by staff and number (1, or `\<2`'s): what kind, from which bar, and
/// the mark that opened it.
pub(crate) type Hairpins = BTreeMap<(String, u8, u8), (Option<&'static str>, i64, Option<MarkId>)>;
/// The lines of dashes open, by the voice that opened each: (from the bar, the mark that opened
/// it).
pub(crate) type Dashes = BTreeMap<VoiceKey, (i64, MarkId)>;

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
        // (one alone, `\<:open` `\!:alone`, pairs with nothing)
        DirKind::Wedge(w, k) if k > 0 => Some((vk.0.clone(), vk.1, k, w, d.id)),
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
                ("stop", None) => {
                    let kind = Refused::Hairpin(Hairpin::ClosesNone {
                        staff: (part.clone(), staff),
                        number: k,
                    });
                    let said = refuse!(
                        kind,
                        "bar {number}: \\!{nth} closes no hairpin on {part}.{staff}"
                    );
                    return Err(said.bar(number));
                }
                ("stop", Some(_)) => {
                    e.0 = None;
                    pairs.extend(e.2.take().map(|from| (from, id)));
                }
                (_, Some(_)) => {
                    let kind = Refused::Hairpin(Hairpin::OpensWhileOpen {
                        staff: (part.clone(), staff),
                        number: k,
                        from_bar: e.1,
                    });
                    let said = refuse!(kind, "bar {number}: a hairpin opens on {part}.{staff} while one from bar {} is open (close it with \\!{nth})", e.1);
                    return Err(said.bar(number));
                }
                (w, None) => *e = (Some(w), number, Some(id)),
            }
            Ok(())
        },
    )
}

/// A bar's lines of dashes, in time order: each opens in its voice (one at a time there, and
/// at most 16 at once in a part); `\--` closes its own voice's line, or where that has none
/// open, one another voice of its staff opened. (Every bar whose lines pair a voice's line at a
/// time, as they were taken before, pairs so too.) A line said by a name (`--2`) is apart from
/// those: the part's `\--2` ends it, wherever it opened and whatever else is open. One said
/// alone (`--:open`, `\--:end`) pairs with nothing. Their numbers, and a `\--`'s side of the
/// staff, are derived ([`number_dashes`]).
pub(crate) fn pair_dashes(
    doc: &Score,
    bi: usize,
    dashes: &mut Dashes,
    named: &mut BTreeMap<(String, u8), (i64, MarkId)>,
    pairs: &mut Vec<MarkPair>,
) -> Result<()> {
    let number = doc.bars[bi].number;
    let marks = marks_of(doc, bi, |vk, ii, d| match d.kind {
        _ if doc.lone_marks.contains(&d.id) => None,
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
    let name_of = |vk: &VoiceKey, ii: usize| -> Option<u8> {
        match voice_placed(&doc.parts, bi, vk).and_then(|v| v.get(ii)) {
            Some(Item::Dir(d)) => doc.dash_names.get(&d.id).copied(),
            _ => None,
        }
    };
    let mut state = (std::mem::take(dashes), std::mem::take(named));
    let done = in_order(
        Order::ByTime,
        marks,
        &mut state,
        |m, (dashes, named)| {
            m.2 && match name_of(&m.0, m.1) {
                Some(k) => named.contains_key(&(m.0 .0.clone(), k)),
                None => closed_by(&m.0, dashes).is_some(),
            }
        },
        |(vk, ii, _), (dashes, named)| {
            let who = format!("{}.{}/{}", vk.0, vk.1, vk.2);
            let Some(Item::Dir(d)) = voice_placed(&doc.parts, bi, &vk).and_then(|v| v.get(ii))
            else {
                return Ok(());
            };
            let id = d.id;
            let open_here = |dashes: &Dashes, named: &BTreeMap<(String, u8), (i64, MarkId)>| {
                dashes.keys().filter(|k| k.0 == vk.0).count()
                    + named.keys().filter(|k| k.0 == vk.0).count()
            };
            match (&d.kind, doc.dash_names.get(&id).copied()) {
                (DirKind::Words { dashes: true, .. }, Some(k)) => {
                    if let Some(&(from, _)) = named.get(&(vk.0.clone(), k)) {
                        let kind =
                            Refused::Dashes(DashesRefused::OpensWhileOpen { from_bar: from });
                        let said = refuse!(kind, "bar {number}: a line of dashes `--{k}` opens in {who} while the one of that name from bar {from} is open (close it with \\--{k})");
                        return Err(said.bar(number).voice(vk));
                    }
                    if open_here(dashes, named) >= 16 {
                        let kind = Refused::TooManyOpen {
                            what: "lines of dashes",
                        };
                        let said = refuse!(
                            kind,
                            "bar {number}: more than 16 lines of dashes open at once"
                        );
                        return Err(said.bar(number).voice(vk));
                    }
                    named.insert((vk.0.clone(), k), (number, id));
                }
                (DirKind::Words { dashes: true, .. }, None) => {
                    if let Some(&(from, _)) = dashes.get(&vk) {
                        let kind =
                            Refused::Dashes(DashesRefused::OpensWhileOpen { from_bar: from });
                        let said = refuse!(kind, "bar {number}: a line of dashes opens in {who} while the one from bar {from} is open (close it with \\--)");
                        return Err(said.bar(number).voice(vk));
                    }
                    // (the lines open in a part at once are told apart by 16 numbers)
                    if open_here(dashes, named) >= 16 {
                        let kind = Refused::TooManyOpen {
                            what: "lines of dashes",
                        };
                        let said = refuse!(
                            kind,
                            "bar {number}: more than 16 lines of dashes open at once"
                        );
                        return Err(said.bar(number).voice(vk));
                    }
                    dashes.insert(vk.clone(), (number, id));
                }
                (DirKind::DashesStop, Some(k)) => {
                    let Some((_, from)) = named.remove(&(vk.0.clone(), k)) else {
                        let kind = Refused::Dashes(DashesRefused::EndsNone);
                        let said = refuse!(
                            kind,
                            "bar {number}: \\--{k} ends no line of dashes `--{k}` in {}",
                            vk.0
                        );
                        return Err(said.bar(number).voice(vk));
                    };
                    pairs.push((from, id));
                }
                (DirKind::DashesStop, None) => {
                    let Some((_, from)) = closed_by(&vk, dashes).and_then(|v| dashes.remove(&v))
                    else {
                        let kind = Refused::Dashes(DashesRefused::EndsNone);
                        let said =
                            refuse!(kind, "bar {number}: \\-- ends no line of dashes in {who}");
                        return Err(said.bar(number).voice(vk));
                    };
                    pairs.push((from, id));
                }
                _ => {}
            }
            Ok(())
        },
    );
    (*dashes, *named) = state;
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
    pub(crate) fn never_lands(&self) -> Refusal {
        let kind = Refused::Tie(Tie::NeverLands {
            pitch: self.pitch,
            from_bar: self.from_bar,
            held: true,
        });
        refuse!(
            kind,
            "a tie on {} in {}.{}/{} from bar {} never lands",
            pitch_name(self.pitch),
            self.from.0,
            self.from.1,
            self.from.2,
            self.from_bar
        )
        .bar(self.from_bar)
        .voice(self.from.clone())
        .note(self.note)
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
            None if h.from_bi < bi => return Err(h.never_lands()),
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
    // (`~=`: onto the same sound spelt otherwise, where none of its spelling is there)
    let respelt = matches!(&doc.notes[note].kind, Kind::Pitches(ps)
        if ps.iter().any(|p| p.respelt && doc.sounding_key(note, p) == w));
    let find = |alike: &dyn Fn(PitchKey) -> bool| {
        voices_placed(&doc.parts, ends.0)
            .filter(|(vk, _)| vk.0 == from.0 && vk != from)
            .flat_map(|(_, items)| items)
            .find_map(|it| match it {
                Item::Note(n) => {
                    let ev = &doc.notes[*n];
                    let Kind::Pitches(ps) = &ev.kind else {
                        return None;
                    };
                    let k = ps
                        .iter()
                        .map(|p| doc.sounding_key(*n, p))
                        .find(|k| alike(*k))?;
                    (ev.grace.is_none() && ev.onset == ends.1).then_some((*n, k))
                }
                Item::Dir(_) => None,
            })
    };
    let found = find(&|k| k == w).or_else(|| {
        respelt
            .then(|| find(&|k| Pitch::midi(k) == Pitch::midi(w)))
            .flatten()
    });
    match found {
        Some((n, k)) => {
            let (from, to) = (doc.written_key(note, w), doc.written_key(n, k));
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

pub(crate) fn pitch_name(k: (char, i8, i8)) -> String {
    Pitch {
        step: k.0,
        alter: k.1,
        octave: k.2,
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
    .name()
}

/// A bar's lines of words given to its notes, syllable by syllable, each with its verse's
/// language; `_` holds the syllable before over its note. (Where each syllable stands in its
/// word is derived: [`place_syllabic`].)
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
            let kind = Refused::Lyrics(Lyrics::Count {
                tokens: tokens.len(),
                sung: sung.len(),
            });
            return Err(refuse!(
                kind,
                "bar {number}, line {ln}: {} lyric token(s) for {} sung note(s) ({}); a note with no new syllable takes `_` (the word held) or `*` (nothing)",
                tokens.len(),
                sung.len(),
                notes.join(" ")
            )
            .bar(number)
            .voice(vk)
            .line(ln));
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
                        let kind = Refused::Lyrics(Lyrics::HoldsNothing);
                        let said = refuse!(
                            kind,
                            "bar {number}, line {ln}: `_` with no syllable before it"
                        );
                        return Err(said.bar(number).voice(vk).line(ln).note(n));
                    }
                }
                "*" => {}
                _ => {
                    let (mut text, cont) = lyric_text(tok);
                    // (`ser,_`: its extender drawn over the notes after it that take no token)
                    let extend = text.len() > 1 && text.ends_with('_');
                    if extend {
                        text.pop();
                    }
                    if text.is_empty() {
                        let kind = Refused::Lyrics(Lyrics::NoLetters { token: tok.clone() });
                        let said = refuse!(
                            kind,
                            "bar {number}, line {ln}: a lyric token {tok:?} has no letters"
                        );
                        return Err(said.bar(number).voice(vk).line(ln).note(n));
                    }
                    doc.notes[n].lyrics.insert(
                        verse,
                        Syllable {
                            text,
                            continues: cont,
                            extend,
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
