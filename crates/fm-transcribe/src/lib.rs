//! `fermata-cli transcribe`: a score written out by hand in a small text
//! format (`.fmn`, "Fermata notes"; the format is `docs/transcribing.md`)
//! compiled to MusicXML, with every check a hand transcription needs made
//! on the way: each voice fills its bar, each bar's lyrics fit its sung
//! notes, every tie lands on its pitch, slurs and hairpins close.
//!
//! The compiler writes what an engraver needs and what a reader can
//! check: the accidentals shown (from the key and the bar's earlier
//! notes, never typed), the beams (by the beat, unless the line groups
//! them with `[` `]`), stems apart where two voices share a staff, a
//! syllable's `<syllabic>` from its hyphens, and the source's systems as
//! `<print new-system>` so a proof engraving lines up with the scan.
//! The output is a function of the text alone (no date, no randomness),
//! so a committed `score.musicxml` is checked against its `.fmn` by
//! `tests/transcribed.rs`.

use std::collections::{BTreeMap, HashMap};
use std::fmt::Write as _;

use anyhow::{anyhow, bail, Context, Result};

/// A duration or a position in quarter notes, exactly.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Q {
    n: i64,
    d: i64,
}

fn gcd(a: i64, b: i64) -> i64 {
    if b == 0 {
        a.abs()
    } else {
        gcd(b, a % b)
    }
}

impl Q {
    pub const ZERO: Q = Q { n: 0, d: 1 };
    pub fn new(n: i64, d: i64) -> Q {
        let g = gcd(n, d).max(1);
        let s = if d < 0 { -1 } else { 1 };
        Q {
            n: s * n / g,
            d: s * d / g,
        }
    }
    fn add(self, o: Q) -> Q {
        Q::new(self.n * o.d + o.n * self.d, self.d * o.d)
    }
    fn mul(self, o: Q) -> Q {
        Q::new(self.n * o.n, self.d * o.d)
    }
    fn floor_div(self, o: Q) -> i64 {
        // floor(self / o) for positive o
        let num = self.n * o.d;
        let den = self.d * o.n;
        num.div_euclid(den)
    }
    fn lt(self, o: Q) -> bool {
        self.n * o.d < o.n * self.d
    }
    fn le(self, o: Q) -> bool {
        self.n * o.d <= o.n * self.d
    }
}

