//! A `Score` written as MusicXML.

#[cfg(feature = "read")]
pub mod read;
#[cfg(feature = "read")]
pub mod source;
#[cfg(feature = "read")]
pub mod splice;
pub mod text;
#[cfg(feature = "read")]
pub mod xml;

use crate::all::*;
use crate::refusal::{refuse, Kind as Refused, Refusal, Result, Write as Writes};

/// What a bar states for each staff of a part (a key, a time): at the first bar what holds
/// there, later only what the bar's own lines say.
pub(crate) fn stated<T: Clone>(
    header: Option<&Held<T>>,
    score: Option<&T>,
    own: &[(Scope, T)],
    p: &Part,
) -> Vec<Option<T>> {
    let mut out: Vec<Option<T>> = (1..=p.staves)
        .map(|st| header.map(|h| h.of(&p.id, st).clone()))
        .collect();
    if let Some(v) = score {
        out.fill(Some(v.clone()));
    }
    for (scope, v) in own {
        for st in 1..=p.staves {
            if scope.covers(&p.id, st) {
                out[st as usize - 1] = Some(v.clone());
            }
        }
    }
    out
}

/// What [`stated`] found as MusicXML: one element for the part where its staves agree, else
/// one a staff, numbered.
pub(crate) fn per_staff<T: PartialEq>(
    vals: &[Option<T>],
    xml: impl Fn(&T, Option<u8>) -> String,
) -> String {
    if let Some(Some(first)) = vals.first() {
        if vals.iter().all(|v| v.as_ref() == Some(first)) {
            return xml(first, None);
        }
    }
    let mut out = String::new();
    for (i, v) in vals.iter().enumerate() {
        if let Some(v) = v {
            out.push_str(&xml(v, Some(i as u8 + 1)));
        }
    }
    out
}

/// A jump mark as MusicXML: its sign or words, with the `<sound>` a player follows.
pub(crate) fn jump_xml(jump: Jump) -> String {
    let (mark, sound) = match jump {
        Jump::Segno => ("<segno/>".to_owned(), "segno=\"s1\""),
        Jump::Coda => ("<coda/>".to_owned(), "coda=\"c1\""),
        Jump::ToCoda => ("<words>To Coda</words>".to_owned(), "tocoda=\"c1\""),
        Jump::Fine => ("<words>Fine</words>".to_owned(), "fine=\"yes\""),
        Jump::DalSegno(al) => (format!("<words>D.S.{al}</words>"), "dalsegno=\"s1\""),
        Jump::DaCapo(al) => (format!("<words>D.C.{al}</words>"), "dacapo=\"yes\""),
    };
    format!(
            "      <direction placement=\"above\"><direction-type>{mark}</direction-type><sound {sound}/></direction>\n"
        )
}

/// A tempo mark as MusicXML: its words, the metronome mark where the number is printed, then
/// `tail` (the voice and staff it is on) and the tempo to play at.
pub(crate) fn tempo_xml(words: &str, bpm: Option<Bpm>, tail: &str) -> String {
    let shown = bpm.filter(|b| b.shown);
    let mut marks = String::new();
    if !(words.is_empty() && shown.is_some()) {
        let _ = write!(
            marks,
            "<direction-type><words font-weight=\"bold\">{}</words></direction-type>",
            esc(words)
        );
    }
    if let Some(b) = shown {
        let _ = write!(
            marks,
            "<direction-type><metronome><beat-unit>{}</beat-unit>{}<per-minute>{}</per-minute></metronome></direction-type>",
            type_name(b.base),
            if b.dotted { "<beat-unit-dot/>" } else { "" },
            trim_float(b.per)
        );
    }
    let sound = bpm
        .map(|b| format!("<sound tempo=\"{}\"/>", trim_float(b.quarters)))
        .unwrap_or_default();
    format!("      <direction placement=\"above\">{marks}{tail}{sound}</direction>\n")
}

pub(crate) fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

pub(crate) fn type_name(base: u32) -> &'static str {
    match base {
        1 => "whole",
        2 => "half",
        4 => "quarter",
        8 => "eighth",
        16 => "16th",
        32 => "32nd",
        64 => "64th",
        128 => "128th",
        256 => "256th",
        BREVE => "breve",
        LONG => "long",
        MAXIMA => "maxima",
        _ => "64th",
    }
}

/// The divisions of a quarter note a score is written in: the fewest in which every note's
/// length and place is a whole number.
pub fn divisions(doc: &Score) -> i64 {
    doc.notes
        .iter()
        .map(|n| n.dur.d())
        .chain(doc.notes.iter().map(|n| n.onset.d()))
        .fold(1, lcm)
}

