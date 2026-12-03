//! The lenient reading: any partwise MusicXML into the same typed data as [`super::read`], with
//! nothing passed over unseen.
//!
//! Every element, attribute and non-blank text of the file is on one of four lists: *known*
//! (taken into a typed field), *given* (a drawing or playback choice for something known, taken
//! into a typed optional field too), *layout* (positions and appearance, passed over: the list
//! is [`super::layout`]), or a *gap*: anything else, recorded on the measure it is in (or the
//! header's list) as a [`Gap`], never an error. An element is read by its children's names, in
//! any order; an unknown child, an unknown attribute or a value out of its set is a gap, and
//! the rest of its parent is still read. An unknown element of a measure is an item
//! [`What::Unknown`]. Only where an item's core cannot be read (a note with no usable pitch or
//! duration, a backup with no duration) is its gap `fatal`.
//!
//! It fails only where the text is not XML or its root is not `<score-partwise>`, and it does
//! not panic on any input.

use super::layout::{is_layout_attribute, is_layout_element};
use super::limits;
use super::*;
use crate::Q;
use roxmltree::Node;

// the values of MusicXML's open or larger sets, where the compiler's own are smaller

const ACCIDENTAL_VALUES: &[&str] = &[
    "sharp",
    "natural",
    "flat",
    "double-sharp",
    "sharp-sharp",
    "flat-flat",
    "natural-sharp",
    "natural-flat",
    "quarter-flat",
    "quarter-sharp",
    "three-quarters-flat",
    "three-quarters-sharp",
    "sharp-down",
    "sharp-up",
    "natural-down",
    "natural-up",
    "flat-down",
    "flat-up",
    "double-sharp-down",
    "double-sharp-up",
    "flat-flat-down",
    "flat-flat-up",
    "arrow-down",
    "arrow-up",
    "triple-sharp",
    "triple-flat",
    "slash-quarter-sharp",
    "slash-sharp",
    "slash-flat",
    "double-slash-flat",
    "sharp-1",
    "sharp-2",
    "sharp-3",
    "sharp-5",
    "flat-1",
    "flat-2",
    "flat-3",
    "flat-4",
    "sori",
    "koron",
    "other",
];
const FIGURE_VALUES: &[&str] = &[
    "sharp",
    "flat",
    "natural",
    "double-sharp",
    "flat-flat",
    "sharp-sharp",
    "natural-sharp",
    "natural-flat",
    "quarter-flat",
    "quarter-sharp",
    "three-quarters-flat",
    "three-quarters-sharp",
    "cross",
    "backslash",
    "slash",
    "plus",
    "back-slash",
];
const ARTICULATION_NAMES: &[&str] = &[
    "accent",
    "strong-accent",
    "staccato",
    "tenuto",
    "detached-legato",
    "staccatissimo",
    "spiccato",
    "scoop",
    "plop",
    "doit",
    "falloff",
    "breath-mark",
    "caesura",
    "stress",
    "unstress",
    "soft-accent",
    "other-articulation",
];
const ORNAMENT_NAMES: &[&str] = &[
    "trill-mark",
    "turn",
    "delayed-turn",
    "inverted-turn",
    "delayed-inverted-turn",
    "vertical-turn",
    "inverted-vertical-turn",
    "shake",
    "mordent",
    "inverted-mordent",
    "schleifer",
    "haydn",
    "other-ornament",
];
const TECHNICAL_MARKS: &[&str] = &[
    "up-bow",
    "down-bow",
    "open-string",
    "thumb-position",
    "double-tongue",
    "triple-tongue",
    "stopped",
    "snap-pizzicato",
    "heel",
    "toe",
    "fingernails",
    "brass-bend",
    "flip",
    "smear",
    "open",
    "half-muted",
    "golpe",
];
const TECHNICAL_TEXTS: &[&str] = &["pluck", "tap", "handbell", "other-technical"];
const LEGATO: &[&str] = &["hammer-on", "pull-off"];
const TIE: &[&str] = &["start", "stop", "continue", "let-ring"];
const START_STOP_SINGLE: &[&str] = &["start", "stop", "single"];
const UP_DOWN: &[&str] = &["up", "down"];
const TOP_BOTTOM: &[&str] = &["top", "bottom"];
const OVER_UNDER: &[&str] = &["over", "under"];
const SHOW_TUPLET: &[&str] = &["actual", "both", "none"];
const LINE_SHAPE: &[&str] = &["straight", "curved"];
const LINE_END: &[&str] = &["up", "down", "both", "arrow", "none"];
const FAN: &[&str] = &["accel", "rit", "none"];
const WINGED: &[&str] = &[
    "none",
    "straight",
    "curved",
    "double-straight",
    "double-curved",
];
const PART_SYMBOL: &[&str] = &["none", "brace", "line", "bracket", "square"];
const SEPARATOR: &[&str] = &["none", "horizontal", "diagonal", "vertical", "adjacent"];
const STAFF_TYPE: &[&str] = &["ossia", "editorial", "cue", "alternate", "regular"];
const SHOW_FRETS: &[&str] = &["numbers", "letters"];
const CANCEL_LOCATION: &[&str] = &["left", "right", "before-barline"];
const ON_OFF: &[&str] = &["on", "off"];
const SWING_TYPE: &[&str] = &["16th", "eighth"];
const HARMONY_TYPE: &[&str] = &["explicit", "implied", "alternate"];
const ARRANGEMENT: &[&str] = &["horizontal", "vertical", "diagonal"];
const XML: &str = "http://www.w3.org/XML/1998/namespace";
const XLINK: &str = "http://www.w3.org/1999/xlink";

/// Where the gaps of what is being read go, and the measure item it is in.
struct Cx {
    gaps: Vec<Gap>,
    item: Option<usize>,
}

impl Cx {
    fn new() -> Cx {
        Cx {
            gaps: Vec::new(),
            item: None,
        }
    }

    fn gap(&mut self, n: Node, what: String) {
        self.push(n, what, false);
    }

    fn fatal(&mut self, n: Node, what: String) {
        self.push(n, what, true);
    }

    fn push(&mut self, n: Node, what: String, fatal: bool) {
        self.gaps.push(Gap {
            what,
            path: path_of(n),
            item: self.item,
            fatal,
        });
    }

    /// No `<name>` in `n`, where one is needed.
    fn missing(&mut self, n: Node, name: &str) {
        self.gap(n, format!("no <{name}>"));
    }

    /// No attribute `name` on `n`, where one is needed.
    fn missing_attr(&mut self, n: Node, name: &str) {
        self.gap(n, format!("no attribute {name}"));
    }
}

/// An element's path, as [`Unread::path`] has it: its place among its namesakes where it has
/// any, and always in a part and in a measure.
fn path_of(n: Node) -> String {
    let mut segs: Vec<String> = Vec::new();
    let mut n = n;
    while let Some(parent) = n.parent_element() {
        let name = n.tag_name().name();
        let pname = parent.tag_name().name();
        let root = parent.parent_element().is_none();
        let same = |k: &Node| k.is_element() && k.tag_name().name() == name;
        let all = parent.children().filter(same).count();
        if all > 1 || pname == "part" || pname == "measure" || (root && name == "part") {
            let k = parent
                .children()
                .take_while(|k| *k != n)
                .filter(same)
                .count()
                + 1;
            segs.push(format!("{name}[{k}]"));
        } else {
            segs.push(name.to_owned());
        }
        n = parent;
    }
    segs.reverse();
    segs.join("/")
}

/// Each attribute of `n` to `f` by its name (`xml:lang`, `{ns}name`); one `f` does not take
/// (returns false for) is passed over when it is on the layout list, and is a gap otherwise.
fn attrs(cx: &mut Cx, n: Node, mut f: impl FnMut(&mut Cx, &str, &str) -> bool) {
    for a in n.attributes() {
        let qualified;
        let name = match a.namespace() {
            None => a.name(),
            Some(XML) => {
                qualified = format!("xml:{}", a.name());
                qualified.as_str()
            }
            Some(ns) => {
                qualified = format!("{{{ns}}}{}", a.name());
                qualified.as_str()
            }
        };
        if !f(cx, name, a.value()) && !is_layout_attribute(n.tag_name().name(), name) {
            cx.gap(n, format!("attribute {name} of {}", n.tag_name().name()));
        }
    }
}

/// `n` takes no attributes (but those on the layout list).
fn no_attrs(cx: &mut Cx, n: Node) {
    attrs(cx, n, |_, _, _| false);
}

/// Each child element of `n` to `f`; one `f` does not take is passed over when it is on the
/// layout list, and is a gap otherwise. Non-blank text among them is a gap.
fn kids<'a, 'i>(cx: &mut Cx, n: Node<'a, 'i>, mut f: impl FnMut(&mut Cx, Node<'a, 'i>) -> bool) {
    for k in n.children() {
        if k.is_element() {
            if !f(cx, k) {
                other(cx, n, k);
            }
        } else if k.is_text() {
            stray(cx, n, k.text().unwrap_or(""));
        }
    }
}

/// A child no field takes: passed over when on the layout list, a gap otherwise.
fn other(cx: &mut Cx, parent: Node, k: Node) {
    if !is_layout_element(parent.tag_name().name(), k.tag_name().name()) {
        cx.gap(k, format!("element {}", k.tag_name().name()));
    }
}

fn stray(cx: &mut Cx, n: Node, text: &str) {
    let t = text.trim();
    if !t.is_empty() {
        cx.gap(n, format!("text {t:?}"));
    }
}

/// `n`'s own text, its child elements (none expected) gaps.
fn text_of(cx: &mut Cx, n: Node) -> String {
    let mut out = String::new();
    for k in n.children() {
        if k.is_element() {
            other(cx, n, k);
        } else if k.is_text() {
            out.push_str(k.text().unwrap_or(""));
        }
    }
    out
}

/// An element of nothing but its text: its attributes (none expected) gaps.
fn leaf(cx: &mut Cx, n: Node) -> String {
    no_attrs(cx, n);
    text_of(cx, n)
}

/// An empty element: anything in it a gap.
fn empty(cx: &mut Cx, n: Node) {
    kids(cx, n, |_, _| false);
}

