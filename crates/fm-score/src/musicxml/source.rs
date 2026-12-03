//! Where each measure of a MusicXML file is in its text (the source layer of
//! `docs/design/score-model.md`).
//!
//! The text is cut into pieces that follow one another with no gap and no overlap: the header,
//! then for each `<part>` its opening, each of its measures (with whatever stands before it
//! since the piece before: a comment, a blank line), and its closing, then the tail. Pieces
//! are whole lines where the elements stand on lines of their own: a measure's piece runs
//! from the start of the line `<measure` is on (when only blanks precede it there) to the end
//! of the line `</measure>` ends (when only blanks follow it), so that one measure's piece is
//! exactly what `write_measure` writes for it, and putting a measure written anew in its place
//! is a plain splice.
//!
//! The parts are the model's, in the order of the file's `<part-list>` (as a reader puts the
//! score's parts: [`Source::list_order`]); the pieces keep the order the `<part>` elements stand
//! in the text ([`Source::written_order`]), so that the text is put back together as it was.
//! A source just scanned has its parts as written, until [`Source::in_list_order`].

use std::ops::Range;

/// A part's pieces.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PartSource {
    /// The part's `id` as the file gives it (`<part id>`): the model names its parts otherwise.
    pub id: String,
    /// From the end of the piece before (the header, or the part before) to the start of its
    /// first measure's piece: the `<part ...>` tag on its line, and what follows it there.
    pub open: Range<u32>,
    /// The measures in file order.
    pub measures: Vec<MeasureSource>,
    /// From the end of the last measure to the end of the line `</part>` ends.
    pub close: Range<u32>,
}

/// A measure's pieces.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MeasureSource {
    /// What stands between the piece before and the measure: empty in the compiler's files;
    /// a comment or blank lines in others. (The first measure's is always empty: what stands
    /// before it is the part's opening.)
    pub lead: Range<u32>,
    /// The measure itself, with the blanks before it on its line and the line's end after it.
    pub body: Range<u32>,
}

/// A MusicXML text cut into the byte ranges of its header, parts and measures.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Source {
    text: String,
    header: Range<u32>,
    /// The parts' pieces, in the model's order.
    parts: Vec<PartSource>,
    /// Each of `parts`' place among the file's `<part>` elements (from 0).
    places: Vec<usize>,
    /// The ids of the `<part-list>`'s `<score-part>`s, in its order.
    list: Vec<String>,
    tail: Range<u32>,
    /// The file's first `<divisions>` of a quarter note, once the reader has found them.
    divisions: Option<i64>,
    /// Each part's measures' divisions to write into, once the reader has found them (in the
    /// order of `parts`).
    into: Vec<Vec<i64>>,
    /// Where each note was read from: its `<note>` elements (a chord's, one per pitch), or the
    /// `<forward>` or hidden rest of a space, by the note's id.
    events: std::collections::BTreeMap<usize, Vec<Range<u32>>>,
    /// Each part's: whether the file states its MIDI program (`<midi-program>`) (in the order of
    /// `parts`).
    programs: Vec<bool>,
    /// Each part's note trace, once asked for.
    traces: Traces,
}

/// Each part's [`Source::note_trace`], worked out once for all (the text parsed once, not once
/// a part): kept beside the source, not part of what it is, so two sources that differ only
/// here are equal.
#[derive(Clone, Debug, Default)]
struct Traces(std::sync::OnceLock<Vec<Trace>>);

/// A part's [`Source::note_trace`].
type Trace = Vec<Option<(usize, usize)>>;

impl PartialEq for Traces {
    fn eq(&self, _: &Traces) -> bool {
        true
    }
}

impl Eq for Traces {}

fn r32(r: Range<usize>) -> Range<u32> {
    r.start as u32..r.end as u32
}

fn us(r: &Range<u32>) -> Range<usize> {
    r.start as usize..r.end as usize
}

/// `v` put in the order `order` gives (a permutation of its places), where it has a place for
/// each (one the reader has not set yet is empty, and stays so).
fn permute<T>(v: &mut Vec<T>, order: &[usize]) {
    if v.len() == order.len() {
        let mut old: Vec<Option<T>> = std::mem::take(v).into_iter().map(Some).collect();
        *v = order.iter().filter_map(|&i| old[i].take()).collect();
    }
}

