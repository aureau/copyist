//! A measure as a set of musical facts (`docs/design/score-model.md`, section 4, "The check
//! that makes writing a measure anew safe"): what two writings of a measure must agree on to
//! be the same music.
//!
//! The judge of the reader is `fmngaps/barfacts.py`, which shares no code with it; these are
//! its facts, fact for fact, so that [`super::splice::check_measure`] (in the app) and the test
//! bed (in Python) mean the same by "the same music". A fact leaves out what the splice keeps or
//! the writer decides for itself: positions, stems, beams, voice numbers, `<sound>`, placement;
//! a hidden rest and a `<forward>` are both nothing.
//!
//! Read directly over `roxmltree` from a measure's text, sharing nothing with the reader.
//!
//! Where barfacts would stop on a malformed element (a `<tuplet>` with no `type`, a
//! `<duration>` that is not a number, an `<accidental>` with no text, ...), [`of_measure`]
//! says so: the measure's facts cannot be taken.

use crate::Q;
use std::fmt;

/// One field of a fact: a word, a place or length in quarters, or nothing (where barfacts has
/// Python's `None`: a `<key>` with no `<fifths>`, a `<repeat>` with no `direction`).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Field {
    Word(String),
    /// In quarters, exactly, as (numerator, denominator) in lowest terms.
    Quarters(i64, i64),
    Nothing,
}

impl fmt::Display for Field {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Field::Word(w) => write!(f, "{w}"),
            Field::Quarters(n, 1) => write!(f, "{n}"),
            Field::Quarters(n, d) => write!(f, "{n}/{d}"),
            Field::Nothing => write!(f, "None"),
        }
    }
}

/// A musical fact of a measure: barfacts' tuple (`("note", staff, onset, pitch, length, value,
/// ...marks sorted)`, `("dir", staff, onset, what)`, `("barline", ...)`, ...). Ordered, so a
/// measure's facts compare as a multiset by sorting.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Fact(pub Vec<Field>);

impl fmt::Display for Fact {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (i, x) in self.0.iter().enumerate() {
            if i > 0 {
                f.write_str(" ")?;
            }
            write!(f, "{x}")?;
        }
        Ok(())
    }
}

/// What a measure inherits that its facts are read by.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FactsIn {
    /// The divisions of a quarter note in force where the measure starts.
    pub divisions: i64,
    /// Whether it is its part's first measure: barfacts says no key, time or clef there (they
    /// are the score's, not a change).
    pub first: bool,
}

/// `-q`.
fn minus(q: Q) -> Q {
    Q::new(-q.n(), q.d())
}

fn word(s: impl Into<String>) -> Field {
    Field::Word(s.into())
}

fn quarters(q: Q) -> Field {
    Field::Quarters(q.n(), q.d())
}

/// Python's `str(x)` of a text that may be missing (`None`).
fn or_none(s: Option<String>) -> String {
    s.unwrap_or_else(|| "None".into())
}

type Node<'a, 'i> = roxmltree::Node<'a, 'i>;

/// The first child element so named.
fn child<'a, 'i>(n: Node<'a, 'i>, name: &str) -> Option<Node<'a, 'i>> {
    n.children()
        .find(|c| c.is_element() && c.tag_name().name() == name)
}

