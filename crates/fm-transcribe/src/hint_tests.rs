//! What a file drew that was once only a given hint of the reader's, and is now `.fmn`: each
//! form compiled (and kept by the `keep` hook), read back by the strict reader to the same
//! bytes, printed and compiled again to the same bytes; and the same thing in a file the
//! compiler did not write, read by the foreign reader, said in the printed text.

use super::compile;
use fm_score::musicxml::read::{read_reporting, ReadBy};
use fm_score::{fmn, musicxml};

const HEAD: &str =
    "title: Test\npart V \"Voice\" voice\npart P \"Piano\" piano\nkey 0 major\ntime 4/4\n";

/// A body compiled (and kept), and its laws: read back strictly it is the same file, printed
/// it compiles to the same bytes.
fn ok(body: &str) -> String {
    let text = format!("{HEAD}{body}");
    let c = compile(&text).unwrap_or_else(|e| panic!("{e:#}"));
    assert!(c.warnings.is_empty(), "{:?}", c.warnings);
    super::tests::keep(&text, &c.musicxml);
    let (read, report) = read_reporting(&c.musicxml).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        report.reader,
        ReadBy::Strict,
        "{:?}\n{}",
        report.strict_refusal,
        c.musicxml
    );
    assert_eq!(musicxml::write(&read).unwrap(), c.musicxml, "read back");
    let printed = fmn::print(&read).unwrap_or_else(|e| panic!("{e:#}"));
    let again = crate::compile_text(&printed).unwrap_or_else(|e| panic!("{e:#}\n{printed}"));
    assert_eq!(again.musicxml, c.musicxml, "printed:\n{printed}");
    c.musicxml
}

fn err(body: &str) -> String {
    match crate::compile_text(&format!("{HEAD}{body}")) {
        Ok(_) => panic!("compiled: {body}"),
        Err(e) => format!("{e:#}"),
    }
}

/// A file of one part of one staff in 4/4, its one measure's notes as given (8 divisions a
/// quarter), as an exporter writes it.
fn foreign(measure: &str) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<score-partwise version=\"4.0\"><part-list><score-part id=\"P1\"><part-name>V</part-name></score-part></part-list><part id=\"P1\"><measure number=\"1\"><attributes><divisions>8</divisions><key><fifths>0</fifths></key><time><beats>4</beats><beat-type>4</beat-type></time><clef><sign>G</sign><line>2</line></clef></attributes>{measure}</measure></part></score-partwise>\n"
    )
}

fn note(step: char, dur: u32, kind: &str, more: &str) -> String {
    format!("<note><pitch><step>{step}</step><octave>4</octave></pitch><duration>{dur}</duration><voice>1</voice><type>{kind}</type>{more}</note>")
}

/// A foreign file read: the reader that read it, its printed text, and the printed text
/// compiled and read again.
fn read_foreign(x: &str) -> String {
    let (s, report) = read_reporting(x).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(report.reader, ReadBy::Foreign);
    assert!(s.gaps().is_empty(), "{:?}", s.gaps());
    fmn::print(&s).unwrap_or_else(|e| panic!("{e:#}"))
}

#[test]
fn an_apostrophe_drawn_curly_is_written_so_escaped_or_not() {
    let x =
        ok("bar 1\nV: c5/4 d5 e5 f5\nV lyrics: s\\\u{2019}io l\\\u{02BC}ho ch'io e\u{2019}er\n");
    assert!(x.contains("<text>s\u{2019}io</text>"), "{x}");
    assert!(x.contains("<text>l\u{02BC}ho</text>"), "{x}");
    assert!(x.contains("<text>ch'io</text>"), "{x}");
    // (one not escaped stays curly too)
    assert!(x.contains("<text>e\u{2019}er</text>"), "{x}");
    // read from a file that draws it so
    let ly = "<lyric number=\"1\"><syllabic>single</syllabic><text>e\u{2019}er</text></lyric>";
    let text = read_foreign(&foreign(&note('C', 32, "whole", ly)));
    assert!(text.contains("P1 lyrics: e\\\u{2019}er"), "{text}");
}

