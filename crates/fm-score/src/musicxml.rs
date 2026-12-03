//! A `Score` written as MusicXML.

#[cfg(feature = "read")]
pub mod facts;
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

/// A jump mark as MusicXML, drawn as the file drew it: its own words where it has them.
fn jump_drawn_xml(jump: Jump, drawn: Option<&JumpDrawn>) -> String {
    let mut x = jump_xml(jump);
    // (nothing drawn: its `<sound>` alone, a measure's child)
    if drawn.is_some_and(|d| d.undrawn) {
        if let Some(a) = x.find("<sound ") {
            let len = x[a..].find("/>").map_or(0, |l| l + 2);
            return format!(
                "      {}
",
                &x[a..a + len]
            );
        }
    }
    if drawn.is_some_and(|d| d.unsounded) {
        if let Some(a) = x.find("<sound ") {
            let len = x[a..].find("/>").map_or(0, |l| l + 2);
            x.replace_range(a..a + len, "");
        }
    }
    let Some(w) = drawn.and_then(|d| d.words.as_deref()) else {
        return x;
    };
    let (head, rest) = x.split_once("<direction-type>").expect("a direction-type");
    let (_, tail) = rest
        .split_once("</direction-type>")
        .expect("a direction-type");
    format!(
        "{head}<direction-type><words>{}</words></direction-type>{tail}",
        esc(w)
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
        let m = b.mark;
        let dots = if m.double_dot { 2 } else { b.dotted as usize };
        let equals = match m.equals {
            BeatEquals::Number => format!("<per-minute>{}</per-minute>", trim_float(b.per)),
            BeatEquals::Note(base, dots) => format!(
                "<beat-unit>{}</beat-unit>{}",
                type_name(base),
                "<beat-unit-dot/>".repeat(dots as usize)
            ),
            BeatEquals::Nothing => "<per-minute></per-minute>".to_owned(),
        };
        let _ = write!(
            marks,
            "<direction-type><metronome{}><beat-unit>{}</beat-unit>{}{equals}</metronome></direction-type>",
            if m.parentheses { " parentheses=\"yes\"" } else { "" },
            type_name(b.base),
            "<beat-unit-dot/>".repeat(dots),
        );
    }
    let sound = bpm
        .filter(|b| !b.mark.unplayed)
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

/// A length in divisions as written: a whole number, or (where a measure is written in the
/// divisions in force though they do not divide its lengths, as its file wrote it:
/// `MeasureGiven::decimal_lengths`) a decimal (`7.5`), which MusicXML's divisions allow.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Len(pub Q);

impl std::fmt::Display for Len {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (n, d) = (self.0.n(), self.0.d());
        if d == 1 {
            return write!(f, "{n}");
        }
        // (a denominator of twos and fives: so many places)
        let (mut twos, mut fives, mut r) = (0u32, 0u32, d);
        while r % 2 == 0 {
            r /= 2;
            twos += 1;
        }
        while r % 5 == 0 {
            r /= 5;
            fives += 1;
        }
        let places = twos.max(fives);
        if r != 1 || places > 12 {
            // (not written so by the writer: `terminating` is asked first)
            return write!(f, "{}", n as f64 / d as f64);
        }
        let scale = 10i64.pow(places);
        let v = n * (scale / d);
        let sign = if v < 0 { "-" } else { "" };
        let v = v.abs();
        let (whole, frac) = (v / scale, v % scale);
        let frac = format!("{frac:0width$}", width = places as usize);
        write!(f, "{sign}{whole}.{}", frac.trim_end_matches('0'))
    }
}

/// Whether every length a whole number of `k`ths can be written as a decimal: `k` of twos and
/// fives alone.
fn terminating(mut k: i64) -> bool {
    if k <= 0 {
        return false;
    }
    for p in [2, 5] {
        while k % p == 0 {
            k /= p;
        }
    }
    k == 1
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
    let own = doc.parts[pi]
        .voices_placed(bi)
        .flat_map(|(_, items)| items)
        .filter_map(|i| match i {
            Item::Note(n) => Some(&doc.notes[*n]),
            Item::Dir(_) => None,
        })
        .fold(divisions, |a, ev| lcm(lcm(a, ev.dur.d()), ev.onset.d()));
    if doc.given.is_empty() && doc.given_marks.is_empty() {
        return own;
    }
    // the lengths the given layer states in divisions: a direction's offset, a grace note's
    // time of its own, a duration written at another than the note's value
    doc.parts[pi]
        .voices_placed(bi)
        .flat_map(|(_, items)| items)
        .flat_map(|i| match i {
            Item::Note(n) => doc
                .given
                .get(n)
                .map(|g| [g.grace.and_then(|g| g.make_time), g.duration])
                .unwrap_or_default(),
            Item::Dir(d) => [
                doc.given_marks
                    .get(&d.id)
                    .and_then(|g| g.offset.map(|o| o.0)),
                None,
            ],
        })
        .flatten()
        .fold(own, |a, q| lcm(a, q.d()))
}

