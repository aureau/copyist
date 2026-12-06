use crate::all::*;
use crate::refusal::{refuse, Kind as Refused, Refusal, Result, Syntax, Within};
use std::collections::BTreeMap;

/// `P` or `P.2` before a key or a time: the part or the staff it is the own of.
pub(crate) fn parse_scope(s: &str, doc: &Score) -> Result<Scope> {
    if s.contains('/') {
        return Err(refuse!(
            Refused::Syntax(Syntax::Target),
            "{s:?}: a key or a time is a part's (`P`) or a staff's (`P.2`), not a voice's"
        ));
    }
    let (part, staff, _) = parse_target(s, doc)?;
    Ok(if s.contains('.') {
        Scope::Staff(part, staff)
    } else {
        Scope::Part(part)
    })
}

pub(crate) fn quoted(s: &str) -> Result<(String, &str)> {
    let s = s.trim_start();
    let rest = s.strip_prefix('"').ok_or_else(|| {
        refuse!(
            Refused::Syntax(Syntax::Quote),
            "expected a quoted name, found {s:?}"
        )
    })?;
    // (`\"` is a double quote in it, `\n` a line break)
    let mut text = String::new();
    let mut chars = rest.char_indices();
    while let Some((i, c)) = chars.next() {
        match c {
            '"' => return Ok((text, &rest[i + 1..])),
            '\\' if rest[i + 1..].starts_with(['"', 'n']) => {
                let (_, e) = chars.next().expect("an escaped character");
                text.push(if e == 'n' { '\n' } else { '"' });
            }
            c => text.push(c),
        }
    }
    Err(refuse!(Refused::Syntax(Syntax::Quote), "unclosed quote"))
}

/// The styles a bar's end may be drawn in beside final, double and a repeat's (MusicXML's
/// `<bar-style>`): `barline none`, an invisible one.
pub(crate) const BAR_STYLES: &[&str] = &[
    "none",
    "dashed",
    "dotted",
    "heavy",
    "heavy-heavy",
    "tick",
    "short",
];

/// A rest not printed (`-hidden`, MusicXML's `print-object="no"` on the rest).
pub(crate) fn is_hidden(ev: &NoteEv) -> bool {
    ev.articulations.iter().any(|a| a == "hidden")
}

/// Whether a rest not printed carries what makes it more than time with nothing written (`s`):
/// a mark, or a slur's end.
pub(crate) fn hidden_carries(ev: &NoteEv) -> bool {
    ev.articulations.iter().any(|a| a != "hidden")
        || ev.slur_starts + ev.slur_stops > 0
        || !ev.named_slur_starts.is_empty()
        || !ev.named_slur_stops.is_empty()
}

/// A barline inside the bar (`\barline:NAME`) by the names a bar's end takes: its
/// `<bar-style>` (`final` light-heavy, `double` light-light, the others their own).
pub(crate) fn middle_style(name: &str) -> Option<&'static str> {
    match name {
        "final" => Some("light-heavy"),
        "double" => Some("light-light"),
        _ => BAR_STYLES.iter().find(|s| **s == name).copied(),
    }
}

/// A bracket's lines (MusicXML's `line-type`).
const BRACKET_TYPES: &[&str] = &["solid", "dashed", "dotted", "wavy"];
/// A bracket's ends (MusicXML's `line-end`).
const BRACKET_ENDS: &[&str] = &["none", "up", "down", "both", "arrow"];

/// A line of dashes drawn as a bracket, as said after `--:` (`_"rit."--:solid:down`,
/// `\--:down`): its end (`none` `up` `down` `both` `arrow`, which MusicXML requires), and
/// before it its line where said (`solid` `dashed` `dotted` `wavy`).
pub(crate) fn bracket_drawn(spec: &str, t: &str) -> Result<BracketDrawn> {
    let bad = || {
        refuse!(
            Refused::Syntax(Syntax::Mark),
            "{t}: a bracket is its end (none, up, down, both, arrow), its line (solid, dashed, \
             dotted, wavy) before it where said: `--:down`, `--:solid:down`"
        )
    };
    let mut b = BracketDrawn::default();
    let (line, end) = match spec.split_once(':') {
        Some((l, e)) => (Some(l), e),
        None => (None, spec),
    };
    b.line_end = Some(BRACKET_ENDS.iter().find(|x| **x == end).ok_or_else(bad)?);
    if let Some(l) = line {
        b.line_type = Some(BRACKET_TYPES.iter().find(|x| **x == l).ok_or_else(bad)?);
    }
    Ok(b)
}

/// A mark's text (after `\`) and the loudness said after it, where it is a dynamic's with
/// one: `mf:72`, `dyn:"più f":100`, `dyn:dolce:61.11` (a last `:` and digits, with a point and
/// digits where it has them). Any other mark is as it was.
pub(crate) fn dynamic_loudness<'a>(d: &'a str, t: &str) -> Result<(&'a str, Option<Loudness>)> {
    let Some((head, v)) = d.rsplit_once(':') else {
        return Ok((d, None));
    };
    let number = !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit() || b == b'.');
    let dynamic = is_dynamic(head)
        || head
            .strip_prefix("dyn:")
            .is_some_and(|m| !m.is_empty() && (m.starts_with('"') == m.ends_with('"')));
    if !number || !dynamic || head == "dyn:\"" {
        return Ok((d, None));
    }
    Ok((head, Some(loudness_of(v, t)?)))
}

/// A loudness as `.fmn` says it (`72`, `54.44`), or the refusal.
pub(crate) fn loudness_of(v: &str, t: &str) -> Result<Loudness> {
    Loudness::parse(v).ok_or_else(|| {
        refuse!(
            Refused::Syntax(Syntax::Mark),
            "{t}: a loudness is a percent of forte's, digits with a point where it has one (\\mf:72, \\p:61.11, \\loud:72)"
        )
    })
}

/// What follows `--` on a line of dashes' words or its end (`\--`): its name where said (`--2`,
/// 1 to 9: the line that `\--2` ends, whatever else is open in its staff), whether it is alone
/// (`--:open` on the words, a line to nothing; `\--:end`, an end from nothing), and how it is
/// drawn as a bracket (`--:solid:down`), in that order: `--2:solid:down`, `--:open:down`.
pub(crate) fn dashes_tail(
    rest: &str,
    alone_word: &str,
    t: &str,
) -> Result<(Option<u8>, bool, Option<BracketDrawn>)> {
    let mut r = rest;
    let mut name = None;
    if let Some(k) = r.chars().next().and_then(|c| c.to_digit(10)) {
        if k == 0 {
            return Err(refuse!(
                Refused::Syntax(Syntax::Mark),
                "{t}: a line of dashes' name is 1 to 9"
            ));
        }
        name = Some(k as u8);
        r = &r[1..];
    }
    let mut alone = false;
    if let Some(after) = r.strip_prefix(':').and_then(|a| a.strip_prefix(alone_word)) {
        if after.is_empty() || after.starts_with(':') {
            alone = true;
            r = after;
        }
    }
    if alone && name.is_some() {
        return Err(refuse!(
            Refused::Syntax(Syntax::Mark),
            "{t}: a line said alone pairs with nothing, and takes no name"
        ));
    }
    let drawn = match r {
        "" => None,
        _ => match r.strip_prefix(':') {
            Some(b) => Some(bracket_drawn(b, t)?),
            None => {
                return Err(refuse!(
                    Refused::Syntax(Syntax::Mark),
                    "{t}: after `--` come its name (1 to 9), `:{alone_word}`, then how it is drawn (`:solid:down`)"
                ))
            }
        },
    };
    Ok((name, alone, drawn))
}

/// [`bracket_drawn`]'s words for a bracket: its line where it has one, and its end. `None`
/// for one with no end, which `.fmn` does not say (nor MusicXML).
pub(crate) fn bracket_said(b: &BracketDrawn) -> Option<String> {
    let in_list = |v: &str, l: &[&str]| l.contains(&v);
    let e = b.line_end.filter(|e| in_list(e, BRACKET_ENDS))?;
    match b.line_type {
        None => Some(e.to_owned()),
        Some(t) if in_list(t, BRACKET_TYPES) => Some(format!("{t}:{e}")),
        Some(_) => None,
    }
}

/// A chord symbol's fretboard diagram as said after `\frame:` (`\frame:6x5:3,2,0,0,0,3`):
/// its strings `x` its frets; then each string from the lowest (the highest number) to string
/// 1: `x` not played, else the fret stopped (`0` open), with the finger after `f` (`2f3`) and
/// a barre's start `[` or stop `]`; then, each where said, `:@3` the first fret (`:@3>` drawn
/// on the right, `:@3<` the left, `:@3"III"` its text) and `:u"o"` what is drawn over a
/// string not played (`:u""` nothing).
pub(crate) fn fretboard(spec: &str, t: &str) -> Result<Fretboard> {
    let bad = |what: &str| {
        refuse!(
            Refused::Syntax(Syntax::Mark),
            "{t}: {what} (a fretboard is `\\frame:6x5:3,2,0,0,0,3`, its strings x its frets, \
             then a fret or x a string from the lowest)"
        )
    };
    let (size, rest) = spec.split_once(':').ok_or_else(|| bad("no strings"))?;
    let (s, f) = size.split_once('x').ok_or_else(|| bad("no frets"))?;
    let strings: u8 = s.parse().map_err(|_| bad("its strings are a number"))?;
    let frets: u8 = f.parse().map_err(|_| bad("its frets are a number"))?;
    let (cells, mut opts) = rest.split_once(':').unwrap_or((rest, ""));
    let cells: Vec<&str> = cells.split(',').collect();
    if strings == 0 || cells.len() != strings as usize {
        return Err(bad("one fret or x for each string"));
    }
    let mut b = Fretboard {
        strings,
        frets,
        ..Fretboard::default()
    };
    for (k, c) in cells.iter().enumerate() {
        if *c == "x" {
            continue;
        }
        let mut c = *c;
        let mut barre = None;
        if let Some(r) = c.strip_suffix('[') {
            (c, barre) = (r, Some(true));
        } else if let Some(r) = c.strip_suffix(']') {
            (c, barre) = (r, Some(false));
        }
        let (fret, finger) = match c.split_once('f') {
            Some((n, f)) if finger_word(f) => (n, Some(f.to_owned())),
            Some(_) => return Err(bad("a finger after `f`")),
            None => (c, None),
        };
        b.notes.push(FretNote {
            string: strings - k as u8,
            fret: fret.parse().map_err(|_| bad("a fret is a number"))?,
            fingering: finger,
            barre,
        });
    }
    while !opts.is_empty() {
        if let Some(r) = opts.strip_prefix('@') {
            let n = r.find(|c: char| !c.is_ascii_digit()).unwrap_or(r.len());
            let mut ff = FirstFret {
                fret: r[..n]
                    .parse()
                    .map_err(|_| bad("the first fret is a number"))?,
                ..FirstFret::default()
            };
            let mut r = &r[n..];
            if let Some(x) = r.strip_prefix('>') {
                (r, ff.right) = (x, Some(true));
            } else if let Some(x) = r.strip_prefix('<') {
                (r, ff.right) = (x, Some(false));
            }
            if r.starts_with('"') {
                let (text, after) = quoted(r)?;
                (r, ff.text) = (after, Some(text));
            }
            if b.first_fret.replace(ff).is_some() {
                return Err(bad("the first fret said twice"));
            }
            opts = r;
        } else if let Some(r) = opts.strip_prefix('u') {
            let (text, after) = quoted(r)?;
            if b.unplayed.replace(text).is_some() {
                return Err(bad("the mark of a string not played said twice"));
            }
            opts = after;
        } else {
            return Err(bad("unknown"));
        }
        opts = match opts.strip_prefix(':') {
            Some(r) if !r.is_empty() => r,
            None if opts.is_empty() => opts,
            _ => return Err(bad("`:` between its parts")),
        };
    }
    Ok(b)
}

/// A finger as `\frame:` says it after `f`: letters and digits.
fn finger_word(f: &str) -> bool {
    !f.is_empty() && f.chars().all(|c| c.is_alphanumeric())
}