/// The modifier letter apostrophe (U+02BC) stays the character it is wherever it is written: in
/// a syllable (bare or escaped, inside it or at either end), in words over the staff and in the
/// title; it is never made the right single quote (U+2019) nor the straight one. So too read
/// from a file that has it.
#[test]
fn the_modifier_letter_apostrophe_stays_wherever_it_is_written() {
    let m = '\u{02BC}';
    let x = ok(&format!(
        "bar 1\nV: ^\"l{m}istesso\" c5/4 d5 e5 f5\nV lyrics: l{m}a t\\{m}a la{m} {m}ta\n"
    ));
    for t in ["l{m}a", "t{m}a", "la{m}", "{m}ta"] {
        let t = t.replace("{m}", "\u{02BC}");
        assert!(x.contains(&format!("<text>{t}</text>")), "{t}: {x}");
    }
    assert!(x.contains("l\u{02BC}istesso</words>"), "{x}");
    assert_eq!(x.matches(m).count(), 5, "{x}");
    assert!(
        !x.contains('\u{2019}') && !x.contains("l'") && !x.contains("'ta"),
        "{x}"
    );
    // the title, and a composer's name
    let text = format!(
        "title: L{m}aria\ncomposer: O{m}Nobody\npart V \"Voice\" voice\nkey 0 major\ntime 4/4\nbar 1\nV: c5/1\n"
    );
    let c = compile(&text).unwrap_or_else(|e| panic!("{e:#}"));
    super::tests::keep(&text, &c.musicxml);
    assert!(c.musicxml.contains("L\u{02BC}aria") && c.musicxml.contains("O\u{02BC}Nobody"));
    assert!(!c.musicxml.contains('\u{2019}'), "{}", c.musicxml);
    let (read, _) = read_reporting(&c.musicxml).unwrap_or_else(|e| panic!("{e}"));
    let printed = fmn::print(&read).unwrap_or_else(|e| panic!("{e:#}"));
    assert!(printed.contains("title: L\u{02BC}aria"), "{printed}");
    // read from a file that has it: in a syllable and in words
    let ly = "<lyric number=\"1\"><syllabic>single</syllabic><text>l\u{02BC}a</text></lyric>";
    let w = "<direction placement=\"above\"><direction-type><words>l\u{02BC}istesso</words></direction-type></direction>";
    let text = read_foreign(&foreign(&format!("{w}{}", note('C', 32, "whole", ly))));
    assert!(text.contains("P1 lyrics: l\\\u{02BC}a"), "{text}");
    assert!(text.contains("l\u{02BC}istesso"), "{text}");
    assert!(!text.contains('\u{2019}'), "{text}");
}

#[test]
fn a_blank_at_a_syllables_end_is_written_by_its_code_point() {
    let x = ok("bar 1\nV: c5/2 d5\nV lyrics: la\\u{A0} der\\u{20}\\u{A}\n");
    assert!(x.contains("<text>la\u{a0}</text>"), "{x}");
    assert!(x.contains("<text>der \n</text>"), "{x}");
    // `\u{..}` is any character, a space inside a syllable still `\ `
    let x = ok("bar 1\nV: c5/2 d5\nV lyrics: \\u{e9}t\\u{E9} to\\ the\n");
    assert!(x.contains("<text>\u{e9}t\u{e9}</text>"), "{x}");
    assert!(x.contains("<text>to the</text>"), "{x}");
    // read from a file whose syllable ends in a no-break space and a space
    let ly = "<lyric number=\"1\"><syllabic>single</syllabic><text>la\u{a0} </text></lyric>";
    let text = read_foreign(&foreign(&note('C', 32, "whole", ly)));
    assert!(text.contains("P1 lyrics: la\\u{A0}\\u{20}"), "{text}");
}

#[test]
fn a_backslash_u_not_of_a_code_point_is_a_u_as_ever() {
    let x = ok("bar 1\nV: c5/2 d5\nV lyrics: \\u{zz} \\u\n");
    assert!(x.contains("<text>u{zz}</text>"), "{x}");
    assert!(x.contains("<text>u</text>"), "{x}");
    let _ = err;
}

