//! The operations against an oracle: a score edited by them is what the compiler makes of its
//! printed text edited by hand (the same said layer, the same MusicXML); and read from its
//! MusicXML, the measures the edit does not list are their bytes, and the file written reads
//! back as the edited score.

use super::*;
use crate::fmn;
use crate::musicxml::{self, read::read, splice};
use crate::refusal::Kind as RefusalKind;
use crate::said;

const HEAD: &str = "part V \"Voice\" voice\ntime 2/4\n";
const PIANO: &str = "part V \"Voice\" voice\npart P \"Piano\" piano\ntime 2/4\nclef P.2 bass\n";

fn compiled(text: &str) -> Score {
    fmn::parse(text)
        .unwrap_or_else(|e| panic!("{e:#}\n{text}"))
        .0
}

fn pitch(step: char, alter: i8, octave: i8) -> Pitch {
    Pitch {
        step,
        alter,
        octave,
        force: None,
        bracket: false,
        tie: false,
        held: false,
        respelt: false,
        to_grace: false,
        tie_open: false,
        tie_end: false,
        drawn: PitchDrawn::default(),
    }
}

/// The `k`th note (from 0) of part `p`'s line `line` in bar `bar` (from 0).
fn note_of(s: &Score, p: usize, bar: usize, line: (u8, u8), k: usize) -> EventId {
    notes_in(&s.parts[p].measures[bar].voices[&line])[k]
}

/// The `k`th note of the first part's first line in bar `bar`.
fn note(s: &Score, bar: usize, k: usize) -> EventId {
    note_of(s, 0, bar, (1, 1), k)
}

/// The spans of a kind, by id.
fn spans(s: &Score, kind: SpanKind) -> Vec<SpanId> {
    s.spans
        .with_ids()
        .filter(|(_, sp)| sp.kind == kind)
        .map(|(i, _)| i)
        .collect()
}

/// The first part's first staff.
fn voice(s: &Score) -> StaffRef {
    StaffRef {
        part: s.parts[0].id.clone(),
        staff: 1,
    }
}

/// The ops run by `edit` on the score of `text`, compiled and read back from its MusicXML: each
/// commits the bars `bars`, and is the score of `hand` (the text edited by hand). Read back,
/// the measures not listed are their bytes, and the spliced file reads back as the edited
/// score. Returns the read score, committed.
fn oracle(text: &str, edit: impl Fn(&mut Edit), hand: &str, bars: &[usize]) -> Score {
    let want = compiled(hand);
    let want_x = musicxml::write(&want).unwrap();
    // the compiled score
    let mut s = compiled(text);
    let mut e = s.edit();
    edit(&mut e);
    assert_eq!(e.reaches(), bars, "reaches, compiled");
    let listed = e.commit().unwrap_or_else(|r| panic!("{r}"));
    assert_eq!(listed, bars, "listed, compiled");
    assert_eq!(said::dump(&s), said::dump(&want), "said, compiled");
    assert_eq!(musicxml::write(&s).unwrap(), want_x, "written, compiled");
    assert_eq!(
        fmn::print(&s).unwrap(),
        fmn::print(&want).unwrap(),
        "printed"
    );
    // the score read from its file
    let x = musicxml::write(&compiled(text)).unwrap();
    let mut r = read(&x).unwrap();
    let before = r.clone();
    let mut e = r.edit();
    edit(&mut e);
    let listed = e.commit().unwrap_or_else(|r| panic!("{r}"));
    assert_eq!(listed, bars, "listed, read");
    // (read from a file, the parts are named as the file names them)
    assert_eq!(
        said::dump(&r),
        said::dump(&read(&want_x).unwrap()),
        "said, read"
    );
    let spliced = splice::write(&r).unwrap();
    // (the file keeps its divisions: where the text's own are others, its bytes are too)
    if before.source().unwrap().divisions() == Some(musicxml::divisions(&want)) {
        assert_eq!(spliced, want_x, "spliced");
    }
    let again = read(&spliced).unwrap();
    assert_eq!(said::dump(&again), said::dump(&r), "read back");
    let (src0, src1) = (before.source().unwrap(), again.source().unwrap());
    for p in 0..r.parts.len() {
        for b in 0..r.bars.len() {
            if !bars.contains(&b) {
                assert_eq!(
                    src1.measure(p, b),
                    src0.measure(p, b),
                    "part {p}, bar {b} untouched"
                );
            }
        }
    }
    r
}

/// An op refused, with its words; the score as it was.
fn refused_with(s: &mut Score, op: Op) -> Refusal {
    let before = said::dump(s);
    let mut e = s.edit();
    let r = e.apply(op).expect_err("refused");
    assert_eq!(said::dump(e.score()), before);
    r
}

fn edit_kind(r: &Refusal) -> &Refused {
    match &r.kind {
        RefusalKind::Edit(k) => k,
        k => panic!("not an edit's refusal: {k:?}"),
    }
}

fn insert(e: &mut Edit, at: Place, kind: Kind, base: u32) -> EventId {
    let what = New {
        kind,
        base,
        dots: 0,
    };
    e.apply(Op::Insert { at, what }).unwrap().event.unwrap()
}

#[test]
fn a_step_up_is_the_text_with_the_next_note() {
    let text = format!("{HEAD}bar 1\nV: c5/4 d5\nbar 2\nV: e5/2\n");
    let hand = format!("{HEAD}bar 1\nV: c5/4 e5\nbar 2\nV: e5/2\n");
    oracle(
        &text,
        |e| {
            let n = note(e.score(), 0, 1);
            e.apply(Op::Step {
                ev: n,
                note: None,
                by: 1,
            })
            .unwrap();
        },
        &hand,
        &[0],
    );
}

#[test]
fn a_step_keeps_the_accidental_against_the_key() {
    let text = format!("{HEAD}key 2 major\nbar 1\nV: fs4/4 bf4\n");
    let hand = format!("{HEAD}key 2 major\nbar 1\nV: g4/4 c5\n");
    oracle(
        &text,
        |e| {
            for k in 0..2 {
                let n = note(e.score(), 0, k);
                e.apply(Op::Step {
                    ev: n,
                    note: None,
                    by: 1,
                })
                .unwrap();
            }
        },
        &hand,
        &[0],
    );
}

#[test]
fn an_edit_undone_writes_nothing() {
    let text = format!("{HEAD}bar 1\nV: c5/4 d5\nbar 2\nV: e5/2\n");
    let x = musicxml::write(&compiled(&text)).unwrap();
    let mut r = read(&x).unwrap();
    let mut e = r.edit();
    let n = note(e.score(), 1, 0);
    e.apply(Op::Step {
        ev: n,
        note: None,
        by: 1,
    })
    .unwrap();
    e.apply(Op::Step {
        ev: n,
        note: None,
        by: -1,
    })
    .unwrap();
    assert!(e.reaches().is_empty());
    assert_eq!(e.commit().unwrap(), Vec::<usize>::new());
    assert_eq!(splice::write(&r).unwrap(), x);
    // an edit committed, then its inverse committed: the measure is its bytes again
    let mut e = r.edit();
    e.apply(Op::Alter {
        ev: n,
        note: None,
        by: 1,
    })
    .unwrap();
    assert_eq!(e.commit().unwrap(), vec![1]);
    assert!(r.is_anew(0, 1));
    let mut e = r.edit();
    e.apply(Op::Alter {
        ev: n,
        note: None,
        by: -1,
    })
    .unwrap();
    assert_eq!(e.commit().unwrap(), Vec::<usize>::new());
    assert!(!r.is_anew(0, 1));
    assert_eq!(splice::write(&r).unwrap(), x);
}