impl std::fmt::Display for Q {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.d == 1 {
            write!(f, "{} quarter(s)", self.n)
        } else {
            write!(f, "{}/{} quarter(s)", self.n, self.d)
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct Pitch {
    step: char,
    alter: i8,
    octave: i8,
    /// `!` forces the accidental, `?` shows it in parentheses.
    force: Option<bool>,
    tie: bool,
}

impl Pitch {
    fn key(&self) -> (char, i8, i8) {
        (self.step, self.alter, self.octave)
    }
    fn name(&self) -> String {
        let acc = match self.alter {
            -2 => "ff",
            -1 => "f",
            1 => "s",
            2 => "ss",
            _ => "",
        };
        format!("{}{}{}", self.step.to_ascii_lowercase(), acc, self.octave)
    }
}

#[derive(Debug, Clone, PartialEq)]
enum Kind {
    Pitches(Vec<Pitch>),
    Rest,
    /// A whole bar's rest (`R`).
    BarRest,
    /// Time that passes with nothing written (`s`).
    Space,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BeamMark {
    Begin,
    Continue,
    End,
    ForwardHook,
    BackwardHook,
}

#[derive(Debug, Clone, Default)]
struct Lyric {
    text: String,
    syllabic: &'static str,
    extend: bool,
}

#[derive(Debug, Clone)]
struct NoteEv {
    kind: Kind,
    /// 1 whole, 2 half, 4 quarter, 8 eighth, ...
    base: u32,
    dots: u32,
    /// (actual, normal, first of the group, last of the group)
    tuplet: Option<(u32, u32, bool, bool)>,
    /// `Some(slashed)` for a grace note.
    grace: Option<bool>,
    slur_starts: u32,
    slur_stops: u32,
    /// The numbers its slurs take, unique among the slurs open at once in
    /// the part (the reader pairs a part's slurs by number).
    slur_start_nums: Vec<u8>,
    slur_stop_nums: Vec<u8>,
    articulations: Vec<String>,
    dur: Q,
    onset: Q,
    /// The note continues a tie from the note before.
    tie_stop: Vec<(char, i8, i8)>,
    lyrics: BTreeMap<u32, Lyric>,
    beams: Vec<BeamMark>,
    manual_beam: Option<u32>,
    stem: Option<&'static str>,
    accidentals: Vec<Option<(i8, bool)>>,
    line: usize,
}

#[derive(Debug, Clone)]
enum DirKind {
    Dynamic(String),
    Wedge(&'static str),
    Words { text: String, above: bool },
    Clef(Clef),
}

#[derive(Debug, Clone)]
struct DirEv {
    kind: DirKind,
    at: Q,
}

#[derive(Debug, Clone)]
enum Item {
    Note(usize),
    Dir(DirEv),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Clef {
    sign: char,
    line: u8,
    octave: i8,
}

fn clef_named(name: &str) -> Result<Clef> {
    Ok(match name {
        "treble" | "G" => Clef {
            sign: 'G',
            line: 2,
            octave: 0,
        },
        "treble8" | "tenorG" => Clef {
            sign: 'G',
            line: 2,
            octave: -1,
        },
        "bass" | "F" => Clef {
            sign: 'F',
            line: 4,
            octave: 0,
        },
        "alto" => Clef {
            sign: 'C',
            line: 3,
            octave: 0,
        },
        "tenor" => Clef {
            sign: 'C',
            line: 4,
            octave: 0,
        },
        "soprano" => Clef {
            sign: 'C',
            line: 1,
            octave: 0,
        },
        "mezzo" => Clef {
            sign: 'C',
            line: 2,
            octave: 0,
        },
        _ => bail!("unknown clef {name:?} (treble, treble8, bass, alto, tenor, soprano, mezzo)"),
    })
}

#[derive(Debug, Clone)]
struct Part {
    id: String,
    name: String,
    staves: u8,
    program: u8,
    sound: String,
    lang: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Time {
    beats: u32,
    beat_type: u32,
}

impl Time {
    fn length(&self) -> Q {
        Q::new(4 * self.beats as i64, self.beat_type as i64)
    }
    /// The span one beam group covers.
    fn beam_group(&self) -> Q {
        if self.beat_type >= 8 && self.beats % 3 == 0 {
            // compound: three of the beat's notes (6/8: a dotted quarter;
            // 3/8 and 3/16: the bar)
            Q::new(12, self.beat_type as i64)
        } else if self.beat_type >= 4 {
            // 2/4, 4/4, 2/8, 4/8, 2/16: a quarter
            Q::new(1, 1)
        } else {
            // 2/2, 3/2: a half
            Q::new(4, self.beat_type as i64)
        }
    }
}

/// Where a voice line writes: (part, staff, voice).
type VoiceKey = (String, u8, u8);
/// A verse of a voice: (part, staff, voice, verse).
type VerseKey = (String, u8, u8, u32);
/// A pitch as a tie matches it: (step, alter, octave).
type PitchKey = (char, i8, i8);
/// A bar's line of words: its tokens and its line in the text.
type LyricLine = (Vec<String>, usize);
/// Per verse: the note with the last syllable, and whether it goes on.
type LyricState = HashMap<VerseKey, (Option<usize>, bool)>;

#[derive(Debug, Clone, Default)]
struct Bar {
    number: i64,
    line: usize,
    pickup: bool,
    short: bool,
    new_system: bool,
    new_page: bool,
    key: Option<(i8, String)>,
    time: Option<Time>,
    clefs: Vec<(String, u8, Clef)>,
    tempo: Option<(String, Option<(u32, f64)>)>,
    left: Option<&'static str>,
    right: Option<&'static str>,
    /// The jumps marked on the bar, in the order written (`jump ...`).
    jumps: Vec<Jump>,
    /// The ending (volta) the bar is in, as its numbers (`ending 1`, `ending 1,2`).
    ending: Option<String>,
    voices: BTreeMap<VoiceKey, Vec<Item>>,
    /// (part, staff, voice, verse) -> (tokens, line)
    lyrics: BTreeMap<VerseKey, LyricLine>,
}

/// A jump mark (`jump NAME` in a bar): where the music goes on a later pass.
/// Written as MusicXML's sign or words with its `<sound>` playback hint,
/// which a player follows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Jump {
    /// The segno sign at the bar's start: where a D.S. goes back to.
    Segno,
    /// The coda sign at the bar's start: where "To Coda" goes on to.
    Coda,
    /// "To Coda" at the bar's end: on the pass after the jump, on to the coda.
    ToCoda,
    /// "Fine" at the bar's end: on the pass after the jump, the end.
    Fine,
    /// D.S. at the bar's end: back to the segno (al Coda, al Fine or plain).
    DalSegno(&'static str),
    /// D.C. at the bar's end: back to the start (al Coda, al Fine or plain).
    DaCapo(&'static str),
}

impl Jump {
    fn named(w: &str) -> Option<Jump> {
        Some(match w {
            "segno" => Jump::Segno,
            "coda" => Jump::Coda,
            "to-coda" => Jump::ToCoda,
            "fine" => Jump::Fine,
            "ds" => Jump::DalSegno(""),
            "ds-al-coda" => Jump::DalSegno(" al Coda"),
            "ds-al-fine" => Jump::DalSegno(" al Fine"),
            "dc" => Jump::DaCapo(""),
            "dc-al-coda" => Jump::DaCapo(" al Coda"),
            "dc-al-fine" => Jump::DaCapo(" al Fine"),
            _ => return None,
        })
    }

    /// Marked at the bar's start (a sign), or at its end (words).
    fn at_start(self) -> bool {
        matches!(self, Jump::Segno | Jump::Coda)
    }

    fn xml(self) -> String {
        let (mark, sound) = match self {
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
}

/// What the compiler made, with what is worth saying about it.
pub struct Compiled {
    pub musicxml: String,
    pub bars: usize,
    pub notes: usize,
    pub syllables: usize,
    pub warnings: Vec<String>,
}

#[derive(Default)]
struct Doc {
    meta: Vec<(String, String)>,
    parts: Vec<Part>,
    key: (i8, String),
    time: Option<Time>,
    clefs: Vec<(String, u8, Clef)>,
    tempo: Option<(String, Option<(u32, f64)>)>,
    bars: Vec<Bar>,
    notes: Vec<NoteEv>,
}

impl Doc {
    fn meta(&self, k: &str) -> Option<&str> {
        self.meta
            .iter()
            .find(|(a, _)| a == k)
            .map(|(_, v)| v.as_str())
    }
    fn part(&self, id: &str) -> Option<&Part> {
        self.parts.iter().find(|p| p.id == id)
    }
}

const META_KEYS: &[&str] = &[
    "title",
    "subtitle",
    "work",
    "number",
    "composer",
    "lyricist",
    "arranger",
    "source",
    "rights",
    "transcriber",
    "transcribed",
    "notes",
];

/// Compile `.fmn` text to MusicXML.
pub fn compile(text: &str) -> Result<Compiled> {
    let mut doc = Doc {
        key: (0, "major".into()),
        ..Doc::default()
    };
    parse(text, &mut doc)?;
    let mut warnings = Vec::new();
    check_and_place(&mut doc, &mut warnings)?;
    let musicxml = write(&doc)?;
    let syllables = doc
        .notes
        .iter()
        .map(|n| n.lyrics.values().filter(|l| !l.text.is_empty()).count())
        .sum();
    let notes = doc
        .notes
        .iter()
        .filter(|n| matches!(n.kind, Kind::Pitches(_)))
        .count();
    Ok(Compiled {
        musicxml,
        bars: doc.bars.len(),
        notes,
        syllables,
        warnings,
    })
}

fn quoted(s: &str) -> Result<(String, &str)> {
    let s = s.trim_start();
    let rest = s
        .strip_prefix('"')
        .ok_or_else(|| anyhow!("expected a quoted name, found {s:?}"))?;
    let end = rest.find('"').ok_or_else(|| anyhow!("unclosed quote"))?;
    Ok((rest[..end].to_owned(), &rest[end + 1..]))
}

/// `4=72` or `4.=60`: the beat's note and its count a minute.
fn parse_bpm(s: &str) -> Result<(u32, f64)> {
    let (unit, n) = s
        .split_once('=')
        .ok_or_else(|| anyhow!("tempo {s:?} is not like 4=72"))?;
    let dotted = unit.ends_with('.');
    let base: u32 = unit.trim_end_matches('.').parse()?;
    let per: f64 = n.parse()?;
    // the count in quarter notes a minute, for <sound tempo>
    let quarters = 4.0 / base as f64 * if dotted { 1.5 } else { 1.0 };
    Ok((base, per * quarters))
}

fn parse_tempo(rest: &str) -> Result<(String, Option<(u32, f64)>)> {
    let (words, after) = quoted(rest)?;
    let after = after.trim();
    let bpm = if after.is_empty() {
        None
    } else {
        Some(parse_bpm(after)?)
    };
    Ok((words, bpm))
}

/// `V`, `P.2`, `P.1/2` -> (part, staff, voice)
fn parse_target(s: &str, doc: &Doc) -> Result<VoiceKey> {
    let (head, voice) = match s.split_once('/') {
        Some((h, v)) => (h, v.parse::<u8>().context("voice number")?),
        None => (s, 1),
    };
    let (id, staff) = match head.split_once('.') {
        Some((p, st)) => (p, st.parse::<u8>().context("staff number")?),
        None => (head, 1),
    };
    let part = doc
        .part(id)
        .ok_or_else(|| anyhow!("no part {id:?} (declare it with `part {id} \"Name\" ...`)"))?;
    if staff == 0 || staff > part.staves {
        bail!("part {id} has {} staff(s), not staff {staff}", part.staves);
    }
    if voice == 0 || voice > 4 {
        bail!("voices are numbered 1 to 4 on a staff");
    }
    Ok((id.to_owned(), staff, voice))
}

fn parse(text: &str, doc: &mut Doc) -> Result<()> {
    let mut bar: Option<Bar> = None;
    for (i, raw) in text.lines().enumerate() {
        let ln = i + 1;
        let line = strip_comment(raw);
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let r = parse_line(line, ln, doc, &mut bar);
        r.with_context(|| format!("line {ln}: {}", raw.trim()))?;
    }
    if let Some(b) = bar.take() {
        doc.bars.push(b);
    }
    if doc.bars.is_empty() {
        bail!("no bars");
    }
    Ok(())
}

/// `#` starts a comment, except inside quotes.
fn strip_comment(s: &str) -> &str {
    let mut quoted = false;
    for (i, c) in s.char_indices() {
        match c {
            '"' => quoted = !quoted,
            '#' if !quoted => return &s[..i],
            _ => {}
        }
    }
    s
}

fn parse_line(line: &str, ln: usize, doc: &mut Doc, bar: &mut Option<Bar>) -> Result<()> {
    let (word, rest) = match line.find(char::is_whitespace) {
        Some(i) => (&line[..i], line[i..].trim()),
        None => (line, ""),
    };
    // metadata: `title: ...` before the first part
    if let Some(k) = word.strip_suffix(':') {
        if META_KEYS.contains(&k) {
            if bar.is_some() || !doc.parts.is_empty() {
                bail!("metadata ({k}:) goes before the parts");
            }
            doc.meta.push((k.to_owned(), rest.to_owned()));
            return Ok(());
        }
    }
    match word {
        "part" => {
            if bar.is_some() {
                bail!("parts are declared before the first bar");
            }
            let mut it = rest.splitn(2, char::is_whitespace);
            let id = it.next().unwrap_or("").to_owned();
            if id.is_empty() || id.contains(['.', '/', ':']) {
                bail!("a part's id is a short name with no . / or :");
            }
            let (name, after) = quoted(it.next().unwrap_or(""))?;
            let mut part = Part {
                id,
                name,
                staves: 1,
                program: 1,
                sound: "keyboard.piano".into(),
                lang: None,
            };
            for opt in after.split_whitespace() {
                match opt.split_once('=') {
                    None if opt == "voice" => {
                        part.program = 54;
                        part.sound = "voice.vocals".into();
                    }
                    None if opt == "piano" => {
                        part.program = 1;
                        part.sound = "keyboard.piano".into();
                        part.staves = 2;
                    }
                    Some(("staves", n)) => part.staves = n.parse()?,
                    Some(("program", n)) => part.program = n.parse()?,
                    Some(("sound", s)) => part.sound = s.to_owned(),
                    Some(("lang", l)) => part.lang = Some(l.to_owned()),
                    _ => bail!("unknown part option {opt:?} (voice, piano, staves=, program=, sound=, lang=)"),
                }
            }
            if doc.part(&part.id).is_some() {
                bail!("part {} declared twice", part.id);
            }
            doc.parts.push(part);
        }
        "bar" => {
            if doc.parts.is_empty() {
                bail!("declare the parts before the first bar");
            }
            if let Some(b) = bar.take() {
                doc.bars.push(b);
            }
            let mut words = rest.split_whitespace();
            let number: i64 = words
                .next()
                .ok_or_else(|| anyhow!("bar needs its number"))?
                .parse()
                .context("bar number")?;
            let mut b = Bar {
                number,
                line: ln,
                ..Bar::default()
            };
            for w in words {
                match w {
                    "pickup" => b.pickup = true,
                    "short" => b.short = true,
                    "system" => b.new_system = true,
                    "page" => b.new_page = true,
                    _ => bail!("unknown bar option {w:?} (pickup, short, system, page)"),
                }
            }
            let expected = doc.bars.last().map(|p| p.number + 1);
            if let Some(e) = expected {
                if number != e {
                    bail!("bar {number} follows bar {}: expected bar {e}", e - 1);
                }
            } else if number != 0 && number != 1 {
                bail!("the first bar is 1 (or 0 for a pickup)");
            }
            *bar = Some(b);
        }
        "key" => {
            let mut w = rest.split_whitespace();
            let fifths: i8 = w
                .next()
                .ok_or_else(|| anyhow!("key needs its fifths, e.g. `key -2 major`"))?
                .parse()
                .context("key fifths (-7 to 7: flats negative)")?;
            if !(-7..=7).contains(&fifths) {
                bail!("key fifths run from -7 to 7");
            }
            let mode = w.next().unwrap_or("major").to_owned();
            if mode != "major" && mode != "minor" {
                bail!("mode is major or minor");
            }
            match bar {
                Some(b) => b.key = Some((fifths, mode)),
                None => doc.key = (fifths, mode),
            }
        }
        "time" => {
            let (a, b2) = rest
                .split_once('/')
                .ok_or_else(|| anyhow!("time is like 2/4"))?;
            let t = Time {
                beats: a.trim().parse()?,
                beat_type: b2.trim().parse()?,
            };
            match bar {
                Some(b) => b.time = Some(t),
                None => doc.time = Some(t),
            }
        }
        "clef" => {
            let mut w = rest.split_whitespace();
            let target = w
                .next()
                .ok_or_else(|| anyhow!("clef needs a staff, e.g. `clef P.2 bass`"))?;
            let (part, staff, _) = parse_target(target, doc)?;
            let clef = clef_named(w.next().ok_or_else(|| anyhow!("clef needs its name"))?)?;
            match bar {
                Some(b) => b.clefs.push((part, staff, clef)),
                None => doc.clefs.push((part, staff, clef)),
            }
        }
        "tempo" => {
            let t = parse_tempo(rest)?;
            match bar {
                Some(b) => b.tempo = Some(t),
                None => doc.tempo = Some(t),
            }
        }
        "jump" => {
            let b = bar
                .as_mut()
                .ok_or_else(|| anyhow!("jump goes inside a bar"))?;
            for w in rest.split_whitespace() {
                let j = Jump::named(w).ok_or_else(|| {
                    anyhow!(
                        "unknown jump {w:?} (segno, coda, to-coda, fine, ds, ds-al-coda, \
                         ds-al-fine, dc, dc-al-coda, dc-al-fine)"
                    )
                })?;
                b.jumps.push(j);
            }
        }
        "ending" => {
            let b = bar
                .as_mut()
                .ok_or_else(|| anyhow!("ending goes inside a bar"))?;
            let nums: Vec<u32> = rest
                .split(',')
                .map(|n| n.trim().parse::<u32>())
                .collect::<Result<_, _>>()
                .map_err(|_| anyhow!("ending is its numbers, e.g. `ending 1` or `ending 1,2`"))?;
            if nums.contains(&0) {
                bail!("ending numbers start at 1");
            }
            b.ending = Some(
                nums.iter()
                    .map(u32::to_string)
                    .collect::<Vec<_>>()
                    .join(", "),
            );
        }
        "barline" => {
            let b = bar
                .as_mut()
                .ok_or_else(|| anyhow!("barline goes inside a bar"))?;
            for w in rest.split_whitespace() {
                match w {
                    "final" => b.right = Some("final"),
                    "double" => b.right = Some("double"),
                    "repeat-end" => b.right = Some("repeat-end"),
                    "repeat-start" => b.left = Some("repeat-start"),
                    _ => bail!("unknown barline {w:?} (final, double, repeat-start, repeat-end)"),
                }
            }
        }
        _ => {
            // `TARGET: tokens` or `TARGET lyrics[N]: tokens`
            let colon = line
                .find(':')
                .ok_or_else(|| anyhow!("unknown line (a voice line is `V: ...`)"))?;
            let head = line[..colon].trim();
            let body = line[colon + 1..].trim();
            let b = bar
                .as_mut()
                .ok_or_else(|| anyhow!("music goes inside a bar (`bar 1`)"))?;
            if let Some((target, verse)) = head.split_once(char::is_whitespace) {
                let verse = verse.trim();
                let n: u32 = match verse.strip_prefix("lyrics") {
                    Some("") => 1,
                    Some(n) => n.parse().context("verse number after lyrics")?,
                    None => bail!("expected `{target} lyrics:` or `{target} lyrics2:`"),
                };
                let (part, staff, voice) = parse_target(target, doc)?;
                let tokens = body.split_whitespace().map(str::to_owned).collect();
                if b.lyrics
                    .insert((part, staff, voice, n), (tokens, ln))
                    .is_some()
                {
                    bail!("two lyrics lines for {target} verse {n} in one bar");
                }
            } else {
                let key = parse_target(head, doc)?;
                if b.voices.contains_key(&key) {
                    bail!("two lines for {head} in one bar");
                }
                let items = parse_music(body, ln, &mut doc.notes)?;
                b.voices.insert(key, items);
            }
        }
    }
    Ok(())
}

fn lex(body: &str) -> Result<Vec<String>> {
    let mut out = Vec::new();
    let chars: Vec<char> = body.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i].is_whitespace() {
            i += 1;
            continue;
        }
        let start = i;
        let mut depth = 0;
        let mut quoted = false;
        while i < chars.len() {
            let c = chars[i];
            if c == '"' {
                quoted = !quoted;
            } else if !quoted && c == '<' && (i == start || chars[i - 1] == ':') {
                depth += 1;
            } else if !quoted && c == '>' && depth > 0 && !(i > 0 && chars[i - 1] == '-') {
                depth -= 1;
            } else if !quoted && depth == 0 && c.is_whitespace() {
                break;
            }
            i += 1;
        }
        if quoted {
            bail!("unclosed quote");
        }
        out.push(chars[start..i].iter().collect());
    }
    Ok(out)
}

fn parse_pitch(s: &str) -> Result<Pitch> {
    let mut cs = s.chars().peekable();
    let step = cs
        .next()
        .filter(|c| ('a'..='g').contains(c))
        .ok_or_else(|| anyhow!("{s:?} is not a pitch (a pitch is like bf4, fs5, c4)"))?;
    let mut alter = 0i8;
    while let Some(&c) = cs.peek() {
        match c {
            's' => alter += 1,
            'f' => alter -= 1,
            'n' => {}
            _ => break,
        }
        cs.next();
    }
    let mut digits = String::new();
    while let Some(&c) = cs.peek() {
        if c.is_ascii_digit() {
            digits.push(c);
            cs.next();
        } else {
            break;
        }
    }
    if digits.is_empty() {
        bail!("{s:?} has no octave (c4 is middle C)");
    }
    let mut force = None;
    let mut tie = false;
    for c in cs {
        match c {
            '!' => force = Some(false),
            '?' => force = Some(true),
            '~' => tie = true,
            _ => bail!("{s:?}: unexpected {c:?} after the pitch"),
        }
    }
    Ok(Pitch {
        step: step.to_ascii_uppercase(),
        alter,
        octave: digits.parse()?,
        force,
        tie,
    })
}

const DYNAMICS: &[&str] = &[
    "pppp", "ppp", "pp", "p", "mp", "mf", "f", "ff", "fff", "ffff", "sf", "sfz", "sfp", "fp", "fz",
    "rfz", "rf", "sffz", "mfp", "pf", "sfpp",
];

fn parse_music(body: &str, ln: usize, notes: &mut Vec<NoteEv>) -> Result<Vec<Item>> {
    let mut items = Vec::new();
    let mut base: Option<(u32, u32)> = None;
    let mut tuplet: Option<(u32, u32)> = None;
    let mut tuplet_first = false;
    let mut last_in_tuplet: Option<usize> = None;
    let mut beam_group = 0u32;
    let mut in_manual: Option<u32> = None;
    for tok in lex(body)? {
        let t = tok.as_str();
        // tuplets: `3:2{` ... `}`
        if let Some(r) = t.strip_suffix('{') {
            let (a, n) = r
                .split_once(':')
                .ok_or_else(|| anyhow!("a tuplet opens like 3:2{{"))?;
            if tuplet.is_some() {
                bail!("tuplets do not nest here");
            }
            tuplet = Some((a.parse()?, n.parse()?));
            tuplet_first = true;
            last_in_tuplet = None;
            continue;
        }
        if t == "}" {
            if tuplet.take().is_none() {
                bail!("`}}` with no tuplet open");
            }
            let last = last_in_tuplet.ok_or_else(|| anyhow!("an empty tuplet"))?;
            if let Some(tp) = notes[last].tuplet.as_mut() {
                tp.3 = true;
            }
            continue;
        }
        if let Some(d) = t.strip_prefix('\\') {
            let kind = match d {
                "<" => DirKind::Wedge("crescendo"),
                ">" => DirKind::Wedge("diminuendo"),
                "!" => DirKind::Wedge("stop"),
                _ if DYNAMICS.contains(&d) => DirKind::Dynamic(d.to_owned()),
                _ => match d.strip_prefix("clef:") {
                    Some(c) => DirKind::Clef(clef_named(c)?),
                    None => {
                        bail!("unknown mark \\{d} (dynamics like \\p, \\< \\> \\!, \\clef:bass)")
                    }
                },
            };
            items.push(Item::Dir(DirEv { kind, at: Q::ZERO }));
            continue;
        }
        if let Some(w) = t.strip_prefix('^').or_else(|| t.strip_prefix('_')) {
            if w.starts_with('"') {
                let (text, rest) = quoted(w)?;
                if !rest.is_empty() {
                    bail!("text after the closing quote of {t}");
                }
                items.push(Item::Dir(DirEv {
                    kind: DirKind::Words {
                        text,
                        above: t.starts_with('^'),
                    },
                    at: Q::ZERO,
                }));
                continue;
            }
        }
        let mut s = t;
        let mut grace = None;
        if let Some(r) = s.strip_prefix("gs:") {
            grace = Some(true);
            s = r;
        } else if let Some(r) = s.strip_prefix("g:") {
            grace = Some(false);
            s = r;
        }
        // the body: chord, rest or pitch, up to the duration's slash
        let (head, tail) = if s.starts_with('<') {
            let end = s.find('>').ok_or_else(|| anyhow!("unclosed chord {t}"))?;
            (&s[..=end], &s[end + 1..])
        } else {
            let end = s.find(['/', '(', ')', '-', '[', ']']).unwrap_or(s.len());
            // a pitch's own ! ? ~ stay with it; `~` after the duration is the note's
            (&s[..end], &s[end..])
        };
        let kind = if head.starts_with('<') {
            let inner = &head[1..head.len() - 1];
            let ps: Vec<Pitch> = inner
                .split_whitespace()
                .map(parse_pitch)
                .collect::<Result<_>>()?;
            if ps.len() < 2 {
                bail!("a chord {t} needs two pitches or more");
            }
            Kind::Pitches(ps)
        } else if head == "r" {
            Kind::Rest
        } else if head == "R" {
            Kind::BarRest
        } else if head == "s" {
            Kind::Space
        } else {
            Kind::Pitches(vec![parse_pitch(head)?])
        };
        // duration
        let mut rest = tail;
        let mut own: Option<(u32, u32)> = None;
        if let Some(r) = rest.strip_prefix('/') {
            let digits: String = r.chars().take_while(|c| c.is_ascii_digit()).collect();
            let after = &r[digits.len()..];
            let dots = after.chars().take_while(|&c| c == '.').count() as u32;
            let b: u32 = digits.parse().context("duration after /")?;
            if ![1, 2, 4, 8, 16, 32, 64].contains(&b) {
                bail!("{t}: a duration is /1 /2 /4 /8 /16 /32 or /64");
            }
            own = Some((b, dots));
            rest = &after[dots as usize..];
        } else if grace.is_some() {
            bail!("{t}: a grace note gives its own duration (like g:d5/16)");
        } else if kind == Kind::BarRest {
            // R takes the bar's length later
        } else if base.is_none() {
            bail!("{t}: the line's first note needs its duration (like /8)");
        }
        // a grace note's value is its own and leaves the line's running one
        if grace.is_none() && own.is_some() {
            base = own;
        }
        let (b, dots) = own.or(base).unwrap_or((1, 0));
        let mut ev = NoteEv {
            kind,
            base: b,
            dots,
            tuplet: None,
            grace,
            slur_starts: 0,
            slur_stops: 0,
            slur_start_nums: Vec::new(),
            slur_stop_nums: Vec::new(),
            articulations: Vec::new(),
            dur: Q::ZERO,
            onset: Q::ZERO,
            tie_stop: Vec::new(),
            lyrics: BTreeMap::new(),
            beams: Vec::new(),
            manual_beam: in_manual,
            stem: None,
            accidentals: Vec::new(),
            line: ln,
        };
        // suffixes
        let mut cs = rest;
        let mut ends_manual = false;
        while !cs.is_empty() {
            if let Some(r) = cs.strip_prefix('~') {
                if let Kind::Pitches(ps) = &mut ev.kind {
                    for p in ps {
                        p.tie = true;
                    }
                } else {
                    bail!("{t}: a rest cannot be tied");
                }
                cs = r;
            } else if let Some(r) = cs.strip_prefix('(') {
                ev.slur_starts += 1;
                cs = r;
            } else if let Some(r) = cs.strip_prefix(')') {
                ev.slur_stops += 1;
                cs = r;
            } else if let Some(r) = cs.strip_prefix('[') {
                if in_manual.is_some() {
                    bail!("{t}: a beam group is already open");
                }
                beam_group += 1;
                in_manual = Some(beam_group);
                ev.manual_beam = in_manual;
                cs = r;
            } else if let Some(r) = cs.strip_prefix(']') {
                if in_manual.is_none() {
                    bail!("{t}: `]` with no beam group open");
                }
                ends_manual = true;
                cs = r;
            } else if let Some(r) = cs.strip_prefix('-') {
                let (name, len) = match r.chars().next() {
                    Some('.') => ("staccato", 1),
                    Some('>') => ("accent", 1),
                    Some('_') => ("tenuto", 1),
                    Some('^') => ("strong-accent", 1),
                    Some('\'') => ("staccatissimo", 1),
                    Some(c) if c.is_ascii_alphabetic() => {
                        let w: String = r.chars().take_while(|c| c.is_ascii_alphabetic()).collect();
                        // a turn with an accidental printed under it (its lower note) or over it (its upper)
                        let turn_mark = match w.as_str() {
                            "turnsharp" => Some("below:sharp"),
                            "turnflat" => Some("below:flat"),
                            "turnnatural" => Some("below:natural"),
                            "sharpturn" => Some("above:sharp"),
                            "flatturn" => Some("above:flat"),
                            "naturalturn" => Some("above:natural"),
                            _ => None,
                        };
                        if let Some(mark) = turn_mark {
                            ev.articulations.push(format!("accidental-mark:{mark}"));
                        }
                        let n = match w.as_str() {
                            "fermata" => "fermata",
                            "tr" => "trill-mark",
                            "turn" => "turn",
                            _ if turn_mark.is_some() => "turn",
                            "mordent" => "mordent",
                            "prall" => "inverted-mordent",
                            "arp" => "arpeggiate",
                            "breath" => "breath-mark",
                            _ => bail!("{t}: unknown mark -{w} (-. -> -_ -^ -' -fermata -tr -turn -turnsharp -turnflat -turnnatural -sharpturn -flatturn -naturalturn -mordent -prall -arp -breath)"),
                        };
                        (n, w.len())
                    }
                    _ => bail!("{t}: `-` must be followed by a mark"),
                };
                // one turn, however many accidentals it carries
                if !(name == "turn" && ev.articulations.iter().any(|a| a == "turn")) {
                    ev.articulations.push(name.to_owned());
                }
                cs = &r[len..];
            } else {
                bail!("{t}: cannot read {cs:?}");
            }
        }
        if let Some((a, n)) = tuplet {
            ev.tuplet = Some((a, n, tuplet_first, false));
            tuplet_first = false;
        }
        let idx = notes.len();
        if tuplet.is_some() {
            last_in_tuplet = Some(idx);
        }
        notes.push(ev);
        items.push(Item::Note(idx));
        if ends_manual {
            in_manual = None;
        }
    }
    if tuplet.is_some() {
        bail!("a tuplet is still open at the end of the line");
    }
    if in_manual.is_some() {
        bail!("a beam group is still open at the end of the line");
    }
    Ok(items)
}

/// The note value (and dots) that lasts `d`, if one does.
fn spell(d: Q) -> Option<(u32, u32)> {
    [1, 2, 4, 8, 16, 32, 64]
        .iter()
        .flat_map(|&b| (0..3).map(move |dots| (b, dots)))
        .find(|&(b, dots)| written(b, dots) == d)
}

fn written(base: u32, dots: u32) -> Q {
    let mut d = Q::new(4, base as i64);
    let mut add = d;
    for _ in 0..dots {
        add = add.mul(Q::new(1, 2));
        d = d.add(add);
    }
    d
}

fn check_and_place(doc: &mut Doc, warnings: &mut Vec<String>) -> Result<()> {
    let mut time = doc
        .time
        .ok_or_else(|| anyhow!("no time signature (`time 2/4` before the first bar)"))?;
    let mut key = doc.key.0;
    // pending ties per voice: pitches tied out of the last note
    let mut ties: HashMap<VoiceKey, (Vec<PitchKey>, i64)> = HashMap::new();
    let mut slurs: HashMap<VoiceKey, (i64, i64)> = HashMap::new();
    // per voice the numbers of its open slurs (innermost last), per part
    // the numbers in use
    let mut slur_nums: HashMap<VoiceKey, Vec<u8>> = HashMap::new();
    let mut part_nums: HashMap<String, Vec<u8>> = HashMap::new();
    let mut wedges: HashMap<(String, u8), (Option<&'static str>, i64)> = HashMap::new();
    // lyrics: per (part, staff, voice, verse): the note carrying the last
    // syllable, and whether that syllable continues
    let mut lyric_state: LyricState = HashMap::new();
    let last = doc.bars.len() - 1;
    for bi in 0..doc.bars.len() {
        if let Some(t) = doc.bars[bi].time {
            time = t;
        }
        if let Some((k, _)) = &doc.bars[bi].key {
            key = *k;
        }
        let bar_len = time.length();
        let number = doc.bars[bi].number;
        let pickup = doc.bars[bi].pickup;
        let short = doc.bars[bi].short;
        let mut lengths: Vec<(VoiceKey, Q)> = Vec::new();
        let keys: Vec<VoiceKey> = doc.bars[bi].voices.keys().cloned().collect();
        for vk in &keys {
            let items = doc.bars[bi].voices.get_mut(vk).unwrap();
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
                        if let Some((a, nn, _, _)) = ev.tuplet {
                            d = d.mul(Q::new(nn as i64, a as i64));
                        }
                        ev.dur = d;
                        pos = pos.add(d);
                    }
                }
            }
            let _ = pending_dirs;
            lengths.push((vk.clone(), pos));
        }
        // every voice the same length, and the bar's
        let want = if pickup || short {
            lengths.first().map(|l| l.1).unwrap_or(bar_len)
        } else {
            bar_len
        };
        for (vk, len) in &lengths {
            if *len != want {
                let who = format!("{}.{}/{}", vk.0, vk.1, vk.2);
                if pickup || short {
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
                    let idx = doc.notes.len();
                    doc.notes.push(NoteEv {
                        kind: if pickup || short {
                            Kind::Rest
                        } else {
                            Kind::BarRest
                        },
                        base: 4,
                        dots: 0,
                        tuplet: None,
                        grace: None,
                        slur_starts: 0,
                        slur_stops: 0,
                        slur_start_nums: Vec::new(),
                        slur_stop_nums: Vec::new(),
                        articulations: Vec::new(),
                        dur: want,
                        onset: Q::ZERO,
                        tie_stop: Vec::new(),
                        lyrics: BTreeMap::new(),
                        beams: Vec::new(),
                        manual_beam: None,
                        stem: None,
                        accidentals: Vec::new(),
                        line: doc.bars[bi].line,
                    });
                    if pickup || short {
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
        // ties and slurs, per voice in order
        let keys: Vec<VoiceKey> = doc.bars[bi].voices.keys().cloned().collect();
        for vk in &keys {
            let items = doc.bars[bi].voices[vk].clone();
            for item in &items {
                let Item::Note(n) = item else { continue };
                let ev = &mut doc.notes[*n];
                // a grace note takes no part in ties, but its slurs count
                let pend = if ev.grace.is_some() {
                    None
                } else {
                    ties.remove(vk)
                };
                if let Kind::Pitches(ps) = &ev.kind {
                    if let Some((want_p, from_bar)) = pend {
                        for w in &want_p {
                            if !ps.iter().any(|p| p.key() == *w) {
                                bail!(
                                    "bar {number}, line {}: the tie from bar {from_bar} wants {} next, and this note is {}",
                                    ev.line,
                                    pitch_name(*w),
                                    ps.iter().map(|p| p.name()).collect::<Vec<_>>().join(" ")
                                );
                            }
                        }
                        ev.tie_stop = want_p;
                    }
                    let out: Vec<_> = ps.iter().filter(|p| p.tie).map(|p| p.key()).collect();
                    if !out.is_empty() && ev.grace.is_none() {
                        ties.insert(vk.clone(), (out, number));
                    }
                } else if ev.kind != Kind::Space {
                    if let Some((_, from_bar)) = pend {
                        bail!(
                            "bar {number}, line {}: a tie from bar {from_bar} ends on a rest",
                            ev.line
                        );
                    }
                } else if let Some(p) = pend {
                    ties.insert(vk.clone(), p);
                }
                let s = slurs.entry(vk.clone()).or_insert((0, number));
                s.0 -= ev.slur_stops as i64;
                if s.0 < 0 {
                    bail!(
                        "bar {number}, line {}: a slur ends that never began",
                        ev.line
                    );
                }
                if ev.slur_starts > 0 && s.0 == 0 {
                    s.1 = number;
                }
                s.0 += ev.slur_starts as i64;
                let open = slur_nums.entry(vk.clone()).or_default();
                let used = part_nums.entry(vk.0.clone()).or_default();
                for _ in 0..ev.slur_stops {
                    let n = open.pop().expect("checked above");
                    used.retain(|&u| u != n);
                    ev.slur_stop_nums.push(n);
                }
                for _ in 0..ev.slur_starts {
                    let n = (1..=16u8)
                        .find(|k| !used.contains(k))
                        .ok_or_else(|| anyhow!("bar {number}: more than 16 slurs open at once"))?;
                    used.push(n);
                    open.push(n);
                    ev.slur_start_nums.push(n);
                }
            }
            for item in &items {
                if let Item::Dir(DirEv {
                    kind: DirKind::Wedge(w),
                    ..
                }) = item
                {
                    let e = wedges.entry((vk.0.clone(), vk.1)).or_insert((None, number));
                    match (*w, e.0) {
                        ("stop", None) => bail!("bar {number}: \\! closes no hairpin on {}.{}", vk.0, vk.1),
                        ("stop", Some(_)) => e.0 = None,
                        (_, Some(_)) => bail!("bar {number}: a hairpin opens on {}.{} while one from bar {} is open (close it with \\!)", vk.0, vk.1, e.1),
                        (w, None) => *e = (Some(w), number),
                    }
                }
            }
        }
        place_accidentals(doc, bi, key)?;
        place_beams(doc, bi, time);
        place_stems(doc, bi);
        place_lyrics(doc, bi, &mut lyric_state, warnings)?;
    }
    if let Some((vk, (p, b))) = ties.into_iter().next() {
        bail!(
            "a tie on {} in {}.{}/{} from bar {b} never lands",
            pitch_name(p[0]),
            vk.0,
            vk.1,
            vk.2
        );
    }
    for (vk, (open, b)) in slurs {
        if open > 0 {
            bail!(
                "a slur in {}.{}/{} from bar {b} never ends",
                vk.0,
                vk.1,
                vk.2
            );
        }
    }
    for ((p, s), (w, b)) in wedges {
        if w.is_some() {
            bail!("a hairpin on {p}.{s} from bar {b} is never closed (\\!)");
        }
    }
    Ok(())
}

fn pitch_name(k: (char, i8, i8)) -> String {
    Pitch {
        step: k.0,
        alter: k.1,
        octave: k.2,
        force: None,
        tie: false,
    }
    .name()
}

/// The alteration the key gives a step.
fn key_alter(fifths: i8, step: char) -> i8 {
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
fn place_accidentals(doc: &mut Doc, bi: usize, fifths: i8) -> Result<()> {
    let mut by_staff: BTreeMap<(String, u8), Vec<usize>> = BTreeMap::new();
    for (vk, items) in &doc.bars[bi].voices {
        for it in items {
            if let Item::Note(n) = it {
                by_staff.entry((vk.0.clone(), vk.1)).or_default().push(*n);
            }
        }
    }
    for (_, mut ns) in by_staff {
        ns.sort_by(|a, b| {
            let (x, y) = (&doc.notes[*a], &doc.notes[*b]);
            let o = x.onset.n * y.onset.d - y.onset.n * x.onset.d;
            o.cmp(&0)
                .then_with(|| y.grace.is_some().cmp(&x.grace.is_some()))
                .then(a.cmp(b))
        });
        let mut state: HashMap<(char, i8), i8> = HashMap::new();
        for n in ns {
            let ev = &mut doc.notes[n];
            let Kind::Pitches(ps) = &ev.kind else {
                continue;
            };
            let mut accs = Vec::new();
            let mut sets = Vec::new();
            for p in ps {
                let line = (p.step, p.octave);
                let now = state
                    .get(&line)
                    .copied()
                    .unwrap_or_else(|| key_alter(fifths, p.step));
                let tied_over = ev.tie_stop.contains(&p.key());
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
            ev.accidentals = accs;
        }
    }
    Ok(())
}

fn beams_of(base: u32) -> usize {
    match base {
        8 => 1,
        16 => 2,
        32 => 3,
        64 => 4,
        _ => 0,
    }
}

/// Beams by the beat: eighths and shorter in one beam group of the time
/// signature, broken by rests, a group given by `[` `]` kept as written;
/// grace notes beam among themselves.
fn place_beams(doc: &mut Doc, bi: usize, time: Time) {
    let group = time.beam_group();
    for items in doc.bars[bi].voices.values() {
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
                let g_end = Q::new(g * group.n, group.d).add(group);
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
                doc.notes[n].beams = std::mem::take(&mut marks[k]);
            }
        }
    }
}

/// Two voices on a staff: the first's stems up, the second's down.
fn place_stems(doc: &mut Doc, bi: usize) {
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
                doc.notes[*n].stem = Some(if up { "up" } else { "down" });
            }
        }
    }
}

fn place_lyrics(
    doc: &mut Doc,
    bi: usize,
    state: &mut LyricState,
    _warnings: &mut Vec<String>,
) -> Result<()> {
    let number = doc.bars[bi].number;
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
                        Kind::Pitches(ps) => ps.iter().any(|p| !ev.tie_stop.contains(&p.key())),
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
                    let cont = tok.ends_with('-');
                    let text = tok.trim_end_matches('-');
                    if text.is_empty() {
                        bail!("bar {number}, line {ln}: a lyric token {tok:?} has no letters");
                    }
                    let syllabic = match (st.1, cont) {
                        (false, false) => "single",
                        (false, true) => "begin",
                        (true, true) => "middle",
                        (true, false) => "end",
                    };
                    doc.notes[n].lyrics.insert(
                        verse,
                        Lyric {
                            text: straight_apostrophes(text),
                            syllabic,
                            extend: false,
                        },
                    );
                    *st = (Some(n), cont);
                }
            }
        }
    }
    Ok(())
}

/// A syllable with its apostrophes straight: the right single quote and
/// the modifier letter apostrophe (`s’io`, what an OCR or a model copying
/// it writes) become `'`, so a transcription spells them one way whatever
/// it was read from.
fn straight_apostrophes(s: &str) -> String {
    s.replace(['\u{2019}', '\u{02BC}'], "'")
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn type_name(base: u32) -> &'static str {
    match base {
        1 => "whole",
        2 => "half",
        4 => "quarter",
        8 => "eighth",
        16 => "16th",
        32 => "32nd",
        _ => "64th",
    }
}

fn lcm(a: i64, b: i64) -> i64 {
    a / gcd(a, b) * b
}

fn write(doc: &Doc) -> Result<String> {
    let divisions = doc
        .notes
        .iter()
        .map(|n| n.dur.d)
        .chain(doc.notes.iter().map(|n| n.onset.d))
        .fold(1, lcm);
    let dur = |q: Q| -> i64 { q.n * (divisions / q.d) };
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
        let _ = writeln!(
            x,
            "      <midi-instrument id=\"{id}-I1\"><midi-channel>{}</midi-channel><midi-program>{}</midi-program></midi-instrument>",
            pi + 1,
            p.program
        );
        x.push_str("    </score-part>\n");
    }
    x.push_str("  </part-list>\n");

    for (pi, p) in doc.parts.iter().enumerate() {
        let _ = writeln!(x, "  <part id=\"P{}\">", pi + 1);
        for (bi, bar) in doc.bars.iter().enumerate() {
            let implicit = if bar.pickup { " implicit=\"yes\"" } else { "" };
            let _ = writeln!(x, "    <measure number=\"{}\"{implicit}>", bar.number);
            if bar.new_page {
                x.push_str("      <print new-page=\"yes\"/>\n");
            } else if bar.new_system {
                x.push_str("      <print new-system=\"yes\"/>\n");
            }
            // an ending starts where the bar before is in no ending or another,
            // and ends where the bar after is
            let ending_starts =
                bar.ending.is_some() && (bi == 0 || doc.bars[bi - 1].ending != bar.ending);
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
            if bi == 0 {
                let _ = write!(attrs, "<divisions>{divisions}</divisions>");
            }
            let key = if bi == 0 {
                Some(bar.key.clone().unwrap_or(doc.key.clone()))
            } else {
                bar.key.clone()
            };
            if let Some((f, m)) = key {
                let _ = write!(attrs, "<key><fifths>{f}</fifths><mode>{m}</mode></key>");
            }
            let time = if bi == 0 {
                bar.time.or(doc.time)
            } else {
                bar.time
            };
            if let Some(t) = time {
                let _ = write!(
                    attrs,
                    "<time><beats>{}</beats><beat-type>{}</beat-type></time>",
                    t.beats, t.beat_type
                );
            }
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
                        .or(Some(if p.staves > 1 && st == 2 {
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
            if !attrs.is_empty() {
                let _ = writeln!(x, "      <attributes>{attrs}</attributes>");
            }
            // the signs on the first part (the score's structure is the first part's)
            if pi == 0 {
                for j in bar.jumps.iter().filter(|j| j.at_start()) {
                    x.push_str(&j.xml());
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
                    let sound = bpm
                        .map(|(_, q)| format!("<sound tempo=\"{}\"/>", trim_float(q)))
                        .unwrap_or_default();
                    let _ = writeln!(
                        x,
                        "      <direction placement=\"above\"><direction-type><words font-weight=\"bold\">{}</words></direction-type>{}{sound}</direction>",
                        esc(&words),
                        if p.staves > 1 { "<staff>1</staff>" } else { "" }
                    );
                }
            }
            let voices: Vec<(&VoiceKey, &Vec<Item>)> =
                bar.voices.iter().filter(|(k, _)| k.0 == p.id).collect();
            let mut first = true;
            for (vk, items) in voices {
                let mv = (vk.1 as u32 - 1) * 4 + vk.2 as u32;
                let staff = if p.staves > 1 { Some(vk.1) } else { None };
                let total: Q = items.iter().fold(Q::ZERO, |a, i| match i {
                    Item::Note(n) => a.add(doc.notes[*n].dur),
                    _ => a,
                });
                if !first {
                    // back to the bar's start for the next voice
                    let prev_total = bar_length_of(doc, bar, p);
                    let _ = writeln!(
                        x,
                        "      <backup><duration>{}</duration></backup>",
                        dur(prev_total)
                    );
                }
                first = false;
                let mut pos = Q::ZERO;
                for it in items {
                    match it {
                        Item::Dir(d) => {
                            if d.at != pos {
                                bail!("internal: a mark out of place");
                            }
                            write_dir(&mut x, d, mv, staff);
                        }
                        Item::Note(n) => {
                            let ev = &doc.notes[*n];
                            write_note(&mut x, ev, mv, staff, &dur, p.lang.as_deref())?;
                            pos = pos.add(ev.dur);
                        }
                    }
                }
                if pos.lt(total) {
                    bail!("internal: a voice short of its length");
                }
            }
            if pi == 0 {
                for j in bar.jumps.iter().filter(|j| !j.at_start()) {
                    x.push_str(&j.xml());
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
        }
        x.push_str("  </part>\n");
    }
    x.push_str("</score-partwise>\n");
    Ok(x)
}

/// What one voice of the bar lasts (all voices last the same, checked).
fn bar_length_of(doc: &Doc, bar: &Bar, p: &Part) -> Q {
    bar.voices
        .iter()
        .find(|(k, _)| k.0 == p.id)
        .map(|(_, items)| {
            items.iter().fold(Q::ZERO, |a, i| match i {
                Item::Note(n) => a.add(doc.notes[*n].dur),
                _ => a,
            })
        })
        .unwrap_or(Q::ZERO)
}

fn trim_float(v: f64) -> String {
    let s = format!("{v:.2}");
    s.trim_end_matches('0').trim_end_matches('.').to_owned()
}

fn clef_xml(c: Clef, number: Option<u8>) -> String {
    let n = number
        .map(|n| format!(" number=\"{n}\""))
        .unwrap_or_default();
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

fn write_dir(x: &mut String, d: &DirEv, mv: u32, staff: Option<u8>) {
    let st = staff
        .map(|s| format!("<staff>{s}</staff>"))
        .unwrap_or_default();
    let vo = format!("<voice>{mv}</voice>");
    match &d.kind {
        DirKind::Dynamic(dy) => {
            let _ = writeln!(
                x,
                "      <direction placement=\"below\"><direction-type><dynamics><{dy}/></dynamics></direction-type>{vo}{st}</direction>"
            );
        }
        DirKind::Wedge(w) => {
            let _ = writeln!(
                x,
                "      <direction placement=\"below\"><direction-type><wedge type=\"{w}\"/></direction-type>{vo}{st}</direction>"
            );
        }
        DirKind::Words { text, above } => {
            let pl = if *above { "above" } else { "below" };
            let _ = writeln!(
                x,
                "      <direction placement=\"{pl}\"><direction-type><words font-style=\"italic\">{}</words></direction-type>{vo}{st}</direction>",
                esc(text)
            );
        }
        DirKind::Clef(c) => {
            let _ = writeln!(x, "      <attributes>{}</attributes>", clef_xml(*c, staff));
        }
    }
}

fn write_note(
    x: &mut String,
    ev: &NoteEv,
    mv: u32,
    staff: Option<u8>,
    dur: &dyn Fn(Q) -> i64,
    lang: Option<&str>,
) -> Result<()> {
    let st = staff
        .map(|s| format!("<staff>{s}</staff>"))
        .unwrap_or_default();
    match &ev.kind {
        Kind::Space => {
            let _ = writeln!(
                x,
                "      <forward><duration>{}</duration><voice>{mv}</voice>{st}</forward>",
                dur(ev.dur)
            );
            return Ok(());
        }
        Kind::BarRest => {
            let _ = writeln!(
                x,
                "      <note><rest measure=\"yes\"/><duration>{}</duration><voice>{mv}</voice>{st}</note>",
                dur(ev.dur)
            );
            return Ok(());
        }
        _ => {}
    }
    let pitches: Vec<Option<&Pitch>> = match &ev.kind {
        Kind::Pitches(ps) => ps.iter().map(Some).collect(),
        _ => vec![None],
    };
    for (k, p) in pitches.iter().enumerate() {
        let mut s = String::from("      <note>");
        if let Some(sl) = ev.grace {
            s.push_str(if sl {
                "<grace slash=\"yes\"/>"
            } else {
                "<grace/>"
            });
        }
        if k > 0 {
            s.push_str("<chord/>");
        }
        match p {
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
            None => s.push_str("<rest/>"),
        }
        if ev.grace.is_none() {
            let _ = write!(s, "<duration>{}</duration>", dur(ev.dur));
        }
        let (tie_start, tie_stop) = match p {
            Some(p) => (p.tie, ev.tie_stop.contains(&p.key())),
            None => (false, false),
        };
        if tie_stop {
            s.push_str("<tie type=\"stop\"/>");
        }
        if tie_start {
            s.push_str("<tie type=\"start\"/>");
        }
        let _ = write!(s, "<voice>{mv}</voice><type>{}</type>", type_name(ev.base));
        for _ in 0..ev.dots {
            s.push_str("<dot/>");
        }
        if let Some(Some((alter, paren))) = ev.accidentals.get(k) {
            let name = match alter {
                -2 => "flat-flat",
                -1 => "flat",
                1 => "sharp",
                2 => "double-sharp",
                _ => "natural",
            };
            let par = if *paren { " parentheses=\"yes\"" } else { "" };
            let _ = write!(s, "<accidental{par}>{name}</accidental>");
        }
        if let Some((a, n, _, _)) = ev.tuplet {
            let _ = write!(
                s,
                "<time-modification><actual-notes>{a}</actual-notes><normal-notes>{n}</normal-notes></time-modification>"
            );
        }
        if let Some(stem) = ev.stem {
            if p.is_some() {
                let _ = write!(s, "<stem>{stem}</stem>");
            }
        }
        s.push_str(&st);
        if k == 0 {
            for (lvl, b) in ev.beams.iter().enumerate() {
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
        if k == 0 {
            if let Some((_, _, first, last)) = ev.tuplet {
                if first {
                    no.push_str("<tuplet type=\"start\" bracket=\"no\"/>");
                }
                if last {
                    no.push_str("<tuplet type=\"stop\"/>");
                }
            }
            for n in &ev.slur_stop_nums {
                let _ = write!(no, "<slur type=\"stop\" number=\"{n}\"/>");
            }
            for n in &ev.slur_start_nums {
                let _ = write!(no, "<slur type=\"start\" number=\"{n}\"/>");
            }
            let arts: Vec<&str> = ev
                .articulations
                .iter()
                .map(String::as_str)
                .filter(|a| {
                    [
                        "staccato",
                        "accent",
                        "tenuto",
                        "strong-accent",
                        "staccatissimo",
                        "breath-mark",
                    ]
                    .contains(a)
                })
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
                .filter(|a| ["trill-mark", "turn", "mordent", "inverted-mordent"].contains(a))
                .collect();
            if !orns.is_empty() {
                no.push_str("<ornaments>");
                // an accidental-mark belongs to the ornament before it: the turn's go right after the turn
                for a in orns {
                    let _ = write!(no, "<{a}/>");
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
        }
        if ev.articulations.iter().any(|a| a == "arpeggiate") && p.is_some() {
            no.push_str("<arpeggiate/>");
        }
        if !no.is_empty() {
            let _ = write!(s, "<notations>{no}</notations>");
        }
        if k == 0 {
            for (verse, l) in &ev.lyrics {
                let lang = lang
                    .map(|l| format!(" xml:lang=\"{l}\""))
                    .unwrap_or_default();
                let _ = write!(s, "<lyric number=\"{verse}\"{lang}>");
                let parts: Vec<&str> = l.text.split('_').collect();
                for (i, t) in parts.iter().enumerate() {
                    if i > 0 {
                        s.push_str("<elision>\u{203F}</elision>");
                    } else {
                        let _ = write!(s, "<syllabic>{}</syllabic>", l.syllabic);
                    }
                    let _ = write!(s, "<text>{}</text>", esc(t));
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

#[cfg(test)]
mod tests {
    use super::*;

    const HEAD: &str = "title: Test\ncomposer: Nobody\npart V \"Voice\" voice lang=it\npart P \"Piano\" piano\nkey -2 major\ntime 2/4\n";

    fn ok(body: &str) -> String {
        compile(&format!("{HEAD}{body}"))
            .map(|c| c.musicxml)
            .unwrap_or_else(|e| panic!("{e:#}"))
    }

    fn err(body: &str) -> String {
        match compile(&format!("{HEAD}{body}")) {
            Ok(_) => panic!("compiled"),
            Err(e) => format!("{e:#}"),
        }
    }

    #[test]
    fn jumps_and_endings_play_in_their_order() {
        let bar = |n: u32, extra: &str| format!("bar {n}\n{extra}V: R\nP.1: R\nP.2: R\n");
        // 1 |: 2 [1. 3 :|] [2. 4] segno 5, To Coda 6, D.S. al Coda 7 || coda 8, 9
        let body = [
            bar(1, ""),
            bar(2, "barline repeat-start\n"),
            bar(3, "ending 1\nbarline repeat-end\n"),
            bar(4, "ending 2\n"),
            bar(5, "jump segno\n"),
            bar(6, "jump to-coda\n"),
            bar(7, "jump ds-al-coda\nbarline double\n"),
            bar(8, "jump coda\n"),
            bar(9, "barline final\n"),
        ]
        .concat();
        let x = ok(&body);
        assert!(x.contains("<words>D.S. al Coda</words>"));
        assert!(x.contains("<ending number=\"1\" type=\"stop\"/>"));
        assert!(x.contains("<ending number=\"2\" type=\"discontinue\"/>"));
        let score = fm_musicxml::parse_str(&x).unwrap();
        let b = &score.bars;
        assert!(b[4].segno && b[5].to_coda && b[6].dal_segno && b[7].coda);
        assert_eq!(b[2].ending, Some(vec![1]));
        let order: Vec<usize> = score
            .playback_order()
            .unwrap()
            .as_slice()
            .iter()
            .map(|i| i + 1)
            .collect();
        assert_eq!(order, [1, 2, 3, 2, 4, 5, 6, 7, 5, 6, 8, 9]);
        assert!(err("bar 1\njump dsx\nV: R\nP.1: R\nP.2: R\n").contains("unknown jump"));
    }

    #[test]
    fn a_bar_compiles_and_reads_back() {
        let x = ok("bar 1\nV: f4/8 g4 a4 bf4\nV lyrics: Voi che sa- pe-\nP.1: <d4 f4>/4 <d4 f4>\nP.2: bf2/2\n");
        let score = fm_musicxml::parse_str(&x).unwrap();
        assert_eq!(score.bars.len(), 1);
        let events = fm_musicxml::parse_events(&x).unwrap();
        assert_eq!(events.parts.len(), 2);
        assert!(x.contains("<syllabic>begin</syllabic><text>sa</text>"));
        assert!(x.contains("<syllabic>middle</syllabic><text>pe</text>"));
        assert!(x.contains("xml:lang=\"it\""));
        // in B flat a bf shows nothing
        assert!(!x.contains("<accidental>"));
        assert!(x.contains("<beam number=\"1\">begin</beam>"));
    }

    #[test]
    fn a_turn_carries_the_accidental_printed_under_or_over_it() {
        let x =
            ok("bar 1\nV: f4/4-turnsharp g4-flatturn\nV lyrics: a b\nP.1: <d4 f4>/2\nP.2: bf2/2\n");
        assert!(x.contains("<ornaments><turn/><accidental-mark placement=\"below\">sharp</accidental-mark></ornaments>"));
        assert!(x.contains("<ornaments><turn/><accidental-mark placement=\"above\">flat</accidental-mark></ornaments>"));
        // the accidental is the ornament's: the note itself shows none
        assert!(!x.contains("<accidental>"));
        // both accidentals on one turn; and a trill beside it keeps clear of the turn's mark
        let y =
            ok("bar 1\nV: f4/2-turnsharp-flatturn-tr\nV lyrics: a\nP.1: <d4 f4>/2\nP.2: bf2/2\n");
        assert!(y.contains("<ornaments><turn/><accidental-mark placement=\"below\">sharp</accidental-mark><accidental-mark placement=\"above\">flat</accidental-mark><trill-mark/></ornaments>"));
        assert!(
            err("bar 1\nV: f4/2-turnsharpish\nP.1: <d4 f4>/2\nP.2: bf2/2\n")
                .contains("unknown mark")
        );
    }

    #[test]
    fn a_bar_too_long_is_refused_with_its_number() {
        let e = err("bar 1\nV: f4/4 g4 a4\n");
        assert!(e.contains("bar 1"), "{e}");
        assert!(e.contains("lasts 3 quarter(s)"), "{e}");
    }

    #[test]
    fn lyrics_must_fit_the_sung_notes() {
        let e = err("bar 1\nV: f4/4 g4\nV lyrics: Voi che sa-\n");
        assert!(e.contains("3 lyric token(s) for 2 sung note(s)"), "{e}");
    }

    #[test]
    fn a_tie_must_land_on_its_pitch() {
        let e = err("bar 1\nV: f4/2~\nbar 2\nV: g4/2\n");
        assert!(e.contains("wants f4"), "{e}");
        let x = ok("bar 1\nV: f4/2~\nV lyrics: Voi\nbar 2\nV: f4/4 g4\nV lyrics: che\n");
        assert!(x.contains("<tie type=\"stop\"/>"));
    }

    #[test]
    fn accidentals_follow_the_key_and_the_bar() {
        // B natural in B flat shows, the second B natural in the bar does not,
        // and the B flat after it shows its flat again
        let x = ok("bar 1\nV: b4/8 b4 bf4 bf4\n");
        assert_eq!(x.matches("<accidental>natural</accidental>").count(), 1);
        assert_eq!(x.matches("<accidental>flat</accidental>").count(), 1);
        // and a new bar starts from the key again
        let x = ok("bar 1\nV: e4/2\nbar 2\nV: e4/2\n");
        assert_eq!(x.matches("<accidental>natural</accidental>").count(), 2);
    }

    #[test]
    fn sixteenths_get_two_beams_and_triplets_fit() {
        let x = ok("bar 1\nV: f4/16 g4 a4 bf4 3:2{ c5/8 d5 ef5 }\n");
        assert!(x.contains("<beam number=\"2\">begin</beam>"));
        assert!(x.contains("<actual-notes>3</actual-notes>"));
    }

    #[test]
    fn apostrophes_are_straight() {
        let x = ok("bar 1\nV: f4/8 g4 a4 bf4\nV lyrics: s\u{2019}io l\u{02BC}ho ch'io nel\n");
        assert!(x.contains("<text>s'io</text>"));
        assert!(x.contains("<text>l'ho</text>"));
        assert!(x.contains("<text>ch'io</text>"));
        assert!(!x.contains('\u{2019}'));
    }

    #[test]
    fn melisma_and_elision() {
        let x = ok("bar 1\nV: f4/8 g4 a4 bf4\nV lyrics: co- sa_è a- mor\nbar 2\nV: c5/8( d5) r/4\nV lyrics: Voi _\n");
        assert!(x.contains("<text>sa</text><elision>\u{203F}</elision><text>è</text>"));
        assert!(x.contains("<text>Voi</text><extend/>"));
    }

    #[test]
    fn a_missing_staff_rests_and_a_pickup_is_short() {
        let x = ok("bar 0 pickup\nV: f4/8\nV lyrics: Voi\nbar 1\nV: f4/2\n");
        assert!(x.contains("<measure number=\"0\" implicit=\"yes\">"));
        assert!(x.contains("<rest measure=\"yes\"/>"));
    }

    #[test]
    fn hairpins_and_slurs_must_close() {
        assert!(err("bar 1\nV: \\< f4/2\n").contains("never closed"));
        assert!(err("bar 1\nV: f4/4( g4\n").contains("never ends"));
    }

    #[test]
    fn slurs_open_together_take_their_own_numbers() {
        let x = ok("bar 1\nP.1: c5/4 d5(\nP.2: c3/4 e3(\nbar 2\nP.1: f5/2)\nP.2: c3/2)\n");
        assert!(x.contains("<slur type=\"start\" number=\"1\"/>"));
        assert!(x.contains("<slur type=\"start\" number=\"2\"/>"));
        // and the player's repairs keep all four
        let fixed = fm_musicxml::repair_for_engraving(&x).unwrap();
        assert_eq!(fixed.matches("<slur ").count(), 4);
    }

    #[test]
    fn a_grace_note_neither_splits_a_beam_nor_sets_the_duration() {
        let x = ok("bar 1\nV: c5/8 g:e5/16 d5 ef5 f5\n");
        // the four eighths still beam as two pairs, and d5 stays an eighth
        assert_eq!(x.matches("<beam number=\"1\">begin</beam>").count(), 2);
        assert_eq!(x.matches("<type>eighth</type>").count(), 4);
        assert!(
            err("bar 1\nV: c5/8 g:e5 d5 ef5 f5\n").contains("grace note gives its own duration")
        );
    }

    #[test]
    fn a_slur_from_an_appoggiatura_to_its_note() {
        let x = ok("bar 1\nV: g:bf4/8( a4/4) r\nV lyrics: rò\n");
        assert_eq!(x.matches("<slur ").count(), 2);
    }

    #[test]
    fn eighths_beam_in_four_eight_and_three_sixteen() {
        let c = compile("part V \"V\" voice\ntime 4/8\nbar 1\nV: c5/8 d5 e5 f5\n").unwrap();
        assert_eq!(
            c.musicxml
                .matches("<beam number=\"1\">begin</beam>")
                .count(),
            2
        );
        let c = compile("part V \"V\" voice\ntime 3/16\nbar 1\nV: c5/16 d5 e5\n").unwrap();
        assert_eq!(
            c.musicxml
                .matches("<beam number=\"1\">begin</beam>")
                .count(),
            1
        );
    }

    #[test]
    fn a_chord_partly_tied_over_takes_a_syllable() {
        ok("bar 1\nV: <c5 e5~>/4 <d5 e5>\nV lyrics: Voi che\n");
    }

    #[test]
    fn a_pickup_bars_empty_staff_shows_its_rest() {
        let x = ok("bar 0 pickup\nV: f4/8\nV lyrics: Voi\nbar 1\nV: f4/2\n");
        assert!(!x.contains("<forward>"));
    }

    #[test]
    fn the_output_is_the_texts_alone() {
        let a = ok("bar 1\nV: f4/2\n");
        let b = ok("bar 1\nV: f4/2\n");
        assert_eq!(a, b);
    }
}
