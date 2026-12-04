//! The foreign reader's doubts and a slur whose stop is written as a `continue`: span ends with
//! no partner in the file, read as best the reader can and flagged (`Score::doubts`), the bars
//! left open.

use super::*;
use crate::model::{Doubted, ReadAs, SpanLine, SpanSide};
use crate::musicxml::splice;
use crate::ops::Op;

fn file(measures: &[&str], encoding: &str) -> String {
    let mut x = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<score-partwise version=\"4.0\">\n",
    );
    if !encoding.is_empty() {
        x.push_str(&format!(
            "<identification><encoding>{encoding}</encoding></identification>\n"
        ));
    }
    x.push_str("<part-list>\n<score-part id=\"P1\"><part-name>Part 1</part-name></score-part>\n</part-list>\n<part id=\"P1\">\n");
    for (bi, m) in measures.iter().enumerate() {
        x.push_str(&format!("<measure number=\"{}\">\n", bi + 1));
        if bi == 0 {
            x.push_str("<attributes><divisions>2</divisions><key><fifths>0</fifths></key><time><beats>4</beats><beat-type>4</beat-type></time><clef><sign>G</sign><line>2</line></clef></attributes>\n");
        }
        x.push_str(m);
        x.push_str("\n</measure>\n");
    }
    x.push_str("</part>\n</score-partwise>\n");
    x
}

/// A quarter note with these notations.
fn q(step: char, octave: i8, notations: &str) -> String {
    let no = match notations {
        "" => String::new(),
        n => format!("<notations>{n}</notations>"),
    };
    format!("<note><pitch><step>{step}</step><octave>{octave}</octave></pitch><duration>2</duration><voice>1</voice><type>quarter</type>{no}</note>")
}

fn slur(ty: &str, n: u8) -> String {
    format!("<slur type=\"{ty}\" number=\"{n}\"/>")
}

/// Two bars: a slur of number 1 started and never stopped, its `continue`s on every note under
/// it as Soundslice writes them (on a note under two of its number, two), a slur of the same
/// number nested in it and stopped, and a slur of number 2 started on the last note with
/// nothing after it.
fn unstopped() -> String {
    let c = |n: usize| slur("continue", 1).repeat(n);
    let m1 = [
        q('C', 4, &slur("start", 1)),
        q('D', 4, &(c(1) + &slur("start", 1))),
        q('E', 4, &c(2)),
        q('F', 4, &(c(1) + &slur("stop", 1))),
    ]
    .join("\n");
    let m2 = [
        q('G', 4, &c(1)),
        q('A', 4, &c(1)),
        q('B', 4, ""),
        q('C', 5, &slur("start", 2)),
    ]
    .join("\n");
    file(&[&m1, &m2], "")
}

/// The line (from 1) of the `k`th occurrence of `what` in `x`.
fn line_of(x: &str, what: &str, k: usize) -> u32 {
    let at = x.match_indices(what).nth(k).expect("there").0;
    1 + x[..at].matches('\n').count() as u32
}

/// A note's first step and octave.
type At = (char, i8);

/// The slurs as (the start's note's step and octave, the stop's), in order.
fn slurs(s: &Score) -> Vec<(At, Option<At>)> {
    let at = |a: &Anchor| {
        let n = a.note().expect("on a note");
        match &s.notes[n].kind {
            Kind::Pitches(ps) => (ps[0].step, ps[0].octave),
            _ => panic!("a note"),
        }
    };
    let mut v: Vec<_> = s
        .spans
        .iter()
        .filter(|sp| sp.kind == SpanKind::Slur)
        .map(|sp| (at(&sp.start), sp.end.as_ref().map(at)))
        .collect();
    v.sort();
    v
}

