//! The said layer of a score as one text, for comparing two scores: they say the same exactly
//! when their [`dump`]s are equal, and a `diff` of two dumps reads as what one says and the
//! other does not.
//!
//! In it: the header (meta, the parts but for their measures, the key, time, clefs, staff
//! details, drums and tempo), every bar's frame, every measure's said lines in order with every
//! said field of each note (pitches as written) and of each mark (its kind as written), and
//! every span, its ends named by where they are written (and where several of a kind start or
//! end on one note, their order there, which is the order they are written in).
//!
//! Left out:
//! - names: [`EventId`]s and [`MarkId`]s (a span's end is named by its bar, its voice and its
//!   place in the voice's line, and a tie's by the pitch as written there), and the text's
//!   line numbers ([`TextMap`]);
//! - what placing works out: [`Derived`], [`DerivedMark`], [`Measure::implied`], a span's
//!   number, and the onsets and lengths (`NoteEv::onset`, `NoteEv::dur`, `DirEv::at`), which
//!   are caches of the lines' order and values;
//! - what a score read from a file keeps of it: the file ([`Score::source`]), the measures
//!   written anew and the closed ones ([`Score::gaps`]), and the next mark id;
//! - the counts by which `.fmn` says slurs (`slur_starts`, `slur_stops`, the named slurs'
//!   names) and the names of lines of dashes ([`Score::dash_names`]): a placed score has a span
//!   for every slur and line they say, and the spans are in.
//!
//! Kept although they say spans: a pitch's tie (`~`, held `~~`) and a note's glissando start.
//! Each says something no span does in some score: a grace note's tie that lands on no note
//! (left out of what is written, [`Derived::dropped_ties`]), a tie that lands on a note another
//! tie already lands on (no span of its own), and a glissando out of a grace note that pairs
//! with no landing. The trill's line flags are kept too: they are the note's own marks.

use crate::model::*;
use std::collections::BTreeMap;
use std::fmt::Write as _;

/// Where a note or a mark is written: (bar, part, staff, voice, place in the voice's line).
type At = (usize, String, u8, u8, usize);