/// [`fretboard`]'s words for a diagram: `None` where they do not say it (its notes not one a
/// string, from the lowest; a finger not of letters and digits).
pub(crate) fn fretboard_said(b: &Fretboard) -> Option<String> {
    use std::fmt::Write as _;
    let mut cells = Vec::new();
    let mut notes = b.notes.iter().peekable();
    for s in (1..=b.strings).rev() {
        let Some(n) = notes.next_if(|n| n.string == s) else {
            cells.push("x".to_owned());
            continue;
        };
        let mut c = n.fret.to_string();
        if let Some(f) = &n.fingering {
            if !finger_word(f) {
                return None;
            }
            c.push('f');
            c.push_str(f);
        }
        match n.barre {
            Some(true) => c.push('['),
            Some(false) => c.push(']'),
            None => {}
        }
        cells.push(c);
    }
    if notes.next().is_some() || b.strings == 0 {
        return None;
    }
    let mut x = format!("{}x{}:{}", b.strings, b.frets, cells.join(","));
    if let Some(ff) = &b.first_fret {
        let _ = write!(x, ":@{}", ff.fret);
        match ff.right {
            Some(true) => x.push('>'),
            Some(false) => x.push('<'),
            None => {}
        }
        if let Some(t) = &ff.text {
            x.push_str(&crate::fmn::print::quote(t));
        }
    }
    if let Some(u) = &b.unplayed {
        x.push_str(":u");
        x.push_str(&crate::fmn::print::quote(u));
    }
    Some(x)
}

/// [`middle_style`]'s name for a `<bar-style>`.
pub(crate) fn middle_style_name(style: &str) -> &str {
    match style {
        "light-heavy" => "final",
        "light-light" => "double",
        s => s,
    }
}

/// The modes a key may name beside major and minor (MusicXML's `<mode>`: `key 0 dorian`, and
/// `none`, a key of no mode).
const OTHER_MODES: &[&str] = &[
    "dorian",
    "phrygian",
    "lydian",
    "mixolydian",
    "aeolian",
    "ionian",
    "locrian",
    "none",
];

/// `4=72` or `4.=60`: the beat's note and its count a minute; `4=72!` where the score prints
/// the number.
pub(crate) fn parse_bpm(s: &str) -> Result<Bpm> {
    let (unit, n) = s.split_once('=').ok_or_else(|| {
        refuse!(
            Refused::Syntax(Syntax::Tempo),
            "tempo {s:?} is not like 4=72"
        )
    })?;
    // (a mark of another form: in parentheses, two dots, a note or nothing after the `=`)
    let n = n.trim_end_matches('!');
    if s.starts_with('(') || unit.ends_with("..") || n == "_" || n.starts_with('/') {
        // (what is not a mark of those forms is refused, or read, as before there were any)
        return other_bpm(s).or_else(|_| plain_bpm(s, unit, n));
    }
    plain_bpm(s, unit, n)
}

/// `4=72`, `4.=60!`: a mark of the plain form (`n` without its `!`).
fn plain_bpm(s: &str, unit: &str, n: &str) -> Result<Bpm> {
    let dotted = unit.ends_with('.');
    let base: u32 = unit.trim_end_matches('.').parse()?;
    let shown = s.ends_with('!');
    let per: f64 = n.parse()?;
    if shown && ![1, 2, 4, 8, 16, 32, 64].contains(&base) {
        return Err(refuse!(
            Refused::Syntax(Syntax::Tempo),
            "tempo {s:?}: a printed beat is a note, 1 2 4 8 16 32 or 64"
        ));
    }
    // the count in quarter notes a minute, for <sound tempo>
    let quarters = 4.0 / base as f64 * if dotted { 1.5 } else { 1.0 };
    Ok(Bpm {
        base,
        dotted,
        per,
        quarters: per * quarters,
        shown,
        mark: MetronomeMark::default(),
    })
}

/// A printed metronome mark of another form: `(4=72)!`, `4..=132!`, `4=/4.!`, `4=_!`.
fn other_bpm(s: &str) -> Result<Bpm> {
    let bad = || {
        refuse!(
            Refused::Syntax(Syntax::Tempo),
            "tempo {s:?} is not like 4=72, 4.=60!, 4..=132!, (4=72)!, 4=/4.! or 4=_!"
        )
    };
    let shown = s.ends_with('!');
    let body = s.strip_suffix('!').unwrap_or(s);
    let (parentheses, body) = match body.strip_prefix('(') {
        Some(b) => (true, b.strip_suffix(')').ok_or_else(bad)?),
        None => (false, body),
    };
    let (unit, n) = body.split_once('=').ok_or_else(bad)?;
    let (base, dots) = beat_unit(unit).ok_or_else(bad)?;
    let equals = if n == "_" {
        BeatEquals::Nothing
    } else if let Some(u) = n.strip_prefix('/') {
        let (b, d) = beat_unit(u).ok_or_else(bad)?;
        BeatEquals::Note(b, d)
    } else {
        BeatEquals::Number
    };
    let per: f64 = match equals {
        BeatEquals::Number => n.parse()?,
        _ => 0.0,
    };
    let notes = [1, 2, 4, 8, 16, 32, 64];
    let printed_only = parentheses || dots == 2 || equals != BeatEquals::Number;
    if (shown || printed_only)
        && (!notes.contains(&base)
            || matches!(equals, BeatEquals::Note(b, _) if !notes.contains(&b)))
    {
        return Err(refuse!(
            Refused::Syntax(Syntax::Tempo),
            "tempo {s:?}: a printed beat is a note, 1 2 4 8 16 32 or 64"
        ));
    }
    if printed_only && !shown {
        return Err(refuse!(
            Refused::Syntax(Syntax::Tempo),
            "tempo {s:?}: a mark of this form is printed (end it with !)"
        ));
    }
    // the count in quarter notes a minute, for <sound tempo>
    let quarters = 4.0 / base as f64 * [1.0, 1.5, 1.75][dots as usize];
    Ok(Bpm {
        base,
        dotted: dots == 1,
        per,
        quarters: per * quarters,
        shown,
        mark: MetronomeMark {
            double_dot: dots == 2,
            equals,
            parentheses,
            // (a tempo played beside a mark without a number follows it: `4=_! 4=72`)
            unplayed: equals != BeatEquals::Number,
        },
    })
}

/// `4`, `4.`, `4..`: a beat's note and its dots.
fn beat_unit(u: &str) -> Option<(u32, u8)> {
    let base = u.trim_end_matches('.');
    let dots = (u.len() - base.len()) as u8;
    let base: u32 = base.parse().ok()?;
    (dots <= 2).then_some((base, dots))
}

/// A printed mark and the tempo played beside it where it is not the mark's number (`4=66! 4=72`)
/// or the mark has none (`4=_! 4=72`).
pub(crate) fn played_beside(mut b: Bpm, played: &str) -> Result<Bpm> {
    let p = parse_bpm(played)?;
    if !b.shown || p.shown || p.mark != MetronomeMark::default() {
        return Err(refuse!(
            Refused::Syntax(Syntax::Tempo),
            "tempo {played:?}: a tempo played beside a mark follows a printed mark (4=66! 4=72, 4=_! 4=72)"
        ));
    }
    b.quarters = p.quarters;
    b.mark.unplayed = false;
    Ok(b)
}

/// A mark, and after `sep` the tempo played beside it (`4=_! 4=72`); a text that is not of
/// that form is refused as a plain mark (`4=72`) is.
fn mark_and_played(text: &str, sep: fn(char) -> bool) -> Result<Bpm> {
    if let Some((mark, played)) = text.split_once(sep) {
        let played = played.trim();
        if let (Ok(b), true) = (parse_bpm(mark), played.contains('=')) {
            // (what is not a mark and its tempo is refused as a plain mark is)
            if let Ok(b) = played_beside(b, played) {
                return Ok(b);
            }
        }
    }
    parse_bpm(text)
}

pub(crate) fn parse_tempo(rest: &str) -> Result<Tempo> {
    let (words, after) = quoted(rest)?;
    let after = after.trim();
    let bpm = if after.is_empty() {
        None
    } else {
        // `4=_! 4=72`: a mark, and the tempo played beside it
        Some(mark_and_played(after, char::is_whitespace)?)
    };
    Ok((words, bpm))
}

/// `V`, `P.2`, `P.1/2` -> (part, staff, voice)
pub(crate) fn parse_target(s: &str, doc: &Score) -> Result<VoiceKey> {
    let (head, voice) = match s.split_once('/') {
        Some((h, v)) => (h, v.parse::<u8>().within("voice number")?),
        None => (s, 1),
    };
    let (id, staff) = match head.split_once('.') {
        Some((p, st)) => (p, st.parse::<u8>().within("staff number")?),
        None => (head, 1),
    };
    let part = doc.part(id).ok_or_else(|| {
        refuse!(
            Refused::Syntax(Syntax::UnknownPart { id: id.to_owned() }),
            "no part {id:?} (declare it with `part {id} \"Name\" ...`)"
        )
    })?;
    if staff == 0 || staff > part.staves {
        return Err(refuse!(
            Refused::Syntax(Syntax::Target),
            "part {id} has {} staff(s), not staff {staff}",
            part.staves
        ));
    }
    if voice == 0 || voice > 4 {
        return Err(refuse!(
            Refused::Syntax(Syntax::Target),
            "voices are numbered 1 to 4 on a staff"
        ));
    }
    Ok((id.to_owned(), staff, voice))
}

/// A bar's line of words: its tokens and its line in the text.
pub type LyricLine = (Vec<String>, usize);

/// What a bar's lines of words say, until placing gives each syllable to its note.
#[derive(Debug, Clone, Default)]
pub struct BarWords {
    /// (part, staff, voice, verse) -> (tokens, line)
    pub lines: BTreeMap<VerseKey, LyricLine>,
    /// The languages its lines of words name: (part, verse, language).
    pub langs: Vec<(String, u32, String)>,
}

/// The words of a `.fmn` text as the parser reads them, bar by bar (`bars[i]` is
/// `Score::bars[i]`'s): the parser's own, read by `place_bars`, which gives each syllable to its
/// note. The score holds no tokens.
#[derive(Debug, Clone, Default)]
pub struct Words {
    pub bars: Vec<BarWords>,
}

/// A bar while its lines are being read: everything they say of it (what it is for every part,
/// its voices' lines, its words, and the line it was begun on) until the next `bar` line or the
/// text's end closes it.
#[derive(Debug, Clone, Default)]
pub struct OpenBar {
    pub frame: BarFrame,
    pub voices: BTreeMap<VoiceKey, Vec<Item>>,
    pub words: BarWords,
    /// The line of its `bar` line.
    pub line: usize,
}

impl OpenBar {
    /// The bar taken into the score as its last: its frame, each part's measure of it (empty
    /// where the part has no line), its line in [`Score::text`], and its words in `words`.
    pub fn close(self, doc: &mut Score, words: &mut Words) {
        let OpenBar {
            frame,
            voices,
            words: said,
            line,
        } = self;
        let mut by_part: BTreeMap<String, BTreeMap<(u8, u8), Vec<Item>>> = BTreeMap::new();
        for ((part, staff, voice), items) in voices {
            by_part
                .entry(part)
                .or_default()
                .insert((staff, voice), items);
        }
        for p in doc.parts.iter_mut() {
            let voices = by_part.remove(&p.id).unwrap_or_default();
            p.measures.push(Measure {
                voices,
                ..Measure::default()
            });
        }
        doc.bars.push(frame);
        doc.text.bars.push(line);
        words.bars.push(said);
    }
}

/// The lines of a `.fmn` text taken into a score, one after another: what the text says, with
/// nothing yet checked between the lines (a bar's fill, a tie's landing: `place_bars`).
pub fn parse_lines(text: &str, doc: &mut Score, words: &mut Words) -> Result<()> {
    let mut bar: Option<OpenBar> = None;
    for (i, raw) in text.lines().enumerate() {
        let ln = i + 1;
        let line = strip_comment(raw);
        let line = trim_line(line);
        if line.is_empty() {
            continue;
        }
        let r = parse_line(line, ln, doc, words, &mut bar);
        r.map_err(|e| e.on_line(ln, raw))?;
    }
    if let Some(b) = bar.take() {
        b.close(doc, words);
    }
    if doc.bars.is_empty() {
        return Err(refuse!(Refused::Syntax(Syntax::NoBars), "no bars"));
    }
    endings_drawn(doc)
}

/// How an ending is drawn is said on a bar its bracket starts or ends in, as what is drawn
/// there: its text where it starts, its hook where it ends, `again` where the bar before is in
/// it.
fn endings_drawn(doc: &Score) -> Result<()> {
    let bars = &doc.bars;
    for (bi, f) in bars.iter().enumerate() {
        let Some(here) = &f.ending else {
            continue;
        };
        let again = |b: usize| bars.get(b).is_some_and(|f| f.ending_again);
        let before = bi.checked_sub(1).and_then(|b| bars[b].ending.as_ref());
        let starts = before != Some(here) || f.ending_again;
        let ends = bars
            .get(bi + 1)
            .is_none_or(|n| n.ending.as_ref() != Some(here))
            || again(bi + 1);
        let bad = |what: &str| {
            Err(refuse!(
                Refused::Syntax(Syntax::Ending),
                "bar {}: ending {}: {what}",
                f.number,
                here.replace(' ', "")
            ))
        };
        if f.ending_again && before != Some(here) {
            return bad("`again` where the bar before is not in the ending");
        }
        if f.ending_text.is_some() && !starts {
            return bad("its text is said on the bar it starts in");
        }
        if f.ending_hook.is_some() && !ends {
            return bad("`hook` and `open` are said on the bar it ends in");
        }
        if (f.ending_hidden || f.ending_over.is_some()) && !starts && !ends {
            return bad("`hidden` and `over=` are said on a bar it starts or ends in");
        }
        match f.ending_over.as_deref() {
            Some(over) if over.len() >= doc.parts.len() => {
                return bad("`over=` names every part: say nothing")
            }
            _ => {}
        }
    }
    Ok(())
}