fn word(cx: &mut Cx, n: Node, of: &str, v: &str, set: &[&'static str]) -> Option<&'static str> {
    let w = set.iter().find(|s| **s == v).copied();
    if w.is_none() {
        cx.gap(n, format!("value {v:?} of {of}"));
    }
    w
}

fn yes(cx: &mut Cx, n: Node, of: &str, v: &str) -> Option<bool> {
    word(cx, n, of, v, YES_NO).map(|w| w == "yes")
}

/// A whole number as written, or as a decimal with no fraction (`4.0`).
fn whole(v: &str) -> Option<i64> {
    let v = v.trim();
    if let Ok(i) = v.parse::<i64>() {
        return Some(i);
    }
    let f = v.parse::<f64>().ok()?;
    (f.is_finite() && f.fract() == 0.0 && f.abs() < 1e15).then_some(f as i64)
}

fn int<T: TryFrom<i64>>(cx: &mut Cx, n: Node, of: &str, v: &str) -> Option<T> {
    let i = whole(v).and_then(|i| T::try_from(i).ok());
    if i.is_none() {
        cx.gap(n, format!("value {v:?} of {of}"));
    }
    i
}

/// A whole number in `lo..=hi`: one outside is a gap, as a value out of its set is. The
/// bounds are wider than any score's and keep the arithmetic made with the value in range
/// (see [`super::limits`]).
fn int_in<T: TryFrom<i64>>(cx: &mut Cx, n: Node, of: &str, v: &str, lo: i64, hi: i64) -> Option<T> {
    let i = whole(v)
        .filter(|i| (lo..=hi).contains(i))
        .and_then(|i| T::try_from(i).ok());
    if i.is_none() {
        cx.gap(n, format!("value {v:?} of {of}"));
    }
    i
}

/// A leaf whose text is a whole number in `lo..=hi` ([`int_in`]).
fn int_leaf_in<T: TryFrom<i64>>(cx: &mut Cx, n: Node, lo: i64, hi: i64) -> Option<T> {
    let t = leaf(cx, n);
    int_in(cx, n, n.tag_name().name(), &t, lo, hi)
}

/// A length in divisions as written (MusicXML's `positive-divisions`, a decimal): a whole
/// number as [`whole`] takes one, or a decimal of at most six places, read exactly (`7.5` is
/// fifteen halves).
pub(crate) fn divs(v: &str) -> Option<Q> {
    if let Some(i) = whole(v) {
        return Some(Q::new(i, 1));
    }
    let v = v.trim();
    let v = v.strip_prefix('+').unwrap_or(v);
    let (whole_part, frac) = v.split_once('.')?;
    let digits = |s: &str| s.bytes().all(|b| b.is_ascii_digit());
    if !digits(whole_part)
        || !digits(frac)
        || frac.is_empty()
        || frac.len() > 6
        || whole_part.len() > 12
    {
        return None;
    }
    let n: i64 = format!("{whole_part}{frac}").parse().ok()?;
    Some(Q::new(n, 10i64.pow(frac.len() as u32)))
}

/// A leaf whose text is a length in divisions ([`divs`]), not below 0 and not above
/// [`limits::DURATION`].
fn divs_leaf(cx: &mut Cx, n: Node) -> Option<Q> {
    let t = leaf(cx, n);
    let d = divs(&t).filter(|d| !d.lt(Q::ZERO) && d.le(Q::new(limits::DURATION, 1)));
    if d.is_none() {
        cx.gap(n, format!("value {t:?} of {}", n.tag_name().name()));
    }
    d
}

/// A leaf whose text is a whole number.
fn int_leaf<T: TryFrom<i64>>(cx: &mut Cx, n: Node) -> Option<T> {
    let t = leaf(cx, n);
    int(cx, n, n.tag_name().name(), &t)
}

/// A leaf whose text is a word of a set.
fn word_leaf(cx: &mut Cx, n: Node, set: &[&'static str]) -> Option<&'static str> {
    let t = leaf(cx, n);
    word(cx, n, n.tag_name().name(), t.trim(), set)
}

fn step_of(v: &str) -> Option<char> {
    match v.trim().as_bytes() {
        [c @ b'A'..=b'G'] => Some(*c as char),
        _ => None,
    }
}

/// Read any partwise MusicXML text: every element, attribute and text of it into a field, onto
/// the layout list, or into a [`Gap`]. It fails only where the text is not XML or its root is
/// not `<score-partwise>`.
pub fn read_lenient(text: &str) -> Result<XScore, Unread> {
    let doc = super::parse(text).map_err(|e| Unread {
        part: None,
        bar: None,
        path: String::new(),
        what: format!("not XML: {e}"),
    })?;
    let root = doc.root_element();
    if root.tag_name().name() != "score-partwise" {
        return Err(Unread {
            part: None,
            bar: None,
            path: root.tag_name().name().to_owned(),
            what: format!("element {}", root.tag_name().name()),
        });
    }
    let mut cx = Cx::new();
    let mut header = Header::default();
    let mut parts = Vec::new();
    attrs(&mut cx, root, |_, k, v| {
        match k {
            "version" => header.version = Some(v.to_owned()),
            _ => return false,
        }
        true
    });
    let mut part_list = false;
    kids(&mut cx, root, |cx, k| {
        match k.tag_name().name() {
            "work" => work(cx, k, &mut header),
            "movement-number" => header.movement_number = Some(leaf(cx, k)),
            "movement-title" => header.movement_title = Some(leaf(cx, k)),
            "identification" => header.identification = Some(identification(cx, k)),
            "credit" => header.credits.push(credit(cx, k)),
            "part-list" => {
                part_list = true;
                header.part_list = score_parts(cx, k);
            }
            "part" => parts.push(part(cx, k)),
            "defaults" => header.foreign.push("defaults".to_owned()),
            _ => return false,
        }
        true
    });
    if !part_list {
        cx.missing(root, "part-list");
    }
    header.gaps = cx.gaps;
    Ok(XScore { header, parts })
}

fn work(cx: &mut Cx, n: Node, h: &mut Header) {
    no_attrs(cx, n);
    kids(cx, n, |cx, k| {
        match k.tag_name().name() {
            "work-title" => h.work_title = Some(leaf(cx, k)),
            "work-number" => h.work_number = Some(leaf(cx, k)),
            _ => return false,
        }
        true
    });
}

fn identification(cx: &mut Cx, n: Node) -> Identification {
    let mut id = Identification::default();
    no_attrs(cx, n);
    kids(cx, n, |cx, k| {
        match k.tag_name().name() {
            "creator" => {
                let mut kind = None;
                attrs(cx, k, |_, a, v| {
                    match a {
                        "type" => kind = Some(v.to_owned()),
                        _ => return false,
                    }
                    true
                });
                id.creators.push(Creator {
                    kind,
                    text: text_of(cx, k),
                });
            }
            "rights" => {
                no_attrs(cx, k);
                id.rights.push(text_of(cx, k));
            }
            "encoding" => id.encoding = Some(encoding(cx, k)),
            "source" => id.source = Some(leaf(cx, k)),
            "relation" => {
                no_attrs(cx, k);
                id.relations.push(text_of(cx, k));
            }
            "miscellaneous" => {
                no_attrs(cx, k);
                kids(cx, k, |cx, f| {
                    if f.tag_name().name() != "miscellaneous-field" {
                        return false;
                    }
                    let mut name = String::new();
                    attrs(cx, f, |_, a, v| {
                        match a {
                            "name" => name = v.to_owned(),
                            _ => return false,
                        }
                        true
                    });
                    id.miscellaneous.push((name, text_of(cx, f)));
                    true
                });
            }
            _ => return false,
        }
        true
    });
    id
}

fn encoding(cx: &mut Cx, n: Node) -> Encoding {
    let mut e = Encoding::default();
    no_attrs(cx, n);
    kids(cx, n, |cx, k| {
        match k.tag_name().name() {
            "software" => e.software.push(leaf(cx, k)),
            "encoding-date" => e.date.push(leaf(cx, k)),
            "encoder" => {
                no_attrs(cx, k);
                e.encoder.push(text_of(cx, k));
            }
            "encoding-description" => e.descriptions.push(leaf(cx, k)),
            "supports" => {
                let (mut element, mut kind, mut attribute, mut value) = (None, None, None, None);
                attrs(cx, k, |cx, a, v| {
                    match a {
                        "element" => element = Some(v.to_owned()),
                        "type" => kind = yes(cx, k, a, v),
                        "attribute" => attribute = Some(v.to_owned()),
                        "value" => value = Some(v.to_owned()),
                        _ => return false,
                    }
                    true
                });
                empty(cx, k);
                match (element, kind) {
                    (Some(element), Some(yes)) => e.supports.push(Supports {
                        element,
                        yes,
                        attribute,
                        value,
                    }),
                    _ => cx.missing_attr(k, "element"),
                }
            }
            _ => return false,
        }
        true
    });
    e
}

fn credit(cx: &mut Cx, n: Node) -> Credit {
    let mut c = Credit::default();
    attrs(cx, n, |cx, a, v| {
        match a {
            "page" => c.page = int(cx, n, a, v),
            _ => return false,
        }
        true
    });
    kids(cx, n, |cx, k| {
        match k.tag_name().name() {
            "credit-type" => c.types.push(leaf(cx, k)),
            "credit-words" => {
                let mut w = CreditWords::default();
                attrs(cx, k, |_, a, v| {
                    match a {
                        "justify" => w.justify = Some(v.to_owned()),
                        "valign" => w.valign = Some(v.to_owned()),
                        "font-size" => w.font_size = Some(v.to_owned()),
                        _ => return false,
                    }
                    true
                });
                w.text = text_of(cx, k);
                c.words.push(w);
            }
            _ => return false,
        }
        true
    });
    c
}

fn score_parts(cx: &mut Cx, n: Node) -> Vec<ScorePart> {
    let mut out = Vec::new();
    no_attrs(cx, n);
    kids(cx, n, |cx, k| {
        if k.tag_name().name() != "score-part" {
            return false;
        }
        out.push(score_part(cx, k));
        true
    });
    out
}

fn score_part(cx: &mut Cx, n: Node) -> ScorePart {
    let mut sp = ScorePart::default();
    let mut id = None;
    attrs(cx, n, |_, a, v| {
        match a {
            "id" => id = Some(v.to_owned()),
            _ => return false,
        }
        true
    });
    match id {
        Some(id) => sp.id = id,
        None => cx.missing_attr(n, "id"),
    }
    kids(cx, n, |cx, k| {
        match k.tag_name().name() {
            "part-name" => {
                no_attrs(cx, k);
                sp.name = text_of(cx, k);
            }
            "part-abbreviation" => {
                no_attrs(cx, k);
                sp.abbreviation = Some(text_of(cx, k));
            }
            "score-instrument" => sp.instruments.push(score_instrument(cx, k)),
            "midi-device" => sp.midi_devices.push(midi_device(cx, k)),
            "midi-instrument" => sp.midi.push(midi_instrument(cx, k)),
            _ => return false,
        }
        true
    });
    sp
}

fn score_instrument(cx: &mut Cx, n: Node) -> ScoreInstrument {
    let mut si = ScoreInstrument::default();
    attrs(cx, n, |_, a, v| {
        match a {
            "id" => si.id = v.to_owned(),
            _ => return false,
        }
        true
    });
    kids(cx, n, |cx, k| {
        match k.tag_name().name() {
            "instrument-name" => si.name = leaf(cx, k),
            "instrument-abbreviation" => si.abbreviation = Some(leaf(cx, k)),
            "instrument-sound" => si.sound = Some(leaf(cx, k)),
            "solo" => {
                no_attrs(cx, k);
                empty(cx, k);
                si.solo = true;
            }
            "ensemble" => si.ensemble = Some(leaf(cx, k)),
            "virtual-instrument" => si.virtual_instrument = Some(virtual_instrument(cx, k)),
            _ => return false,
        }
        true
    });
    si
}

fn virtual_instrument(cx: &mut Cx, n: Node) -> (Option<String>, Option<String>) {
    let (mut library, mut name) = (None, None);
    no_attrs(cx, n);
    kids(cx, n, |cx, k| {
        match k.tag_name().name() {
            "virtual-library" => library = Some(leaf(cx, k)),
            "virtual-name" => name = Some(leaf(cx, k)),
            _ => return false,
        }
        true
    });
    (library, name)
}

fn midi_device(cx: &mut Cx, n: Node) -> MidiDevice {
    let mut d = MidiDevice::default();
    attrs(cx, n, |_, a, v| {
        match a {
            "id" => d.id = Some(v.to_owned()),
            "port" => d.port = Some(v.to_owned()),
            _ => return false,
        }
        true
    });
    d.text = text_of(cx, n);
    d
}

fn midi_instrument(cx: &mut Cx, n: Node) -> MidiInstrument {
    let mut m = MidiInstrument::default();
    attrs(cx, n, |_, a, v| {
        match a {
            "id" => m.id = v.to_owned(),
            _ => return false,
        }
        true
    });
    kids(cx, n, |cx, k| {
        match k.tag_name().name() {
            "midi-channel" => m.channel = int_leaf_in(cx, k, 1, 16),
            "midi-name" => m.name = Some(leaf(cx, k)),
            "midi-bank" => m.bank = Some(leaf(cx, k)),
            "midi-program" => m.program = int_leaf_in(cx, k, 1, 128),
            "midi-unpitched" => m.unpitched = int_leaf_in(cx, k, 1, 128),
            "volume" => m.volume = Some(leaf(cx, k)),
            "pan" => m.pan = Some(leaf(cx, k)),
            "elevation" => m.elevation = Some(leaf(cx, k)),
            _ => return false,
        }
        true
    });
    m
}

fn part(cx: &mut Cx, n: Node) -> XPart {
    let r = n.range();
    let mut p = XPart {
        id: String::new(),
        range: r.start as u32..r.end as u32,
        measures: Vec::new(),
    };
    let mut id = None;
    attrs(cx, n, |_, a, v| {
        match a {
            "id" => id = Some(v.to_owned()),
            _ => return false,
        }
        true
    });
    match id {
        Some(id) => p.id = id,
        None => cx.missing_attr(n, "id"),
    }
    kids(cx, n, |_, k| {
        if k.tag_name().name() != "measure" {
            return false;
        }
        p.measures.push(measure(k));
        true
    });
    p
}

fn measure(n: Node) -> XMeasure {
    let mut cx = Cx::new();
    let r = n.range();
    let mut m = XMeasure {
        range: r.start as u32..r.end as u32,
        ..XMeasure::default()
    };
    let mut number = None;
    attrs(&mut cx, n, |cx, a, v| {
        match a {
            "number" => number = Some(v.to_owned()),
            "implicit" => m.implicit = yes(cx, n, a, v),
            "text" => m.text = Some(v.to_owned()),
            _ => return false,
        }
        true
    });
    match number {
        Some(v) => m.number = v,
        None => cx.missing_attr(n, "number"),
    }
    for k in n.children() {
        if k.is_text() {
            cx.item = None;
            stray(&mut cx, n, k.text().unwrap_or(""));
            continue;
        }
        if !k.is_element() {
            continue;
        }
        cx.item = Some(m.items.len());
        let name = k.tag_name().name();
        let what = match name {
            "note" => note(&mut cx, k),
            "backup" => backup(&mut cx, k),
            "forward" => forward(&mut cx, k),
            "direction" => Some(What::Direction(Box::new(direction(&mut cx, k)))),
            "attributes" => Some(What::Attributes(Box::new(attributes(&mut cx, k)))),
            "harmony" => harmony(&mut cx, k),
            "figured-bass" => Some(What::FiguredBass(figured_bass(&mut cx, k))),
            "barline" => Some(What::Barline(barline(&mut cx, k))),
            "print" => Some(What::Print(print(&mut cx, k))),
            "sound" => Some(What::Sound(Box::new(sound(&mut cx, k)))),
            "listening" => Some(What::Listening(listening(&mut cx, k))),
            "grouping" => Some(What::Grouping(grouping(&mut cx, k))),
            "link" => Some(What::Link(link(&mut cx, k))),
            "bookmark" => Some(What::Bookmark(bookmark(&mut cx, k))),
            _ => {
                cx.gap(k, format!("element {name}"));
                None
            }
        };
        let r = k.range();
        m.items.push(Item {
            range: r.start as u32..r.end as u32,
            what: what.unwrap_or_else(|| What::Unknown(name.to_owned())),
        });
    }
    m.gaps = cx.gaps;
    m
}

fn backup(cx: &mut Cx, n: Node) -> Option<What> {
    let mut duration = None;
    no_attrs(cx, n);
    kids(cx, n, |cx, k| {
        match k.tag_name().name() {
            "duration" => duration = divs_leaf(cx, k),
            _ => return false,
        }
        true
    });
    if duration.is_none() {
        cx.fatal(n, "no usable <duration>".into());
    }
    duration.map(What::Backup)
}

fn forward(cx: &mut Cx, n: Node) -> Option<What> {
    let (mut duration, mut voice, mut staff) = (None, None, None);
    no_attrs(cx, n);
    kids(cx, n, |cx, k| {
        match k.tag_name().name() {
            "duration" => duration = divs_leaf(cx, k),
            "voice" => voice = Some(leaf(cx, k)),
            "staff" => staff = int_leaf_in(cx, k, 1, limits::STAVES),
            _ => return false,
        }
        true
    });
    let Some(duration) = duration else {
        cx.fatal(n, "no usable <duration>".into());
        return None;
    };
    Some(What::Forward(Forward {
        duration,
        voice,
        staff,
    }))
}

fn print(cx: &mut Cx, n: Node) -> Print {
    let mut p = Print::default();
    attrs(cx, n, |cx, a, v| {
        match a {
            "new-page" => p.new_page = yes(cx, n, a, v),
            "new-system" => p.new_system = yes(cx, n, a, v),
            _ => return false,
        }
        true
    });
    empty(cx, n);
    p
}

fn barline(cx: &mut Cx, n: Node) -> Barline {
    let mut b = Barline::default();
    attrs(cx, n, |cx, a, v| {
        match a {
            "location" => b.location = word(cx, n, a, v, LOCATION),
            _ => return false,
        }
        true
    });
    kids(cx, n, |cx, k| {
        match k.tag_name().name() {
            "bar-style" => b.style = word_leaf(cx, k, BAR_STYLE),
            "segno" => b.segno = Some(sign(cx, k)),
            "coda" => b.coda = Some(sign(cx, k)),
            "fermata" => {
                let (kind, shape) = fermata(cx, k);
                b.fermatas.push(Fermata { kind, shape });
            }
            "ending" => b.ending = ending(cx, k),
            "repeat" => b.repeat = repeat(cx, k),
            _ => return false,
        }
        true
    });
    b
}

fn sign(cx: &mut Cx, n: Node) -> Sign {
    let mut s = Sign::default();
    attrs(cx, n, |_, a, v| {
        match a {
            "id" => s.id = Some(v.to_owned()),
            "smufl" => s.smufl = Some(v.to_owned()),
            _ => return false,
        }
        true
    });
    empty(cx, n);
    s
}

fn fermata(cx: &mut Cx, n: Node) -> (Option<&'static str>, String) {
    let mut kind = None;
    attrs(cx, n, |cx, a, v| {
        match a {
            "type" => kind = word(cx, n, a, v, FERMATA),
            _ => return false,
        }
        true
    });
    (kind, text_of(cx, n))
}

fn ending(cx: &mut Cx, n: Node) -> Option<Ending> {
    let (mut number, mut kind, mut print_object) = (None, None, None);
    attrs(cx, n, |cx, a, v| {
        match a {
            "number" => number = Some(v.to_owned()),
            "type" => kind = word(cx, n, a, v, ENDING),
            "print-object" => print_object = yes(cx, n, a, v),
            _ => return false,
        }
        true
    });
    let text = text_of(cx, n);
    if number.is_none() {
        cx.missing_attr(n, "number");
    }
    if kind.is_none() && n.attribute("type").is_none() {
        cx.missing_attr(n, "type");
    }
    Some(Ending {
        number: number?,
        kind: kind?,
        text,
        print_object,
    })
}

fn repeat(cx: &mut Cx, n: Node) -> Option<Repeat> {
    let mut r = Repeat::default();
    let mut direction = None;
    attrs(cx, n, |cx, a, v| {
        match a {
            "direction" => direction = word(cx, n, a, v, REPEAT),
            "times" => r.times = int_in(cx, n, a, v, 0, limits::REPEAT_TIMES),
            "winged" => r.winged = word(cx, n, a, v, WINGED),
            "after-jump" => r.after_jump = yes(cx, n, a, v),
            _ => return false,
        }
        true
    });
    empty(cx, n);
    if direction.is_none() && n.attribute("direction").is_none() {
        cx.missing_attr(n, "direction");
    }
    r.direction = direction?;
    Some(r)
}

fn attributes(cx: &mut Cx, n: Node) -> Attributes {
    let mut x = Attributes::default();
    no_attrs(cx, n);
    kids(cx, n, |cx, k| {
        match k.tag_name().name() {
            "divisions" => {
                x.divisions = int_leaf_in(cx, k, 1, limits::DIVISIONS);
                if x.divisions.is_none() {
                    cx.fatal(k, "no usable <divisions>".into());
                }
            }
            "key" => x.keys.extend(key(cx, k)),
            "time" => x.times.extend(time(cx, k)),
            "staves" => x.staves = int_leaf_in(cx, k, 1, limits::STAVES),
            "part-symbol" => x.part_symbol = part_symbol(cx, k),
            "instruments" => x.instruments = int_leaf(cx, k),
            "clef" => x.clefs.extend(clef(cx, k)),
            "staff-details" => x.staff_details.push(staff_details(cx, k)),
            "transpose" => x.transposes.extend(transpose(cx, k)),
            "measure-style" => measure_style(cx, k),
            _ => return false,
        }
        true
    });
    x
}

fn key(cx: &mut Cx, n: Node) -> Option<Key> {
    let mut x = Key::default();
    attrs(cx, n, |cx, a, v| {
        match a {
            "number" => x.number = int(cx, n, a, v),
            "print-object" => x.print_object = yes(cx, n, a, v),
            _ => return false,
        }
        true
    });
    // (`Some(None)`: stated, out of the keys there are)
    let mut fifths = None;
    kids(cx, n, |cx, k| {
        match k.tag_name().name() {
            "cancel" => {
                let mut location = None;
                attrs(cx, k, |cx, a, v| {
                    match a {
                        "location" => location = word(cx, k, a, v, CANCEL_LOCATION),
                        _ => return false,
                    }
                    true
                });
                let t = text_of(cx, k);
                if let Some(f) = int_in(cx, k, "cancel", &t, -7, 7) {
                    x.cancel = Some((f, location));
                }
            }
            "fifths" => fifths = Some(int_leaf_in(cx, k, -7, 7)),
            "mode" => x.mode = Some(leaf(cx, k)),
            _ => return false,
        }
        true
    });
    match fifths {
        Some(Some(f)) => x.fifths = f,
        Some(None) => return None,
        None => {
            cx.missing(n, "fifths");
            return None;
        }
    }
    Some(x)
}

fn time(cx: &mut Cx, n: Node) -> Option<Time> {
    let mut t = Time::default();
    attrs(cx, n, |cx, a, v| {
        match a {
            "number" => t.number = int(cx, n, a, v),
            "symbol" => t.symbol = word(cx, n, a, v, TIME_SYMBOL),
            "separator" => t.separator = word(cx, n, a, v, SEPARATOR),
            "print-object" => t.print_object = yes(cx, n, a, v),
            _ => return false,
        }
        true
    });
    let mut beats: Option<String> = None;
    kids(cx, n, |cx, k| {
        match k.tag_name().name() {
            "beats" => {
                if beats.is_some() {
                    cx.missing(n, "beat-type");
                }
                beats = Some(leaf(cx, k));
            }
            "beat-type" => {
                let bt = leaf(cx, k);
                match beats.take() {
                    Some(b) => t.signatures.push((b, bt)),
                    None => cx.missing(n, "beats"),
                }
            }
            "senza-misura" => {
                no_attrs(cx, k);
                let s = text_of(cx, k);
                stray(cx, k, &s);
                t.senza_misura = true;
            }
            _ => return false,
        }
        true
    });
    if beats.is_some() {
        cx.missing(n, "beat-type");
    }
    if t.signatures.is_empty() && !t.senza_misura {
        cx.missing(n, "beats");
        return None;
    }
    // (a number of beats or a beat's type past any time's: a gap, not a bar of 2^31 beats)
    let numbers = t
        .signatures
        .iter()
        .flat_map(|(b, bt)| b.split('+').chain(bt.split('+')));
    if let Some(v) = numbers
        .filter_map(whole)
        .find(|i| !(0..=limits::TIME_NUMBER).contains(i))
    {
        cx.gap(n, format!("a time of {v} beats or beat type"));
        return None;
    }
    Some(t)
}

fn part_symbol(cx: &mut Cx, n: Node) -> Option<PartSymbol> {
    let mut p = PartSymbol::default();
    attrs(cx, n, |cx, a, v| {
        match a {
            "top-staff" => p.top_staff = int(cx, n, a, v),
            "bottom-staff" => p.bottom_staff = int(cx, n, a, v),
            _ => return false,
        }
        true
    });
    let t = text_of(cx, n);
    p.value = word(cx, n, "part-symbol", t.trim(), PART_SYMBOL)?;
    Some(p)
}

fn clef(cx: &mut Cx, n: Node) -> Option<Clef> {
    let mut c = Clef::default();
    attrs(cx, n, |cx, a, v| {
        match a {
            "number" => c.number = int(cx, n, a, v),
            "after-barline" => c.after_barline = yes(cx, n, a, v),
            "additional" => c.additional = yes(cx, n, a, v),
            "print-object" => c.print_object = yes(cx, n, a, v),
            _ => return false,
        }
        true
    });
    let mut sign = None;
    kids(cx, n, |cx, k| {
        match k.tag_name().name() {
            "sign" => sign = Some(leaf(cx, k)),
            "line" => c.line = int_leaf(cx, k),
            "clef-octave-change" => c.octave_change = int_leaf_in(cx, k, -4, 4),
            _ => return false,
        }
        true
    });
    match sign {
        Some(s) => c.sign = s,
        None => {
            cx.missing(n, "sign");
            return None;
        }
    }
    Some(c)
}

fn staff_details(cx: &mut Cx, n: Node) -> StaffDetails {
    let mut d = StaffDetails::default();
    attrs(cx, n, |cx, a, v| {
        match a {
            "number" => d.number = int(cx, n, a, v),
            "show-frets" => d.show_frets = word(cx, n, a, v, SHOW_FRETS),
            _ => return false,
        }
        true
    });
    kids(cx, n, |cx, k| {
        match k.tag_name().name() {
            "staff-type" => d.staff_type = word_leaf(cx, k, STAFF_TYPE),
            "staff-lines" => d.lines = int_leaf(cx, k),
            "staff-tuning" => d.tunings.extend(tuning(cx, k)),
            "capo" => d.capo = int_leaf(cx, k),
            _ => return false,
        }
        true
    });
    d
}

fn tuning(cx: &mut Cx, n: Node) -> Option<Tuning> {
    let mut t = Tuning::default();
    attrs(cx, n, |cx, a, v| {
        match a {
            "line" => t.line = int(cx, n, a, v),
            _ => return false,
        }
        true
    });
    let (mut step, mut octave) = (None, None);
    kids(cx, n, |cx, k| {
        match k.tag_name().name() {
            "tuning-step" => step = Some(leaf(cx, k)),
            "tuning-alter" => t.alter = int_leaf_in(cx, k, -3, 3),
            "tuning-octave" => octave = int_leaf_in(cx, k, 0, 9),
            _ => return false,
        }
        true
    });
    match (step, octave) {
        (Some(s), Some(o)) => {
            t.step = s;
            t.octave = o;
            Some(t)
        }
        _ => {
            cx.missing(n, "tuning-step");
            None
        }
    }
}

fn transpose(cx: &mut Cx, n: Node) -> Option<Transpose> {
    let mut t = Transpose::default();
    attrs(cx, n, |cx, a, v| {
        match a {
            "number" => t.number = int(cx, n, a, v),
            _ => return false,
        }
        true
    });
    let mut chromatic = None;
    kids(cx, n, |cx, k| {
        match k.tag_name().name() {
            "diatonic" => t.diatonic = int_leaf_in(cx, k, -70, 70),
            "chromatic" => chromatic = int_leaf_in(cx, k, -127, 127),
            "octave-change" => t.octave_change = int_leaf_in(cx, k, -10, 10),
            "double" => {
                attrs(cx, k, |_, _, _| false);
                empty(cx, k);
                t.double = true;
            }
            _ => return false,
        }
        true
    });
    match chromatic {
        Some(c) => t.chromatic = c,
        None => {
            cx.missing(n, "chromatic");
            return None;
        }
    }
    Some(t)
}

/// `<measure-style>`: a multi-measure rest is layout; a slash, beat or measure repeat a gap.
fn measure_style(cx: &mut Cx, n: Node) {
    no_attrs(cx, n);
    kids(cx, n, |_, _| false);
}

fn note(cx: &mut Cx, n: Node) -> Option<What> {
    let mut x = Note::default();
    attrs(cx, n, |cx, a, v| {
        let p = &mut x.playback;
        match a {
            "print-object" => x.print_object = yes(cx, n, a, v),
            "print-dot" => x.print_dot = yes(cx, n, a, v),
            "print-lyric" => x.print_lyric = yes(cx, n, a, v),
            "id" => x.id = Some(v.to_owned()),
            "dynamics" => p.dynamics = Some(v.to_owned()),
            "end-dynamics" => p.end_dynamics = Some(v.to_owned()),
            "attack" => p.attack = Some(v.to_owned()),
            "release" => p.release = Some(v.to_owned()),
            "pizzicato" => p.pizzicato = yes(cx, n, a, v),
            "time-only" => p.time_only = Some(v.to_owned()),
            _ => return false,
        }
        true
    });
    // (whether a pitch, an unpitched or a rest was read, and whether it was usable)
    let mut sounding: Option<Option<Sounding>> = None;
    let mut duration_seen = false;
    kids(cx, n, |cx, k| {
        match k.tag_name().name() {
            "grace" => x.grace = Some(grace(cx, k)),
            "cue" => {
                no_attrs(cx, k);
                empty(cx, k);
                x.cue = true;
            }
            "chord" => {
                no_attrs(cx, k);
                empty(cx, k);
                x.chord = true;
            }
            "pitch" => sounding = Some(pitch(cx, k, &mut x.alter_micro)),
            "unpitched" => sounding = Some(unpitched(cx, k)),
            "rest" => sounding = Some(Some(rest(cx, k))),
            "duration" => {
                duration_seen = true;
                x.duration = divs_leaf(cx, k).filter(|d| !d.lt(Q::ZERO));
            }
            "tie" => {
                let mut kind = None;
                attrs(cx, k, |cx, a, v| {
                    match a {
                        "type" => kind = word(cx, k, a, v, TIE),
                        _ => return false,
                    }
                    true
                });
                empty(cx, k);
                match kind {
                    Some(t) => x.ties.push(t),
                    None if k.attribute("type").is_none() => cx.missing_attr(k, "type"),
                    None => {}
                }
            }
            "instrument" if x.instrument.is_none() => {
                attrs(cx, k, |_, a, v| {
                    match a {
                        "id" => x.instrument = Some(v.to_owned()),
                        _ => return false,
                    }
                    true
                });
                empty(cx, k);
            }
            "voice" => x.voice = Some(leaf(cx, k)),
            "type" => {
                let mut size = None;
                attrs(cx, k, |cx, a, v| {
                    match a {
                        "size" => size = word(cx, k, a, v, SIZE),
                        _ => return false,
                    }
                    true
                });
                let t = text_of(cx, k);
                if let Some(value) = word(cx, k, "type", t.trim(), NOTE_TYPES) {
                    x.kind = Some(NoteType { value, size });
                }
            }
            "dot" => {
                attrs(cx, k, |cx, a, v| {
                    match a {
                        "placement" => {
                            let p = word(cx, k, a, v, PLACEMENT);
                            x.dot_placement = x.dot_placement.or(p);
                        }
                        _ => return false,
                    }
                    true
                });
                empty(cx, k);
                // (the note's length cannot be read with more: their count is kept in bounds)
                if x.dots == limits::DOTS {
                    cx.fatal(k, format!("more than {} dots", limits::DOTS));
                } else {
                    x.dots += 1;
                }
            }
            "accidental" => x.accidental = accidental(cx, k),
            "time-modification" => x.time_modification = time_modification(cx, k),
            "stem" => x.stem = word_leaf(cx, k, STEM),
            "notehead" => x.notehead = Some(notehead(cx, k)),
            "staff" => x.staff = int_leaf_in(cx, k, 1, limits::STAVES),
            "beam" => x.beams.extend(beam(cx, k)),
            "notations" => x.notations.push(notations(cx, k)),
            "lyric" => x.lyrics.push(lyric(cx, k)),
            "play" => x.playback.play = Some(play(cx, k)),
            _ => return false,
        }
        true
    });
    let Some(sounding) = sounding else {
        cx.fatal(n, "no <pitch>, <unpitched> or <rest>".into());
        return None;
    };
    let Some(sounding) = sounding else {
        // (its gap, fatal, is recorded)
        return None;
    };
    x.sound = sounding;
    // (a note written with its value and no duration lasts its value: the reader times it)
    if x.duration.is_none() && x.grace.is_none() && !duration_seen && x.kind.is_some() {
        x.duration_unwritten = true;
    } else if x.duration.is_none() && x.grace.is_none() && !duration_seen {
        // (no length stated at all: a gap, heard as a quarter, which the reader times)
        x.length_unstated = true;
        cx.gap(n, LENGTH_UNSTATED.into());
    } else if x.duration.is_none() && (x.grace.is_none() || duration_seen) {
        cx.fatal(n, "no usable <duration>".into());
    }
    Some(What::Note(Box::new(x)))
}

fn grace(cx: &mut Cx, n: Node) -> Grace {
    let mut g = Grace::default();
    attrs(cx, n, |cx, a, v| {
        match a {
            "slash" => g.slash = yes(cx, n, a, v),
            "steal-time-previous" => g.steal_time_previous = Some(v.to_owned()),
            "steal-time-following" => g.steal_time_following = Some(v.to_owned()),
            "make-time" => g.make_time = Some(v.to_owned()),
            _ => return false,
        }
        true
    });
    empty(cx, n);
    g
}

/// A `<pitch>`: none where it cannot be read (a fatal gap).
fn pitch(cx: &mut Cx, n: Node, micro: &mut Option<f64>) -> Option<Sounding> {
    let (mut step, mut alter, mut octave) = (None, None, None);
    let mut bad = false;
    no_attrs(cx, n);
    kids(cx, n, |cx, k| {
        match k.tag_name().name() {
            "step" => {
                let t = leaf(cx, k);
                step = step_of(&t);
                bad |= step.is_none();
            }
            "alter" => {
                let t = leaf(cx, k);
                alter = whole(&t)
                    .filter(|a| (-limits::ALTER..=limits::ALTER).contains(a))
                    .and_then(|a| i32::try_from(a).ok());
                if alter.is_none() {
                    // a quarter-tone: its nearest semitone, the exact value beside it
                    let f =
                        (t.trim().parse::<f64>().ok()).filter(|f| f.abs() <= limits::ALTER as f64);
                    *micro = f;
                    alter = f.map(|f| f.round() as i32);
                }
                bad |= alter.is_none();
            }
            "octave" => {
                let t = leaf(cx, k);
                octave = whole(&t)
                    .filter(|o| (0..=limits::OCTAVE).contains(o))
                    .and_then(|o| i32::try_from(o).ok());
                bad |= octave.is_none();
            }
            _ => return false,
        }
        true
    });
    match (step, octave, bad) {
        (Some(step), Some(octave), false) => Some(Sounding::Pitch {
            step,
            alter,
            octave,
        }),
        _ => {
            cx.fatal(n, "no usable pitch".into());
            None
        }
    }
}

fn display(cx: &mut Cx, n: Node) -> (Option<char>, Option<i32>, bool) {
    let (mut step, mut octave, mut bad) = (None, None, false);
    kids(cx, n, |cx, k| {
        match k.tag_name().name() {
            "display-step" => {
                let t = leaf(cx, k);
                step = step_of(&t);
                bad |= step.is_none();
            }
            "display-octave" => {
                let t = leaf(cx, k);
                octave = whole(&t)
                    .filter(|o| (0..=limits::OCTAVE).contains(o))
                    .and_then(|o| i32::try_from(o).ok());
                bad |= octave.is_none();
            }
            _ => return false,
        }
        true
    });
    (step, octave, bad)
}

fn unpitched(cx: &mut Cx, n: Node) -> Option<Sounding> {
    no_attrs(cx, n);
    match display(cx, n) {
        (Some(step), Some(octave), false) => Some(Sounding::Unpitched { step, octave }),
        _ => {
            cx.fatal(n, "no usable place on the staff".into());
            None
        }
    }
}

fn rest(cx: &mut Cx, n: Node) -> Sounding {
    let mut measure = None;
    attrs(cx, n, |cx, a, v| {
        match a {
            "measure" => measure = yes(cx, n, a, v),
            _ => return false,
        }
        true
    });
    let display = match display(cx, n) {
        (Some(s), Some(o), false) => Some((s, o)),
        (None, None, false) => None,
        _ => {
            cx.gap(n, "no usable display-step and display-octave".into());
            None
        }
    };
    Sounding::Rest { measure, display }
}

fn accidental(cx: &mut Cx, n: Node) -> Option<Accidental> {
    let mut x = Accidental::default();
    attrs(cx, n, |cx, a, v| {
        match a {
            "parentheses" => x.parentheses = yes(cx, n, a, v),
            "bracket" => x.bracket = yes(cx, n, a, v),
            "cautionary" => x.cautionary = yes(cx, n, a, v),
            "editorial" => x.editorial = yes(cx, n, a, v),
            "smufl" => x.smufl = Some(v.to_owned()),
            _ => return false,
        }
        true
    });
    let t = text_of(cx, n);
    x.value = word(cx, n, "accidental", t.trim(), ACCIDENTAL_VALUES)?;
    Some(x)
}

fn time_modification(cx: &mut Cx, n: Node) -> Option<TimeModification> {
    let mut t = TimeModification::default();
    let (mut actual, mut normal) = (None, None);
    no_attrs(cx, n);
    kids(cx, n, |cx, k| {
        match k.tag_name().name() {
            "actual-notes" => actual = int_leaf_in(cx, k, 1, limits::TUPLET),
            "normal-notes" => normal = int_leaf_in(cx, k, 1, limits::TUPLET),
            "normal-type" => t.normal_type = word_leaf(cx, k, NOTE_TYPES),
            "normal-dot" => {
                no_attrs(cx, k);
                empty(cx, k);
                if t.normal_dots == limits::DOTS {
                    cx.gap(k, format!("more than {} dots", limits::DOTS));
                } else {
                    t.normal_dots += 1;
                }
            }
            _ => return false,
        }
        true
    });
    match (actual, normal) {
        (Some(a), Some(b)) => {
            (t.actual, t.normal) = (a, b);
            Some(t)
        }
        _ => {
            cx.missing(n, "actual-notes");
            None
        }
    }
}

fn notehead(cx: &mut Cx, n: Node) -> Notehead {
    let mut h = Notehead::default();
    attrs(cx, n, |cx, a, v| {
        match a {
            "filled" => h.filled = yes(cx, n, a, v),
            "parentheses" => h.parentheses = yes(cx, n, a, v),
            "smufl" => h.smufl = Some(v.to_owned()),
            _ => return false,
        }
        true
    });
    h.value = text_of(cx, n).trim().to_owned();
    h
}

fn beam(cx: &mut Cx, n: Node) -> Option<Beam> {
    let mut b = Beam::default();
    attrs(cx, n, |cx, a, v| {
        match a {
            "number" => b.number = int(cx, n, a, v),
            "fan" => b.fan = word(cx, n, a, v, FAN),
            "repeater" => b.repeater = yes(cx, n, a, v),
            _ => return false,
        }
        true
    });
    let t = text_of(cx, n);
    b.value = word(cx, n, "beam", t.trim(), BEAM)?;
    Some(b)
}

fn notations(cx: &mut Cx, n: Node) -> Notations {
    let mut x = Notations::default();
    attrs(cx, n, |cx, a, v| {
        match a {
            "print-object" => x.print_object = yes(cx, n, a, v),
            _ => return false,
        }
        true
    });
    kids(cx, n, |cx, k| {
        let name = k.tag_name().name();
        let item = match name {
            "tied" => tied_or_slur(cx, k, TIE, true),
            "slur" => tied_or_slur(cx, k, START_STOP_CONTINUE, false),
            "tuplet" => tuplet(cx, k),
            "glissando" | "slide" => line(cx, k),
            "ornaments" => Some(Notation::Ornaments(ornaments(cx, k))),
            "technical" => Some(Notation::Technical(technical(cx, k))),
            "articulations" => {
                no_attrs(cx, k);
                let mut marks = Vec::new();
                kids(cx, k, |cx, a| {
                    match named(ARTICULATION_NAMES, a.tag_name().name()) {
                        Some(name) => {
                            marks.push(mark(cx, a, name));
                            true
                        }
                        None => false,
                    }
                });
                Some(Notation::Articulations(marks))
            }
            "dynamics" => Some(Notation::Dynamics(dynamics(cx, k))),
            "fermata" => {
                let (kind, shape) = fermata(cx, k);
                Some(Notation::Fermata { kind, shape })
            }
            "arpeggiate" => {
                let (mut number, mut direction) = (None, None);
                attrs(cx, k, |cx, a, v| {
                    match a {
                        "number" => number = int(cx, k, a, v),
                        "direction" => direction = word(cx, k, a, v, UP_DOWN),
                        _ => return false,
                    }
                    true
                });
                empty(cx, k);
                Some(Notation::Arpeggiate { number, direction })
            }
            "non-arpeggiate" => {
                let (mut number, mut kind) = (None, None);
                attrs(cx, k, |cx, a, v| {
                    match a {
                        "number" => number = int(cx, k, a, v),
                        "type" => kind = word(cx, k, a, v, TOP_BOTTOM),
                        _ => return false,
                    }
                    true
                });
                empty(cx, k);
                if kind.is_none() && k.attribute("type").is_none() {
                    cx.missing_attr(k, "type");
                }
                kind.map(|kind| Notation::NonArpeggiate { kind, number })
            }
            "accidental-mark" => accidental_mark(cx, k).map(Notation::AccidentalMark),
            "other-notation" => {
                let (mut kind, mut number, mut smufl) = (None, None, None);
                attrs(cx, k, |cx, a, v| {
                    match a {
                        "type" => kind = word(cx, k, a, v, START_STOP_SINGLE),
                        "number" => number = int(cx, k, a, v),
                        "smufl" => smufl = Some(v.to_owned()),
                        _ => return false,
                    }
                    true
                });
                let text = text_of(cx, k);
                if kind.is_none() && k.attribute("type").is_none() {
                    cx.missing_attr(k, "type");
                }
                kind.map(|kind| Notation::OtherNotation {
                    kind,
                    number,
                    smufl,
                    text,
                })
            }
            _ => return false,
        };
        x.items.extend(item);
        true
    });
    x
}

fn tied_or_slur(cx: &mut Cx, n: Node, set: &[&'static str], tied: bool) -> Option<Notation> {
    let (mut kind, mut number, mut line_type, mut placement, mut orientation) =
        (None, None, None, None, None);
    attrs(cx, n, |cx, a, v| {
        match a {
            "type" => kind = word(cx, n, a, v, set),
            "number" => number = int(cx, n, a, v),
            "line-type" => line_type = word(cx, n, a, v, LINE_TYPE),
            "placement" => placement = word(cx, n, a, v, PLACEMENT),
            "orientation" => orientation = word(cx, n, a, v, OVER_UNDER),
            _ => return false,
        }
        true
    });
    empty(cx, n);
    if kind.is_none() && n.attribute("type").is_none() {
        cx.missing_attr(n, "type");
    }
    let kind = kind?;
    Some(if tied {
        Notation::Tied {
            kind,
            number,
            line_type,
            placement,
            orientation,
        }
    } else {
        Notation::Slur {
            kind,
            number,
            line_type,
            placement,
            orientation,
        }
    })
}

fn tuplet(cx: &mut Cx, n: Node) -> Option<Notation> {
    let (mut kind, mut number, mut bracket) = (None, None, None);
    let (mut show_number, mut show_type, mut line_shape, mut placement) = (None, None, None, None);
    attrs(cx, n, |cx, a, v| {
        match a {
            "type" => kind = word(cx, n, a, v, START_STOP),
            "number" => number = int(cx, n, a, v),
            "bracket" => bracket = yes(cx, n, a, v),
            "show-number" => show_number = word(cx, n, a, v, SHOW_TUPLET),
            "show-type" => show_type = word(cx, n, a, v, SHOW_TUPLET),
            "line-shape" => line_shape = word(cx, n, a, v, LINE_SHAPE),
            "placement" => placement = word(cx, n, a, v, PLACEMENT),
            _ => return false,
        }
        true
    });
    let (mut actual, mut normal, mut actual_type, mut normal_type) = (None, None, None, None);
    kids(cx, n, |cx, k| {
        let (number, kind) = match k.tag_name().name() {
            "tuplet-actual" => (&mut actual, &mut actual_type),
            "tuplet-normal" => (&mut normal, &mut normal_type),
            _ => return false,
        };
        no_attrs(cx, k);
        let mut dots = 0;
        let mut value = None;
        kids(cx, k, |cx, p| {
            match p.tag_name().name() {
                "tuplet-number" => *number = int_leaf(cx, p),
                "tuplet-type" => value = word_leaf(cx, p, NOTE_TYPES),
                "tuplet-dot" => {
                    empty(cx, p);
                    dots += 1;
                }
                _ => return false,
            }
            true
        });
        *kind = value.map(|v| (v, dots));
        true
    });
    if kind.is_none() && n.attribute("type").is_none() {
        cx.missing_attr(n, "type");
    }
    Some(Notation::Tuplet {
        kind: kind?,
        number,
        bracket,
        actual,
        normal,
        actual_type,
        normal_type,
        show_number,
        show_type,
        line_shape,
        placement,
    })
}

/// A `<glissando>` or `<slide>`.
fn line(cx: &mut Cx, n: Node) -> Option<Notation> {
    let (mut kind, mut number, mut line_type) = (None, None, None);
    attrs(cx, n, |cx, a, v| {
        match a {
            "type" => kind = word(cx, n, a, v, START_STOP),
            "number" => number = int(cx, n, a, v),
            "line-type" => line_type = word(cx, n, a, v, LINE_TYPE),
            _ => return false,
        }
        true
    });
    let text = text_of(cx, n);
    if kind.is_none() && n.attribute("type").is_none() {
        cx.missing_attr(n, "type");
    }
    let kind = kind?;
    Some(if n.tag_name().name() == "slide" {
        Notation::Slide {
            kind,
            number,
            line_type,
            text,
        }
    } else {
        Notation::Glissando {
            kind,
            number,
            line_type,
            text,
        }
    })
}

/// A mark of an element by its name, with its placement, type, text and glyph.
fn mark(cx: &mut Cx, n: Node, name: &'static str) -> Mark {
    let mut m = Mark::named(name);
    attrs(cx, n, |cx, a, v| {
        match a {
            "placement" => m.placement = word(cx, n, a, v, PLACEMENT),
            "type" if name == "strong-accent" => m.kind = word(cx, n, a, v, UP_DOWN),
            "smufl" if name.starts_with("other-") => m.smufl = Some(v.to_owned()),
            _ => return false,
        }
        true
    });
    let text = text_of(cx, n);
    // (a breath mark's and a caesura's text is their shape; an other- mark's what it says)
    if matches!(name, "breath-mark" | "caesura") || name.starts_with("other-") {
        m.text = text;
    } else {
        stray(cx, n, &text);
    }
    m
}

fn ornaments(cx: &mut Cx, n: Node) -> Vec<Ornament> {
    let mut out = Vec::new();
    no_attrs(cx, n);
    kids(cx, n, |cx, k| {
        let name = k.tag_name().name();
        match name {
            "tremolo" => {
                let mut kind = None;
                attrs(cx, k, |cx, a, v| {
                    match a {
                        "type" => kind = word(cx, k, a, v, TREMOLO),
                        _ => return false,
                    }
                    true
                });
                let t = text_of(cx, k);
                if let Some(marks) = int_in(cx, k, "tremolo", &t, 0, 8) {
                    out.push(Ornament::Tremolo { kind, marks });
                }
            }
            "wavy-line" => {
                let (mut kind, mut number) = (None, None);
                attrs(cx, k, |cx, a, v| {
                    match a {
                        "type" => kind = word(cx, k, a, v, START_STOP_CONTINUE),
                        "number" => number = int(cx, k, a, v),
                        _ => return false,
                    }
                    true
                });
                empty(cx, k);
                if kind.is_none() && k.attribute("type").is_none() {
                    cx.missing_attr(k, "type");
                }
                if let Some(kind) = kind {
                    out.push(Ornament::WavyLine { kind, number });
                }
            }
            "accidental-mark" => {
                if let Some(m) = accidental_mark(cx, k) {
                    out.push(Ornament::AccidentalMark(m));
                }
            }
            _ => match named(ORNAMENT_NAMES, name) {
                Some(name) => out.push(Ornament::Mark(mark(cx, k, name))),
                None => return false,
            },
        }
        true
    });
    out
}

fn accidental_mark(cx: &mut Cx, n: Node) -> Option<AccidentalMark> {
    let mut m = AccidentalMark::default();
    attrs(cx, n, |cx, a, v| {
        match a {
            "placement" => m.placement = word(cx, n, a, v, PLACEMENT),
            "parentheses" => m.parentheses = yes(cx, n, a, v),
            "bracket" => m.bracket = yes(cx, n, a, v),
            "cautionary" => m.cautionary = yes(cx, n, a, v),
            "editorial" => m.editorial = yes(cx, n, a, v),
            "smufl" => m.smufl = Some(v.to_owned()),
            _ => return false,
        }
        true
    });
    let t = text_of(cx, n);
    m.value = word(cx, n, "accidental-mark", t.trim(), ACCIDENTAL_VALUES)?;
    Some(m)
}

fn technical(cx: &mut Cx, n: Node) -> Vec<Technical> {
    let mut out = Vec::new();
    no_attrs(cx, n);
    kids(cx, n, |cx, k| {
        let name = k.tag_name().name();
        match name {
            "fingering" => {
                let (mut substitution, mut alternate, mut placement) = (None, None, None);
                attrs(cx, k, |cx, a, v| {
                    match a {
                        "substitution" => substitution = yes(cx, k, a, v),
                        "alternate" => alternate = yes(cx, k, a, v),
                        "placement" => placement = word(cx, k, a, v, PLACEMENT),
                        _ => return false,
                    }
                    true
                });
                out.push(Technical::Fingering {
                    text: text_of(cx, k),
                    substitution,
                    alternate,
                    placement,
                });
            }
            "string" => out.extend(int_leaf_in(cx, k, 1, 99).map(Technical::String)),
            "fret" => out.extend(int_leaf_in(cx, k, 0, 99).map(Technical::Fret)),
            "harmonic" => {
                no_attrs(cx, k);
                let (mut kind, mut pitch) = (None, None);
                kids(cx, k, |cx, h| {
                    let hn = h.tag_name().name();
                    if let Some(w) = named(HARMONIC_KIND, hn) {
                        kind = Some(w);
                    } else if let Some(w) = named(HARMONIC_PITCH, hn) {
                        pitch = Some(w);
                    } else {
                        return false;
                    }
                    no_attrs(cx, h);
                    empty(cx, h);
                    true
                });
                out.push(Technical::Harmonic { kind, pitch });
            }
            _ => {
                if let Some(name) = named(TECHNICAL_MARKS, name) {
                    out.push(Technical::Mark(mark(cx, k, name)));
                } else if let Some(name) = named(TECHNICAL_TEXTS, name) {
                    let mut smufl = None;
                    attrs(cx, k, |_, a, v| {
                        match a {
                            "smufl" => smufl = Some(v.to_owned()),
                            _ => return false,
                        }
                        true
                    });
                    out.push(Technical::Text {
                        name,
                        text: text_of(cx, k),
                        smufl,
                    });
                } else if let Some(name) = named(LEGATO, name) {
                    let (mut kind, mut number) = (None, None);
                    attrs(cx, k, |cx, a, v| {
                        match a {
                            "type" => kind = word(cx, k, a, v, START_STOP),
                            "number" => number = int(cx, k, a, v),
                            _ => return false,
                        }
                        true
                    });
                    let text = text_of(cx, k);
                    if let Some(kind) = kind {
                        out.push(Technical::Legato {
                            name,
                            kind,
                            number,
                            text,
                        });
                    } else if k.attribute("type").is_none() {
                        cx.missing_attr(k, "type");
                    }
                } else {
                    return false;
                }
            }
        }
        true
    });
    out
}

fn lyric(cx: &mut Cx, n: Node) -> Lyric {
    let mut l = Lyric::default();
    attrs(cx, n, |cx, a, v| {
        match a {
            "number" => l.number = Some(v.to_owned()),
            "name" => l.name = Some(v.to_owned()),
            "placement" => l.placement = word(cx, n, a, v, PLACEMENT),
            "print-object" => l.print_object = yes(cx, n, a, v),
            "xml:lang" => l.lang = Some(v.to_owned()),
            _ => return false,
        }
        true
    });
    let (mut elision, mut syllabic) = (None, None);
    kids(cx, n, |cx, k| {
        match k.tag_name().name() {
            "syllabic" => syllabic = word_leaf(cx, k, SYLLABIC),
            "elision" => {
                no_attrs(cx, k);
                elision = Some(text_of(cx, k));
            }
            "text" => {
                let mut lang = None;
                attrs(cx, k, |_, a, v| {
                    match a {
                        "xml:lang" => lang = Some(v.to_owned()),
                        _ => return false,
                    }
                    true
                });
                l.syllables.push(Syllable {
                    elision: elision.take(),
                    syllabic: syllabic.take(),
                    text: text_of(cx, k),
                    lang,
                });
            }
            "extend" => {
                attrs(cx, k, |cx, a, v| {
                    match a {
                        "type" => l.extend_type = word(cx, k, a, v, START_STOP_CONTINUE),
                        _ => return false,
                    }
                    true
                });
                empty(cx, k);
                l.extend = true;
            }
            "laughing" | "humming" | "end-line" | "end-paragraph" => {
                no_attrs(cx, k);
                empty(cx, k);
                match k.tag_name().name() {
                    "laughing" => l.laughing = true,
                    "humming" => l.humming = true,
                    "end-line" => l.end_line = true,
                    _ => l.end_paragraph = true,
                }
            }
            _ => return false,
        }
        true
    });
    if elision.is_some() || syllabic.is_some() {
        cx.missing(n, "text");
    }
    l
}

fn play(cx: &mut Cx, n: Node) -> Play {
    let mut p = Play::default();
    attrs(cx, n, |_, a, v| {
        match a {
            "id" => p.id = Some(v.to_owned()),
            _ => return false,
        }
        true
    });
    kids(cx, n, |cx, k| {
        let item = match k.tag_name().name() {
            "ipa" => PlayItem::Ipa(leaf(cx, k)),
            "mute" => PlayItem::Mute(leaf(cx, k)),
            "semi-pitched" => PlayItem::SemiPitched(leaf(cx, k)),
            "other-play" => {
                let mut kind = None;
                attrs(cx, k, |_, a, v| {
                    match a {
                        "type" => kind = Some(v.to_owned()),
                        _ => return false,
                    }
                    true
                });
                PlayItem::Other {
                    kind,
                    text: text_of(cx, k),
                }
            }
            _ => return false,
        };
        p.items.push(item);
        true
    });
    p
}

fn offset(cx: &mut Cx, n: Node) -> (Option<i64>, Option<bool>) {
    let mut sound = None;
    attrs(cx, n, |cx, a, v| {
        match a {
            "sound" => sound = yes(cx, n, a, v),
            _ => return false,
        }
        true
    });
    let t = text_of(cx, n);
    (
        int_in(cx, n, "offset", &t, -limits::DURATION, limits::DURATION),
        sound,
    )
}

fn direction(cx: &mut Cx, n: Node) -> Direction {
    let mut d = Direction::default();
    attrs(cx, n, |cx, a, v| {
        match a {
            "placement" => d.placement = word(cx, n, a, v, PLACEMENT),
            "directive" => d.directive = yes(cx, n, a, v),
            _ => return false,
        }
        true
    });
    kids(cx, n, |cx, k| {
        match k.tag_name().name() {
            "direction-type" => {
                no_attrs(cx, k);
                let mut marks = Vec::new();
                kids(cx, k, |cx, m| match dir_mark(cx, m) {
                    Some(Some(mark)) => {
                        marks.push(mark);
                        true
                    }
                    // (read, but not usable: its gap is recorded)
                    Some(None) => true,
                    None => false,
                });
                if !marks.is_empty() {
                    d.types.push(marks);
                }
            }
            "offset" => (d.offset, d.offset_sound) = offset(cx, k),
            "voice" => d.voice = Some(leaf(cx, k)),
            "staff" => d.staff = int_leaf_in(cx, k, 1, limits::STAVES),
            "sound" => d.sound = Some(sound(cx, k)),
            "listening" => d.listening = Some(listening(cx, k)),
            _ => return false,
        }
        true
    });
    d
}

fn dynamics(cx: &mut Cx, n: Node) -> Vec<Dynamic> {
    let mut out = Vec::new();
    no_attrs(cx, n);
    kids(cx, n, |cx, k| {
        let name = k.tag_name().name();
        if name == "other-dynamics" {
            no_attrs(cx, k);
            out.push(Dynamic::Other(text_of(cx, k)));
        } else if let Some(d) = named(DYNAMICS, name) {
            no_attrs(cx, k);
            empty(cx, k);
            out.push(Dynamic::Mark(d));
        } else {
            return false;
        }
        true
    });
    out
}

/// A mark of a `<direction-type>`: none where the element is unknown, `Some(None)` where it is
/// known but not usable (its gap recorded).
fn dir_mark(cx: &mut Cx, n: Node) -> Option<Option<DirMark>> {
    let req = |cx: &mut Cx, kind: Option<&'static str>| {
        if kind.is_none() && n.attribute("type").is_none() {
            cx.missing_attr(n, "type");
        }
        kind
    };
    Some(match n.tag_name().name() {
        "dynamics" => Some(DirMark::Dynamics(dynamics(cx, n))),
        "wedge" => {
            let (mut kind, mut number, mut niente, mut line_type) = (None, None, None, None);
            attrs(cx, n, |cx, a, v| {
                match a {
                    "type" => kind = word(cx, n, a, v, WEDGE),
                    "number" => number = int(cx, n, a, v),
                    "niente" => niente = yes(cx, n, a, v),
                    "line-type" => line_type = word(cx, n, a, v, LINE_TYPE),
                    _ => return false,
                }
                true
            });
            empty(cx, n);
            req(cx, kind).map(|kind| DirMark::Wedge {
                kind,
                number,
                niente,
                line_type,
            })
        }
        "words" => {
            let (mut font_weight, mut font_style) = (None, None);
            attrs(cx, n, |_, a, v| {
                match a {
                    "font-weight" => font_weight = Some(v.to_owned()),
                    "font-style" => font_style = Some(v.to_owned()),
                    _ => return false,
                }
                true
            });
            Some(DirMark::Words {
                text: text_of(cx, n),
                font_weight,
                font_style,
            })
        }
        "dashes" => {
            let (mut kind, mut number) = (None, None);
            attrs(cx, n, |cx, a, v| {
                match a {
                    "type" => kind = word(cx, n, a, v, START_STOP_CONTINUE),
                    "number" => number = int(cx, n, a, v),
                    _ => return false,
                }
                true
            });
            empty(cx, n);
            req(cx, kind).map(|kind| DirMark::Dashes { kind, number })
        }
        "bracket" => {
            let (mut kind, mut number, mut line_end, mut line_type) = (None, None, None, None);
            attrs(cx, n, |cx, a, v| {
                match a {
                    "type" => kind = word(cx, n, a, v, START_STOP_CONTINUE),
                    "number" => number = int(cx, n, a, v),
                    "line-end" => line_end = word(cx, n, a, v, LINE_END),
                    "line-type" => line_type = word(cx, n, a, v, LINE_TYPE),
                    _ => return false,
                }
                true
            });
            empty(cx, n);
            req(cx, kind).map(|kind| DirMark::Bracket {
                kind,
                number,
                line_end,
                line_type,
            })
        }
        "octave-shift" => {
            let (mut kind, mut size, mut number) = (None, None, None);
            attrs(cx, n, |cx, a, v| {
                match a {
                    "type" => kind = word(cx, n, a, v, OCTAVE_SHIFT),
                    "size" => size = int(cx, n, a, v),
                    "number" => number = int(cx, n, a, v),
                    _ => return false,
                }
                true
            });
            empty(cx, n);
            req(cx, kind).map(|kind| DirMark::OctaveShift { kind, size, number })
        }
        "pedal" => {
            let (mut kind, mut line, mut sign, mut abbreviated) = (None, None, None, None);
            attrs(cx, n, |cx, a, v| {
                match a {
                    "type" => kind = word(cx, n, a, v, PEDAL),
                    "line" => line = yes(cx, n, a, v),
                    "sign" => sign = yes(cx, n, a, v),
                    "abbreviated" => abbreviated = yes(cx, n, a, v),
                    _ => return false,
                }
                true
            });
            empty(cx, n);
            req(cx, kind).map(|kind| DirMark::Pedal {
                kind,
                line,
                sign,
                abbreviated,
            })
        }
        "metronome" => metronome(cx, n),
        "rehearsal" => {
            no_attrs(cx, n);
            Some(DirMark::Rehearsal(text_of(cx, n)))
        }
        "segno" => Some(DirMark::Segno(sign(cx, n))),
        "coda" => Some(DirMark::Coda(sign(cx, n))),
        "other-direction" => {
            let (mut smufl, mut print_object) = (None, None);
            attrs(cx, n, |cx, a, v| {
                match a {
                    "smufl" => smufl = Some(v.to_owned()),
                    "print-object" => print_object = yes(cx, n, a, v),
                    _ => return false,
                }
                true
            });
            Some(DirMark::OtherDirection {
                text: text_of(cx, n),
                smufl,
                print_object,
            })
        }
        "symbol" => Some(DirMark::Symbol(leaf(cx, n).trim().to_owned())),
        "string-mute" => {
            let mut kind = None;
            attrs(cx, n, |cx, a, v| {
                match a {
                    "type" => kind = word(cx, n, a, v, ON_OFF),
                    _ => return false,
                }
                true
            });
            empty(cx, n);
            req(cx, kind).map(DirMark::StringMute)
        }
        _ => return None,
    })
}

fn metronome(cx: &mut Cx, n: Node) -> Option<DirMark> {
    let (mut parentheses, mut print_object) = (None, None);
    attrs(cx, n, |cx, a, v| {
        match a {
            "parentheses" => parentheses = yes(cx, n, a, v),
            "print-object" => print_object = yes(cx, n, a, v),
            _ => return false,
        }
        true
    });
    // (the beat units in order, each with its dots)
    let mut units: Vec<(Option<&'static str>, u32)> = Vec::new();
    let mut per_minute = None;
    kids(cx, n, |cx, k| {
        match k.tag_name().name() {
            "beat-unit" => units.push((word_leaf(cx, k, NOTE_TYPES), 0)),
            "beat-unit-dot" => {
                no_attrs(cx, k);
                empty(cx, k);
                match units.last_mut() {
                    Some(u) => u.1 += 1,
                    None => cx.missing(n, "beat-unit"),
                }
            }
            "per-minute" => {
                no_attrs(cx, k);
                per_minute = Some(text_of(cx, k));
            }
            _ => return false,
        }
        true
    });
    let first = match units.first() {
        Some((Some(u), d)) => (*u, *d),
        Some((None, _)) => return None,
        None => {
            cx.missing(n, "beat-unit");
            return None;
        }
    };
    let second = match (units.get(1), &per_minute, units.len()) {
        (None, Some(_), _) => None,
        (Some((Some(u), d)), None, 2) => Some((*u, *d)),
        (Some((None, _)), _, _) => return None,
        _ => {
            cx.gap(n, "metronome of another form".into());
            return None;
        }
    };
    Some(DirMark::Metronome {
        beat_unit: first.0,
        dots: first.1,
        per_minute: per_minute.unwrap_or_default(),
        second,
        parentheses,
        print_object,
    })
}

fn sound(cx: &mut Cx, n: Node) -> Sound {
    let mut s = Sound::default();
    attrs(cx, n, |_, a, v| {
        let field = match a {
            "tempo" => &mut s.tempo,
            "dynamics" => &mut s.dynamics,
            "damper-pedal" => &mut s.damper_pedal,
            "segno" => &mut s.segno,
            "coda" => &mut s.coda,
            "tocoda" => &mut s.tocoda,
            "fine" => &mut s.fine,
            "dalsegno" => &mut s.dalsegno,
            "dacapo" => &mut s.dacapo,
            "soft-pedal" => &mut s.soft_pedal,
            "sostenuto-pedal" => &mut s.sostenuto_pedal,
            "forward-repeat" => &mut s.forward_repeat,
            "time-only" => &mut s.time_only,
            "pizzicato" => &mut s.pizzicato,
            "pan" => &mut s.pan,
            "elevation" => &mut s.elevation,
            "divisions" => &mut s.divisions,
            "id" => &mut s.id,
            _ => return false,
        };
        *field = Some(v.to_owned());
        true
    });
    kids(cx, n, |cx, k| {
        match k.tag_name().name() {
            "instrument-change" => s.instrument_changes.push(instrument_change(cx, k)),
            "midi-device" => s.midi_devices.push(midi_device(cx, k)),
            "midi-instrument" => s.midi_instruments.push(midi_instrument(cx, k)),
            "play" => s.play = Some(play(cx, k)),
            "swing" => s.swing = Some(swing(cx, k)),
            "offset" => s.offset = offset(cx, k).0,
            _ => return false,
        }
        true
    });
    s
}

fn instrument_change(cx: &mut Cx, n: Node) -> InstrumentChange {
    let mut c = InstrumentChange::default();
    attrs(cx, n, |_, a, v| {
        match a {
            "id" => c.id = Some(v.to_owned()),
            _ => return false,
        }
        true
    });
    kids(cx, n, |cx, k| {
        match k.tag_name().name() {
            "instrument-sound" => c.sound = Some(leaf(cx, k)),
            "solo" => {
                no_attrs(cx, k);
                empty(cx, k);
                c.solo = true;
            }
            "ensemble" => c.ensemble = Some(leaf(cx, k)),
            "virtual-instrument" => c.virtual_instrument = Some(virtual_instrument(cx, k)),
            "score-instrument" => c.instruments.push(score_instrument(cx, k)),
            _ => return false,
        }
        true
    });
    c
}

fn swing(cx: &mut Cx, n: Node) -> Swing {
    let mut s = Swing::default();
    no_attrs(cx, n);
    kids(cx, n, |cx, k| {
        match k.tag_name().name() {
            "straight" => {
                no_attrs(cx, k);
                empty(cx, k);
                s.straight = true;
            }
            "first" => s.first = int_leaf_in(cx, k, 1, 1000),
            "second" => s.second = int_leaf_in(cx, k, 1, 1000),
            "swing-type" => s.kind = word_leaf(cx, k, SWING_TYPE),
            "swing-style" => s.style = Some(leaf(cx, k)),
            _ => return false,
        }
        true
    });
    s
}

fn listening(cx: &mut Cx, n: Node) -> Listening {
    let mut l = Listening::default();
    no_attrs(cx, n);
    kids(cx, n, |cx, k| {
        match k.tag_name().name() {
            "sync" => {
                let (mut kind, mut latency) = (String::new(), None);
                attrs(cx, k, |_, a, v| {
                    match a {
                        "type" => kind = v.to_owned(),
                        "latency" => latency = Some(v.to_owned()),
                        _ => return false,
                    }
                    true
                });
                empty(cx, k);
                l.syncs.push((kind, latency));
            }
            "other-listening" => {
                let mut kind = String::new();
                attrs(cx, k, |_, a, v| {
                    match a {
                        "type" => kind = v.to_owned(),
                        _ => return false,
                    }
                    true
                });
                l.others.push((kind, text_of(cx, k)));
            }
            "offset" => l.offset = offset(cx, k).0,
            _ => return false,
        }
        true
    });
    l
}

fn grouping(cx: &mut Cx, n: Node) -> Grouping {
    let mut g = Grouping::default();
    attrs(cx, n, |cx, a, v| {
        match a {
            "type" => g.kind = word(cx, n, a, v, START_STOP_SINGLE).unwrap_or_default(),
            "number" => g.number = Some(v.to_owned()),
            "member-of" => g.member_of = Some(v.to_owned()),
            _ => return false,
        }
        true
    });
    kids(cx, n, |cx, k| {
        if k.tag_name().name() != "feature" {
            return false;
        }
        let mut kind = None;
        attrs(cx, k, |_, a, v| {
            match a {
                "type" => kind = Some(v.to_owned()),
                _ => return false,
            }
            true
        });
        g.features.push((kind, text_of(cx, k)));
        true
    });
    g
}

fn link(cx: &mut Cx, n: Node) -> Link {
    let mut l = Link::default();
    attrs(cx, n, |cx, a, v| {
        match a {
            "name" => l.name = Some(v.to_owned()),
            "element" => l.element = Some(v.to_owned()),
            "position" => l.position = int(cx, n, a, v),
            _ => match a.strip_prefix(&format!("{{{XLINK}}}")) {
                Some("href") => l.href = v.to_owned(),
                // (a link's kind, which is always a simple link)
                Some("type") if v == "simple" => {}
                _ => return false,
            },
        }
        true
    });
    empty(cx, n);
    l
}

fn bookmark(cx: &mut Cx, n: Node) -> Bookmark {
    let mut b = Bookmark::default();
    attrs(cx, n, |cx, a, v| {
        match a {
            "id" => b.id = v.to_owned(),
            "name" => b.name = Some(v.to_owned()),
            "element" => b.element = Some(v.to_owned()),
            "position" => b.position = int(cx, n, a, v),
            _ => return false,
        }
        true
    });
    empty(cx, n);
    b
}

fn harmony(cx: &mut Cx, n: Node) -> Option<What> {
    let mut h = Harmony::default();
    attrs(cx, n, |cx, a, v| {
        match a {
            "placement" => h.placement = word(cx, n, a, v, PLACEMENT),
            "print-frame" => h.print_frame = yes(cx, n, a, v),
            "print-object" => h.print_object = yes(cx, n, a, v),
            "type" => h.harmony_type = word(cx, n, a, v, HARMONY_TYPE),
            _ => return false,
        }
        true
    });
    let (mut root, mut kind) = (None, None);
    kids(cx, n, |cx, k| {
        match k.tag_name().name() {
            "root" if root.is_none() => root = harmony_root(cx, k),
            "kind" if kind.is_none() => {
                let mut hk = HarmonyKind::default();
                attrs(cx, k, |cx, a, v| {
                    match a {
                        "text" => hk.text = Some(v.to_owned()),
                        "use-symbols" => hk.use_symbols = yes(cx, k, a, v),
                        "stack-degrees" => hk.stack_degrees = yes(cx, k, a, v),
                        "parentheses-degrees" => hk.parentheses_degrees = yes(cx, k, a, v),
                        "bracket-degrees" => hk.bracket_degrees = yes(cx, k, a, v),
                        _ => return false,
                    }
                    true
                });
                hk.value = text_of(cx, k).trim().to_owned();
                kind = Some(hk);
            }
            "inversion" => h.inversion = int_leaf_in(cx, k, 0, 9),
            "bass" => {
                attrs(cx, k, |cx, a, v| {
                    match a {
                        "arrangement" => h.bass_arrangement = word(cx, k, a, v, ARRANGEMENT),
                        _ => return false,
                    }
                    true
                });
                let (mut step, mut alter) = (None, None);
                kids(cx, k, |cx, b| {
                    match b.tag_name().name() {
                        "bass-separator" => h.bass_separator = Some(leaf(cx, b)),
                        "bass-step" => {
                            let t = leaf(cx, b);
                            step = step_of(&t);
                            if step.is_none() {
                                cx.gap(b, format!("value {t:?} of bass-step"));
                            }
                        }
                        "bass-alter" => alter = int_leaf_in(cx, b, -limits::ALTER, limits::ALTER),
                        _ => return false,
                    }
                    true
                });
                h.bass = step.map(|s| (s, alter));
            }
            "degree" => h.degrees.extend(degree(cx, k)),
            "offset" => (h.offset, h.offset_sound) = offset(cx, k),
            "frame" if h.frame.is_none() => h.frame = frame(cx, k),
            "staff" => h.staff = int_leaf_in(cx, k, 1, limits::STAVES),
            _ => return false,
        }
        true
    });
    match (root, kind) {
        (Some(root), Some(kind)) => {
            (h.root, h.kind) = (root, kind);
            Some(What::Harmony(Box::new(h)))
        }
        (None, _) => {
            cx.missing(n, "root");
            None
        }
        (_, None) => {
            cx.missing(n, "kind");
            None
        }
    }
}

fn harmony_root(cx: &mut Cx, n: Node) -> Option<Root> {
    no_attrs(cx, n);
    let (mut step, mut step_text, mut alter) = (None, None, None);
    kids(cx, n, |cx, k| {
        match k.tag_name().name() {
            "root-step" => {
                attrs(cx, k, |_, a, v| {
                    match a {
                        "text" => step_text = Some(v.to_owned()),
                        _ => return false,
                    }
                    true
                });
                let t = text_of(cx, k);
                step = step_of(&t);
                if step.is_none() {
                    cx.gap(k, format!("value {t:?} of root-step"));
                }
            }
            "root-alter" => alter = int_leaf_in(cx, k, -limits::ALTER, limits::ALTER),
            _ => return false,
        }
        true
    });
    Some(Root {
        step: step?,
        step_text,
        alter,
    })
}

/// A chord symbol's fretboard diagram: its strings, frets, first fret and the strings played.
fn frame(cx: &mut Cx, n: Node) -> Option<crate::model::Fretboard> {
    use crate::model::{FirstFret, FretNote, Fretboard};
    let mut f = Fretboard::default();
    attrs(cx, n, |_, a, v| {
        match a {
            "unplayed" => f.unplayed = Some(v.to_owned()),
            _ => return false,
        }
        true
    });
    let (mut strings, mut frets) = (None, None);
    kids(cx, n, |cx, k| {
        match k.tag_name().name() {
            "frame-strings" => strings = int_leaf(cx, k),
            "frame-frets" => frets = int_leaf(cx, k),
            "first-fret" if f.first_fret.is_none() => {
                let mut ff = FirstFret::default();
                attrs(cx, k, |cx, a, v| {
                    match a {
                        "text" => ff.text = Some(v.to_owned()),
                        "location" => {
                            ff.right = word(cx, k, a, v, &["left", "right"]).map(|w| w == "right")
                        }
                        _ => return false,
                    }
                    true
                });
                let t = text_of(cx, k);
                if let Some(fret) = int(cx, k, "first-fret", &t) {
                    ff.fret = fret;
                    f.first_fret = Some(ff);
                }
            }
            "frame-note" => {
                no_attrs(cx, k);
                let mut note = FretNote::default();
                let (mut string, mut fret) = (None, None);
                kids(cx, k, |cx, e| {
                    match e.tag_name().name() {
                        "string" => string = int_leaf(cx, e),
                        "fret" => fret = int_leaf(cx, e),
                        "fingering" => note.fingering = Some(leaf(cx, e)),
                        "barre" => {
                            attrs(cx, e, |cx, a, v| {
                                match a {
                                    "type" => {
                                        note.barre = word(cx, e, a, v, &["start", "stop"])
                                            .map(|w| w == "start")
                                    }
                                    _ => return false,
                                }
                                true
                            });
                            empty(cx, e);
                            if note.barre.is_none() {
                                cx.missing_attr(e, "type");
                            }
                        }
                        _ => return false,
                    }
                    true
                });
                match (string, fret) {
                    (Some(s), Some(t)) => {
                        (note.string, note.fret) = (s, t);
                        f.notes.push(note);
                    }
                    (None, _) => cx.missing(k, "string"),
                    _ => cx.missing(k, "fret"),
                }
            }
            _ => return false,
        }
        true
    });
    match (strings, frets) {
        (Some(s), Some(t)) => {
            (f.strings, f.frets) = (s, t);
            Some(f)
        }
        (None, _) => {
            cx.missing(n, "frame-strings");
            None
        }
        _ => {
            cx.missing(n, "frame-frets");
            None
        }
    }
}

fn degree(cx: &mut Cx, n: Node) -> Option<Degree> {
    no_attrs(cx, n);
    let (mut value, mut alter, mut kind) = (None, None, None);
    kids(cx, n, |cx, k| {
        match k.tag_name().name() {
            "degree-value" => value = int_leaf_in(cx, k, 1, 99),
            "degree-alter" => alter = int_leaf_in(cx, k, -limits::ALTER, limits::ALTER),
            "degree-type" => kind = word_leaf(cx, k, DEGREE),
            _ => return false,
        }
        true
    });
    match (value, alter, kind) {
        (Some(value), Some(alter), Some(kind)) => Some(Degree { value, alter, kind }),
        _ => {
            cx.missing(n, "degree-value");
            None
        }
    }
}

fn figured_bass(cx: &mut Cx, n: Node) -> FiguredBass {
    let mut f = FiguredBass::default();
    attrs(cx, n, |cx, a, v| {
        match a {
            "parentheses" => f.parentheses = yes(cx, n, a, v),
            _ => return false,
        }
        true
    });
    kids(cx, n, |cx, k| {
        match k.tag_name().name() {
            "figure" => {
                no_attrs(cx, k);
                let mut g = Figure::default();
                kids(cx, k, |cx, p| {
                    match p.tag_name().name() {
                        "prefix" => g.prefix = word_leaf(cx, p, FIGURE_VALUES),
                        "figure-number" => g.number = Some(leaf(cx, p)),
                        "suffix" => g.suffix = word_leaf(cx, p, FIGURE_VALUES),
                        "extend" => {
                            let mut kind = None;
                            attrs(cx, p, |cx, a, v| {
                                match a {
                                    "type" => kind = word(cx, p, a, v, START_STOP_CONTINUE),
                                    _ => return false,
                                }
                                true
                            });
                            empty(cx, p);
                            g.extend = Some(kind);
                        }
                        _ => return false,
                    }
                    true
                });
                f.figures.push(g);
            }
            "duration" => f.duration = int_leaf_in(cx, k, 0, limits::DURATION),
            _ => return false,
        }
        true
    });
    f
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(measure: &str) -> String {
        format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<score-partwise version=\"4.0\">\n  <part-list>\n    <score-part id=\"P1\">\n      <part-name>A</part-name>\n    </score-part>\n  </part-list>\n  <part id=\"P1\">\n    <measure number=\"1\">\n      <attributes><divisions>1</divisions></attributes>\n    </measure>\n{measure}  </part>\n</score-partwise>\n"
        )
    }

    fn bar(items: &str) -> XMeasure {
        let x = read_lenient(&file(&format!(
            "    <measure number=\"2\">\n{items}\n    </measure>\n"
        )))
        .unwrap();
        x.parts[0].measures[1].clone()
    }

    fn note_of(m: &XMeasure, i: usize) -> &Note {
        match &m.items[i].what {
            What::Note(n) => n,
            w => panic!("not a note: {w:?}"),
        }
    }

    fn whats(m: &XMeasure) -> Vec<&str> {
        m.gaps.iter().map(|g| g.what.as_str()).collect()
    }

    const C4: &str = "<pitch><step>C</step><octave>4</octave></pitch><duration>1</duration>";

    #[test]
    fn only_not_xml_or_another_root_is_refused() {
        assert!(read_lenient("<a>").is_err());
        let u = read_lenient("<score-timewise/>").unwrap_err();
        assert_eq!(u.what, "element score-timewise");
        // (no part list: a header gap)
        let x = read_lenient("<score-partwise/>").unwrap();
        assert_eq!(x.header.gaps[0].what, "no <part-list>");
    }

    #[test]
    fn an_unknown_child_is_a_gap_and_its_siblings_are_read() {
        let m = bar(&format!(
            "<note><foo/>{C4}<voice>1</voice><type>quarter</type><notations><articulations><staccato/><bar/><accent placement=\"above\"/></articulations><zap/><slur type=\"start\" bezier-x=\"3\"/></notations></note>"
        ));
        let n = note_of(&m, 0);
        assert_eq!(n.voice.as_deref(), Some("1"));
        let Notation::Articulations(a) = &n.notations[0].items[0] else {
            panic!()
        };
        assert_eq!(a.len(), 2);
        assert_eq!(a[1].placement, Some("above"));
        assert!(matches!(n.notations[0].items[1], Notation::Slur { .. }));
        assert_eq!(whats(&m), vec!["element foo", "element bar", "element zap"]);
        assert_eq!(
            m.gaps[1].path,
            "part[1]/measure[2]/note[1]/notations/articulations/bar"
        );
        assert_eq!(m.gaps[1].item, Some(0));
        assert!(m.gaps.iter().all(|g| !g.fatal));
    }

    #[test]
    fn an_unknown_attribute_or_value_is_a_gap() {
        let m = bar(&format!(
            "<note foo=\"1\" default-x=\"3\">{C4}<voice>1</voice><type>quartr</type><stem>sideways</stem><notations><tied type=\"sideways\"/></notations></note>"
        ));
        let n = note_of(&m, 0);
        assert_eq!(n.kind, None);
        assert_eq!(n.stem, None);
        assert!(n.notations[0].items.is_empty());
        assert_eq!(
            whats(&m),
            vec![
                "attribute foo of note",
                "value \"quartr\" of type",
                "value \"sideways\" of stem",
                "value \"sideways\" of type"
            ]
        );
    }

    #[test]
    fn an_unknown_measure_element_is_an_item_and_a_gap() {
        let m = bar(&format!("<foo/><note>{C4}</note>stray"));
        assert_eq!(m.items[0].what, What::Unknown("foo".into()));
        assert!(matches!(m.items[1].what, What::Note(_)));
        assert_eq!(whats(&m), vec!["element foo", "text \"stray\""]);
        assert_eq!(m.gaps[0].item, Some(0));
        assert_eq!(m.gaps[0].path, "part[1]/measure[2]/foo[1]");
    }

    #[test]
    fn an_unusable_core_is_fatal() {
        let m = bar(
            "<note><pitch><step>H</step><octave>4</octave></pitch><duration>1</duration></note><note><rest/><duration>x</duration></note><backup/><note><voice>1</voice></note>",
        );
        assert_eq!(m.items[0].what, What::Unknown("note".into()));
        assert!(matches!(m.items[1].what, What::Note(_)));
        assert_eq!(m.items[2].what, What::Unknown("backup".into()));
        assert_eq!(m.items[3].what, What::Unknown("note".into()));
        let fatal: Vec<_> = m.gaps.iter().filter(|g| g.fatal).map(|g| g.item).collect();
        assert_eq!(fatal, vec![Some(0), Some(1), Some(2), Some(3)]);
        // (a grace note has no duration)
        let m = bar("<note><grace/><pitch><step>C</step><octave>4</octave></pitch></note>");
        assert!(m.gaps.is_empty());
    }

    #[test]
    fn nothing_panics_on_absurd_values() {
        let m = bar(
            "<note><pitch><step>C</step><alter>0.5</alter><octave>99999999999999999999</octave></pitch><duration>-3</duration><staff>300</staff><beam number=\"-1\">begin</beam></note><attributes><divisions>0</divisions><key><fifths>x</fifths></key><time><beats>3</beats></time><clef/></attributes><direction><direction-type><metronome><per-minute>60</per-minute></metronome></direction-type></direction><barline><ending/><repeat/></barline><harmony><kind/></harmony>",
        );
        assert!(m.gaps.iter().any(|g| g.fatal));
        assert_eq!(m.items.len(), 5);
    }

    #[test]
    fn layout_is_passed_over() {
        let m = bar(&format!(
            "<print new-system=\"yes\"><system-layout><system-distance>9</system-distance></system-layout><measure-numbering>system</measure-numbering></print><attributes><measure-style><multiple-rest>4</multiple-rest></measure-style><staff-details print-object=\"no\"><staff-size>70</staff-size></staff-details></attributes><direction placement=\"above\" system=\"only-top\"><direction-type><words default-y=\"30\" font-size=\"12\" color=\"#000000\" font-style=\"italic\">dolce</words></direction-type></direction><note default-x=\"3\" color=\"#FF0000\">{C4}<stem default-y=\"4\">up</stem></note>"
        ));
        assert_eq!(whats(&m), Vec::<&str>::new());
        let What::Print(p) = &m.items[0].what else {
            panic!()
        };
        assert_eq!(p.new_system, Some(true));
        let What::Direction(d) = &m.items[2].what else {
            panic!()
        };
        assert_eq!(
            d.types[0][0],
            DirMark::Words {
                text: "dolce".into(),
                font_weight: None,
                font_style: Some("italic".into())
            }
        );
    }

    #[test]
    fn the_note_families_are_read() {
        let m = bar(concat!(
            "<note id=\"n1\" dynamics=\"80\" print-object=\"no\"><grace slash=\"yes\" make-time=\"2\"/><cue/><unpitched><display-step>E</display-step><display-octave>4</display-octave></unpitched><instrument id=\"P1-X\"/><voice>2</voice><type size=\"grace-cue\">eighth</type><dot placement=\"above\"/><dot/><accidental cautionary=\"yes\" parentheses=\"yes\" smufl=\"accidentalQuarterToneSharpStein\">quarter-sharp</accidental><time-modification><actual-notes>3</actual-notes><normal-notes>2</normal-notes><normal-type>16th</normal-type><normal-dot/></time-modification><stem>none</stem><notehead parentheses=\"yes\" smufl=\"noteheadXOrnate\">other</notehead><beam fan=\"accel\">begin</beam><play><mute>straight</mute><other-play type=\"x\">y</other-play></play></note>",
            "<note><rest measure=\"yes\"><display-step>B</display-step><display-octave>4</display-octave></rest><duration>4</duration><tie type=\"let-ring\"/><lyric number=\"1\" name=\"v\" print-object=\"no\"><syllabic>begin</syllabic><text>a</text><elision>_</elision><syllabic>end</syllabic><text>b</text><extend type=\"start\"/><end-line/></lyric></note>",
        ));
        assert!(m.gaps.is_empty(), "{:?}", m.gaps);
        let n = note_of(&m, 0);
        assert_eq!(n.id.as_deref(), Some("n1"));
        assert_eq!(n.playback.dynamics.as_deref(), Some("80"));
        assert_eq!(n.grace.as_ref().unwrap().make_time.as_deref(), Some("2"));
        assert!(n.cue);
        assert_eq!(
            n.sound,
            Sounding::Unpitched {
                step: 'E',
                octave: 4
            }
        );
        assert_eq!(n.kind.as_ref().unwrap().size, Some("grace-cue"));
        assert_eq!((n.dots, n.dot_placement), (2, Some("above")));
        let a = n.accidental.as_ref().unwrap();
        assert_eq!((a.value, a.cautionary), ("quarter-sharp", Some(true)));
        let t = n.time_modification.as_ref().unwrap();
        assert_eq!((t.normal_type, t.normal_dots), (Some("16th"), 1));
        assert_eq!(n.stem, Some("none"));
        assert_eq!(n.notehead.as_ref().unwrap().parentheses, Some(true));
        assert_eq!(n.beams[0].fan, Some("accel"));
        assert_eq!(n.playback.play.as_ref().unwrap().items.len(), 2);
        let n = note_of(&m, 1);
        assert_eq!(
            n.sound,
            Sounding::Rest {
                measure: Some(true),
                display: Some(('B', 4))
            }
        );
        assert_eq!(n.ties, vec!["let-ring"]);
        let l = &n.lyrics[0];
        assert_eq!(l.syllables.len(), 2);
        assert_eq!(l.syllables[1].elision.as_deref(), Some("_"));
        assert_eq!(l.syllables[1].syllabic, Some("end"));
        assert_eq!((l.extend_type, l.end_line), (Some("start"), true));
        assert_eq!(l.print_object, Some(false));
    }

    #[test]
    fn the_notation_families_are_read() {
        let m = bar(&format!(
            "<note>{C4}<notations print-object=\"no\"><tied type=\"start\" line-type=\"dashed\" orientation=\"under\"/><slur type=\"start\" line-type=\"dotted\" placement=\"above\"/><tuplet type=\"start\" show-number=\"none\" bracket=\"no\"><tuplet-actual><tuplet-number>3</tuplet-number><tuplet-type>eighth</tuplet-type></tuplet-actual></tuplet><slide type=\"start\" line-type=\"solid\"/><glissando type=\"stop\"/><arpeggiate direction=\"up\"/><non-arpeggiate type=\"top\"/><other-notation type=\"single\" smufl=\"pictGlassHarmonica\"/><dynamics><sfz/></dynamics><articulations><breath-mark>tick</breath-mark><caesura>curved</caesura><strong-accent type=\"down\"/><other-articulation smufl=\"x\">y</other-articulation></articulations><ornaments><trill-mark placement=\"below\"/><accidental-mark parentheses=\"yes\">flat</accidental-mark><vertical-turn/><tremolo type=\"unmeasured\">0</tremolo><wavy-line type=\"start\"/></ornaments><technical><fingering placement=\"below\" substitution=\"yes\">12</fingering><pluck>p</pluck><hammer-on type=\"start\">H</hammer-on><golpe/></technical><fermata type=\"inverted\">square</fermata></notations></note>"
        ));
        assert!(m.gaps.is_empty(), "{:?}", m.gaps);
        let ns = &note_of(&m, 0).notations[0];
        assert_eq!(ns.print_object, Some(false));
        let it = &ns.items;
        assert_eq!(it.len(), 13);
        assert!(matches!(
            it[0],
            Notation::Tied {
                line_type: Some("dashed"),
                orientation: Some("under"),
                ..
            }
        ));
        assert!(matches!(
            it[2],
            Notation::Tuplet {
                show_number: Some("none"),
                actual: Some(3),
                actual_type: Some(("eighth", 0)),
                ..
            }
        ));
        assert!(matches!(it[3], Notation::Slide { kind: "start", .. }));
        assert!(matches!(
            it[5],
            Notation::Arpeggiate {
                direction: Some("up"),
                ..
            }
        ));
        assert!(matches!(it[6], Notation::NonArpeggiate { kind: "top", .. }));
        let Notation::Articulations(a) = &it[9] else {
            panic!()
        };
        assert_eq!(a[0].text, "tick");
        assert_eq!(a[2].kind, Some("down"));
        assert_eq!(a[3].smufl.as_deref(), Some("x"));
        let Notation::Ornaments(o) = &it[10] else {
            panic!()
        };
        assert_eq!(o.len(), 5);
        let Notation::Technical(t) = &it[11] else {
            panic!()
        };
        assert!(matches!(&t[0], Technical::Fingering { text, .. } if text == "12"));
        assert_eq!(t.len(), 4);
    }

    #[test]
    fn the_direction_families_are_read() {
        let m = bar(concat!(
            "<direction placement=\"above\" directive=\"yes\"><direction-type><metronome parentheses=\"yes\"><beat-unit>quarter</beat-unit><beat-unit-dot/><beat-unit>half</beat-unit></metronome></direction-type><direction-type><bracket type=\"start\" line-end=\"down\" line-type=\"dashed\"/></direction-type><direction-type><wedge type=\"crescendo\" niente=\"yes\"/></direction-type><direction-type><segno smufl=\"segnoSerpent1\"/><coda id=\"c2\"/></direction-type><direction-type><other-direction smufl=\"x\">y</other-direction><symbol>z</symbol></direction-type><offset sound=\"yes\">-2</offset><sound tempo=\"60\" soft-pedal=\"yes\" segno=\"segno2\"><instrument-change id=\"P1-I2\"><instrument-sound>wind.flutes</instrument-sound></instrument-change><midi-instrument id=\"P1-I2\"><midi-program>74</midi-program><volume>80</volume></midi-instrument><swing><first>2</first><second>1</second><swing-type>eighth</swing-type></swing></sound></direction>",
            "<direction><direction-type><metronome><beat-unit>quarter</beat-unit><per-minute>c. 72</per-minute></metronome></direction-type></direction>",
            "<sound dynamics=\"88\"/><harmony print-frame=\"no\"><root><root-step>D</root-step></root><kind text=\"m\">minor</kind><inversion>1</inversion></harmony>",
            "<barline location=\"middle\"><bar-style>dotted</bar-style><segno/><fermata type=\"upright\"/><repeat direction=\"backward\" winged=\"curved\"/></barline>",
            "<attributes><key print-object=\"no\"><cancel location=\"left\">2</cancel><fifths>-1</fifths></key><time print-object=\"no\"><beats>3</beats><beat-type>4</beat-type></time><part-symbol>brace</part-symbol><instruments>2</instruments><clef after-barline=\"yes\" print-object=\"no\"><sign>G</sign><line>2</line></clef><transpose number=\"1\"><chromatic>-2</chromatic><double/></transpose></attributes>",
            "<grouping type=\"start\" number=\"1\"><feature type=\"x\">y</feature></grouping><bookmark id=\"b\"/><listening><sync type=\"none\"/></listening>",
        ));
        assert!(m.gaps.is_empty(), "{:?}", m.gaps);
        let What::Direction(d) = &m.items[0].what else {
            panic!()
        };
        assert_eq!(d.directive, Some(true));
        assert_eq!(
            d.types[0][0],
            DirMark::Metronome {
                beat_unit: "quarter",
                dots: 1,
                per_minute: String::new(),
                second: Some(("half", 0)),
                parentheses: Some(true),
                print_object: None
            }
        );
        assert!(matches!(
            d.types[2][0],
            DirMark::Wedge {
                niente: Some(true),
                ..
            }
        ));
        assert_eq!((d.offset, d.offset_sound), (Some(-2), Some(true)));
        let s = d.sound.as_ref().unwrap();
        assert_eq!(
            s.instrument_changes[0].sound.as_deref(),
            Some("wind.flutes")
        );
        assert_eq!(s.swing.as_ref().unwrap().first, Some(2));
        let What::Direction(d) = &m.items[1].what else {
            panic!()
        };
        assert!(
            matches!(&d.types[0][0], DirMark::Metronome { per_minute, .. } if per_minute == "c. 72")
        );
        assert!(matches!(m.items[2].what, What::Sound(_)));
        let What::Harmony(h) = &m.items[3].what else {
            panic!()
        };
        assert_eq!((h.inversion, h.print_frame), (Some(1), Some(false)));
        let What::Barline(b) = &m.items[4].what else {
            panic!()
        };
        assert_eq!(b.location, Some("middle"));
        assert!(b.segno.is_some());
        assert_eq!(b.fermatas.len(), 1);
        assert_eq!(b.repeat.as_ref().unwrap().winged, Some("curved"));
        let What::Attributes(a) = &m.items[5].what else {
            panic!()
        };
        assert_eq!(a.keys[0].cancel, Some((2, Some("left"))));
        assert_eq!(a.times[0].print_object, Some(false));
        assert_eq!(a.clefs[0].after_barline, Some(true));
        assert!(a.transposes[0].double);
        assert!(matches!(m.items[6].what, What::Grouping(_)));
        assert!(matches!(m.items[7].what, What::Bookmark(_)));
        assert!(matches!(m.items[8].what, What::Listening(_)));
    }

    #[test]
    fn the_header_is_read_and_its_gaps_kept_apart() {
        let t = file("").replace(
            "<part-list>",
            "<work><work-number>Op. 1</work-number><opus/></work><defaults><scaling/></defaults><credit page=\"1\"><credit-words default-x=\"3\" justify=\"center\">T</credit-words></credit><part-list><part-group type=\"start\"/>",
        );
        let x = read_lenient(&t).unwrap();
        assert_eq!(x.header.work_number.as_deref(), Some("Op. 1"));
        assert_eq!(x.header.foreign, vec!["defaults".to_owned()]);
        assert_eq!(x.header.credits[0].words[0].text, "T");
        let w: Vec<_> = x.header.gaps.iter().map(|g| g.what.as_str()).collect();
        assert_eq!(w, vec!["element opus"]);
        assert_eq!(x.header.gaps[0].path, "work/opus");
        assert!(x.parts[0].measures.iter().all(|m| m.gaps.is_empty()));
    }
}