/// The said layer of `score` as text: see the module.
pub fn dump(score: &Score) -> String {
    // (every field named: those said are dumped below, the others left out)
    let Score {
        meta: _,
        parts: _,
        key: _,
        key_unstated: _,
        time: _,
        own_keys: _,
        own_times: _,
        clefs: _,
        staff_details: _,
        drums: _,
        tempo: _,
        bars: _,
        notes: _,
        spans: _,
        brackets: _,
        fretboards: _,
        lone_marks: _,
        lone_notes: _,
        loudness: _,
        dash_names: _,
        derived: _,
        derived_marks: _,
        carries: _,
        text: _,
        next_mark: _,
        #[cfg(feature = "read")]
            source: _,
        given: _,
        given_marks: _,
        given_spans: _,
        header_gaps: _,
        doubts: _,
    } = score;
    let mut x = String::new();
    header(&mut x, score);
    let mut notes: BTreeMap<EventId, At> = BTreeMap::new();
    let mut marks: BTreeMap<MarkId, At> = BTreeMap::new();
    for (bi, frame) in score.bars.iter().enumerate() {
        let _ = writeln!(x, "bar {bi} {frame:?}");
        for p in &score.parts {
            for ((_, s, v), items) in p.voices(bi) {
                let _ = writeln!(x, "bar {bi} part {} staff/voice {s}/{v}", p.id);
                for (ii, item) in items.iter().enumerate() {
                    let at = (bi, p.id.clone(), s, v, ii);
                    match item {
                        Item::Note(n) => {
                            let _ = writeln!(x, "  {ii} {}", note(&score.notes[*n]));
                            if let Some(l) = score.lone_notes.get(n).filter(|l| !l.is_empty()) {
                                let _ = writeln!(x, "  {ii} alone {l:?}");
                            }
                            notes.insert(*n, at);
                        }
                        Item::Dir(d) => {
                            let DirEv { kind, at: _, id } = d;
                            let _ = match score.brackets.get(id) {
                                None => writeln!(x, "  {ii} mark {kind:?}"),
                                Some(b) => writeln!(x, "  {ii} mark {kind:?} drawn {b:?}"),
                            };
                            if let Some(f) = score.fretboards.get(id) {
                                let _ = writeln!(x, "  {ii} fretboard {f:?}");
                            }
                            if score.lone_marks.contains(id) {
                                let _ = writeln!(x, "  {ii} alone");
                            }
                            if let Some(l) = score.loudness.get(id) {
                                let _ = writeln!(x, "  {ii} loudness {l}");
                            }
                            marks.insert(*id, at);
                        }
                    }
                }
            }
        }
    }
    let place = |a: &Anchor| -> String {
        let at = match a {
            Anchor::Mark(id) => marks.get(id),
            a => a.note().and_then(|n| notes.get(&n)),
        };
        let mut s = match at {
            Some((bi, p, st, v, ii)) => format!("bar {bi} {p}.{st}/{v} #{ii}"),
            None => "(not in a said line)".to_owned(),
        };
        if let Anchor::Pitch(_, k) = a {
            let _ = write!(s, " {}", key_name(*k));
        }
        s
    };
    // (where more than one span of a kind starts or ends on a note, their order there is said:
    // it is the order they are written in)
    let all: Vec<&Span> = score.spans.iter().collect();
    let rank = |i: usize, of: fn(&Span) -> Option<EventId>| -> String {
        let (kind, note) = (all[i].kind, of(all[i]));
        let same = |s: &Span| s.kind == kind && note.is_some() && of(s) == note;
        let k = all[..i].iter().filter(|s| same(s)).count();
        if all.iter().filter(|s| same(s)).count() > 1 {
            format!(" (#{} there)", k + 1)
        } else {
            String::new()
        }
    };
    let mut spans: Vec<String> = all
        .iter()
        .enumerate()
        .map(|(i, sp)| {
            let Span {
                kind,
                start,
                end,
                number: _,
            } = sp;
            let end = end.as_ref().map_or("nowhere".to_owned(), &place);
            let starts = rank(i, |s| s.start.note());
            let ends = rank(i, |s| s.end.as_ref().and_then(Anchor::note));
            format!("span {kind:?} {}{starts} -> {end}{ends}", place(start))
        })
        .collect();
    spans.sort();
    for s in spans {
        let _ = writeln!(x, "{s}");
    }
    // the given layer, where there is one (a score from `.fmn` has none, and dumps as before)
    let mut given: Vec<String> = Vec::new();
    for (n, g) in &score.given {
        let at = place(&Anchor::Note(*n));
        given.push(format!("given {at} {g:?}"));
    }
    for (id, g) in &score.given_marks {
        let at = place(&Anchor::Mark(*id));
        given.push(format!("given {at} {g:?}"));
    }
    for (id, g) in &score.given_spans {
        let Some(sp) = score.spans.get(*id) else {
            continue;
        };
        let end = sp.end.as_ref().map_or("nowhere".to_owned(), &place);
        given.push(format!(
            "given span {:?} {} -> {end} {g:?}",
            sp.kind,
            place(&sp.start)
        ));
    }
    given.sort();
    for p in &score.parts {
        for (bi, m) in p.measures.iter().enumerate() {
            if let Some(g) = &m.given {
                given.push(format!("given bar {bi} part {} {g:?}", p.id));
            }
        }
    }
    for g in given {
        let _ = writeln!(x, "{g}");
    }
    x
}

