//! One rule for a span with one end missing, every kind alike: a start whose end is not
//! written says `:open` after its mark (`~:open`, `(:open`, `\<:open`, `_"cresc."--:open`,
//! `\8va:open`, `-trstart:open`, `-gliss:open`), an end whose start is not says `:end` after
//! its (`~:end`, `):end`, `\!:end`, `\--:end`, `\loco:end`, `-trstop:end`, `-gliss:end`).
//! MusicXML gets a start or a stop with no other end, numbered 16 a start and 15 an end, apart
//! from every span paired. Lines of dashes by a name (`--2` ... `\--2`). A score with closed
//! measures printed with its spans into them said alone, so its open bars compile.

use super::compile;
use fm_score::musicxml::read::{read_reporting, ReadBy};
use fm_score::{fmn, musicxml};

const HEAD: &str =
    "title: Test\npart V \"Voice\" voice\npart P \"Piano\" piano\nkey 0 major\ntime 4/4\n";

/// A body compiled (and kept), and printed from what it parsed to: it compiles to the same
/// bytes and says the same.
fn ok(body: &str) -> String {
    let text = format!("{HEAD}{body}");
    let c = compile(&text).unwrap_or_else(|e| panic!("{e:#}"));
    assert!(c.warnings.is_empty(), "{:?}", c.warnings);
    super::tests::keep(&text, &c.musicxml);
    let (parsed, _) = fmn::parse(&text).unwrap_or_else(|e| panic!("{e}"));
    let printed = fmn::print(&parsed).unwrap_or_else(|e| panic!("{e:#}"));
    let again = crate::compile_text(&printed).unwrap_or_else(|e| panic!("{e:#}\n{printed}"));
    assert_eq!(again.musicxml, c.musicxml, "printed:\n{printed}");
    let (twice, _) = fmn::parse(&printed).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        fm_score::said::dump(&twice),
        fm_score::said::dump(&parsed),
        "printed:\n{printed}"
    );
    c.musicxml
}

/// The compiled file read back by the strict reader: it is the same file.
fn reads_back(x: &str) {
    let (read, report) = read_reporting(x).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        report.reader,
        ReadBy::Strict,
        "{:?}\n{x}",
        report.strict_refusal
    );
    assert_eq!(musicxml::write(&read).unwrap(), x, "read back");
}

fn err(body: &str) -> String {
    match compile(&format!("{HEAD}{body}")) {
        Ok(_) => panic!("compiled: {body}"),
        Err(e) => format!("{e:#}"),
    }
}

fn printed(body: &str) -> String {
    let (s, _) = fmn::parse(&format!("{HEAD}{body}")).unwrap_or_else(|e| panic!("{e}"));
    fmn::print(&s).unwrap_or_else(|e| panic!("{e:#}"))
}

const SLURS: &str = "bar 1\nV: c5/4(:open d5 e5):end f5\n";

#[test]
fn a_slur_alone_is_a_start_or_a_stop_with_no_other_end() {
    let x = ok(SLURS);
    assert!(x.contains("<slur type=\"start\" number=\"16\"/>"), "{x}");
    assert!(x.contains("<slur type=\"stop\" number=\"15\"/>"), "{x}");
    // (neither pairs with a slur said plainly, nor counts for one)
    ok("bar 1\nV: c5/4( d5(:open e5) f5):end\n");
    assert!(err("bar 1\nV: c5/4(:open d5 e5) f5\n").contains("a slur ends that never began"));
    let p = printed(SLURS);
    assert!(p.contains("V: c5/4(:open d5 e5):end f5"), "{p}");
}

#[test]
#[ignore = "the strict reader (musicxml/read.rs) does not yet read a slur alone"]
fn a_slur_alone_reads_back() {
    reads_back(&ok(SLURS));
}

const DASHES: &str = "bar 1\nV: _\"cresc.\"--:open c5/2 \\--:end d5/2\n";

#[test]
fn a_line_of_dashes_alone() {
    let x = ok(DASHES);
    assert!(x.contains("<dashes type=\"start\" number=\"16\"/>"), "{x}");
    assert!(x.contains("<dashes type=\"stop\" number=\"15\"/>"), "{x}");
    // drawn as a bracket: its options after
    ok("bar 1\nV: ^\"8va bassa\"--:open:solid:down c5/1\n");
    ok("bar 1\nV: c5/1 \\--:end:up\n");
    // (a plain one beside it pairs as ever)
    ok("bar 1\nV: _\"cresc.\"-- c5/2 \\--:end d5/2 \\--\n");
    let p = printed(DASHES);
    assert!(
        p.contains("V: _\"cresc.\"--:open c5/2 \\--:end d5\n"),
        "{p}"
    );
    assert!(err("bar 1\nV: _\"a\"--2:open c5/1\n").contains("takes no name"));
}