/// A score as MusicXML: its head, then each part's measures one after another
/// ([`write_measure`]).
pub fn write(doc: &Score) -> Result<String> {
    let divisions = divisions(doc);
    let mut x = String::new();
    x.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    x.push_str("<!DOCTYPE score-partwise PUBLIC \"-//Recordare//DTD MusicXML 4.0 Partwise//EN\" \"http://www.musicxml.org/dtds/partwise.dtd\">\n");
    x.push_str("<score-partwise version=\"4.0\">\n");
    if let Some(w) = doc.meta("work") {
        let _ = writeln!(x, "  <work><work-title>{}</work-title></work>", esc(w));
    }
    if let Some(n) = doc.meta("number") {
        let _ = writeln!(x, "  <movement-number>{}</movement-number>", esc(n));
    }
    if let Some(t) = doc.meta("title") {
        let _ = writeln!(x, "  <movement-title>{}</movement-title>", esc(t));
    }
    x.push_str("  <identification>\n");
    for (k, ty) in [
        ("composer", "composer"),
        ("lyricist", "lyricist"),
        ("arranger", "arranger"),
    ] {
        if let Some(v) = doc.meta(k) {
            let _ = writeln!(x, "    <creator type=\"{ty}\">{}</creator>", esc(v));
        }
    }
    if let Some(r) = doc.meta("rights") {
        let _ = writeln!(x, "    <rights>{}</rights>", esc(r));
    }
    x.push_str("    <encoding>\n");
    x.push_str("      <software>fermata-cli transcribe</software>\n");
    if let Some(d) = doc.meta("transcribed") {
        let _ = writeln!(x, "      <encoding-date>{}</encoding-date>", esc(d));
    }
    if let Some(t) = doc.meta("transcriber") {
        let _ = writeln!(x, "      <encoder>{}</encoder>", esc(t));
    }
    x.push_str("      <supports element=\"accidental\" type=\"yes\"/>\n");
    x.push_str("      <supports element=\"beam\" type=\"yes\"/>\n");
    x.push_str("      <supports element=\"stem\" type=\"yes\"/>\n");
    x.push_str("    </encoding>\n");
    if let Some(s) = doc.meta("source") {
        let _ = writeln!(x, "    <source>{}</source>", esc(s));
    }
    x.push_str("  </identification>\n");
    // the page's head: title, subtitle, composer, lyricist
    let mut credit = |ty: &str, words: &str, just: &str, valign: &str, size: u32| {
        let _ = writeln!(
            x,
            "  <credit page=\"1\"><credit-type>{ty}</credit-type><credit-words justify=\"{just}\" valign=\"{valign}\" font-size=\"{size}\">{}</credit-words></credit>",
            esc(words)
        );
    };
    if let Some(t) = doc.meta("title") {
        credit("title", t, "center", "top", 22);
    }
    if let Some(t) = doc.meta("subtitle") {
        credit("subtitle", t, "center", "top", 14);
    }
    if let Some(t) = doc.meta("composer") {
        credit("composer", t, "right", "bottom", 11);
    }
    if let Some(t) = doc.meta("lyricist") {
        credit("lyricist", t, "left", "bottom", 11);
    }
    x.push_str("  <part-list>\n");
    if doc.parts.len() > 1 {
        // nothing grouped: a voice over a piano reads as two systems' parts
    }
    for (pi, p) in doc.parts.iter().enumerate() {
        let id = format!("P{}", pi + 1);
        let _ = writeln!(x, "    <score-part id=\"{id}\">");
        let _ = writeln!(x, "      <part-name>{}</part-name>", esc(&p.name));
        let _ = writeln!(
            x,
            "      <score-instrument id=\"{id}-I1\"><instrument-name>{}</instrument-name><instrument-sound>{}</instrument-sound></score-instrument>",
            esc(&p.name),
            esc(&p.sound)
        );
        // the drums of a percussion staff's places, an instrument each
        let channel = if p.drums { 10 } else { pi + 1 };
        let drums = || doc.drums.iter().filter(|d| d.0 == p.id).enumerate();
        for (k, (_, _, _, name)) in drums() {
            let _ = writeln!(
                x,
                "      <score-instrument id=\"{id}-D{}\"><instrument-name>{}</instrument-name></score-instrument>",
                k + 1,
                esc(name)
            );
        }
        let _ = writeln!(
            x,
            "      <midi-instrument id=\"{id}-I1\"><midi-channel>{channel}</midi-channel><midi-program>{}</midi-program></midi-instrument>",
            p.program
        );
        for (k, (_, _, midi, _)) in drums() {
            // (MusicXML counts the unpitched notes from 1)
            let _ = writeln!(
                x,
                "      <midi-instrument id=\"{id}-D{}\"><midi-channel>{channel}</midi-channel><midi-program>{}</midi-program><midi-unpitched>{}</midi-unpitched></midi-instrument>",
                k + 1,
                p.program,
                *midi as u32 + 1
            );
        }
        x.push_str("    </score-part>\n");
    }
    x.push_str("  </part-list>\n");

    for pi in 0..doc.parts.len() {
        let _ = writeln!(x, "  <part id=\"P{}\">", pi + 1);
        for bi in 0..doc.bars.len() {
            write_measure(&mut x, doc, pi, bi, divisions)?;
        }
        x.push_str("  </part>\n");
    }
    x.push_str("</score-partwise>\n");
    Ok(x)
}

/// The divisions part `pi`'s measure of bar `bi` is written in where `divisions` are in force:
/// the least multiple of them in which every length and place in the measure is a whole number
/// (`divisions` themselves where they fit, as they always do in a score written whole).
pub fn measure_divisions(doc: &Score, pi: usize, bi: usize, divisions: i64) -> i64 {
    doc.parts[pi]
        .voices_placed(bi)
        .flat_map(|(_, items)| items)
        .filter_map(|i| match i {
            Item::Note(n) => Some(&doc.notes[*n]),
            Item::Dir(_) => None,
        })
        .fold(divisions, |a, ev| lcm(lcm(a, ev.dur.d()), ev.onset.d()))
}

/// Whether a note is written as a `<forward>` (time with nothing written, outside a tuplet).
fn is_forward(ev: &NoteEv) -> bool {
    ev.kind == Kind::Space && ev.tuplets.is_empty()
}