fn header(x: &mut String, score: &Score) {
    for (k, v) in &score.meta {
        let _ = writeln!(x, "meta {k:?} {v:?}");
    }
    for p in &score.parts {
        let Part {
            id,
            name,
            staves,
            program,
            sound,
            lang,
            drums,
            transpose,
            measures: _,
        } = p;
        let _ = writeln!(
            x,
            "part {id:?} name={name:?} staves={staves} program={program} sound={sound:?} lang={lang:?} drums={drums} transpose={transpose:?}"
        );
    }
    let _ = writeln!(x, "key {:?}", score.key);
    if score.key_unstated {
        let _ = writeln!(x, "key unstated");
    }
    let _ = writeln!(x, "time {:?}", score.time);
    for k in &score.own_keys {
        let _ = writeln!(x, "own key {k:?}");
    }
    for t in &score.own_times {
        let _ = writeln!(x, "own time {t:?}");
    }
    for c in &score.clefs {
        let _ = writeln!(x, "clef {c:?}");
    }
    for (p, st, lines, tuning) in &score.staff_details {
        let tuning: Vec<String> = tuning.iter().map(pitch).collect();
        let _ = writeln!(x, "staff {p:?} {st} lines={lines:?} tuning={tuning:?}");
    }
    for d in &score.drums {
        let _ = writeln!(x, "drum {d:?}");
    }
    let _ = writeln!(x, "tempo {:?}", score.tempo);
}

fn key_name(k: PitchKey) -> String {
    let (step, alter, octave) = k;
    let p = Pitch {
        step,
        alter,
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
    };
    p.name()
}

/// A pitch as written, with its marks: `!` forced, `?` in parentheses, `[]` in brackets, `~` a
/// tie, `~~` a held tie.
fn pitch(p: &Pitch) -> String {
    let Pitch {
        step,
        alter,
        octave,
        force,
        bracket,
        tie,
        held,
        respelt,
        to_grace,
        tie_open,
        tie_end,
        drawn,
    } = *p;
    let mut s = key_name((step, alter, octave));
    s.push_str(match force {
        Some(true) => "!",
        Some(false) => "?",
        None => "",
    });
    if bracket {
        s.push_str("[]");
    }
    if tie {
        s.push_str(if held { "~~" } else { "~" });
    } else if held {
        s.push_str("(held)");
    }
    if respelt {
        s.push('=');
    }
    if to_grace {
        s.push('g');
    }
    if tie_end {
        s.push_str("~:end");
    }
    if tie_open {
        s.push_str("~:open");
    }
    if drawn != PitchDrawn::default() {
        s.push_str(&format!("{drawn:?}"));
    }
    s
}

