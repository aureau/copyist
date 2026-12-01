//! A round trip against the shape MuseScore writes: a small synthetic MusicXML file in
//! MuseScore's layout (positions, stems, beams, widths) and the fmn that says the same music.
//! Both are reduced to the facts that carry meaning, and the facts must agree. Layout is
//! ignored, durations are compared as shares of a quarter (the files' divisions differ), and
//! slurs are compared as pairs of notes (their numbers may differ).

use std::collections::BTreeMap;

/// The byte range of the first opening tag named `name` at or after `from`.
fn find_tag(s: &str, name: &str, from: usize) -> Option<(usize, usize)> {
    let pat = format!("<{name}");
    let mut at = from;
    while let Some(i) = s[at..].find(&pat) {
        let start = at + i;
        if s[start + pat.len()..].starts_with(['>', ' ', '/']) {
            let end = start + s[start..].find('>')? + 1;
            return Some((start, end));
        }
        at = start + pat.len();
    }
    None
}

/// The value of attribute `name` in an opening tag.
fn attr(tag: &str, name: &str) -> Option<String> {
    let pat = format!(" {name}=\"");
    let from = tag.find(&pat)? + pat.len();
    Some(tag[from..from + tag[from..].find('"')?].to_owned())
}

/// The text of the first element `name`.
fn text(s: &str, name: &str) -> Option<String> {
    let (_, end) = find_tag(s, name, 0)?;
    if s[..end].ends_with("/>") {
        return None;
    }
    let close = s[end..].find(&format!("</{name}>"))?;
    Some(s[end..end + close].trim().to_owned())
}

/// The first opening tag named `name`, as written.
fn tag<'a>(s: &'a str, name: &str) -> Option<&'a str> {
    find_tag(s, name, 0).map(|(a, b)| &s[a..b])
}

/// Every `<note>` element, in document order.
fn note_elements(x: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(i) = x[from..].find("<note") {
        let at = from + i;
        if x[at + 5..].starts_with(['>', ' ']) {
            let end = at + x[at..].find("</note>").expect("an unclosed note") + 7;
            out.push(&x[at..end]);
            from = end;
        } else {
            from = at + 5;
        }
    }
    out
}

fn gcd(a: i64, b: i64) -> i64 {
    if b == 0 {
        a.abs().max(1)
    } else {
        gcd(b, a % b)
    }
}

/// An attribute and a tag's name: the child's tag, its `type`, its `number`.
type Child = (String, Option<String>, Option<String>);

#[derive(Debug, PartialEq, Eq)]
struct NoteFact {
    cue: bool,
    /// "rest", "measure-rest", or the pitch as step, alter, octave
    what: String,
    /// the length as a share of a quarter, in lowest terms
    quarters: (i64, i64),
    kind: Option<String>,
    /// the notehead's text and its `filled`
    head: Option<(String, Option<String>)>,
    /// the accidental's text, its `bracket` and its `parentheses`
    accidental: Option<(String, Option<String>, Option<String>)>,
    fermata: Option<String>,
    ornaments: Vec<Child>,
    slurs: Vec<String>,
}

#[derive(Debug, PartialEq, Eq)]
struct Facts {
    notes: Vec<NoteFact>,
    /// (the note a slur starts on, the note it stops on), by the notes' places in the file
    slur_pairs: Vec<(usize, usize)>,
    /// each pedal mark's `type`
    pedals: Vec<String>,
}

fn ornaments(note: &str) -> Vec<Child> {
    let Some((_, start)) = find_tag(note, "ornaments", 0) else {
        return Vec::new();
    };
    let body = &note[start..start + note[start..].find("</ornaments>").unwrap_or(0)];
    let mut out = Vec::new();
    let mut at = 0;
    while let Some(i) = body[at..].find('<') {
        let from = at + i;
        let end = from + body[from..].find('>').expect("an unclosed tag") + 1;
        let t = &body[from..end];
        at = end;
        if t.starts_with("</") {
            continue;
        }
        let name = t[1..]
            .split(|c: char| c.is_whitespace() || c == '/' || c == '>')
            .next()
            .unwrap();
        out.push((name.to_owned(), attr(t, "type"), attr(t, "number")));
    }
    out
}

/// A note's slur marks in order, as (type, number).
fn slur_marks(note: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut from = 0;
    while let Some((a, b)) = find_tag(note, "slur", from) {
        let t = &note[a..b];
        out.push((
            attr(t, "type").expect("a slur with no type"),
            attr(t, "number").unwrap_or_else(|| "1".to_owned()),
        ));
        from = b;
    }
    out
}