#[test]
#[ignore = "the strict reader (musicxml/read.rs) does not yet read a line of dashes alone"]
fn a_line_of_dashes_alone_reads_back() {
    reads_back(&ok(DASHES));
}

/// Two lines of dashes open at once in one voice ("rit." still open when "dim." starts): the
/// second by a name, ended by `\--2` wherever else is open.
const NAMED: &str = "bar 1\nV: _\"rit.\"-- c5/4 _\"dim.\"--2 d5 \\-- e5 \\--2 f5\n";

#[test]
fn two_lines_of_dashes_at_once_in_a_voice_by_a_name() {
    let x = ok(NAMED);
    assert_eq!(x.matches("<dashes type=\"start\"").count(), 2, "{x}");
    assert!(x.contains("<dashes type=\"start\" number=\"2\"/>"), "{x}");
    // the printer names a line only where the plain rule would pair it otherwise
    let p = printed(NAMED);
    assert!(p.contains("--1"), "{p}");
    assert_eq!(p.matches("--1").count(), 2, "{p}");
    let p = printed("bar 1\nV: _\"a\"--2 c5/2 \\--2 d5/2\n");
    assert!(p.contains("_\"a\"-- c5/2 \\-- d5\n"), "{p}");
    // each end on its own line's side of the staff, and of its number
    let x = ok("bar 1\nV: ^\"rit.\"-- c5/4 _\"dim.\"--2 d5 \\-- e5 \\--2 f5\n");
    let stops: Vec<&str> = x
        .split("<direction ")
        .filter(|d| d.contains("<dashes type=\"stop\""))
        .collect();
    assert_eq!(stops.len(), 2, "{x}");
    assert!(
        stops[0].contains("placement=\"above\"") && stops[0].contains("number=\"1\""),
        "{x}"
    );
    assert!(
        stops[1].contains("placement=\"below\"") && stops[1].contains("number=\"2\""),
        "{x}"
    );
    // (it crosses another voice's, and bars)
    ok("bar 1\nV: _\"rit.\"-- c5/2 _\"dim.\"--3 d5\nbar 2\nV: e5/2 \\--3 f5 \\--\n");
    assert!(err("bar 1\nV: _\"a\"--2 c5/1\n").contains("`--2` in V from bar 1 is never closed"));
    assert!(err("bar 1\nV: c5/1 \\--2\n").contains("\\--2 ends no line of dashes `--2`"));
    assert!(err("bar 1\nV: _\"a\"--2 c5/2 _\"b\"--2 d5 \\--2\n").contains("of that name"));
    assert!(err("bar 1\nV: _\"a\"--0 c5/1\n").contains("1 to 9"));
}

const OTTAVA: &str = "bar 1\nP.1: \\8va:open c5/1\nbar 2\nP.1: c5/1\nP.2: \\loco:end c3/1\n";

#[test]
fn an_ottava_line_alone() {
    let x = ok(OTTAVA);
    assert!(x.contains("type=\"down\" size=\"8\" number=\"16\""), "{x}");
    assert!(x.contains("type=\"stop\" size=\"8\" number=\"15\""), "{x}");
    // the line to nothing shifts what follows it on its staff, into the next bar: c5 sounds c6
    assert_eq!(x.matches("<octave>6</octave>").count(), 2, "{x}");
    // (up to its staff's next ottava mark)
    let y = ok("bar 1\nP.1: \\8va:open c5/2 \\loco:end c5/2\n");
    assert_eq!(y.matches("<octave>6</octave>").count(), 1, "{y}");
    ok("bar 1\nP.1: \\8va:voice:open c5/1\n");
    let p = printed(OTTAVA);
    assert!(
        p.contains("P.1: \\8va:open c5/1") && p.contains("P.2: \\loco:end c3/1"),
        "{p}"
    );
    // a plain line is still closed by a plain `\loco`, and one alone does not close it
    assert!(err("bar 1\nP.1: \\8va c5/2 \\loco:end c5/2\n").contains("never closed"));
}