impl Source {
    /// Cut a partwise MusicXML text into its pieces. It must be well-formed XML whose root is
    /// `<score-partwise>`, with only `<measure>` elements in its parts.
    pub fn scan(text: &str) -> Result<Source, String> {
        if text.len() > u32::MAX as usize {
            return Err("the text is longer than 4 GB".into());
        }
        let doc = super::xml::parse(text)?;
        let root = doc.root_element();
        if root.tag_name().name() != "score-partwise" {
            return Err(format!(
                "the root is <{}>, not <score-partwise>",
                root.tag_name().name()
            ));
        }
        let b = text.as_bytes();
        // the start of an element's line where only blanks precede it there, else the element's
        let line_start = |at: usize| {
            let mut s = at;
            while s > 0 && matches!(b[s - 1], b' ' | b'\t') {
                s -= 1;
            }
            if s == 0 || b[s - 1] == b'\n' {
                s
            } else {
                at
            }
        };
        // the end of an element's line (after its newline) where only blanks follow it there
        let line_end = |at: usize| {
            let mut e = at;
            while e < b.len() && matches!(b[e], b' ' | b'\t') {
                e += 1;
            }
            if e == b.len() {
                e
            } else if b[e] == b'\n' {
                e + 1
            } else if b[e] == b'\r' && b.get(e + 1) == Some(&b'\n') {
                e + 2
            } else {
                at
            }
        };
        let mut parts: Vec<PartSource> = Vec::new();
        let mut list: Vec<String> = Vec::new();
        let mut header_end = None;
        for part in root.children().filter(|n| n.is_element()) {
            if part.tag_name().name() != "part" {
                if parts.is_empty() {
                    if part.tag_name().name() == "part-list" {
                        let listed = part.children().filter(|n| n.has_tag_name("score-part"));
                        list.extend(
                            listed.map(|n| n.attribute("id").unwrap_or_default().to_owned()),
                        );
                    }
                    continue;
                }
                return Err(format!("<{}> after the parts", part.tag_name().name()));
            }
            let r = part.range();
            let part_start = match parts.last() {
                Some(p) => p.close.end as usize,
                None => *header_end.insert(line_start(r.start)),
            };
            let id = part.attribute("id").unwrap_or_default().to_owned();
            let mut measures = Vec::new();
            let mut open_end = None;
            let mut at = part_start;
            for m in part.children().filter(|n| n.is_element()) {
                if m.tag_name().name() != "measure" {
                    return Err(format!(
                        "<{}> in part {id}, where only measures go",
                        m.tag_name().name()
                    ));
                }
                let mr = m.range();
                let (s, e) = (line_start(mr.start), line_end(mr.end));
                // (the part's opening runs to the first measure)
                let lead = if open_end.is_none() {
                    open_end = Some(s);
                    s..s
                } else {
                    at..s
                };
                measures.push(MeasureSource {
                    lead: r32(lead),
                    body: r32(s..e),
                });
                at = e;
            }
            // with no measure, the opening is the whole part but its closing tag
            let open_end = open_end.unwrap_or_else(|| {
                let close_tag = text[r.clone()].rfind("</").map(|i| r.start + i);
                close_tag.map_or(r.end, line_start)
            });
            if measures.is_empty() {
                at = open_end;
            }
            parts.push(PartSource {
                id,
                open: r32(part_start..open_end),
                measures,
                close: r32(at..line_end(r.end)),
            });
        }
        let Some(header_end) = header_end else {
            return Err("no <part>".into());
        };
        let tail_start = parts.last().map_or(header_end, |p| p.close.end as usize);
        Ok(Source {
            text: text.to_owned(),
            header: r32(0..header_end),
            places: (0..parts.len()).collect(),
            parts,
            list,
            tail: r32(tail_start..text.len()),
            divisions: None,
            into: Vec::new(),
            events: std::collections::BTreeMap::new(),
            programs: Vec::new(),
            traces: Traces::default(),
        })
    }