#[test]
fn values_dots_inserts_and_deletes() {
    // (the file's divisions are a quarter's: bars 1 and 2 are written in their own)
    let three = "bar 3\nV: g5/4 a5\n";
    let text = format!("{HEAD}bar 1\nV: c5/4 d5\nbar 2\nV: e5/2\n{three}");
    let hand = format!("{HEAD}bar 1\nV: c5/8 b4 d5/4\nbar 2\nV: e5/4. f5/8\n{three}");
    oracle(
        &text,
        |e| {
            let c = note(e.score(), 0, 0);
            e.apply(Op::SetValue { ev: c, base: 8 }).unwrap();
            insert(e, Place::After(c), Kind::Pitches(vec![pitch('B', 0, 4)]), 8);
            let n = note(e.score(), 1, 0);
            e.apply(Op::SetValue { ev: n, base: 4 }).unwrap();
            e.apply(Op::ToggleDot { ev: n }).unwrap();
            let end = Place::End {
                bar: 1,
                voice: (e.score().parts[0].id.clone(), 1, 1),
            };
            insert(e, end, Kind::Pitches(vec![pitch('F', 0, 5)]), 8);
        },
        &hand,
        &[0, 1],
    );
    let hand = format!("{HEAD}bar 1\nV: d5/2\nbar 2\nV: e5/2\n{three}");
    oracle(
        &text,
        |e| {
            let c = note(e.score(), 0, 0);
            e.apply(Op::Delete { ev: c }).unwrap();
            let d = note(e.score(), 0, 0);
            e.apply(Op::SetValue { ev: d, base: 2 }).unwrap();
        },
        &hand,
        &[0],
    );
}

#[test]
fn a_bar_over_or_short_is_refused_at_commit_and_fixed() {
    let text = format!("{HEAD}bar 1\nV: c5/4 d5\nV lyrics: la li\nbar 2\nV: e5/2\n");
    let mut s = compiled(&text);
    let mut e = s.edit();
    let c = note(e.score(), 0, 0);
    e.apply(Op::ToggleDot { ev: c }).unwrap();
    assert_eq!(e.fill_words(0).len(), 1, "{:?}", e.fill_words(0));
    let d = note(e.score(), 0, 1);
    e.apply(Op::SetSyllable {
        ev: d,
        verse: 1,
        text: "lo".into(),
    })
    .unwrap();
    let r = e.commit().expect_err("over");
    assert!(matches!(edit_kind(&r), Refused::Fill(_)), "{r}");
    assert_eq!(said::dump(&s), said::dump(&compiled(&text)));
    let mut e = s.edit();
    let c = note(e.score(), 0, 0);
    e.apply(Op::ToggleDot { ev: c }).unwrap();
    let d = note(e.score(), 0, 1);
    e.apply(Op::SetValue { ev: d, base: 8 }).unwrap();
    assert!(e.fill_words(0).is_empty());
    e.apply(Op::SetSyllable {
        ev: d,
        verse: 1,
        text: "lo".into(),
    })
    .unwrap();
    assert_eq!(e.commit().unwrap(), vec![0]);
    let want = compiled(&format!(
        "{HEAD}bar 1\nV: c5/4. d5/8\nV lyrics: la lo\nbar 2\nV: e5/2\n"
    ));
    assert_eq!(said::dump(&s), said::dump(&want));
}

#[test]
fn a_tie_out_of_a_bar_and_off_again() {
    let text = format!("{HEAD}bar 1\nV: c5/4 d5\nbar 2\nV: d5/2\nbar 3\nV: e5/2\n");
    let hand = format!("{HEAD}bar 1\nV: c5/4 d5~\nbar 2\nV: d5/2\nbar 3\nV: e5/2\n");
    let mut r = oracle(
        &text,
        |e| {
            let d = note(e.score(), 0, 1);
            e.apply(Op::Tie {
                ev: d,
                note: None,
                on: true,
            })
            .unwrap();
        },
        &hand,
        &[0, 1],
    );
    let mut e = r.edit();
    let d = note(e.score(), 0, 1);
    e.apply(Op::Tie {
        ev: d,
        note: None,
        on: false,
    })
    .unwrap();
    assert_eq!(e.commit().unwrap(), Vec::<usize>::new());
    let x = musicxml::write(&compiled(&text)).unwrap();
    assert_eq!(said::dump(&r), said::dump(&read(&x).unwrap()));
    assert_eq!(
        splice::write(&r).unwrap(),
        musicxml::write(&compiled(&text)).unwrap()
    );
}

#[test]
fn a_tie_into_the_next_bar_hides_its_accidental() {
    let text = format!("{HEAD}bar 1\nV: c5/4 fs5\nbar 2\nV: fs5/2\n");
    let hand = format!("{HEAD}bar 1\nV: c5/4 fs5~\nbar 2\nV: fs5/2\n");
    oracle(
        &text,
        |e| {
            let f = note(e.score(), 0, 1);
            e.apply(Op::Tie {
                ev: f,
                note: None,
                on: true,
            })
            .unwrap();
        },
        &hand,
        &[0, 1],
    );
}

#[test]
fn a_tie_to_another_pitch_is_refused() {
    let mut s = compiled(&format!("{HEAD}bar 1\nV: c5/4 d5\nbar 2\nV: e5/2\n"));
    let d = note(&s, 0, 1);
    let r = refused_with(
        &mut s,
        Op::Tie {
            ev: d,
            note: None,
            on: true,
        },
    );
    assert!(matches!(edit_kind(&r), Refused::Tie), "{r}");
    assert_eq!(
        r.sentence(),
        "a tie from bar 1's last note wants d5 next, and bar 2's first note is e5"
    );
}

#[test]
fn a_pitch_out_of_range_and_a_note_not_there_are_refused() {
    let mut s = compiled(&format!("{HEAD}bar 1\nV: c9/4 d5\n"));
    let c = note(&s, 0, 0);
    let r = refused_with(&mut s, Op::Octave { ev: c, by: 1 });
    assert!(matches!(edit_kind(&r), Refused::Pitch), "{r}");
    let r = refused_with(&mut s, Op::Delete { ev: 999 });
    assert!(
        matches!(edit_kind(&r), Refused::NoSuchEvent { ev: 999 }),
        "{r}"
    );
    assert_eq!(r.sentence(), "there is no note 999 in the score");
}

#[test]
fn a_tied_note_sings_nothing() {
    let mut s = compiled(&format!(
        "{HEAD}bar 1\nV: c5/4 d5~\nV lyrics: la li\nbar 2\nV: d5/4 e5\nV lyrics: lo\n"
    ));
    let d = note(&s, 1, 0);
    let r = refused_with(
        &mut s,
        Op::SetSyllable {
            ev: d,
            verse: 1,
            text: "me".into(),
        },
    );
    assert!(matches!(edit_kind(&r), Refused::Syllable), "{r}");
    // a tie onto a note that sings
    let mut s = compiled(&format!(
        "{HEAD}bar 1\nV: c5/4 d5\nV lyrics: la li\nbar 2\nV: d5/4 e5\nV lyrics: me lo\n"
    ));
    let d = note(&s, 0, 1);
    let r = refused_with(
        &mut s,
        Op::Tie {
            ev: d,
            note: None,
            on: true,
        },
    );
    assert_eq!(
        r.sentence(),
        "bar 2's first note sings 'me'; a tied note sings nothing"
    );
}