/// `#` starts a comment at the line's start or after a space, except inside
/// quotes; inside a word it is a sharp (`\chord:F#7`, `\fig:#6`).
pub fn strip_comment(s: &str) -> &str {
    let mut quoted = false;
    let mut prev = ' ';
    for (i, c) in s.char_indices() {
        match c {
            // (`\"` inside quotes is a quote of the text)
            '"' if quoted && prev == '\\' => {}
            '"' => quoted = !quoted,
            '#' if !quoted && prev.is_whitespace() => return &s[..i],
            _ => {}
        }
        prev = c;
    }
    s
}

/// A line without the spaces around it, but for a space a backslash takes as it stands at its
/// end (`V lyrics: der. \ `, a syllable of a no-break space alone).
fn trim_line(line: &str) -> &str {
    let line = line.trim_start();
    let end = line.trim_end();
    let slashes = end.chars().rev().take_while(|c| *c == '\\').count();
    match (slashes % 2 == 1, line[end.len()..].chars().next()) {
        (true, Some(c)) => &line[..end.len() + c.len_utf8()],
        _ => end,
    }
}

/// One line of a `.fmn` text (`ln`: its number) taken into the score: what is said before the
/// bars into `doc`, a bar's lines into `bar`, the bar under way. A `bar` line closes the one
/// before ([`OpenBar::close`]), filing its words in `words`.
pub fn parse_line(
    line: &str,
    ln: usize,
    doc: &mut Score,
    words: &mut Words,
    bar: &mut Option<OpenBar>,
) -> Result<()> {
    let (word, rest) = match line.find(char::is_whitespace) {
        Some(i) => (&line[..i], line[i..].trim()),
        None => (line, ""),
    };
    // metadata: `title: ...` before the first part; a line more of it `title:+ ...`, right after
    // (anywhere else it is refused as before: a line of no kind)
    if let Some(k) = word.strip_suffix(":+").filter(|k| META_KEYS.contains(k)) {
        if let Some((last, v)) = doc.meta.last_mut() {
            if last == k && bar.is_none() && doc.parts.is_empty() {
                v.push('\n');
                v.push_str(&meta_text(rest));
                return Ok(());
            }
        }
    }
    if let Some(k) = word.strip_suffix(':') {
        if META_KEYS.contains(&k) {
            if bar.is_some() || !doc.parts.is_empty() {
                return Err(refuse!(
                    Refused::Syntax(Syntax::Misplaced),
                    "metadata ({k}:) goes before the parts"
                ));
            }
            doc.meta.push((k.to_owned(), meta_text(rest)));
            return Ok(());
        }
    }
    match word {
        "part" => {
            if bar.is_some() {
                return Err(refuse!(
                    Refused::Syntax(Syntax::Misplaced),
                    "parts are declared before the first bar"
                ));
            }
            let mut it = rest.splitn(2, char::is_whitespace);
            let id = it.next().unwrap_or("").to_owned();
            if id.is_empty() || id.contains(['.', '/', ':']) {
                return Err(refuse!(
                    Refused::Syntax(Syntax::Part),
                    "a part's id is a short name with no . / or :"
                ));
            }
            let (name, after) = quoted(it.next().unwrap_or(""))?;
            let mut part = Part {
                id,
                name,
                staves: 1,
                program: 1,
                sound: "keyboard.piano".into(),
                lang: None,
                drums: false,
                transpose: None,
                measures: Vec::new(),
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
                    None if opt == "drums" => {
                        part.sound = "drum.group.set".into();
                        part.drums = true;
                    }
                    // a transposing part, by the note that sounds where c4 is written
                    Some(("in", p)) => {
                        let p = parse_pitch(p).within("in= takes the note that sounds for a written c4, like in=bf3")?;
                        let letter = "CDEFGAB".find(p.step).unwrap_or(0) as i32;
                        let semis = [0, 2, 4, 5, 7, 9, 11][letter as usize];
                        part.transpose = Some((
                            letter + 7 * (p.octave as i32 - 4),
                            semis + p.alter as i32 + 12 * (p.octave as i32 - 4),
                        ));
                    }
                    _ => return Err(refuse!(Refused::Syntax(Syntax::Part), "unknown part option {opt:?} (voice, piano, drums, staves=, program=, sound=, lang=, in=)")),
                }
            }
            if doc.part(&part.id).is_some() {
                return Err(refuse!(
                    Refused::Syntax(Syntax::Twice),
                    "part {} declared twice",
                    part.id
                ));
            }
            doc.parts.push(part);
        }
        "bar" => {
            if doc.parts.is_empty() {
                return Err(refuse!(
                    Refused::Syntax(Syntax::Misplaced),
                    "declare the parts before the first bar"
                ));
            }
            if let Some(b) = bar.take() {
                b.close(doc, words);
            }
            let mut words = rest.split_whitespace();
            let number: i64 = words
                .next()
                .ok_or_else(|| refuse!(Refused::Syntax(Syntax::Bar), "bar needs its number"))?
                .parse()
                .within("bar number")?;
            let mut b = OpenBar {
                frame: BarFrame {
                    number,
                    ..BarFrame::default()
                },
                line: ln,
                ..OpenBar::default()
            };
            for w in words {
                match w {
                    "pickup" => b.frame.pickup = true,
                    "short" => b.frame.short = true,
                    "free" => b.frame.free = true,
                    "system" => b.frame.new_system = true,
                    "page" => b.frame.new_page = true,
                    _ => {
                        return Err(refuse!(
                            Refused::Syntax(Syntax::Bar),
                            "unknown bar option {w:?} (pickup, short, free, system, page)"
                        ))
                    }
                }
            }
            let expected = doc.bars.last().map(|p| p.number + 1);
            if let Some(e) = expected {
                if number != e {
                    return Err(refuse!(
                        Refused::Syntax(Syntax::Bar),
                        "bar {number} follows bar {}: expected bar {e}",
                        e - 1
                    ));
                }
            } else if number != 0 && number != 1 {
                return Err(refuse!(
                    Refused::Syntax(Syntax::Bar),
                    "the first bar is 1 (or 0 for a pickup)"
                ));
            }
            *bar = Some(b);
        }
        "key" => {
            // `key P -3 major`, `key P.2 0 major`: a part's own, a staff's own
            let (scope, rest) = own_scope(rest, doc)?;
            if scope.is_none() && bar.is_none() && rest.trim() == "none" {
                // (`key none`: no key stated at the start, as in a file with no `<key>`)
                doc.key = (0, String::new());
                doc.key_unstated = true;
                return Ok(());
            }
            let mut w = rest.split_whitespace();
            let fifths: i8 = w
                .next()
                .ok_or_else(|| {
                    refuse!(
                        Refused::Syntax(Syntax::Key),
                        "key needs its fifths, e.g. `key -2 major`"
                    )
                })?
                .parse()
                .within("key fifths (-7 to 7: flats negative)")?;
            if !(-7..=7).contains(&fifths) {
                return Err(refuse!(
                    Refused::Syntax(Syntax::Key),
                    "key fifths run from -7 to 7"
                ));
            }
            let mode = w.next().unwrap_or("major").to_owned();
            if mode != "major" && mode != "minor" && !OTHER_MODES.contains(&mode.as_str()) {
                return Err(refuse!(
                    Refused::Syntax(Syntax::Key),
                    "mode is major or minor"
                ));
            }
            match (scope, bar) {
                (None, Some(b)) => b.frame.key = Some((fifths, mode)),
                (None, None) => doc.key = (fifths, mode),
                (Some(s), Some(b)) => b.frame.own_keys.push((s, (fifths, mode))),
                (Some(s), None) => doc.own_keys.push((s, (fifths, mode))),
            }
        }
        "time" => {
            // `time P 6/8`, `time P.2 6/8`: a part's own, a staff's own
            let (scope, rest) = own_scope(rest, doc)?;
            let t = match rest.trim() {
                // the signs: C is 4/4, the cut C 2/2
                "common" => Time::plain(4, 4, Some("common")),
                "cut" => Time::plain(2, 2, Some("cut")),
                // no time printed, and none kept: every bar holds what it holds
                "none" => Time::plain(0, 0, Some("none")),
                _ => {
                    let (a, b2) = rest.split_once('/').ok_or_else(|| {
                        refuse!(
                            Refused::Syntax(Syntax::Time),
                            "time is like 2/4 (or `common`, `cut`, `none`)"
                        )
                    })?;
                    let mut t = Time::plain(0, b2.trim().parse()?, None);
                    match a.split_once('+') {
                        // printed as a sum: 3+2/8
                        Some(_) => {
                            let groups: Vec<u8> = a
                                .split('+')
                                .map(|g| g.trim().parse::<u8>())
                                .collect::<Result<_, _>>()
                                .map_err(|_| {
                                    refuse!(
                                        Refused::Syntax(Syntax::Time),
                                        "time is like 2/4 or 3+2/8"
                                    )
                                })?;
                            if groups.len() > 6 || groups.contains(&0) {
                                return Err(refuse!(
                                    Refused::Syntax(Syntax::Time),
                                    "a time's sum has six numbers at most, each above 0"
                                ));
                            }
                            t.groups[..groups.len()].copy_from_slice(&groups);
                            t.beats = groups.iter().map(|g| *g as u32).sum();
                        }
                        None => t.beats = a.trim().parse()?,
                    }
                    if (scope.is_some() || t.groups[0] > 0) && (t.beats == 0 || t.beat_type == 0) {
                        return Err(refuse!(Refused::Syntax(Syntax::Time), "time is like 2/4"));
                    }
                    t
                }
            };
            match (scope, bar) {
                (None, Some(b)) => b.frame.time = Some(t),
                (None, None) => doc.time = Some(t),
                (Some(s), Some(b)) => b.frame.own_times.push((s, t)),
                (Some(s), None) => doc.own_times.push((s, t)),
            }
        }
        "clef" => {
            let mut w = rest.split_whitespace();
            let target = w.next().ok_or_else(|| {
                refuse!(
                    Refused::Syntax(Syntax::Clef),
                    "clef needs a staff, e.g. `clef P.2 bass`"
                )
            })?;
            let (part, staff, _) = parse_target(target, doc)?;
            let clef =
                clef_named(w.next().ok_or_else(|| {
                    refuse!(Refused::Syntax(Syntax::Clef), "clef needs its name")
                })?)?;
            match bar {
                Some(b) => b.frame.clefs.push((part, staff, clef)),
                None => doc.clefs.push((part, staff, clef)),
            }
        }
        "drum" => {
            // `drum D f4 36 "Bass Drum"`: the drum a place of the part's percussion staves is
            if bar.is_some() {
                return Err(refuse!(
                    Refused::Syntax(Syntax::Misplaced),
                    "a part's drums are said before the first bar"
                ));
            }
            let mut w = rest.splitn(4, char::is_whitespace);
            let usage =
                "drum is a part, a place, its MIDI note and its name: `drum D f4 36 \"Bass Drum\"`";
            let part = w
                .next()
                .filter(|p| !p.is_empty())
                .ok_or_else(|| Refusal::new(Refused::Syntax(Syntax::Drums), usage))?;
            if doc.part(part).is_none() {
                return Err(refuse!(
                    Refused::Syntax(Syntax::UnknownPart {
                        id: part.to_owned()
                    }),
                    "no part {part:?}"
                ));
            }
            // (`g5:x`: the notes with that head there)
            let place = w
                .next()
                .ok_or_else(|| Refusal::new(Refused::Syntax(Syntax::Drums), usage))?;
            let (place, head) = match place.split_once(':') {
                Some((p, h)) => (p, Some(head_named(h).ok_or_else(|| {
                    refuse!(Refused::Syntax(Syntax::Drums), "unknown notehead {h:?} (x diamond triangle slash square cross circlex)")
                })?)),
                None => (place, None),
            };
            let place = parse_pitch(place)?;
            let midi: u8 = w
                .next()
                .and_then(|m| m.parse().ok())
                .filter(|m| *m < 128)
                .ok_or_else(|| Refusal::new(Refused::Syntax(Syntax::Drums), usage))?;
            let name = match w.next().map(str::trim).filter(|n| !n.is_empty()) {
                Some(n) => quoted(n)?.0,
                None => format!("Drum {midi}"),
            };
            let at = (place.step, place.octave, head);
            if doc.drums.iter().any(|d| d.0 == part && d.1 == at) {
                return Err(refuse!(
                    Refused::Syntax(Syntax::Drums),
                    "two drums on {} in part {part}",
                    place.name()
                ));
            }
            doc.drums.push((part.to_owned(), at, midi, name));
        }
        "staff" => {
            // `staff D.1 lines=1`, `staff G.1 tuning=e2,a2,d3,g3,b3,e4`
            if bar.is_some() {
                return Err(refuse!(
                    Refused::Syntax(Syntax::Misplaced),
                    "a staff's lines and tuning are said before the first bar"
                ));
            }
            let mut w = rest.split_whitespace();
            let target = w.next().ok_or_else(|| {
                refuse!(
                    Refused::Syntax(Syntax::Staff),
                    "staff needs a staff, e.g. `staff D.1 lines=1`"
                )
            })?;
            let (part, staff, _) = parse_target(target, doc)?;
            let (mut lines, mut tuning) = (None, Vec::new());
            for opt in w {
                match opt.split_once('=') {
                    Some(("lines", n)) => lines = Some(n.parse::<u8>().within("lines=")?),
                    Some(("tuning", t)) => {
                        tuning = t.split(',').map(parse_pitch).collect::<Result<_>>()?;
                    }
                    _ => {
                        return Err(refuse!(
                            Refused::Syntax(Syntax::Staff),
                            "unknown staff option {opt:?} (lines=, tuning=)"
                        ))
                    }
                }
            }
            if lines.is_none() && tuning.is_empty() {
                return Err(refuse!(
                    Refused::Syntax(Syntax::Staff),
                    "staff says its lines (lines=1) or its strings (tuning=e2,a2,d3,g3,b3,e4)"
                ));
            }
            doc.staff_details.push((part, staff, lines, tuning));
        }
        "tempo" => {
            let t = parse_tempo(rest)?;
            match bar {
                Some(b) => b.frame.tempo = Some(t),
                None => doc.tempo = Some(t),
            }
        }
        "jump" => {
            let b = bar.as_mut().ok_or_else(|| {
                refuse!(Refused::Syntax(Syntax::Misplaced), "jump goes inside a bar")
            })?;
            for w in rest.split_whitespace() {
                let j = Jump::named(w).ok_or_else(|| {
                    refuse!(
                        Refused::Syntax(Syntax::Jump),
                        "unknown jump {w:?} (segno, coda, to-coda, fine, ds, ds-al-coda, \
                         ds-al-fine, dc, dc-al-coda, dc-al-fine)"
                    )
                })?;
                b.frame.jumps.push(j);
            }
        }
        "ending" => {
            let b = bar.as_mut().ok_or_else(|| {
                refuse!(
                    Refused::Syntax(Syntax::Misplaced),
                    "ending goes inside a bar"
                )
            })?;
            // (its numbers, then how it is drawn: `ending 1,2,3 "1.-3." hidden open again
            // over=V`)
            let (nums_said, mut opts) = match rest.trim().split_once(char::is_whitespace) {
                Some((n, o)) => (n, o.trim_start()),
                None => (rest.trim(), ""),
            };
            let bad_opt = |o: &str| {
                refuse!(
                    Refused::Syntax(Syntax::Ending),
                    "unknown ending option {o:?} (\"TEXT\", hidden, hook, open, again, \
                     over=PART,PART)"
                )
            };
            while !opts.is_empty() {
                if opts.starts_with('"') {
                    let (text, after) = quoted(opts)?;
                    if b.frame.ending_text.replace(text).is_some() {
                        return Err(bad_opt(opts));
                    }
                    opts = after.trim_start();
                    continue;
                }
                let (w, after) = opts.split_once(char::is_whitespace).unwrap_or((opts, ""));
                match w {
                    "hidden" => b.frame.ending_hidden = true,
                    "hook" => b.frame.ending_hook = Some(true),
                    "open" => b.frame.ending_hook = Some(false),
                    "again" => b.frame.ending_again = true,
                    w => match w.strip_prefix("over=") {
                        Some(ps) if !ps.is_empty() => {
                            let mut over = Vec::new();
                            for p in ps.split(',') {
                                if doc.part(p).is_none() {
                                    return Err(refuse!(
                                        Refused::Syntax(Syntax::UnknownPart { id: p.to_owned() }),
                                        "ending over={ps}: no part {p}"
                                    ));
                                }
                                over.push(p.to_owned());
                            }
                            b.frame.ending_over = Some(over);
                        }
                        _ => return Err(bad_opt(w)),
                    },
                }
                opts = after.trim_start();
            }
            let nums: Vec<u32> = nums_said
                .split(',')
                .map(|n| n.trim().parse::<u32>())
                .collect::<Result<_, _>>()
                .map_err(|_| {
                    refuse!(
                        Refused::Syntax(Syntax::Ending),
                        "ending is its numbers, e.g. `ending 1` or `ending 1,2`"
                    )
                })?;
            if nums.contains(&0) {
                return Err(refuse!(
                    Refused::Syntax(Syntax::Ending),
                    "ending numbers start at 1"
                ));
            }
            b.frame.ending = Some(
                nums.iter()
                    .map(u32::to_string)
                    .collect::<Vec<_>>()
                    .join(", "),
            );
        }
        "barline" => {
            let b = bar.as_mut().ok_or_else(|| {
                refuse!(
                    Refused::Syntax(Syntax::Misplaced),
                    "barline goes inside a bar"
                )
            })?;
            for w in rest.split_whitespace() {
                match w {
                    "final" => b.frame.right = Some("final"),
                    "double" => b.frame.right = Some("double"),
                    "repeat-end" => b.frame.right = Some("repeat-end"),
                    "repeat-start" => b.frame.left = Some("repeat-start"),
                    // (a fermata over the bar's end barline)
                    "fermata" => b.frame.fermata = Some("upright"),
                    "fermata:inverted" => b.frame.fermata = Some("inverted"),
                    // (the bar's end drawn in another of MusicXML's styles: `none` invisible)
                    w if BAR_STYLES.contains(&w) => {
                        b.frame.right = BAR_STYLES.iter().find(|s| **s == w).copied()
                    }
                    _ => {
                        return Err(refuse!(
                            Refused::Syntax(Syntax::Barline),
                            "unknown barline {w:?} (final, double, repeat-start, repeat-end)"
                        ))
                    }
                }
            }
        }
        _ => {
            // `TARGET: tokens` or `TARGET lyrics[N]: tokens`
            let colon = line.find(':').ok_or_else(|| {
                refuse!(
                    Refused::Syntax(Syntax::UnknownLine),
                    "unknown line (a voice line is `V: ...`)"
                )
            })?;
            let head = line[..colon].trim();
            let body = trim_line(&line[colon + 1..]);
            let b = bar.as_mut().ok_or_else(|| {
                refuse!(
                    Refused::Syntax(Syntax::Misplaced),
                    "music goes inside a bar (`bar 1`)"
                )
            })?;
            if let Some((target, verse)) = head.split_once(char::is_whitespace) {
                // `lyrics2`, then what the line says of itself: `lang=en`
                let mut words = verse.split_whitespace();
                let verse = words.next().unwrap_or("");
                let n: u32 = match verse.strip_prefix("lyrics") {
                    Some("") => 1,
                    Some(n) => n.parse().within("verse number after lyrics")?,
                    None => {
                        return Err(refuse!(
                            Refused::Syntax(Syntax::LyricsLine),
                            "expected `{target} lyrics:` or `{target} lyrics2:`"
                        ))
                    }
                };
                let (part, staff, voice) = parse_target(target, doc)?;
                for w in words {
                    match w.split_once('=') {
                        Some(("lang", l)) if !l.is_empty() => {
                            b.words.langs.push((part.clone(), n, l.to_owned()));
                        }
                        _ => {
                            return Err(refuse!(
                                Refused::Syntax(Syntax::LyricsLine),
                                "unknown lyrics option {w:?} (lang=en)"
                            ))
                        }
                    }
                }
                let tokens = lyric_tokens(body);
                if b.words
                    .lines
                    .insert((part, staff, voice, n), (tokens, ln))
                    .is_some()
                {
                    return Err(refuse!(
                        Refused::Syntax(Syntax::Twice),
                        "two lyrics lines for {target} verse {n} in one bar"
                    ));
                }
            } else {
                let key = parse_target(head, doc)?;
                if b.voices.contains_key(&key) {
                    return Err(refuse!(
                        Refused::Syntax(Syntax::Twice),
                        "two lines for {head} in one bar"
                    ));
                }
                let items = parse_music(body, ln, doc)?;
                b.voices.insert(key, items);
            }
        }
    }
    Ok(())
}