/// A note's said fields, those not at their default only.
fn note(ev: &NoteEv) -> String {
    let NoteEv {
        kind,
        base,
        dots,
        tuplets,
        fingers,
        tremolo,
        gliss_start,
        on_staff,
        grace,
        steal,
        notehead,
        head_fill,
        cue,
        scale,
        wavy_start,
        wavy_stop,
        wavy_whole,
        silent,
        // (said by the spans)
        slur_starts: _,
        slur_stops: _,
        named_slur_starts: _,
        named_slur_stops: _,
        articulations,
        lyrics,
        // (caches)
        dur: _,
        onset: _,
        manual_beam,
    } = ev;
    let mut s = String::from("note ");
    match kind {
        Kind::Pitches(ps) => {
            let ps: Vec<String> = ps.iter().map(pitch).collect();
            let _ = write!(s, "<{}>", ps.join(" "));
        }
        Kind::Rest => s.push('r'),
        Kind::BarRest => s.push('R'),
        Kind::Space => s.push('s'),
    }
    let _ = write!(s, " /{base}{}", ".".repeat(*dots as usize));
    let mut field = |name: &str, shown: Option<String>| {
        if let Some(v) = shown {
            let _ = write!(s, " {name}={v}");
        }
    };
    let flag = |b: bool| b.then(|| "yes".to_owned());
    let list = |v: &[String]| (!v.is_empty()).then(|| format!("{v:?}"));
    field(
        "tuplets",
        (!tuplets.is_empty()).then(|| format!("{tuplets:?}")),
    );
    field(
        "fingers",
        (!fingers.is_empty()).then(|| format!("{fingers:?}")),
    );
    field("tremolo", tremolo.map(|t| format!("{t:?}")));
    field("gliss", flag(*gliss_start));
    field("on_staff", on_staff.map(|o| o.to_string()));
    field(
        "grace",
        grace.map(|g| if g { "slashed" } else { "plain" }.to_owned()),
    );
    field("steal", (*steal != 0).then(|| steal.to_string()));
    field("head", notehead.map(str::to_owned));
    field("head_fill", head_fill.map(|f| f.to_string()));
    field("cue", flag(*cue));
    field("scale", scale.map(|sc| format!("{sc:?}")));
    field("trill_line_start", flag(*wavy_start));
    field("trill_line_stop", flag(*wavy_stop));
    field("trill_line_whole", flag(*wavy_whole));
    field("silent", flag(*silent));
    field("marks", list(articulations));
    field("beam", manual_beam.map(|b| b.to_string()));
    for (verse, l) in lyrics {
        let Syllable {
            text,
            continues,
            extend,
            lang,
        } = l;
        let mut syl = format!("{text:?}");
        if *continues {
            syl.push('-');
        }
        if *extend {
            syl.push_str("__");
        }
        if let Some(lang) = lang {
            let _ = write!(syl, "@{lang}");
        }
        field(&format!("verse{verse}"), Some(syl));
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fmn;

    const HEAD: &str =
        "title: T\npart V \"Voice\" voice\npart P \"Piano\" piano\nkey -2 major\ntime 2/4\n";

    fn said(body: &str) -> String {
        let (score, _) = fmn::parse(&format!("{HEAD}{body}")).unwrap_or_else(|e| panic!("{e:#}"));
        dump(&score)
    }

    const BODY: &str = "bar 1\nV: c5/8( d5) e5/4~\nV lyrics: glo- ri- a\nP.1: \\p c4/4 \\< d4 \\!\nP.2: R\nbar 2\nV: e5/4 f5/8. g5/16\nV lyrics: a- men\nP.1: R\nP.2: c3/2\n";

    #[test]
    fn the_same_text_twice_says_the_same() {
        assert_eq!(said(BODY), said(BODY));
        let d = said(BODY);
        // (and it says what was said: a line per note, the spans by where they are)
        assert!(d.contains("bar 0 part V staff/voice 1/1"), "{d}");
        assert!(d.contains("verse1=\"glo\"-"), "{d}");
        assert!(
            d.contains("span Slur bar 0 V.1/1 #0 -> bar 0 V.1/1 #1"),
            "{d}"
        );
        assert!(
            d.contains("span Tie(Next) bar 0 V.1/1 #2 e5 -> bar 1 V.1/1 #0 e5"),
            "{d}"
        );
    }

    #[test]
    fn a_text_changed_in_one_said_thing_says_otherwise() {
        let base = said(BODY);
        for changed in [
            BODY.replace("f5/8. g5/16", "f5/8. gs5/16"),
            BODY.replace("f5/8. g5/16", "f5/16 g5/8."),
            BODY.replace("a- men", "a- man"),
            BODY.replace("c5/8( d5) e5/4~", "c5/8( d5 e5/4)~"),
            BODY.replace("\\p c4/4", "\\f c4/4"),
        ] {
            assert_ne!(said(&changed), base, "{changed}");
        }
    }

    #[test]
    fn comments_spacing_and_the_order_of_a_bars_lines_say_nothing() {
        let other = "# a comment\nbar 1\nP.2: R   # the left hand rests\nV:   c5/8(  d5)   e5/4~\nP.1: \\p c4/4 \\< d4 \\!\nV lyrics: glo- ri- a\n\nbar 2\nV lyrics: a- men\nP.2: c3/2\nP.1: R\nV: e5/4 f5/8. g5/16\n";
        assert_eq!(said(other), said(BODY));
    }

    #[test]
    fn the_order_of_the_slurs_ending_on_a_note_is_said() {
        // two slurs end on e5, the one from c5 first or the one from d5 first: written in
        // that order, so not the same score
        let (a, b) = (
            "bar 1\nV: c5/8(1 d5( e5)1) f5\nV lyrics: a b c d\nP.1: R\nP.2: R\n",
            "bar 1\nV: c5/8( d5(1 e5))1 f5\nV lyrics: a b c d\nP.1: R\nP.2: R\n",
        );
        let xml = |body: &str| {
            let (score, _) = fmn::parse(&format!("{HEAD}{body}")).unwrap();
            crate::musicxml::write(&score).unwrap()
        };
        assert_ne!(xml(a), xml(b));
        assert_ne!(said(a), said(b), "{}", said(a));
    }

    /// What placing may add to what a text said: the spans pairing finds (every `span` line),
    /// and the syllables it hands from a bar's lines of words to their notes (each note's
    /// `verseN=` fields). Everything else the dump says is the same before placing and after.
    fn without_what_placing_adds(dump: &str) -> String {
        dump.lines()
            .filter(|l| !l.starts_with("span "))
            .map(|l| match l.find(" verse") {
                Some(i) if l.trim_start().split(' ').nth(1) == Some("note") => &l[..i],
                _ => l,
            })
            .map(|l| format!("{l}\n"))
            .collect()
    }

    #[test]
    fn placing_changes_nothing_the_text_said() {
        let texts = [
            // a staff's ottava across a bar line, and a tie from under it to a note not under it
            "bar 1\nV: c5/2\nV lyrics: la\nP.1: c5/4 \\8va c5~\nP.2: \\8vb c3/2\nbar 2\nV: R\nP.1: \\loco c6/4 c6\nP.2: c3/4 \\loco c3\n",
            // a voice's own ottava; the left hand has no line in either bar
            "bar 1\nP.1: \\8va:voice c5/4 c5~\nP.1/2: c4/4 c4\nbar 2\nP.1: c5/4 \\loco c5\nP.1/2: c4/2\n",
            // lines of dashes, and a hairpin said with its number
            "bar 1\nV: c5/2\nV lyrics: la\nP.1: _\"cresc.\"-- c5/4 \\<2 d5 \\!2 \\--\nP.2: _\"dim.\"-- c3/2 \\--\n",
            // a grace note's tie that lands on no note
            "bar 1\nV: g:g4/16~ f4/2\nV lyrics: Voi\nP.1: R\nP.2: R\n",
            // a pickup and a short last bar, a staff with no line in each
            "bar 0 pickup\nV: c5/8\nV lyrics: Ah\nP.1: c4/8\nbar 1\nV: d5/2\nV lyrics: _\nP.1: R\nP.2: R\nbar 2 short\nV: e5/4\nV lyrics: oh\nP.1: e4/4\n",
        ];
        for body in texts {
            let text = format!("{HEAD}{body}");
            let mut score = Score::new();
            let mut words = fmn::Words::default();
            fmn::parse_lines(&text, &mut score, &mut words).unwrap();
            let before = dump(&score);
            let mut warnings = Vec::new();
            fmn::check_and_place(&mut score, &words, &mut warnings)
                .unwrap_or_else(|e| panic!("{e:#}\n{text}"));
            let after = dump(&score);
            // (before placing nothing is paired and no syllable is on its note)
            assert_eq!(without_what_placing_adds(&before), before, "{text}");
            assert_eq!(without_what_placing_adds(&after), before, "{text}");
            assert_ne!(after, before, "{text}");
        }
        // a tie's ends name their pitches as written: out of c5 under 8va, onto c6 not under it
        let text = format!("{HEAD}{}", texts[0]);
        let (score, _) = fmn::parse(&text).unwrap();
        let d = dump(&score);
        assert!(
            d.contains("span Tie(Next) bar 0 P.1/1 #2 c5 -> bar 1 P.1/1 #1 c6"),
            "{d}"
        );
        assert!(d.contains("  2 note <c5~> /4\n") && d.contains("  0 mark Octave(0)\n"));
    }
}