/// One part's measure of one bar, from `<measure>` to `</measure>`, into a part whose
/// `divisions` to the quarter note are in force where the measure stands (the whole score's,
/// when it is written whole; the file's there, when it is written into a file). It reads the
/// score and what was worked out for it, and nothing of the measures written before it.
///
/// Where a length or a place in the measure is not a whole number of `divisions`, the measure
/// is written in its own ([`measure_divisions`], a multiple of them): it **opens** by stating
/// them, first in the `<attributes>` it writes at its start (the schema has `<divisions>`
/// first there), or in an `<attributes>` of their own where it writes none; and it **closes**
/// by stating `divisions` again, in an `<attributes>` of their own at the end of its last
/// voice, so a reader keeping a running value has every duration of the measure in its own and
/// everything after it in `divisions`, and the measures after it are their bytes:
/// - every `<backup>` comes before the last voice, so the closing statement after the last
///   voice's last note is after every duration counted in the measure's own; the jumps at the
///   bar's end and the right barline (which have none) follow it;
/// - but where the last voice's last note is a `<forward>` whose length is a whole number of
///   `divisions`, the statement stands before that `<forward>`, which is written in
///   `divisions`: Verovio was seen to lose the space of a `<forward>` that was a measure's
///   last thing once an `<attributes>` stood after it (`docs/design/score-model.md`, section
///   9). A `<forward>` that is not a whole number of them stays before the statement.
///
/// The first measure states its divisions whether or not they are `divisions`, and closes as
/// any other where they are not.
pub fn write_measure(
    x: &mut String,
    doc: &Score,
    pi: usize,
    bi: usize,
    divisions: i64,
) -> Result<()> {
    let (p, bar) = (&doc.parts[pi], &doc.bars[bi]);
    let own = measure_divisions(doc, pi, bi, divisions);
    let dur = |q: Q| -> i64 { q.n() * (own / q.d()) };
    let dur_after = |q: Q| -> i64 { q.n() * (divisions / q.d()) };
    let closing = format!(
        "      <attributes><divisions>{divisions}</divisions></attributes>
"
    );
    let header_keys = Held::new(doc.key.clone(), &doc.own_keys);
    let header_times = doc.time.map(|t| Held::new(t, &doc.own_times));
    // the part's drums by place, as the instruments its notes name
    let drums: Vec<(DrumPlace, String)> = doc
        .drums
        .iter()
        .filter(|d| d.0 == p.id)
        .enumerate()
        .map(|(k, d)| (d.1, format!("P{}-D{}", pi + 1, k + 1)))
        .chain(
            doc.drums
                .iter()
                .any(|d| d.0 == p.id)
                .then(|| (('-', 0, None), format!("P{}-I1", pi + 1))),
        )
        .collect();
    let implicit = if bar.pickup { " implicit=\"yes\"" } else { "" };
    let _ = writeln!(x, "    <measure number=\"{}\"{implicit}>", bar.number);
    if bar.new_page {
        x.push_str("      <print new-page=\"yes\"/>\n");
    } else if bar.new_system {
        x.push_str("      <print new-system=\"yes\"/>\n");
    }
    // an ending starts where the bar before is in no ending or another,
    // and ends where the bar after is
    let ending_starts = bar.ending.is_some() && (bi == 0 || doc.bars[bi - 1].ending != bar.ending);
    let ending_ends =
        bar.ending.is_some() && doc.bars.get(bi + 1).is_none_or(|n| n.ending != bar.ending);
    let start_mark = match (&bar.ending, ending_starts) {
        (Some(n), true) => format!("<ending number=\"{n}\" type=\"start\">{n}.</ending>"),
        _ => String::new(),
    };
    if bar.left == Some("repeat-start") {
        let _ = writeln!(x, "      <barline location=\"left\"><bar-style>heavy-light</bar-style>{start_mark}<repeat direction=\"forward\"/></barline>");
    } else if !start_mark.is_empty() {
        let _ = writeln!(x, "      <barline location=\"left\">{start_mark}</barline>");
    }
    // attributes
    let mut attrs = String::new();
    if bi == 0 || own != divisions {
        let _ = write!(attrs, "<divisions>{own}</divisions>");
    }
    // the key and the time: the part's, or each staff's where they have their own
    let first = bi == 0;
    let keys = stated(
        first.then_some(&header_keys),
        bar.key.as_ref(),
        &bar.own_keys,
        p,
    );
    attrs.push_str(&per_staff(&keys, |(f, m), n| key_xml(*f, m, n)));
    let times = stated(
        header_times.as_ref().filter(|_| first),
        bar.time.as_ref(),
        &bar.own_times,
        p,
    );
    attrs.push_str(&per_staff(&times, |t, n| {
        let symbol = t
            .symbol
            .map(|s| format!(" symbol=\"{s}\""))
            .unwrap_or_default();
        if t.unmeasured() {
            return format!("<time{}><senza-misura/></time>", number_attr(n));
        }
        format!(
            "<time{}{symbol}><beats>{}</beats><beat-type>{}</beat-type></time>",
            number_attr(n),
            t.beats_text(),
            t.beat_type
        )
    }));
    if bi == 0 && p.staves > 1 {
        let _ = write!(attrs, "<staves>{}</staves>", p.staves);
    }
    for st in 1..=p.staves {
        let c = if bi == 0 {
            bar.clefs
                .iter()
                .chain(doc.clefs.iter())
                .find(|c| c.0 == p.id && c.1 == st)
                .map(|c| c.2)
                .or(Some(if p.drums {
                    clef_named("percussion")?
                } else if p.staves > 1 && st == 2 {
                    clef_named("bass")?
                } else {
                    clef_named("treble")?
                }))
        } else {
            bar.clefs
                .iter()
                .find(|c| c.0 == p.id && c.1 == st)
                .map(|c| c.2)
        };
        if let Some(c) = c {
            attrs.push_str(&clef_xml(c, if p.staves > 1 { Some(st) } else { None }));
        }
    }
    if bi == 0 {
        // the staves' lines and strings, then what a transposing part sounds
        for (_, st, lines, tuning) in doc.staff_details.iter().filter(|d| d.0 == p.id) {
            let _ = write!(
                attrs,
                "<staff-details{}><staff-lines>{}</staff-lines>",
                number_attr((p.staves > 1).then_some(*st)),
                lines.unwrap_or(tuning.len() as u8)
            );
            for (i, t) in tuning.iter().enumerate() {
                let alter = if t.alter != 0 {
                    format!("<tuning-alter>{}</tuning-alter>", t.alter)
                } else {
                    String::new()
                };
                let _ = write!(
                        attrs,
                        "<staff-tuning line=\"{}\"><tuning-step>{}</tuning-step>{alter}<tuning-octave>{}</tuning-octave></staff-tuning>",
                        i + 1,
                        t.step,
                        t.octave
                    );
            }
            attrs.push_str("</staff-details>");
        }
        if let Some((diatonic, chromatic)) = p.transpose {
            // (whole octaves apart, as MusicXML has them)
            let octaves = chromatic / 12;
            let _ = write!(
                attrs,
                "<transpose><diatonic>{}</diatonic><chromatic>{}</chromatic>",
                diatonic - 7 * octaves,
                chromatic - 12 * octaves
            );
            if octaves != 0 {
                let _ = write!(attrs, "<octave-change>{octaves}</octave-change>");
            }
            attrs.push_str("</transpose>");
        }
    }
    if !attrs.is_empty() {
        let _ = writeln!(x, "      <attributes>{attrs}</attributes>");
    }
    // the signs on the first part (the score's structure is the first part's)
    if pi == 0 {
        for j in bar.jumps.iter().filter(|j| j.at_start()) {
            x.push_str(&jump_xml(*j));
        }
    }
    // tempo on the first part's first staff
    let tempo = if bi == 0 {
        bar.tempo.clone().or(doc.tempo.clone())
    } else {
        bar.tempo.clone()
    };
    if pi == 0 {
        if let Some((words, bpm)) = tempo {
            let staff = if p.staves > 1 { "<staff>1</staff>" } else { "" };
            x.push_str(&tempo_xml(&words, bpm, staff));
        }
    }
    let voices: Vec<(VoiceKey, &Vec<Item>)> = p.voices_placed(bi).collect();
    let last_voice = voices.len().saturating_sub(1);
    let mut first = true;
    let mut prev_total = Q::ZERO;
    for (vi, (vk, items)) in voices.into_iter().enumerate() {
        // where the closing statement stands in the last voice (before the item of this index)
        let close_at = (own != divisions && vi == last_voice).then(|| {
            let last_note = items.iter().rposition(|i| matches!(i, Item::Note(_)));
            match last_note {
                Some(k) => match &items[k] {
                    Item::Note(n)
                        if is_forward(&doc.notes[*n]) && divisions % doc.notes[*n].dur.d() == 0 =>
                    {
                        k
                    }
                    _ => items.len(),
                },
                None => items.len(),
            }
        });
        let mv = (vk.1 as u32 - 1) * 4 + vk.2 as u32;
        let staff = if p.staves > 1 { Some(vk.1) } else { None };
        let total: Q = items.iter().fold(Q::ZERO, |a, i| match i {
            Item::Note(n) => a.add(doc.notes[*n].dur),
            _ => a,
        });
        if !first {
            // back to the bar's start for the next voice (over what the voice before
            // lasted: staves with times of their own differ)
            let _ = writeln!(
                x,
                "      <backup><duration>{}</duration></backup>",
                dur(prev_total)
            );
        }
        first = false;
        prev_total = total;
        let mut pos = Q::ZERO;
        let mut closed = false;
        for (ii, it) in items.iter().enumerate() {
            if close_at == Some(ii) {
                x.push_str(&closing);
                closed = true;
            }
            match it {
                Item::Dir(d) => {
                    if d.at != pos {
                        return Err(Refusal::new(
                            Refused::Internal,
                            "internal: a mark out of place",
                        ));
                    }
                    // (the number of the hairpin, the line of dashes or the ottava
                    // line it starts or ends)
                    let span = doc.spans.of_mark(d.id);
                    let derived = doc.derived_marks.get(&d.id).copied().unwrap_or_default();
                    write_dir(x, d, derived, mv, staff, span.map(|s| s.number));
                }
                Item::Note(n) => {
                    let ev = &doc.notes[*n];
                    let d: &dyn Fn(Q) -> i64 = if closed { &dur_after } else { &dur };
                    write_note(x, (*n, doc), mv, staff, d, p, &drums)?;
                    pos = pos.add(ev.dur);
                }
            }
        }
        if close_at == Some(items.len()) {
            x.push_str(&closing);
        }
        if pos.lt(total) {
            let said = "internal: a voice short of its length";
            return Err(Refusal::new(Refused::Internal, said));
        }
    }
    if pi == 0 {
        for j in bar.jumps.iter().filter(|j| !j.at_start()) {
            x.push_str(&jump_xml(*j));
        }
    }
    // an ending closed with a hook where it repeats, open where it does not
    let end_mark = match (&bar.ending, ending_ends) {
        (Some(n), true) => {
            let kind = if bar.right == Some("repeat-end") {
                "stop"
            } else {
                "discontinue"
            };
            format!("<ending number=\"{n}\" type=\"{kind}\"/>")
        }
        _ => String::new(),
    };
    // a repeat closing an ending of several passes ("1, 2") is taken
    // that many times, and the music goes on to the next ending after
    let times = bar
        .ending
        .as_deref()
        .and_then(|n| n.split(", ").filter_map(|n| n.parse::<u32>().ok()).max())
        .filter(|&last| last >= 2)
        .map(|last| format!(" times=\"{}\"", last + 1))
        .unwrap_or_default();
    if let Some(r) = bar.right {
        let inner = match r {
                "final" => format!("<bar-style>light-heavy</bar-style>{end_mark}"),
                "double" => format!("<bar-style>light-light</bar-style>{end_mark}"),
                _ => format!(
                    "<bar-style>light-heavy</bar-style>{end_mark}<repeat direction=\"backward\"{times}/>"
                ),
            };
        let _ = writeln!(x, "      <barline location=\"right\">{inner}</barline>");
    } else if !end_mark.is_empty() {
        let _ = writeln!(x, "      <barline location=\"right\">{end_mark}</barline>");
    }
    x.push_str("    </measure>\n");
    Ok(())
}