/// The part or staff a `key` or `time` line names before its value, if it names one (a first
/// word that starts with a letter): `P -3 major`, `P.2 6/8`.
pub(crate) fn own_scope<'a>(rest: &'a str, doc: &Score) -> Result<(Option<Scope>, &'a str)> {
    let first = rest.split_whitespace().next().unwrap_or("");
    if !first.starts_with(|c: char| c.is_alphabetic()) {
        return Ok((None, rest));
    }
    // (a mode with no fifths before it is no part's name: the old words for that)
    if doc.part(first.split('.').next().unwrap_or("")).is_none()
        && matches!(first, "major" | "minor" | "common" | "cut" | "none")
    {
        return Ok((None, rest));
    }
    Ok((
        Some(parse_scope(first, doc)?),
        rest[first.len()..].trim_start(),
    ))
}

pub(crate) fn lex(body: &str) -> Result<Vec<String>> {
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
            if c == '"' && quoted && chars[i - 1] == '\\' {
                // (`\"` inside quotes is a quote of the text)
            } else if c == '"' {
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
            return Err(refuse!(Refused::Syntax(Syntax::Quote), "unclosed quote"));
        }
        out.push(chars[start..i].iter().collect());
    }
    Ok(out)
}

pub(crate) fn parse_pitch(s: &str) -> Result<Pitch> {
    let mut cs = s.chars().peekable();
    let step = cs
        .next()
        .filter(|c| ('a'..='g').contains(c))
        .ok_or_else(|| {
            refuse!(
                Refused::Syntax(Syntax::Pitch),
                "{s:?} is not a pitch (a pitch is like bf4, fs5, c4)"
            )
        })?;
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
        return Err(refuse!(
            Refused::Syntax(Syntax::Pitch),
            "{s:?} has no octave (c4 is middle C)"
        ));
    }
    let mut force = None;
    let mut bracket = false;
    let mut tie = false;
    let mut held = false;
    let mut respelt = false;
    let mut to_grace = false;
    let (mut tie_open, mut tie_end) = (false, false);
    let rest: String = cs.collect();
    let mut at = 0;
    while let Some(c) = rest[at..].chars().next() {
        // (`~:end`, `~:open`: a tie's curve into it from no note, from it to none)
        if let Some(w) = ["~:end", "~:open"]
            .into_iter()
            .find(|w| rest[at..].starts_with(w))
        {
            if w == "~:end" {
                tie_end = true;
            } else {
                tie_open = true;
            }
            at += w.len();
            continue;
        }
        at += c.len_utf8();
        match c {
            // (`~=`: the tie lands on the same sound spelt otherwise)
            '=' if tie && !held && !respelt && !to_grace => respelt = true,
            // (`~g`: the tie lands on the grace note the voice goes on with)
            'g' if tie && !held && !respelt && !to_grace => to_grace = true,
            '!' => force = Some(false),
            // (`??`: in square brackets)
            '?' if force == Some(true) && !bracket => bracket = true,
            '?' if force == Some(true) => {
                return Err(refuse!(
                    Refused::Syntax(Syntax::Pitch),
                    "{s:?}: `?` is parentheses, `??` square brackets"
                ))
            }
            '?' => force = Some(true),
            // (`~~`: the tie is held over the notes that follow)
            '~' if tie && !respelt && !to_grace => held = true,
            '~' => tie = true,
            _ => {
                return Err(refuse!(
                    Refused::Syntax(Syntax::Pitch),
                    "{s:?}: unexpected {c:?} after the pitch"
                ))
            }
        }
    }
    Ok(Pitch {
        step: step.to_ascii_uppercase(),
        alter,
        octave: digits.parse()?,
        force,
        bracket,
        tie,
        held,
        respelt,
        to_grace,
        tie_open,
        tie_end,
        drawn: PitchDrawn::default(),
    })
}

