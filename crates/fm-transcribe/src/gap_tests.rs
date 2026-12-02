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
    // a non-arpeggiate bracket is a note's or a chord's
    let e = err("bar 1\nV: r/1-nonarp\n");
    assert!(e.contains("not a rest's"), "{e}");
    // a symbol is a SMuFL glyph's name
    for bad in ["c5/1-sym:", "\\sym:a-b c5/1"] {
        let e = err(&format!("bar 1\nV: {bad}\n"));
        assert!(e.contains("a symbol is a SMuFL glyph's name"), "{bad}: {e}");
    }
    // a rest has no accidental to leave out
    let e = err("bar 1\nV: r/1-acc:none\n");
    assert!(e.contains("a rest has no accidental to leave out"), "{e}");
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

#[test]
fn a_cue_note_is_small_and_silent() {
    // MuseScore: <note><cue/><pitch><step>F</step><alter>1</alter><octave>4</octave></pitch>
    //   <duration>2</duration><voice>2</voice><type>eighth</type>...</note>
    // and a chord's: <note><cue/><chord/><pitch>
    let x = ok("bar 1\nV: fs4/8-cue:silent <a4 c5>/8-cue:silent r/4-cue:silent g4/4-cue c5/4\n");
    let n = notes(&x);
    assert!(n[0].starts_with(
        "<note><cue/><pitch><step>F</step><alter>1</alter><octave>4</octave></pitch><duration>1</duration><voice>1</voice><type>eighth</type>"
    ));
    assert!(n[1].starts_with("<note><cue/><pitch><step>A</step>"));
    assert!(n[2].starts_with("<note><cue/><chord/><pitch><step>C</step>"));
    assert!(n[3].starts_with("<note><cue/><rest/><duration>2</duration>"));
    // `-cue` alone stays what it was: small, and played
    assert!(n[4].contains("<type size=\"cue\">quarter</type>") && !n[4].contains("<cue/>"));
    assert!(!n[5].contains("cue"));
    // it takes its time, a syllable and a tie's curve; a grace note may be one
    let x = ok("bar 1\nV: g:d5/16-cue:silent c5/2-cue:silent~ c5/2-cue:silent\nV lyrics: la\n");
    let n = notes(&x);
    assert!(n[0].starts_with("<note><grace/><cue/><pitch>"));
    assert!(n[1].contains("<tied type=\"start\"/>") && !n[1].contains("<tie "));
    assert!(n[1].contains("<lyric number=\"1\">"));
    assert!(n[2].contains("<tied type=\"stop\"/>") && !n[2].contains("<tie "));
    assert!(err("bar 1\nV: R-cue:silent\n").contains("only a note or a rest"));
    assert!(err("bar 1\nV: c5/1-cue:loud\n").contains("cannot read"));
}

#[test]
fn a_pedal_left_open_and_taken_up_again() {
    // MuseScore: <direction placement="below"><direction-type>
    //   <pedal type="discontinue" line="no" sign="no"/></direction-type><staff>2</staff></direction>
    // and <pedal type="resume" line="yes" sign="yes"/>
    let x = ok("bar 1\nP.1: R\nP.2: \\ped c3/2 \\ped:discontinue c3/4 \\ped:resume c3/4 \\ped*\n");
    let pedals: Vec<&str> = x.lines().filter(|l| l.contains("<pedal ")).collect();
    assert_eq!(pedals.len(), 4);
    assert!(pedals[1].contains(
        "<direction placement=\"below\"><direction-type><pedal type=\"discontinue\" line=\"no\" sign=\"no\"/></direction-type><voice>5</voice><staff>2</staff></direction>"
    ));
    assert!(pedals[2].contains("<pedal type=\"resume\" line=\"no\" sign=\"yes\"/>"));
    // neither says the pedal moved: the press and the release do
    assert!(
        pedals[0].contains("damper-pedal=\"yes\"") && pedals[3].contains("damper-pedal=\"no\"")
    );
    assert!(!pedals[1].contains("<sound") && !pedals[2].contains("<sound"));
    // and a reading of what sounds takes the mark left as the pedal up, the one resumed as down
    let ev = readback::parse_events(&x).unwrap();
    let downs: Vec<bool> = ev.pedals.iter().map(|p| p.down).collect();
    assert_eq!(downs, [true, false, true, false]);
    assert!(err("bar 1\nP.1: R\nP.2: \\ped:off c3/1\n").contains("unknown mark"));
}

#[test]
fn an_accidental_in_square_brackets() {
    // MuseScore: <type>eighth</type><accidental bracket="yes">natural</accidental>
    let x = ok("bar 1\nV: bf4/4 b4?? <d5 fs5??>/4 fs5?/4\n");
    let n = notes(&x);
    assert!(n[0].contains("<accidental>flat</accidental>"));
    assert!(n[1].contains("<type>quarter</type><accidental bracket=\"yes\">natural</accidental>"));
    assert!(!n[2].contains("<accidental"));
    assert!(n[3].contains("<accidental bracket=\"yes\">sharp</accidental>"));
    // parentheses are still `?`
    assert!(n[4].contains("<accidental parentheses=\"yes\">sharp</accidental>"));
    // an accidental the bar would not show is shown for the brackets' sake
    let x = ok("bar 1\nV: c5/2 c5??\n");
    let bracketed = x.matches("<accidental bracket=\"yes\">natural</accidental>");
    assert_eq!(bracketed.count(), 1);
    assert!(err("bar 1\nV: c5???/1\n").contains("square brackets"));
}

