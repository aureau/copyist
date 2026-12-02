use super::*;

const HEAD: &str = "title: Test\ncomposer: Nobody\npart V \"Voice\" voice lang=it\npart P \"Piano\" piano\nkey -2 major\ntime 2/4\n";

fn ok(body: &str) -> String {
    compile(&format!("{HEAD}{body}"))
        .map(|c| c.musicxml)
        .unwrap_or_else(|e| panic!("{e:#}"))
}

/// With `FMN_KEEP` naming a folder, every score the tests compile is kept there with its
/// MusicXML, for `tools/validate` to check (the structure, and the trip through MuseScore).
pub(super) fn keep(text: &str, musicxml: &str) {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static N: AtomicUsize = AtomicUsize::new(0);
    let Some(dir) = std::env::var_os("FMN_KEEP") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    let name = std::thread::current()
        .name()
        .unwrap_or("test")
        .replace("::", ".");
    let k = N.fetch_add(1, Ordering::Relaxed);
    let _ = std::fs::write(dir.join(format!("{name}.{k}.fmn")), text);
    let _ = std::fs::write(dir.join(format!("{name}.{k}.musicxml")), musicxml);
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
    let score = readback::parse_str(&x).unwrap();
    let b = &score.bars;
    assert!(b[4].segno && b[5].to_coda && b[6].dal_segno && b[7].coda);
    assert_eq!(b[2].ending, Some(vec![1]));
    let order: Vec<usize> = score
        .playback_order()
        .unwrap()
        .iter()
        .map(|i| i + 1)
        .collect();
    assert_eq!(order, [1, 2, 3, 2, 4, 5, 6, 7, 5, 6, 8, 9]);
    assert!(err("bar 1\njump dsx\nV: R\nP.1: R\nP.2: R\n").contains("unknown jump"));
}

#[test]
fn chord_symbols_rehearsal_marks_and_figures_are_written() {
    let x = ok("bar 1\nV: \\mark:A \\chord:Cm7 f4/4 \\chord:F#7b9/C# g4\nV lyrics: a b\nP.1: \\chord:Bb/D <d4 f4>/4 \\chord:C6/9 <d4 f4>\nP.2: \\fig:6/4 bf2/4 \\fig:#6/_ bf2\n");
    assert!(x.contains("<rehearsal>A</rehearsal>"));
    assert!(x.contains("<kind text=\"m7\">minor-seventh</kind>"));
    assert!(x.contains("<figure><prefix>sharp</prefix><figure-number>6</figure-number></figure>"));
    let score = readback::parse_str(&x).unwrap();
    assert_eq!(score.bars[0].rehearsal.as_deref(), Some("A"));
    let h = &score.bars[0].harmonies;
    let c = h
        .iter()
        .find(|h| h.beat == 0.0 && h.kind == "minor-seventh")
        .unwrap();
    assert_eq!(c.root, 0);
    let f = h.iter().find(|h| h.kind == "dominant").unwrap();
    assert_eq!((f.root, f.bass, f.beat), (6, Some(1), 1.0));
    assert!(x.contains("<degree><degree-value>9</degree-value><degree-alter>-1</degree-alter><degree-type>add</degree-type></degree>"));
    // 6/9 is a sixth chord with the ninth, not over a bass
    assert!(x.contains("<kind text=\"6/9\">major-sixth</kind>"));
    assert!(
        err("bar 1\nV: \\chord:H7 f4/2\nV lyrics: a\nP.1: R\nP.2: R\n").contains("chord symbol")
    );
    assert!(
        err("bar 1\nV: \\chord:Cxyz f4/2\nV lyrics: a\nP.1: R\nP.2: R\n").contains("chord symbol")
    );
}

#[test]
fn the_pedal_goes_down_and_up() {
    let x = ok("bar 1\nV: R\nP.1: R\nP.2: \\ped bf2/4 \\ped^ bf2\nbar 2\nV: R\nP.1: R\nP.2: bf2/4 \\ped* r\n");
    assert!(x.contains("<pedal type=\"start\" line=\"no\"/>"));
    assert!(x.contains("<pedal type=\"change\" line=\"no\"/>"));
    let ev = readback::parse_events(&x).unwrap();
    let downs: Vec<(usize, bool)> = ev.pedals.iter().map(|p| (p.bar, p.down)).collect();
    assert_eq!(downs, [(0, true), (0, false), (0, true), (1, false)]);
}

#[test]
fn an_ottava_sounds_where_it_says() {
    // printed c5 under 8va sounds c6; the line runs into the next bar
    let x = ok("bar 1\nV: R\nP.1: c5/4 \\8va c5\nP.2: R\nbar 2\nV: R\nP.1: c5/4 \\loco c5\nP.2: \\8vb c3/2 \\loco\n");
    assert!(x.contains("<octave-shift type=\"down\" size=\"8\"/>"));
    // (the second line at once in the part takes a number of its own)
    assert!(x.contains("<octave-shift type=\"up\" size=\"8\" number=\"2\"/>"));
    assert!(x.contains("<octave-shift type=\"stop\" size=\"8\"/>"));
    assert!(x.contains("<octave-shift type=\"stop\" size=\"8\" number=\"2\"/>"));
    let ev = readback::parse_events(&x).unwrap();
    let mut top: Vec<(usize, u8)> = ev
        .notes
        .iter()
        .filter(|n| n.part == 1 && n.staff == 1)
        .map(|n| (n.bar, n.pitch))
        .collect();
    top.sort();
    assert_eq!(top, [(0, 72), (0, 84), (1, 72), (1, 84)]);
    let low: Vec<u8> = ev
        .notes
        .iter()
        .filter(|n| n.part == 1 && n.staff == 2)
        .map(|n| n.pitch)
        .collect();
    assert_eq!(low, [36]);
    assert!(err("bar 1\nV: R\nP.1: \\8va c5/2\nP.2: R\n").contains("never closed"));
    assert!(err("bar 1\nV: R\nP.1: \\loco c5/2\nP.2: R\n").contains("ends no ottava"));
}

#[test]
fn fingering_tremolos_glissandos_and_cross_staff_notes() {
    let x = ok("bar 1\nV: f4/4-gliss f5\nV lyrics: a b\nP.1: <d4 f4>/4-f13 c5-trem3-f2\nP.2: bf2/4-trem2= d3 c3/4@1\nbar 2\nV: f4/2\nV lyrics: c\nP.1: R\nP.2: R\n");
    assert!(x.contains("<technical><fingering>1</fingering></technical>"));
    assert!(x.contains("<technical><fingering>3</fingering></technical>"));
    assert!(x.contains("<tremolo type=\"single\">3</tremolo>"));
    assert!(x.contains("<tremolo type=\"start\">2</tremolo>"));
    assert!(x.contains("<tremolo type=\"stop\">2</tremolo>"));
    assert!(
        x.contains("<glissando type=\"start\" number=\"1\" line-type=\"wavy\">gliss.</glissando>")
    );
    assert!(x.contains("<glissando type=\"stop\" number=\"1\"/>"));
    let ev = readback::parse_events(&x).unwrap();
    // the cross-staff note is in the lower staff's voice, drawn on the upper
    assert!(ev
        .notes
        .iter()
        .any(|n| n.part == 1 && n.pitch == 48 && n.staff == 1));
    // the alternating tremolo's two quarters share one quarter's time
    let bf: Vec<&_> = ev
        .notes
        .iter()
        .filter(|n| n.part == 1 && n.pitch == 46)
        .collect();
    let d: Vec<_> = ev
        .notes
        .iter()
        .filter(|n| n.part == 1 && n.pitch == 50)
        .collect();
    assert_eq!(bf[0].duration, d[0].duration);
    assert_eq!(d[0].onset, bf[0].duration);
    assert!(err("bar 1\nV: f4/2-gliss\nV lyrics: a\nP.1: R\nP.2: R\n").contains("glissando"));
    assert!(err("bar 1\nV: f4/2@2\nV lyrics: a\nP.1: R\nP.2: R\n").contains("drawn on staff 2"));
    assert!(err("bar 1\nV: R\nP.1: <d4 f4>/2-f123\nP.2: R\n").contains("one finger"));
}

#[test]
fn tuplets_nest() {
    // a triplet of quarters, its middle one a triplet of eighths
    let x = ok("bar 1\nV: R\nP.1: 3:2{ c5/4 3:2{ d5/8 e5 f5 } g5/4 }\nP.2: R\n");
    assert!(x.contains("<actual-notes>9</actual-notes><normal-notes>4</normal-notes>"));
    assert!(x.contains("<tuplet type=\"start\" number=\"2\" bracket=\"no\">"));
    let ev = readback::parse_events(&x).unwrap();
    let mut ns: Vec<(i64, i64)> = ev
        .notes
        .iter()
        .filter(|n| n.part == 1 && n.staff == 1)
        .map(|n| (n.onset, n.duration))
        .collect();
    ns.sort();
    let q = ns[0].1 * 3 / 2; // a quarter
                             // 2/3 + three of 2/9 + 2/3 = 2 quarters
    assert!((ns.iter().map(|n| n.1).sum::<i64>() - 2 * q).abs() <= 3);
    assert!((ns[1].1 * 3 - ns[0].1).abs() <= 3);
    assert!(
        err("bar 1\nV: R\nP.1: 3:2{ c5/4 3:2{ d5/8 e5 f5 g5/4 }\nP.2: R\n").contains("still open")
    );
}

#[test]
fn a_bar_compiles_and_reads_back() {
    let x = ok(
        "bar 1\nV: f4/8 g4 a4 bf4\nV lyrics: Voi che sa- pe-\nP.1: <d4 f4>/4 <d4 f4>\nP.2: bf2/2\n",
    );
    let score = readback::parse_str(&x).unwrap();
    assert_eq!(score.bars.len(), 1);
    let events = readback::parse_events(&x).unwrap();
    assert_eq!(events.parts, 2);
    assert!(x.contains("<syllabic>begin</syllabic><text xml:lang=\"it\">sa</text>"));
    assert!(x.contains("<syllabic>middle</syllabic><text xml:lang=\"it\">pe</text>"));
    assert!(x.contains("xml:lang=\"it\""));
    // in B flat a bf shows nothing
    assert!(!x.contains("<accidental>"));
    assert!(x.contains("<beam number=\"1\">begin</beam>"));
}