fn children<'a, 'i>(n: Node<'a, 'i>, name: &'a str) -> impl Iterator<Item = Node<'a, 'i>> + 'a {
    n.children()
        .filter(move |c| c.is_element() && c.tag_name().name() == name)
}

fn elements<'a, 'i>(n: Node<'a, 'i>) -> impl Iterator<Item = Node<'a, 'i>> {
    n.children().filter(|c| c.is_element())
}

/// ElementTree's `.text`: the text before the first child, `None` where there is none.
fn text(n: Node) -> Option<String> {
    let mut out = String::new();
    let mut any = false;
    for c in n.children() {
        if c.is_element() {
            break;
        }
        if c.is_text() {
            any = true;
            out.push_str(c.text().unwrap_or(""));
        }
    }
    any.then_some(out)
}

/// ElementTree's `findtext(name)`: the first such child's text ("" where it has none), `None`
/// where there is no such child.
fn find_text(n: Node, name: &str) -> Option<String> {
    child(n, name).map(|c| text(c).unwrap_or_default())
}

/// Python's `int(s)`.
fn int(s: &str, what: &str) -> Result<i64, String> {
    s.trim()
        .replace('_', "")
        .parse()
        .map_err(|_| format!("{what} {s:?} is not a whole number"))
}

/// A length in divisions: a whole number as [`int`] takes one, or a decimal (MusicXML's
/// divisions are decimals: `7.5`), exactly, as Python's `Fraction` takes it.
fn divs(s: &str, what: &str) -> Result<Q, String> {
    if let Ok(i) = int(s, what) {
        return Ok(Q::new(i, 1));
    }
    let bad = || format!("{what} {s:?} is not a whole number");
    let t = s.trim().replace('_', "");
    let t = t.strip_prefix('+').unwrap_or(&t);
    let (w, f) = t.split_once('.').ok_or_else(bad)?;
    let digits = |x: &str| x.bytes().all(|b| b.is_ascii_digit());
    if !digits(w) || !digits(f) || (w.is_empty() && f.is_empty()) || f.len() > 9 || w.len() > 9 {
        return Err(bad());
    }
    let n: i64 = format!("{w}{f}").parse().map_err(|_| bad())?;
    Ok(Q::new(n, 10i64.pow(f.len() as u32)))
}

/// The longest a measure's times may run, either way, in quarters, and the finest they may be
/// (their denominator): past either, its facts are not taken (an error, as where its bytes
/// cannot be read). No score comes near; within them the exact arithmetic stays in range.
const LONGEST: i64 = 1 << 12;
const FINEST: i64 = 1 << 24;

/// `q`, a time or a length in quarters, where it is within [`LONGEST`] and [`FINEST`].
fn kept(q: Q) -> Result<Q, String> {
    if q.d() > FINEST || q.n().unsigned_abs() > LONGEST.unsigned_abs() * q.d().unsigned_abs() {
        return Err(format!("a time past what the facts take ({q})"));
    }
    Ok(q)
}

/// A length `d` in divisions `div`, in quarters ([`kept`]); divisions of at least 1.
fn in_quarters(d: Q, div: i64) -> Result<Q, String> {
    if !(1..=super::xml::limits::DIVISIONS).contains(&div) {
        return Err(format!("divisions of {div}"));
    }
    kept(d * Q::new(1, div))
}

fn tag<'a>(n: Node<'a, '_>) -> &'a str {
    n.tag_name().name()
}

/// The written value of a note in quarters: its `<type>`, dots and `<time-modification>`.
fn written_value(el: Node) -> Option<Q> {
    let base = match find_text(el, "type")?.trim() {
        "maxima" => Q::new(32, 1),
        "long" => Q::new(16, 1),
        "breve" => Q::new(8, 1),
        "whole" => Q::new(4, 1),
        "half" => Q::new(2, 1),
        "quarter" => Q::new(1, 1),
        "eighth" => Q::new(1, 2),
        "16th" => Q::new(1, 4),
        "32nd" => Q::new(1, 8),
        "64th" => Q::new(1, 16),
        "128th" => Q::new(1, 32),
        "256th" => Q::new(1, 64),
        "512th" => Q::new(1, 128),
        "1024th" => Q::new(1, 256),
        _ => return None,
    };
    let dots = children(el, "dot").count() as u32;
    if dots > super::xml::limits::DOTS {
        return None;
    }
    let mut v = base;
    let mut add = base;
    for _ in 0..dots {
        add = add * Q::new(1, 2);
        v = v + add;
    }
    if let Some(tm) = child(el, "time-modification") {
        let ratio = |t: String| {
            (t.trim().parse::<i64>().ok()).filter(|x| (1..=super::xml::limits::TUPLET).contains(x))
        };
        let a = find_text(tm, "actual-notes").and_then(ratio);
        let n = find_text(tm, "normal-notes").and_then(ratio);
        if let (Some(a), Some(n)) = (a, n) {
            if a > 0 {
                v = v * Q::new(n, a);
            }
        }
    }
    Some(v)
}

/// The facts of one part's measure (`measure_xml`, from `<measure` to `</measure>`), read in
/// the divisions in force where it starts, with the divisions in force after it.
///
/// `local_time`: the measure is in a bar where parts or staves are in times of different
/// lengths at once, or all in times of another length than the score's (`docs/local-time-
/// signatures.md`, "Decided"). A rest's `<duration>` is then left out and the rest compared by
/// its written value (its `<type>`, dots and tuplet ratio, which also move the voice on: the
/// onsets after a stretched rest are the written ones, until the next `<backup>`), and a whole
/// bar's rest is a `barrest` whatever its duration.
///
/// `scale`: in such a bar, a part in a time of its own of length `l` where the score's is `g`,
/// which MuseScore writes by the score's bar (its notes at their values, the rest by `g`): `l/g`,
/// as the reader reads it (`musicxml::foreign`). A `<backup>` then goes back its duration times
/// `l/g` from where the voice is, a `<forward>` goes on its duration times `l/g`, and a rest with
/// no type or a whole bar's rest moves its voice by its duration times `l/g`. Only for the file's
/// bytes: a measure written anew is in its own time.
pub fn of_measure(
    measure_xml: &str,
    cx: &FactsIn,
    local_time: bool,
    scale: Option<Q>,
) -> Result<(Vec<Fact>, i64), String> {
    // (wrapped, so a prefix the measure uses and the score's root declares is known)
    let wrapped = format!(
        "<facts xmlns:xlink=\"http://www.w3.org/1999/xlink\">{}</facts>",
        measure_xml.trim_start_matches('\u{feff}')
    );
    let doc = super::xml::parse(&wrapped)?;
    let m = elements(doc.root_element())
        .find(|c| tag(*c) == "measure")
        .ok_or("no <measure>")?;
    let mut div = cx.divisions;
    let mut t = Q::ZERO;
    // (local time: how far the written values of the stretched rests have moved the voice
    // from where the file's durations put it, since the last <backup>)
    let mut drift = Q::ZERO;
    let mut onset = Q::ZERO;
    let mut out: Vec<Fact> = Vec::new();
    // (barfacts says nothing of the first measure's key, time and clefs: they are the
    // score's, not a change)
    let here = !cx.first;
    let of = in_quarters;
    for el in elements(m) {
        let at = t + drift;
        match tag(el) {
            "attributes" => {
                if let Some(d) = find_text(el, "divisions") {
                    div = int(&d, "divisions")?;
                }
                for k in children(el, "key") {
                    let key = find_text(k, "fifths");
                    if here {
                        out.push(Fact(vec![
                            word("key"),
                            quarters(at),
                            key.map_or(Field::Nothing, word),
                        ]));
                    }
                }
                for k in children(el, "time") {
                    let mut time = format!(
                        "{}/{}",
                        or_none(find_text(k, "beats")),
                        or_none(find_text(k, "beat-type"))
                    );
                    if let Some(s) = k.attribute("symbol").filter(|s| !s.is_empty()) {
                        time.push(' ');
                        time.push_str(s);
                    }
                    if here {
                        out.push(Fact(vec![word("time"), quarters(at), word(time)]));
                    }
                }
                for c in children(el, "clef") {
                    let v = format!(
                        "{}{}{}",
                        or_none(find_text(c, "sign")),
                        or_none(find_text(c, "line")),
                        find_text(c, "clef-octave-change").unwrap_or_default()
                    );
                    if here {
                        out.push(Fact(vec![
                            word("clef"),
                            word(c.attribute("number").unwrap_or("1")),
                            quarters(at),
                            word(v),
                        ]));
                    }
                }
            }
            "backup" => {
                let d = find_text(el, "duration").ok_or("a <backup> with no <duration>")?;
                let d = of(divs(&d, "duration")?, div)?;
                // (by the score's bar: back from where the voice is)
                t = kept(match scale {
                    Some(k) => t + drift + minus(d * k),
                    None => t + minus(d),
                })?;
                drift = Q::ZERO;
            }
            "forward" => {
                let d = find_text(el, "duration").ok_or("a <forward> with no <duration>")?;
                let d = of(divs(&d, "duration")?, div)?;
                t = kept(t + scale.map_or(d, |k| d * k))?;
            }
            "note" => note(
                el,
                div,
                (&mut t, &mut drift, &mut onset),
                (local_time, scale),
                &mut out,
            )?,
            "direction" => {
                let st = find_text(el, "staff")
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| "1".into());
                for dt in children(el, "direction-type") {
                    for c in elements(dt) {
                        let what = match tag(c) {
                            "dynamics" => {
                                for x in elements(c) {
                                    let w = if tag(x) == "other-dynamics" {
                                        format!("words:{}", text(x).unwrap_or_default())
                                    } else {
                                        tag(x).to_owned()
                                    };
                                    out.push(Fact(vec![
                                        word("dir"),
                                        word(st.clone()),
                                        quarters(at),
                                        word(format!("dynamic {w}")),
                                    ]));
                                }
                                continue;
                            }
                            "wedge" => format!(
                                "wedge {}",
                                c.attribute("type").ok_or("a <wedge> with no type")?
                            ),
                            "words" => {
                                let w = text(c).unwrap_or_default();
                                format!(
                                    "words:{}",
                                    w.split_whitespace().collect::<Vec<_>>().join(" ")
                                )
                            }
                            "pedal" => format!(
                                "pedal {}",
                                c.attribute("type").ok_or("a <pedal> with no type")?
                            ),
                            "octave-shift" => format!(
                                "ottava {} {}",
                                c.attribute("type").unwrap_or("None"),
                                c.attribute("size").unwrap_or("8")
                            ),
                            "metronome" => format!(
                                "metronome {}{}={}",
                                or_none(find_text(c, "beat-unit")),
                                ".".repeat(children(c, "beat-unit-dot").count()),
                                or_none(find_text(c, "per-minute"))
                            ),
                            "dashes" => format!(
                                "dashes {}",
                                c.attribute("type").ok_or("a <dashes> with no type")?
                            ),
                            other => format!("{other} {}", text(c).unwrap_or_default().trim()),
                        };
                        out.push(Fact(vec![
                            word("dir"),
                            word(st.clone()),
                            quarters(at),
                            word(what),
                        ]));
                    }
                }
            }
            "barline" => {
                let (r, e) = (child(el, "repeat"), child(el, "ending"));
                let style = find_text(el, "bar-style").filter(|s| !s.is_empty());
                if style.is_some() || r.is_some() || e.is_some() {
                    let direction = match r {
                        Some(r) => r.attribute("direction").map_or(Field::Nothing, word),
                        None => word(""),
                    };
                    let ending = match e {
                        Some(e) => format!(
                            "{} {}",
                            e.attribute("number").ok_or("an <ending> with no number")?,
                            e.attribute("type").ok_or("an <ending> with no type")?
                        ),
                        None => String::new(),
                    };
                    out.push(Fact(vec![
                        word("barline"),
                        word(el.attribute("location").unwrap_or("right")),
                        word(style.unwrap_or_default()),
                        direction,
                        word(ending),
                    ]));
                }
            }
            "harmony" => {
                let step = child(el, "root").and_then(|r| find_text(r, "root-step"));
                out.push(Fact(vec![
                    word("harmony"),
                    quarters(at),
                    word(step.unwrap_or_default()),
                    word(find_text(el, "kind").unwrap_or_default()),
                ]));
            }
            _ => {}
        }
    }
    Ok((out, div))
}