#[test]
fn a_barline_inside_the_bar_stands_where_it_is_written() {
    let x = ok("bar 1\nV: c5/2 \\barline:dotted d5\nP.1: c4/4 d4 \\barline:double e4 f4\n");
    let mid = "<barline location=\"middle\"><bar-style>dotted</bar-style></barline>";
    let at = x.find(mid).expect("written");
    assert!(x[..at].contains("<step>C</step>") && !x[..at].contains("<step>D</step>"));
    assert!(x.contains("<barline location=\"middle\"><bar-style>light-light</bar-style></barline>"));
    // (a style no bar's end has is refused)
    assert!(
        err("bar 1\nV: c5/2 \\barline:wavy d5\n").contains("a barline inside the bar is one of")
    );
    // read from a file that draws one
    let mid = "<barline location=\"middle\"><bar-style>dotted</bar-style></barline>";
    let half = |s: char| note(s, 16, "half", "");
    let text = read_foreign(&foreign(&format!("{}{mid}{}", half('C'), half('D'))));
    assert!(text.contains("P1: c4/2 \\barline:dotted d4"), "{text}");
}

#[test]
fn a_rest_not_printed_carries_its_marks() {
    let x = ok("bar 1\nV: c5/2( r)-hidden-fermata\nbar 2\nV: R-hidden-fermata\n");
    assert!(x.contains("<note print-object=\"no\"><rest/><duration>2</duration><voice>1</voice><type>half</type><notations><slur type=\"stop\" number=\"1\"/><fermata type=\"upright\"/></notations></note>"), "{x}");
    assert!(
        x.contains("<note print-object=\"no\"><rest measure=\"yes\"/>"),
        "{x}"
    );
    // (in a tuplet too)
    let x = ok("bar 1\nV: 3:2{ c5/4( d5 r)-hidden } c5/2\n");
    assert!(x.contains("<note print-object=\"no\"><rest/>"), "{x}");
    // one with no mark is `s`; a note is not hidden
    assert!(err("bar 1\nV: c5/2 r-hidden\n").contains("one with none is `s`"));
    assert!(err("bar 1\nV: c5/2 d5-hidden\n").contains("only a rest is not printed"));
    // read from a file that hides a rest with a slur's end and a fermata on it
    let a = note(
        'C',
        16,
        "half",
        "<notations><slur type=\"start\" number=\"1\"/></notations>",
    );
    let b = "<note print-object=\"no\"><rest/><duration>16</duration><voice>1</voice><type>half</type><notations><slur type=\"stop\" number=\"1\"/><fermata type=\"upright\"/></notations></note>";
    let text = read_foreign(&foreign(&format!("{a}{b}")));
    assert!(text.contains("P1: c4/2( r)-hidden-fermata"), "{text}");
}

#[test]
fn a_line_of_dashes_drawn_as_a_bracket_says_its_line_and_ends() {
    let x = ok("bar 1\nV: _\"rit.\"--:solid:none c5/2 \\--:down d5\nP.1: ^\"a\"--:up c4/1\nbar 2\nP.1: \\--:dashed:none c4/1\nV: c5/1\n");
    assert!(
        x.contains("<bracket type=\"start\" number=\"1\" line-end=\"none\" line-type=\"solid\"/>"),
        "{x}"
    );
    assert!(
        x.contains("<bracket type=\"stop\" number=\"1\" line-end=\"down\"/>"),
        "{x}"
    );
    // (its end alone; a line at the stop too)
    assert!(
        x.contains("<bracket type=\"start\" number=\"1\" line-end=\"up\"/>"),
        "{x}"
    );
    assert!(
        x.contains("<bracket type=\"stop\" number=\"1\" line-end=\"none\" line-type=\"dashed\"/>"),
        "{x}"
    );
    // plain dashes stay dashes
    let x = ok("bar 1\nV: _\"cresc.\"-- c5/2 \\-- d5\n");
    assert!(
        x.contains("<dashes type=\"start\"") && !x.contains("<bracket"),
        "{x}"
    );
    // a word that is no line or end, two ends, or no end (MusicXML's is required) is refused
    assert!(err("bar 1\nV: _\"a\"--:wiggly c5/2 \\-- d5\n").contains("a bracket is"));
    assert!(err("bar 1\nV: _\"a\"--:solid c5/2 \\-- d5\n").contains("a bracket is"));
    assert!(err("bar 1\nV: _\"a\"--:up:down c5/2 \\-- d5\n").contains("a bracket is"));
    // read from a file that draws one
    let start = "<direction placement=\"below\"><direction-type><words font-style=\"italic\">rit.</words></direction-type><direction-type><bracket type=\"start\" number=\"1\" line-end=\"none\" line-type=\"solid\"/></direction-type></direction>";
    let stop = "<direction><direction-type><bracket type=\"stop\" number=\"1\" line-end=\"down\"/></direction-type></direction>";
    let half = |s: char| note(s, 16, "half", "");
    let text = read_foreign(&foreign(&format!(
        "{start}{}{stop}{}",
        half('C'),
        half('D')
    )));
    assert!(text.contains("--:solid:none c4/2 \\--:down d4"), "{text}");
}