pub(crate) fn trim_float(v: f64) -> String {
    let s = format!("{v:.2}");
    s.trim_end_matches('0').trim_end_matches('.').to_owned()
}

/// ` number="2"`: the staff an attribute is for, where it is not the whole part's.
pub(crate) fn number_attr(number: Option<u8>) -> String {
    number
        .map(|n| format!(" number=\"{n}\""))
        .unwrap_or_default()
}

pub(crate) fn key_xml(fifths: i8, mode: &str, number: Option<u8>) -> String {
    let mode = if mode.is_empty() {
        String::new()
    } else {
        format!("<mode>{mode}</mode>")
    };
    format!(
        "<key{}><fifths>{fifths}</fifths>{mode}</key>",
        number_attr(number)
    )
}

pub(crate) fn clef_xml(c: Clef, number: Option<u8>) -> String {
    let n = number_attr(number);
    let oct = if c.octave != 0 {
        format!("<clef-octave-change>{}</clef-octave-change>", c.octave)
    } else {
        String::new()
    };
    format!(
        "<clef{n}><sign>{}</sign><line>{}</line>{oct}</clef>",
        c.sign, c.line
    )
}

pub(crate) fn write_dir(
    x: &mut String,
    d: &DirEv,
    derived: DerivedMark,
    mv: u32,
    staff: Option<u8>,
    number: Option<u8>,
) {
    let st = staff
        .map(|s| format!("<staff>{s}</staff>"))
        .unwrap_or_default();
    let vo = format!("<voice>{mv}</voice>");
    match &d.kind {
        DirKind::Dynamic(dy) => {
            let mark = if DYNAMICS.contains(&dy.as_str()) {
                format!("<{dy}/>")
            } else {
                format!("<other-dynamics>{dy}</other-dynamics>")
            };
            let _ = writeln!(
                x,
                "      <direction placement=\"below\"><direction-type><dynamics>{mark}</dynamics></direction-type>{vo}{st}</direction>"
            );
        }
        DirKind::Wedge(w, k) => {
            let k = number.unwrap_or(*k);
            let number = if k > 1 {
                format!(" number=\"{k}\"")
            } else {
                String::new()
            };
            let _ = writeln!(
                x,
                "      <direction placement=\"below\"><direction-type><wedge type=\"{w}\"{number}/></direction-type>{vo}{st}</direction>"
            );
        }
        DirKind::Words {
            text,
            above,
            dashes,
        } => {
            let pl = if *above { "above" } else { "below" };
            let line = if *dashes {
                let n = number.unwrap_or(derived.dashes.unwrap_or(0));
                format!("<direction-type><dashes type=\"start\" number=\"{n}\"/></direction-type>")
            } else {
                String::new()
            };
            let _ = writeln!(
                x,
                "      <direction placement=\"{pl}\"><direction-type><words font-style=\"italic\">{}</words></direction-type>{line}{vo}{st}</direction>",
                esc(text)
            );
        }
        DirKind::DashesStop => {
            let n = number.unwrap_or(derived.dashes.unwrap_or(0));
            let pl = if derived.above { "above" } else { "below" };
            let _ = writeln!(
                x,
                "      <direction placement=\"{pl}\"><direction-type><dashes type=\"stop\" number=\"{n}\"/></direction-type>{vo}{st}</direction>"
            );
        }
        DirKind::Clef(c) => {
            let _ = writeln!(x, "      <attributes>{}</attributes>", clef_xml(*c, staff));
        }
        DirKind::Key(f, m) => {
            let _ = writeln!(
                x,
                "      <attributes>{}</attributes>",
                key_xml(*f, m, staff)
            );
        }
        DirKind::Harmony(h) => {
            // checked when read
            if let Ok(h) = harmony_xml(h, staff) {
                let _ = writeln!(x, "      {h}");
            }
        }
        DirKind::Tempo(words, bpm) => x.push_str(&tempo_xml(words, *bpm, &format!("{vo}{st}"))),
        DirKind::Rehearsal(m) => {
            let _ = writeln!(
                x,
                "      <direction placement=\"above\"><direction-type><rehearsal>{}</rehearsal></direction-type>{vo}{st}</direction>",
                esc(m)
            );
        }
        DirKind::Pedal(t) => {
            // (a mark left open or taken up again says nothing of the pedal itself: no sign is
            // printed where it is left, and no <sound>, as MuseScore writes them)
            let (sign, sound) = match *t {
                "stop" => ("", "<sound damper-pedal=\"no\"/>"),
                "discontinue" => (" sign=\"no\"", ""),
                "resume" => (" sign=\"yes\"", ""),
                _ => ("", "<sound damper-pedal=\"yes\"/>"),
            };
            let _ = writeln!(
                x,
                "      <direction placement=\"below\"><direction-type><pedal type=\"{t}\" line=\"no\"{sign}/></direction-type>{vo}{st}{sound}</direction>"
            );
        }
        // (`\loco`: the end of the line it ends)
        DirKind::Octave(0) => {
            let size = derived.ends_ottava.unwrap_or(8);
            let number = number_attr(number.filter(|k| *k != 1));
            let _ = writeln!(
                x,
                "      <direction><direction-type><octave-shift type=\"stop\" size=\"{size}\"{number}/></direction-type>{vo}{st}</direction>"
            );
        }
        DirKind::Octave(o) | DirKind::OctaveVoice(o) => {
            // printed lower than it sounds (8va) is a shift `down` from the pitches
            let ty = if *o > 0 { "down" } else { "up" };
            let size = if o.abs() == 2 { 15 } else { 8 };
            let pl = if *o > 0 { "above" } else { "below" };
            let number = number_attr(number.filter(|k| *k != 1));
            let _ = writeln!(
                x,
                "      <direction placement=\"{pl}\"><direction-type><octave-shift type=\"{ty}\" size=\"{size}\"{number}/></direction-type>{vo}{st}</direction>"
            );
        }
        DirKind::Figures(fs) => {
            let mut f = String::from("<figured-bass>");
            for g in fs {
                if let Ok(g) = figure_xml(g) {
                    f.push_str(&g);
                }
            }
            f.push_str("</figured-bass>");
            let _ = writeln!(x, "      {f}");
        }
    }
}