    /// The file's first statement of `<divisions>` to the quarter note (its first part's first
    /// measure's), where the reader found it. It is not what a measure is written into: the
    /// divisions may change from measure to measure ([`Source::divisions_into`]).
    pub fn divisions(&self) -> Option<i64> {
        self.divisions
    }

    /// The divisions part `part`'s (the model's) measure of bar `bar` (both from 0) is written into, where the
    /// reader found them: those in force at its start, which a reader keeps as a running value
    /// through the part, and which the measure must leave in force at its end
    /// (`musicxml::write_measure` closes a measure written in its own by stating them again).
    /// The first measure has none in force at its start: it is written into those it leaves
    /// in force at its end.
    pub fn divisions_into(&self, part: usize, bar: usize) -> Option<i64> {
        self.into.get(part)?.get(bar).copied()
    }

    /// What the reader found: the first statement, and each part's measures' divisions to
    /// write into.
    pub(crate) fn set_divisions(&mut self, first: i64, into: Vec<Vec<i64>>) {
        self.divisions = Some(first);
        self.into = into;
    }

    /// The byte ranges of the text event `id` (a note's id in the score read from it) was read
    /// from: its `<note>` elements (a chord's, one per pitch), or the `<forward>` or hidden rest
    /// of a space; none for a note the reader made (a space filling a voice's time).
    pub fn event_ranges(&self, id: usize) -> &[Range<u32>] {
        self.events.get(&id).map_or(&[], Vec::as_slice)
    }

    /// Each `<note>` element of part `part` (the model's, from 0), in document order: the
    /// note read from it and which of its pitches (in the order of `Kind::Pitches`; a chord's
    /// notes are its pitches in the order written), or `None` for a rest (a space's hidden
    /// rest too) and a `<note>` not read (in a measure the reader closed unread). Empty for a
    /// part there is not.
    pub fn note_trace(&self, part: usize) -> Vec<Option<(usize, usize)>> {
        let all = self.traces.0.get_or_init(|| self.traces_of_all());
        let place = self.places.get(part);
        place.and_then(|&w| all.get(w)).cloned().unwrap_or_default()
    }

    /// Every `<part>`'s [`Source::note_trace`], as written, the text parsed once.
    fn traces_of_all(&self) -> Vec<Trace> {
        let mut at: std::collections::HashMap<u32, (usize, usize)> = Default::default();
        for (&id, ranges) in &self.events {
            for (k, r) in ranges.iter().enumerate() {
                at.insert(r.start, (id, k));
            }
        }
        let Ok(doc) = super::xml::parse(&self.text) else {
            return Vec::new();
        };
        let parts = doc
            .root_element()
            .children()
            .filter(|n| n.has_tag_name("part"));
        parts
            .map(|p| {
                p.descendants()
                    .filter(|n| n.has_tag_name("note"))
                    .map(|n| {
                        if n.children().any(|c| c.has_tag_name("rest")) {
                            return None;
                        }
                        at.get(&(n.range().start as u32)).copied()
                    })
                    .collect()
            })
            .collect()
    }

    /// Whether the file states part `part`'s (the model's) MIDI program (`<midi-program>`), or the part's
    /// `program` is only the default.
    pub fn program_stated(&self, part: usize) -> bool {
        self.programs.get(part).copied().unwrap_or(false)
    }

    /// What the reader found: each part's program stated or not.
    pub(crate) fn set_programs_stated(&mut self, programs: Vec<bool>) {
        self.programs = programs;
    }

    /// What the reader found: where each note was read from.
    pub(crate) fn set_events(
        &mut self,
        events: std::collections::BTreeMap<usize, Vec<Range<u32>>>,
    ) {
        self.events = events;
        self.traces = Traces::default();
    }

    /// The whole text.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// Everything before the first part's piece.
    pub fn header(&self) -> &str {
        self.text.get(us(&self.header)).unwrap_or_default()
    }

    /// The header's range.
    pub fn header_range(&self) -> Range<u32> {
        self.header.clone()
    }

    /// The parts' pieces, in the model's order (`parts()[i]` is the score's part `i`): the
    /// `<part-list>`'s once the reader has put them so ([`Source::in_list_order`]), else as
    /// written.
    pub fn parts(&self) -> &[PartSource] {
        &self.parts
    }