#[test]
fn a_slur_never_stopped_ends_on_its_last_continue_and_is_doubted() {
    let x = unstopped();
    let (s, report) = read_reporting(&x).expect("read");
    assert_eq!(report.reader, ReadBy::Foreign);
    // R1: written back, the file
    assert_eq!(splice::write(&s).unwrap(), x);
    // (the outer slur ends on the A, the last note with a continue of its own; the nested one
    // of its number is the file's)
    assert_eq!(
        slurs(&s),
        vec![(('C', 4), Some(('A', 4))), (('D', 4), Some(('F', 4)))]
    );
    let outer = s
        .spans
        .with_ids()
        .find(|(_, sp)| sp.kind == SpanKind::Slur && sp.start == Anchor::Note(0))
        .map(|(id, _)| id)
        .expect("the outer slur");
    assert!(s.given_spans[&outer].stop_as_continue);
    // (the continues over the notes, its stop's not among them)
    let cont = |n: EventId| s.given.get(&n).map_or(vec![], |g| g.slur_continues.clone());
    assert_eq!(cont(1), vec![1]);
    assert_eq!(cont(2), vec![1, 1]);
    assert_eq!(cont(3), vec![1]);
    assert_eq!(cont(4), vec![1]);
    assert_eq!(cont(5), Vec::<u8>::new());
    // the slur of number 2 with nothing after it: said alone
    assert_eq!(s.lone_notes[&7].slur_opens, 1);
    // both doubted, the bars open
    let d = s.doubts();
    assert_eq!(d.len(), 2, "{d:?}");
    assert_eq!((d[0].0, d[0].1), (0, 0));
    assert_eq!(
        d[0].2.what,
        Doubted::SpanEnd {
            kind: SpanLine::Slur,
            missing: SpanSide::Stop,
            how: ReadAs::EndedOnContinue {
                span: outer,
                last: 5
            },
            on: Anchor::Note(0),
        }
    );
    assert_eq!(
        d[0].2.xml_line,
        Some(line_of(&x, "<slur type=\"start\"", 0))
    );
    assert_eq!((d[1].0, d[1].1), (0, 1));
    assert!(matches!(
        d[1].2.what,
        Doubted::SpanEnd {
            kind: SpanLine::Slur,
            missing: SpanSide::Stop,
            how: ReadAs::Alone,
            on: Anchor::Note(7)
        }
    ));
    assert_eq!(
        d[1].2.xml_line,
        Some(line_of(&x, "<slur type=\"start\" number=\"2\"", 0))
    );
    assert!(s.gaps().is_empty(), "{:?}", s.gaps());
}

#[test]
fn a_slur_ended_on_its_continue_is_written_anew_as_the_file_has_it() {
    let x = unstopped();
    let mut s = read(&x).expect("read");
    for bi in 0..2 {
        splice::check_measure(&mut s, 0, bi).expect("the same facts written anew");
        s.set_anew(0, bi);
    }
    let anew = splice::write(&s).unwrap();
    // (every continue the file has, its last the outer slur's stop; no stop of its own)
    assert_eq!(anew.matches("type=\"continue\"").count(), 6, "{anew}");
    assert_eq!(anew.matches("<slur type=\"stop\"").count(), 1, "{anew}");
    assert_eq!(anew.matches("<slur type=\"start\"").count(), 3, "{anew}");
    let again = read(&anew).expect("read again");
    assert_eq!(slurs(&again), slurs(&s));
    assert_eq!(again.doubts().len(), 2);
}

#[test]
fn a_slur_ended_on_its_continue_prints_compiles_and_reads_back_the_same() {
    let s = read(&unstopped()).expect("read");
    let text = crate::fmn::print(&s).expect("printed");
    assert!(text.contains("(:open"), "{text}");
    // (the slur ended on its last `continue` is an ordinary slur in .fmn, `(` to `)`: no word
    // of its own; the only end said alone is the slur of number 2's. What the file wrote is
    // the span's hint and the bar's doubt, in the model)
    assert_eq!(text.matches(":open").count(), 1, "{text}");
    assert!(
        !text.contains(":end") && !text.contains("continue"),
        "{text}"
    );
    let (back, _) = crate::fmn::parse(&text).unwrap_or_else(|e| panic!("{e}\n{text}"));
    assert_eq!(slurs(&back), slurs(&s));
    // (a score from .fmn doubts nothing)
    assert!(back.doubts().is_empty());
    let xml = crate::musicxml::write(&back).expect("compiled");
    assert!(!xml.contains("continue\""), "{xml}");
    let (strict, report) = read_reporting(&xml).expect("read");
    assert_eq!(report.reader, ReadBy::Strict);
    assert_eq!(slurs(&strict), slurs(&s));
    assert!(strict.doubts().is_empty());
    // R1 on the compiler's file
    assert_eq!(splice::write(&strict).unwrap(), xml);
}

#[test]
fn the_compilers_own_file_is_not_doubted() {
    let x = unstopped().replacen(
        "<part-list>",
        &format!(
            "<identification><encoding>{COMPILER_MARK}</encoding></identification>\n<part-list>"
        ),
        1,
    );
    let (s, report) = read_reporting(&x).expect("read");
    assert!(report.compiler_mark);
    assert_eq!(report.reader, ReadBy::Foreign);
    assert!(s.doubts().is_empty());
    // (read as ever: the same slurs)
    assert_eq!(slurs(&s).len(), 2);
    assert_eq!(splice::write(&s).unwrap(), x);
}