/// A measure's `<measure>` element, wrapped so a prefix the score's root declares is known.
fn with_measure<T>(
    measure_xml: &str,
    f: impl FnOnce(Node) -> Result<T, String>,
) -> Result<T, String> {
    let wrapped = format!(
        "<facts xmlns:xlink=\"http://www.w3.org/1999/xlink\">{}</facts>",
        measure_xml.trim_start_matches('\u{feff}')
    );
    let doc = super::xml::parse(&wrapped)?;
    let m = elements(doc.root_element())
        .find(|c| tag(*c) == "measure")
        .ok_or("no <measure>")?;
    f(m)
}

/// An element's `<duration>` in quarters in `div`, where it is a number.
fn duration_of(n: Node, div: i64) -> Option<Q> {
    let d = divs(&find_text(n, "duration")?, "duration").ok()?;
    in_quarters(d, div).ok()
}

/// What one part's measure says of its bar's length as the file writes it, as the reader
/// takes it (`musicxml::foreign`): each `<backup>`'s length, each whole bar's rest's duration,
/// and the length of each voice (by staff) that holds a rest whose duration is not its value.
/// Read in the divisions in force where it starts.
pub fn said_lengths(measure_xml: &str, divisions: i64) -> Result<Vec<Q>, String> {
    with_measure(measure_xml, |m| {
        let mut div = divisions;
        let mut said = Vec::new();
        let mut voices: Vec<((String, String), Q, bool)> = Vec::new();
        for el in elements(m) {
            match tag(el) {
                "attributes" => {
                    if let Some(d) = find_text(el, "divisions") {
                        div = int(&d, "divisions")?;
                    }
                }
                "backup" => said.extend(duration_of(el, div)),
                "note" if child(el, "chord").is_none() && child(el, "grace").is_none() => {
                    let d = duration_of(el, div).unwrap_or(Q::ZERO);
                    let key = (
                        find_text(el, "staff").unwrap_or_else(|| "1".into()),
                        find_text(el, "voice").unwrap_or_default(),
                    );
                    let i = match voices.iter().position(|v| v.0 == key) {
                        Some(i) => i,
                        None => {
                            voices.push((key, Q::ZERO, false));
                            voices.len() - 1
                        }
                    };
                    voices[i].1 = kept(voices[i].1 + d)?;
                    let Some(r) = child(el, "rest") else { continue };
                    if r.attribute("measure") == Some("yes") {
                        said.push(d);
                    } else if let Some(w) = written_value(el) {
                        voices[i].2 |= w != d;
                    }
                }
                _ => {}
            }
        }
        said.extend(voices.iter().filter(|v| v.2).map(|v| v.1));
        Ok(said)
    })
}