/// A figure of figured bass as MusicXML: `6`, `#6`, `b`, `4+`, `6\`, `_`
/// (an extension line), with its accidental before or after the number.
pub(crate) fn figure_xml(g: &str) -> Result<String> {
    let acc = |s: &str| -> Option<&'static str> {
        Some(match s {
            "#" => "sharp",
            "b" => "flat",
            "n" => "natural",
            "##" | "x" => "double-sharp",
            "bb" => "flat-flat",
            "+" => "cross",
            "\\" => "backslash",
            "/" => "slash",
            _ => return None,
        })
    };
    if g == "_" {
        return Ok("<figure><extend type=\"continue\"/></figure>".into());
    }
    let figure = Refused::Write(Writes::Figure);
    let start = g.find(|c: char| c.is_ascii_digit()).unwrap_or(g.len());
    let end = g[start..]
        .find(|c: char| !c.is_ascii_digit())
        .map_or(g.len(), |e| start + e);
    let (pre, num, suf) = (&g[..start], &g[start..end], &g[end..]);
    let mut out = String::from("<figure>");
    if !pre.is_empty() {
        let p = acc(pre)
            .ok_or_else(|| refuse!(figure.clone(), "figure {g:?}: {pre:?} is not # b n ## bb"))?;
        let _ = write!(out, "<prefix>{p}</prefix>");
    }
    if !num.is_empty() {
        let _ = write!(out, "<figure-number>{num}</figure-number>");
    }
    if !suf.is_empty() {
        let s = acc(suf)
            .ok_or_else(|| refuse!(figure.clone(), "figure {g:?}: {suf:?} is not # b n + \\"))?;
        let _ = write!(out, "<suffix>{s}</suffix>");
    }
    if pre.is_empty() && num.is_empty() && suf.is_empty() {
        let said = "an empty figure (figures are like 6, #6, b, 4+, _)";
        return Err(Refusal::new(figure, said));
    }
    out.push_str("</figure>");
    Ok(out)
}

/// Whether a text is a chord symbol the format writes (`\chord:...`): a root and a kind it
/// knows (`C`, `Cm7`, `F#7b9`, `Bb/D`, `N.C.`).
pub fn is_chord_symbol(text: &str) -> bool {
    harmony_xml(text, None).is_ok()
}