#[test]
fn a_turn_carries_the_accidental_printed_under_or_over_it() {
    let x = ok("bar 1\nV: f4/4-turnsharp g4-flatturn\nV lyrics: a b\nP.1: <d4 f4>/2\nP.2: bf2/2\n");
    assert!(x.contains("<ornaments><turn/><accidental-mark placement=\"below\">sharp</accidental-mark></ornaments>"));
    assert!(x.contains(
        "<ornaments><turn/><accidental-mark placement=\"above\">flat</accidental-mark></ornaments>"
    ));
    // the accidental is the ornament's: the note itself shows none
    assert!(!x.contains("<accidental>"));
    // both accidentals on one turn; and a trill beside it keeps clear of the turn's mark
    let y = ok("bar 1\nV: f4/2-turnsharp-flatturn-tr\nV lyrics: a\nP.1: <d4 f4>/2\nP.2: bf2/2\n");
    assert!(y.contains("<ornaments><turn/><accidental-mark placement=\"below\">sharp</accidental-mark><accidental-mark placement=\"above\">flat</accidental-mark><trill-mark/></ornaments>"));
    assert!(
        err("bar 1\nV: f4/2-turnsharpish\nP.1: <d4 f4>/2\nP.2: bf2/2\n").contains("unknown mark")
    );
}