/// Whether a part's measure in a time of its own of length `own` keeps its notes at their
/// values, as the reader asks before it reads the measure by the score's bar: every typed note
/// that is not a rest nor a grace note lasts its value, and no voice's values overfill `own`.
/// Read in the divisions in force where it starts.
pub fn keeps_values(measure_xml: &str, divisions: i64, own: Q) -> Result<bool, String> {
    with_measure(measure_xml, |m| {
        let mut div = divisions;
        let mut sums: Vec<(Option<String>, Q)> = Vec::new();
        for el in elements(m) {
            match tag(el) {
                "attributes" => {
                    if let Some(d) = find_text(el, "divisions") {
                        div = int(&d, "divisions")?;
                    }
                }
                "note" => {
                    let (Some(want), Some(d), None, None) = (
                        written_value(el),
                        duration_of(el, div),
                        child(el, "grace"),
                        child(el, "rest"),
                    ) else {
                        continue;
                    };
                    let voice = find_text(el, "voice");
                    let i = match sums.iter().position(|v| v.0 == voice) {
                        Some(i) => i,
                        None => {
                            sums.push((voice, Q::ZERO));
                            sums.len() - 1
                        }
                    };
                    if child(el, "chord").is_none() {
                        sums[i].1 = kept(sums[i].1 + want)?;
                    }
                    if d != want || !sums[i].1.le(own) {
                        return Ok(false);
                    }
                }
                _ => {}
            }
        }
        Ok(true)
    })
}