/// ` print-object="no"` put into the first tag of `xml` (`<key>`, `<time>`, `<clef>`) where the
/// measure's given layer hides that sign of that staff.
fn hidden_sign(xml: String, given: Option<&MeasureGiven>, sign: Sign, n: Option<u8>) -> String {
    match given {
        Some(g) if g.hidden.contains(&(sign, n)) => match xml.find('>') {
            Some(at) => {
                let at = if xml[..at].ends_with('/') { at - 1 } else { at };
                format!("{} print-object=\"no\"{}", &xml[..at], &xml[at..])
            }
            None => xml,
        },
        _ => xml,
    }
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
///
/// Two given hints change this. A measure whose file changes the divisions for the measures
/// after it (`MeasureGiven::divisions_after`) closes by stating those, not `divisions`. A
/// measure whose file wrote its lengths as decimals of the divisions in force
/// (`MeasureGiven::decimal_lengths`) is written in them, its lengths as decimals (`7.5`),
/// where every one can be.
pub fn write_measure(
    x: &mut String,
    doc: &Score,
    pi: usize,
    bi: usize,
    divisions: i64,
) -> Result<()> {
    let (p, bar) = (&doc.parts[pi], &doc.bars[bi]);
    // what the file drew for the measure, where the writer would draw otherwise
    let mg = p.measures.get(bi).and_then(|m| m.given.as_deref());
    let own = measure_divisions(doc, pi, bi, divisions);
    // (a measure its file wrote in the divisions in force, its lengths that are not whole
    // numbers of them as decimals: so again, where every one can be)
    let own = if mg.is_some_and(|g| g.decimal_lengths) && terminating(own / divisions) {
        divisions
    } else {
        own
    };
    let dur = |q: Q| Len(q.mul(Q::new(own, 1)));
    // (the divisions it leaves in force: those it found, or the file's own change of them)
    let leave = mg.and_then(|g| g.divisions_after).unwrap_or(divisions);
    let dur_after = |q: Q| Len(q.mul(Q::new(leave, 1)));
    let closing = format!(
        "      <attributes><divisions>{leave}</divisions></attributes>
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
    let pickup = mg.and_then(|g| g.implicit).unwrap_or(bar.pickup);
    let implicit = if pickup { " implicit=\"yes\"" } else { "" };
    match mg.and_then(|g| g.number.as_deref()) {
        Some(number) => {
            let _ = writeln!(x, "    <measure number=\"{}\"{implicit}>", esc(number));
        }
        None => {
            let _ = writeln!(x, "    <measure number=\"{}\"{implicit}>", bar.number);
        }
    }
    if bar.new_page {
        x.push_str("      <print new-page=\"yes\"/>\n");
    } else if bar.new_system {
        x.push_str("      <print new-system=\"yes\"/>\n");
    }
    // an ending starts where the bar before is in no ending or another,
    // and ends where the bar after is
    // (or where the file drew its bracket anew, the bar before in the same ending)
    // (compat: the foreign reader's hints, beside what the bar says)
    let again = |b: usize| {
        doc.bars.get(b).is_some_and(|f| f.ending_again)
            || p.measures
                .get(b)
                .and_then(|m| m.given.as_deref())
                .is_some_and(|g| g.ending_again)
    };
    let ending_starts =
        bar.ending.is_some() && (bi == 0 || doc.bars[bi - 1].ending != bar.ending || again(bi));
    let ending_ends = bar.ending.is_some()
        && (doc.bars.get(bi + 1).is_none_or(|n| n.ending != bar.ending) || again(bi + 1));
    let ending_hidden = if bar.ending_hidden || mg.is_some_and(|g| g.ending_hidden) {
        " print-object=\"no\""
    } else {
        ""
    };
    let ending_none = mg.is_some_and(|g| g.ending_none)
        || bar
            .ending_over
            .as_ref()
            .is_some_and(|over| !over.contains(&p.id));
    let ending_text = (bar.ending_text.as_deref()).or(mg.and_then(|g| g.ending_text.as_deref()));
    let start_mark = match (&bar.ending, ending_starts && !ending_none) {
        (Some(n), true) => match ending_text {
            Some(text) => format!(
                "<ending number=\"{n}\" type=\"start\"{ending_hidden}>{}</ending>",
                esc(text)
            ),
            None => format!("<ending number=\"{n}\" type=\"start\"{ending_hidden}>{n}.</ending>"),
        },
        _ => String::new(),
    };
    // (a repeat's barline in a style of its own, or none written: given)
    let style_xml = |drawn: Option<Option<&str>>, own: &str| match drawn.unwrap_or(Some(own)) {
        Some(s) => format!("<bar-style>{s}</bar-style>"),
        None => String::new(),
    };
    if bar.left == Some("repeat-start") {
        let style = style_xml(mg.and_then(|g| g.repeat_start_style), "heavy-light");
        let _ = writeln!(x, "      <barline location=\"left\">{style}{start_mark}<repeat direction=\"forward\"/></barline>");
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
    // (no key stated at the start: only the parts' and staves' own, `key none`)
    let unstated_own: Vec<(Scope, (i8, String))>;
    let keys = if first && doc.key_unstated {
        unstated_own = doc.own_keys.iter().chain(&bar.own_keys).cloned().collect();
        stated(None, bar.key.as_ref(), &unstated_own, p)
    } else {
        stated(
            first.then_some(&header_keys),
            bar.key.as_ref(),
            &bar.own_keys,
            p,
        )
    };
    attrs.push_str(&per_staff(&keys, |(f, m), n| {
        hidden_sign(key_xml(*f, m, n), mg, Sign::Key, n)
    }));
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
            let xml = format!("<time{}><senza-misura/></time>", number_attr(n));
            return hidden_sign(xml, mg, Sign::Time, n);
        }
        let xml = format!(
            "<time{}{symbol}><beats>{}</beats><beat-type>{}</beat-type></time>",
            number_attr(n),
            t.beats_text(),
            t.beat_type
        );
        hidden_sign(xml, mg, Sign::Time, n)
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
            let n = if p.staves > 1 { Some(st) } else { None };
            attrs.push_str(&hidden_sign(clef_xml(c, n), mg, Sign::Clef, n));
        }
    }
    // a staff hidden, shown again or drawn at another size from this bar on
    for (st, drawn) in mg.map_or(&[][..], |g| g.staves.as_slice()) {
        let number = number_attr((p.staves > 1).then_some(*st));
        let _ = match drawn {
            StaffDrawn::Hidden => write!(attrs, "<staff-details{number} print-object=\"no\"/>"),
            StaffDrawn::Shown => write!(attrs, "<staff-details{number} print-object=\"yes\"/>"),
            StaffDrawn::Size(size) => write!(
                attrs,
                "<staff-details{number}><staff-size>{}</staff-size></staff-details>",
                trim_float(*size)
            ),
        };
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
    // (each jump where the file drew it, at the bar's start or end)
    let jump_drawn = |j: &Jump| mg.and_then(|g| g.jumps.iter().find(|d| d.jump == *j));
    let jump_starts = |j: &Jump| {
        jump_drawn(j)
            .and_then(|d| d.at_start)
            .unwrap_or(j.at_start())
    };
    if pi == 0 {
        for j in bar.jumps.iter().filter(|j| jump_starts(j)) {
            x.push_str(&jump_drawn_xml(*j, jump_drawn(j)));
        }
    }
    // tempo on the first part's first staff
    let tempo = if bi == 0 {
        bar.tempo.clone().or(doc.tempo.clone())
    } else {
        bar.tempo.clone()
    };
    // (after the marks at the bar's start the file wrote before it, where it did)
    let mut tempo_after = mg.map_or(0, |g| g.tempo_after_marks);
    let mut tempo_held = None;
    if pi == 0 {
        if let Some((words, bpm)) = tempo {
            let staff = if p.staves > 1 { "<staff>1</staff>" } else { "" };
            let t = tempo_xml(&words, bpm, staff);
            match tempo_after {
                0 => x.push_str(&t),
                _ => tempo_held = Some(t),
            }
        }
    }
    let voices: Vec<(VoiceKey, &Vec<Item>)> = p.voices_placed(bi).collect();
    let last_voice = voices.len().saturating_sub(1);
    // (the barlines drawn inside the bar that a file gives as a hint, not said
    // (`DirKind::Barline`): after the note of their staff's first voice that ends where they
    // stand. For `foreign.rs`, which gives them so until it says them)
    let middle_xml = middle_barline_xml;
    let mut middle: Vec<(Q, u8, &'static str)> =
        mg.map_or_else(Vec::new, |g| g.middle_barlines.clone());
    let mut first = true;
    let mut prev_total = Q::ZERO;
    for (vi, (vk, items)) in voices.into_iter().enumerate() {
        // where the closing statement stands in the last voice (before the item of this index)
        let close_at = (own != leave && vi == last_voice).then(|| {
            let last_note = items.iter().rposition(|i| matches!(i, Item::Note(_)));
            match last_note {
                Some(k) => match &items[k] {
                    Item::Note(n)
                        if is_forward(&doc.notes[*n]) && leave % doc.notes[*n].dur.d() == 0 =>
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
                    let given_number = doc
                        .spans
                        .on_mark(d.id)
                        .and_then(|id| doc.given_spans.get(&id))
                        .and_then(|g| g.number);
                    let number = match d.kind {
                        // (a hairpin alone: the file's number, else one nothing pairs it by)
                        DirKind::Wedge(_, 0) => given_number,
                        // (a line said alone: as a hairpin alone, a start 16 and an end 15)
                        _ if doc.lone_marks.contains(&d.id) => Some(lone_number(&d.kind)),
                        _ => span.map(|s| given_number.unwrap_or(s.number)),
                    };
                    let drawn = doc.brackets.get(&d.id).copied();
                    let board = doc.fretboards.get(&d.id);
                    match doc.given_marks.get(&d.id) {
                        None if drawn.is_none() && board.is_none() => {
                            write_dir(x, d, derived, mv, staff, number)
                        }
                        None => {
                            let mut one = String::new();
                            write_dir(&mut one, d, derived, mv, staff, number);
                            if let Some(b) = drawn {
                                bracket_xml(&mut one, b);
                            }
                            if let Some(f) = board {
                                fretboard_xml(&mut one, f);
                            }
                            x.push_str(&one);
                        }
                        Some(g) => {
                            let mut one = String::new();
                            write_dir(&mut one, d, derived, mv, staff, number);
                            if let Some(b) = drawn {
                                bracket_xml(&mut one, b);
                            }
                            if let Some(f) = board {
                                fretboard_xml(&mut one, f);
                            }
                            let one = given_dir(one, g, mv, &dur);
                            if !(g.joined && join_direction(x, &one)) {
                                x.push_str(&one);
                            }
                        }
                    }
                    if tempo_held.is_some() && vi == 0 && d.at == Q::ZERO {
                        tempo_after -= 1;
                        if tempo_after == 0 {
                            x.push_str(&tempo_held.take().expect("a tempo"));
                        }
                    }
                }
                Item::Note(n) => {
                    let ev = &doc.notes[*n];
                    let d: &dyn Fn(Q) -> Len = if closed { &dur_after } else { &dur };
                    let from = x.len();
                    write_note(x, (*n, doc), mv, staff, d, p, &drums)?;
                    pos = pos.add(ev.dur);
                    if let Some(k) = middle
                        .iter()
                        .position(|m| m.0 == pos && m.1 == vk.1 && ev.grace.is_none())
                    {
                        x.push_str(&middle_xml(middle.remove(k).2));
                    }
                    // (the syllables of the note it leads to the file draws on it)
                    let before =
                        |m: EventId| doc.notes[m].grace.is_some() && doc.notes[m].steal == 0;
                    if before(*n) {
                        let nth = items[..ii]
                            .iter()
                            .rev()
                            .filter_map(|i| match i {
                                Item::Note(m) => Some(*m),
                                Item::Dir(_) => None,
                            })
                            .take_while(|m| before(*m))
                            .count();
                        let lead = items[ii + 1..].iter().find_map(|i| match i {
                            Item::Note(m) if doc.notes[*m].grace.is_none() => Some(*m),
                            _ => None,
                        });
                        let drawn = |m: EventId, v: u32| {
                            doc.given
                                .get(&m)
                                .is_some_and(|g| g.lyrics_on_grace.contains(&(v, nth as u8)))
                        };
                        if let Some(m) = lead {
                            let ly = lyrics_xml(doc, m, p.lang.as_deref(), |v| drawn(m, v));
                            if let Some(at) = x[from..].find("</note>") {
                                x.insert_str(from + at, &ly);
                            }
                        }
                    }
                }
            }
        }
        if let Some(t) = tempo_held.take() {
            x.push_str(&t);
        }
        if close_at == Some(items.len()) {
            x.push_str(&closing);
        }
        if pos.lt(total) {
            let said = "internal: a voice short of its length";
            return Err(Refusal::new(Refused::Internal, said));
        }
    }
    // (any no note ends at: at the bar's end)
    for m in middle {
        x.push_str(&middle_xml(m.2));
    }
    if pi == 0 {
        for j in bar.jumps.iter().filter(|j| !jump_starts(j)) {
            x.push_str(&jump_drawn_xml(*j, jump_drawn(j)));
        }
    }
    // an ending closed with a hook where it repeats, open where it does not
    let end_mark = match (&bar.ending, ending_ends && !ending_none) {
        (Some(n), true) => {
            let hook = (bar.ending_hook)
                .or(mg.and_then(|g| g.ending_hook))
                .unwrap_or(bar.right == Some("repeat-end"));
            let kind = if hook { "stop" } else { "discontinue" };
            format!("<ending number=\"{n}\" type=\"{kind}\"{ending_hidden}/>")
        }
        _ => String::new(),
    };
    // a repeat closing an ending of several passes ("1, 2") is taken
    // that many times, and the music goes on to the next ending after
    let unsaid = mg.is_some_and(|g| g.repeat_times_unsaid);
    let times = mg
        .and_then(|g| g.repeat_times)
        .filter(|_| !unsaid)
        .or(bar
            .ending
            .as_deref()
            .and_then(|n| n.split(", ").filter_map(|n| n.parse::<u32>().ok()).max())
            .filter(|&last| last >= 2)
            .map(|last| last + 1)
            .filter(|_| !unsaid))
        .map(|times| format!(" times=\"{times}\""))
        .unwrap_or_default();
    // (a fermata over the barline: after its style, before its ending)
    let end_mark = match bar
        .fermata
        .filter(|_| !mg.is_some_and(|g| g.fermata_unwritten))
    {
        Some(k) => {
            let once = mg.is_some_and(|g| g.fermata_once);
            let drawn = mg.and_then(|g| g.fermatas_drawn.clone());
            let fs: String = drawn
                .unwrap_or_else(|| barline_fermatas(k, if once { 1 } else { p.staves }))
                .iter()
                .map(|k| format!("<fermata type=\"{k}\"/>"))
                .collect();
            format!("{fs}{end_mark}")
        }
        None => end_mark,
    };
    if let Some(r) = bar.right {
        let inner = match r {
            "final" => format!("<bar-style>light-heavy</bar-style>{end_mark}"),
            "double" => format!("<bar-style>light-light</bar-style>{end_mark}"),
            "repeat-end" => format!(
                "{}{end_mark}<repeat direction=\"backward\"{times}/>",
                style_xml(mg.and_then(|g| g.repeat_end_style), "light-heavy")
            ),
            // (`barline none`, `barline dashed`: its own style)
            other => format!("<bar-style>{other}</bar-style>{end_mark}"),
        };
        let _ = writeln!(x, "      <barline location=\"right\">{inner}</barline>");
    } else if !end_mark.is_empty() {
        let _ = writeln!(x, "      <barline location=\"right\">{end_mark}</barline>");
    }
    x.push_str("    </measure>\n");
    Ok(())
}

/// An attribute set in the first tag `tag` opens in `s`: its value replaced, or the attribute
/// put at the tag's end. Nothing where `s` has no such tag.
fn set_attr(s: &mut String, tag: &str, name: &str, value: &str) {
    let open = format!("<{tag}");
    let Some(at) = s
        .match_indices(&open)
        .map(|m| m.0)
        .find(|&i| matches!(s.as_bytes().get(i + open.len()), Some(b' ' | b'>' | b'/')))
    else {
        return;
    };
    let close = at + s[at..].find('>').unwrap_or(s.len() - at);
    let close = if s[..close].ends_with('/') {
        close - 1
    } else {
        close
    };
    let key = format!(" {name}=\"");
    match s[at..close].find(&key) {
        Some(i) => {
            let from = at + i + key.len();
            let to = from + s[from..].find('"').unwrap_or(0);
            s.replace_range(from..to, value);
        }
        None => s.insert_str(close, &format!("{key}{value}\"")),
    }
}

/// A line of dashes' start or end as [`write_dir`] wrote it (`s`), drawn as a bracket: its
/// `<dashes>` a `<bracket>`, with its end and its line where said.
fn bracket_xml(s: &mut String, b: BracketDrawn) {
    if let Some(a) = s.find("<dashes ") {
        if let Some(len) = s[a..].find("/>") {
            let attrs = s[a + "<dashes ".len()..a + len].trim_end().to_owned();
            let mut more = String::new();
            if let Some(e) = b.line_end {
                let _ = write!(more, " line-end=\"{e}\"");
            }
            if let Some(t) = b.line_type {
                let _ = write!(more, " line-type=\"{t}\"");
            }
            s.replace_range(a..a + len + 2, &format!("<bracket {attrs}{more}/>"));
        }
    }
}

/// A direction as [`write_dir`] wrote it (`s`), drawn as the file drew it (`g`): its side, its
/// voice's number, its offset, the sounds beside it, a pedal's line and sign, a hairpin's
/// niente.
fn given_dir(mut s: String, g: &MarkGiven, mv: u32, dur: &dyn Fn(Q) -> Len) -> String {
    if s.contains("<harmony") {
        return given_harmony(s, g, dur);
    }
    if !s.contains("<direction") {
        return s;
    }
    if let Some(side) = g.side {
        set_attr(&mut s, "direction", "placement", side.placement());
    }
    if let Some(v) = &g.voice {
        s = s.replacen(
            &format!("<voice>{mv}</voice>"),
            &format!("<voice>{}</voice>", esc(v)),
            1,
        );
    }
    if let Some((q, sound)) = g.offset {
        let sound = if sound { " sound=\"yes\"" } else { "" };
        let offset = format!("<offset{sound}>{}</offset>", dur(q));
        let at = ["<voice>", "<staff>", "<sound", "</direction>"]
            .iter()
            .find_map(|t| s.find(t));
        if let Some(at) = at {
            s.insert_str(at, &offset);
        }
    }
    if let Some(p) = g.pedal {
        set_attr(&mut s, "pedal", "line", if p.line { "yes" } else { "no" });
        if let Some(sign) = p.sign {
            set_attr(&mut s, "pedal", "sign", if sign { "yes" } else { "no" });
        }
    }
    if g.niente {
        set_attr(&mut s, "wedge", "niente", "yes");
    }
    if g.tempo_unsounded {
        if let Some(a) = s.find("<sound tempo=\"") {
            if let Some(len) = s[a..].find("/>") {
                s.replace_range(a..a + len + 2, "");
            }
        }
    }
    if let Some(hidden) = g.other_direction {
        let po = if hidden { " print-object=\"no\"" } else { "" };
        if let Some(a) = s.find("<words font-style=\"italic\">") {
            let len = "<words font-style=\"italic\">".len();
            s.replace_range(a..a + len, &format!("<other-direction{po}>"));
            s = s.replacen("</words>", "</other-direction>", 1);
        }
    }
    // (a line of dashes from no words; drawn as a bracket)
    if g.words_unwritten {
        s = s.replacen(
            "<direction-type><words font-style=\"italic\"></words></direction-type>",
            "",
            1,
        );
    }
    // (compat: the foreign reader's hint, until it says `Score::brackets`)
    if let Some(b) = g.bracket {
        bracket_xml(&mut s, b);
    }
    if g.dynamic_as_words {
        // (`<dynamics><mf/></dynamics>` as `<other-dynamics>mf</other-dynamics>`)
        if let Some(a) = s.find("<dynamics><") {
            let from = a + "<dynamics><".len();
            if let Some(len) = s[from..].find("/></dynamics>") {
                let name = s[from..from + len].to_owned();
                if !name.starts_with("other-dynamics") {
                    s.replace_range(
                        a..from + len + "/></dynamics>".len(),
                        &format!("<dynamics><other-dynamics>{name}</other-dynamics></dynamics>"),
                    );
                }
            }
        }
    }
    for (name, v) in [("dynamics", g.sound_dynamics), ("tempo", g.sound_tempo)] {
        let Some(v) = v else { continue };
        if s.contains("<sound") {
            set_attr(&mut s, "sound", name, &trim_float(v));
        } else if let Some(at) = s.rfind("</direction>") {
            s.insert_str(at, &format!("<sound {name}=\"{}\"/>", trim_float(v)));
        }
    }
    s
}

/// A chord symbol as [`write_dir`] wrote it (`s`), drawn as the file drew it (`g`): its
/// fretboard diagram and its offset, before its staff.
fn given_harmony(mut s: String, g: &MarkGiven, dur: &dyn Fn(Q) -> Len) -> String {
    let mut more = String::new();
    if let Some(f) = &g.frame {
        more.push_str(&frame_xml(f));
    }
    if let Some((q, sound)) = g.offset {
        let sound = if sound { " sound=\"yes\"" } else { "" };
        let _ = write!(more, "<offset{sound}>{}</offset>", dur(q));
    }
    if let Some(at) = s.find("<staff>").or_else(|| s.find("</harmony>")) {
        s.insert_str(at, &more);
    }
    s
}

/// A chord symbol as [`write_dir`] wrote it (`s`) with its fretboard diagram, before its staff.
fn fretboard_xml(s: &mut String, f: &crate::model::Fretboard) {
    if let Some(at) = s.find("<staff>").or_else(|| s.find("</harmony>")) {
        s.insert_str(at, &frame_xml(f));
    }
}

/// A fretboard diagram as MusicXML's `<frame>`.
fn frame_xml(f: &crate::model::Fretboard) -> String {
    let mut x = String::from("<frame");
    if let Some(u) = &f.unplayed {
        let _ = write!(x, " unplayed=\"{}\"", esc(u));
    }
    let _ = write!(
        x,
        "><frame-strings>{}</frame-strings><frame-frets>{}</frame-frets>",
        f.strings, f.frets
    );
    if let Some(ff) = &f.first_fret {
        x.push_str("<first-fret");
        if let Some(t) = &ff.text {
            let _ = write!(x, " text=\"{}\"", esc(t));
        }
        if let Some(r) = ff.right {
            let _ = write!(x, " location=\"{}\"", if r { "right" } else { "left" });
        }
        let _ = write!(x, ">{}</first-fret>", ff.fret);
    }
    for n in &f.notes {
        let _ = write!(
            x,
            "<frame-note><string>{}</string><fret>{}</fret>",
            n.string, n.fret
        );
        if let Some(t) = &n.fingering {
            let _ = write!(x, "<fingering>{}</fingering>", esc(t));
        }
        if let Some(b) = n.barre {
            let _ = write!(x, "<barre type=\"{}\"/>", if b { "start" } else { "stop" });
        }
        x.push_str("</frame-note>");
    }
    x.push_str("</frame>");
    x
}

/// `one` (a direction) written into the direction `x` ends with, after its marks: its
/// `<direction-type>`s, and its `<sound>` where that has none. False where `x` does not end
/// with a direction or both have a sound: `one` is then written apart.
fn join_direction(x: &mut String, one: &str) -> bool {
    let Some(body) = x.strip_suffix("</direction>\n") else {
        return false;
    };
    let start = body
        .match_indices("<direction")
        .map(|(i, _)| i)
        .filter(|i| matches!(body.as_bytes().get(i + 10), Some(b' ' | b'>')))
        .last();
    let (Some(start), Some(first), Some(last)) = (
        start,
        one.find("<direction-type>"),
        one.rfind("</direction-type>"),
    ) else {
        return false;
    };
    if one.matches("</direction>").count() != 1 || !one.trim_start().starts_with("<direction") {
        return false;
    }
    let types = &one[first..last + "</direction-type>".len()];
    let sound = one
        .find("<sound")
        .and_then(|s| one[s..].find("/>").map(|e| one[s..s + e + 2].to_owned()));
    let target = &body[start..];
    if sound.is_some() && target.contains("<sound") {
        return false;
    }
    let Some(at) = target.rfind("</direction-type>") else {
        return false;
    };
    let at = start + at + "</direction-type>".len();
    let end = body.len();
    if let Some(sound) = sound {
        x.insert_str(end, &sound);
    }
    x.insert_str(at, types);
    true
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
                format!("<other-dynamics>{}</other-dynamics>", esc(dy))
            };
            let _ = writeln!(
                x,
                "      <direction placement=\"below\"><direction-type><dynamics>{mark}</dynamics></direction-type>{vo}{st}</direction>"
            );
        }
        DirKind::Wedge(w, k) => {
            // (one alone, `\<:open` `\!:alone`, numbered apart from every pair and from each
            // other: an open one 16, a close of none 15, so no reader pairs them)
            let alone = if *w == "stop" { 15 } else { 16 };
            let k = number.unwrap_or(if *k == 0 { alone } else { *k });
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
            // checked when read: a chord symbol, or else text alone
            let h = harmony_xml(h, staff).unwrap_or_else(|_| harmony_text_xml(h, staff));
            let _ = writeln!(x, "      {h}");
        }
        DirKind::Tempo(words, bpm) => x.push_str(&tempo_xml(words, *bpm, &format!("{vo}{st}"))),
        DirKind::Symbol(g) => {
            let _ = writeln!(
                x,
                "      <direction placement=\"above\"><direction-type><other-direction smufl=\"{}\"/></direction-type>{vo}{st}</direction>",
                esc(g)
            );
        }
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
        DirKind::Barline(s) => x.push_str(&middle_barline_xml(s)),
    }
}