#[test]
#[ignore = "the strict reader (musicxml/read.rs) does not yet read an ottava line alone"]
fn an_ottava_line_alone_reads_back() {
    reads_back(&ok(OTTAVA));
}

const TRILL: &str = "bar 1\nV: c5/2-trstart:open d5/2\nbar 2\nV: e5/2-trstop:end f5/2\n";

#[test]
fn a_trill_line_alone() {
    let x = ok(TRILL);
    assert!(
        x.contains("<wavy-line type=\"start\" number=\"16\"/>"),
        "{x}"
    );
    assert!(
        x.contains("<wavy-line type=\"stop\" number=\"15\"/>"),
        "{x}"
    );
    ok("bar 1\nV: c5/2-trstart:open:flat d5/2\n");
    let p = printed(TRILL);
    assert!(p.contains("V: c5/2-trstart:open d5\n"), "{p}");
    assert!(err("bar 1\nV: r/2-trstop:end d5/2\n").contains("starts and ends on a note"));
}

#[test]
#[ignore = "the strict reader (musicxml/read.rs) does not yet read a trill line alone"]
fn a_trill_line_alone_reads_back() {
    reads_back(&ok(TRILL));
}

const GLISS: &str = "bar 1\nV: c5/2-gliss:open d5/2-gliss:end\n";

#[test]
fn a_glissando_alone() {
    let x = ok(GLISS);
    assert!(x.contains("<glissando type=\"start\" number=\"16\""), "{x}");
    assert!(
        x.contains("<glissando type=\"stop\" number=\"15\"/>"),
        "{x}"
    );
    let p = printed(GLISS);
    assert!(p.contains("V: c5/2-gliss:open d5-gliss:end"), "{p}");
}

#[test]
#[ignore = "the strict reader (musicxml/read.rs) does not yet read a glissando alone"]
fn a_glissando_alone_reads_back() {
    reads_back(&ok(GLISS));
}

#[test]
fn a_hairpins_end_alone_is_said_end_as_every_kind_and_alone_as_before() {
    let x = ok("bar 1\nP.1: \\!:end c4/1\n");
    let y = ok("bar 1\nP.1: \\!:alone c4/1\n");
    assert_eq!(x, y);
}

/// A closed measure (one the reader could not say) prints as nothing, its staves resting the
/// bar; a span with one end in it is said alone at its other end, so the open bars compile.
#[test]
fn a_closed_measure_prints_as_rests_and_its_spans_alone() {
    let body = "bar 1\nV: c5/2 d5~(\nbar 2\nV: d5/2) e5( _\"cresc.\"--\nbar 3\nV: f5/2) \\-- g5\n";
    let p = closed_bar_2(body);
    assert!(p.contains("V: c5/2 d5~:open(:open\n"), "{p}");
    assert!(p.contains("V: f5/2):end \\--:end g5\n"), "{p}");
    assert!(!p.contains("e5"), "{p}");
    let c = crate::compile_text(&p).unwrap_or_else(|e| panic!("{e:#}\n{p}"));
    super::tests::keep(&p, &c.musicxml);
}

/// `body` parsed, its bar 2 closed, printed.
fn closed_bar_2(body: &str) -> String {
    closed_bar_2_of(body, 0)
}

/// `body` parsed, part `part`'s bar 2 closed, printed.
fn closed_bar_2_of(body: &str, part: usize) -> String {
    let (mut s, _) = fmn::parse(&format!("{HEAD}{body}")).unwrap_or_else(|e| panic!("{e}"));
    s.parts[part].measures[1].closed = Some(fm_score::model::Closed {
        why: fm_score::model::Why::Gap,
        what: "a test".into(),
        at: None,
    });
    fmn::print(&s).unwrap_or_else(|e| panic!("{e:#}"))
}

/// An ottava line with one end in a closed measure: that end moved to the start of the next
/// open bar, so the notes of the open bars sound where they did.
#[test]
fn an_ottava_line_into_or_out_of_a_closed_measure_ends_at_the_next_open_bar() {
    let out = "bar 1\nP.1: c5/1\nbar 2\nP.1: \\8va c5/1\nbar 3\nP.1: c5/2 \\loco c5/2\n";
    let p = closed_bar_2_of(out, 1);
    assert!(p.contains("P.1: \\8va c5/2 \\loco c5\n"), "{p}");
    let x = crate::compile_text(&p)
        .unwrap_or_else(|e| panic!("{e:#}\n{p}"))
        .musicxml;
    super::tests::keep(&p, &x);
    assert_eq!(x.matches("<octave>6</octave>").count(), 1, "{x}");
    let into = "bar 1\nP.1: \\8va c5/1\nbar 2\nP.1: c5/2 \\loco c5/2\nbar 3\nP.1: c5/1\n";
    let p = closed_bar_2_of(into, 1);
    assert!(
        p.contains("P.1: \\8va c5/1\n") && p.contains("P.1: \\loco c5/1\n"),
        "{p}"
    );
    let x = crate::compile_text(&p)
        .unwrap_or_else(|e| panic!("{e:#}\n{p}"))
        .musicxml;
    super::tests::keep(&p, &x);
    assert_eq!(x.matches("<octave>6</octave>").count(), 1, "{x}");
}