#[test]
fn a_slur_moved_from_bar_to_bar_touches_its_ends_alone() {
    let bars = |slur: &dyn Fn(usize) -> &'static str| {
        let mut t = HEAD.to_owned();
        for b in 1..=7 {
            t.push_str(&format!("bar {b}\nV: {}\n", slur(b)));
        }
        t
    };
    let text = bars(&|b| if b == 3 { "c5/4( d5)" } else { "c5/4 d5" });
    let hand = bars(&|b| match b {
        3 => "c5/4( d5",
        6 => "c5/4 d5)",
        _ => "c5/4 d5",
    });
    oracle(
        &text,
        |e| {
            let sl = spans(e.score(), SpanKind::Slur)[0];
            let to = note(e.score(), 5, 1);
            e.apply(Op::MoveEnd {
                span: sl,
                which: End::Stop,
                to: Anchor::Note(to),
            })
            .unwrap();
        },
        &hand,
        &[2, 5],
    );
    // taken away, and made over a bar line
    let made = bars(&|b| match b {
        1 => "c5/4( d5",
        2 => "c5/4 d5)",
        _ => "c5/4 d5",
    });
    oracle(
        &hand,
        |e| {
            let sl = spans(e.score(), SpanKind::Slur)[0];
            e.apply(Op::RemoveSpan { span: sl }).unwrap();
            let (a, z) = (note(e.score(), 0, 0), note(e.score(), 1, 1));
            e.apply(Op::AddSpan {
                kind: NewSpan::Slur,
                from: Anchor::Note(a),
                to: Anchor::Note(z),
            })
            .unwrap();
        },
        &made,
        &[0, 1, 2, 5],
    );
}

#[test]
fn a_deleted_note_loses_the_span_that_ends_on_it() {
    let mut s = compiled(&format!("{HEAD}bar 1\nV: c5/4( d5\nbar 2\nV: e5/4) f5\n"));
    let mut e = s.edit();
    let n = note(e.score(), 1, 0);
    e.apply(Op::Delete { ev: n }).unwrap();
    let lost = e.loses();
    assert_eq!(lost.len(), 1);
    assert!(
        matches!(
            lost[0],
            Lost::Span {
                kind: SpanKind::Slur,
                bars: (0, 1),
                ..
            }
        ),
        "{lost:?}"
    );
    let f = note(e.score(), 1, 0);
    e.apply(Op::SetValue { ev: f, base: 2 }).unwrap();
    assert_eq!(e.commit().unwrap(), vec![0, 1]);
    let want = compiled(&format!("{HEAD}bar 1\nV: c5/4 d5\nbar 2\nV: f5/2\n"));
    assert_eq!(said::dump(&s), said::dump(&want));
}

#[test]
fn words_across_a_bar_line() {
    let text = format!(
        "{HEAD}bar 1\nV: c5/4 d5\nV lyrics: la li\nbar 2\nV: e5/4 f5\nV lyrics: lo lu\nbar 3\nV: g5/2\nV lyrics: ma\n"
    );
    // a hyphen on: the next syllable's bar is written anew
    let hand = format!(
        "{HEAD}bar 1\nV: c5/4 d5\nV lyrics: la li-\nbar 2\nV: e5/4 f5\nV lyrics: lo lu\nbar 3\nV: g5/2\nV lyrics: ma\n"
    );
    oracle(
        &text,
        |e| {
            let d = note(e.score(), 0, 1);
            e.apply(Op::JoinSyllable {
                ev: d,
                verse: 1,
                continues: true,
                extends: false,
            })
            .unwrap();
        },
        &hand,
        &[0, 1],
    );
    // a text changed, a syllable taken away and the one before held over its note
    let hand = format!(
        "{HEAD}bar 1\nV: c5/4 d5\nV lyrics: la ri\nbar 2\nV: e5/4 f5\nV lyrics: _ lu\nbar 3\nV: g5/2\nV lyrics: ma\n"
    );
    oracle(
        &text,
        |e| {
            let d = note(e.score(), 0, 1);
            e.apply(Op::SetSyllable {
                ev: d,
                verse: 1,
                text: "ri".into(),
            })
            .unwrap();
            let e5 = note(e.score(), 1, 0);
            e.apply(Op::SetSyllable {
                ev: e5,
                verse: 1,
                text: String::new(),
            })
            .unwrap();
            e.apply(Op::JoinSyllable {
                ev: d,
                verse: 1,
                continues: false,
                extends: true,
            })
            .unwrap();
        },
        &hand,
        &[0, 1],
    );
}

#[test]
fn a_hairpin_and_dashes_through_a_bar() {
    let text = format!("{HEAD}bar 1\nV: c5/4 d5\nbar 2\nV: e5/4 f5\nbar 3\nV: g5/2\n");
    let hand = format!("{HEAD}bar 1\nV: c5/4 \\< d5\nbar 2\nV: e5/4 f5\nbar 3\nV: g5/2 \\!\n");
    let r = oracle(
        &text,
        |e| {
            let (a, z) = (note(e.score(), 0, 1), note(e.score(), 2, 0));
            e.apply(Op::AddSpan {
                kind: NewSpan::Crescendo,
                from: Anchor::Note(a),
                to: Anchor::Note(z),
            })
            .unwrap();
        },
        &hand,
        &[0, 2],
    );
    assert_eq!(spans(&r, SpanKind::Hairpin).len(), 1);
    let dashes =
        format!("{HEAD}bar 1\nV: c5/4 _\"cresc.\"-- d5\nbar 2\nV: e5/4 f5\nbar 3\nV: g5/2 \\--\n");
    oracle(
        &text,
        |e| {
            let (a, z) = (note(e.score(), 0, 1), note(e.score(), 2, 0));
            e.apply(Op::AddSpan {
                kind: NewSpan::Dashes {
                    text: "cresc.".into(),
                    above: false,
                },
                from: Anchor::Note(a),
                to: Anchor::Note(z),
            })
            .unwrap();
        },
        &dashes,
        &[0, 2],
    );
    // taken away again
    oracle(
        &hand,
        |e| {
            let h = spans(e.score(), SpanKind::Hairpin)[0];
            e.apply(Op::RemoveSpan { span: h }).unwrap();
        },
        &text,
        &[0, 2],
    );
}

/// The id of the `k`th item of the first part's first line in bar `bar`, a mark.
fn mark_at(s: &Score, bar: usize, k: usize) -> MarkId {
    match &s.parts[0].measures[bar].voices[&(1, 1)][k] {
        Item::Dir(d) => d.id,
        Item::Note(_) => panic!("a note"),
    }
}

#[test]
fn marks_and_words() {
    let text = format!("{HEAD}bar 1\nV: c5/4 ^\"dolce\" d5\nbar 2\nV: e5/2\n");
    let hand = format!("{HEAD}bar 1\nV: c5/4-. ^\"espr.\" d5\nbar 2\nV: \\p e5/2-fermata\n");
    oracle(
        &text,
        |e| {
            let c = note(e.score(), 0, 0);
            let staccato = MarkKind(".".into());
            e.apply(Op::Mark {
                ev: c,
                mark: staccato,
                on: true,
            })
            .unwrap();
            let id = mark_at(e.score(), 0, 1);
            e.apply(Op::SetWords {
                dir: id,
                text: "espr.".into(),
            })
            .unwrap();
            let n = note(e.score(), 1, 0);
            let fermata = MarkKind("fermata".into());
            e.apply(Op::Mark {
                ev: n,
                mark: fermata,
                on: true,
            })
            .unwrap();
            e.apply(Op::AddDirection {
                at: Place::Before(n),
                dir: DirKind::Dynamic("p".into()),
            })
            .unwrap();
        },
        &hand,
        &[0, 1],
    );
    oracle(
        &hand,
        |e| {
            let id = mark_at(e.score(), 1, 0);
            e.apply(Op::RemoveDirection { dir: id }).unwrap();
            let c = note(e.score(), 0, 0);
            let staccato = MarkKind(".".into());
            e.apply(Op::Mark {
                ev: c,
                mark: staccato,
                on: false,
            })
            .unwrap();
        },
        &format!("{HEAD}bar 1\nV: c5/4 ^\"espr.\" d5\nbar 2\nV: e5/2-fermata\n"),
        &[0, 1],
    );
}