    /// The parts (as [`Source::parts`] counts them) in the order their `<part>` elements stand
    /// in the file.
    pub fn written_order(&self) -> Vec<usize> {
        let mut order: Vec<usize> = (0..self.places.len()).collect();
        order.sort_by_key(|&i| self.places[i]);
        order
    }

    /// Part `part`'s (the model's) place among the file's `<part>` elements, from 0.
    pub fn file_place(&self, part: usize) -> Option<usize> {
        self.places.get(part).copied()
    }

    /// The order the `<part-list>` gives the parts: for each place in it, the part (as
    /// [`Source::parts`] counts them now) whose `<part>` its `<score-part>` names. A
    /// `<score-part>` with no `<part>` has no place. Where the list does not name every part
    /// once (a `<part>` whose id it does not list; an id two `<part>`s or two `<score-part>`s
    /// give), it orders none: the parts stay in the order they have.
    pub fn list_order(&self) -> Vec<usize> {
        let as_they_are: Vec<usize> = (0..self.parts.len()).collect();
        let mut seen = std::collections::BTreeSet::new();
        if !self.list.iter().all(|id| seen.insert(id.as_str())) {
            return as_they_are;
        }
        let mut order = Vec::with_capacity(self.parts.len());
        for id in &self.list {
            let mut named = self.parts.iter().enumerate().filter(|(_, p)| p.id == *id);
            match (named.next(), named.next()) {
                (Some((i, _)), None) => order.push(i),
                (None, _) => {}
                (Some(_), Some(_)) => return as_they_are,
            }
        }
        if order.len() != self.parts.len() {
            return as_they_are;
        }
        order
    }

    /// The parts put in the order `order` gives: for each new place, the part (as
    /// [`Source::parts`] counts them now) that goes there. Not a permutation: unchanged.
    pub(crate) fn reorder(&mut self, order: &[usize]) {
        let n = self.parts.len();
        let mut seen = vec![false; n];
        if order.len() != n
            || !order
                .iter()
                .all(|&i| i < n && !std::mem::replace(&mut seen[i], true))
        {
            return;
        }
        permute(&mut self.parts, order);
        permute(&mut self.places, order);
        permute(&mut self.into, order);
        permute(&mut self.programs, order);
    }

    /// The source with its parts in the `<part-list>`'s order ([`Source::list_order`]), as the
    /// reader puts the score's: what a tool that scans a file uses to count its parts as the
    /// score read from it does.
    pub fn in_list_order(mut self) -> Source {
        let order = self.list_order();
        self.reorder(&order);
        self
    }

    /// What follows the last part's piece: `</score-partwise>` and its line's end.
    pub fn tail(&self) -> &str {
        self.text.get(us(&self.tail)).unwrap_or_default()
    }

    /// The range of a part's measure (both counted from 0: the part as [`Source::parts`] counts
    /// them, the measure by its position in the part: a bar's number may repeat).
    pub fn measure_range(&self, part: usize, bar: usize) -> Option<Range<u32>> {
        Some(self.parts.get(part)?.measures.get(bar)?.body.clone())
    }

    /// A part's measure as it is in the text.
    pub fn measure(&self, part: usize, bar: usize) -> Option<&str> {
        self.measure_range(part, bar)
            .and_then(|r| self.text.get(us(&r)))
    }

    /// The text of a range (none where it is not one of the text's).
    pub fn slice(&self, r: &Range<u32>) -> &str {
        self.text.get(us(r)).unwrap_or_default()
    }

    /// Every piece's range, in order (the parts as written): they tile the text.
    pub fn pieces(&self) -> Vec<Range<u32>> {
        let mut out = vec![self.header.clone()];
        for p in self.written_order().into_iter().map(|i| &self.parts[i]) {
            out.push(p.open.clone());
            for m in &p.measures {
                out.push(m.lead.clone());
                out.push(m.body.clone());
            }
            out.push(p.close.clone());
        }
        out.push(self.tail.clone());
        out
    }

    /// Every piece put back together: the text, when the pieces tile it.
    pub fn whole(&self) -> String {
        self.pieces().iter().map(|r| self.slice(r)).collect()
    }