/// A chord's pitch, and how its head is drawn where not as its note's: `e4-head:x`,
/// `e4-head:hollow`, `e4-head:normal`, `e4-head:paren`, `e4-cue`, `e4-cue:no`.
fn chord_pitch(s: &str) -> Result<Pitch> {
    let Some((pitch, marks)) = s.split_once('-') else {
        return parse_pitch(s);
    };
    // (what is not a pitch and its drawing is refused as before there was any: in the words of
    // a pitch with a `-` after it, so every text written before compiles as it did)
    let refused = || {
        parse_pitch(s)
            .err()
            .unwrap_or_else(|| refuse!(Refused::Syntax(Syntax::Pitch), "{s:?}"))
    };
    let Ok(mut p) = parse_pitch(pitch) else {
        return Err(refused());
    };
    for m in marks.split('-') {
        let d = &mut p.drawn;
        match m.strip_prefix("head:") {
            Some("filled") => d.fill = Some(true),
            Some("hollow") => d.fill = Some(false),
            Some("normal") => d.head = Some("normal"),
            Some("paren") => d.parentheses = true,
            Some(w) => match head_named(w) {
                Some(h) => d.head = Some(h),
                None => return Err(refused()),
            },
            None => match m {
                "acc:none" => d.accidental_hidden = true,
                "cue" => d.cue = Some(true),
                "cue:no" => d.cue = Some(false),
                "cue:silent" => d.silent = Some(true),
                "cue:played" => d.silent = Some(false),
                _ => return Err(refused()),
            },
        }
    }
    Ok(p)
}

/// Whether a note has its trill sign already.
/// An ornament's accidental after its mark's word, `:natural`: the accidental and the length
/// of the text it takes.
fn accidental_after(r: &str) -> Option<(&'static str, usize)> {
    let r = r.strip_prefix(':')?;
    // (the longest that ends where a word does: `-tr:natural-sharp`, `-tr:natural-sharpturn`)
    let v = crate::tables::ORNAMENT_ACCIDENTALS.iter().find(|v| {
        r.starts_with(**v) && !r[v.len()..].starts_with(|c: char| c.is_ascii_alphanumeric())
    })?;
    Some((*v, v.len() + 1))
}

pub(crate) fn has_trill(ev: &NoteEv) -> bool {
    ev.articulations.iter().any(|a| a == "trill-mark")
}