#[test]
fn chords_tuplets_voices_and_graces() {
    // (bar 1's triplet needs finer divisions than the file's: it is written in its own)
    let two = "bar 2\nV: R\nP.1: c4/8 d4 r/4\nP.2: R\n";
    let text = format!("{PIANO}bar 1\nV: c5/4 d5\nP.1: c4/8 d4 e4 f4\nP.2: c3/2\n{two}");
    let hand = format!(
        "{PIANO}bar 1\nV: <c5 e5>/4 g:b4/16 d5/4\nP.1: 3:2{{ c4/8 d4 e4 }} f4/4\nP.2: s/4 r\nP.2/2: c3/4 s\n{two}"
    );
    oracle(
        &text,
        |e| {
            let c = note(e.score(), 0, 0);
            e.apply(Op::AddNote {
                ev: c,
                pitch: pitch('E', 0, 5),
            })
            .unwrap();
            let d = note(e.score(), 0, 1);
            let g = insert(
                e,
                Place::Before(d),
                Kind::Pitches(vec![pitch('B', 0, 4)]),
                16,
            );
            e.apply(Op::SetGrace {
                ev: g,
                grace: Some(Grace { slashed: false }),
            })
            .unwrap();
            let s = e.score();
            let (a, z) = (note_of(s, 1, 0, (1, 1), 0), note_of(s, 1, 0, (1, 1), 2));
            e.apply(Op::Tuplet {
                first: a,
                last: z,
                ratio: (3, 2),
            })
            .unwrap();
            let f = note_of(e.score(), 1, 0, (1, 1), 3);
            e.apply(Op::SetValue { ev: f, base: 4 }).unwrap();
            let c3 = note_of(e.score(), 1, 0, (2, 1), 0);
            e.apply(Op::SetValue { ev: c3, base: 4 }).unwrap();
            insert(e, Place::After(c3), Kind::Rest, 4);
            e.apply(Op::ToVoice {
                ev: c3,
                voice: (2, 2),
            })
            .unwrap();
        },
        &hand,
        &[0],
    );
}

#[test]
fn a_closed_measure_refuses_what_would_write_it() {
    let text = format!("{HEAD}bar 1\nV: c5/4 d5\nbar 2\nV: e5/2\nbar 3\nV: f5/2\nbar 4\nV: g5/2\n");
    let x = musicxml::write(&compiled(&text)).unwrap();
    let mut r = read(&x).unwrap();
    let why = Closed {
        why: Why::Gap,
        what: "non-arpeggiate bracket".into(),
        at: None,
    };
    r.close(0, 1, why);
    let n = note(&r, 1, 0);
    let e = refused_with(
        &mut r,
        Op::Step {
            ev: n,
            note: None,
            by: 1,
        },
    );
    assert!(matches!(edit_kind(&e), Refused::Closed(_)), "{e}");
    assert_eq!(
        e.sentence(),
        "bar 2 holds a non-arpeggiate bracket, which cannot be edited yet"
    );
    // a slur over it is fine; one that ends in it is refused
    let (a, z) = (note(&r, 0, 0), note(&r, 2, 0));
    let mut e = r.edit();
    e.apply(Op::AddSpan {
        kind: NewSpan::Slur,
        from: Anchor::Note(a),
        to: Anchor::Note(z),
    })
    .unwrap();
    assert_eq!(e.commit().unwrap(), vec![0, 2]);
    let d = note(&r, 0, 1);
    let into = Op::AddSpan {
        kind: NewSpan::Slur,
        from: Anchor::Note(d),
        to: Anchor::Note(n),
    };
    let e = refused_with(&mut r, into);
    assert!(matches!(edit_kind(&e), Refused::Closed(_)), "{e}");
}

/// A note made a triplet of itself and two rests, each of half its value: as long as it was,
/// in thirds. Returns the rests.
fn triplet(e: &mut Edit, n: EventId) -> [EventId; 2] {
    let base = e.score().notes[n].base * 2;
    e.apply(Op::SetValue { ev: n, base }).unwrap();
    let a = insert(e, Place::After(n), Kind::Rest, base);
    let b = insert(e, Place::After(a), Kind::Rest, base);
    let ratio = (3, 2);
    e.apply(Op::Tuplet {
        first: n,
        last: b,
        ratio,
    })
    .unwrap();
    [a, b]
}

/// [`triplet`] undone.
fn untriplet(e: &mut Edit, n: EventId, rests: [EventId; 2]) {
    e.apply(Op::Untuplet { ev: n }).unwrap();
    for m in rests {
        e.apply(Op::Delete { ev: m }).unwrap();
    }
    let base = e.score().notes[n].base / 2;
    e.apply(Op::SetValue { ev: n, base }).unwrap();
}

/// The file `x` read, the note `pick` names made a triplet ([`triplet`]) and committed: bar
/// `bar` alone is listed, and its measure opens and closes stating its own divisions; every
/// other measure is its bytes; the file spliced reads back as the edited score; and undone,
/// it is `x` again. Returns the file spliced with the triplet.
fn finer(x: &str, bar: usize, pick: impl Fn(&Score) -> EventId) -> String {
    let mut r = read(x).unwrap();
    let before = r.clone();
    let n = pick(&r);
    let part = find_event(&r, n).unwrap().part;
    let mut e = r.edit();
    let rests = triplet(&mut e, n);
    let reaches = e.reaches();
    let listed = e.commit().unwrap_or_else(|r| panic!("{r}"));
    assert_eq!(listed, vec![bar]);
    assert_eq!(reaches, listed);
    let y = splice::write(&r).unwrap();
    let again = read(&y).unwrap();
    assert_eq!(said::dump(&again), said::dump(&r), "read back");
    let (sx, sy) = (before.source().unwrap(), again.source().unwrap());
    for p in 0..r.parts.len() {
        for b in 0..r.bars.len() {
            let (old, new) = (sx.measure(p, b).unwrap(), sy.measure(p, b).unwrap());
            if b != bar {
                assert_eq!(new, old, "part {p}, bar {b} untouched");
            } else if p == part {
                assert_ne!(new, old);
                // (it opens in its own divisions and closes in the file's)
                assert!(new.matches("<divisions>").count() >= 2, "{new}");
                let k = sx.divisions_into(p, b).unwrap();
                let close = format!("<divisions>{k}</divisions>");
                assert!(new.contains(&close), "{new}");
            }
        }
    }
    let mut undo = r.clone();
    let mut e = undo.edit();
    untriplet(&mut e, n, rests);
    assert_eq!(e.commit().unwrap(), Vec::<usize>::new());
    assert_eq!(splice::write(&undo).unwrap(), x, "undone");
    y
}

#[test]
fn a_note_finer_than_the_files_divisions_is_written_in_its_measures_own() {
    let text = format!("{HEAD}bar 1\nV: c5/4 d5\nbar 2\nV: e5/4 f5\nbar 3\nV: g5/2\n");
    let x = musicxml::write(&compiled(&text)).unwrap();
    // in a middle bar, and in the first
    finer(&x, 1, |s| note(s, 1, 0));
    finer(&x, 0, |s| note(s, 0, 1));
    // the same edit on the text: the score is the same
    let mut s = compiled(&text);
    let mut e = s.edit();
    let n = note(e.score(), 1, 0);
    triplet(&mut e, n);
    assert_eq!(e.commit().unwrap(), vec![1]);
    let hand =
        format!("{HEAD}bar 1\nV: c5/4 d5\nbar 2\nV: 3:2{{ e5/8 r r }} f5/4\nbar 3\nV: g5/2\n");
    assert_eq!(said::dump(&s), said::dump(&compiled(&hand)));
}