#[test]
fn a_doubt_goes_with_what_it_names() {
    let mut s = read(&unstopped()).expect("read");
    assert_eq!(s.doubts().len(), 2);
    // an edit elsewhere keeps both
    let mut e = s.edit();
    e.apply(Op::Step {
        ev: 6,
        note: None,
        by: 1,
    })
    .expect("applied");
    e.commit().expect("committed");
    assert_eq!(s.doubts().len(), 2);
    assert_eq!(s.doubts.len(), 2);
    // the note of the lone start deleted: its doubt goes
    let mut e = s.edit();
    e.apply(Op::Delete { ev: 7 }).expect("applied");
    e.apply(Op::SetValue { ev: 6, base: 2 }).expect("applied");
    e.commit().expect("committed");
    let d = s.doubts();
    assert_eq!(d.len(), 1, "{d:?}");
    assert!(matches!(
        d[0].2.what,
        Doubted::SpanEnd {
            how: ReadAs::EndedOnContinue { .. },
            ..
        }
    ));
    // the slur it names taken away: it goes
    let Doubted::SpanEnd {
        how: ReadAs::EndedOnContinue { span, .. },
        ..
    } = d[0].2.what
    else {
        panic!("ended on a continue")
    };
    let mut e = s.edit();
    e.apply(Op::RemoveSpan { span }).expect("applied");
    e.commit().expect("committed");
    assert!(s.doubts().is_empty());
    assert!(s.doubts.is_empty());
}

fn wedge(ty: &str, n: u8) -> String {
    format!("<direction placement=\"below\"><direction-type><wedge type=\"{ty}\" number=\"{n}\"/></direction-type></direction>")
}

#[test]
fn a_hairpin_never_stopped_and_a_stop_from_nowhere_are_doubted() {
    let m1 = [
        wedge("crescendo", 1),
        q('C', 4, ""),
        q('D', 4, ""),
        wedge("stop", 1),
        q('E', 4, ""),
        q('F', 4, ""),
    ]
    .join("\n");
    // (the stop's number is one no hairpin before it has had: a stop of number 1 here would
    // be the crescendo's stop written again, which is not doubted)
    let m2 = [
        q('G', 4, ""),
        wedge("stop", 3),
        q('A', 4, ""),
        wedge("diminuendo", 2),
        q('B', 4, ""),
        q('C', 5, ""),
    ]
    .join("\n");
    let x = file(&[&m1, &m2], "");
    let s = read(&x).expect("read");
    let d = s.doubts();
    let got: Vec<_> = d
        .iter()
        .map(|(p, b, d)| {
            let Doubted::SpanEnd {
                kind, missing, how, ..
            } = d.what.clone();
            (*p, *b, kind, missing, how, d.xml_line)
        })
        .collect();
    assert_eq!(
        got,
        vec![
            (
                0,
                1,
                SpanLine::Hairpin,
                SpanSide::Start,
                ReadAs::Alone,
                Some(line_of(&x, "<wedge type=\"stop\"", 1))
            ),
            (
                0,
                1,
                SpanLine::Hairpin,
                SpanSide::Stop,
                ReadAs::Alone,
                Some(line_of(&x, "<wedge type=\"diminuendo\"", 0))
            ),
        ]
    );
    assert!(s.gaps().is_empty(), "{:?}", s.gaps());
    let text = crate::fmn::print(&s).expect("printed");
    assert!(
        text.contains("\\!:end") && text.contains("\\>:open"),
        "{text}"
    );
}

/// The hairpin doubts of a score as (bar, the end missing, the file's line).
fn hairpin_doubts(s: &Score) -> Vec<(usize, SpanSide, Option<u32>)> {
    s.doubts()
        .iter()
        .map(|(_, b, d)| {
            let Doubted::SpanEnd {
                kind, missing, how, ..
            } = d.what.clone();
            assert_eq!((kind, how), (SpanLine::Hairpin, ReadAs::Alone));
            (*b, missing, d.xml_line)
        })
        .collect()
}