#[test]
fn a_read_reports_its_reader_and_why_the_strict_one_refused() {
    let c = compile(&format!("{HEAD}bar 1\nV: c5/1\n")).unwrap();
    let (_, r) = read_reporting(&c.musicxml).unwrap();
    assert_eq!(r.reader, ReadBy::Strict);
    assert!(r.compiler_mark && r.strict_refusal.is_none() && r.own_file_refused().is_none());
    // a file another program wrote: read by the foreign reader, the strict one's refusal kept
    let (_, r) = read_reporting(&foreign(&note('C', 32, "whole", ""))).unwrap();
    assert_eq!(r.reader, ReadBy::Foreign);
    assert!(!r.compiler_mark && r.strict_refusal.is_some() && r.own_file_refused().is_none());
    // the compiler's own file changed by hand where the strict reader reads no further: said
    let bold = "<direction><direction-type><words font-weight=\"bold\">x</words></direction-type></direction>";
    let at = c.musicxml.find("<note>").unwrap();
    let mut x = c.musicxml.clone();
    x.insert_str(at, bold);
    let (_, r) = read_reporting(&x).unwrap();
    assert_eq!(r.reader, ReadBy::Foreign);
    assert!(r.compiler_mark);
    assert!(r.own_file_refused().is_some(), "{:?}", r.strict_refusal);
}

#[test]
fn an_ending_says_how_its_bracket_is_drawn() {
    let bar = |n: u32, frame: &str| format!("bar {n}\n{frame}V: c5/1\nP.1: R\nP.2: R\n");
    let body = [
        bar(1, "ending 1,2,3 \"1.-3.\" hidden\n"),
        bar(2, "ending 1,2,3 open\nbarline repeat-end\n"),
        bar(3, "ending 4 hook over=V\n"),
        bar(4, "ending 4 again\n"),
        bar(5, "ending 5\n"),
    ]
    .concat();
    let x = ok(&body);
    assert!(
        x.contains("<ending number=\"1, 2, 3\" type=\"start\" print-object=\"no\">1.-3.</ending>"),
        "{x}"
    );
    assert!(
        x.contains("<ending number=\"1, 2, 3\" type=\"discontinue\"/><repeat"),
        "{x}"
    );
    // (over the voice alone, a hook where it does not repeat, drawn anew in the next bar)
    assert_eq!(
        x.matches("<ending number=\"4\" type=\"stop\"/>").count(),
        1,
        "{x}"
    );
    assert_eq!(
        x.matches("<ending number=\"4\" type=\"start\">4.</ending>")
            .count(),
        3,
        "{x}"
    );
    assert_eq!(x.matches("<ending number=\"4\"").count(), 6, "{x}");
    // what is said where nothing of it is drawn is refused
    let e = err(&[bar(1, "ending 1\n"), bar(2, "ending 1 \"x\"\n")].concat());
    assert!(
        e.contains("its text is said on the bar it starts in"),
        "{e}"
    );
    let e = err(&bar(1, "ending 1 over=V,P\n"));
    assert!(e.contains("names every part"), "{e}");
    let e = err(&[bar(1, "ending 1 again\n")].concat());
    assert!(e.contains("not in the ending"), "{e}");
    assert!(err(&bar(1, "ending 1 over=Q\n")).contains("no part Q"));
    assert!(err(&bar(1, "ending 1 wavy\n")).contains("unknown ending option"));
}

#[test]
fn an_ending_read_from_a_file_over_its_first_part_is_said() {
    let attrs = "<attributes><divisions>8</divisions><key><fifths>0</fifths></key><time><beats>4</beats><beat-type>4</beat-type></time><clef><sign>G</sign><line>2</line></clef></attributes>";
    let whole = note('C', 32, "whole", "");
    let ending = "<barline location=\"left\"><ending number=\"1, 2, 3\" type=\"start\" print-object=\"no\">1.-3.</ending></barline>";
    let stop = "<barline location=\"right\"><ending number=\"1, 2, 3\" type=\"discontinue\" print-object=\"no\"/></barline>";
    let part = |id: &str, marks: bool| {
        let (a, b) = if marks { (ending, stop) } else { ("", "") };
        format!("<part id=\"{id}\"><measure number=\"1\">{a}{attrs}{whole}{b}</measure><measure number=\"2\">{whole}</measure></part>")
    };
    let x = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<score-partwise version=\"4.0\"><part-list><score-part id=\"P1\"><part-name>A</part-name></score-part><score-part id=\"P2\"><part-name>B</part-name></score-part></part-list>{}{}</score-partwise>\n",
        part("P1", true),
        part("P2", false)
    );
    let text = read_foreign(&x);
    assert!(
        text.contains("ending 1,2,3 \"1.-3.\" hidden over=P1\n"),
        "{text}"
    );
}