#[test]
fn a_finer_measure_in_a_part_of_two_staves() {
    let text = format!(
        "{PIANO}bar 1\nV: c5/2\nP.1: c4/4 d4\nP.2: c3/2\nbar 2\nV: d5/2\nP.1: e4/2\nP.2: g2/4 c3\nbar 3\nV: e5/2\nP.1: f4/2\nP.2: c3/2\n"
    );
    let x = musicxml::write(&compiled(&text)).unwrap();
    finer(&x, 1, |s| note_of(s, 1, 1, (2, 1), 1));
    finer(&x, 1, |s| note_of(s, 1, 1, (1, 1), 0));
}

#[test]
fn finer_measures_twice_in_a_row() {
    let text = format!("{HEAD}bar 1\nV: c5/4 d5\nbar 2\nV: e5/4 f5\nbar 3\nV: g5/4 a5\n");
    let x = musicxml::write(&compiled(&text)).unwrap();
    let y = finer(&x, 0, |s| note(s, 0, 0));
    // the file spliced, read, edited again in another bar
    let z = finer(&y, 2, |s| note(s, 2, 1));
    let both = format!(
        "{HEAD}bar 1\nV: 3:2{{ c5/8 r r }} d5/4\nbar 2\nV: e5/4 f5\nbar 3\nV: g5/4 3:2{{ a5/8 r r }}\n"
    );
    let want = read(&musicxml::write(&compiled(&both)).unwrap()).unwrap();
    assert_eq!(said::dump(&read(&z).unwrap()), said::dump(&want));
}

/// Every staff of every bar replaced by its own printed lines: nothing changes.
fn replaced_by_itself(text: &str) {
    for source in [false, true] {
        let mut s = compiled(text);
        if source {
            s = read(&musicxml::write(&s).unwrap()).unwrap();
        }
        let before = s.clone();
        let mut e = s.edit();
        for b in 0..before.bars.len() {
            for p in &before.parts {
                for st in 1..=p.staves {
                    let fmn = fmn::print_staff(e.score(), b, &p.id, st).unwrap();
                    let staff = StaffRef {
                        part: p.id.clone(),
                        staff: st,
                    };
                    let op = Op::ReplaceVoices {
                        bar: b,
                        staff,
                        fmn: fmn.clone(),
                    };
                    e.apply(op)
                        .unwrap_or_else(|r| panic!("bar {b}, {}.{st}: {r}\n{fmn}", p.id));
                }
            }
        }
        assert!(e.reaches().is_empty(), "{:?}", e.reaches());
        assert!(e.loses().is_empty(), "{:?}", e.loses());
        let after = e.score();
        assert_eq!(said::dump(after), said::dump(&before));
        for b in 0..before.bars.len() {
            for (p, q) in before.parts.iter().zip(&after.parts) {
                let (old, new) = (&p.measures[b].voices, &q.measures[b].voices);
                assert_eq!(old.len(), new.len());
                for (k, items) in old {
                    assert_eq!(notes_in(items), notes_in(&new[k]), "ids, bar {b}");
                }
            }
        }
        let spans = |s: &Score| format!("{:?}", s.spans.with_ids().collect::<Vec<_>>());
        assert_eq!(spans(after), spans(&before));
        assert_eq!(e.commit().unwrap(), Vec::<usize>::new());
    }
}

#[test]
fn a_staff_replaced_by_its_own_lines_is_itself() {
    replaced_by_itself(&format!(
        "{PIANO}bar 1\nV: c5/8( d5) \\< e5/4~\nV lyrics: glo- ri- a\nP.1: \\p 3:2{{ c4/8 e4 g4 }} <c4 e4>/4-.\nP.2: c3/2\nbar 2\nV: e5/4 \\! f5/8 g:a4/16 a4/8\nV lyrics: _ men\nP.1: c4/4( d4\nP.1/2: s/4 g3\nP.2: R\nbar 3\nV: g5/2\nV lyrics: lo\nP.1: e4/2)\nP.2: c3/4 _\"cresc.\"-- d3\nbar 4\nV: c5/2\nV lyrics: la\nP.1: \\8va c4/4 d4 \\loco\nP.2: e3/2 \\--\n"
    ));
}

#[test]
fn a_staff_with_hairpins_alone_replaced_by_its_own_lines_is_itself() {
    // a hairpin never closed (its span ends nowhere) and a close that closes none
    replaced_by_itself(&format!(
        "{PIANO}bar 1\nV: \\<:open c5/4 \\< d5 \\!\nP.1: c4/2\nP.2: c3/2\nbar 2\nV: \\>:open e5/2\nP.1: \\!:alone c4/2\nP.2: c3/2\n"
    ));
}

#[test]
fn a_hairpin_alone_said_anew_in_a_bar_ends_nowhere() {
    let text = format!("{HEAD}bar 1\nV: c5/4 d5\nbar 2\nV: e5/4 f5\n");
    let mut s = compiled(&text);
    let mut e = s.edit();
    e.apply(Op::ReplaceVoices {
        bar: 1,
        staff: voice(e.score()),
        fmn: "V: \\<:open e5/4 \\!:alone f5\n".to_owned(),
    })
    .unwrap();
    e.commit().unwrap();
    let want = compiled(&format!(
        "{HEAD}bar 1\nV: c5/4 d5\nbar 2\nV: \\<:open e5/4 \\!:alone f5\n"
    ));
    assert_eq!(said::dump(&s), said::dump(&want));
    assert_eq!(s.spans.iter().filter(|sp| sp.end.is_none()).count(), 1);
}

#[test]
fn a_staff_replaced_keeps_what_it_says_again() {
    let text =
        format!("{HEAD}bar 1\nV: c5/4( d5\nV lyrics: la li\nbar 2\nV: e5/4 f5)\nV lyrics: lo lu\n");
    let mut s = compiled(&text);
    let ids: Vec<EventId> = notes_in(&s.parts[0].measures[1].voices[&(1, 1)]);
    let slur = spans(&s, SpanKind::Slur)[0];
    let mut e = s.edit();
    let fmn = "V: e5/4 g5)\nV lyrics: lo la\n".to_owned();
    e.apply(Op::ReplaceVoices {
        bar: 1,
        staff: voice(e.score()),
        fmn,
    })
    .unwrap();
    let now = notes_in(&e.score().parts[0].measures[1].voices[&(1, 1)]);
    assert_eq!(now[0], ids[0]);
    assert_ne!(now[1], ids[1]);
    let sl = e.score().spans.get(slur).expect("the slur stays");
    assert_eq!(sl.end, Some(Anchor::Note(now[1])));
    // (f5 went, and its syllable with it: g5 sings one of its own)
    let lost = e.loses();
    assert!(
        matches!(&lost[..], [Lost::Syllable { bar: 1, verse: 1, text }] if text == "lu"),
        "{lost:?}"
    );
    e.commit().unwrap();
    let want = compiled(&format!(
        "{HEAD}bar 1\nV: c5/4( d5\nV lyrics: la li\nbar 2\nV: e5/4 g5)\nV lyrics: lo la\n"
    ));
    assert_eq!(said::dump(&s), said::dump(&want));
}

