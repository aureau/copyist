//! A compiled MusicXML read back, for the checks: does the score written say what the `.fmn`
//! said? The bars and their marks ([`parse_str`]), the order they play in
//! ([`Score::playback_order`]), and every note and pedal ([`parse_events`]).
//!
//! Taken from Fermata's MusicXML reader and repeat expansion, cut to what copyist's tests and
//! examples ask of them.

mod expand;

use roxmltree::{Document, Node};

/// A score's bars, from its first part (every part has the same measures).
#[derive(Debug, Clone, Default)]
pub struct Score {
    pub bars: Vec<Bar>,
}

/// A written bar and the marks that decide where the music goes after it.
#[derive(Debug, Clone, Default)]
pub struct Bar {
    /// The printed measure number.
    pub label: String,
    /// A pickup, or another bar not counted.
    pub implicit: bool,
    /// A forward repeat sign at its start.
    pub repeat_forward: bool,
    /// A backward repeat sign at its end, with how many times the section plays.
    pub repeat_backward: Option<u32>,
    /// The ending's numbers, when the bar is under an ending's bracket.
    pub ending: Option<Vec<u32>>,
    /// The last bar under an ending's bracket.
    pub ending_last_bar: bool,
    pub segno: bool,
    pub coda: bool,
    /// "To Coda": taken only after a D.C. or D.S.
    pub to_coda: bool,
    /// "Fine": the end, only after a D.C. or D.S.
    pub fine: bool,
    pub da_capo: bool,
    pub dal_segno: bool,
    pub rehearsal: Option<String>,
    /// Its chord symbols, in the order of their places in it.
    pub harmonies: Vec<Harmony>,
}

/// A chord symbol.
#[derive(Debug, Clone, PartialEq)]
pub struct Harmony {
    /// Where it stands, in quarters from the bar's start.
    pub beat: f64,
    /// The root as a pitch class, C = 0.
    pub root: u8,
    /// MusicXML's `<kind>`: "major", "minor-seventh", "dominant" ...
    pub kind: String,
    /// The bass under a slash, as a pitch class.
    pub bass: Option<u8>,
}

impl Score {
    /// The written bars' indices in the order they are played: repeats, endings, D.C., D.S.,
    /// To Coda and Fine taken.
    pub fn playback_order(&self) -> Result<Vec<usize>, String> {
        expand::expand(&self.bars)
    }
}

/// A sounding note.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Note {
    /// The part, in the score's order from 0.
    pub part: usize,
    /// The staff it is drawn on, from 1.
    pub staff: u8,
    /// The bar, from 0.
    pub bar: usize,
    /// MIDI pitch as it sounds: a MusicXML pitch already sounds where an ottava puts it, and
    /// a transposing part's (`<transpose>`) is moved to where it sounds.
    pub pitch: u8,
    /// From the bar's start, in ticks of [`TICKS_PER_QUARTER`]. Where a part's time is its
    /// own (a piano in 6/8 under a voice in 2/4) its bars last as long as the first part's, so
    /// its notes are counted in the first part's quarters: they sound together as printed.
    pub onset: i64,
    pub duration: i64,
}

/// The pedal going down or coming up (a change is both, at one place).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pedal {
    pub part: usize,
    pub bar: usize,
    pub onset: i64,
    pub down: bool,
}

/// Every part's notes and pedal. Grace notes take no time and are left out; a cue note
/// (`<cue/>`: printed small and not played) takes its time and is left out too.
#[derive(Debug, Clone, Default)]
pub struct Events {
    /// How many parts the score has.
    pub parts: usize,
    pub notes: Vec<Note>,
    pub pedals: Vec<Pedal>,
    /// What each bar lasts, in ticks: as far as the first part's voices reach in it, whatever
    /// the time signature says (a pickup, a short bar, a cadenza's bar of no fixed length).
    pub bar_ticks: Vec<i64>,
}

pub const TICKS_PER_QUARTER: i64 = 960;

fn child<'a, 'i>(n: Node<'a, 'i>, name: &str) -> Option<Node<'a, 'i>> {
    n.children().find(|c| c.has_tag_name(name))
}

fn child_f64(n: Node, name: &str) -> Option<f64> {
    child(n, name)?.text()?.trim().parse().ok()
}