#[test]
fn a_chord_symbol_draws_its_fretboard_diagram() {
    let x = ok("bar 1\nV: \\chord:G \\frame:6x5:3f2,2f1,0,0,0,3f3 c5/2 \\chord:F \\frame:6x4:1[,3,3,2,1,1]:@3>\"III\":u\"o\" d5\n");
    assert!(x.contains("<frame><frame-strings>6</frame-strings><frame-frets>5</frame-frets><frame-note><string>6</string><fret>3</fret><fingering>2</fingering></frame-note>"), "{x}");
    assert!(x.contains("<frame unplayed=\"o\"><frame-strings>6</frame-strings><frame-frets>4</frame-frets><first-fret text=\"III\" location=\"right\">3</first-fret><frame-note><string>6</string><fret>1</fret><barre type=\"start\"/></frame-note>"), "{x}");
    // a string not played writes no note
    let x = ok("bar 1\nV: \\chord:D \\frame:6x5:x,x,0,2,3,2 c5/1\n");
    assert!(
        x.contains("<frame-frets>5</frame-frets><frame-note><string>4</string><fret>0</fret>"),
        "{x}"
    );
    // one alone, or one not a fret or x a string, is refused
    assert!(err("bar 1\nV: \\frame:6x5:x,x,0,2,3,2 c5/1\n").contains("follows its chord symbol"));
    assert!(err("bar 1\nV: \\chord:D \\frame:6x5:0,2,3,2 c5/1\n")
        .contains("one fret or x for each string"));
    assert!(
        err("bar 1\nV: \\chord:D \\frame:6x5:x,x,0,2,3,q c5/1\n").contains("a fret is a number")
    );
    // read from a file that draws one
    let h = "<harmony><root><root-step>G</root-step></root><kind>major</kind><frame><frame-strings>6</frame-strings><frame-frets>5</frame-frets><frame-note><string>6</string><fret>3</fret></frame-note><frame-note><string>1</string><fret>3</fret></frame-note></frame></harmony>";
    let text = read_foreign(&foreign(&format!("{h}{}", note('C', 32, "whole", ""))));
    assert!(
        text.contains("\\chord:G \\frame:6x5:3,x,x,x,x,3 c4/1"),
        "{text}"
    );
}

#[test]
fn a_syllable_with_two_apostrophes_drawn_curly_keeps_both() {
    let ly = "<lyric number=\"1\"><syllabic>single</syllabic><text>Heav\u{2019}n's ne\u{2019}er</text></lyric>";
    let text = read_foreign(&foreign(&note('C', 32, "whole", ly)));
    assert!(
        text.contains("P1 lyrics: Heav\\\u{2019}n's\\ ne\\\u{2019}er"),
        "{text}"
    );
}