#[test]
fn a_lyric_token_ending_in_an_underscore_draws_its_extender() {
    // (`la_`: the extender is drawn over the notes after it that take no token, as the
    // compiler reads it)
    let text = format!(
        "{HEAD}bar 1
V: c5/4 d5
V lyrics: la li
"
    );
    let hand = format!(
        "{HEAD}bar 1
V: c5/4 d5
V lyrics: la_ li
"
    );
    let mut s = compiled(&text);
    let mut e = s.edit();
    let fmn = "V: c5/4 d5
V lyrics: la_ li
"
    .to_owned();
    e.apply(Op::ReplaceVoices {
        bar: 0,
        staff: voice(e.score()),
        fmn,
    })
    .unwrap();
    let sung: Vec<(String, bool)> = e
        .score()
        .notes
        .iter()
        .filter_map(|n| n.lyrics.get(&1))
        .map(|l| (l.text.clone(), l.extend))
        .collect();
    assert_eq!(
        sung,
        vec![("la".to_owned(), true), ("li".to_owned(), false)]
    );
    e.commit().unwrap();
    assert_eq!(said::dump(&s), said::dump(&compiled(&hand)));
}

#[test]
fn a_staff_replaced_ties_out_and_rests() {
    let text = format!(
        "{HEAD}bar 1\nV: c5/4 d5\nbar 2\nV: d5/2\nbar 3\nV: e5/4 \\< f5\nbar 4\nV: g5/2 \\!\n"
    );
    let hand = format!(
        "{HEAD}bar 1\nV: c5/4 d5~\nbar 2\nV: d5/2\nbar 3\nV: e5/4 \\< f5\nbar 4\nV: g5/2 \\!\n"
    );
    oracle(
        &text,
        |e| {
            let fmn = format!("{}: c5/4 d5~\n", e.score().parts[0].id);
            e.apply(Op::ReplaceVoices {
                bar: 0,
                staff: voice(e.score()),
                fmn,
            })
            .unwrap();
        },
        &hand,
        &[0, 1],
    );
    // a `~` with no note of its pitch after it is refused
    let mut s = compiled(&text);
    let fmn = "V: c5/4 e5~\n".to_owned();
    let staff = voice(&s);
    let r = refused_with(&mut s, Op::ReplaceVoices { bar: 0, staff, fmn });
    assert!(matches!(edit_kind(&r), Refused::Tie), "{r}");
    // the bar rested: the hairpin that ended in it is lost
    let mut s = compiled(&text);
    let mut e = s.edit();
    let fmn = String::new();
    e.apply(Op::ReplaceVoices {
        bar: 3,
        staff: voice(e.score()),
        fmn,
    })
    .unwrap();
    assert!(
        matches!(
            e.loses()[..],
            [Lost::Span {
                kind: SpanKind::Hairpin,
                ..
            }]
        ),
        "{:?}",
        e.loses()
    );
    assert_eq!(e.commit().unwrap(), vec![2, 3]);
    let want = compiled(&format!(
        "{HEAD}bar 1\nV: c5/4 d5\nbar 2\nV: d5/2\nbar 3\nV: e5/4 f5\nbar 4\n"
    ));
    assert_eq!(said::dump(&s), said::dump(&want));
}

#[test]
fn chords_tuplets_staves_sizes_and_lines() {
    let text = format!(
        "{PIANO}bar 1\nV: <c5 e5>/4 c5\nP.1: 3:2{{ c4/8 d4 e4 }} r/4\nP.2: \\< c3/4 g3 \\!\nbar 2\nV: d5/4-tr e5\nP.1: c4/4 d4\nP.2: c3/4. d3/8\n"
    );
    let hand = format!(
        "{PIANO}bar 1\nV: c5/4 c5-gliss\nP.1: c4/8 d4 r/4\nP.2: \\< c3/4 g3@1\nbar 2\nV: d5/4-trstart e5-trstop\nP.1: \\8va c4/4-cue d4 \\loco\nP.2: c3/4. \\! d3/8\n"
    );
    oracle(
        &text,
        |e| {
            let s = e.score();
            let (chord, c5) = (note(s, 0, 0), note(s, 0, 1));
            let (d5, e5) = (note(s, 1, 0), note(s, 1, 1));
            e.apply(Op::RemoveNote { ev: chord, note: 1 }).unwrap();
            let (from, to) = (Anchor::Note(c5), Anchor::Note(d5));
            let kind = NewSpan::Glissando;
            e.apply(Op::AddSpan { kind, from, to }).unwrap();
            let (from, to) = (Anchor::Note(d5), Anchor::Note(e5));
            let kind = NewSpan::TrillLine;
            e.apply(Op::AddSpan { kind, from, to }).unwrap();
            let s = e.score();
            let (c4, e4) = (note_of(s, 1, 0, (1, 1), 0), note_of(s, 1, 0, (1, 1), 2));
            e.apply(Op::Untuplet { ev: c4 }).unwrap();
            e.apply(Op::Delete { ev: e4 }).unwrap();
            let s = e.score();
            let (c4, d4) = (note_of(s, 1, 1, (1, 1), 0), note_of(s, 1, 1, (1, 1), 1));
            e.apply(Op::SetSize {
                ev: c4,
                size: Size::Cue,
            })
            .unwrap();
            let (from, to) = (Anchor::Note(c4), Anchor::Note(d4));
            let kind = NewSpan::Ottava(1);
            e.apply(Op::AddSpan { kind, from, to }).unwrap();
            let s = e.score();
            let (g3, c3) = (note_of(s, 1, 0, (2, 1), 1), note_of(s, 1, 1, (2, 1), 0));
            e.apply(Op::OnStaff {
                ev: g3,
                staff: Some(1),
            })
            .unwrap();
            let span = spans(e.score(), SpanKind::Hairpin)[0];
            let to = Anchor::Note(c3);
            e.apply(Op::MoveEnd {
                span,
                which: End::Stop,
                to,
            })
            .unwrap();
        },
        &hand,
        &[0, 1],
    );
    // and refused: a space made small, a hairpin's end before its start
    let mut s = compiled(&format!(
        "{PIANO}bar 1\nV: c5/4 d5\nP.1: s/4 \\< c4 \\!\nP.2: R\n"
    ));
    let sp = note_of(&s, 1, 0, (1, 1), 0);
    let r = refused_with(
        &mut s,
        Op::SetSize {
            ev: sp,
            size: Size::Cue,
        },
    );
    assert!(matches!(edit_kind(&r), Refused::Value), "{r}");
    let span = spans(&s, SpanKind::Hairpin)[0];
    let to = Anchor::Note(sp);
    let r = refused_with(
        &mut s,
        Op::MoveEnd {
            span,
            which: End::Stop,
            to,
        },
    );
    assert!(matches!(edit_kind(&r), Refused::Span), "{r}");
}

#[test]
fn a_syllable_set_ending_in_an_underscore_draws_its_extender() {
    // (`la_` typed as a syllable is `la` with its extender, as a token is read)
    let text = format!("{HEAD}bar 1\nV: c5/4 d5\nV lyrics: lo li\n");
    let hand = format!("{HEAD}bar 1\nV: c5/4 d5\nV lyrics: la_ li\n");
    let mut s = compiled(&text);
    let mut e = s.edit();
    let c = note(e.score(), 0, 0);
    e.apply(Op::SetSyllable {
        ev: c,
        verse: 1,
        text: "la_".into(),
    })
    .unwrap();
    let sung = &e.score().notes[c].lyrics[&1];
    assert_eq!((sung.text.as_str(), sung.extend), ("la", true));
    e.commit().unwrap();
    assert_eq!(said::dump(&s), said::dump(&compiled(&hand)));
}

// -- crash safety: what an operation cannot do it refuses, and what it does reads back --

/// The score of `text` read from the MusicXML the compiler writes for it.
fn read_compiled(text: &str) -> Score {
    read(&musicxml::write(&compiled(text)).unwrap()).unwrap()
}