/// MuseScore Studio writes a hairpin's stop a second time, often at its bar's end: a stop of
/// a number whose hairpin has already closed, none of that number started since. It closes
/// nothing and nothing is lost, so it is read as the file has it (`\!:end`) and not doubted,
/// however many times it is written and wherever (the same bar, the bar's end, a later bar).
#[test]
fn a_hairpin_stopped_again_after_it_closed_is_not_doubted() {
    let m1 = [
        wedge("crescendo", 1),
        q('C', 4, ""),
        q('D', 4, ""),
        wedge("stop", 1),
        q('E', 4, ""),
        q('F', 4, ""),
        wedge("stop", 1),
    ]
    .join("\n");
    let m2 = [
        q('G', 4, ""),
        wedge("stop", 1),
        q('A', 4, ""),
        q('B', 4, ""),
        q('C', 5, ""),
    ]
    .join("\n");
    let x = file(&[&m1, &m2], "");
    let s = read(&x).expect("read");
    assert!(s.doubts().is_empty(), "{:?}", s.doubts());
    assert!(s.gaps().is_empty(), "{:?}", s.gaps());
    // (the hairpin is the file's, from the C to the stop after the D; each stop after it is
    // said as the file has it, a close of none)
    let hairpins: Vec<_> = s
        .spans
        .iter()
        .filter(|sp| sp.kind == SpanKind::Hairpin)
        .collect();
    assert_eq!(hairpins.len(), 1);
    assert!(hairpins[0].end.is_some());
    let text = crate::fmn::print(&s).expect("printed");
    assert_eq!(text.matches("\\!:end").count(), 2, "{text}");
    assert!(!text.contains(":open"), "{text}");
    // R1: written back, the file; written anew, the same facts
    assert_eq!(splice::write(&s).unwrap(), x);
    let mut anew = s.clone();
    for bi in 0..2 {
        splice::check_measure(&mut anew, 0, bi).expect("the same facts written anew");
    }
}

/// A stop is doubted as ever where no hairpin of its number has closed before it: a number
/// no hairpin has had (MuseScore Studio numbers a stop unlike its start), or one whose
/// hairpin started again since is paired. A start since ends the stops written again: the
/// next stop is the new hairpin's own, and a stop after that is written again in turn.
#[test]
fn a_hairpin_stop_whose_number_matches_no_start_is_still_doubted() {
    // bar 1: a crescendo of number 1 stopped by a stop numbered 2 (the stop is from nowhere,
    // the crescendo never stopped)
    let m1 = [
        wedge("crescendo", 1),
        q('C', 4, ""),
        q('D', 4, ""),
        wedge("stop", 2),
        q('E', 4, ""),
        q('F', 4, ""),
    ]
    .join("\n");
    // bar 2: a diminuendo of number 3, its stop, and the stop again; then a stop of number 2
    // again: no hairpin of number 2 ever closed, so it is from nowhere too
    let m2 = [
        wedge("diminuendo", 3),
        q('G', 4, ""),
        wedge("stop", 3),
        q('A', 4, ""),
        wedge("stop", 3),
        q('B', 4, ""),
        wedge("stop", 2),
        q('C', 5, ""),
    ]
    .join("\n");
    // bar 3: number 3 started again and stopped: paired, nothing alone
    let m3 = [
        wedge("crescendo", 3),
        q('C', 4, ""),
        q('D', 4, ""),
        q('E', 4, ""),
        wedge("stop", 3),
        q('F', 4, ""),
    ]
    .join("\n");
    let x = file(&[&m1, &m2, &m3], "");
    let s = read(&x).expect("read");
    assert_eq!(
        hairpin_doubts(&s),
        // (in a bar, the lone stop's doubt as it was found, before the start never stopped)
        vec![
            (
                0,
                SpanSide::Start,
                Some(line_of(&x, "<wedge type=\"stop\" number=\"2\"", 0))
            ),
            (
                0,
                SpanSide::Stop,
                Some(line_of(&x, "<wedge type=\"crescendo\"", 0))
            ),
            (
                1,
                SpanSide::Start,
                Some(line_of(&x, "<wedge type=\"stop\" number=\"2\"", 1))
            ),
        ]
    );
    let closed = s
        .spans
        .iter()
        .filter(|sp| sp.kind == SpanKind::Hairpin && sp.end.is_some())
        .count();
    assert_eq!(closed, 2);
    assert_eq!(splice::write(&s).unwrap(), x);
}

/// The compiler's own file says a close of none where its `.fmn` did: no doubt there either
/// way, and a stop written again is read the same.
#[test]
fn a_hairpin_stopped_again_in_the_compilers_own_file_is_read_the_same() {
    let m1 = [
        wedge("crescendo", 1),
        q('C', 4, ""),
        q('D', 4, ""),
        wedge("stop", 1),
        q('E', 4, ""),
        q('F', 4, ""),
        wedge("stop", 1),
    ]
    .join("\n");
    let x = file(&[&m1], COMPILER_MARK);
    let s = read(&x).expect("read");
    assert!(s.doubts().is_empty());
    let text = crate::fmn::print(&s).expect("printed");
    assert_eq!(text.matches("\\!:end").count(), 1, "{text}");
}