/// A `<note>`'s fact, and the voice moved on past it.
fn note(
    el: Node,
    div: i64,
    (t, drift, onset): (&mut Q, &mut Q, &mut Q),
    (local_time, scale): (bool, Option<Q>),
    out: &mut Vec<Fact>,
) -> Result<(), String> {
    let chord = child(el, "chord").is_some();
    let grace = child(el, "grace");
    if !chord {
        *onset = *t + *drift;
    }
    let rest = child(el, "rest");
    let d = find_text(el, "duration").filter(|d| !d.is_empty());
    let dur = match (&d, grace) {
        (Some(d), None) => in_quarters(divs(d, "duration")?, div)?,
        _ => Q::ZERO,
    };
    let hidden_rest = el.attribute("print-object") == Some("no") && rest.is_some();
    let bar_rest = rest.is_some_and(|r| r.attribute("measure") == Some("yes"));
    // (local time: a rest moves the voice by its written value, not its duration)
    let stretched = local_time && rest.is_some() && !bar_rest && grace.is_none() && !chord;
    match (written_value(el), scale) {
        (Some(v), _) if stretched => *drift = kept(*drift + v + minus(dur))?,
        // (by the score's bar: a whole bar's rest, or a rest with no type)
        (None, Some(k)) if local_time && rest.is_some() && grace.is_none() && !chord => {
            *drift = kept(*drift + dur * k + minus(dur))?;
        }
        (_, Some(k)) if bar_rest && grace.is_none() && !chord => {
            *drift = kept(*drift + dur * k + minus(dur))?;
        }
        _ => {}
    }
    let advance = dur;
    if !hidden_rest {
        let name = match child(el, "pitch") {
            None if bar_rest => "barrest".to_owned(),
            None => "rest".to_owned(),
            Some(p) => {
                let step = find_text(p, "step").ok_or("a <pitch> with no <step>")?;
                let octave = find_text(p, "octave").ok_or("a <pitch> with no <octave>")?;
                let alter = match find_text(p, "alter").as_deref() {
                    Some("-2") => "bb",
                    Some("-1") => "b",
                    Some("1") => "#",
                    Some("2") => "x",
                    _ => "",
                };
                format!("{step}{alter}{octave}")
            }
        };
        let staff = find_text(el, "staff")
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "1".into());
        let value = format!(
            "{}{}",
            find_text(el, "type").unwrap_or_default(),
            ".".repeat(children(el, "dot").count())
        );
        let length = if local_time && rest.is_some() {
            word("-")
        } else {
            quarters(dur)
        };
        let mut head = vec![
            word("note"),
            word(staff),
            quarters(*onset),
            word(name),
            length,
            word(value),
        ];
        let mut f: Vec<String> = Vec::new();
        if let Some(g) = grace {
            let mut s = "grace".to_owned();
            if g.attribute("slash") == Some("yes") {
                s.push('/');
            }
            if g.attribute("steal-time-previous")
                .is_some_and(|v| !v.is_empty())
            {
                s.push_str(" after");
            }
            f.push(s);
        }
        let mut ties: Vec<&str> = Vec::new();
        for x in children(el, "tie") {
            ties.push(x.attribute("type").ok_or("a <tie> with no type")?);
        }
        ties.sort_unstable();
        ties.dedup();
        if !ties.is_empty() {
            f.push(format!("tie:{}", ties.join("+")));
        }
        for n in children(el, "notations") {
            for c in elements(n) {
                match tag(c) {
                    "slur" if matches!(c.attribute("type"), Some("start" | "stop")) => {
                        f.push(format!("slur-{}", c.attribute("type").unwrap_or("")));
                    }
                    "articulations" | "ornaments" | "technical" => {
                        for a in elements(c) {
                            let name = tag(a);
                            if name == "fingering" || name == "tremolo" {
                                let x = text(a).unwrap_or_default();
                                f.push(format!("{name}:{}", x.trim()));
                            } else {
                                f.push(name.to_owned());
                            }
                        }
                    }
                    "fermata" => f.push(format!(
                        "fermata {}",
                        c.attribute("type").unwrap_or("upright")
                    )),
                    "arpeggiate" => f.push("arpeggiate".into()),
                    "tuplet" => f.push(format!(
                        "tuplet-{}",
                        c.attribute("type").ok_or("a <tuplet> with no type")?
                    )),
                    "tied" => {}
                    other => f.push(other.to_owned()),
                }
            }
        }
        if let Some(tm) = child(el, "time-modification") {
            f.push(format!(
                "{}:{}",
                or_none(find_text(tm, "actual-notes")),
                or_none(find_text(tm, "normal-notes"))
            ));
        }
        if let Some(acc) = child(el, "accidental") {
            let a = text(acc).ok_or("an <accidental> with no text")?;
            let par = if acc.attribute("parentheses") == Some("yes") {
                "()"
            } else {
                ""
            };
            f.push(format!("acc:{a}{par}"));
        }
        let sized =
            child(el, "type").is_some_and(|t| t.attribute("size").is_some_and(|s| !s.is_empty()));
        if child(el, "cue").is_some() || sized {
            f.push("small".into());
        }
        for ly in children(el, "lyric") {
            let words: Vec<String> = children(ly, "text")
                .map(|x| text(x).unwrap_or_default())
                .collect();
            let extend = if child(ly, "extend").is_some() {
                "_"
            } else {
                ""
            };
            f.push(format!(
                "lyric{}:{}:{}{extend}",
                ly.attribute("number").unwrap_or("1"),
                find_text(ly, "syllabic").unwrap_or_default(),
                words.join("\u{203F}")
            ));
        }
        f.sort();
        head.extend(f.into_iter().map(word));
        out.push(Fact(head));
    }
    if !chord && grace.is_none() {
        *t = kept(*t + advance)?;
    }
    Ok(())
}