/// A chord symbol as MusicXML's `<harmony>`: its root, its kind (with the
/// printed text kept), any added or altered degrees, and its bass.
pub(crate) fn harmony_xml(sym: &str, staff: Option<u8>) -> Result<String> {
    let st = staff
        .map(|s| format!("<staff>{s}</staff>"))
        .unwrap_or_default();
    let norm = sym
        .replace('♭', "b")
        .replace('♯', "#")
        .replace('Δ', "maj")
        .replace('°', "dim")
        .replace('ø', "m7b5")
        .replace('−', "-");
    if matches!(norm.as_str(), "N.C." | "NC" | "N.C") {
        return Ok(format!(
            "<harmony placement=\"above\"><root><root-step text=\"\">C</root-step></root><kind text=\"N.C.\">none</kind>{st}</harmony>"
        ));
    }
    let bad = || {
        refuse!(
            Refused::Write(Writes::ChordSymbol),
            "chord {sym:?}: a chord symbol is a root and its kind, like C, Cm7, F#7b9, Bb/D"
        )
    };
    let step_alter = |s: &str| -> Option<(char, i8, usize)> {
        let mut cs = s.chars();
        let step = cs.next().filter(|c| ('A'..='G').contains(c))?;
        let alter = match cs.next() {
            Some('#') => 1,
            Some('b') => -1,
            _ => 0,
        };
        Some((step, alter, if alter == 0 { 1 } else { 2 }))
    };
    let (step, alter, used) = step_alter(&norm).ok_or_else(bad)?;
    let rest = &norm[used..];
    // the bass: after a slash, a note name (not 6/9)
    let (suffix, bass) = match rest.rfind('/') {
        Some(i) if step_alter(&rest[i + 1..]).is_some_and(|b| b.2 == rest.len() - i - 1) => {
            (&rest[..i], step_alter(&rest[i + 1..]))
        }
        _ => (rest, None),
    };
    const KINDS: &[(&str, &str)] = &[
        ("", "major"),
        ("M", "major"),
        ("maj", "major"),
        ("m", "minor"),
        ("min", "minor"),
        ("-", "minor"),
        ("aug", "augmented"),
        ("+", "augmented"),
        ("dim", "diminished"),
        ("o", "diminished"),
        ("7", "dominant"),
        ("maj7", "major-seventh"),
        ("M7", "major-seventh"),
        ("ma7", "major-seventh"),
        ("m7", "minor-seventh"),
        ("min7", "minor-seventh"),
        ("-7", "minor-seventh"),
        ("dim7", "diminished-seventh"),
        ("o7", "diminished-seventh"),
        ("m7b5", "half-diminished"),
        ("-7b5", "half-diminished"),
        ("min7b5", "half-diminished"),
        ("m7(b5)", "half-diminished"),
        ("aug7", "augmented-seventh"),
        ("+7", "augmented-seventh"),
        ("7#5", "augmented-seventh"),
        ("7+5", "augmented-seventh"),
        ("mmaj7", "major-minor"),
        ("mM7", "major-minor"),
        ("m(maj7)", "major-minor"),
        ("-maj7", "major-minor"),
        ("minmaj7", "major-minor"),
        ("6", "major-sixth"),
        ("maj6", "major-sixth"),
        ("m6", "minor-sixth"),
        ("-6", "minor-sixth"),
        ("min6", "minor-sixth"),
        ("9", "dominant-ninth"),
        ("maj9", "major-ninth"),
        ("M9", "major-ninth"),
        ("m9", "minor-ninth"),
        ("-9", "minor-ninth"),
        ("min9", "minor-ninth"),
        ("11", "dominant-11th"),
        ("maj11", "major-11th"),
        ("m11", "minor-11th"),
        ("-11", "minor-11th"),
        ("13", "dominant-13th"),
        ("maj13", "major-13th"),
        ("m13", "minor-13th"),
        ("-13", "minor-13th"),
        ("sus2", "suspended-second"),
        ("sus", "suspended-fourth"),
        ("sus4", "suspended-fourth"),
        ("5", "power"),
    ];
    let kind_of = |s: &str| KINDS.iter().find(|k| k.0 == s).map(|k| k.1);
    // whole, or a known kind followed by its added and altered degrees
    let mut degrees: Vec<(u32, i8, &str)> = Vec::new();
    let kind = match kind_of(suffix) {
        Some(k) => k,
        None => {
            let mut base = suffix;
            loop {
                let b = base.trim_end_matches(')');
                let mut found = None;
                for (pat, value, alt, ty) in [
                    ("add13", 13, 0, "add"),
                    ("add11", 11, 0, "add"),
                    ("add9", 9, 0, "add"),
                    ("add2", 2, 0, "add"),
                    ("add4", 4, 0, "add"),
                    ("#11", 11, 1, "add"),
                    ("b13", 13, -1, "add"),
                    ("#9", 9, 1, "add"),
                    ("b9", 9, -1, "add"),
                    ("#5", 5, 1, "alter"),
                    ("+5", 5, 1, "alter"),
                    ("b5", 5, -1, "alter"),
                    ("/9", 9, 0, "add"),
                    ("sus4", 4, 0, "sus"),
                    ("sus", 4, 0, "sus"),
                ] {
                    if let Some(r) = b.strip_suffix(pat) {
                        found = Some((r.trim_end_matches('('), value, alt, ty));
                        break;
                    }
                }
                let Some((r, value, alt, ty)) = found else {
                    break;
                };
                degrees.push((value, alt, ty));
                base = r;
                if kind_of(base).is_some() {
                    break;
                }
            }
            // a suspension written after the seventh: 7sus4 is a suspended
            // fourth with the seventh added
            if let Some(i) = degrees.iter().position(|d| d.2 == "sus") {
                degrees.remove(i);
                let seventh = kind_of(base).ok_or_else(bad)?;
                if seventh != "dominant" {
                    return Err(bad());
                }
                degrees.push((7, 0, "add"));
                "suspended-fourth"
            } else {
                kind_of(base).ok_or_else(bad)?
            }
        }
    };
    let alter_xml = |a: i8| {
        if a != 0 {
            format!("<root-alter>{a}</root-alter>")
        } else {
            String::new()
        }
    };
    let mut h = format!(
        "<harmony placement=\"above\"><root><root-step>{step}</root-step>{}</root><kind text=\"{}\">{kind}</kind>",
        alter_xml(alter),
        esc(suffix)
    );
    if let Some((b, a, _)) = bass {
        let ba = if a != 0 {
            format!("<bass-alter>{a}</bass-alter>")
        } else {
            String::new()
        };
        let _ = write!(h, "<bass><bass-step>{b}</bass-step>{ba}</bass>");
    }
    for (value, alt, ty) in degrees.iter().rev() {
        let _ = write!(
            h,
            "<degree><degree-value>{value}</degree-value><degree-alter>{alt}</degree-alter><degree-type>{ty}</degree-type></degree>"
        );
    }
    h.push_str(&st);
    h.push_str("</harmony>");
    Ok(h)
}

/// A note's `<time-modification>`: its tuplets' ratios multiplied, and an alternating
/// tremolo's halving.
pub(crate) fn time_modification(ev: &NoteEv) -> String {
    let (mut a, mut n) = ev
        .tuplets
        .iter()
        .fold((1u32, 1u32), |(a, n), t| (a * t.0, n * t.1));
    if matches!(ev.tremolo, Some((_, "start" | "stop"))) {
        a *= 2;
    }
    let g = gcd(a as i64, n as i64).max(1) as u32;
    (a, n) = (a / g, n / g);
    if (a, n) == (1, 1) && ev.tuplets.is_empty() {
        return String::new();
    }
    format!(
        "<time-modification><actual-notes>{a}</actual-notes><normal-notes>{n}</normal-notes></time-modification>"
    )
}

/// The ends of the tuplets' brackets on a note: outer tuplets open first, inner ones close
/// first; one of a single note opens and closes on it, in that order.
pub(crate) fn tuplet_marks(ev: &NoteEv) -> String {
    let mut no = String::new();
    let nested = ev.tuplets.len() > 1;
    for (lvl, &(a, n, first, _)) in ev.tuplets.iter().enumerate() {
        if first && nested {
            let _ = write!(
                no,
                "<tuplet type=\"start\" number=\"{}\" bracket=\"no\"><tuplet-actual><tuplet-number>{a}</tuplet-number></tuplet-actual><tuplet-normal><tuplet-number>{n}</tuplet-number></tuplet-normal></tuplet>",
                lvl + 1
            );
        } else if first {
            no.push_str("<tuplet type=\"start\" bracket=\"no\"/>");
        }
    }
    for (lvl, &(_, _, _, last)) in ev.tuplets.iter().enumerate().rev() {
        if last && nested {
            let _ = write!(no, "<tuplet type=\"stop\" number=\"{}\"/>", lvl + 1);
        } else if last {
            no.push_str("<tuplet type=\"stop\"/>");
        }
    }
    no
}

/// The number of the last of these spans, or 1 with none: of a note's glissandos or trill lines
/// only one starts on it and one ends on it, and its marks carry that one's number.
fn last_number<'a>(spans: impl Iterator<Item = &'a Span>) -> u8 {
    spans.last().map_or(1, |s| s.number)
}