    /// The text with one measure's piece replaced by `new` (a measure as `write_measure`
    /// writes it).
    pub fn with_measure(&self, part: usize, bar: usize, new: &str) -> Option<String> {
        let r = us(&self.measure_range(part, bar)?);
        let mut out = String::with_capacity(self.text.len() + new.len());
        out.push_str(self.text.get(..r.start)?);
        out.push_str(new);
        out.push_str(self.text.get(r.end..)?);
        Some(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ODD: &str = "<?xml version=\"1.0\"?>\n<!-- a file -->\n<score-partwise version=\"4.0\">\n<part-list><score-part id=\"P1\"><part-name>A</part-name></score-part>\n<score-part id=\"P2\"><part-name>B</part-name></score-part></part-list>\n  <part id=\"P1\">  <!-- first -->\n\t<measure number=\"1\"><note/></measure>  \n\n  <!-- between -->\n    <measure number=\"2\"\n     width=\"3\">\n      <attributes/>\n    </measure><measure number=\"3\"/>\n  </part><part id=\"P2\"><measure number=\"1\"/></part>\r\n</score-partwise>";

    #[test]
    fn the_pieces_tile_the_text() {
        let s = Source::scan(ODD).unwrap();
        assert_eq!(s.whole(), ODD);
        let mut at = 0;
        for r in s.pieces() {
            assert_eq!(r.start, at);
            at = r.end;
        }
        assert_eq!(at as usize, ODD.len());
        assert_eq!(s.parts().len(), 2);
        assert_eq!(s.parts()[0].measures.len(), 3);
        assert_eq!(s.parts()[1].measures.len(), 1);
        assert!(s.header().ends_with("</part-list>\n"));
        assert_eq!(s.parts()[0].id, "P1");
        assert_eq!(
            s.slice(&s.parts()[0].open),
            "  <part id=\"P1\">  <!-- first -->\n"
        );
        assert_eq!(
            s.measure(0, 0),
            Some("\t<measure number=\"1\"><note/></measure>  \n")
        );
        assert_eq!(
            s.slice(&s.parts()[0].measures[1].lead),
            "\n  <!-- between -->\n"
        );
        assert!(s.measure(0, 1).unwrap().ends_with("</measure>"));
        assert_eq!(s.measure(0, 2), Some("<measure number=\"3\"/>\n"));
        assert_eq!(s.slice(&s.parts()[0].close), "  </part>");
        assert_eq!(s.slice(&s.parts()[1].open), "<part id=\"P2\">");
        assert_eq!(s.measure(1, 0), Some("<measure number=\"1\"/>"));
        assert_eq!(s.slice(&s.parts()[1].close), "</part>\r\n");
        assert_eq!(s.tail(), "</score-partwise>");
        assert_eq!(s.measure(2, 0), None);
    }

    #[test]
    fn a_measure_is_spliced() {
        let s = Source::scan(ODD).unwrap();
        let t = s
            .with_measure(0, 0, "    <measure number=\"9\"/>\n")
            .unwrap();
        let s2 = Source::scan(&t).unwrap();
        assert_eq!(s2.whole(), t);
        assert_eq!(s2.measure(0, 0), Some("    <measure number=\"9\"/>\n"));
        assert_eq!(s2.measure(0, 2), s.measure(0, 2));
        assert_eq!(s2.header(), s.header());
    }

    #[test]
    fn a_part_without_measures_and_what_is_refused() {
        let t = "<score-partwise><part-list/>\n  <part id=\"P1\">\n  </part>\n</score-partwise>\n";
        let s = Source::scan(t).unwrap();
        assert_eq!(s.whole(), t);
        assert!(s.parts()[0].measures.is_empty());
        assert_eq!(s.slice(&s.parts()[0].close), "  </part>\n");
        let empty = "<score-partwise><part id=\"P1\"/></score-partwise>";
        assert_eq!(Source::scan(empty).unwrap().whole(), empty);
        assert!(Source::scan("<score-partwise><part-list/></score-partwise>").is_err());
        assert!(Source::scan("<score-timewise/>").is_err());
        let note = "<score-partwise><part id=\"P1\"><note/></part></score-partwise>";
        assert!(Source::scan(note).is_err());
        assert!(Source::scan("<score-partwise><part>").is_err());
    }
}
