//! What a MusicXML score holds that the format once could not say (the catalogue scan of
//! December 2026), each written here and compared with the shape MuseScore exports: the
//! elements and the attributes that carry meaning, in MuseScore's order, without its positions.

use super::compile;

const HEAD: &str =
    "title: Test\npart V \"Voice\" voice\npart P \"Piano\" piano\nkey 0 major\ntime 4/4\n";

fn ok(body: &str) -> String {
    let text = format!("{HEAD}{body}");
    let c = compile(&text).unwrap_or_else(|e| panic!("{e:#}"));
    assert!(c.warnings.is_empty(), "{:?}", c.warnings);
    super::tests::keep(&text, &c.musicxml);
    c.musicxml
}

fn err(body: &str) -> String {
    match compile(&format!("{HEAD}{body}")) {
        Ok(_) => panic!("compiled"),
        Err(e) => format!("{e:#}"),
    }
}

/// The `<note>` elements of a part's bar, each on its line as the compiler writes them.
fn notes(x: &str) -> Vec<&str> {
    x.lines()
        .map(str::trim)
        .filter(|l| l.starts_with("<note"))
        .collect()
}

#[test]
fn a_whole_bar_rest_keeps_its_fermata() {
    // MuseScore: <note><rest measure="yes"/><duration>12</duration><voice>1</voice>
    //            <notations><fermata type="upright"/></notations></note>
    let x = ok("bar 1\nV: R-fermata\nP.1: c4/1-fermata\n");
    assert_eq!(
        notes(&x)[0],
        "<note><rest measure=\"yes\"/><duration>4</duration><voice>1</voice><notations><fermata type=\"upright\"/></notations></note>"
    );
    // the other fermatas, and one under the staff (the piano's left hand, as MuseScore writes it)
    let x = ok("bar 1\nV: R-shortfermata\nP.1: R-longfermata\nP.2: R-fermatabelow\n");
    assert!(x.contains("<rest measure=\"yes\"/><duration>4</duration><voice>1</voice><notations><fermata type=\"upright\">angled</fermata>"));
    assert!(x.contains("<staff>1</staff><notations><fermata type=\"upright\">square</fermata>"));
    assert!(x.contains("<rest measure=\"yes\"/><duration>4</duration><voice>5</voice><staff>2</staff><notations><fermata type=\"inverted\"/>"));
    // a plain one is written as it always was
    let x = ok("bar 1\nV: R\n");
    assert_eq!(
        notes(&x)[0],
        "<note><rest measure=\"yes\"/><duration>4</duration><voice>1</voice></note>"
    );
}

#[test]
fn a_whole_bar_rest_keeps_what_a_rest_keeps() {
    // a slur that ends over a bar's rest (MuseScore writes the stop on the rest), a breath
    let x = ok("bar 1\nV: c5/1(\nbar 2\nV: R)-breath\n");
    assert!(x.contains(
        "<rest measure=\"yes\"/><duration>4</duration><voice>1</voice><notations><slur type=\"stop\" number=\"1\"/><articulations><breath-mark/></articulations></notations>"
    ));
}

#[test]
fn a_mark_that_cannot_be_written_is_refused_not_dropped() {
    // time with nothing written is no place for a mark
    for mark in [
        "-fermata", "-.", "-tr", "-upbow", "-arp", "-gliss", "-breath",
    ] {
        let e = err(&format!("bar 1\nV: c5/2 s/4{mark} c5/4\n"));
        assert!(e.contains("carries no mark"), "{mark}: {e}");
    }
    assert!(err("bar 1\nV: c5/2( s/4) c5/4\n").contains("carries no mark"));
    // a rest, the whole bar's too, has no bowing and no arpeggio
    for rest in ["r/1", "R"] {
        assert!(err(&format!("bar 1\nV: {rest}-upbow\n")).contains("a rest has no up-bow"));
        assert!(err(&format!("bar 1\nV: {rest}-arp\n")).contains("a rest has no arpeggiate"));
    }
}

#[test]
fn a_note_with_no_head() {
    // MuseScore: <note><pitch>..</pitch><duration>4</duration><tie type="start"/><voice>2</voice>
    //   <type>quarter</type><stem>none</stem><notehead>none</notehead><staff>1</staff>
    //   <notations><tied type="start"/></notations></note>
    let x = ok("bar 1\nP.1: R\nP.1/2: <a4 a5>/4-head:none~ <a4 a5>/2.\n");
    let n = notes(&x);
    let headless: Vec<&&str> = n
        .iter()
        .filter(|l| l.contains("<notehead>none</notehead>"))
        .collect();
    assert_eq!(headless.len(), 2, "{x}");
    for l in headless {
        // the note is still a note: its pitch, its time, its tie
        assert!(l.contains("<pitch><step>A</step>") && l.contains("<duration>1</duration>"));
        assert!(l.contains("<tie type=\"start\"/>") && l.contains("<tied type=\"start\"/>"));
        // (the head after the stem, before the staff: the schema's order and MuseScore's)
        let (head, staff) = (l.find("<notehead>").unwrap(), l.find("<staff>").unwrap());
        assert!(l.find("<type>").unwrap() < head && head < staff);
    }
    assert!(err("bar 1\nV: r/1-head:none\n").contains("a rest has no notehead"));
}

#[test]
fn a_notehead_filled_or_hollow_against_its_value() {
    // MuseScore: <type>eighth</type><stem>up</stem><notehead filled="no">normal</notehead>
    let x = ok("bar 1\nV: g4/8-head:hollow a4-head:hollow b4/4 c5/2-head:filled\n");
    let n = notes(&x);
    assert!(n[0].contains("<type>eighth</type><notehead filled=\"no\">normal</notehead>"));
    assert!(n[1].contains("<notehead filled=\"no\">normal</notehead>"));
    assert!(!n[2].contains("<notehead"));
    assert!(n[3].contains("<type>half</type><notehead filled=\"yes\">normal</notehead>"));
    // with a shape, both; a chord's notes alike
    let x = ok("bar 1\nV: <c5 e5>/4-head:diamond-head:hollow r/2.\n");
    let hollow_diamonds = x.matches("<notehead filled=\"no\">diamond</notehead>");
    assert_eq!(hollow_diamonds.count(), 2);
    assert!(err("bar 1\nV: r/1-head:hollow\n").contains("a rest has no notehead"));
}