/// A barline drawn inside the bar, of a `<bar-style>` (`DirKind::Barline`).
fn middle_barline_xml(style: &str) -> String {
    format!("      <barline location=\"middle\"><bar-style>{style}</bar-style></barline>\n")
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

/// The chord symbols' kinds: what follows the root, and MusicXML's `<kind>` for it (the
/// first of a kind its plainest).
pub(crate) const HARMONY_KINDS: &[(&str, &str)] = &[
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

/// A chord symbol of text alone (`\chordtext:4`, a numeral, a function): MusicXML's kind
/// `none` with its text, on a root not printed, as MuseScore writes one.
pub(crate) fn harmony_text_xml(text: &str, staff: Option<u8>) -> String {
    let st = staff
        .map(|s| format!("<staff>{s}</staff>"))
        .unwrap_or_default();
    format!(
        "<harmony placement=\"above\"><root><root-step text=\"\">C</root-step></root><kind text=\"{}\">none</kind>{st}</harmony>",
        esc(text)
    )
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
    let kind_of = |s: &str| HARMONY_KINDS.iter().find(|k| k.0 == s).map(|k| k.1);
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

/// [`tuplet_marks`] drawn as a file drew them: each tuplet's number shown or hidden, its bracket
/// drawn or not (`shown`, by the tuplet's level).
pub(crate) fn tuplet_marks_shown(ev: &NoteEv, shown: &[TupletShown]) -> String {
    let no = tuplet_marks(ev);
    // (the starts are written outermost first, one for each tuplet the note starts)
    let levels: Vec<usize> = ev
        .tuplets
        .iter()
        .enumerate()
        .filter(|t| t.1 .2)
        .map(|t| t.0)
        .collect();
    let mut out = String::new();
    let mut rest = no.as_str();
    let mut k = 0;
    while let Some(at) = rest.find("<tuplet type=\"start\"") {
        out.push_str(&rest[..at]);
        let end = at + rest[at..].find('>').map_or(rest.len() - at, |e| e + 1);
        let mut tag = rest[at..end].to_owned();
        let level = levels.get(k).copied();
        if let Some(t) = shown.iter().find(|t| Some(t.level as usize) == level) {
            if let Some(b) = t.bracket {
                set_attr(&mut tag, "tuplet", "bracket", if b { "yes" } else { "no" });
            }
            if let Some(sn) = t.number {
                set_attr(&mut tag, "tuplet", "show-number", sn.name());
            }
        }
        out.push_str(&tag);
        rest = &rest[end..];
        k += 1;
    }
    out.push_str(rest);
    out
}

/// A tie's end on a note (`<tied>`), its curve drawn as the file drew it (`given`).
fn tied(ty: &str, given: Option<&SpanGiven>) -> String {
    let mut t = format!("<tied type=\"{ty}\"/>");
    if let Some(l) = given.and_then(|g| g.line_type) {
        set_attr(&mut t, "tied", "line-type", l);
    }
    if let Some(o) = given.and_then(|g| g.orientation) {
        set_attr(&mut t, "tied", "orientation", o.orientation());
    }
    if let Some(o) = given.and_then(|g| g.side) {
        set_attr(&mut t, "tied", "placement", o.placement());
    }
    t
}

/// What the file drew for the tie that starts (or ends) on this pitch of note `n`.
fn tie_given<'a>(
    doc: &'a Score,
    n: usize,
    written: Option<&Pitch>,
    start: bool,
) -> Option<&'a SpanGiven> {
    if doc.given_spans.is_empty() {
        return None;
    }
    let at = Anchor::Pitch(n, written?.key());
    let ways = [TieWay::Next, TieWay::Held, TieWay::FromGrace];
    ways.into_iter().find_map(|w| {
        let id = if start {
            doc.spans
                .starting_ids(n, SpanKind::Tie(w))
                .find(|t| t.1.start == at)?
                .0
        } else {
            doc.spans
                .ending_ids(n, SpanKind::Tie(w))
                .find(|t| t.1.end.as_ref() == Some(&at))?
                .0
        };
        doc.given_spans.get(&id)
    })
}

/// A slur's end on a note, its number and its curve as the file drew them (`given`).
fn slur(ty: &str, sp: &Span, given: Option<&SpanGiven>) -> String {
    let number = given.and_then(|g| g.number).unwrap_or(sp.number);
    let mut t = format!("<slur type=\"{ty}\" number=\"{number}\"/>");
    if let Some(l) = given.and_then(|g| g.line_type) {
        set_attr(&mut t, "slur", "line-type", l);
    }
    if let Some(o) = given.and_then(|g| g.side) {
        set_attr(&mut t, "slur", "placement", o.placement());
    }
    if let Some(o) = given.and_then(|g| g.orientation) {
        set_attr(&mut t, "slur", "orientation", o.orientation());
    }
    t
}

/// An articulation or an ornament (`<staccato/>`), drawn as the file drew it (`given`): its
/// side, a breath mark's or a caesura's shape.
fn mark_xml(a: &str, given: Option<&Given>) -> String {
    let Some(g) = given else {
        return format!("<{a}/>");
    };
    let mut t = match (a, g.breath, g.caesura) {
        ("breath-mark", Some(b), _) => format!("<{a}>{}</{a}>", b.name()),
        ("caesura", _, Some(c)) => format!("<{a}>{}</{a}>", c.name()),
        _ => format!("<{a}/>"),
    };
    if let Some((_, side)) = g.sides.iter().find(|x| x.0 == a) {
        set_attr(&mut t, a, "placement", side.placement());
    }
    t
}

/// The number a span's end said alone is written with (`:open`, `:end`): 16 a start, 15 an end,
/// apart from every span paired and from each other, so that no reader pairs it with anything.
pub(crate) const LONE_START: u8 = 16;
pub(crate) const LONE_END: u8 = 15;

/// A mark said alone's number ([`LONE_START`], [`LONE_END`]): which end it is, its kind says.
fn lone_number(kind: &DirKind) -> u8 {
    match kind {
        DirKind::DashesStop | DirKind::Octave(0) | DirKind::Wedge("stop", _) => LONE_END,
        _ => LONE_START,
    }
}

/// The number of the last of these spans, or 1 with none: of a note's glissandos or trill lines
/// only one starts on it and one ends on it, and its marks carry that one's number.
fn last_number<'a>(doc: &Score, spans: impl Iterator<Item = (SpanId, &'a Span)>) -> u8 {
    spans.last().map_or(1, |(id, s)| {
        let given = doc.given_spans.get(&id).and_then(|g| g.number);
        given.unwrap_or(s.number)
    })
}