#[test]
fn a_trill_with_its_wavy_line() {
    // MuseScore, a trill line over one note:
    //   <notations><ornaments><trill-mark/><wavy-line type="start" number="1"/>
    //   <wavy-line type="stop" number="1"/></ornaments></notations>
    let x = ok("bar 1\nV: c5/1-trline\n");
    assert!(notes(&x)[0].contains(
        "<notations><ornaments><trill-mark/><wavy-line type=\"start\" number=\"1\"/><wavy-line type=\"stop\" number=\"1\"/></ornaments></notations>"
    ));
    // one that runs on: the start on the trilled note, and on the note it ends over
    //   <notations><ornaments><wavy-line type="stop" number="1"/></ornaments></notations>
    let x = ok("bar 1\nV: c5/2-trstart~ c5/4 d5/4-trstop\n");
    let n = notes(&x);
    assert!(n[0]
        .contains("<ornaments><trill-mark/><wavy-line type=\"start\" number=\"1\"/></ornaments>"));
    assert!(!n[1].contains("wavy-line"));
    assert!(n[2].contains(
        "<notations><ornaments><wavy-line type=\"stop\" number=\"1\"/></ornaments></notations>"
    ));
    // over a barline; a new trill on the note the last one's line ends over; `-tr` stays bare
    let x = ok("bar 1\nV: c5/1-trstart~\nbar 2\nV: c5/2 d5/4-trstop-trstart e5/4-trstop-tr\n");
    let n = notes(&x);
    assert_eq!(x.matches("<wavy-line type=\"start\"").count(), 2);
    assert_eq!(x.matches("<wavy-line type=\"stop\"").count(), 2);
    assert!(n[2].contains(
        "<ornaments><wavy-line type=\"stop\" number=\"1\"/><trill-mark/><wavy-line type=\"start\" number=\"1\"/></ornaments>"
    ));
    assert!(n[3]
        .contains("<ornaments><wavy-line type=\"stop\" number=\"1\"/><trill-mark/></ornaments>"));
    // two lines open at once in a part take a number each
    let x = ok("bar 1\nP.1: c5/2-trstart d5/2-trstop\nP.2: c3/2-trstart d3/2-trstop\n");
    assert!(x.contains("<wavy-line type=\"start\" number=\"1\"/>"));
    assert!(x.contains("<wavy-line type=\"start\" number=\"2\"/>"));
    assert!(x.contains("<wavy-line type=\"stop\" number=\"2\"/>"));
    // what cannot be: a line never ended, an end with no line, two trills on a note, a rest
    assert!(err("bar 1\nV: c5/1-trstart\n").contains("never ends"));
    assert!(err("bar 1\nV: c5/1-trstop\n").contains("never began"));
    assert!(err("bar 1\nV: c5/2-trstart c5/2-trstart\n").contains("is open"));
    assert!(err("bar 1\nV: c5/1-tr-trline\n").contains("one trill a note"));
    assert!(err("bar 1\nV: r/1-trline\n").contains("on a note"));
}

/// The slurs of a compiled part as (start note, stop note) by the notes' places in the file,
/// paired by number as a reading program pairs them.
fn slur_pairs(x: &str) -> Vec<(usize, usize)> {
    let mut open: std::collections::BTreeMap<String, usize> = Default::default();
    let mut early: std::collections::BTreeMap<String, usize> = Default::default();
    let mut pairs = Vec::new();
    for (i, n) in notes(x).iter().enumerate() {
        // (on one note the stops are written before the starts)
        for (at, _) in n.match_indices("<slur type=\"stop\" number=\"") {
            let k = &n[at + 26..];
            let k = k[..k.find('"').unwrap()].to_owned();
            match open.remove(&k) {
                Some(from) => pairs.push((from, i)),
                // (its start is in a voice written later)
                None => assert!(early.insert(k, i).is_none()),
            }
        }
        for (at, _) in n.match_indices("<slur type=\"start\" number=\"") {
            let k = &n[at + 27..];
            let k = k[..k.find('"').unwrap()].to_owned();
            match early.remove(&k) {
                Some(to) => pairs.push((i, to)),
                None => assert!(open.insert(k, i).is_none(), "a number taken twice at once"),
            }
        }
    }
    assert!(open.is_empty() && early.is_empty());
    pairs.sort();
    pairs
}