pub(crate) fn parse_music(body: &str, ln: usize, doc: &mut Score) -> Result<Vec<Item>> {
    let mut items = Vec::new();
    let mut base: Option<(u32, u32)> = None;
    // the share of that value the notes last, where one was written with it (`/8*2/3`)
    let mut base_scale: Option<(u32, u32)> = None;
    // the tuplets open, outermost first: (actual, normal, the next note is
    // its first, its last note so far, whether it holds anything yet)
    let mut tuplets: Vec<(u32, u32, bool, Option<usize>, bool)> = Vec::new();
    // an alternating tremolo waiting for its second note
    let mut trem_open: Option<u8> = None;
    // the line's last note that takes time, and the after-grace notes written since it
    let mut after_of: Option<(usize, Vec<usize>)> = None;
    let mut beam_group = 0u32;
    let mut in_manual: Option<u32> = None;
    for tok in lex(body)? {
        let t = tok.as_str();
        // tuplets: `3:2{` ... `}`, one inside another as printed
        if let Some(r) = t.strip_suffix('{') {
            let (a, n) = r.split_once(':').ok_or_else(|| {
                refuse!(Refused::Syntax(Syntax::Tuplet), "a tuplet opens like 3:2{{")
            })?;
            let (a, n): (u32, u32) = (a.parse()?, n.parse()?);
            if a == 0 || n == 0 {
                return Err(refuse!(
                    Refused::Syntax(Syntax::Tuplet),
                    "a tuplet's numbers are above 0 ({t})"
                ));
            }
            tuplets.push((a, n, true, None, false));
            continue;
        }
        if t == "}" {
            let (_, _, _, last, holds) = tuplets.pop().ok_or_else(|| {
                refuse!(Refused::Syntax(Syntax::Tuplet), "`}}` with no tuplet open")
            })?;
            if !holds {
                return Err(refuse!(Refused::Syntax(Syntax::Tuplet), "an empty tuplet"));
            }
            // (one of grace notes alone has no bracket to end)
            if let Some(last) = last {
                let level = tuplets.len();
                doc.notes[last].tuplets[level].3 = true;
            }
            continue;
        }
        if let Some(f) = t.strip_prefix("\\frame:") {
            // a chord symbol's fretboard diagram, after the symbol: `\chord:G \frame:6x5:...`
            let Some(Item::Dir(DirEv {
                kind: DirKind::Harmony(_),
                id,
                ..
            })) = items.last()
            else {
                return Err(refuse!(
                    Refused::Syntax(Syntax::Mark),
                    "{t}: a fretboard diagram follows its chord symbol (`\\chord:G \\frame:...`)"
                ));
            };
            let id = *id;
            if doc.fretboards.contains_key(&id) {
                return Err(refuse!(
                    Refused::Syntax(Syntax::Twice),
                    "{t}: a chord symbol has one fretboard diagram"
                ));
            }
            let b = fretboard(f, t)?;
            doc.fretboards.insert(id, b);
            continue;
        }
        if let Some(d) = t.strip_prefix('\\') {
            let text_of = |v: &str| -> Result<String> {
                if v.starts_with('"') {
                    let (text, rest) = quoted(v)?;
                    if !rest.is_empty() {
                        return Err(refuse!(
                            Refused::Syntax(Syntax::Quote),
                            "text after the closing quote of {t}"
                        ));
                    }
                    Ok(text)
                } else if v.is_empty() {
                    Err(refuse!(
                        Refused::Syntax(Syntax::Quote),
                        "{t} needs its text"
                    ))
                } else {
                    Ok(v.to_owned())
                }
            };
            // (a dynamic's loudness where it is played otherwise than its own: `\mf:72`,
            // `\dyn:"più f":100`)
            let (d, loud) = dynamic_loudness(d, t)?;
            // (a line of dashes' end drawn as a bracket: `\--:down`; named, `\--2`; and a mark
            // said alone, `\--:end`, `\8va:open`, `\loco:end`)
            let (mut drawn, mut name, mut alone) = (None, None, false);
            let kind = match d {
                "<" => DirKind::Wedge("crescendo", 1),
                ">" => DirKind::Wedge("diminuendo", 1),
                "!" => DirKind::Wedge("stop", 1),
                // a hairpin beside another on its staff: `\<2 ... \!2`
                "<2" | "<3" | "<4" => DirKind::Wedge("crescendo", d.as_bytes()[1] - b'0'),
                ">2" | ">3" | ">4" => DirKind::Wedge("diminuendo", d.as_bytes()[1] - b'0'),
                "!2" | "!3" | "!4" => DirKind::Wedge("stop", d.as_bytes()[1] - b'0'),
                // a hairpin that is never closed, and a close that closes none: alone, paired
                // with nothing (a file's hairpin left open, a stop with no start)
                "<:open" => DirKind::Wedge("crescendo", 0),
                ">:open" => DirKind::Wedge("diminuendo", 0),
                // (`\!:alone`: the old spelling of `\!:end`)
                "!:end" | "!:alone" => DirKind::Wedge("stop", 0),
                "ped" => DirKind::Pedal("start"),
                "ped^" => DirKind::Pedal("change"),
                "ped*" => DirKind::Pedal("stop"),
                "ped:discontinue" => DirKind::Pedal("discontinue"),
                "ped:resume" => DirKind::Pedal("resume"),
                "8va" => DirKind::Octave(1),
                "15ma" => DirKind::Octave(2),
                "8vb" => DirKind::Octave(-1),
                "15mb" => DirKind::Octave(-2),
                "loco" => DirKind::Octave(0),
                "8va:voice" => DirKind::OctaveVoice(1),
                "15ma:voice" => DirKind::OctaveVoice(2),
                "8vb:voice" => DirKind::OctaveVoice(-1),
                "15mb:voice" => DirKind::OctaveVoice(-2),
                // an ottava line opened that is never closed, and a `\loco` that closes none
                "8va:open" | "15ma:open" | "8vb:open" | "15mb:open" | "8va:voice:open"
                | "15ma:voice:open" | "8vb:voice:open" | "15mb:voice:open" | "loco:end" => {
                    alone = true;
                    let o = match d.split(':').next() {
                        Some("8va") => 1,
                        Some("15ma") => 2,
                        Some("8vb") => -1,
                        Some("15mb") => -2,
                        _ => 0,
                    };
                    if d.contains(":voice") {
                        DirKind::OctaveVoice(o)
                    } else {
                        DirKind::Octave(o)
                    }
                }
                _ if is_dynamic(d) => DirKind::Dynamic(d.to_owned()),
                // a loudness played with nothing printed: `\loud:72`
                _ if d.starts_with("loud:") => {
                    DirKind::Loudness(loudness_of(&d["loud:".len()..], t)?)
                }
                _ => {
                    let unknown = || {
                        refuse!(Refused::Syntax(Syntax::Mark), "unknown mark \\{d} (dynamics like \\p, \\< \\> \\!, \\clef:bass, \
                             \\key:2, \\tempo:4=96, \\chord:Cm7, \\mark:A, \\ped \\ped^ \\ped* \\ped:discontinue \\ped:resume, \
                             \\8va \\8vb \\15ma \\15mb \\loco, \\8va:voice, \\--, \\fig:6/4)")
                    };
                    if let Some(c) = d.strip_prefix("clef:") {
                        DirKind::Clef(clef_named(c)?)
                    } else if let Some(k) = d.strip_prefix("key:") {
                        // `\key:-3`, `\key:2:minor`
                        let (f, mode) = k.split_once(':').unwrap_or((k, ""));
                        let fifths: i8 = f
                            .parse()
                            .ok()
                            .filter(|f| (-7..=7).contains(f))
                            .ok_or_else(|| {
                                refuse!(
                                    Refused::Syntax(Syntax::Key),
                                    "{t}: a key is its fifths, -7 to 7 (\\key:-3)"
                                )
                            })?;
                        if !matches!(mode, "" | "major" | "minor") && !OTHER_MODES.contains(&mode) {
                            return Err(refuse!(
                                Refused::Syntax(Syntax::Key),
                                "{t}: mode is major or minor (\\key:-3:minor)"
                            ));
                        }
                        DirKind::Key(fifths, mode.to_owned())
                    } else if let Some(c) = d.strip_prefix("chordtext:") {
                        // a chord symbol of text alone: `\chordtext:4`, `\chordtext:"V7"` (one
                        // with a root and a kind is `\chord:`; what is neither is refused as it
                        // was before there was any)
                        match text_of(c) {
                            Ok(c) if !is_chord_symbol(&c) => DirKind::Harmony(c),
                            _ => return Err(unknown()),
                        }
                    } else if let Some(c) = d.strip_prefix("chord:") {
                        let c = text_of(c)?;
                        harmony_xml(&c, None)?;
                        DirKind::Harmony(c)
                    } else if let Some(m) = d.strip_prefix("dyn:") {
                        // words as a dynamic: `\dyn:"più f"`, `\dyn:dolce`
                        DirKind::Dynamic(text_of(m).map_err(|_| unknown())?)
                    } else if let Some(m) = d.strip_prefix("mark:") {
                        DirKind::Rehearsal(text_of(m)?)
                    } else if let Some(g) = d.strip_prefix("sym:") {
                        // a symbol placed by itself: a SMuFL glyph by its name
                        DirKind::Symbol(glyph_name(g, t)?.to_owned())
                    } else if let Some(r) = d.strip_prefix("--") {
                        // `\--`, named `\--2`, alone `\--:end`, drawn `\--:down`
                        let (k, lone, b) = dashes_tail(r, "end", t)?;
                        (name, alone, drawn) = (k, lone, b);
                        DirKind::DashesStop
                    } else if let Some(b) = d.strip_prefix("barline:") {
                        // a barline inside the bar, where it stands: `\barline:dotted`
                        DirKind::Barline(middle_style(b).ok_or_else(|| {
                            refuse!(
                                Refused::Syntax(Syntax::Barline),
                                "{t}: a barline inside the bar is one of final, double, none, \
                                 dashed, dotted, heavy, heavy-heavy, tick, short"
                            )
                        })?)
                    } else if let Some(m) = d.strip_prefix("tempo:") {
                        // `\tempo:"Più mosso"`, `\tempo:"Più mosso":4=96`, `\tempo:4=96!`
                        let (words, bpm) = if m.starts_with('"') {
                            let (words, rest) = quoted(m)?;
                            (words, rest.strip_prefix(':'))
                        } else {
                            (String::new(), Some(m))
                        };
                        match bpm {
                            // `\tempo:"Bewegt (":4=_!:4=72`: the tempo played beside a mark
                            Some(b) => {
                                DirKind::Tempo(words, Some(mark_and_played(b, |c| c == ':')?))
                            }
                            None => DirKind::Tempo(words, None),
                        }
                    } else if let Some(f) = d.strip_prefix("fig:") {
                        let figs: Vec<String> = f.split('/').map(str::to_owned).collect();
                        for g in &figs {
                            figure_xml(g)?;
                        }
                        DirKind::Figures(figs)
                    } else {
                        return Err(unknown());
                    }
                }
            };
            let id = doc.new_mark_id();
            if let Some(b) = drawn {
                doc.brackets.insert(id, b);
            }
            if let Some(k) = name {
                doc.dash_names.insert(id, k);
            }
            if alone {
                doc.lone_marks.insert(id);
            }
            // (a loudness equal to its dynamic's own is derived: not held)
            if let (Some(l), DirKind::Dynamic(name)) = (loud, &kind) {
                if Loudness::of_dynamic(name) != Some(l) {
                    doc.loudness.insert(id, l);
                }
            }
            items.push(Item::Dir(DirEv {
                kind,
                at: Q::ZERO,
                id,
            }));
            continue;
        }
        if let Some(w) = t.strip_prefix('^').or_else(|| t.strip_prefix('_')) {
            if w.starts_with('"') {
                let (text, rest) = quoted(w)?;
                // `--` after the words: a line of dashes runs on from them, to `\--`; drawn as
                // a bracket, `--:solid:down`; named, `--2` (to `\--2`); to nothing, `--:open`
                let (name, alone, drawn) = match rest.strip_prefix("--") {
                    Some(r) => dashes_tail(r, "open", t)?,
                    None if rest.is_empty() => (None, false, None),
                    None => {
                        return Err(refuse!(
                            Refused::Syntax(Syntax::Quote),
                            "text after the closing quote of {t}"
                        ))
                    }
                };
                let id = doc.new_mark_id();
                if let Some(b) = drawn {
                    doc.brackets.insert(id, b);
                }
                if let Some(k) = name {
                    doc.dash_names.insert(id, k);
                }
                if alone {
                    doc.lone_marks.insert(id);
                }
                items.push(Item::Dir(DirEv {
                    kind: DirKind::Words {
                        text,
                        above: t.starts_with('^'),
                        dashes: rest.starts_with("--"),
                    },
                    at: Q::ZERO,
                    id,
                }));
                continue;
            }
        }
        let mut s = t;
        let mut grace = None;
        let mut after = false;
        if let Some(r) = s.strip_prefix("gsa:") {
            grace = Some(true);
            after = true;
            s = r;
        } else if let Some(r) = s.strip_prefix("ga:") {
            grace = Some(false);
            after = true;
            s = r;
        } else if let Some(r) = s.strip_prefix("gs:") {
            grace = Some(true);
            s = r;
        } else if let Some(r) = s.strip_prefix("g:") {
            grace = Some(false);
            s = r;
        }
        // the body: chord, rest or pitch, up to the duration's slash
        let (head, tail) = if s.starts_with('<') {
            let end = s
                .find('>')
                .ok_or_else(|| refuse!(Refused::Syntax(Syntax::Chord), "unclosed chord {t}"))?;
            (&s[..=end], &s[end + 1..])
        } else {
            let end = s
                .find(['/', '(', ')', '-', '[', ']', '@'])
                .unwrap_or(s.len());
            // a pitch's own ! ? ~ stay with it; `~` after the duration is the note's
            (&s[..end], &s[end..])
        };
        let kind = if head.starts_with('<') {
            let inner = &head[1..head.len() - 1];
            let ps: Vec<Pitch> = inner
                .split_whitespace()
                .map(chord_pitch)
                .collect::<Result<_>>()?;
            if ps.len() < 2 {
                return Err(refuse!(
                    Refused::Syntax(Syntax::Chord),
                    "a chord {t} needs two pitches or more"
                ));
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
        let mut own_scale: Option<(u32, u32)> = None;
        if let Some(r) = rest.strip_prefix('/') {
            let digits: String = r.chars().take_while(|c| c.is_ascii_digit()).collect();
            let after = &r[digits.len()..];
            let dots = after.chars().take_while(|&c| c == '.').count() as u32;
            let b: u32 = match digits.as_str() {
                "0" => BREVE,
                "00" => LONG,
                "000" => MAXIMA,
                d => d.parse().within("duration after /")?,
            };
            if ![1, 2, 4, 8, 16, 32, 64, 128, 256, BREVE, LONG, MAXIMA].contains(&b) {
                return Err(refuse!(
                    Refused::Syntax(Syntax::Duration),
                    "{t}: a duration is /1 /2 /4 /8 /16 /32 /64 /128 or /256, /0 (a double whole \
                     note), /00 (a long) or /000"
                ));
            }
            own = Some((b, dots));
            rest = &after[dots as usize..];
            // `*2/3`, `*2`: the note lasts that share of the value written
            if let Some(r) = rest.strip_prefix('*') {
                let n: String = r.chars().take_while(|c| c.is_ascii_digit()).collect();
                let mut r = &r[n.len()..];
                let mut d = String::from("1");
                if let Some(q) = r.strip_prefix('/') {
                    d = q.chars().take_while(|c| c.is_ascii_digit()).collect();
                    r = &q[d.len()..];
                }
                let share = n.parse::<u32>().ok().zip(d.parse::<u32>().ok());
                let Some((n, d)) = share.filter(|&(n, d)| n > 0 && d > 0 && n != d) else {
                    return Err(refuse!(Refused::Syntax(Syntax::Duration), "{t}: after `*` comes the share of its value the note lasts, like /8*2/3 or /4*3/2"));
                };
                // (a whole bar's rest lasts its share of the bar: `R/1*1/4`, a pickup's of a
                // quarter under 4/4)
                if grace.is_some() {
                    return Err(refuse!(
                        Refused::Syntax(Syntax::Duration),
                        "{t}: only what takes its written time can last a share of it"
                    ));
                }
                own_scale = Some((n, d));
                rest = r;
            }
        } else if grace.is_some() {
            return Err(refuse!(
                Refused::Syntax(Syntax::Duration),
                "{t}: a grace note gives its own duration (like g:d5/16)"
            ));
        } else if kind == Kind::BarRest {
            // R takes the bar's length later
        } else if base.is_none() {
            return Err(refuse!(
                Refused::Syntax(Syntax::Duration),
                "{t}: the line's first note needs its duration (like /8)"
            ));
        }
        // a grace note's value is its own and leaves the line's running one
        if grace.is_none() && own.is_some() {
            base = own;
            base_scale = own_scale.filter(|_| kind != Kind::BarRest);
        }
        // (the share goes with the value: it carries on with it, and a new value ends it)
        let scale = match (own, grace) {
            (Some(_), _) => own_scale,
            (None, None) if kind != Kind::BarRest => base_scale,
            _ => None,
        };
        let (b, dots) = own.or(base).unwrap_or((1, 0));
        let mut ev = NoteEv {
            kind,
            base: b,
            dots,
            tuplets: Vec::new(),
            fingers: Vec::new(),
            tremolo: None,
            gliss_start: false,
            on_staff: None,
            grace,
            steal: 0,
            notehead: None,
            head_fill: None,
            cue: false,
            scale,
            wavy_start: false,
            wavy_stop: false,
            wavy_whole: false,
            silent: false,
            slur_starts: 0,
            slur_stops: 0,
            named_slur_starts: Vec::new(),
            named_slur_stops: Vec::new(),
            articulations: Vec::new(),
            lyrics: std::collections::BTreeMap::new(),
            dur: Q::ZERO,
            onset: Q::ZERO,
            manual_beam: in_manual,
        };
        // suffixes
        let mut cs = rest;
        let mut ends_manual = false;
        // (a grace note before its note whose slur begins `(>`)
        let mut early = false;
        // (the ends of spans said alone on it: `(:open`, `):end`, `-trstart:open`, ...)
        let mut alone = LoneNote::default();
        let mut pdf_source = None;
        while !cs.is_empty() {
            if let Some(r) = cs.strip_prefix("-pdfsrc:") {
                let n = r.bytes().take_while(u8::is_ascii_digit).count();
                if pdf_source.is_some() || !matches!(ev.kind, Kind::Pitches(_)) {
                    return Err(refuse!(
                        Refused::Syntax(Syntax::Mark),
                        "invalid PDF source tag"
                    ));
                }
                pdf_source = Some(r[..n].parse::<usize>()?);
                cs = &r[n..];
                continue;
            }
            // (`~:end`, `~:open`: a tie's curve into it from no note, from it to none)
            let lone = ["~:end", "~:open"].into_iter().find(|w| cs.starts_with(w));
            if let Some(w) = lone {
                let Kind::Pitches(ps) = &mut ev.kind else {
                    return Err(refuse!(
                        Refused::Syntax(Syntax::Mark),
                        "{t}: a rest cannot be tied"
                    ));
                };
                for p in ps {
                    if w == "~:end" {
                        p.tie_end = true;
                    } else {
                        p.tie_open = true;
                    }
                }
                cs = &cs[w.len()..];
            } else if let Some(r) = cs.strip_prefix('~') {
                // (`~~`: held over the notes that follow, to the part's next note of the pitch;
                // `~=`: onto its voice's next note, the same sound spelt otherwise; `~g`: onto
                // the grace note its voice goes on with)
                let held = r.starts_with('~');
                let respelt = r.starts_with('=');
                let to_grace = r.starts_with('g') && ev.grace.is_none();
                if let Kind::Pitches(ps) = &mut ev.kind {
                    for p in ps {
                        p.tie = true;
                        p.held |= held;
                        p.respelt |= respelt;
                        p.to_grace |= to_grace;
                    }
                } else {
                    return Err(refuse!(
                        Refused::Syntax(Syntax::Mark),
                        "{t}: a rest cannot be tied"
                    ));
                }
                cs = r
                    .strip_prefix('~')
                    .or_else(|| r.strip_prefix('='))
                    .or_else(|| r.strip_prefix('g').filter(|_| to_grace))
                    .unwrap_or(r);
            } else if let Some(r) = cs.strip_prefix("(:open") {
                // (a slur from it to nothing, and one into it from nothing: paired with none)
                alone.slur_opens += 1;
                cs = r;
            } else if let Some(r) = cs.strip_prefix("):end") {
                alone.slur_ends += 1;
                cs = r;
            } else if let Some(r) = cs
                .strip_prefix("(>")
                .filter(|_| ev.grace.is_some() && !after && !early)
            {
                // (`(>`: a grace note's slur, begun before the marks at its time)
                ev.slur_starts += 1;
                early = true;
                cs = r;
            } else if let Some(r) = cs.strip_prefix('(') {
                // (`(2`: a slur with a name, ended by `)2`)
                match r.chars().next().and_then(|c| c.to_digit(10)) {
                    Some(0) => {
                        return Err(refuse!(
                            Refused::Syntax(Syntax::SlurName),
                            "{t}: a slur's name is 1 to 9"
                        ))
                    }
                    Some(k) => {
                        ev.named_slur_starts.push(k as u8);
                        cs = &r[1..];
                        // (`(2>`: as `(>`, the slur named)
                        if let Some(r) = cs
                            .strip_prefix('>')
                            .filter(|_| ev.grace.is_some() && !after && !early)
                        {
                            early = true;
                            cs = r;
                        }
                    }
                    None => {
                        ev.slur_starts += 1;
                        cs = r;
                    }
                }
            } else if let Some(r) = cs.strip_prefix(')') {
                match r.chars().next().and_then(|c| c.to_digit(10)) {
                    Some(0) => {
                        return Err(refuse!(
                            Refused::Syntax(Syntax::SlurName),
                            "{t}: a slur's name is 1 to 9"
                        ))
                    }
                    Some(k) => {
                        ev.named_slur_stops.push(k as u8);
                        cs = &r[1..];
                    }
                    None => {
                        ev.slur_stops += 1;
                        cs = r;
                    }
                }
            } else if let Some(r) = cs.strip_prefix('[') {
                if in_manual.is_some() {
                    return Err(refuse!(
                        Refused::Syntax(Syntax::Beam),
                        "{t}: a beam group is already open"
                    ));
                }
                beam_group += 1;
                in_manual = Some(beam_group);
                ev.manual_beam = in_manual;
                cs = r;
            } else if let Some(r) = cs.strip_prefix(']') {
                if in_manual.is_none() {
                    return Err(refuse!(
                        Refused::Syntax(Syntax::Beam),
                        "{t}: `]` with no beam group open"
                    ));
                }
                ends_manual = true;
                cs = r;
            } else if let Some(r) = cs.strip_prefix('@') {
                // drawn on another staff of the part: `@2`
                let d: String = r.chars().take_while(|c| c.is_ascii_digit()).collect();
                let st: u8 = d.parse().map_err(|_| {
                    refuse!(
                        Refused::Syntax(Syntax::Target),
                        "{t}: `@` names the staff the note is drawn on, like @2"
                    )
                })?;
                if st == 0 {
                    return Err(refuse!(
                        Refused::Syntax(Syntax::Target),
                        "{t}: staves count from 1"
                    ));
                }
                ev.on_staff = Some(st);
                cs = &r[d.len()..];
            } else if let Some(r) = cs
                .strip_prefix("-f")
                .filter(|r| r.starts_with(|c: char| c.is_ascii_digit()))
            {
                // fingering: `-f3`, or one per chord note `-f135`
                let d: String = r.chars().take_while(|c| c.is_ascii_digit()).collect();
                ev.fingers = d.bytes().map(|b| b - b'0').collect();
                if ev.fingers.iter().any(|&f| !(1..=5).contains(&f)) {
                    return Err(refuse!(
                        Refused::Syntax(Syntax::Mark),
                        "{t}: fingers are 1 to 5"
                    ));
                }
                let n = match &ev.kind {
                    Kind::Pitches(ps) => ps.len(),
                    _ => {
                        return Err(refuse!(
                            Refused::Syntax(Syntax::Mark),
                            "{t}: a rest has no fingering"
                        ))
                    }
                };
                if ev.fingers.len() != 1 && ev.fingers.len() != n {
                    return Err(refuse!(
                        Refused::Syntax(Syntax::Mark),
                        "{t}: one finger, or one for each of the chord's {n} notes"
                    ));
                }
                cs = &r[d.len()..];
            } else if let Some(r) = cs.strip_prefix("-trem") {
                // tremolo strokes: `-trem3`, `-trem3=` with the next note
                let d: String = r.chars().take_while(|c| c.is_ascii_digit()).collect();
                let k: u8 = d.parse().map_err(|_| {
                    refuse!(
                        Refused::Syntax(Syntax::Tremolo),
                        "{t}: a tremolo gives its strokes, like -trem3"
                    )
                })?;
                if !(1..=4).contains(&k) {
                    return Err(refuse!(
                        Refused::Syntax(Syntax::Tremolo),
                        "{t}: a tremolo has 1 to 4 strokes"
                    ));
                }
                let r = &r[d.len()..];
                if let Some(r) = r.strip_prefix('=') {
                    ev.tremolo = Some((k, "start"));
                    cs = r;
                } else {
                    ev.tremolo = Some((k, "single"));
                    cs = r;
                }
                if !matches!(ev.kind, Kind::Pitches(_)) {
                    return Err(refuse!(
                        Refused::Syntax(Syntax::Tremolo),
                        "{t}: a rest has no tremolo"
                    ));
                }
            } else if let Some(r) = cs.strip_prefix("-acc:none") {
                // its accidental not shown where the rules show one: every pitch's
                match &mut ev.kind {
                    Kind::Pitches(ps) => {
                        for p in ps {
                            p.drawn.accidental_hidden = true;
                        }
                    }
                    _ => {
                        return Err(refuse!(
                            Refused::Syntax(Syntax::Mark),
                            "{t}: a rest has no accidental to leave out (-acc:none)"
                        ))
                    }
                }
                cs = r;
            } else if let Some(r) = cs.strip_prefix("-head:") {
                let w: String = r.chars().take_while(|c| c.is_ascii_alphabetic()).collect();
                // filled or hollow against its value, whatever its shape; else the shape
                match w.as_str() {
                    "filled" => ev.head_fill = Some(true),
                    "hollow" => ev.head_fill = Some(false),
                    // (every head of it in parentheses)
                    "paren" => {
                        if let Kind::Pitches(ps) = &mut ev.kind {
                            for p in ps {
                                p.drawn.parentheses = true;
                            }
                        }
                    }
                    _ => {
                        ev.notehead = Some(head_named(&w).ok_or_else(|| {
                            refuse!(Refused::Syntax(Syntax::Mark), "{t}: unknown notehead -head:{w} (x diamond triangle slash square cross circlex none, filled hollow)")
                        })?)
                    }
                }
                if !matches!(ev.kind, Kind::Pitches(_)) {
                    return Err(refuse!(
                        Refused::Syntax(Syntax::Mark),
                        "{t}: a rest has no notehead"
                    ));
                }
                cs = &r[w.len()..];
            } else if let Some(r) = cs
                .strip_prefix("-cue")
                .filter(|r| !r.starts_with(|c: char| c.is_ascii_alphanumeric()))
            {
                // printed small, taking its time (a second verse's other rhythm, an ossia)
                if matches!(ev.kind, Kind::Space | Kind::BarRest) {
                    return Err(refuse!(
                        Refused::Syntax(Syntax::Mark),
                        "{t}: only a note or a rest is printed small"
                    ));
                }
                // `-cue:silent`: a cue note, small and not played
                match r.strip_prefix(":silent") {
                    Some(r) => {
                        ev.silent = true;
                        cs = r;
                    }
                    None => {
                        ev.cue = true;
                        cs = r;
                    }
                }
            } else if let Some((w, r)) = ["-trline", "-trstart", "-trstop"]
                .iter()
                .find_map(|w| Some((*w, cs.strip_prefix(w)?)))
                .filter(|(_, r)| !r.starts_with(|c: char| c.is_ascii_alphabetic()))
            {
                // a trill with its wavy line: over this note alone (`-trline`), or from this
                // note (`-trstart`) to the end of a later one (`-trstop`)
                if !matches!(ev.kind, Kind::Pitches(_)) {
                    return Err(refuse!(
                        Refused::Syntax(Syntax::Mark),
                        "{t}: a trill's line starts and ends on a note"
                    ));
                }
                match w {
                    "-trline" => ev.wavy_whole = true,
                    "-trstart" => ev.wavy_start = true,
                    _ => ev.wavy_stop = true,
                }
                // (a line to nothing, `-trstart:open`; one from nothing, `-trstop:end`)
                let (r, by_itself) = match w {
                    "-trstart" => r.strip_prefix(":open").map_or((r, false), |r| (r, true)),
                    "-trstop" => r.strip_prefix(":end").map_or((r, false), |r| (r, true)),
                    _ => (r, false),
                };
                if by_itself {
                    if w == "-trstart" {
                        alone.trill_open = true;
                    } else {
                        alone.trill_end = true;
                    }
                }
                if (ev.wavy_whole && ev.wavy_start) || (w != "-trstop" && has_trill(&ev)) {
                    return Err(refuse!(
                        Refused::Syntax(Syntax::Mark),
                        "{t}: one trill a note (-tr, -trline or -trstart)"
                    ));
                }
                if w != "-trstop" {
                    ev.articulations.push("trill-mark".to_owned());
                }
                cs = r;
                // (the accidental over the trill: `-trline:natural`)
                if let (true, Some((v, len))) = (w != "-trstop", accidental_after(cs)) {
                    ev.articulations
                        .push(crate::tables::ornament_accidental("trill-mark", v));
                    cs = &cs[len..];
                }
            } else if let Some(r) = cs.strip_prefix("-gliss:end") {
                // (a glissando into it from nothing)
                alone.gliss_end = true;
                cs = r;
            } else if let Some(r) = cs.strip_prefix("-gliss") {
                ev.gliss_start = true;
                // (`-gliss:open`: one to nothing)
                cs = match r.strip_prefix(":open") {
                    Some(r) => {
                        alone.gliss_open = true;
                        r
                    }
                    None => r,
                };
            } else if let Some(r) = cs
                .strip_prefix("-hidden")
                .filter(|r| !r.starts_with(|c: char| c.is_ascii_alphabetic()))
            {
                // a rest not printed that carries a mark (`r/4-hidden-fermata`): said first
                if !ev.articulations.iter().any(|a| a == "hidden") {
                    ev.articulations.insert(0, "hidden".to_owned());
                }
                cs = r;
            } else if let Some(r) = cs
                .strip_prefix("-string")
                .filter(|r| r.starts_with(|c: char| c.is_ascii_digit()))
            {
                // the string a note is played on: `-string2`, or one per chord note `-string432`
                let d: String = r.chars().take_while(|c| c.is_ascii_digit()).collect();
                let n = match &ev.kind {
                    Kind::Pitches(ps) => ps.len(),
                    _ => {
                        return Err(refuse!(
                            Refused::Syntax(Syntax::Mark),
                            "{t}: a rest is on no string"
                        ))
                    }
                };
                if d.contains('0') || (d.len() != 1 && d.len() != n) {
                    return Err(refuse!(
                        Refused::Syntax(Syntax::Mark),
                        "{t}: one string (from 1), or one for each of the chord's {n} notes"
                    ));
                }
                ev.articulations.push(format!("string:{d}"));
                cs = &r[d.len()..];
            } else if let Some(r) = cs.strip_prefix("-sym:") {
                // a symbol on the note: a SMuFL glyph by its name (`-sym:articStaccatoBelow`)
                let g: String = r.chars().take_while(char::is_ascii_alphanumeric).collect();
                ev.articulations
                    .push(format!("symbol:{}", glyph_name(&g, t)?));
                cs = &r[g.len()..];
            } else if let Some(r) = cs
                .strip_prefix("-fret")
                .filter(|r| r.starts_with(|c: char| c.is_ascii_digit()))
            {
                // the fret: `-fret3`, a chord's low to high `-fret0,2,2`
                let d: String = r
                    .chars()
                    .take_while(|c| c.is_ascii_digit() || *c == ',')
                    .collect();
                let d = d.trim_end_matches(',');
                let n = match &ev.kind {
                    Kind::Pitches(ps) => ps.len(),
                    _ => {
                        return Err(refuse!(
                            Refused::Syntax(Syntax::Mark),
                            "{t}: a rest has no fret"
                        ))
                    }
                };
                let frets = d.split(',').count();
                if d.split(',').any(|f| f.parse::<u8>().is_err()) || (frets != 1 && frets != n) {
                    return Err(refuse!(
                        Refused::Syntax(Syntax::Mark),
                        "{t}: one fret, or one for each of the chord's {n} notes (-fret0,2,2)"
                    ));
                }
                ev.articulations.push(format!("fret:{d}"));
                cs = &r[d.len()..];
            } else if let Some(r) = cs.strip_prefix('-') {
                let mut orn_accidental = None;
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
                        // a harmonic is a note's; an artificial one a chord's: the stopped
                        // note, the one touched, and the one that sounds if printed
                        let pitches = match &ev.kind {
                            Kind::Pitches(ps) => ps.len(),
                            _ => 0,
                        };
                        // a bracket that says a chord is not spread: a note's or a chord's, from
                        // its lowest note to its highest
                        if w == "nonarp" && pitches == 0 {
                            return Err(refuse!(
                                Refused::Syntax(Syntax::Mark),
                                "{t}: a non-arpeggiate bracket is a note's or a chord's, not a rest's"
                            ));
                        }
                        if w == "harm" && pitches == 0 {
                            return Err(refuse!(
                                Refused::Syntax(Syntax::Mark),
                                "{t}: a rest has no harmonic"
                            ));
                        }
                        if w == "lv" && pitches == 0 {
                            return Err(refuse!(
                                Refused::Syntax(Syntax::Mark),
                                "{t}: a rest does not ring on"
                            ));
                        }
                        if w == "aharm" && !(2..=3).contains(&pitches) {
                            return Err(refuse!(Refused::Syntax(Syntax::Mark), "{t}: an artificial harmonic is a chord of the stopped note and the one touched (and the one that sounds)"));
                        }
                        let n = match w.as_str() {
                            "fermata" => "fermata",
                            "fermatabelow" => "fermata:inverted:",
                            "shortfermata" => "fermata:upright:angled",
                            "longfermata" => "fermata:upright:square",
                            "tr" => "trill-mark",
                            "turn" => "turn",
                            _ if turn_mark.is_some() => "turn",
                            "mordent" => "mordent",
                            "prall" => "inverted-mordent",
                            "arp" => "arpeggiate",
                            "nonarp" => "non-arpeggiate",
                            "breath" => "breath-mark",
                            _ => match MARKS.iter().find(|m| m.0 == w) {
                                Some(m) => m.1,
                                None => return Err(refuse!(Refused::Syntax(Syntax::Mark), "{t}: unknown mark -{w} (-. -> -_ -^ -' -fermata -tr -turn -turnsharp -turnflat -turnnatural -sharpturn -flatturn -naturalturn -mordent -prall -arp -breath -upbow -downbow -harm -aharm -open -stopped -snap ...)")),
                            },
                        };
                        // (a trill's or a mordent's accidental: `-tr:natural`, `-prall:sharp`)
                        let after = &r[w.len()..];
                        match (n, accidental_after(after)) {
                            ("trill-mark" | "inverted-mordent" | "mordent", Some((v, len))) => {
                                orn_accidental = Some(crate::tables::ornament_accidental(n, v));
                                (n, w.len() + len)
                            }
                            _ => (n, w.len()),
                        }
                    }
                    _ => {
                        return Err(refuse!(
                            Refused::Syntax(Syntax::Mark),
                            "{t}: `-` must be followed by a mark"
                        ))
                    }
                };
                if name == "trill-mark" && has_trill(&ev) {
                    return Err(refuse!(
                        Refused::Syntax(Syntax::Mark),
                        "{t}: one trill a note (-tr, -trline or -trstart)"
                    ));
                }
                // one turn, however many accidentals it carries
                if !(name == "turn" && ev.articulations.iter().any(|a| a == "turn")) {
                    ev.articulations.push(name.to_owned());
                }
                if let Some(a) = orn_accidental.take() {
                    ev.articulations.push(a);
                }
                cs = &r[len..];
            } else {
                return Err(refuse!(
                    Refused::Syntax(Syntax::Mark),
                    "{t}: cannot read {cs:?}"
                ));
            }
        }
        // a mark that could not be written is refused, not dropped: time with nothing written
        // carries none, and a rest none that is a note's alone
        match &ev.kind {
            Kind::Space
                if !ev.articulations.is_empty()
                    || ev.slur_starts + ev.slur_stops > 0
                    || !ev.named_slur_starts.is_empty()
                    || !ev.named_slur_stops.is_empty()
                    || ev.gliss_start =>
            {
                return Err(refuse!(
                    Refused::Syntax(Syntax::Mark),
                    "{t}: time with nothing written (`s`) carries no mark; a rest (`r`) can"
                ));
            }
            Kind::Rest | Kind::BarRest => {
                let of_notes = |a: &&String| TECHNICAL.contains(&a.as_str()) || *a == "arpeggiate";
                if let Some(a) = ev.articulations.iter().find(of_notes) {
                    return Err(refuse!(
                        Refused::Syntax(Syntax::Mark),
                        "{t}: a rest has no {a}"
                    ));
                }
                // (a rest not printed is said so for the marks it carries; with none it is `s`)
                if is_hidden(&ev) && !hidden_carries(&ev) {
                    return Err(refuse!(
                        Refused::Syntax(Syntax::Mark),
                        "{t}: a rest not printed (-hidden) carries a mark; one with none is `s`"
                    ));
                }
            }
            Kind::Pitches(_) if is_hidden(&ev) => {
                return Err(refuse!(
                    Refused::Syntax(Syntax::Mark),
                    "{t}: only a rest is not printed (-hidden); a note's head not drawn is -head:none"
                ));
            }
            _ => {}
        }
        let idx = doc.notes.len();
        if after {
            let Some((main, graces)) = after_of.as_mut() else {
                return Err(refuse!(
                    Refused::Syntax(Syntax::Grace),
                    "{t}: a grace note after its note (ga:) follows a note in its line"
                ));
            };
            if !matches!(ev.kind, Kind::Pitches(_)) {
                return Err(refuse!(
                    Refused::Syntax(Syntax::Grace),
                    "{t}: a grace note is a note, not a rest"
                ));
            }
            graces.push(idx);
            let main_len = written(doc.notes[*main].base, doc.notes[*main].dots);
            let mut taken = written(ev.base, ev.dots);
            for &g in graces.iter().filter(|&&g| g != idx) {
                taken = taken.add(written(doc.notes[g].base, doc.notes[g].dots));
            }
            // (a share of the note: at most half of it)
            let pct = (taken.n() * 100 * main_len.d()) / (taken.d() * main_len.n()).max(1);
            ev.steal = pct.clamp(1, 50) as u32;
            for &g in graces.iter().filter(|&&g| g != idx) {
                doc.notes[g].steal = ev.steal;
            }
        } else if ev.grace.is_some() {
            after_of = None;
        } else if matches!(ev.kind, Kind::Pitches(_)) {
            after_of = Some((idx, Vec::new()));
        } else {
            after_of = None;
        }
        if ev.grace.is_none() {
            // the second note of an alternating tremolo
            if let Some(k) = trem_open.take() {
                if ev.tremolo.is_some() {
                    return Err(refuse!(
                        Refused::Syntax(Syntax::Tremolo),
                        "{t}: the tremolo before pairs with this note, which has its own"
                    ));
                }
                if !matches!(ev.kind, Kind::Pitches(_)) {
                    return Err(refuse!(
                        Refused::Syntax(Syntax::Tremolo),
                        "{t}: a tremolo's second note is a note, not a rest"
                    ));
                }
                ev.tremolo = Some((k, "stop"));
            } else if let Some((k, "start")) = ev.tremolo {
                trem_open = Some(k);
            }
        } else if ev.tremolo.is_some() {
            return Err(refuse!(
                Refused::Syntax(Syntax::Tremolo),
                "{t}: a grace note has no tremolo"
            ));
        }
        // a tuplet's bracket starts and ends on what takes its time: a note, a rest, or time
        // with nothing written (which MusicXML gets as a rest that is not printed, so that the
        // tuplet is whole); a grace note is no end of it
        let ends = ev.grace.is_none();
        for tp in tuplets.iter_mut() {
            ev.tuplets.push((tp.0, tp.1, tp.2 && ends, false));
            tp.4 = true;
            if ends {
                tp.2 = false;
                tp.3 = Some(idx);
            }
        }
        if !alone.is_empty() && !matches!(ev.kind, Kind::Pitches(_) | Kind::Rest | Kind::BarRest) {
            return Err(refuse!(
                Refused::Syntax(Syntax::Mark),
                "{t}: time with nothing written takes no mark"
            ));
        }
        if (alone.trill_open || alone.trill_end || alone.gliss_open || alone.gliss_end)
            && !matches!(ev.kind, Kind::Pitches(_))
        {
            return Err(refuse!(
                Refused::Syntax(Syntax::Mark),
                "{t}: a trill's line and a glissando start and end on a note"
            ));
        }
        if let Some(source) = pdf_source {
            doc.text.pdf_sources.insert(idx, source);
        }
        doc.notes.push(ev);
        doc.text.notes.push(ln);
        if early {
            doc.text.early_slurs.insert(idx);
        }
        if !alone.is_empty() {
            doc.lone_notes.insert(idx, alone);
        }
        items.push(Item::Note(idx));
        if ends_manual {
            in_manual = None;
        }
    }
    if !tuplets.is_empty() {
        return Err(refuse!(
            Refused::Syntax(Syntax::Tuplet),
            "a tuplet is still open at the end of the line"
        ));
    }
    if trem_open.is_some() {
        return Err(refuse!(
            Refused::Syntax(Syntax::Tremolo),
            "a tremolo (`-trem…=`) has no second note in its line"
        ));
    }
    if in_manual.is_some() {
        return Err(refuse!(
            Refused::Syntax(Syntax::Beam),
            "a beam group is still open at the end of the line"
        ));
    }
    join_split_tuplets(&items, &mut doc.notes);
    Ok(items)
}