/// A chord's lowest note on the staff and its highest (the first of the lowest, the last of
/// the highest): where a non-arpeggiate bracket's `bottom` and `top` are written.
pub(crate) fn chord_ends(ps: &[Pitch]) -> (usize, usize) {
    let place =
        |p: &Pitch| i32::from(p.octave) * 7 + "CDEFGAB".find(p.step).map_or(0, |i| i as i32);
    let mut low = 0;
    let mut high = 0;
    for (k, p) in ps.iter().enumerate() {
        if place(p) < place(&ps[low]) {
            low = k;
        }
        if place(p) >= place(&ps[high]) {
            high = k;
        }
    }
    (low, high)
}

/// A barline's fermatas in a part of `staves` staves, as MuseScore writes them: one a staff,
/// the plain one upright over the first staff and inverted under the second.
pub(crate) fn barline_fermatas(kind: &'static str, staves: u8) -> Vec<&'static str> {
    (1..=staves.max(1))
        .map(|st| if st == 1 { kind } else { "inverted" })
        .collect()
}

/// A note's syllables as `<lyric>`s, of the verses `take` takes, drawn as the file drew
/// them.
fn lyrics_xml(doc: &Score, n: EventId, lang: Option<&str>, take: impl Fn(u32) -> bool) -> String {
    let (ev, der, given) = (&doc.notes[n], &doc.derived[n], doc.given.get(&n));
    let mut s = String::new();
    for (verse, l) in ev.lyrics.iter().filter(|(v, _)| take(**v)) {
        // the verse's own language, else its part's: said on each <text> (the schema has
        // no language on <lyric>)
        let lang = l
            .lang
            .as_deref()
            .or(lang)
            .map(|l| format!(" xml:lang=\"{}\"", esc(l)))
            .unwrap_or_default();
        let number = given
            .and_then(|g| g.lyric_numbers.iter().find(|n| n.0 == *verse))
            .map_or_else(|| verse.to_string(), |n| esc(&n.1));
        if given.is_some_and(|g| g.hidden_lyrics.contains(verse)) {
            let _ = write!(s, "<lyric number=\"{number}\" print-object=\"no\">");
        } else {
            let _ = write!(s, "<lyric number=\"{number}\">");
        }
        // (the apostrophes the file draws curly)
        let mut text = l.text.clone();
        if let Some(g) = given.filter(|g| g.apostrophes.iter().any(|a| a.0 == *verse)) {
            let mut k = 0u32;
            text = text
                .chars()
                .map(|c| {
                    if c != '\'' {
                        return c;
                    }
                    k += 1;
                    g.apostrophes
                        .iter()
                        .find(|a| a.0 == *verse && a.1 == k - 1)
                        .map_or(c, |a| a.2.glyph())
                })
                .collect();
        }
        let parts: Vec<&str> = text.split('_').collect();
        for (i, t) in parts.iter().enumerate() {
            if i > 0 {
                s.push_str("<elision>\u{203F}</elision>");
            } else {
                let given = given.and_then(|g| g.syllabic.iter().find(|x| x.0 == *verse));
                match given {
                    Some((_, Some(syllabic))) => {
                        let _ = write!(s, "<syllabic>{syllabic}</syllabic>");
                    }
                    Some((_, None)) => {}
                    None => {
                        let syllabic = der.syllabic.get(verse).copied().unwrap_or("single");
                        let _ = write!(s, "<syllabic>{syllabic}</syllabic>");
                    }
                }
            }
            let mut t = t.replace(LYRIC_UNDERSCORE, "_");
            // (the spaces after it the file has)
            if i + 1 == parts.len() {
                let blanks = given.and_then(|g| g.blanks.iter().find(|x| x.0 == *verse));
                if let Some((_, b)) = blanks {
                    t.extend(b.iter().map(|b| b.glyph()));
                }
            }
            let _ = write!(s, "<text{lang}>{}</text>", esc(&t));
        }
        // (an empty text after it, the file's)
        if given.is_some_and(|g| g.empty_texts.contains(verse)) {
            let _ = write!(s, "<text{lang}></text>");
        }
        match given.and_then(|g| g.extends.iter().find(|x| x.0 == *verse)) {
            Some((_, Some(""))) => s.push_str("<extend/>"),
            Some((_, Some(t))) => {
                let _ = write!(s, "<extend type=\"{t}\"/>");
            }
            Some((_, None)) => {}
            None if l.extend => s.push_str("<extend/>"),
            None => {}
        }
        s.push_str("</lyric>");
    }
    s
}

pub(crate) fn write_note(
    x: &mut String,
    (n, doc): (usize, &Score),
    mv: u32,
    staff: Option<u8>,
    dur: &dyn Fn(Q) -> Len,
    part: &Part,
    // the part's drums by place, the part's own instrument last (empty where it has no drums)
    drums: &[(DrumPlace, String)],
) -> Result<()> {
    let (ev, der, spans) = (&doc.notes[n], &doc.derived[n], &doc.spans);
    let (lang, max_staff) = (part.lang.as_deref(), part.staves);
    // what the file drew for it where the writer would draw otherwise
    let given = doc.given.get(&n);
    let voice = match given.and_then(|g| g.voice.as_deref()) {
        Some(v) => esc(v),
        None => mv.to_string(),
    };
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
        Kind::Space if !ev.tuplets.is_empty() && !given.is_some_and(|g| g.forward) => {
            let marks = tuplet_marks(ev);
            let notations = if marks.is_empty() {
                String::new()
            } else {
                format!("<notations>{marks}</notations>")
            };
            let _ = writeln!(
                x,
                "      <note print-object=\"no\"><rest/><duration>{}</duration><voice>{voice}</voice><type>{}</type>{}{}{st}{notations}</note>",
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
                "      <forward><duration>{}</duration><voice>{voice}</voice>{st}</forward>",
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
        // (a rest not printed, `-hidden`; or given so by `foreign.rs`, until it says it)
        if crate::fmn::parse::is_hidden(ev) || given.is_some_and(|g| g.rest_hidden) {
            set_attr(&mut s, "note", "print-object", "no");
        }
        if let Some(g) = given {
            if let Some(Some(id)) = g.ids.get(k) {
                set_attr(&mut s, "note", "id", &esc(id));
            }
            if let Some(v) = g.dynamics {
                set_attr(&mut s, "note", "dynamics", &trim_float(v));
            }
            if let Some(v) = g.end_dynamics {
                set_attr(&mut s, "note", "end-dynamics", &trim_float(v));
            }
        }
        if let Some(sl) = ev.grace {
            let slash = if sl { " slash=\"yes\"" } else { "" };
            let mut grace = if ev.steal > 0 {
                // after its note: the time it takes is that note's
                format!("<grace{slash} steal-time-previous=\"{}\"/>", ev.steal)
            } else {
                format!("<grace{slash}/>")
            };
            if let Some(g) = given.and_then(|g| g.grace) {
                if let Some(f) = g.steal_following {
                    set_attr(&mut grace, "grace", "steal-time-following", &f.to_string());
                }
                if let Some(t) = g.make_time {
                    set_attr(&mut grace, "grace", "make-time", &dur(t).to_string());
                }
            }
            s.push_str(&grace);
        }
        // (a cue note's pitch is not played: the note's, or its own in a chord)
        let silent = written.map_or(ev.silent, |w| w.drawn.silent.unwrap_or(ev.silent));
        if silent {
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
            None => {
                let measure = if bar_rest { " measure=\"yes\"" } else { "" };
                match given.and_then(|g| g.rest_at) {
                    Some((step, octave)) => {
                        let _ = write!(
                            s,
                            "<rest{measure}><display-step>{step}</display-step><display-octave>{octave}</display-octave></rest>"
                        );
                    }
                    None => {
                        let _ = write!(s, "<rest{measure}/>");
                    }
                }
            }
        }
        if ev.grace.is_none() && !given.is_some_and(|g| g.duration_unwritten) {
            let _ = write!(
                s,
                "<duration>{}</duration>",
                dur(given.and_then(|g| g.duration).unwrap_or(ev.dur))
            );
        }
        let (tie_start, tie_stop) = match written {
            Some(p) => (
                (p.tie && !der.dropped_ties.contains(&p.key())) || p.tie_open,
                spans.tied_into(n, p.key(), &[TieWay::Next, TieWay::Held, TieWay::FromGrace])
                    || p.tie_end,
            ),
            None => (false, false),
        };
        // how the file drew the ties' ends, where it drew them otherwise
        let stop_given = tie_given(doc, n, *written, false).filter(|_| tie_stop);
        let start_given = tie_given(doc, n, *written, true).filter(|_| tie_start);
        // (a cue note does not sound, so it has the tie's curve and not its sound; nor a tie
        // whose file leaves its sound out)
        let lone_unsounded = given.is_some_and(|g| g.lone_ties_unsounded);
        let (lone_start, lone_stop) = written.map_or((false, false), |p| (p.tie_open, p.tie_end));
        if tie_stop
            && !silent
            && !stop_given.is_some_and(|g| g.tie_unsounded.1)
            && !(lone_stop && lone_unsounded)
        {
            s.push_str("<tie type=\"stop\"/>");
        }
        if tie_start
            && !silent
            && !start_given.is_some_and(|g| g.tie_unsounded.0)
            && !(lone_start && lone_unsounded)
        {
            s.push_str("<tie type=\"start\"/>");
        }
        // in a part with drums each note names its instrument: its place's drum, or the part's
        // (or the one the file names)
        if let Some(Some(id)) = given.and_then(|g| g.instruments.get(k)) {
            let _ = write!(s, "<instrument id=\"{}\"/>", esc(id));
        } else if let (Some(p), Some(own)) = (p, drums.last()) {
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
        // (a chord's pitch's head drawn otherwise than its note's)
        let drawn = written.map(|w| w.drawn).unwrap_or_default();
        let size = if given.is_some_and(|g| g.grace_cue) {
            " size=\"grace-cue\""
        } else if drawn.cue.unwrap_or(ev.cue) {
            " size=\"cue\""
        } else {
            ""
        };
        let _ = write!(s, "<voice>{voice}</voice>");
        if !bar_rest && !given.is_some_and(|g| g.type_unwritten) {
            let _ = write!(s, "<type{size}>{}</type>", type_name(ev.base));
            for _ in 0..ev.dots {
                s.push_str("<dot/>");
            }
        }
        if let Some(Some((alter, paren))) = der.accidentals.get(k) {
            let natural = given.and_then(|g| g.naturals.get(k).copied().flatten());
            let name = match (alter, natural) {
                (1, Some(NaturalWith::Sharp)) => "natural-sharp",
                (-1, Some(NaturalWith::Flat)) => "natural-flat",
                (-2, _) => "flat-flat",
                (-1, _) => "flat",
                (1, _) => "sharp",
                (2, _) => "double-sharp",
                _ => "natural",
            };
            let par = match (p.is_some_and(|p| p.bracket), *paren) {
                (true, _) => " bracket=\"yes\"",
                (false, true) => " parentheses=\"yes\"",
                (false, false) => "",
            };
            let _ = write!(s, "<accidental{par}>{name}</accidental>");
        }
        match given.and_then(|g| g.time_modification) {
            Some(None) => {}
            Some(Some((a, n))) => {
                let _ = write!(
                    s,
                    "<time-modification><actual-notes>{a}</actual-notes><normal-notes>{n}</normal-notes></time-modification>"
                );
            }
            None => s.push_str(&time_modification(ev)),
        }
        let stem = match given.and_then(|g| g.stem) {
            Some(stem) => Some(stem.name()),
            None => der.stem,
        };
        if let Some(stem) = stem {
            if p.is_some() {
                let _ = write!(s, "<stem>{stem}</stem>");
            }
        }
        let artificial = ev.articulations.iter().any(|a| a == "harmonic:artificial");
        let fill = drawn.fill.or(ev.head_fill);
        let filled = match fill {
            Some(true) => " filled=\"yes\"",
            Some(false) => " filled=\"no\"",
            None => "",
        };
        let filled = if drawn.parentheses {
            format!(" parentheses=\"yes\"{filled}")
        } else {
            filled.to_owned()
        };
        let head = drawn.head.or(ev.notehead).filter(|h| *h != "normal");
        if let (Some(h), Some(_)) = (head, p) {
            let _ = write!(s, "<notehead{filled}>{h}</notehead>");
        } else if (fill.is_some() || drawn.parentheses || drawn.head.is_some()) && p.is_some() {
            let _ = write!(s, "<notehead{filled}>normal</notehead>");
        } else if artificial && k == 1 {
            // the note touched is printed as a diamond
            s.push_str("<notehead>diamond</notehead>");
        }
        s.push_str(&st);
        if k == 0 {
            let beams = given.and_then(|g| g.beams.as_ref()).unwrap_or(&der.beams);
            for (lvl, b) in beams.iter().enumerate() {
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
        let alone = doc.lone_notes.get(&n).copied().unwrap_or_default();
        if tie_stop && !stop_given.is_some_and(|g| g.tie_undrawn.1) {
            no.push_str(&tied("stop", stop_given));
        }
        if tie_start && !start_given.is_some_and(|g| g.tie_undrawn.0) {
            no.push_str(&tied("start", start_given));
        }
        // (left to ring: a tie's curve from each of its notes, landing on none)
        if p.is_some() && ev.articulations.iter().any(|a| a == "let-ring") {
            no.push_str("<tied type=\"let-ring\"/>");
        }
        if k == 0 {
            match given.filter(|g| !g.tuplets.is_empty()) {
                Some(g) => no.push_str(&tuplet_marks_shown(ev, &g.tuplets)),
                None => no.push_str(&tuplet_marks(ev)),
            }
            if alone.gliss_end {
                let _ = write!(no, "<glissando type=\"stop\" number=\"{LONE_END}\"/>");
            }
            if der.gliss_stop {
                let _ = write!(
                    no,
                    "<glissando type=\"stop\" number=\"{}\"/>",
                    last_number(doc, spans.ending_ids(n, SpanKind::Glissando))
                );
            }
            if ev.gliss_start {
                let k = match alone.gliss_open {
                    true => LONE_START,
                    false => last_number(doc, spans.starting_ids(n, SpanKind::Glissando)),
                };
                let _ = write!(
                    no,
                    "<glissando type=\"start\" number=\"{k}\" line-type=\"wavy\">gliss.</glissando>"
                );
            }
        }
        // (a slur drawn from the chord's pitch the file drew it from: the first unless given)
        let on = |id: &SpanId, start: bool| {
            let g = doc.given_spans.get(id);
            g.map_or(0, |g| if start { g.pitch.0 } else { g.pitch.1 }) as usize == k
        };
        // (a slur's end said alone, `):end`, and its start, `(:open`: numbered apart)
        if k == 0 {
            for _ in 0..alone.slur_ends {
                let _ = write!(no, "<slur type=\"stop\" number=\"{LONE_END}\"/>");
            }
        }
        for (id, sp) in spans.ending_ids(n, SpanKind::Slur) {
            if on(&id, false) {
                no.push_str(&slur("stop", sp, doc.given_spans.get(&id)));
            }
        }
        for (id, sp) in spans.starting_ids(n, SpanKind::Slur) {
            if on(&id, true) {
                no.push_str(&slur("start", sp, doc.given_spans.get(&id)));
            }
        }
        if k == 0 {
            for _ in 0..alone.slur_opens {
                let _ = write!(no, "<slur type=\"start\" number=\"{LONE_START}\"/>");
            }
        }
        if k == 0 {
            let arts: Vec<&str> = ev
                .articulations
                .iter()
                .map(String::as_str)
                .filter(|a| ARTICULATIONS.contains(a))
                .collect();
            // (a symbol the file draws as an articulation)
            let articulated = given.map_or(&[][..], |g| &g.symbols_articulated[..]);
            if !arts.is_empty() || !articulated.is_empty() {
                no.push_str("<articulations>");
                for a in arts {
                    no.push_str(&mark_xml(a, given));
                }
                for g in articulated {
                    let _ = write!(no, "<other-articulation smufl=\"{}\"/>", esc(g));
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
            let wavy_end = if ev.wavy_stop && alone.trill_end {
                wavy("stop", LONE_END)
            } else if ev.wavy_stop {
                wavy(
                    "stop",
                    last_number(doc, spans.ending_ids(n, SpanKind::TrillLine)),
                )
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
                    no.push_str(&mark_xml(a, given));
                    if a == "trill-mark" && ev.wavy_start && alone.trill_open {
                        no.push_str(&wavy("start", LONE_START));
                    } else if a == "trill-mark" && (ev.wavy_start || ev.wavy_whole) {
                        no.push_str(&wavy(
                            "start",
                            last_number(doc, spans.starting_ids(n, SpanKind::TrillLine)),
                        ));
                    }
                    // (a trill's or a mordent's accidental, inside its wavy line)
                    let acc = format!("accidental-mark@{a}:");
                    if let Some(v) = ev.articulations.iter().find_map(|x| x.strip_prefix(&acc)) {
                        let art = crate::tables::ornament_accidental(a, v);
                        let side = given
                            .and_then(|g| g.sides.iter().find(|s| s.0 == art))
                            .map(|s| s.1);
                        let place = match side {
                            Some(Side::Above) => "above",
                            Some(Side::Below) => "below",
                            None => crate::tables::ornament_accidental_side(a),
                        };
                        let _ = write!(
                            no,
                            "<accidental-mark placement=\"{place}\">{v}</accidental-mark>"
                        );
                    }
                    if a == "trill-mark" && ev.wavy_whole {
                        no.push_str(&wavy(
                            "stop",
                            last_number(doc, spans.ending_ids(n, SpanKind::TrillLine)),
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
            // (the first drawn as the file drew it, where it says more than `.fmn`)
            let mut fermata_given = given.and_then(|g| g.fermata);
            let mut fermata = |ty: &str, shape: &str| {
                let (ty, shape): (&str, &str) = match fermata_given.take() {
                    Some(f) => (
                        if f.inverted { "inverted" } else { "upright" },
                        match f.shape {
                            Some(sh) => sh.name(),
                            None => shape,
                        },
                    ),
                    None => (ty, shape),
                };
                if shape.is_empty() {
                    let _ = write!(no, "<fermata type=\"{ty}\"/>");
                } else {
                    let _ = write!(no, "<fermata type=\"{ty}\">{shape}</fermata>");
                }
            };
            if ev.articulations.iter().any(|a| a == "fermata") {
                fermata("upright", "");
            }
            // (under the note, or of another shape: `fermata:TYPE:SHAPE`)
            for f in ev
                .articulations
                .iter()
                .filter_map(|a| a.strip_prefix("fermata:"))
            {
                let (ty, shape) = f.split_once(':').unwrap_or((f, ""));
                fermata(ty, shape);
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
        if let Some(g) = given.filter(|g| !g.sides.is_empty()) {
            // (a technical mark's side, as the file drew it)
            for (name, side) in &g.sides {
                set_attr(&mut tech, name, "placement", side.placement());
            }
        }
        if !tech.is_empty() {
            let _ = write!(no, "<technical>{tech}</technical>");
        }
        if ev.articulations.iter().any(|a| a == "arpeggiate") && p.is_some() {
            no.push_str("<arpeggiate/>");
        }
        if k == 0 {
            for g in ev
                .articulations
                .iter()
                .filter_map(|a| a.strip_prefix("symbol:"))
                .filter(|g| !given.is_some_and(|x| x.symbols_articulated.iter().any(|s| s == g)))
            {
                let _ = write!(no, "<other-notation type=\"single\" smufl=\"{}\"/>", esc(g));
            }
        }
        if ev.articulations.iter().any(|a| a == "non-arpeggiate") {
            if let Kind::Pitches(ps) = &ev.kind {
                let (low, high) = chord_ends(ps);
                // (on one note, its top alone, as MuseScore writes it)
                if k == low && ps.len() > 1 {
                    no.push_str("<non-arpeggiate type=\"bottom\"/>");
                }
                if k == high {
                    no.push_str("<non-arpeggiate type=\"top\"/>");
                }
            }
        }
        if !no.is_empty() {
            if given.is_some_and(|g| g.notations_hidden) {
                let _ = write!(s, "<notations print-object=\"no\">{no}</notations>");
            } else {
                let _ = write!(s, "<notations>{no}</notations>");
            }
        }
        if k == 0 {
            // (a syllable the file draws on a grace note before it is written there)
            let on_grace =
                |v: u32| given.is_some_and(|g| g.lyrics_on_grace.iter().any(|x| x.0 == v));
            s.push_str(&lyrics_xml(doc, n, lang, |v| !on_grace(v)));
        }
        s.push_str("</note>\n");
        x.push_str(&s);
    }
    Ok(())
}

#[cfg(test)]
mod given_tests {
    //! The writer honours the given layer: a hint is written where there is one, the derived
    //! thing where there is none.
    use super::*;

    fn parsed(body: &str) -> Score {
        let text = format!("part V \"Voice\" voice\ntime 2/4\n{body}");
        crate::fmn::parse(&text).unwrap_or_else(|e| panic!("{e}")).0
    }

    fn measure(s: &Score, bi: usize) -> String {
        let mut x = String::new();
        write_measure(&mut x, s, 0, bi, divisions(s)).unwrap();
        x
    }

    fn notes(s: &Score, bi: usize) -> Vec<EventId> {
        s.parts[0].measures[bi].voices[&(1, 1)]
            .iter()
            .filter_map(|i| match i {
                Item::Note(n) => Some(*n),
                Item::Dir(_) => None,
            })
            .collect()
    }

    #[test]
    fn a_notes_hints_are_written() {
        let mut s = parsed("bar 1\nV: c4/8 d4 r/4\n");
        let ns = notes(&s, 0);
        let plain = measure(&s, 0);
        assert!(plain.contains("<beam number=\"1\">begin</beam>"), "{plain}");
        s.notes[ns[0]]
            .articulations
            .extend(["staccato".to_owned(), "breath-mark".to_owned()]);
        s.notes[ns[0]].fingers = vec![2];
        s.derived[ns[0]].accidentals = vec![Some((1, false))];
        s.notes[ns[1]].grace = Some(true);
        s.notes[ns[1]].lyrics.insert(
            1,
            Syllable {
                text: "la".into(),
                ..Syllable::default()
            },
        );
        s.given.insert(
            ns[0],
            Given {
                stem: Some(Stem::None),
                beams: Some(Vec::new()),
                ids: vec![Some("a1".into())],
                voice: Some("3".into()),
                sides: vec![
                    ("staccato".into(), Side::Above),
                    ("fingering".into(), Side::Below),
                ],
                breath: Some(BreathShape::Tick),
                instruments: vec![Some("P1-I2".into())],
                dynamics: Some(90.0),
                end_dynamics: Some(70.5),
                naturals: vec![Some(NaturalWith::Sharp)],
                ..Given::default()
            },
        );
        s.given.insert(
            ns[1],
            Given {
                grace: Some(GraceGiven {
                    steal_following: Some(30),
                    make_time: Some(Q::new(1, 2)),
                }),
                grace_cue: true,
                hidden_lyrics: vec![1],
                ..Given::default()
            },
        );
        s.given.insert(
            ns[2],
            Given {
                rest_at: Some(('B', 4)),
                ..Given::default()
            },
        );
        let m = measure(&s, 0);
        for want in [
            "<note id=\"a1\" dynamics=\"90\" end-dynamics=\"70.5\"><pitch><step>C</step><octave>4</octave></pitch>",
            "<instrument id=\"P1-I2\"/><voice>3</voice>",
            "<accidental>natural-sharp</accidental><stem>none</stem><notations>",
            "<articulations><staccato placement=\"above\"/><breath-mark>tick</breath-mark></articulations>",
            "<technical><fingering placement=\"below\">2</fingering></technical>",
            "<grace slash=\"yes\" steal-time-following=\"30\" make-time=\"1\"/>",
            "<type size=\"grace-cue\">eighth</type>",
            "<lyric number=\"1\" print-object=\"no\">",
            "<rest><display-step>B</display-step><display-octave>4</display-octave></rest>",
        ] {
            assert!(m.contains(want), "{want}\n{m}");
        }
        // (the first note's beams are the file's: none)
        assert!(!m.contains("<beam number=\"1\">begin</beam>"), "{m}");
    }

    #[test]
    fn a_measures_hints_are_written() {
        let mut s = parsed("bar 1\nV: c4/2\nbar 2\nV: d4/2\n");
        s.bars[0].ending = Some("1".into());
        s.bars[0].right = Some("repeat-end");
        let plain = measure(&s, 0);
        assert!(plain.contains("<ending number=\"1\" type=\"start\">1.</ending>"));
        s.parts[0].measures[0].given = Some(Box::new(MeasureGiven {
            number: Some("1a".into()),
            implicit: Some(true),
            hidden: vec![(Sign::Key, None), (Sign::Time, None), (Sign::Clef, None)],
            repeat_times: Some(3),
            ending_text: Some("1.-3.".into()),
            ending_hidden: true,
            ending_hook: Some(false),
            staves: vec![(1, StaffDrawn::Size(75.0))],
            ..MeasureGiven::default()
        }));
        let m = measure(&s, 0);
        for want in [
            "<measure number=\"1a\" implicit=\"yes\">",
            "<key print-object=\"no\"><fifths>0</fifths>",
            "<time print-object=\"no\"><beats>2</beats>",
            "<clef print-object=\"no\"><sign>G</sign>",
            "<staff-details><staff-size>75</staff-size></staff-details>",
            "<ending number=\"1\" type=\"start\" print-object=\"no\">1.-3.</ending>",
            "<ending number=\"1\" type=\"discontinue\" print-object=\"no\"/><repeat direction=\"backward\" times=\"3\"/>",
        ] {
            assert!(m.contains(want), "{want}\n{m}");
        }
    }

    #[test]
    fn a_directions_hints_are_written() {
        let mut s = parsed("bar 1\nV: c4/2\n");
        let marks = [
            DirKind::Pedal("start"),
            DirKind::Wedge("crescendo", 1),
            DirKind::Tempo(
                "Allegro".into(),
                Some(Bpm {
                    base: 4,
                    dotted: false,
                    per: 120.0,
                    quarters: 120.0,
                    shown: true,
                    mark: Default::default(),
                }),
            ),
        ];
        let mut ids = Vec::new();
        for kind in marks {
            let id = s.new_mark_id();
            ids.push(id);
            let d = DirEv {
                kind,
                at: Q::ZERO,
                id,
            };
            s.parts[0].measures[0]
                .voices
                .get_mut(&(1, 1))
                .unwrap()
                .insert(0, Item::Dir(d));
        }
        let given = [
            MarkGiven {
                pedal: Some(PedalDrawn {
                    line: true,
                    sign: Some(false),
                }),
                voice: Some("2".into()),
                ..MarkGiven::default()
            },
            MarkGiven {
                niente: true,
                side: Some(Side::Above),
                ..MarkGiven::default()
            },
            MarkGiven {
                sound_tempo: Some(100.0),
                ..MarkGiven::default()
            },
        ];
        for (id, g) in ids.into_iter().zip(given) {
            s.given_marks.insert(id, g);
        }
        let m = measure(&s, 0);
        for want in [
            "<pedal type=\"start\" line=\"yes\" sign=\"no\"/></direction-type><voice>2</voice><sound damper-pedal=\"yes\"/>",
            "<direction placement=\"above\"><direction-type><wedge type=\"crescendo\" niente=\"yes\"/>",
            "<sound tempo=\"100\"/>",
        ] {
            assert!(m.contains(want), "{want}\n{m}");
        }
    }

    #[test]
    fn a_ties_curve_is_written_at_both_ends() {
        let mut s = parsed("bar 1\nV: c4/2~\nbar 2\nV: c4/2\n");
        let (id, _) = s.spans.with_ids().next().unwrap();
        s.given_spans.insert(
            id,
            SpanGiven {
                orientation: Some(Side::Below),
                ..SpanGiven::default()
            },
        );
        assert!(measure(&s, 0).contains("<tied type=\"start\" orientation=\"under\"/>"));
        assert!(measure(&s, 1).contains("<tied type=\"stop\" orientation=\"under\"/>"));
    }
}