/// A tie into the closed measure and one out of it on the same pitch: the end alone would be
/// read as the start's (a tie has no number in MusicXML), so it is said not at all.
#[test]
fn a_tie_out_of_a_closed_measure_a_reader_would_pair_is_not_said() {
    let p = closed_bar_2("bar 1\nV: c5/2 d5~\nbar 2\nV: d5/1~\nbar 3\nV: d5/2 e5\n");
    assert!(p.contains("V: c5/2 d5~:open\n"), "{p}");
    assert!(p.contains("V: d5/2 e5\n"), "{p}");
    crate::compile_text(&p).unwrap_or_else(|e| panic!("{e:#}\n{p}"));
}

/// A line's mark the reader paired with nothing beside a closed measure is said alone.
#[test]
fn a_lines_mark_paired_with_nothing_is_said_alone() {
    let (mut s, _) = fmn::parse(&format!(
        "{HEAD}bar 1\nV: _\"rit.\"-- c5/1\nbar 2\nV: d5/1\nbar 3\nV: e5/1 \\--\n"
    ))
    .unwrap_or_else(|e| panic!("{e}"));
    s.parts[0].measures[1].closed = Some(fm_score::model::Closed {
        why: fm_score::model::Why::Gap,
        what: "a test".into(),
        at: None,
    });
    // (as the foreign reader leaves a line one of whose ends it could not read)
    let ids: Vec<_> = s.spans.with_ids().map(|(id, _)| id).collect();
    for id in ids {
        s.spans.remove(id);
    }
    let p = fmn::print(&s).unwrap_or_else(|e| panic!("{e:#}"));
    assert!(p.contains("V: _\"rit.\"--:open c5/1\n"), "{p}");
    assert!(p.contains("V: e5/1 \\--:end\n"), "{p}");
    crate::compile_text(&p).unwrap_or_else(|e| panic!("{e:#}\n{p}"));
}

/// A line of metadata says a character by its code point, `\u{20}`, as a syllable does: a space
/// at a line's end or start, which the line would lose. Any other backslash is itself.
#[test]
fn a_line_of_metadata_says_a_character_by_its_code_point() {
    let text = "title: Test\narranger: Source:\\u{20}\narranger:+ \\u{20}Joseph \\ \\x\nlyricist: a \\u{23}1\npart V \"Voice\" voice\nkey 0 major\ntime 4/4\nbar 1\nV: c5/1\n";
    let c = compile(text).unwrap_or_else(|e| panic!("{e:#}"));
    super::tests::keep(text, &c.musicxml);
    let x = &c.musicxml;
    assert!(
        x.contains("<creator type=\"arranger\">Source: \n Joseph \\ \\x</creator>"),
        "{x}"
    );
    assert!(
        x.contains("<creator type=\"lyricist\">a #1</creator>"),
        "{x}"
    );
    // printed so from a value that holds them, and read back the same
    let (mut s, _) = fmn::parse(text).unwrap_or_else(|e| panic!("{e}"));
    s.meta
        .push(("rights".into(), " a\tb \\u{41} #2 \u{D}\n\n end ".into()));
    let p = fmn::print(&s).unwrap_or_else(|e| panic!("{e:#}"));
    assert!(
        p.contains("arranger: Source:\\u{20}\narranger:+ \\u{20}Joseph \\ \\x\n"),
        "{p}"
    );
    assert!(
        p.contains(
            "rights: \\u{20}a\\u{9}b \\u{5C}u{41} \\u{23}2\\u{20}\\u{D}\nrights:+\nrights:+ \\u{20}end\\u{20}\n"
        ),
        "{p}"
    );
    let (again, _) = fmn::parse(&p).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(again.meta, s.meta, "{p}");
}