/// `s` (committed) written and read back says what it says.
fn reads_back(s: &Score) {
    let again = read(&splice::write(s).unwrap()).unwrap();
    assert_eq!(said::dump(&again), said::dump(s), "read back");
}

#[test]
fn a_step_octave_or_pitch_out_of_any_range_is_refused_not_overflowed() {
    let text = format!("{HEAD}bar 1\nV: c4/4 <d4 f4>/4\n");
    let mut s = read_compiled(&text);
    let (a, b) = (note(&s, 0, 0), note(&s, 0, 1));
    for op in [
        Op::Step {
            ev: a,
            note: None,
            by: i32::MAX,
        },
        Op::Step {
            ev: a,
            note: None,
            by: i32::MIN,
        },
        Op::Octave { ev: a, by: i8::MAX },
        Op::Octave { ev: a, by: i8::MIN },
        Op::Alter {
            ev: a,
            note: None,
            by: i8::MAX,
        },
        Op::Alter {
            ev: a,
            note: None,
            by: i8::MIN,
        },
        // (a pitch 256 of a chord of two)
        Op::Step {
            ev: b,
            note: Some(u8::MAX),
            by: 1,
        },
        Op::Tie {
            ev: b,
            note: Some(u8::MAX),
            on: true,
        },
        Op::RemoveNote {
            ev: b,
            note: u8::MAX,
        },
    ] {
        refused_with(&mut s, op);
    }
}

#[test]
fn a_step_in_a_key_no_scale_has_is_refused() {
    let text = format!(
        "{HEAD}bar 1
V: c4/4 d4/4
"
    );
    let mut s = read_compiled(&text);
    let a = note(&s, 0, 0);
    // (as a reader might leave it: the rule's table of keys has none such)
    s.key.0 = 9;
    let r = refused_with(
        &mut s,
        Op::Step {
            ev: a,
            note: None,
            by: 1,
        },
    );
    assert!(r.to_string().contains("no scale"), "{r}");
}

#[test]
fn words_with_a_control_character_are_refused() {
    let text = format!("{HEAD}bar 1\nV: c4/4 d4/4\nV lyrics: la la\n");
    let mut s = read_compiled(&text);
    let a = note(&s, 0, 0);
    for t in ["\u{0}", "a\u{7}b", "x\ny"] {
        refused_with(
            &mut s,
            Op::SetSyllable {
                ev: a,
                verse: 1,
                text: t.into(),
            },
        );
        let dir = DirKind::Words {
            text: t.into(),
            above: true,
            dashes: false,
        };
        refused_with(
            &mut s,
            Op::AddDirection {
                at: Place::Before(a),
                dir,
            },
        );
    }
}

#[test]
fn a_mark_on_a_space_or_one_a_rest_cannot_take_is_refused() {
    let text = format!("{HEAD}bar 1\nV: s/4 r/4\n");
    let mut s = read_compiled(&text);
    let (sp, r) = (note(&s, 0, 0), note(&s, 0, 1));
    let on = |ev, m: &str| Op::Mark {
        ev,
        mark: MarkKind(m.into()),
        on: true,
    };
    refused_with(&mut s, on(sp, "."));
    refused_with(&mut s, on(r, "stopped"));
    // (a fermata a rest takes, and it reads back)
    let mut e = s.edit();
    e.apply(on(r, "fermata")).unwrap();
    e.commit().unwrap();
    reads_back(&s);
}

#[test]
fn a_slur_to_or_from_a_space_is_refused() {
    let text = format!("{HEAD}bar 1\nV: c4/8( d4) s/8 e4/8\n");
    let mut s = read_compiled(&text);
    let (c, sp, e4) = (note(&s, 0, 0), note(&s, 0, 2), note(&s, 0, 3));
    refused_with(
        &mut s,
        Op::AddSpan {
            kind: NewSpan::Slur,
            from: Anchor::Note(sp),
            to: Anchor::Note(e4),
        },
    );
    let slur = spans(&s, SpanKind::Slur)[0];
    refused_with(
        &mut s,
        Op::MoveEnd {
            span: slur,
            which: End::Stop,
            to: Anchor::Note(sp),
        },
    );
    let _ = c;
}

#[test]
fn a_slur_the_texts_pairing_would_pair_otherwise_is_refused() {
    // c to e, and d to f: the text's slurs nest, and would pair c to f and d to e
    let text = format!(
        "{HEAD}bar 1
V: c4/8( d4 e4) f4
"
    );
    let mut s = read_compiled(&text);
    let (d, f) = (note(&s, 0, 1), note(&s, 0, 3));
    refused_with(
        &mut s,
        Op::AddSpan {
            kind: NewSpan::Slur,
            from: Anchor::Note(d),
            to: Anchor::Note(f),
        },
    );
}

#[test]
fn a_tie_made_in_a_chord_is_ordered_as_the_file_reads_it() {
    // c4 tied to the chord after the grace note, f4 to the grace note: the file reads the tie
    // that ends first first
    let text = format!("{PIANO}bar 1\nP.1: <c4 f4~g>/4 g:f4/16 <c4 f4>/4\n");
    let mut s = read_compiled(&text);
    let chord = note_of(&s, 1, 0, (1, 1), 0);
    let mut e = s.edit();
    e.apply(Op::Tie {
        ev: chord,
        note: Some(0),
        on: true,
    })
    .unwrap();
    e.commit().unwrap();
    reads_back(&s);
}

#[test]
fn a_tie_to_a_grace_note_taken_off_is_off_and_one_over_an_ottava_edge_is_refused() {
    let text = format!("{HEAD}bar 1\nV: f4/4~g g:f4/16 f4/4\n");
    let mut s = read_compiled(&text);
    let (a, g, b) = (note(&s, 0, 0), note(&s, 0, 1), note(&s, 0, 2));
    // an ottava line from the grace note: the tie's ends would be written an octave apart
    refused_with(
        &mut s,
        Op::AddSpan {
            kind: NewSpan::Ottava(-1),
            from: Anchor::Note(g),
            to: Anchor::Note(b),
        },
    );
    let mut e = s.edit();
    e.apply(Op::Tie {
        ev: a,
        note: None,
        on: false,
    })
    .unwrap();
    e.commit().unwrap();
    reads_back(&s);
}

#[test]
fn a_score_not_whole_refuses_every_operation() {
    let text = format!("{HEAD}bar 1\nV: c4/4 d4/4\nbar 2\nV: e4/4 f4/4\n");
    let mut s = read_compiled(&text);
    let a = note(&s, 0, 0);
    s.parts[0].measures.pop();
    let mut e = s.edit();
    assert!(e
        .apply(Op::Step {
            ev: a,
            note: None,
            by: 1
        })
        .is_err());
    assert!(e.commit().is_err());
    let mut s = read_compiled(&text);
    s.derived.pop();
    let mut e = s.edit();
    assert!(e
        .apply(Op::Step {
            ev: a,
            note: None,
            by: 1
        })
        .is_err());
}