#[test]
fn a_slur_with_a_name_ends_where_it_says() {
    // two slurs that cross (MuseScore numbers them 1 and 2; the first to start ends first):
    // plain brackets would nest them
    let x = ok("bar 1\nV: c5/4( d5( e5) f5)\n");
    assert_eq!(slur_pairs(&x), [(0, 3), (1, 2)]);
    let x = ok("bar 1\nV: c5/4( d5(2 e5) f5)2\n");
    assert_eq!(slur_pairs(&x), [(0, 2), (1, 3)]);
    // a slur that leaves its voice while its new voice has one open: the plain `)` would end
    // the upper voice's own
    let x = ok("bar 1\nP.1: c5/4( d5)2 e5) r\nP.1/2: e4/4(2 f4 r/2\n");
    // (the file's notes: the singer's rest, the upper voice's four, the lower voice's three)
    assert_eq!(slur_pairs(&x), [(1, 3), (5, 2)]);
    // over a barline, and the name free again after
    let x = ok("bar 1\nV: c5/2(1 d5(\nbar 2\nV: e5/2)1 f5)\nbar 3\nV: c5/2(1 d5)1\n");
    assert_eq!(slur_pairs(&x), [(0, 2), (1, 3), (4, 5)]);
    // on the whole bar's rest too, as MuseScore ends a slur there
    let x = ok("bar 1\nV: c5/1(3\nbar 2\nV: R)3\n");
    assert_eq!(slur_pairs(&x), [(0, 1)]);
    assert!(err("bar 1\nV: c5/2(2 d5/2\n").contains("never ends"));
    assert!(err("bar 1\nV: c5/2 d5/2)2\n").contains("never begun"));
    assert!(err("bar 1\nV: c5/2(2 d5/2(2\n").contains("is open"));
    assert!(err("bar 1\nV: c5/2(0 d5/2)0\n").contains("1 to 9"));
}

#[test]
fn a_note_lasts_a_share_of_its_written_value() {
    // an exporter's triplet without its ratio (Dorico; MuseScore's hidden tuplets):
    //   <duration>2</duration><voice>1</voice><type>eighth</type>  with <divisions>6</divisions>
    // three eighths in a quarter, and no <time-modification>, no <tuplet>
    let x = ok("bar 1\nV: c5/8*2/3 d5 e5 f5/4 g5/2\n");
    assert!(x.contains("<divisions>3</divisions>"));
    let n = notes(&x);
    for l in &n[..3] {
        assert!(
            l.contains("<duration>1</duration><voice>1</voice><type>eighth</type>"),
            "{l}"
        );
        assert!(!l.contains("time-modification") && !l.contains("<tuplet"));
    }
    // a written duration ends the share
    assert!(n[3].contains("<duration>3</duration><voice>1</voice><type>quarter</type>"));
    // the bar is checked by the lengths, not the values: three scaled eighths are a quarter
    assert!(err("bar 1\nV: c5/8*2/3 d5 e5 f5/8 g5/2\n").contains("lasts"));
    // longer than written too (capella's quarter of three eighths, a part scaled to another's
    // bar), a rest and blank time, and a whole number
    let x = ok("bar 1\nV: c5/4*3/2 r/4*3/2 s/16*2 c5/2*1/4\n");
    let n = notes(&x);
    assert!(n[0].contains("<duration>3</duration><voice>1</voice><type>quarter</type>"));
    assert!(n[1].contains("<rest/><duration>3</duration><voice>1</voice><type>quarter</type>"));
    assert!(x.contains("<forward><duration>1</duration>"));
    assert!(n[2].contains("<duration>1</duration><voice>1</voice><type>half</type>"));
    // what sounds is the length
    let ev = readback::parse_events(&x).unwrap();
    let voice: Vec<(i64, i64)> = ev.notes.iter().map(|n| (n.onset, n.duration)).collect();
    let q = ev.notes[0].duration / 3 * 2;
    assert_eq!(voice, [(0, q * 3 / 2), (q * 7 / 2, q / 2)]);
    // inside a tuplet the two multiply
    let x = ok("bar 1\nV: 3:2{ c5/4*1/2 d5 e5 f5 g5 a5 } c5/2\n");
    assert!(notes(&x)[0].contains("<duration>1</duration><voice>1</voice><type>quarter</type><time-modification><actual-notes>3</actual-notes>"));
    assert!(err("bar 1\nV: c5/1*\n").contains("the share of its value"));
    assert!(err("bar 1\nV: c5/1*2/2\n").contains("the share of its value"));
    assert!(err("bar 1\nV: g:d5/8*2/3 c5/1\n").contains("written time"));
}

#[test]
fn a_cue_note_is_not_played() {
    let x = ok("bar 1
V: c5/4 d5/4-cue:silent <e5 g5>/4-cue:silent f5/4-cue
");
    let ev = readback::parse_events(&x).unwrap();
    let q = readback::TICKS_PER_QUARTER;
    let played: Vec<(u8, i64)> = ev.notes.iter().map(|n| (n.pitch, n.onset)).collect();
    // the cue notes take their time and do not sound; the small note (`-cue`) is played
    assert_eq!(played, [(72, 0), (77, 3 * q)]);
}