fn step_class(step: &str) -> Option<i32> {
    Some(match step.trim() {
        "C" => 0,
        "D" => 2,
        "E" => 4,
        "F" => 5,
        "G" => 7,
        "A" => 9,
        "B" => 11,
        _ => return None,
    })
}

fn document(xml: &str) -> Result<Document<'_>, String> {
    // a score names MusicXML's DTD; nothing in it is needed
    let options = roxmltree::ParsingOptions {
        allow_dtd: true,
        ..roxmltree::ParsingOptions::default()
    };
    let doc = Document::parse_with_options(xml, options).map_err(|e| e.to_string())?;
    if !doc.root_element().has_tag_name("score-partwise") {
        return Err("not a partwise score".into());
    }
    Ok(doc)
}

fn elements<'a, 'i: 'a>(n: Node<'a, 'i>, name: &'a str) -> impl Iterator<Item = Node<'a, 'i>> {
    n.children().filter(move |c| c.has_tag_name(name))
}

/// The bars and their marks.
pub fn parse_str(xml: &str) -> Result<Score, String> {
    let doc = document(xml)?;
    let root = doc.root_element();
    let first = child(root, "part").ok_or("no parts")?;
    let mut bars: Vec<Bar> = Vec::new();
    let mut open_ending: Option<Vec<u32>> = None;
    let mut coda_glyphs: Vec<usize> = Vec::new();
    let mut explicit_coda = false;
    for measure in elements(first, "measure") {
        let index = bars.len();
        let mut bar = Bar {
            label: measure.attribute("number").unwrap_or("").to_string(),
            implicit: measure.attribute("implicit") == Some("yes"),
            ..Bar::default()
        };
        let (mut started, mut stops) = (None, false);
        for node in measure.children().filter(Node::is_element) {
            match node.tag_name().name() {
                "barline" => {
                    if let Some(rep) = child(node, "repeat") {
                        match rep.attribute("direction") {
                            Some("forward") => bar.repeat_forward = true,
                            Some("backward") => {
                                let times =
                                    rep.attribute("times").and_then(|t| t.trim().parse().ok());
                                bar.repeat_backward = Some(times.unwrap_or(2));
                            }
                            _ => {}
                        }
                    }
                    if let Some(end) = child(node, "ending") {
                        match end.attribute("type") {
                            Some("start") => {
                                started = ending_numbers(end.attribute("number").unwrap_or(""))
                            }
                            Some("stop") | Some("discontinue") => stops = true,
                            _ => {}
                        }
                    }
                    bar.segno |= child(node, "segno").is_some();
                    if child(node, "coda").is_some() {
                        coda_glyphs.push(index);
                    }
                }
                "direction" => {
                    for dt in elements(node, "direction-type") {
                        for item in dt.children().filter(Node::is_element) {
                            match item.tag_name().name() {
                                "segno" => bar.segno = true,
                                "coda" => coda_glyphs.push(index),
                                "rehearsal" => {
                                    let t = item.text().unwrap_or("").trim();
                                    if !t.is_empty() && bar.rehearsal.is_none() {
                                        bar.rehearsal = Some(t.to_string());
                                    }
                                }
                                "words" => jump_words(&mut bar, item.text().unwrap_or("")),
                                _ => {}
                            }
                        }
                    }
                    if let Some(s) = child(node, "sound") {
                        explicit_coda |= sound(&mut bar, s);
                    }
                }
                "sound" => explicit_coda |= sound(&mut bar, node),
                _ => {}
            }
        }
        if let Some(n) = started {
            open_ending = Some(n);
        }
        if let Some(n) = &open_ending {
            bar.ending = Some(n.clone());
            if stops {
                bar.ending_last_bar = true;
                open_ending = None;
            }
        }
        bars.push(bar);
    }
    // coda glyphs with no <sound coda>: the last is the coda, the first its To Coda
    if !explicit_coda {
        coda_glyphs.dedup();
        if let Some(&last) = coda_glyphs.last() {
            bars[last].coda = true;
            if coda_glyphs.len() >= 2 && !bars.iter().any(|b| b.to_coda) {
                bars[coda_glyphs[0]].to_coda = true;
            }
        }
    }
    for part in elements(root, "part") {
        harmonies(part, &mut bars);
    }
    Ok(Score { bars })
}