/// A tuplet written as pieces around its grace notes (`3:2{ c5/8 } g:e5/16 3:2{ d5/8 e5 }`) is
/// one tuplet: where a piece is short of its members (its notes are no whole number of the
/// tuplet's units), a grace note follows it, and the next piece has its ratio, the
/// two take one bracket. A piece left short is written as it is; a reading program then makes
/// of it what it can.
pub(crate) fn join_split_tuplets(items: &[Item], notes: &mut [NoteEv]) {
    // whether notes worth `w` quarters as written fill `a` equal units of a note value
    let whole = |w: Q, a: u32| {
        let unit = Q::new(w.n(), w.d() * a as i64);
        let power = |v: i64| v > 0 && v & (v - 1) == 0;
        (unit.n() == 1 && power(unit.d())) || (unit.d() == 1 && power(unit.n()))
    };
    // the piece just closed while short: its ratio, what it holds, its last note
    let mut short: Option<(u32, u32, Q, usize)> = None;
    let mut held = Q::ZERO;
    // whether a grace note came after it
    let mut graced = false;
    for item in items {
        let Item::Note(n) = item else { continue };
        if notes[*n].grace.is_some() {
            graced = short.is_some();
            continue;
        }
        let &[(a, normal, first, last)] = notes[*n].tuplets.as_slice() else {
            short = None;
            continue;
        };
        if first {
            held = Q::ZERO;
            let joins = |s: &&(u32, u32, Q, usize)| graced && (s.0, s.1) == (a, normal);
            if let Some((_, _, before, end)) = short.as_ref().filter(joins).copied() {
                notes[end].tuplets[0].3 = false;
                notes[*n].tuplets[0].2 = false;
                held = before;
            }
        }
        held = held.add(written(notes[*n].base, notes[*n].dots));
        short = (last && !whole(held, a)).then_some((a, normal, held, *n));
        graced = false;
    }
}