fn tied(step: char, ty: &str, value: (u32, &str)) -> String {
    format!("<note><pitch><step>{step}</step><octave>4</octave></pitch><duration>{}</duration><tie type=\"{ty}\"/><voice>1</voice><type>{}</type><notations><tied type=\"{ty}\"/></notations></note>", value.0, value.1)
}

#[test]
fn a_tie_alone_is_doubted_only_where_no_convention_explains_it() {
    let half = (4, "half");
    let h = |step: char| {
        format!("<note><pitch><step>{step}</step><octave>4</octave></pitch><duration>4</duration><voice>1</voice><type>half</type></note>")
    };
    let rest = "<note><rest/><duration>4</duration><voice>1</voice><type>half</type></note>";
    let repeat = "<barline location=\"right\"><bar-style>light-heavy</bar-style><repeat direction=\"backward\"/></barline>";
    // bar 1: a tie to nothing before a rest (left to ring): explained
    let b1 = [tied('C', "start", half), rest.to_owned()].join("\n");
    // bar 2: a tie to nothing onto the voice's next note of its pitch: doubted
    let b2 = [h('D'), tied('E', "start", half)].join("\n");
    // bar 3: the note it would land on; a tie to nothing before a repeat back: explained
    let b3 = [h('E'), tied('F', "start", half), repeat.to_owned()].join("\n");
    // bar 4: a tie from nothing at the bar's start after the repeat: explained; one from
    // nothing in the bar's middle: doubted
    let b4 = [tied('A', "stop", half), tied('G', "stop", half)].join("\n");
    let x = file(&[&b1, &b2, &b3, &b4], "");
    let s = read(&x).expect("read");
    let lone: usize = s
        .notes
        .iter()
        .map(|n| match &n.kind {
            Kind::Pitches(ps) => ps.iter().filter(|p| p.tie_open || p.tie_end).count(),
            _ => 0,
        })
        .sum();
    assert_eq!(lone, 5);
    let got: Vec<_> = s
        .doubts()
        .iter()
        .map(|(_, b, d)| {
            let Doubted::SpanEnd {
                kind, missing, on, ..
            } = d.what.clone();
            assert_eq!(kind, SpanLine::Tie);
            (*b, missing, on, d.xml_line)
        })
        .collect();
    assert_eq!(
        got,
        vec![
            (
                1,
                SpanSide::Stop,
                Anchor::Pitch(3, ('E', 0, 4)),
                Some(line_of(&x, "<tied type=\"start\"", 1))
            ),
            (
                3,
                SpanSide::Start,
                Anchor::Pitch(7, ('G', 0, 4)),
                Some(line_of(&x, "<tied type=\"stop\"", 1))
            ),
        ]
    );
}

#[test]
fn slurs_never_stopped_end_as_they_nest_and_one_after_another() {
    let c = |n: usize| slur("continue", 1).repeat(n);
    // two never stopped, one in the other: the inner ends first (on the E), the outer on the G
    let m1 = [
        q('C', 4, &slur("start", 1)),
        q('D', 4, &(c(1) + &slur("start", 1))),
        q('E', 4, &c(2)),
        q('F', 4, &c(1)),
    ]
    .join("\n");
    // one after another: the first ends on the B (the C after it has none), the second on
    // the E; a rest under a slur carries none
    let m2 = [
        q('G', 4, &c(1)),
        q('A', 4, &slur("start", 1)),
        q('B', 4, &c(1)),
        q('C', 5, ""),
    ]
    .join("\n");
    let rest = "<note><rest/><duration>2</duration><voice>1</voice><type>quarter</type></note>";
    let m3 = [
        q('D', 5, &slur("start", 1)),
        rest.to_owned(),
        q('E', 5, &c(1)),
        q('F', 5, ""),
    ]
    .join("\n");
    let x = file(&[&m1, &m2, &m3], "");
    let s = read(&x).expect("read");
    assert_eq!(
        slurs(&s),
        vec![
            (('A', 4), Some(('B', 4))),
            (('C', 4), Some(('G', 4))),
            (('D', 4), Some(('E', 4))),
            (('D', 5), Some(('E', 5))),
        ]
    );
    assert_eq!(s.doubts().len(), 4);
    assert!(s.gaps().is_empty(), "{:?}", s.gaps());
    assert_eq!(splice::write(&s).unwrap(), x);
}