/// A `<sound>`'s jumps. Whether it named the coda.
fn sound(bar: &mut Bar, s: Node) -> bool {
    bar.segno |= s.attribute("segno").is_some();
    bar.coda |= s.attribute("coda").is_some();
    bar.to_coda |= s.attribute("tocoda").is_some();
    bar.fine |= s.attribute("fine").is_some();
    bar.da_capo |= s.attribute("dacapo") == Some("yes");
    bar.dal_segno |= s.attribute("dalsegno").is_some();
    s.attribute("coda").is_some()
}

/// Jumps written only as words, with no `<sound>` for a player.
fn jump_words(bar: &mut Bar, text: &str) {
    let t = text.trim().to_lowercase();
    if t == "fine" {
        bar.fine = true;
    } else if t.starts_with("d.c.") || t.starts_with("da capo") {
        bar.da_capo = true;
    } else if t.starts_with("d.s.") || t.starts_with("dal segno") {
        bar.dal_segno = true;
    } else if t.starts_with("to coda") {
        bar.to_coda = true;
    }
}

/// "1", "1, 2", "1-3": an ending's numbers.
fn ending_numbers(s: &str) -> Option<Vec<u32>> {
    let mut out = Vec::new();
    for p in s.split([',', ' ']).map(|p| p.trim().trim_end_matches('.')) {
        if p.is_empty() {
            continue;
        }
        if let Some((a, b)) = p.split_once('-') {
            let (a, b): (u32, u32) = (a.trim().parse().ok()?, b.trim().parse().ok()?);
            out.extend(a..=b);
        } else {
            out.push(p.parse().ok()?);
        }
    }
    (!out.is_empty()).then_some(out)
}

fn pitch_class(n: Node, step: &str, alter: &str) -> Option<u8> {
    let s = step_class(child(n, step)?.text()?)?;
    let a = child_f64(n, alter).unwrap_or(0.0).round() as i32;
    Some((s + a).rem_euclid(12) as u8)
}

/// A part's chord symbols, each kept once over all the parts.
fn harmonies(part: Node, bars: &mut [Bar]) {
    let mut divisions = 1.0;
    for (measure, bar) in elements(part, "measure").zip(bars.iter_mut()) {
        let mut pos = 0.0;
        for node in measure.children().filter(Node::is_element) {
            let dur = || child_f64(node, "duration").unwrap_or(0.0);
            match node.tag_name().name() {
                "attributes" => {
                    if let Some(d) = child_f64(node, "divisions").filter(|&d| d > 0.0) {
                        divisions = d;
                    }
                }
                "harmony" => {
                    let Some(root) =
                        child(node, "root").and_then(|r| pitch_class(r, "root-step", "root-alter"))
                    else {
                        continue;
                    };
                    let h = Harmony {
                        beat: (pos + child_f64(node, "offset").unwrap_or(0.0)) / divisions,
                        root,
                        kind: child(node, "kind")
                            .and_then(|k| k.text())
                            .unwrap_or("")
                            .trim()
                            .to_string(),
                        bass: child(node, "bass")
                            .and_then(|b| pitch_class(b, "bass-step", "bass-alter")),
                    };
                    if !bar.harmonies.contains(&h) {
                        bar.harmonies.push(h);
                    }
                }
                "note" if child(node, "chord").is_none() && child(node, "grace").is_none() => {
                    pos += dur()
                }
                "backup" => pos = (pos - dur()).max(0.0),
                "forward" => pos += dur(),
                _ => {}
            }
        }
        bar.harmonies.sort_by(|a, b| a.beat.total_cmp(&b.beat));
    }
}

/// The times a part's staves are in, as what a bar of each lasts in quarters: staff 0 is
/// every staff's, a numbered one (`<time number="2">`) that staff's own.
#[derive(Default)]
struct Times(Vec<(u8, f64)>);