/// What is said of a mark by its id and of a note by the note (a line of dashes' bracket and
/// name, a chord symbol's fretboard, a line said alone, a slur's end said alone): a staff
/// replaced by its own lines keeps it on the marks and the notes that keep their ids.
#[test]
fn a_staff_replaced_by_its_own_lines_keeps_what_is_said_of_its_marks_and_notes() {
    let text = format!(
        "{PIANO}bar 1\nV: \\chord:G \\frame:6x5:3,2,0,0,0,3 _\"cresc.\"--:open ^\"rit.\"--:solid:down c5/4(:open \\--:up d5\nP.1: \\8va:open c4/2\nP.2: c3/2\nbar 2\nV: _\"x\"-- e5/8):end _\"y\"--2 f5 \\-- g5 \\--2 a5\nP.1: \\loco:end c4/2\nP.2: c3/2 \\--:end\n"
    );
    let side = |s: &Score| {
        format!(
            "{:?}\n{:?}\n{:?}\n{:?}",
            s.brackets, s.fretboards, s.lone_marks, s.lone_notes
        )
    };
    let before = compiled(&text);
    assert!(!before.brackets.is_empty() && !before.fretboards.is_empty());
    assert!(!before.lone_marks.is_empty() && !before.lone_notes.is_empty());
    let mut s = before.clone();
    let mut e = s.edit();
    for b in 0..2 {
        for p in &before.parts {
            for st in 1..=p.staves {
                let fmn = fmn::print_staff(e.score(), b, &p.id, st).unwrap();
                let staff = StaffRef {
                    part: p.id.clone(),
                    staff: st,
                };
                e.apply(Op::ReplaceVoices { bar: b, staff, fmn })
                    .unwrap_or_else(|r| panic!("bar {b}: {r}"));
            }
        }
    }
    e.commit().unwrap();
    assert_eq!(side(&s), side(&before));
    assert_eq!(said::dump(&s), said::dump(&before));
    // (the lines of dashes' names, which the printer may say anew, on marks that are there)
    let ids: Vec<MarkId> = s.dash_names.keys().copied().collect();
    assert!(!ids.is_empty());
    for id in ids {
        assert!(crate::ops::find::find_mark(&s, id).is_some(), "{id:?}");
    }
    // a staff's bar replaced by nothing: what was said of its marks and notes goes with them
    let mut e = s.edit();
    e.apply(Op::ReplaceVoices {
        bar: 0,
        staff: voice(e.score()),
        fmn: String::new(),
    })
    .unwrap();
    let after = e.score();
    let gone: Vec<MarkId> = before.parts[0].measures[0].voices[&(1, 1)]
        .iter()
        .filter_map(|it| match it {
            Item::Dir(d) => Some(d.id),
            Item::Note(_) => None,
        })
        .collect();
    for id in gone {
        assert!(!after.brackets.contains_key(&id) && !after.fretboards.contains_key(&id));
        assert!(!after.lone_marks.contains(&id) && !after.dash_names.contains_key(&id));
    }
    assert!(!after.lone_notes.contains_key(&note(&before, 0, 0)));
}

/// A dynamic's loudness said (`\mf:72`) stays with its mark: a staff replaced by its own lines
/// keeps it, its words set to another dynamic keep it (but where it is now that dynamic's own:
/// derived), the mark taken away takes it.
#[test]
fn a_dynamics_loudness_stays_with_its_mark() {
    let text = format!("{HEAD}bar 1\nV: \\mf:72 c5/8 \\p:106.67 d5 \\loud:30 e5/4\n");
    let before = compiled(&text);
    let loud = |s: &Score| format!("{:?}", s.loudness);
    assert_eq!(before.loudness.len(), 2);
    let mut s = before.clone();
    let mut e = s.edit();
    let fmn = fmn::print_staff(e.score(), 0, "V", 1).unwrap();
    assert!(
        fmn.contains("\\mf:72 c5/8 \\p:106.67 d5 \\loud:30 e5/4"),
        "{fmn}"
    );
    e.apply(Op::ReplaceVoices {
        bar: 0,
        staff: voice(e.score()),
        fmn,
    })
    .unwrap();
    e.commit().unwrap();
    assert_eq!(loud(&s), loud(&before));
    assert_eq!(said::dump(&s), said::dump(&before));
    let ids: Vec<MarkId> = s.loudness.keys().copied().collect();
    // set to `f`, whose own 106.67 is: derived; set to `ff`, 72 stays said
    let mut e = s.edit();
    e.apply(Op::SetWords {
        dir: ids[1],
        text: "f".into(),
    })
    .unwrap();
    e.apply(Op::SetWords {
        dir: ids[0],
        text: "ff".into(),
    })
    .unwrap();
    e.commit().unwrap();
    assert_eq!(s.loudness.keys().copied().collect::<Vec<_>>(), [ids[0]]);
    let printed = fmn::print_staff(&s, 0, "V", 1).unwrap();
    assert!(printed.contains("\\ff:72 c5/8 \\f d5"), "{printed}");
    let mut e = s.edit();
    e.apply(Op::RemoveDirection { dir: ids[0] }).unwrap();
    e.commit().unwrap();
    assert!(s.loudness.is_empty());
}

/// A mark taken away takes what is said of it by its id.
#[test]
fn a_mark_taken_away_takes_what_is_said_of_it() {
    let mut s = compiled(&format!(
        "{HEAD}bar 1\nV: \\chord:G \\frame:6x5:3,2,0,0,0,3 c5/2\n"
    ));
    let id = match &s.parts[0].measures[0].voices[&(1, 1)][0] {
        Item::Dir(d) => d.id,
        Item::Note(_) => panic!("a mark first"),
    };
    assert!(s.fretboards.contains_key(&id));
    let mut e = s.edit();
    e.apply(Op::RemoveDirection { dir: id }).unwrap();
    e.commit().unwrap();
    assert!(s.fretboards.is_empty());
}

/// A slur taken away from a rest not printed that carried only its end leaves time with
/// nothing written (`s`): `.fmn` has no hidden rest that carries nothing.
#[test]
fn a_slur_taken_from_a_hidden_rest_leaves_time_with_nothing_written() {
    let text = format!("{HEAD}bar 1\nV: c5/4( r/4-hidden)\n");
    let mut s = compiled(&text);
    let mut e = s.edit();
    let id = spans(e.score(), SpanKind::Slur)[0];
    e.apply(Op::RemoveSpan { span: id }).unwrap();
    e.commit().unwrap();
    let want = compiled(&format!("{HEAD}bar 1\nV: c5/4 s/4\n"));
    assert_eq!(said::dump(&s), said::dump(&want));
    // so with its last mark taken off
    let mut s = compiled(&format!("{HEAD}bar 1\nV: c5/4 r/4-hidden-fermata\n"));
    let mut e = s.edit();
    let n = note(e.score(), 0, 1);
    e.apply(Op::Mark {
        ev: n,
        mark: MarkKind("fermata".into()),
        on: false,
    })
    .unwrap();
    e.commit().unwrap();
    assert_eq!(said::dump(&s), said::dump(&want));
}

/// A bar replaced by its own printed lines reaches nothing and loses nothing, whatever span ends
/// it says alone (`:open`, `:end`) and with a named line of dashes.
#[test]
fn a_staff_with_span_ends_said_alone_replaced_by_its_own_lines_is_itself() {
    for bars in [
        r#"bar 1
V: c5/4(:open d5 e5):end f5
"#,
        r#"bar 1
V: _"cresc."--:open c5/4 d5 \--:end e5/2
"#,
        r#"bar 1
V: \8va:open c5/2 \loco:end d5/2
"#,
        r#"bar 1
V: c5/2-trstart:open d5/2-trstop:end
"#,
        r#"bar 1
V: c5/2-gliss:open d5/2-gliss:end
"#,
        r#"bar 1
V: c5/2~:open d5/2
bar 2
V: e5/2~:end f5/2
"#,
        r#"bar 1
V: \<:open c5/4 \!:end d5 \< e5 \! f5
"#,
        r#"bar 1
V: _"rit."-- c5/4 _"dim."--2 d5 \-- e5 \--2 f5
"#,
    ] {
        replaced_by_itself(&format!("{HEAD}time 4/4\n{bars}"));
    }
}