/// A line of words as its tokens: apart at spaces, but for a space with a backslash before it
/// (`to\ the`: two words under one note).
pub(crate) fn lyric_tokens(body: &str) -> Vec<String> {
    let mut out = vec![String::new()];
    let mut escaped = false;
    for c in body.chars() {
        if c.is_whitespace() && !escaped {
            out.push(String::new());
        } else if let Some(t) = out.last_mut() {
            t.push(c);
        }
        escaped = c == '\\' && !escaped;
    }
    out.retain(|t| !t.is_empty());
    out
}

/// A lyric token's text, and whether its word goes on (a `-` at its end). A backslash takes the
/// character after it as it stands: `\ ` a space, `\_` `\*` `\#` `\-` `\\` the marks the format
/// reads otherwise, `\’` and `\ʼ` an apostrophe drawn so; `\u{A0}` is the character of that
/// code point (hexadecimal: a no-break space, `\u{A}` a line break), so a character that shows
/// nothing is written visibly. An apostrophe is the character the text has: the right single
/// quote and the modifier letter apostrophe (`s’io`, `lʼho`) stay as written, escaped or not,
/// as they do in words and in metadata; `'` is straight.
pub(crate) fn lyric_text(tok: &str) -> (String, bool) {
    let mut text = String::new();
    // (the hyphens at its end that are the format's, not the text's)
    let mut hyphens = 0;
    let mut cs = tok.chars();
    while let Some(c) = cs.next() {
        match (c, cs.clone().next()) {
            ('\\', Some('u')) if code_point(cs.as_str()).is_some() => {
                let (ch, len) = code_point(cs.as_str()).expect("just seen");
                cs = cs.as_str()[len..].chars();
                match ch {
                    '_' => text.push_str(LYRIC_UNDERSCORE),
                    c => text.push(c),
                }
                hyphens = 0;
            }
            ('\\', Some(next)) => {
                cs.next();
                match next {
                    '_' => text.push_str(LYRIC_UNDERSCORE),
                    c => text.push(c),
                }
                hyphens = 0;
            }
            ('-', _) => {
                text.push('-');
                hyphens += 1;
            }
            _ => {
                text.push(c);
                hyphens = 0;
            }
        }
    }
    text.truncate(text.len() - hyphens);
    (text, hyphens > 0)
}

/// A line of metadata's text (`arranger: ...`, `arranger:+ ...`): `\u{20}` is the character of
/// that code point, as in a syllable (a space at the line's end or start, which the line would
/// lose; a carriage return's `\u{D}`); any other backslash is itself.
pub(crate) fn meta_text(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find('\\') {
        out.push_str(&rest[..i]);
        match code_point(&rest[i + 1..]) {
            Some((c, len)) => {
                out.push(c);
                rest = &rest[i + 1 + len..];
            }
            None => {
                out.push('\\');
                rest = &rest[i + 1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// `u{HEX}` at the start of `s` (after a backslash): the character, and the bytes it takes.
pub(crate) fn code_point(s: &str) -> Option<(char, usize)> {
    let hex = s.strip_prefix("u{")?;
    let end = hex.find('}')?;
    let digits = &hex[..end];
    if digits.is_empty() || digits.len() > 6 || !digits.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let ch = char::from_u32(u32::from_str_radix(digits, 16).ok()?)?;
    Some((ch, 2 + end + 1))
}

/// A SMuFL glyph's name, as `\sym:` and `-sym:` take it: letters and digits.
fn glyph_name<'a>(g: &'a str, t: &str) -> Result<&'a str> {
    if !g.is_empty() && g.chars().all(|c| c.is_ascii_alphanumeric()) {
        Ok(g)
    } else {
        Err(refuse!(
            Refused::Syntax(Syntax::Mark),
            "{t}: a symbol is a SMuFL glyph's name, its letters and digits (\\sym:segno, -sym:articStaccatoBelow)"
        ))
    }
}