/// Whether two measures' facts are the same multiset: `None` where they are, else the first
/// fact (in their order) only one side has, in words.
pub fn difference(a: &[Fact], b: &[Fact]) -> Option<String> {
    let (mut a, mut b) = (a.to_vec(), b.to_vec());
    a.sort();
    b.sort();
    let (mut i, mut j) = (0, 0);
    while i < a.len() || j < b.len() {
        match (a.get(i), b.get(j)) {
            (Some(x), Some(y)) if x == y => {
                i += 1;
                j += 1;
            }
            (Some(x), Some(y)) if x < y => return Some(format!("only the first has {x}")),
            (Some(_), Some(y)) => return Some(format!("only the second has {y}")),
            (Some(x), None) => return Some(format!("only the first has {x}")),
            (None, Some(y)) => return Some(format!("only the second has {y}")),
            (None, None) => break,
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts(x: &str, divisions: i64) -> Vec<String> {
        let cx = FactsIn {
            divisions,
            first: false,
        };
        let (fs, _) = of_measure(x, &cx, false, None).unwrap();
        fs.iter().map(ToString::to_string).collect()
    }

    #[test]
    fn a_note_a_chord_a_hidden_rest_and_a_forward() {
        let x = r#"<measure number="2">
  <note default-x="12"><pitch><step>C</step><alter>1</alter><octave>5</octave></pitch><duration>2</duration><voice>1</voice><type>quarter</type><stem>up</stem><notations><slur type="start" number="1" placement="above"/><articulations><staccato placement="below"/></articulations></notations><lyric number="1"><syllabic>begin</syllabic><text>Hal</text></lyric></note>
  <note><chord/><pitch><step>E</step><octave>5</octave></pitch><duration>2</duration><voice>1</voice><type>quarter</type></note>
  <note print-object="no"><rest/><duration>1</duration><voice>1</voice><type>eighth</type></note>
  <forward><duration>1</duration></forward>
  <direction placement="above"><direction-type><dynamics><mf/></dynamics></direction-type><offset>3</offset><staff>1</staff><sound dynamics="80"/></direction>
  <note><rest/><duration>2</duration><voice>2</voice><type>quarter</type></note>
  <backup><duration>8</duration></backup>
  <barline location="right"><bar-style>light-heavy</bar-style></barline>
</measure>"#;
        assert_eq!(
            facts(x, 2),
            vec![
                "note 1 0 C#5 1 quarter lyric1:begin:Hal slur-start staccato",
                "note 1 0 E5 1 quarter",
                "dir 1 2 dynamic mf",
                "note 1 2 rest 1 quarter",
                "barline right light-heavy  ",
            ]
        );
    }

    #[test]
    fn the_same_music_written_otherwise_has_the_same_facts() {
        let a = r#"<measure number="1"><note><pitch><step>D</step><octave>4</octave></pitch><duration>1</duration><voice>1</voice><type>eighth</type><beam number="1">begin</beam></note><note><pitch><step>E</step><octave>4</octave></pitch><duration>1</duration><voice>1</voice><type>eighth</type><beam number="1">end</beam></note></measure>"#;
        let b = r#"<measure number="1" width="200"><attributes><divisions>4</divisions></attributes><note default-x="3" id="x"><pitch><step>D</step><octave>4</octave></pitch><duration>2</duration><voice>5</voice><type>eighth</type><stem>down</stem></note><note><pitch><step>E</step><octave>4</octave></pitch><duration>2</duration><voice>5</voice><type>eighth</type></note></measure>"#;
        let cx = FactsIn {
            divisions: 2,
            first: false,
        };
        let (fa, da) = of_measure(a, &cx, false, None).unwrap();
        let (fb, db) = of_measure(b, &cx, false, None).unwrap();
        assert_eq!(difference(&fa, &fb), None);
        assert_eq!((da, db), (2, 4));
        let c = a.replace("<step>E</step>", "<step>F</step>");
        let (fc, _) = of_measure(&c, &cx, false, None).unwrap();
        assert_eq!(
            difference(&fa, &fc).unwrap(),
            "only the first has note 1 1/2 E4 1/2 eighth"
        );
    }

    #[test]
    fn under_a_local_time_a_rest_is_its_written_value() {
        // a quarter rest stretched to a dotted quarter, then a note
        let a = r#"<measure number="2"><note><rest/><duration>3</duration><voice>1</voice><type>quarter</type></note><note><pitch><step>G</step><octave>4</octave></pitch><duration>2</duration><voice>1</voice><type>quarter</type></note><backup><duration>5</duration></backup><note><rest measure="yes"/><duration>5</duration><voice>2</voice></note></measure>"#;
        let b = r#"<measure number="2"><note><rest/><duration>2</duration><voice>1</voice><type>quarter</type></note><note><pitch><step>G</step><octave>4</octave></pitch><duration>2</duration><voice>1</voice><type>quarter</type></note><backup><duration>4</duration></backup><note><rest measure="yes"/><duration>4</duration><voice>2</voice></note></measure>"#;
        let cx = FactsIn {
            divisions: 2,
            first: false,
        };
        let f = |x: &str, local| of_measure(x, &cx, local, None).unwrap().0;
        assert!(difference(&f(a, false), &f(b, false)).is_some());
        assert_eq!(difference(&f(a, true), &f(b, true)), None);
    }

    #[test]
    fn by_the_scores_bar_a_backup_goes_back_from_where_the_voice_is() {
        // a part in 6/8 under the score's 2/4 (divisions 2): its notes at their values, its
        // backup by the score's bar (two quarters for three), a rest with no type by it too
        let x = r#"<measure number="3"><note><pitch><step>G</step><octave>4</octave></pitch><duration>6</duration><voice>1</voice><type>half</type><dot/></note><backup><duration>4</duration></backup><note><pitch><step>A</step><octave>4</octave></pitch><duration>2</duration><voice>2</voice><type>quarter</type></note><note><rest/><duration>2</duration><voice>2</voice></note><note><pitch><step>C</step><octave>4</octave></pitch><duration>2</duration><voice>2</voice><type>quarter</type></note><backup><duration>2</duration></backup><forward><duration>2</duration></forward><note><pitch><step>E</step><octave>4</octave></pitch><duration>1</duration><voice>3</voice><type>eighth</type></note></measure>"#;
        let cx = FactsIn {
            divisions: 2,
            first: false,
        };
        let onsets = |scale| -> Vec<String> {
            let (fs, _) = of_measure(x, &cx, true, scale).unwrap();
            fs.iter()
                .filter(|f| f.0[3] != word("G4"))
                .map(|f| format!("{} {}", f.0[3], f.0[2]))
                .collect()
        };
        assert_eq!(
            onsets(Some(Q::new(3, 2))),
            vec!["A4 0", "rest 1", "C4 5/2", "E4 7/2"]
        );
        assert_eq!(onsets(None), vec!["A4 1", "rest 2", "C4 3", "E4 4"]);
    }

    #[test]
    fn the_readers_questions_of_a_measure_in_a_time_of_its_own() {
        let x = r#"<measure number="3"><attributes><divisions>4</divisions></attributes><note><pitch><step>G</step><octave>4</octave></pitch><duration>12</duration><voice>1</voice><type>half</type><dot/></note><backup><duration>8</duration></backup><note><rest measure="yes"/><duration>8</duration><voice>2</voice></note><note><rest/><duration>3</duration><voice>1</voice><staff>2</staff><type>quarter</type></note></measure>"#;
        let (two, three) = (Q::new(2, 1), Q::new(3, 1));
        assert_eq!(said_lengths(x, 2).unwrap(), vec![two, two, Q::new(3, 4)]);
        assert_eq!(keeps_values(x, 2, three), Ok(true));
        assert_eq!(keeps_values(x, 2, two), Ok(false));
        let stretched = x.replace("<duration>12</duration>", "<duration>8</duration>");
        assert_eq!(keeps_values(&stretched, 2, three), Ok(false));
    }

    #[test]
    fn what_barfacts_cannot_read_is_said() {
        let x = r#"<measure><note><pitch><step>C</step><octave>4</octave></pitch><duration>x</duration></note></measure>"#;
        let cx = FactsIn {
            divisions: 1,
            first: false,
        };
        assert!(of_measure(x, &cx, false, None).is_err());
    }

    #[test]
    fn lengths_past_what_a_measure_holds_are_said_not_overflowed() {
        // (lengths past 4096 quarters, or finer than 1/2^24 of one, are not carried on: the
        // rational's i64 overflowed on what fuzzing made of such numbers)
        let note = |d: &str| {
            format!("<note><pitch><step>C</step><octave>4</octave></pitch><duration>{d}</duration><voice>1</voice><type>whole</type></note>")
        };
        let cx = FactsIn {
            divisions: 1,
            first: false,
        };
        let x = format!(
            "<measure>{}{}</measure>",
            note("2147483647"),
            note("2147483647")
        );
        assert!(of_measure(&x, &cx, false, None).is_err());
        let x = format!("<measure><attributes><divisions>1048575</divisions></attributes>{}<attributes><divisions>1048573</divisions></attributes>{}</measure>", note("1"), note("1"));
        assert!(of_measure(&x, &cx, false, None).is_err());
        // (a note of nine dots has no written value: no fact of one)
        let x = format!(
            "<measure>{}</measure>",
            note("4").replace(
                "<type>",
                "<dot/><dot/><dot/><dot/><dot/><dot/><dot/><dot/><dot/><type>"
            )
        );
        assert!(of_measure(&x, &cx, false, None).is_ok());
    }
}