impl Times {
    fn take(&mut self, attributes: Node) {
        for time in elements(attributes, "time") {
            let staff: u8 = time
                .attribute("number")
                .and_then(|n| n.trim().parse().ok())
                .unwrap_or(0);
            if child(time, "senza-misura").is_some() {
                // no time: nothing to count the staff's bars by
                self.0.retain(|t| staff != 0 && t.0 != staff);
                continue;
            }
            let (Some(beats), Some(beat_type)) =
                (child(time, "beats"), child_f64(time, "beat-type"))
            else {
                continue;
            };
            // (beats may be a sum: 3+2)
            let beats: f64 = beats
                .text()
                .unwrap_or("")
                .split('+')
                .filter_map(|n| n.trim().parse::<f64>().ok())
                .sum();
            if beats <= 0.0 || beat_type <= 0.0 {
                continue;
            }
            if staff == 0 {
                self.0.clear();
            }
            self.0.retain(|t| t.0 != staff);
            self.0.push((staff, 4.0 * beats / beat_type));
        }
    }
    fn of(&self, staff: u8) -> Option<f64> {
        let find = |s: u8| self.0.iter().find(|t| t.0 == s).map(|t| t.1);
        find(staff).or_else(|| find(0))
    }
}

/// What a bar of the first part's first staff lasts in each measure, by its time signature.
fn first_part_bars(root: Node) -> Vec<Option<f64>> {
    let mut times = Times::default();
    let mut out = Vec::new();
    for measure in child(root, "part")
        .into_iter()
        .flat_map(|p| elements(p, "measure"))
    {
        // (the time a bar starts in: one stated later in it is the next bar's)
        if let Some(a) = child(measure, "attributes") {
            times.take(a);
        }
        out.push(times.of(1));
    }
    out
}