fn facts(x: &str) -> Facts {
    let divisions: i64 = text(x, "divisions")
        .expect("no divisions")
        .parse()
        .expect("divisions is not a number");
    let mut notes = Vec::new();
    let mut slur_pairs = Vec::new();
    let mut open: BTreeMap<String, usize> = BTreeMap::new();
    for (i, n) in note_elements(x).into_iter().enumerate() {
        let what = if let Some(t) = tag(n, "rest") {
            if attr(t, "measure").as_deref() == Some("yes") {
                "measure-rest".to_owned()
            } else {
                "rest".to_owned()
            }
        } else {
            format!(
                "{}{}{}",
                text(n, "step").expect("a note with no step"),
                text(n, "alter").unwrap_or_default(),
                text(n, "octave").expect("a note with no octave"),
            )
        };
        let duration: i64 = text(n, "duration")
            .expect("a note with no duration")
            .parse()
            .expect("a duration that is not a number");
        let g = gcd(duration, divisions);
        let head = tag(n, "notehead").map(|t| (text(n, "notehead").unwrap(), attr(t, "filled")));
        let accidental = tag(n, "accidental").map(|t| {
            (
                text(n, "accidental").unwrap(),
                attr(t, "bracket"),
                attr(t, "parentheses"),
            )
        });
        let marks = slur_marks(n);
        for (kind, number) in &marks {
            if kind == "start" {
                assert!(
                    open.insert(number.clone(), i).is_none(),
                    "slur {number} reopened"
                );
            } else {
                let from = open
                    .remove(number)
                    .expect("a slur stopped that never began");
                slur_pairs.push((from, i));
            }
        }
        notes.push(NoteFact {
            cue: tag(n, "cue").is_some(),
            what,
            quarters: (duration / g, divisions / g),
            kind: text(n, "type"),
            head,
            accidental,
            fermata: tag(n, "fermata").and_then(|t| attr(t, "type")),
            ornaments: ornaments(n),
            slurs: marks.into_iter().map(|(k, _)| k).collect(),
        });
    }
    assert!(open.is_empty(), "a slur never stopped");
    slur_pairs.sort();
    let mut pedals = Vec::new();
    let mut from = 0;
    while let Some((a, b)) = find_tag(x, "pedal", from) {
        pedals.push(attr(&x[a..b], "type").expect("a pedal with no type"));
        from = b;
    }
    Facts {
        notes,
        slur_pairs,
        pedals,
    }
}

/// Where two lists of facts differ, one line each.
fn diff<T: std::fmt::Debug + PartialEq>(what: &str, fixture: &[T], compiled: &[T]) -> Vec<String> {
    let mut out = Vec::new();
    if fixture.len() != compiled.len() {
        out.push(format!(
            "{what}: the fixture has {}, the compiler wrote {}",
            fixture.len(),
            compiled.len()
        ));
    }
    for (i, (a, b)) in fixture.iter().zip(compiled).enumerate() {
        if a != b {
            out.push(format!(
                "{what} {i}:\n  MuseScore shape: {a:?}\n  compiler wrote:  {b:?}"
            ));
        }
    }
    out
}

#[test]
fn the_compiler_writes_what_musescore_writes() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/shapes");
    let fmn = std::fs::read_to_string(format!("{dir}/musescore.fmn")).unwrap();
    let fixture = std::fs::read_to_string(format!("{dir}/musescore.musicxml")).unwrap();

    let compiled = fm_transcribe::compile(&fmn).unwrap_or_else(|e| panic!("{e:#}"));
    assert!(compiled.warnings.is_empty(), "{:?}", compiled.warnings);

    let (want, got) = (facts(&fixture), facts(&compiled.musicxml));
    let mut problems = diff("note", &want.notes, &got.notes);
    problems.extend(diff("slur", &want.slur_pairs, &got.slur_pairs));
    problems.extend(diff("pedal", &want.pedals, &got.pedals));
    assert!(
        problems.is_empty(),
        "the compiled score differs from MuseScore's shape:\n{}",
        problems.join("\n")
    );
    // the file does hold what it was written to hold
    assert!(want.notes.iter().any(|n| n.cue));
    assert_eq!(want.pedals, ["start", "discontinue", "resume", "stop"]);
    assert_eq!(want.slur_pairs.len(), 2);
}