pub(crate) fn write_note(
    x: &mut String,
    (n, doc): (usize, &Score),
    mv: u32,
    staff: Option<u8>,
    dur: &dyn Fn(Q) -> i64,
    part: &Part,
    // the part's drums by place, the part's own instrument last (empty where it has no drums)
    drums: &[(DrumPlace, String)],
) -> Result<()> {
    let (ev, der, spans) = (&doc.notes[n], &doc.derived[n], &doc.spans);
    let (lang, max_staff) = (part.lang.as_deref(), part.staves);
    if let Some(on) = ev.on_staff {
        match staff {
            Some(_) if on <= max_staff => {}
            _ => {
                let line = doc.text.note(n);
                let kind = Refused::Write(Writes::NoSuchStaff {
                    staff: on,
                    staves: max_staff,
                });
                return Err(refuse!(
                    kind,
                    "line {line}: the note is drawn on staff {on}, and its part has {max_staff}"
                )
                .line(line)
                .note(n));
            }
        }
    }
    let st = ev
        .on_staff
        .or(staff)
        .map(|s| format!("<staff>{s}</staff>"))
        .unwrap_or_default();
    match &ev.kind {
        // time with nothing written inside a tuplet: a rest that is not printed, which has
        // the tuplet's ratio and may be an end of its bracket (a <forward> has neither, and a
        // tuplet short of its members is read as another rhythm)
        Kind::Space if !ev.tuplets.is_empty() => {
            let marks = tuplet_marks(ev);
            let notations = if marks.is_empty() {
                String::new()
            } else {
                format!("<notations>{marks}</notations>")
            };
            let _ = writeln!(
                x,
                "      <note print-object=\"no\"><rest/><duration>{}</duration><voice>{mv}</voice><type>{}</type>{}{}{st}{notations}</note>",
                dur(ev.dur),
                type_name(ev.base),
                "<dot/>".repeat(ev.dots as usize),
                time_modification(ev)
            );
            return Ok(());
        }
        Kind::Space => {
            let _ = writeln!(
                x,
                "      <forward><duration>{}</duration><voice>{mv}</voice>{st}</forward>",
                dur(ev.dur)
            );
            return Ok(());
        }
        _ => {}
    }
    // the whole bar's rest: no value of its own, its marks (a fermata, a slur's end) as any rest's
    let bar_rest = ev.kind == Kind::BarRest;
    let pitches: Vec<Option<&Pitch>> = match &ev.kind {
        Kind::Pitches(ps) => ps.iter().map(Some).collect(),
        _ => vec![None],
    };
    for (k, written) in pitches.iter().enumerate() {
        // (MusicXML's pitch is the sounding one: under an ottava line, where it sounds)
        let sounding = written.map(|p| doc.sounding(n, p));
        let p = sounding.as_ref();
        let mut s = String::from("      <note>");
        if let Some(sl) = ev.grace {
            let slash = if sl { " slash=\"yes\"" } else { "" };
            if ev.steal > 0 {
                // after its note: the time it takes is that note's
                let _ = write!(s, "<grace{slash} steal-time-previous=\"{}\"/>", ev.steal);
            } else {
                let _ = write!(s, "<grace{slash}/>");
            }
        }
        if ev.silent {
            s.push_str("<cue/>");
        }
        if k > 0 {
            s.push_str("<chord/>");
        }
        match p {
            Some(p) if der.unpitched => {
                let _ = write!(
                    s,
                    "<unpitched><display-step>{}</display-step><display-octave>{}</display-octave></unpitched>",
                    p.step, p.octave
                );
            }
            Some(p) => {
                let alter = if p.alter != 0 {
                    format!("<alter>{}</alter>", p.alter)
                } else {
                    String::new()
                };
                let _ = write!(
                    s,
                    "<pitch><step>{}</step>{alter}<octave>{}</octave></pitch>",
                    p.step, p.octave
                );
            }
            None if bar_rest => s.push_str("<rest measure=\"yes\"/>"),
            None => s.push_str("<rest/>"),
        }
        if ev.grace.is_none() {
            let _ = write!(s, "<duration>{}</duration>", dur(ev.dur));
        }
        let (tie_start, tie_stop) = match written {
            Some(p) => (
                p.tie && !der.dropped_ties.contains(&p.key()),
                spans.tied_into(n, p.key(), &[TieWay::Next, TieWay::Held, TieWay::FromGrace]),
            ),
            None => (false, false),
        };
        // (a cue note does not sound, so it has the tie's curve and not its sound)
        if tie_stop && !ev.silent {
            s.push_str("<tie type=\"stop\"/>");
        }
        if tie_start && !ev.silent {
            s.push_str("<tie type=\"start\"/>");
        }
        // in a part with drums each note names its instrument: its place's drum, or the part's
        if let (Some(p), Some(own)) = (p, drums.last()) {
            // (the drum of its head there first, then the place's whatever the head)
            let at = |head| {
                let place = (p.step, p.octave, head);
                drums.iter().find(|d| der.unpitched && d.0 == place)
            };
            let drum = ev
                .notehead
                .and_then(|h| at(Some(h)))
                .or_else(|| at(None))
                .unwrap_or(own);
            let _ = write!(s, "<instrument id=\"{}\"/>", drum.1);
        }
        let size = if ev.cue { " size=\"cue\"" } else { "" };
        let _ = write!(s, "<voice>{mv}</voice>");
        if !bar_rest {
            let _ = write!(s, "<type{size}>{}</type>", type_name(ev.base));
            for _ in 0..ev.dots {
                s.push_str("<dot/>");
            }
        }
        if let Some(Some((alter, paren))) = der.accidentals.get(k) {
            let name = match alter {
                -2 => "flat-flat",
                -1 => "flat",
                1 => "sharp",
                2 => "double-sharp",
                _ => "natural",
            };
            let par = match (p.is_some_and(|p| p.bracket), *paren) {
                (true, _) => " bracket=\"yes\"",
                (false, true) => " parentheses=\"yes\"",
                (false, false) => "",
            };
            let _ = write!(s, "<accidental{par}>{name}</accidental>");
        }
        s.push_str(&time_modification(ev));
        if let Some(stem) = der.stem {
            if p.is_some() {
                let _ = write!(s, "<stem>{stem}</stem>");
            }
        }
        let artificial = ev.articulations.iter().any(|a| a == "harmonic:artificial");
        let filled = match ev.head_fill {
            Some(true) => " filled=\"yes\"",
            Some(false) => " filled=\"no\"",
            None => "",
        };
        if let (Some(h), Some(_)) = (ev.notehead, p) {
            let _ = write!(s, "<notehead{filled}>{h}</notehead>");
        } else if ev.head_fill.is_some() && p.is_some() {
            let _ = write!(s, "<notehead{filled}>normal</notehead>");
        } else if artificial && k == 1 {
            // the note touched is printed as a diamond
            s.push_str("<notehead>diamond</notehead>");
        }
        s.push_str(&st);
        if k == 0 {
            for (lvl, b) in der.beams.iter().enumerate() {
                let t = match b {
                    BeamMark::Begin => "begin",
                    BeamMark::Continue => "continue",
                    BeamMark::End => "end",
                    BeamMark::ForwardHook => "forward hook",
                    BeamMark::BackwardHook => "backward hook",
                };
                let _ = write!(s, "<beam number=\"{}\">{t}</beam>", lvl + 1);
            }
        }
        // notations
        let mut no = String::new();
        if tie_stop {
            no.push_str("<tied type=\"stop\"/>");
        }
        if tie_start {
            no.push_str("<tied type=\"start\"/>");
        }
        // (left to ring: a tie's curve from each of its notes, landing on none)
        if p.is_some() && ev.articulations.iter().any(|a| a == "let-ring") {
            no.push_str("<tied type=\"let-ring\"/>");
        }
        if k == 0 {
            no.push_str(&tuplet_marks(ev));
            if der.gliss_stop {
                let _ = write!(
                    no,
                    "<glissando type=\"stop\" number=\"{}\"/>",
                    last_number(spans.ending(n, SpanKind::Glissando))
                );
            }
            if ev.gliss_start {
                let _ = write!(
                    no,
                    "<glissando type=\"start\" number=\"{}\" line-type=\"wavy\">gliss.</glissando>",
                    last_number(spans.starting(n, SpanKind::Glissando))
                );
            }
            for s in spans.ending(n, SpanKind::Slur) {
                let _ = write!(no, "<slur type=\"stop\" number=\"{}\"/>", s.number);
            }
            for s in spans.starting(n, SpanKind::Slur) {
                let _ = write!(no, "<slur type=\"start\" number=\"{}\"/>", s.number);
            }
            let arts: Vec<&str> = ev
                .articulations
                .iter()
                .map(String::as_str)
                .filter(|a| ARTICULATIONS.contains(a))
                .collect();
            if !arts.is_empty() {
                no.push_str("<articulations>");
                for a in arts {
                    let _ = write!(no, "<{a}/>");
                }
                no.push_str("</articulations>");
            }
            let orns: Vec<&str> = ev
                .articulations
                .iter()
                .map(String::as_str)
                .filter(|a| ORNAMENTS.contains(a))
                .collect();
            let trem = ev
                .tremolo
                .map(|(k, ty)| format!("<tremolo type=\"{ty}\">{k}</tremolo>"))
                .unwrap_or_default();
            // a trill's wavy line: the end of one from an earlier note first, then after the
            // trill sign the start of this note's, and its end where it is this note's alone
            let wavy = |ty: &str, k: u8| format!("<wavy-line type=\"{ty}\" number=\"{k}\"/>");
            let wavy_end = if ev.wavy_stop {
                wavy("stop", last_number(spans.ending(n, SpanKind::TrillLine)))
            } else {
                String::new()
            };
            if orns.is_empty() && !(trem.is_empty() && wavy_end.is_empty()) {
                let _ = write!(no, "<ornaments>{trem}{wavy_end}</ornaments>");
            }
            if !orns.is_empty() {
                no.push_str("<ornaments>");
                no.push_str(&trem);
                no.push_str(&wavy_end);
                // an accidental-mark belongs to the ornament before it: the turn's go right after the turn
                for a in orns {
                    let _ = write!(no, "<{a}/>");
                    if a == "trill-mark" && (ev.wavy_start || ev.wavy_whole) {
                        no.push_str(&wavy(
                            "start",
                            last_number(spans.starting(n, SpanKind::TrillLine)),
                        ));
                    }
                    if a == "trill-mark" && ev.wavy_whole {
                        no.push_str(&wavy(
                            "stop",
                            last_number(spans.ending(n, SpanKind::TrillLine)),
                        ));
                    }
                    if a != "turn" {
                        continue;
                    }
                    for mark in ev
                        .articulations
                        .iter()
                        .filter_map(|a| a.strip_prefix("accidental-mark:"))
                    {
                        if let Some((place, what)) = mark.split_once(':') {
                            let _ = write!(
                                no,
                                "<accidental-mark placement=\"{place}\">{what}</accidental-mark>"
                            );
                        }
                    }
                }
                no.push_str("</ornaments>");
            }
            if ev.articulations.iter().any(|a| a == "fermata") {
                no.push_str("<fermata type=\"upright\"/>");
            }
            // (under the note, or of another shape: `fermata:TYPE:SHAPE`)
            for f in ev
                .articulations
                .iter()
                .filter_map(|a| a.strip_prefix("fermata:"))
            {
                let (ty, shape) = f.split_once(':').unwrap_or((f, ""));
                if shape.is_empty() {
                    let _ = write!(no, "<fermata type=\"{ty}\"/>");
                } else {
                    let _ = write!(no, "<fermata type=\"{ty}\">{shape}</fermata>");
                }
            }
        }
        // fingering: one for the note, or the chord note's own
        let finger = match ev.fingers.as_slice() {
            [] => None,
            [f] if k == 0 => Some(*f),
            [_] => None,
            fs => fs.get(k).copied(),
        };
        let mut tech = String::new();
        if let Some(f) = finger {
            let _ = write!(tech, "<fingering>{f}</fingering>");
        }
        // one for the note, or the chord note's own (a chord's low to high)
        let own = |all: &str, sep: Option<char>| -> Option<String> {
            let each: Vec<&str> = match sep {
                Some(c) => all.split(c).collect(),
                None => all.split("").filter(|d| !d.is_empty()).collect(),
            };
            match each.as_slice() {
                [one] => (k == 0).then(|| (*one).to_owned()),
                many => many.get(k).map(|d| (*d).to_owned()),
            }
        };
        for a in ev.articulations.iter().filter(|_| p.is_some()) {
            if TECHNICAL.contains(&a.as_str()) {
                if k == 0 {
                    let _ = write!(tech, "<{a}/>");
                }
            } else if a == "harmonic" {
                tech.push_str("<harmonic><natural/></harmonic>");
            } else if a == "harmonic:artificial" {
                let which = ["base-pitch", "touching-pitch", "sounding-pitch"][k.min(2)];
                let _ = write!(tech, "<harmonic><artificial/><{which}/></harmonic>");
            } else if let Some(n) = a.strip_prefix("string:").and_then(|d| own(d, None)) {
                let _ = write!(tech, "<string>{n}</string>");
            } else if let Some(n) = a.strip_prefix("fret:").and_then(|d| own(d, Some(','))) {
                let _ = write!(tech, "<fret>{n}</fret>");
            }
        }
        if !tech.is_empty() {
            let _ = write!(no, "<technical>{tech}</technical>");
        }
        if ev.articulations.iter().any(|a| a == "arpeggiate") && p.is_some() {
            no.push_str("<arpeggiate/>");
        }
        if !no.is_empty() {
            let _ = write!(s, "<notations>{no}</notations>");
        }
        if k == 0 {
            for (verse, l) in &ev.lyrics {
                // the verse's own language, else its part's: said on each <text> (the schema has
                // no language on <lyric>)
                let lang = l
                    .lang
                    .as_deref()
                    .or(lang)
                    .map(|l| format!(" xml:lang=\"{}\"", esc(l)))
                    .unwrap_or_default();
                let _ = write!(s, "<lyric number=\"{verse}\">");
                let parts: Vec<&str> = l.text.split('_').collect();
                for (i, t) in parts.iter().enumerate() {
                    if i > 0 {
                        s.push_str("<elision>\u{203F}</elision>");
                    } else {
                        let syllabic = der.syllabic.get(verse).copied().unwrap_or("single");
                        let _ = write!(s, "<syllabic>{syllabic}</syllabic>");
                    }
                    let t = t.replace(LYRIC_UNDERSCORE, "_");
                    let _ = write!(s, "<text{lang}>{}</text>", esc(&t));
                }
                if l.extend {
                    s.push_str("<extend/>");
                }
                s.push_str("</lyric>");
            }
        }
        s.push_str("</note>\n");
        x.push_str(&s);
    }
    Ok(())
}