/// A dynamic's loudness (`<sound dynamics>`): where it is the dynamic's own it is derived (none
/// written, nothing said); another is said after the dynamic, `\mf:72`, and on words as a
/// dynamic, `\dyn:"più f":100`; one with nothing printed is a mark of its own, `\loud:72`.
#[test]
fn a_dynamics_loudness_is_said_where_it_is_not_its_own() {
    let x = ok("bar 1\nV: \\mf:72 c5/4 \\p:61.11 d5 \\dyn:\"più f\":100 e5 \\dyn:dolce:50 f5\n");
    for w in [
        "<dynamics><mf/></dynamics></direction-type><voice>1</voice><sound dynamics=\"72\"/></direction>",
        "<dynamics><p/></dynamics></direction-type><voice>1</voice><sound dynamics=\"61.11\"/></direction>",
        "<other-dynamics>più f</other-dynamics></dynamics></direction-type><voice>1</voice><sound dynamics=\"100\"/></direction>",
        "<other-dynamics>dolce</other-dynamics></dynamics></direction-type><voice>1</voice><sound dynamics=\"50\"/></direction>",
    ] {
        assert!(x.contains(w), "{w}\n{x}");
    }
    // a loudness alone: a `<sound>` of the measure's, where it stands
    let x = ok("bar 1\nV: c5/4 \\loud:72 d5 e5 \\loud:0.5 f5\n");
    assert_eq!(x.matches("<sound dynamics=").count(), 2, "{x}");
    let (at, d) = (
        x.find("<sound dynamics=\"72\"/>").unwrap(),
        x.find("<step>D").unwrap(),
    );
    assert!(at < d && x[..at].contains("<step>C"), "{x}");
    assert!(x.contains("<sound dynamics=\"0.5\"/>"), "{x}");
    // (on a staff of a part of two)
    let x = ok("bar 1\nV: c5/1\nP.1: \\loud:72 c4/2 \\f e4/2\nP.2: c3/2 \\loud:30.5 g3/2\n");
    assert!(x.contains("<sound dynamics=\"30.5\"/>"), "{x}");
    // the dynamic's own, said, is derived: nothing written, and it prints as the dynamic alone
    let own = ok("bar 1\nV: \\p:54.44 c5/1\n");
    assert!(!own.contains("<sound"), "{own}");
    assert_eq!(own, ok("bar 1\nV: \\p c5/1\n"));
    assert_eq!(
        ok("bar 1\nV: \\f:106.670 c5/1\n"),
        ok("bar 1\nV: \\f c5/1\n")
    );
    // (a trailing zero is the same loudness: `72.50` is `72.5`)
    assert!(ok("bar 1\nV: \\mf:72.50 c5/1\n").contains("<sound dynamics=\"72.5\"/>"));
    // what is not a plain decimal is refused
    for bad in [
        "\\mf:7.2.1",
        "\\mf:.5",
        "\\mf:5.",
        "\\loud:x",
        "\\loud:-3",
        "\\loud:",
    ] {
        assert!(
            err(&format!("bar 1\nV: {bad} c5/1\n")).contains("loudness")
                || err(&format!("bar 1\nV: {bad} c5/1\n")).contains("unknown mark"),
            "{bad}"
        );
    }
}

/// The same read from a file another exporter wrote: a loudness the dynamic's own is derived
/// (MuseScore's `p` 54.44), another said (Finale's `p` 67), on the first of a direction's
/// dynamics that has one of its own (`più` `f`); one standing alone is `\loud:`; one that is no
/// plain decimal closes its bar by name.
#[test]
fn a_files_loudness_is_derived_said_or_closes_its_bar() {
    let dir = |inner: &str, v: &str| {
        format!("<direction placement=\"below\"><direction-type><dynamics>{inner}</dynamics></direction-type><sound dynamics=\"{v}\"/></direction>")
    };
    let q = |c| note(c, 8, "quarter", "");
    let m = format!(
        "{}{}{}{}{}{}<sound dynamics=\"33.5\"/>{}{}",
        dir("<p/>", "54.44"),
        q('C'),
        dir("<p/>", "67"),
        q('D'),
        dir("<other-dynamics>più </other-dynamics><f/>", "100"),
        q('E'),
        q('F'),
        ""
    );
    let text = read_foreign(&foreign(&m));
    assert!(
        text.contains("\\p c4/4 \\p:67 d4 \\dyn:\"più \" \\f:100 e4 \\loud:33.5 f4"),
        "{text}"
    );
    // and compiled, written as read
    let x = crate::compile_text(&text).unwrap().musicxml;
    assert!(x.contains("<sound dynamics=\"67\"/>"), "{x}");
    assert!(x.contains("<sound dynamics=\"33.5\"/>"), "{x}");
    assert!(!x.contains("54.44"), "{x}");
    // one that is no plain decimal closes its bar
    for v in ["-5", "1e2", "NaN"] {
        let (s, _) = read_reporting(&foreign(&format!("{}{}", dir("<p/>", v), q('C'))))
            .unwrap_or_else(|e| panic!("{e}"));
        let gaps = s.gaps();
        assert_eq!(gaps.len(), 1, "{v}");
        assert!(
            format!("{:?}", gaps[0].2).contains("loudness"),
            "{v} {:?}",
            gaps[0].2
        );
    }
}