#[test]
fn a_trill_or_a_mordent_carries_the_accidental_printed_with_it() {
    let x = ok("bar 1
V: c5/8-tr:sharp-arp d5-prall:natural f5-mordent:flat g5-trline:double-sharp
");
    assert!(x.contains(
        "<ornaments><trill-mark/><accidental-mark placement=\"above\">sharp</accidental-mark></ornaments><arpeggiate/>"
    ));
    assert!(x.contains("<ornaments><inverted-mordent/><accidental-mark placement=\"above\">natural</accidental-mark></ornaments>"));
    assert!(x.contains(
        "<ornaments><mordent/><accidental-mark placement=\"below\">flat</accidental-mark></ornaments>"
    ));
    assert!(x.contains("<trill-mark/><wavy-line type=\"start\" number=\"1\"/><accidental-mark placement=\"above\">double-sharp</accidental-mark><wavy-line type=\"stop\" number=\"1\"/>"));
    // the accidental is the ornament's: the note itself shows none
    assert!(!x.contains("<accidental>"), "{x}");
    // only an accidental, and only on a trill or a mordent
    let e = err("bar 1
V: c5/2-tr:sharpish
");
    assert!(e.contains("cannot read \":"), "{e}");
    let e = err("bar 1
V: c5/2-turn:sharp
");
    assert!(e.contains("cannot read \":"), "{e}");
}

#[test]
fn metadata_of_several_lines_is_said_a_line_at_a_time() {
    let x = compile(
        "title: Test
rights: (c) 2001
rights:+ All rights reserved
part V \"Voice\" voice
time 2/4
bar 1
V: c5/2
",
    )
    .map(|c| c.musicxml)
    .unwrap_or_else(|e| panic!("{e:#}"));
    assert!(
        x.contains(
            "<rights>(c) 2001
All rights reserved</rights>"
        ),
        "{x}"
    );
    // (only right after its own key's line)
    assert!(compile(
        "title: Test
rights:+ All
part V \"Voice\" voice
bar 1
V: c5/2
"
    )
    .is_err());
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
    assert!(x.contains("<text xml:lang=\"it\">s'io</text>"));
    assert!(x.contains("<text xml:lang=\"it\">l'ho</text>"));
    assert!(x.contains("<text xml:lang=\"it\">ch'io</text>"));
    assert!(!x.contains('\u{2019}'));
}

#[test]
fn melisma_and_elision() {
    let x = ok("bar 1\nV: f4/8 g4 a4 bf4\nV lyrics: co- sa_è a- mor\nbar 2\nV: c5/8( d5) r/4\nV lyrics: Voi _\n");
    assert!(x.contains(
        "<text xml:lang=\"it\">sa</text><elision>\u{203F}</elision><text xml:lang=\"it\">è</text>"
    ));
    assert!(x.contains("<text xml:lang=\"it\">Voi</text><extend/>"));
}

#[test]
fn a_syllable_holds_the_marks_the_format_reads_after_a_backslash() {
    // two words under one note, a literal underscore, asterisk, sharp and hyphen
    let x = ok("bar 1\nV: f4/8 g4 a4 bf4\nV lyrics: to\\ the a\\_b \\* \\#1\nbar 2\nV: c5/4 d5\nV lyrics: x\\- y\\\\z-\nbar 3\nV: c5/2\nV lyrics: end\n");
    for text in ["to the", "a_b", "*", "#1", "x-", "y\\z"] {
        assert!(
            x.contains(&format!("<text xml:lang=\"it\">{text}</text>")),
            "{text}: {x}"
        );
    }
    assert!(!x.contains("<elision>"));
    // `x\-` ends its word, `y\\z-` goes on
    assert!(x.contains("<syllabic>single</syllabic><text xml:lang=\"it\">x-</text>"));
    assert!(x.contains("<syllabic>begin</syllabic><text xml:lang=\"it\">y\\z</text>"));
    // without a backslash every token is as it was
    let x = ok("bar 1\nV: f4/8 g4 a4 bf4\nV lyrics: co- sa_è * mor\n");
    assert!(x.contains(
        "<text xml:lang=\"it\">sa</text><elision>\u{203F}</elision><text xml:lang=\"it\">è</text>"
    ));
    assert_eq!(x.matches("<lyric ").count(), 3);
}

#[test]
fn a_note_left_to_ring() {
    // a tie's curve after a note that lands on no other (laissez vibrer): as MuseScore
    // writes it, `<tied type="let-ring"/>` with no `<tie>`, on each note of a chord
    let x = ok("bar 1\nP.1: c5/4-lv <d4 f4>/4-lv\nP.2: R\n");
    assert_eq!(
        x.matches("<notations><tied type=\"let-ring\"/></notations>")
            .count(),
        3
    );
    assert!(!x.contains("<tie "));
    // the bar after is free of it: nothing is tied over, and the note after rings anew
    ok("bar 1\nP.1: c5/2-lv\nP.2: R\nbar 2\nP.1: d5/2\nP.2: R\n");
    assert!(err("bar 1\nP.1: r/2-lv\n").contains("a rest does not ring on"));
}

#[test]
fn a_missing_staff_rests_and_a_pickup_is_short() {
    let x = ok("bar 0 pickup\nV: f4/8\nV lyrics: Voi\nbar 1\nV: f4/2\n");
    assert!(x.contains("<measure number=\"0\" implicit=\"yes\">"));
    assert!(x.contains("<rest measure=\"yes\"/>"));
}

#[test]
fn a_mark_after_a_bar_s_rest_in_a_short_bar_stands_at_its_end() {
    // the voice rests a bar that the piano makes a quarter long: the pedal's end
    // after the rest is at one quarter, not at the time's two
    let x = ok("bar 1\nV: c5/2\nP.1: c4/2\nP.2: c3/2\nbar 2 short\nV: \\ped R \\ped*\nP.1: c4/4\nP.2: c3/4\n");
    assert_eq!(x.matches("<pedal ").count(), 2);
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
    assert_eq!(x.matches("<slur ").count(), 4);
}

#[test]
fn a_grace_note_neither_splits_a_beam_nor_sets_the_duration() {
    let x = ok("bar 1\nV: c5/8 g:e5/16 d5 ef5 f5\n");
    // the four eighths still beam as two pairs, and d5 stays an eighth
    assert_eq!(x.matches("<beam number=\"1\">begin</beam>").count(), 2);
    assert_eq!(x.matches("<type>eighth</type>").count(), 4);
    assert!(err("bar 1\nV: c5/8 g:e5 d5 ef5 f5\n").contains("grace note gives its own duration"));
}

#[test]
fn grace_notes_after_their_note_take_a_share_of_it() {
    // a trilled half note and its two closing sixteenths, then the next bar's
    let x = ok("bar 1\nV: d5/2-tr ga:c5/16 ga:d5/16\nbar 2\nV: e5/2\n");
    assert_eq!(x.matches("<grace steal-time-previous=\"25\"/>").count(), 2);
    // written after the half note, before the next
    let half = x.find("<type>half</type>").unwrap();
    let grace = x.find("<grace steal").unwrap();
    let last = x.rfind("<step>E</step>").unwrap();
    assert!(half < grace && grace < last);
    // the bar's last note may have them too
    let x = ok("bar 1\nV: c5/2-tr gsa:b4/16\n");
    assert!(x.contains("<grace slash=\"yes\" steal-time-previous=\"12\"/>"));
    assert!(err("bar 1\nV: ga:c5/16 c5/2\n").contains("follows a note"));
    assert!(err("bar 1\nV: r/4 ga:c5/16 c5/4\n").contains("follows a note"));
}

#[test]
fn a_bar_s_rest_in_a_pickup_lasts_as_long_as_its_other_voices() {
    let x = ok("bar 0 pickup\nV: c5/8\nP.1: R\nP.2: c3/8\nbar 1\nV: c5/2\nP.1: R\nP.2: R\n");
    // the pickup is an eighth long in every voice, the rest's too
    assert!(x.contains("<rest measure=\"yes\"/><duration>"));
    assert!(err("bar 0 pickup\nV: c5/8\nP.1: c4/4\nP.2: R\n").contains("other voices"));
}

#[test]
fn a_note_or_rest_may_be_printed_small() {
    let x = ok("bar 1
V: c5/8-cue <d5 f5>/8-cue r/4-cue
bar 2
V: e5/4 g5/4-cue
");
    assert_eq!(x.matches("<type size=\"cue\">eighth</type>").count(), 3);
    assert_eq!(x.matches("<type size=\"cue\">quarter</type>").count(), 2);
    assert_eq!(x.matches("<type>quarter</type>").count(), 1);
    assert!(x.contains(
        "<rest/><duration>2</duration><voice>1</voice><type size=\"cue\">quarter</type>"
    ));
    assert!(err("bar 1
V: c5/4 s/4-cue
")
    .contains("only a note or a rest"));
}

#[test]
fn a_notehead_may_be_an_x() {
    let x = ok("bar 1\nV: c5/8-head:x d5-head:diamond <e5 g5>/4-head:x\n");
    assert_eq!(x.matches("<notehead>x</notehead>").count(), 3);
    assert_eq!(x.matches("<notehead>diamond</notehead>").count(), 1);
    assert!(err("bar 1\nV: c5/2-head:blob\n").contains("unknown notehead"));
    assert!(err("bar 1\nV: r/2-head:x\n").contains("no notehead"));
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

/// A score in C with the parts the tests of own keys and times need.
fn own(head: &str, body: &str) -> Result<String> {
    compile(&format!(
        "part V \"Voice\" voice\npart P \"Piano\" piano\n{head}{body}"
    ))
    .map(|c| c.musicxml)
}

/// The part's MusicXML: `part(&x, 2)` is the second part's.
fn part(x: &str, n: usize) -> &str {
    let from = x.find(&format!("<part id=\"P{n}\">")).unwrap();
    &x[from..from + x[from..].find("</part>").unwrap()]
}

#[test]
fn a_part_has_a_time_of_its_own() {
    // a piano in 6/8 under a voice in 2/4: each part's bars are its own time's length
    let x = own(
        "time 2/4\ntime P 6/8\n",
        "bar 1\nV: c5/4 d5\nP.1: c4/8 d4 e4 f4 g4 a4\nP.2: c3/4. c3\n\
             bar 2\ntime P.2 2/4\nV: c5/2\nP.1: c4/4. c4\nP.2: c3/4 c3\n",
    )
    .unwrap();
    assert!(part(&x, 1).contains("<time><beats>2</beats><beat-type>4</beat-type></time>"));
    assert!(!part(&x, 1).contains("<beats>6</beats>"));
    assert!(part(&x, 2).contains(
            "<key><fifths>0</fifths><mode>major</mode></key><time><beats>6</beats><beat-type>8</beat-type></time><staves>2</staves>"
        ));
    // from bar 2 the lower staff alone is in 2/4
    assert!(part(&x, 2).contains(
            "<attributes><time number=\"2\"><beats>2</beats><beat-type>4</beat-type></time></attributes>"
        ));
    // 6/8 beams in threes
    assert_eq!(
        part(&x, 2)
            .matches("<beam number=\"1\">begin</beam>")
            .count(),
        2
    );
    // read back, the piano's bar lasts as long as the voice's: its fourth eighth is on
    // the second quarter
    let ev = readback::parse_events(&x).unwrap();
    let f4 = ev
        .notes
        .iter()
        .find(|n| n.part == 1 && n.pitch == 65)
        .unwrap();
    let d5 = ev
        .notes
        .iter()
        .find(|n| n.part == 0 && n.pitch == 74)
        .unwrap();
    assert_eq!((f4.onset, d5.onset), (960, 960));
    assert_eq!(ev.bar_ticks, [1920, 1920]);
    // each voice is checked against its own part's (or staff's) time
    let e = own("time 2/4\ntime P 6/8\n", "bar 1\nV: c5/4 d5 e5\n").unwrap_err();
    assert!(format!("{e:#}").contains("V.1/1 lasts 3 quarter(s), the bar 2 quarter(s) (2/4)"));
    let e = own("time 2/4\ntime P 6/8\n", "bar 1\nP.1: c5/4 d5\n").unwrap_err();
    assert!(format!("{e:#}").contains("P.1/1 lasts 2 quarter(s), the bar 3 quarter(s) (6/8)"));
    // a pickup: the voices under one time agree, and a staff with no line rests in
    // proportion (an eighth of 2/4 is a dotted eighth of 6/8)
    let x = own(
        "time 2/4\ntime P 6/8\n",
        "bar 0 pickup\nV: c5/8\nP.1: c4/8.\nbar 1\nV: c5/2\n",
    )
    .unwrap();
    assert!(part(&x, 2)
        .contains("<rest/><duration>3</duration><voice>5</voice><type>eighth</type><dot/>"));
    let e = own(
        "time 2/4\ntime P 6/8\n",
        "bar 0 pickup\nV: c5/8\nP.1: c4/8.\nP.2: c3/8\nbar 1\nV: c5/2\n",
    )
    .unwrap_err();
    assert!(format!("{e:#}").contains("other voices"));
    // the score's time in a bar is every part's again
    let x = own(
        "time 2/4\ntime P 6/8\n",
        "bar 1\nV: c5/2\nbar 2\ntime 3/4\nV: c5/2.\nP.1: c4/2.\n",
    )
    .unwrap();
    assert!(part(&x, 2).contains("<time><beats>3</beats><beat-type>4</beat-type></time>"));
    assert!(format!(
        "{:#}",
        own("time 2/4\ntime X 6/8\n", "bar 1\nV: c5/2\n").unwrap_err()
    )
    .contains("no part \"X\""));
}

#[test]
fn the_signs_for_common_and_cut_time() {
    let x = own(
        "time common\n",
        "bar 1\nV: c5/1\nbar 2\ntime cut\nV: c5/1\n",
    )
    .unwrap();
    assert!(x.contains("<time symbol=\"common\"><beats>4</beats><beat-type>4</beat-type></time>"));
    assert!(x.contains("<time symbol=\"cut\"><beats>2</beats><beat-type>2</beat-type></time>"));
}

#[test]
fn a_part_and_a_staff_have_a_key_of_their_own() {
    // a clarinet in B flat reads two sharps more; the piano's lower staff has no signature
    let x = compile(
            "part C \"Clarinet\"\npart P \"Piano\" piano\nkey -3 major\nkey C -1 major\nkey P.2 0 major\ntime 2/4\n\
             bar 1\nC: bf4/4 ef5\nP.1: ef4/4 e4\nP.2: ef3/4 e3\n\
             bar 2\nkey 2 major\nkey C 4 major\nC: gs4/2\nP.1: fs4/2\nP.2: fs3/2\n",
        )
        .unwrap()
        .musicxml;
    assert!(part(&x, 1).contains("<key><fifths>-1</fifths><mode>major</mode></key>"));
    assert!(part(&x, 2).contains(
            "<key number=\"1\"><fifths>-3</fifths><mode>major</mode></key><key number=\"2\"><fifths>0</fifths><mode>major</mode></key><time>"
        ));
    // each staff's accidentals are by its own key: the clarinet's E flat shows its flat,
    // the piano's upper E flat none and its E a natural, the lower staff's E flat a flat
    // (and the E after it a natural)
    let accidentals = |s: &str| -> Vec<String> {
        s.split("<accidental>")
            .skip(1)
            .map(|a| a[..a.find('<').unwrap()].to_owned())
            .collect()
    };
    assert_eq!(accidentals(part(&x, 1)), ["flat"]);
    assert_eq!(accidentals(part(&x, 2)), ["natural", "flat", "natural"]);
    // bar 2: the score's new key is every staff's, then the clarinet's own
    assert!(part(&x, 1)
        .contains("<attributes><key><fifths>4</fifths><mode>major</mode></key></attributes>"));
    assert!(part(&x, 2)
        .contains("<attributes><key><fifths>2</fifths><mode>major</mode></key></attributes>"));
    assert!(format!(
        "{:#}",
        compile("part V \"V\" voice\ntime 2/4\nkey V/2 1 major\nbar 1\nV: c5/2\n")
            .err()
            .unwrap()
    )
    .contains("not a voice's"));
}

#[test]
fn a_key_changes_inside_a_bar() {
    // B flat to D on the upper staff at the second quarter: the F sharp after it shows
    // nothing, in this bar and the next; the lower staff stays in B flat
    let x = ok("bar 1\nV: f4/4 \\key:-3:minor af4\nP.1: ef4/4 \\key:2 fs4\nP.2: bf2/4 fs3\nbar 2\nV: af4/2\nP.1: fs4/4 f4\nP.2: bf2/2\n");
    assert!(part(&x, 1)
        .contains("<attributes><key><fifths>-3</fifths><mode>minor</mode></key></attributes>"));
    assert!(
        part(&x, 2).contains("<attributes><key number=\"1\"><fifths>2</fifths></key></attributes>")
    );
    assert_eq!(part(&x, 1).matches("<accidental>").count(), 0);
    // the piano: fs3 on the lower staff (still B flat) a sharp, f4 in bar 2 a natural
    assert_eq!(
        part(&x, 2)
            .matches("<accidental>sharp</accidental>")
            .count(),
        1
    );
    assert_eq!(
        part(&x, 2)
            .matches("<accidental>natural</accidental>")
            .count(),
        1
    );
    // the new signature says every line anew: what the bar altered before it is forgotten
    let x = ok("bar 1\nV: b4/4 \\key:0 b4\n");
    assert_eq!(x.matches("<accidental>").count(), 1);
    assert!(err("bar 1\nV: \\key:9 f4/2\n").contains("fifths"));
}

#[test]
fn long_and_short_lengths_and_three_dots() {
    let c = |t: &str| {
        compile(&format!("part V \"V\" voice\ntime 4/2\n{t}"))
            .map(|c| c.musicxml)
            .map_err(|e| format!("{e:#}"))
    };
    // a double whole note fills 4/2; so do a whole note with three dots and what is left
    // in ever shorter notes; a long fills two such bars' time
    let x = c("bar 1\nV: c5/0\nbar 2\nV: c5/1... d5/16 e5/32 f5/64 g5/128 a5/256 a5\nbar 3\nV: r/0\nbar 4\ntime 8/2\nV: c5/00\nbar 5\nV: c5/0. d5/1\n").unwrap();
    assert!(x.contains("<duration>512</duration><voice>1</voice><type>breve</type>"));
    assert!(x.contains("<type>whole</type><dot/><dot/><dot/>"));
    assert!(x.contains("<type>128th</type>") && x.contains("<type>256th</type>"));
    assert!(x.contains("<beam number=\"6\">"));
    assert!(x.contains("<rest/><duration>512</duration><voice>1</voice><type>breve</type>"));
    assert!(x.contains("<duration>1024</duration><voice>1</voice><type>long</type>"));
    assert!(x.contains("<type>breve</type><dot/>"));
    assert!(c("bar 1\nV: c5/3\n").unwrap_err().contains("a duration is"));
}

#[test]
fn every_clef_has_its_name() {
    let x = compile(
            "part V \"V\" voice\npart P \"P\" piano\ntime 4/4\nclef V treble8va\nclef P.2 baritone\n\
             bar 1\nV: c5/4 \\clef:french c5 \\clef:treble15ma c5 \\clef:treble15 c5\n\
             P.1: c4/4 \\clef:soprano c4 \\clef:mezzo c4 \\clef:baritoneC c4\n\
             P.2: c3/4 \\clef:bass8 c3 \\clef:bass8va c3 \\clef:subbass c3\n\
             bar 2\nclef V percussion\nclef P.1 tab\nclef P.2 bass15\nV: c5/1\nP.1: c4/1\nP.2: \\clef:bass15ma c3/1\n",
        )
        .unwrap()
        .musicxml;
    for clef in [
            "<clef><sign>G</sign><line>2</line><clef-octave-change>1</clef-octave-change></clef>",
            "<clef number=\"2\"><sign>F</sign><line>3</line></clef>",
            "<clef><sign>G</sign><line>1</line></clef>",
            "<clef><sign>G</sign><line>2</line><clef-octave-change>2</clef-octave-change></clef>",
            "<clef><sign>G</sign><line>2</line><clef-octave-change>-2</clef-octave-change></clef>",
            "<clef number=\"1\"><sign>C</sign><line>1</line></clef>",
            "<clef number=\"1\"><sign>C</sign><line>2</line></clef>",
            "<clef number=\"1\"><sign>C</sign><line>5</line></clef>",
            "<clef number=\"2\"><sign>F</sign><line>4</line><clef-octave-change>-1</clef-octave-change></clef>",
            "<clef number=\"2\"><sign>F</sign><line>4</line><clef-octave-change>1</clef-octave-change></clef>",
            "<clef number=\"2\"><sign>F</sign><line>5</line></clef>",
            "<clef><sign>percussion</sign><line>2</line></clef>",
            "<clef number=\"1\"><sign>TAB</sign><line>5</line></clef>",
            "<clef number=\"2\"><sign>F</sign><line>4</line><clef-octave-change>-2</clef-octave-change></clef>",
            "<clef number=\"2\"><sign>F</sign><line>4</line><clef-octave-change>2</clef-octave-change></clef>",
        ] {
            assert!(x.contains(clef), "{clef}");
        }
    assert!(err("bar 1\nV: \\clef:violin f4/2\n").contains("unknown clef"));
}

#[test]
fn every_dynamic_is_written() {
    let x = ok("bar 1\nV: \\pppppp f4/8 \\n f4 \\sfzp f4 \\ffffff f4\nbar 2\nV: \\mfp f4/8 \\sfffz f4 \\fffffff f4 \\rfz f4\n");
    for d in ["<pppppp/>", "<n/>", "<sfzp/>", "<ffffff/>", "<rfz/>"] {
        assert!(x.contains(&format!("<dynamics>{d}</dynamics>")), "{d}");
    }
    // one MusicXML has no element for is an other-dynamics
    for d in ["mfp", "sfffz", "fffffff"] {
        assert!(
            x.contains(&format!(
                "<dynamics><other-dynamics>{d}</other-dynamics></dynamics>"
            )),
            "{d}"
        );
    }
    assert!(err("bar 1\nV: \\pizz f4/2\n").contains("unknown mark"));
}

#[test]
fn a_tie_lands_in_another_voice() {
    // over the barline from the second voice, which then stops, into the first's chord;
    // and from the lower staff into the upper
    let x = ok("bar 1\nP.1: c5/2\nP.1/2: e4/2~\nP.2: c4/2~\nbar 2\nP.1: <c4 e4 c5>/2\nP.2: r/2\n");
    let ties = |x: &str, ty: &str| x.matches(&format!("<tied type=\"{ty}\"/>")).count();
    assert_eq!((ties(&x, "start"), ties(&x, "stop")), (2, 2));
    let landed = "<pitch><step>E</step><octave>4</octave></pitch><duration>2</duration><tie type=\"stop\"/><voice>1</voice>";
    assert!(x.contains(landed));
    // the note tied to shows no accidental (the one after it does) and, sung, takes no
    // syllable
    let x = ok("bar 1\nV: c5/2\nV/2: e4/2~\nbar 2\nV: <e4 c5>/2\nV lyrics: la\nbar 3\nV/2: b4/2~\nbar 4\nV: b4/4 b4\nV lyrics: la\n");
    assert_eq!(x.matches("<accidental>natural</accidental>").count(), 3);
    // inside a bar: the voice goes blank where the other takes the note over
    let x = ok("bar 1\nP.1: c5/4 e4\nP.1/2: e4/4~ s/4\n");
    assert_eq!((ties(&x, "start"), ties(&x, "stop")), (1, 1));
    // the voice's own next note is still the first place looked
    let x = ok("bar 1\nP.1: e4/2\nP.1/2: e4/4~ e4\n");
    assert!(x.contains("<tie type=\"stop\"/><voice>2</voice>"));
    // and a tie that lands nowhere is still refused
    assert!(err("bar 1\nP.1: c5/2\nP.1/2: e4/2~\nbar 2\nP.1: c5/2\n").contains("never lands"));
    assert!(
        err("bar 1\nP.1: c5/2\nP.1/2: e4/2~\nbar 2\nP.1: r/4 e4\nP.1/2: r/2\n")
            .contains("ends on a rest")
    );
    assert!(err("bar 1\nP.1: e4/4~ f4 \nP.1/2: c4/4 d4\n").contains("wants e4"));
}

#[test]
fn a_tie_held_over_the_notes_that_follow() {
    // an arpeggio whose notes are each held into the next bar's chord: every tie starts on
    // its note and stops on the chord's note of its pitch, which shows no accidental
    let x = ok("bar 1\ntime 3/4\nkey 0 major\nP.1: R\nP.2: a2/8 e3 g3 cs4~~ g3~~ e3~\nbar 2\nP.1: R\nP.2: <e3 g3 cs4>/2.\n");
    let ties = |x: &str, ty: &str| x.matches(&format!("<tied type=\"{ty}\"/>")).count();
    assert_eq!((ties(&x, "start"), ties(&x, "stop")), (3, 3));
    let m2 = x.split("<measure number=\"2\">").nth(2).unwrap();
    for step in ["E", "G", "C"] {
        let alter = if step == "C" { "<alter>1</alter>" } else { "" };
        let landed = format!("<pitch><step>{step}</step>{alter}<octave>{}</octave></pitch><duration>6</duration><tie type=\"stop\"/>", if step == "C" { 4 } else { 3 });
        assert!(m2.contains(&landed), "{step}: {m2}");
    }
    assert_eq!(x.matches("<accidental>sharp</accidental>").count(), 1);
    // the earlier g3 is not tied (it has no mark), and the first g3~~ does not land on a
    // note that starts before its own ends
    assert!(x.contains(
        "<pitch><step>G</step><octave>3</octave></pitch><duration>1</duration><voice>5</voice>"
    ));
    // inside a chord, a pitch at a time; into another voice or staff of the part, in the
    // same bar; the nearest note of the pitch is the one
    let x =
        ok("bar 1\ntime 3/4\nkey 0 major\nP.1: r/4 c4/4 c4/4\nP.2: <c3 c4~~>/8 e3 g3 e3 g3 e3\n");
    assert_eq!((ties(&x, "start"), ties(&x, "stop")), (1, 1));
    assert!(x.contains("<duration>2</duration><tie type=\"stop\"/><voice>1</voice>"));
    // a sung note it lands on is a new note of its line: it takes a token, and may have a
    // syllable of its own
    let x =
        ok("bar 1\ntime 3/4\nkey 0 major\nV: c5/4~~ d5 c5\nV lyrics: la _ la\nP.1: R\nP.2: R\n");
    let sung = "<tie type=\"stop\"/><voice>1</voice><type>quarter</type><notations><tied type=\"stop\"/></notations><lyric number=\"1\"";
    assert!(x.contains(sung), "{x}");
    // one that lands nowhere by the end of the next bar is refused
    let e = err("bar 1\ntime 3/4\nkey 0 major\nP.1: R\nP.2: e3/4~~ g3 c4\nbar 2\nP.1: R\nP.2: g3/2.\nbar 3\nP.1: R\nP.2: e3/2.\n");
    assert!(
        e.contains("a tie on e3 in P.2/1 from bar 1 never lands"),
        "{e}"
    );
    let e = err("bar 1\ntime 3/4\nkey 0 major\nP.1: R\nP.2: e3/4 g3 c4~~\n");
    assert!(
        e.contains("a tie on c4 in P.2/1 from bar 1 never lands"),
        "{e}"
    );
    // nor does it land on a note sounding before its own has ended
    let e = err("bar 1\ntime 3/4\nkey 0 major\nP.1: c4/2.\nP.2: e3/4 g3 c4~~\n");
    assert!(e.contains("never lands"), "{e}");
}

#[test]
fn an_ottava_over_one_voice_of_a_staff() {
    // the upper voice under 8va, the lower as printed; the line runs into the next bar
    let x = ok("bar 1\nP.1: \\8va:voice c5/4 c5\nP.1/2: c4/4 c4\nbar 2\nP.1: c5/4 \\loco c5\nP.1/2: c4/2\n");
    assert!(x.contains("<octave-shift type=\"down\" size=\"8\"/></direction-type><voice>1</voice>"));
    assert!(x.contains("<octave-shift type=\"stop\" size=\"8\"/></direction-type><voice>1</voice>"));
    let ev = readback::parse_events(&x).unwrap();
    let mut ps: Vec<(usize, i64, u8)> = ev
        .notes
        .iter()
        .filter(|n| n.part == 1 && n.staff == 1)
        .map(|n| (n.bar, n.onset, n.pitch))
        .collect();
    ps.sort();
    assert_eq!(
        ps,
        [
            (0, 0, 60),
            (0, 0, 84),
            (0, 960, 60),
            (0, 960, 84),
            (1, 0, 60),
            (1, 0, 84),
            (1, 960, 72)
        ]
    );
    // the staff's line is still every voice's
    let x = ok("bar 1\nP.1: \\8va c5/2 \\loco\nP.1/2: c4/2\n");
    let ev = readback::parse_events(&x).unwrap();
    assert!(ev.notes.iter().any(|n| n.pitch == 72) && ev.notes.iter().any(|n| n.pitch == 84));
    assert!(err("bar 1\nP.1: \\8va:voice c5/2\n")
        .contains("an ottava on P.1/1 from bar 1 is never closed"));
    assert!(err("bar 1\nP.1: \\8va:voice c5/4 \\8vb:voice c5 \\loco\n")
        .contains("while the one from bar 1 is open"));
    assert!(
        err("bar 1\nP.1: \\8va:voice c5/2 \\loco\nP.1/2: \\8va c4/2 \\loco\n").contains("at once")
    );
}

#[test]
fn a_free_bar_holds_what_it_holds() {
    // a cadenza: five quarters in 2/4, the voices agreeing with each other
    let x =
        ok("bar 1\nV: f4/2\nbar 2 free\nV: f4/4 g4 a4 bf4 c5\nP.1: d4/1 d4/4\nbar 3\nV: f4/2\n");
    assert!(!x.contains("implicit"));
    let ev = readback::parse_events(&x).unwrap();
    assert_eq!(ev.bar_ticks, [1920, 4800, 1920]);
    // the staff with no line passes the same time
    assert!(part(&x, 2)
        .contains("<forward><duration>5</duration><voice>5</voice><staff>2</staff></forward>"));
    assert!(err("bar 1 free\nV: f4/4 g4 a4\nP.1: d4/1\n").contains("other voices"));
    assert!(err("bar 1\nV: f4/4 g4 a4\n").contains("lasts 3 quarter(s)"));
}

#[test]
fn harmonics_bowings_and_the_other_marks_of_a_string_part() {
    let x = ok("bar 1\nV: f4/8-upbow g4-downbow a5-harm bf4-open-f1\nbar 2\nV: <d4 g4>/4-aharm <d4 g4 d6>/8-aharm c5-snap-stopped-thumb\nbar 3\nV: <e4 b4>/4-string21-fret2,0 a4/8-string3-fret2 a4-doubletongue-heel\n");
    assert!(x.contains("<notations><technical><up-bow/></technical></notations>"));
    assert!(x.contains("<technical><down-bow/></technical>"));
    assert!(x.contains("<technical><harmonic><natural/></harmonic></technical>"));
    assert!(x.contains("<technical><fingering>1</fingering><open-string/></technical>"));
    // an artificial harmonic: the stopped note, the note touched (a diamond), the sounding
    assert_eq!(
        x.matches("<technical><harmonic><artificial/><base-pitch/></harmonic></technical>")
            .count(),
        2
    );
    assert_eq!(
            x.matches("<notehead>diamond</notehead><notations><technical><harmonic><artificial/><touching-pitch/></harmonic></technical>").count(),
            2
        );
    assert_eq!(
        x.matches("<harmonic><artificial/><sounding-pitch/></harmonic>")
            .count(),
        1
    );
    assert!(x.contains("<technical><snap-pizzicato/><stopped/><thumb-position/></technical>"));
    assert!(x.contains("<technical><string>2</string><fret>2</fret></technical>"));
    assert!(x.contains("<technical><string>1</string><fret>0</fret></technical>"));
    assert!(x.contains("<technical><string>3</string><fret>2</fret></technical>"));
    assert!(x.contains("<technical><double-tongue/><heel/></technical>"));
    assert!(err("bar 1\nV: f4/2-aharm\n").contains("artificial harmonic"));
    assert!(err("bar 1\nV: r/2-harm\n").contains("no harmonic"));
    assert!(err("bar 1\nV: <d4 g4>/2-string123\n").contains("one string"));
}

#[test]
fn more_articulations_ornaments_and_fermatas() {
    let x = ok("bar 1\nV: f4/8-caesura g4-spiccato a4-portato bf4-softaccent\nbar 2\nV: f4/8-invturn g4-shake a4-schleifer bf4-haydn\nbar 3\nV: f4/8-fermatabelow g4-shortfermata a4-longfermata bf4-fermata\n");
    assert!(x.contains("<articulations><caesura/></articulations>"));
    assert!(x.contains("<articulations><spiccato/></articulations>"));
    assert!(x.contains("<articulations><detached-legato/></articulations>"));
    assert!(x.contains("<articulations><soft-accent/></articulations>"));
    for o in ["inverted-turn", "shake", "schleifer", "haydn"] {
        assert!(x.contains(&format!("<ornaments><{o}/></ornaments>")), "{o}");
    }
    assert!(x.contains("<fermata type=\"inverted\"/>"));
    assert!(x.contains("<fermata type=\"upright\">angled</fermata>"));
    assert!(x.contains("<fermata type=\"upright\">square</fermata>"));
    assert!(x.contains("<fermata type=\"upright\"/>"));
}

#[test]
fn words_run_on_as_a_line_of_dashes() {
    let x = ok("bar 1\nV: _\"cresc.\"-- f4/4 g4\nP.1: ^\"rit.\"-- d4/2\nbar 2\nV: f4/4 \\-- g4\nP.1: d4/2 \\--\n");
    assert!(x.contains("<direction placement=\"below\"><direction-type><words font-style=\"italic\">cresc.</words></direction-type><direction-type><dashes type=\"start\" number=\"1\"/></direction-type><voice>1</voice></direction>"));
    assert!(x.contains("<direction placement=\"below\"><direction-type><dashes type=\"stop\" number=\"1\"/></direction-type><voice>1</voice></direction>"));
    // each part numbers its own; two open at once in a part take two numbers
    assert!(part(&x, 2).contains("<direction placement=\"above\"><direction-type><dashes type=\"stop\" number=\"1\"/></direction-type><voice>1</voice><staff>1</staff></direction>"));
    let x = ok("bar 1\nP.1: ^\"rit.\"-- d4/2\nP.2: _\"dim.\"-- d3/2\nbar 2\nP.1: d4/2 \\--\nP.2: d3/2 \\--\n");
    assert!(
        x.contains("<dashes type=\"start\" number=\"2\"/>")
            && x.contains("<dashes type=\"stop\" number=\"2\"/>")
    );
    assert!(err("bar 1\nV: _\"cresc.\"-- f4/2\n")
        .contains("a line of dashes in V.1/1 from bar 1 is never closed"));
    assert!(err("bar 1\nV: f4/2 \\--\n").contains("ends no line of dashes"));
    assert!(err("bar 1\nV: _\"cresc.\"-- f4/4 _\"molto\"-- f4 \\--\n")
        .contains("while the one from bar 1 is open"));
}

#[test]
fn a_verse_has_a_language_of_its_own() {
    // the part's words are Italian; its second line of words is the English singing text
    let x = ok("bar 1\nV: f4/4 g4\nV lyrics: Voi che\nV lyrics2 lang=en: You who\nbar 2\nV: f4/2\nV lyrics: sa\nV lyrics2: know\n");
    assert!(x.contains(
        "<lyric number=\"1\"><syllabic>single</syllabic><text xml:lang=\"it\">Voi</text>"
    ));
    assert!(x.contains(
        "<lyric number=\"2\"><syllabic>single</syllabic><text xml:lang=\"en\">You</text>"
    ));
    // said once, it holds for the verse
    assert!(x.contains(
        "<lyric number=\"2\"><syllabic>single</syllabic><text xml:lang=\"en\">know</text>"
    ));
    assert!(err("bar 1\nV: f4/2\nV lyrics2 language=en: You\n").contains("unknown lyrics option"));
}

#[test]
fn two_hairpins_at_once_on_a_staff() {
    let x = ok("bar 1\nP.1: \\< c5/4 c5 \\!\nP.1/2: \\>2 c4/4 c4 \\!2\n");
    assert!(x.contains("<wedge type=\"crescendo\"/>"));
    assert!(x.contains("<wedge type=\"diminuendo\" number=\"2\"/>"));
    assert!(x.contains("<wedge type=\"stop\" number=\"2\"/>"));
    assert!(err("bar 1\nP.1: \\<2 c5/2\n").contains("never closed (\\!2)"));
    assert!(err("bar 1\nP.1: c5/2 \\!2\n").contains("\\!2 closes no hairpin on P.1"));
    // as before, one number cannot open twice
    assert!(err("bar 1\nP.1: \\< c5/4 \\> c5 \\!\n")
        .contains("a hairpin opens on P.1 while one from bar 1 is open"));
}

#[test]
fn a_staffs_hairpins_and_dashes_pair_in_time_order_across_its_voices() {
    // opened on the second voice's line, closed later on the first's: one staff's hairpin
    let x = ok("bar 1\nP.1: c5/4 c5 \\!\nP.1/2: \\< c4/4 c4\n");
    let wedge =
        |ty: &str, v: u8| format!("<wedge type=\"{ty}\"/></direction-type><voice>{v}</voice>");
    assert!(x.contains(&wedge("crescendo", 2)) && x.contains(&wedge("stop", 1)));
    // at one moment the mark that closes goes before the one that opens, whichever line
    // each is on; on one line they keep the order written
    ok("bar 1\nP.1: \\< c5/4 \\> c5 \\!\nP.1/2: c4/4 \\! c4\n");
    ok("bar 1\nP.1: \\< c5/4 c5\nP.1/2: c4/4 c4 \\!\nbar 2\nP.1: c5/4 c5 \\!\nP.1/2: \\> c4/4 c4\n");
    // one closed before it opens is refused as ever, and so is a second opened over it
    assert!(err("bar 1\nP.1: c5/4 \\! c5\nP.1/2: c4/4 c4 \\< \\!\n")
        .contains("bar 1: \\! closes no hairpin on P.1"));
    assert!(
        err("bar 1\nP.1: c5/4 \\< c5\nP.1/2: \\< c4/4 c4 \\! \\!\n").contains(
            "bar 1: a hairpin opens on P.1 while one from bar 1 is open (close it with \\!)"
        )
    );
    // (and lines that pair each taken on its own do so still: two hairpins at once, one
    // on each voice's line, though a second at once is rightly `\<2`)
    ok("bar 1\nP.1: \\< c5/4 c5 \\!\nP.1/2: \\> c4/4 c4 \\!\n");
    // the other staff's are its own
    assert!(err("bar 1\nP.1: \\< c5/2\nP.2: c3/2 \\!\n").contains("closes no hairpin on P.2"));
    // a line of dashes: `\--` ends its own voice's, or with none open there the staff's
    let x = ok("bar 1\nP.1: c5/4 c5 \\--\nP.1/2: _\"cresc.\"-- c4/4 c4\n");
    assert!(x.contains("<dashes type=\"start\" number=\"1\"/></direction-type><voice>2</voice>"));
    assert!(x.contains("<dashes type=\"stop\" number=\"1\"/></direction-type><voice>1</voice>"));
    let x = ok("bar 1\nP.1: ^\"rit.\"-- c5/4 c5 \\--\nP.1/2: _\"cresc.\"-- c4/4 c4 \\--\n");
    assert_eq!(
        x.matches(
            "<direction placement=\"above\"><direction-type><dashes type=\"stop\" number=\"1\"/>"
        )
        .count(),
        1
    );
    assert_eq!(
        x.matches(
            "<direction placement=\"below\"><direction-type><dashes type=\"stop\" number=\"2\"/>"
        )
        .count(),
        1
    );
    assert!(err("bar 1\nP.1: c5/2 \\--\nP.2: _\"cresc.\"-- c3/2\n")
        .contains("\\-- ends no line of dashes in P.1/1"));
    // an ottava line is its staff's in the same way (and a pedal mark pairs with none)
    ok("bar 1\nP.1: c5/4 c5 \\loco\nP.1/2: \\8va c4/4 c4\nP.2: \\ped* c3/2 \\ped\n");
}

#[test]
fn a_slur_starts_in_one_voice_and_ends_in_another() {
    let slur = |ty: &str, n: u8, v: u8| {
        format!("<voice>{v}</voice><type>quarter</type><stem>{}</stem><staff>1</staff><notations><slur type=\"{ty}\" number=\"{n}\"/>", if v == 1 { "up" } else { "down" })
    };
    // from the second voice's first note to the first voice's second, in one bar
    let x = ok("bar 1\nP.1: c5/4 d5)\nP.1/2: g4/4( f4\n");
    assert!(
        x.contains(&slur("start", 1, 2)) && x.contains(&slur("stop", 1, 1)),
        "{x}"
    );
    // over the barline, from the staff's one voice into the second of the two it then has;
    // and into the part's other staff
    let x =
        ok("bar 1\nP.1: c5/4( d5\nP.2: c3/4( d3\nbar 2\nP.1: e5/2\nP.1/2: c4/4) c4\nP.2: c3/2)\n");
    assert_eq!(x.matches("<slur type=\"start\"").count(), 2);
    assert!(x.contains("<voice>2</voice><type>quarter</type><stem>down</stem><staff>1</staff><notations><slur type=\"stop\" number=\"1\"/>"), "{x}");
    assert!(err("bar 1\nP.1: c5/4( d5\nP.2: c3/4 d3\nbar 2\nP.1: e5/2\nP.2: c3/2)\nbar 3\nP.1: R\nP.2: c3/2)\n")
            .contains("bar 3, line 15: a slur ends that never began"));
    ok("bar 1\nP.1: c5/2\nP.2: c3/4( d3\nbar 2\nP.1: e5/2)\nP.2: R\n");
    // its own voice's first: two slurs open, each ended in its voice
    let x = ok("bar 1\nP.1: c5/4( d5)\nP.1/2: g4/4( f4)\n");
    assert!(x.contains(&slur("start", 1, 1)) && x.contains(&slur("start", 2, 2)));
    // one that ends before any begins, or begins and never ends, is refused as ever
    assert!(
        err("bar 1\nP.1: c5/4) d5\nP.1/2: g4/4 f4(\nbar 2\nP.1: c5/2)\n")
            .contains("bar 1, line 8: a slur ends that never began")
    );
    assert!(err("bar 1\nP.1: c5/4( d5\nP.1/2: g4/4( f4)\n")
        .contains("a slur in P.1/1 from bar 1 never ends"));
    // another part's slur is not this part's to end
    assert!(err("bar 1\nV: c5/4( d5\nP.1: c5/4 d5)\n").contains("a slur ends that never began"));
    // from a grace note onto another voice's note at its time (the grace note sounds first):
    // begun `(>`, taken before the marks at its time; plain or named
    for (open, close) in [("(>", ")"), ("(1>", ")1"), ("(>(", "))")] {
        let x = ok(&format!(
            "bar 1\nP.1: c5/2{close}\nP.1/2: g:f4/8{open} a4/2\n"
        ));
        assert!(
            x.contains("<grace/>") && x.contains("<slur type=\"start\""),
            "{x}"
        );
        assert!(x.contains("<slur type=\"stop\""), "{x}");
    }
    // begun plainly, or with no grace note to start one, refused in the words it always was
    assert!(err("bar 1
P.1: c5/2)
P.1/2: g:f4/8( a4/2
")
    .contains("bar 1, line 8: a slur ends that never began"));
    assert!(err("bar 1
P.1: c5/2)1
P.1/2: g:f4/8(1 a4/2
")
    .contains("the slur `)1` ends was never begun"));
    let not_grace = err("bar 1
P.1: c5/2)
P.1/2: f4/8(> a4/4.
");
    assert_eq!(
        not_grace,
        err("bar 1
P.1: c5/2)
P.1/2: f4/8(? a4/4.
")
        .replace('?', ">")
    );
    assert!(err("bar 1\nP.1: c5/2)\nP.1/2: g:f4/8 a4/2\n")
        .contains("bar 1, line 8: a slur ends that never began"));
    assert!(err("bar 1\nP.1: c5/2)1\nP.1/2: g:f4/8 a4/2\n")
        .contains("the slur `)1` ends was never begun"));
}

#[test]
fn a_voice_of_rests_alone() {
    // a second voice that holds only rests, the first of them hidden (time with nothing
    // written, then the rests as printed), beside a voice of notes; and one alone on its
    // staff under the other staff's notes
    let x = ok("bar 1\nP.1: c5/8 d5 e5 f5\nP.1/2: s/4 r/16 r/16 r/8\nP.2: s/4 r/4\n");
    let p = part(&x, 2);
    let second = "<backup><duration>8</duration></backup>\n      <forward><duration>4</duration><voice>2</voice><staff>1</staff></forward>\n      <note><rest/><duration>1</duration><voice>2</voice><type>16th</type><staff>1</staff></note>\n      <note><rest/><duration>1</duration><voice>2</voice><type>16th</type><staff>1</staff></note>\n      <note><rest/><duration>2</duration><voice>2</voice><type>eighth</type><staff>1</staff></note>";
    assert!(p.contains(second), "{p}");
    assert!(p.contains("<forward><duration>4</duration><voice>5</voice><staff>2</staff></forward>\n      <note><rest/><duration>4</duration><voice>5</voice><type>quarter</type><staff>2</staff></note>"), "{p}");
    // (the notes' stems are left to the engraver beside it: only two voices of notes set
    // them)
    assert!(!p.contains("<stem>"));
    // it fills the bar like any voice
    assert!(err("bar 1\nP.1: c5/2\nP.1/2: s/4 r/8\n").contains("P.1/2 lasts"));
    // blank time may be a tuplet's: a voice that enters on a triplet's second eighth
    // (written as a rest that is not printed, so that the triplet is whole)
    let x = ok("bar 1\nP.1: c5/2\nP.1/2: 3:2{ s/8 g4/4 } f4/4\n");
    assert!(
            x.contains("<note print-object=\"no\"><rest/><duration>1</duration><voice>2</voice><type>eighth</type><time-modification>"),
            "{x}"
        );
}

#[test]
fn a_time_printed_as_a_sum_and_no_time_at_all() {
    let c = |t: &str| {
        compile(&format!("part V \"V\" voice\npart P \"P\" piano\n{t}"))
            .map(|c| c.musicxml)
            .map_err(|e| format!("{e:#}"))
    };
    let x = c("time 3+2/8\nbar 1\nV: c5/8 d5 e5 f5 g5\n").unwrap();
    assert!(x.contains("<time><beats>3+2</beats><beat-type>8</beat-type></time>"));
    assert!(c("time 3+2/8\nbar 1\nV: c5/8 d5 e5 f5\n")
        .unwrap_err()
        .contains("(5/8)"));
    // under no time every bar holds what its voices hold, and they agree
    let x = c("time none\nbar 1\nV: c5/4 d5 e5\nP.1: R\nbar 2\nV: c5/1 d5/4\nP.1: c4/1 d4/4\nbar 3\ntime 2/4\nV: c5/2\n").unwrap();
    assert!(x.contains("<time><senza-misura/></time>"));
    let ev = readback::parse_events(&x).unwrap();
    assert_eq!(ev.bar_ticks, [2880, 4800, 1920]);
    assert!(part(&x, 2).contains("<rest measure=\"yes\"/><duration>3</duration>"));
    assert!(c("time none\nbar 1\nV: c5/4 d5 e5\nP.1: c4/2\n")
        .unwrap_err()
        .contains("other voices"));
    // a part's own: the piano unmeasured under a voice in 2/4 lasts as long as the voice
    let x = c("time 2/4\ntime P none\nbar 1\nV: c5/2\nP.1: c4/8 d4 e4 f4\n").unwrap();
    assert!(part(&x, 2).contains("<senza-misura/>") && !part(&x, 1).contains("<senza-misura/>"));
}

#[test]
fn a_drum_part_is_unpitched_and_a_staff_says_its_lines() {
    let x = compile(
            "part D \"Drums\" drums\npart G \"Guitar\"\ntime 2/4\nstaff D.1 lines=1\nclef G.1 tab\nstaff G.1 tuning=e2,a2,d3,g3,b3,e4\n\
             bar 1\nD: e4/4-head:x <e4 g5>\nG: e2/4-string6-fret0 \\clef:percussion c5 \n\
             bar 2\nD: \\clef:treble e4/4~ e4\nG: c5/4 \\clef:treble c5\n",
        )
        .unwrap()
        .musicxml;
    // channel 10, a percussion clef unless another is said, a staff of one line
    assert!(x.contains("<midi-channel>10</midi-channel>"));
    assert!(part(&x, 1).contains(
            "<clef><sign>percussion</sign><line>2</line></clef><staff-details><staff-lines>1</staff-lines></staff-details></attributes>"
        ));
    assert!(part(&x, 1).contains(
            "<note><unpitched><display-step>E</display-step><display-octave>4</display-octave></unpitched><duration>1</duration><voice>1</voice><type>quarter</type><notehead>x</notehead></note>"
        ));
    assert_eq!(part(&x, 1).matches("<unpitched>").count(), 3);
    // under another clef from bar 2 the notes are pitches again
    assert_eq!(part(&x, 1).matches("<pitch>").count(), 2);
    // a clef change inside a bar is followed too, into the next bar
    assert_eq!(part(&x, 2).matches("<unpitched>").count(), 2);
    assert_eq!(part(&x, 2).matches("<pitch>").count(), 2);
    // the tablature staff's six strings, from the lowest line up
    assert!(part(&x, 2).contains("<staff-details><staff-lines>6</staff-lines><staff-tuning line=\"1\"><tuning-step>E</tuning-step><tuning-octave>2</tuning-octave></staff-tuning>"));
    assert!(part(&x, 2).contains("<staff-tuning line=\"6\"><tuning-step>E</tuning-step><tuning-octave>4</tuning-octave></staff-tuning></staff-details>"));
    assert!(err("staff V.1\nbar 1\nV: f4/2\n").contains("lines"));
    // the drums of the staff's places: an instrument each, named by the notes there
    let x = compile(
            "part D \"Drums\" drums\ntime 2/4\ndrum D f4 36 \"Bass Drum\"\ndrum D c5 38\ndrum D c5:x 37 \"Side Stick\"\n\
             bar 1\nD: f4/4 <f4 c5>/16 c5-head:x c5-head:diamond g5-head:x\n",
        )
        .unwrap()
        .musicxml;
    assert!(x.contains(
            "<score-instrument id=\"P1-D1\"><instrument-name>Bass Drum</instrument-name></score-instrument>\n      <score-instrument id=\"P1-D2\"><instrument-name>Drum 38</instrument-name></score-instrument>\n      <score-instrument id=\"P1-D3\"><instrument-name>Side Stick</instrument-name></score-instrument>\n      <midi-instrument id=\"P1-I1\">"
        ));
    assert!(x.contains("<midi-instrument id=\"P1-D1\"><midi-channel>10</midi-channel><midi-program>1</midi-program><midi-unpitched>37</midi-unpitched></midi-instrument>"));
    assert_eq!(
        x.matches("</unpitched><duration>4</duration><instrument id=\"P1-D1\"/><voice>")
            .count(),
        1
    );
    assert_eq!(x.matches("<instrument id=\"P1-D1\"/>").count(), 2);
    // a place's drum by the head: the x there is the side stick, any other head the snare
    assert_eq!(x.matches("<instrument id=\"P1-D2\"/>").count(), 2);
    assert_eq!(x.matches("<instrument id=\"P1-D3\"/>").count(), 1);
    // a place with no drum said is the part's own instrument
    assert_eq!(x.matches("<instrument id=\"P1-I1\"/>").count(), 1);
    assert!(compile(
        "part D \"Drums\" drums\ntime 2/4\ndrum D f4 36\ndrum D f4 38\nbar 1\nD: f4/2\n"
    )
    .is_err());
}

#[test]
fn a_transposing_part_sounds_where_it_says() {
    // a clarinet in B flat (a written c4 sounds bf3), a guitar an octave down, a piccolo
    // an octave up; each is written as printed, in its own key
    let x = compile(
            "part C \"Clarinet in B flat\" in=bf3\npart G \"Guitar\" in=c3\npart K \"Piccolo\" in=c5\npart H \"Horn in F\" in=f3\n\
             key 0 major\nkey C 2 major\nkey H 1 major\ntime 2/4\nbar 1\nC: d4/2\nG: c4/2\nK: c5/2\nH: g4/2\n",
        )
        .unwrap()
        .musicxml;
    assert!(part(&x, 1)
        .contains("<transpose><diatonic>-1</diatonic><chromatic>-2</chromatic></transpose>"));
    assert!(part(&x, 2).contains("<transpose><diatonic>0</diatonic><chromatic>0</chromatic><octave-change>-1</octave-change></transpose>"));
    assert!(part(&x, 3).contains("<transpose><diatonic>0</diatonic><chromatic>0</chromatic><octave-change>1</octave-change></transpose>"));
    assert!(part(&x, 4)
        .contains("<transpose><diatonic>-4</diatonic><chromatic>-7</chromatic></transpose>"));
    // read back, the notes are where they sound: all four a C
    let ev = readback::parse_events(&x).unwrap();
    let ps: Vec<u8> = ev.notes.iter().map(|n| n.pitch).collect();
    assert_eq!(ps, [60, 48, 84, 60]);
}

#[test]
fn a_printed_metronome_mark_and_a_tempo_inside_a_bar() {
    // ours, for playing only: no mark; printed (`!`): the mark, dotted where the beat is
    let x = ok("tempo \"Andante\" 4=72\nbar 1\nV: f4/2\nbar 2\ntempo \"Allegro\" 4.=60!\nV: f4/2\nbar 3\ntempo \"\" 2=50!\nV: f4/4 \\tempo:\"Più mosso\":8=96! f4\nP.1: d4/4 \\tempo:\"a tempo\" d4\n");
    assert!(x.contains("<direction placement=\"above\"><direction-type><words font-weight=\"bold\">Andante</words></direction-type><sound tempo=\"72\"/></direction>"));
    assert!(x.contains("<direction-type><words font-weight=\"bold\">Allegro</words></direction-type><direction-type><metronome><beat-unit>quarter</beat-unit><beat-unit-dot/><per-minute>60</per-minute></metronome></direction-type><sound tempo=\"90\"/>"));
    // the number alone
    assert!(x.contains("<direction placement=\"above\"><direction-type><metronome><beat-unit>half</beat-unit><per-minute>50</per-minute></metronome></direction-type><sound tempo=\"100\"/></direction>"));
    // inside the bar, before its note
    assert!(x.contains("<words font-weight=\"bold\">Più mosso</words></direction-type><direction-type><metronome><beat-unit>eighth</beat-unit><per-minute>96</per-minute></metronome></direction-type><voice>1</voice><sound tempo=\"48\"/></direction>"));
    assert!(x.contains("<words font-weight=\"bold\">a tempo</words></direction-type><voice>1</voice><staff>1</staff></direction>"));
    assert!(err("bar 1\nV: \\tempo:\"Lento\":x f4/2\n").contains("not like 4=72"));
}

/// The marks of a kind in the order written: `(type, number)` of each `<TAG .../>`.
fn marks(x: &str, tag: &str) -> Vec<(String, String)> {
    let attr = |el: &str, name: &str| {
        let from = el.find(&format!("{name}=\"")).map(|i| i + name.len() + 2);
        from.map(|i| el[i..i + el[i..].find('"').unwrap()].to_owned())
    };
    x.match_indices(&format!("<{tag} "))
        .map(|(i, _)| &x[i..i + x[i..].find('>').unwrap()])
        .map(|el| {
            let number = attr(el, "number").unwrap_or_else(|| "1".into());
            (attr(el, "type").unwrap_or_default(), number)
        })
        .collect()
}

fn pairs(list: &[(&str, &str)]) -> Vec<(String, String)> {
    list.iter()
        .map(|(a, b)| ((*a).to_owned(), (*b).to_owned()))
        .collect()
}

#[test]
fn a_tuplet_starts_and_ends_on_a_note_or_a_rest() {
    // one note alone: its bracket opens and then closes on it
    let x = ok("bar 1\nV: 3:2{ c5/4 } 3:2{ d5/4 e5 }\n");
    assert_eq!(
        marks(&x, "tuplet"),
        pairs(&[("start", "1"), ("stop", "1"), ("start", "1"), ("stop", "1")])
    );
    // time with nothing written in a tuplet is a rest not printed, so the tuplet is whole
    // and its bracket has both ends; outside one it is time passed over
    let x = ok("bar 1\nP.1: c5/2\nP.1/2: 3:2{ s/8 g4/4 } s/4\n");
    assert_eq!(marks(&x, "tuplet"), pairs(&[("start", "1"), ("stop", "1")]));
    assert!(x.contains("<note print-object=\"no\"><rest/><duration>1</duration><voice>2</voice><type>eighth</type><time-modification><actual-notes>3</actual-notes><normal-notes>2</normal-notes></time-modification><staff>1</staff><notations><tuplet type=\"start\" bracket=\"no\"/></notations></note>"), "{x}");
    assert_eq!(x.matches("<forward>").count(), 1);
    let x = ok("bar 1\nP.1: c5/2\nP.1/2: 3:2{ f4/8 r s/16. s/32 } s/4\n");
    assert_eq!(marks(&x, "tuplet"), pairs(&[("start", "1"), ("stop", "1")]));
    assert!(x.contains("<voice>2</voice><type>16th</type><dot/><time-modification>"));
    assert!(x.contains("<type>32nd</type><time-modification><actual-notes>3</actual-notes><normal-notes>2</normal-notes></time-modification><staff>1</staff><notations><tuplet type=\"stop\"/></notations></note>"));
    assert_eq!(x.matches("print-object=\"no\"").count(), 2);
    // a grace note is no end of a bracket
    let x = ok("bar 1\nV: 3:2{ g:d5/16 c5/4 d5 e5 g:d5/16 }\n");
    assert_eq!(marks(&x, "tuplet"), pairs(&[("start", "1"), ("stop", "1")]));
    let grace = x.find("<grace/>").unwrap();
    assert!(!x[grace..grace + x[grace..].find("</note>").unwrap()].contains("<tuplet"));
    // nested: the outer opens first and closes last, on the same notes as the inner
    let x = ok("bar 1\nV: 3:2{ 3:2{ c5/8 d5 e5 } f5/4 3:2{ g5/8 f5 s } }\n");
    assert_eq!(
        marks(&x, "tuplet"),
        pairs(&[
            ("start", "1"),
            ("start", "2"),
            ("stop", "2"),
            ("start", "2"),
            ("stop", "2"),
            ("stop", "1")
        ])
    );
    assert!(err("bar 1\nV: 3:2{ } c5/2\n").contains("an empty tuplet"));
    // a triplet written as pieces around its grace notes is one triplet; a piece that is
    // whole, or has another note after it, stays as written
    let x = ok("bar 1\nV: 3:2{ c5/8 } g:e5/16 3:2{ d5/8 } gs:f5/8 3:2{ e5/8 } 3:2{ c5/8 d5 e5 }\n");
    assert_eq!(
        marks(&x, "tuplet"),
        pairs(&[("start", "1"), ("stop", "1"), ("start", "1"), ("stop", "1")])
    );
    let x = ok("bar 1\nV: 3:2{ c5/4 } g:e5/16 3:2{ d5/2 }\n");
    assert_eq!(marks(&x, "tuplet"), pairs(&[("start", "1"), ("stop", "1")]));
    let x = ok("bar 0 short\nV: 3:2{ c5/8 } d5/8 3:2{ d5/8 e5 }\n");
    assert_eq!(marks(&x, "tuplet").len(), 4);
}

#[test]
fn a_grace_notes_tie_lands_on_its_note() {
    // the tie ends on the note the grace note leads to, which is still sung and counted
    let x = ok("bar 1\nV: gs:f4/8~ f4/2\nV lyrics: Voi\n");
    assert_eq!(marks(&x, "tie"), pairs(&[("start", "1"), ("stop", "1")]));
    assert_eq!(marks(&x, "tied"), pairs(&[("start", "1"), ("stop", "1")]));
    assert!(x.contains("<text xml:lang=\"it\">Voi</text>"));
    // over another grace note, onto a chord, and out of the bar before
    let x = ok("bar 1\nP.1: g:ef4/16~ g:f4/16 <c4 ef4>/4 r g:d4/8~\nbar 2\nP.1: d4/2\n");
    assert_eq!(
        marks(&x, "tie"),
        pairs(&[("start", "1"), ("stop", "1"), ("start", "1"), ("stop", "1")])
    );
    // one that lands on no note is left out, and said
    let c = compile(&format!("{HEAD}bar 1\nV: g:g4/16~ f4/2\nV lyrics: Voi\n")).unwrap();
    assert!(marks(&c.musicxml, "tie").is_empty() && marks(&c.musicxml, "tied").is_empty());
    assert!(c.warnings[0].contains("the tie on the grace note g4 lands on no note"));
    // a tie of the notes around a grace note still passes over it
    let x = ok("bar 1\nV: f4/4~ g:g4/16 f4/4\nV lyrics: Voi\n");
    assert_eq!(marks(&x, "tie"), pairs(&[("start", "1"), ("stop", "1")]));
    // `~g`: onto the grace note the voice goes on with (after the duration, or on a pitch of a
    // chord), in its bar or the next
    let grace_stops = |x: &str| {
        x.split("<note")
            .filter(|n| n.contains("<grace") && n.contains("<tie type=\"stop\"/>"))
            .count()
    };
    for body in [
        "bar 1\nV: f4/4~g g:f4/16 f4/4\nV lyrics: Voi che\n",
        "bar 1\nP.1: <c4 f4~g>/4 g:f4/16 <c4 f4>/4\n",
        "bar 1\nP.1: c4/4 f4/4~g\nbar 2\nP.1: g:f4/16 f4/2\n",
    ] {
        let x = ok(body);
        assert_eq!(
            marks(&x, "tie"),
            pairs(&[("start", "1"), ("stop", "1")]),
            "{body}"
        );
        assert_eq!(grace_stops(&x), 1, "{body}");
    }
    // with no grace note of its pitch before the voice's next note: refused
    assert!(err("bar 1\nV: f4/4~g f4/4\nV lyrics: Voi che\n")
        .contains("the tie `~g` on f4 from bar 1 finds no grace note of its pitch"));
}

#[test]
fn what_is_open_at_once_in_a_part_takes_a_number_of_its_own() {
    // a hairpin on each staff of the piano at once; then one after the other on one staff
    let x = ok(
        "bar 1\nP.1: \\< c5/4 c5 \\!\nP.2: \\> c3/4 c3 \\!\nbar 2\nP.1: \\< c5/4 \\! \\> c5 \\!\n",
    );
    assert_eq!(
        marks(&x, "wedge"),
        pairs(&[
            ("crescendo", "1"),
            ("stop", "1"),
            ("diminuendo", "2"),
            ("stop", "2"),
            ("crescendo", "1"),
            ("stop", "1"),
            ("diminuendo", "1"),
            ("stop", "1")
        ])
    );
    // two on one staff, each written in its own voice's line
    let x = ok("bar 1\nP.1: \\< c5/4 c5 \\!\nP.1/2: \\> c4/4 c4 \\!\n");
    assert_eq!(
        marks(&x, "wedge"),
        pairs(&[
            ("crescendo", "1"),
            ("stop", "1"),
            ("diminuendo", "2"),
            ("stop", "2")
        ])
    );
    // one that ends in the second voice's line where the next starts in the first's: by
    // time the first is over, as written it is not, so the next takes another number
    let x = ok("bar 1\nP.1: \\< c5/4 \\> c5 \\!\nP.1/2: c4/4 \\! c4\n");
    assert_eq!(
        marks(&x, "wedge"),
        pairs(&[
            ("crescendo", "1"),
            ("diminuendo", "2"),
            ("stop", "2"),
            ("stop", "1")
        ])
    );
    // slurs: the left hand's ends on the beat where the right hand's starts, and the left
    // hand is written after the right
    let x = ok("bar 1\nP.1: c5/2\nP.2: c3/4( d3\nbar 2\nP.1: c5/4( d5)\nP.2: e3/2)\n");
    assert_eq!(
        marks(&x, "slur"),
        pairs(&[("start", "1"), ("start", "2"), ("stop", "2"), ("stop", "1")])
    );
    // one after another in a voice, and a slur that ends where the next starts
    let x = ok("bar 1\nV: c5/8( d5) e5( f5)(\nbar 2\nV: g5/2)\n");
    assert!(marks(&x, "slur").iter().all(|m| m.1 == "1"));
    // glissandos in two voices at once
    let x = ok("bar 1\nP.1: c5/4-gliss c6\nP.1/2: c4/4-gliss e4\n");
    assert_eq!(
        marks(&x, "glissando"),
        pairs(&[("start", "1"), ("stop", "1"), ("start", "2"), ("stop", "2")])
    );
    // lines of dashes and ottava lines likewise
    let x = ok("bar 1\nP.1: _\"cresc.\"-- c5/2 \\--\nP.2: _\"dim.\"-- \\8vb c3/2 \\-- \\loco\n");
    assert_eq!(
        marks(&x, "dashes"),
        pairs(&[("start", "1"), ("stop", "1"), ("start", "2"), ("stop", "2")])
    );
    let x = ok("bar 1\nP.1: \\8va c5/2 \\loco\nP.2: \\8vb:voice c3/2 \\loco\nP.2/2: \\8vb:voice c2/2 \\loco\n");
    assert_eq!(
        marks(&x, "octave-shift"),
        pairs(&[
            ("down", "1"),
            ("stop", "1"),
            ("up", "2"),
            ("stop", "2"),
            ("up", "3"),
            ("stop", "3")
        ])
    );
}

#[test]
fn accidentals_go_by_the_staff_and_the_line_a_note_is_printed_on() {
    let naturals = |x: &str| x.matches("<accidental>natural</accidental>").count();
    // in B flat: a B natural drawn on the lower staff, then one on its own staff: each
    // staff shows its own; two on one staff show one
    let x = ok("bar 1\nP.1: b3/4@2 b3/4\nP.2: R\n");
    assert_eq!(naturals(&x), 2, "{x}");
    let x = ok("bar 1\nP.1: b3/4 b3/4\nP.2: R\n");
    assert_eq!(naturals(&x), 1);
    // and the lower staff's own note after it needs none
    let x = ok("bar 1\nP.1: b3/4@2 r\nP.2: r/4 b3\n");
    assert_eq!(naturals(&x), 1);
    // under an ottava line a C sharp printed in the third space, then with the line over a
    // C printed there: a natural, though they sound an octave apart; and a C sharp printed
    // an octave higher that sounds as the first did shows its own sharp
    let x = ok("bar 1\nP.1: \\8va cs5/4 \\loco c5\nP.2: R\n");
    assert_eq!(naturals(&x), 1, "{x}");
    let x = ok("bar 1\nP.1: \\8va cs5/4 \\loco cs6\nP.2: R\n");
    assert_eq!(x.matches("<accidental>sharp</accidental>").count(), 2);
}

#[test]
fn the_output_is_the_texts_alone() {
    let a = ok("bar 1\nV: f4/2\n");
    let b = ok("bar 1\nV: f4/2\n");
    assert_eq!(a, b);
}