/// Every part's notes and pedal.
pub fn parse_events(xml: &str) -> Result<Events, String> {
    let doc = document(xml)?;
    let mut ev = Events::default();
    let first_bars = first_part_bars(doc.root_element());
    for (p, part) in elements(doc.root_element(), "part").enumerate() {
        ev.parts += 1;
        let mut divisions = 1.0;
        let mut times = Times::default();
        // the semitones a transposing part sounds from where it is written
        let mut transpose = 0i32;
        for (b, measure) in elements(part, "measure").enumerate() {
            let (mut pos, mut last, mut reach) = (0i64, 0i64, 0i64);
            if let Some(a) = child(measure, "attributes") {
                times.take(a);
            }
            // a staff whose time is its own is counted as the first part counts the bar
            let as_first = |staff: u8, t: i64| -> i64 {
                match (times.of(staff), first_bars.get(b).copied().flatten()) {
                    (Some(own), Some(first)) if own != first => {
                        (t as f64 * first / own).round() as i64
                    }
                    _ => t,
                }
            };
            for node in measure.children().filter(Node::is_element) {
                let ticks = |name: &str| {
                    let d = child_f64(node, name).unwrap_or(0.0);
                    (d * TICKS_PER_QUARTER as f64 / divisions).round() as i64
                };
                match node.tag_name().name() {
                    "attributes" => {
                        if let Some(d) = child_f64(node, "divisions").filter(|&d| d > 0.0) {
                            divisions = d;
                        }
                        if let Some(t) = child(node, "transpose") {
                            let of = |name: &str| child_f64(t, name).unwrap_or(0.0) as i32;
                            transpose = of("chromatic") + 12 * of("octave-change");
                        }
                    }
                    "note" => {
                        if child(node, "grace").is_some() {
                            continue;
                        }
                        let duration = ticks("duration");
                        let onset = if child(node, "chord").is_some() {
                            last
                        } else {
                            last = pos;
                            pos += duration;
                            last
                        };
                        // a cue note is printed and not played: it takes its time, and no more
                        if child(node, "cue").is_some() {
                            continue;
                        }
                        let Some(pitch) = child(node, "pitch") else {
                            continue;
                        };
                        let Some(step) = child(pitch, "step")
                            .and_then(|s| s.text())
                            .and_then(step_class)
                        else {
                            continue;
                        };
                        let alter = child_f64(pitch, "alter").unwrap_or(0.0).round() as i32;
                        let octave = child_f64(pitch, "octave").unwrap_or(4.0) as i32;
                        let staff = child_f64(node, "staff").unwrap_or(1.0) as u8;
                        ev.notes.push(Note {
                            part: p,
                            staff,
                            bar: b,
                            pitch: ((octave + 1) * 12 + step + alter + transpose).clamp(0, 127)
                                as u8,
                            onset: as_first(staff, onset),
                            duration: as_first(staff, onset + duration) - as_first(staff, onset),
                        });
                    }
                    "backup" => pos = (pos - ticks("duration")).max(0),
                    "forward" => pos += ticks("duration"),
                    "direction" => {
                        let staff = child_f64(node, "staff").unwrap_or(1.0) as u8;
                        let onset = as_first(staff, pos + ticks("offset"));
                        for pedal in node.descendants().filter(|n| n.has_tag_name("pedal")) {
                            let downs: &[bool] = match pedal.attribute("type") {
                                Some("start") | Some("resume") => &[true],
                                Some("stop") | Some("discontinue") => &[false],
                                Some("change") => &[false, true],
                                _ => &[],
                            };
                            for &down in downs {
                                ev.pedals.push(Pedal {
                                    part: p,
                                    bar: b,
                                    onset,
                                    down,
                                });
                            }
                        }
                    }
                    _ => {}
                }
                reach = reach.max(pos);
            }
            if p == 0 {
                ev.bar_ticks.push(reach);
            }
        }
    }
    Ok(ev)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ENDINGS: &str = r#"<score-partwise><part id="P1">
        <measure number="1"><attributes><divisions>1</divisions></attributes>
            <note><pitch><step>C</step><octave>4</octave></pitch><duration>4</duration></note></measure>
        <measure number="2"><barline location="left"><ending number="1" type="start"/></barline>
            <note><pitch><step>D</step><alter>1</alter><octave>4</octave></pitch><duration>4</duration></note>
            <barline location="right"><ending number="1" type="stop"/><repeat direction="backward"/></barline></measure>
        <measure number="3"><barline location="left"><ending number="2" type="start"/></barline>
            <harmony><root><root-step>F</root-step><root-alter>1</root-alter></root><kind>dominant</kind>
                <bass><bass-step>C</bass-step><bass-alter>1</bass-alter></bass></harmony>
            <note><pitch><step>E</step><octave>4</octave></pitch><duration>2</duration></note>
            <note><chord/><pitch><step>G</step><octave>4</octave></pitch><duration>2</duration></note>
            <direction><direction-type><pedal type="change"/></direction-type></direction>
            <note><rest/><duration>2</duration></note>
            <barline location="right"><ending number="2" type="discontinue"/></barline></measure>
    </part></score-partwise>"#;

    #[test]
    fn a_repeat_plays_its_first_ending_then_its_second() {
        let s = parse_str(ENDINGS).unwrap();
        assert_eq!(s.bars[1].ending, Some(vec![1]));
        assert_eq!(s.bars[1].repeat_backward, Some(2));
        assert_eq!(s.playback_order().unwrap(), [0, 1, 0, 2]);
        let h = &s.bars[2].harmonies[0];
        assert_eq!((h.root, h.bass, h.kind.as_str()), (6, Some(1), "dominant"));
    }

    #[test]
    fn notes_read_with_their_pitch_and_time_and_a_change_lifts_then_presses() {
        let ev = parse_events(ENDINGS).unwrap();
        assert_eq!(ev.parts, 1);
        let ns: Vec<(usize, u8, i64, i64)> = ev
            .notes
            .iter()
            .map(|n| (n.bar, n.pitch, n.onset, n.duration))
            .collect();
        assert_eq!(
            ns,
            [
                (0, 60, 0, 3840),
                (1, 63, 0, 3840),
                (2, 64, 0, 1920),
                (2, 67, 0, 1920)
            ]
        );
        let ps: Vec<(i64, bool)> = ev.pedals.iter().map(|p| (p.onset, p.down)).collect();
        assert_eq!(ps, [(1920, false), (1920, true)]);
    }

    #[test]
    fn a_ds_al_coda_goes_to_the_segno_then_the_coda() {
        let bar = |marks: &str| {
            format!("<measure>{marks}<note><rest/><duration>1</duration></note></measure>")
        };
        let xml = format!(
            "<score-partwise><part id=\"P1\">{}{}{}{}{}</part></score-partwise>",
            bar(""),
            bar("<direction><direction-type><segno/></direction-type><sound segno=\"s\"/></direction>"),
            bar("<direction><direction-type><words>To Coda</words></direction-type></direction>"),
            bar("<direction><direction-type><words>D.S. al Coda</words></direction-type></direction>"),
            bar("<direction><direction-type><coda/></direction-type><sound coda=\"c\"/></direction>"),
        );
        let s = parse_str(&xml).unwrap();
        assert_eq!(s.playback_order().unwrap(), [0, 1, 2, 3, 1, 2, 4]);
    }
}
