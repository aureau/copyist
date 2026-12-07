use super::adapter::{musical, normalize};
use super::dto::{Binding, IssueCode, ScoreDocument, Time};
use super::*;
use fm_score::Q;

const SMALL: &[u8] = include_bytes!("../../../../crates/fm-vector/tests/fixtures/small.pdf");
const STUDY: &[u8] = include_bytes!("../../fixtures/voice-study.pdf");
const UNREAD: &[u8] = include_bytes!("../../fixtures/uncertain-study.pdf");
const PARTS: &[u8] = include_bytes!("../../fixtures/part-study.pdf");
const HEAD: &str = "part P \"Piano\" piano\nkey 0 major\ntime 4/4\n";

fn q(n: i64, d: i64) -> Time {
    Q::new(n, d).into()
}

fn fmn(text: &str) -> ScoreDocument {
    let (score, _) = fm_score::fmn::parse(text).unwrap();
    musical(&score, "test", "", "test.fmn", vec![]).document
}

fn active(doc: &ScoreDocument, part: usize, time: Time) -> Vec<u8> {
    let mut pitches: Vec<_> = doc
        .spans
        .iter()
        .filter(|s| s.part_id == doc.parts[part].id && s.start_q <= time && time < s.end_q)
        .map(|s| s.sounding_midi)
        .collect();
    pitches.sort_unstable();
    pitches
}

#[test]
fn repository_pdf_preserves_all_printed_heads_and_held_bass() {
    let (doc, _) = import_pdf(SMALL, "small.pdf", None).unwrap();
    assert_eq!(
        (
            doc.pages.len(),
            doc.measures.len(),
            doc.marks.len(),
            doc.issues.len()
        ),
        (1, 5, 23, 0)
    );
    assert!(doc
        .marks
        .iter()
        .all(|m| m.binding == Binding::Exact && m.note_ids.len() == 1));
    let heads: Vec<_> = doc.marks.iter().map(|mark| mark.head.unwrap()).collect();
    assert!(heads.iter().any(|head| head.hollow));
    assert!(heads.iter().any(|head| !head.hollow));
    assert!(heads
        .iter()
        .all(|head| head.width_pt > 0.0 && head.height_pt > 0.0));
    let reference = fmn(include_str!(
        "../../../../crates/fm-vector/tests/fixtures/small.fmn"
    ));
    assert_eq!(reference.notes.len(), 23);
    for mark in &doc.marks {
        let n = doc.notes.iter().find(|n| n.id == mark.note_ids[0]).unwrap();
        let bar = doc
            .measures
            .iter()
            .position(|m| m.id == n.measure_id)
            .unwrap();
        let staff = doc.parts[0]
            .staff_ids
            .iter()
            .position(|s| s == &n.drawn_staff_id)
            .unwrap();
        assert!(
            reference
                .notes
                .iter()
                .any(|r| r.measure_id == reference.measures[bar].id
                    && r.drawn_staff_id == reference.parts[0].staff_ids[staff]
                    && r.written_pitch == n.written_pitch
                    && r.duration_q == n.duration_q
                    && r.onset_q == n.onset_q
                    && r.voice_index == n.voice_index),
            "{n:?}"
        );
    }
    for (index, midi) in [67, 69, 71, 72].into_iter().enumerate() {
        assert_eq!(doc.steps[index].absolute_q, q(index as i64, 1));
        let linked = doc
            .notes
            .iter()
            .find(|n| doc.marks[index].note_ids.contains(&n.id))
            .unwrap();
        assert_eq!(linked.onset_q, q(index as i64, 1));
        assert_eq!(active(&doc, 0, linked.onset_q.clone()), [43, midi]);
    }
}

#[test]
fn repeated_pitches_across_two_voices_keep_slots_and_rational_ties() {
    let (doc, _) = import_pdf(STUDY, "voice-study.pdf", None).unwrap();
    assert_eq!(doc.marks.len(), 20);
    assert!(doc
        .marks
        .iter()
        .all(|m| m.binding == Binding::Exact && m.note_ids.len() == 1));
    let links: std::collections::HashSet<_> = doc.marks.iter().flat_map(|m| &m.note_ids).collect();
    assert_eq!(links.len(), 20);
    for (pitch, voice, expected) in [("C5", 1, vec![0, 1, 3]), ("C4", 2, vec![0, 2])] {
        let matches = doc.marks.iter().filter_map(|m| {
            let note = doc.notes.iter().find(|n| n.id == m.note_ids[0]).unwrap();
            (note.written_pitch == pitch && note.measure_id == doc.measures[0].id)
                .then_some((m, note))
        });
        let mut matches: Vec<_> = matches.collect();
        matches.sort_by(|a, b| a.0.at_pt[0].total_cmp(&b.0.at_pt[0]));
        assert_eq!(matches.len(), expected.len());
        for ((_, n), onset) in matches.into_iter().zip(expected) {
            assert_eq!((n.voice_index, &n.onset_q), (voice, &q(onset, 1)));
        }
    }
    assert_eq!(active(&doc, 0, q(4, 1)), [48, 60, 76, 79]);
    assert_eq!(active(&doc, 0, q(8, 1)), [48, 60, 76]);
    let tied = doc.notes.iter().find(|n| n.tied_into).unwrap();
    assert!(doc.marks.iter().any(|m| m.note_ids.contains(&tied.id)));
    assert_eq!(
        doc.spans
            .iter()
            .filter(|s| s.note_ids.contains(&tied.id))
            .count(),
        1
    );
    assert!(doc.steps.iter().any(|s| s.absolute_q == q(31, 3)));
}

#[test]
fn a_conflicting_printed_position_leaves_diagnostic_candidates_only() {
    let mut review = fm_vector::read_pdf_review(SMALL).unwrap();
    let mut displaced = review.marks[1].clone();
    displaced.at = review.marks[0].at;
    review.marks.push(displaced);
    let doc = normalize(review, "conflict", "", "conflicting-mark").unwrap();
    let mark = &doc.marks[0];
    assert_eq!(mark.binding, Binding::Ambiguous);
    assert!(mark.note_ids.is_empty());
    assert_eq!(mark.candidate_note_ids.len(), 2);
    assert_eq!(
        doc.marks
            .iter()
            .filter(|m| m.binding == Binding::Exact)
            .count(),
        22
    );
    assert!(doc
        .issues
        .iter()
        .any(|i| i.code == IssueCode::AmbiguousSourceLink));
}

#[test]
fn balances_overlaps_and_half_open_intervals_with_enharmonics_and_bounds() {
    let doc = fmn(&format!(
        "{HEAD}bar 1\nP.1: <c4 e4 g4>/4 fs4/4 gf4/4 b8/4\nP.1/2: c4/2 s/2\nbar 2\nP.1: R\n"
    ));
    assert_eq!(active(&doc, 0, q(0, 1)), [60, 60, 64, 67]);
    assert_eq!(active(&doc, 0, q(1, 1)), [60, 66]);
    assert_eq!(active(&doc, 0, q(2, 1)), [66]);
    assert_eq!(active(&doc, 0, q(3, 1)), [119]);
    assert!(active(&doc, 0, q(4, 1)).is_empty());
    assert!(doc.steps.iter().any(|s| s.measure_id == doc.measures[1].id));
    let fs: Vec<_> = doc
        .notes
        .iter()
        .filter(|n| n.sounding_midi == Some(66))
        .map(|n| &*n.written_pitch)
        .collect();
    assert_eq!(fs, ["F♯4", "G♭4"]);
    assert!(doc
        .issues
        .iter()
        .any(|i| i.code == IssueCode::OutOfPianoRange));
}

#[test]
fn exact_steps_group_tuplets_and_use_actual_pickup_length() {
    let doc = fmn(&format!("{HEAD}bar 0 pickup\nP.1: c4/8\nbar 1\nP.1: 3:2{{ c4/8 d4/8 e4/8 }} f4/4. r/4.\nP.1/2: r/4 3:2{{ c3/8 d3/8 e3/8 }} r/2\n"));
    assert_eq!(doc.measures[1].start_q, q(1, 2));
    let steps: Vec<_> = doc.steps.iter().map(|s| &s.absolute_q).collect();
    assert_eq!(
        steps,
        [
            q(0, 1),
            q(1, 2),
            q(5, 6),
            q(7, 6),
            q(3, 2),
            q(11, 6),
            q(13, 6)
        ]
        .iter()
        .collect::<Vec<_>>()
    );
    assert_eq!(active(&doc, 0, q(3, 2)), [48, 65]);
}

#[test]
fn grace_head_remains_inspectable_while_the_ordinary_segment_sustains() {
    let doc = fmn(&format!(
        "{HEAD}bar 1\nP.1: g:c5/8~ c5/4 d5/4-cue:silent e5/2\n"
    ));
    let grace = doc.notes.iter().find(|n| n.grace).unwrap();
    let ordinary = doc.notes.iter().find(|n| n.tied_into).unwrap();
    let cue = doc.notes.iter().find(|n| n.silent).unwrap();
    assert_eq!(
        (grace.sounding_midi, cue.sounding_midi),
        (Some(72), Some(74))
    );
    assert_eq!(ordinary.tie_head_id, grace.id);
    assert_eq!(grace.tie_next_id.as_ref(), Some(&ordinary.id));
    assert_eq!(doc.spans[0].head_note_id, ordinary.id);
    assert_eq!(doc.spans[0].end_q, q(1, 1));
    assert_eq!(doc.steps[0].attack_span_ids, [doc.spans[0].id.clone()]);
    assert!(active(&doc, 0, q(1, 1)).is_empty());
}

#[test]
fn transposition_applies_once_and_percussion_is_never_held() {
    let doc = fmn("part C \"Clarinet\" in=bf3\npart P \"Piano\" piano\npart D \"Drums\" drums\nkey 0 major\ntime 2/4\nclef C treble\nclef P treble\ndrum D f4 36 \"Bass Drum\"\nbar 1\nC: d5/2\nP: \\8va c5/4 \\loco c5/4\nD: f4/2\n");
    assert_eq!(active(&doc, 0, q(0, 1)), [72]);
    assert_eq!(active(&doc, 1, q(0, 1)), [84]);
    assert_eq!(active(&doc, 1, q(1, 1)), [72]);
    assert!(active(&doc, 2, q(0, 1)).is_empty());
    assert!(doc
        .notes
        .iter()
        .any(|n| n.unpitched && n.sounding_midi.is_none()));
}

#[test]
fn simultaneous_local_meters_disable_context_only() {
    let doc = fmn("part P \"Piano\" piano\npart V \"Voice\" voice\ntime 4/4\ntime V 2/4\nbar 1\nP.1: c5/1\nV: c4/2\n");
    assert!(!doc.context_available);
    assert!(!doc.notes.is_empty());
    assert!(doc.steps.is_empty() && doc.spans.is_empty());
    assert!(doc
        .issues
        .iter()
        .any(|i| i.code == IssueCode::UnsupportedLocalMeter));
}

#[test]
fn cache_uses_exact_bytes_versions_and_valid_dto() {
    let temp = tempfile::tempdir().unwrap();
    let dir = Some(temp.path());
    let (original, hit) = import_pdf(SMALL, "small.pdf", dir).unwrap();
    assert!(!hit);
    let (alias, hit) = import_pdf(SMALL, "alias.pdf", dir).unwrap();
    assert!(hit);
    assert_eq!(alias.source_file_name, "alias.pdf");
    assert_eq!(original.marks[0].id, alias.marks[0].id);
    let cache_path = temp.path().join(format!("{}.json", original.document_id));
    let mut broken = original.clone();
    broken.marks[0].note_ids[0] = "missing-note".into();
    std::fs::write(&cache_path, serde_json::to_vec(&broken).unwrap()).unwrap();
    assert!(!import_pdf(SMALL, "small.pdf", dir).unwrap().1);
    broken.schema_version += 1;
    std::fs::write(&cache_path, serde_json::to_vec(&broken).unwrap()).unwrap();
    assert!(!import_pdf(SMALL, "small.pdf", dir).unwrap().1);
    let changed_file = [SMALL, b"\n"].concat();
    let (updated, hit) = import_pdf(&changed_file, "small.pdf", dir).unwrap();
    assert!(!hit);
    assert_ne!(original.document_id, updated.document_id);
    assert_ne!(
        cache_key(
            &original.pdf_sha256,
            "new",
            ADAPTER_VERSION,
            SCHEMA_VERSION,
            OPTIONS
        ),
        original.document_id
    );
    assert_ne!(
        cache_key(
            &original.pdf_sha256,
            COPYIST_REVISION,
            ADAPTER_VERSION,
            SCHEMA_VERSION,
            "new"
        ),
        original.document_id
    );
}

#[test]
fn non_pdf_input_is_a_recoverable_refusal() {
    assert_eq!(
        import_pdf(b"bad PDF", "bad.pdf", None).unwrap_err().code,
        "pdf-refused"
    );
    assert!(import_pdf(SMALL, "small.pdf", None).is_ok());
    assert!(serde_json::from_str::<Time>(r#"{"n":"2","d":"2"}"#).is_err());
    assert!(serde_json::from_str::<Time>(r#"{"n":"1","d":"0"}"#).is_err());
}

#[test]
fn unread_staff_remains_reachable_with_a_region_and_readable_bass() {
    let (doc, _) = import_pdf(UNREAD, "uncertain-study.pdf", None).unwrap();
    let issue = doc
        .issues
        .iter()
        .find(|i| i.code == IssueCode::UnreadBar)
        .unwrap();
    assert_eq!(issue.measure_id.as_ref(), Some(&doc.measures[1].id));
    assert!(doc
        .regions
        .iter()
        .any(|r| r.issue_id.as_ref() == Some(&issue.id)));
    assert_eq!(
        doc.marks
            .iter()
            .filter(|m| m.binding == Binding::Exact)
            .count(),
        15
    );
    assert_eq!(active(&doc, 0, q(4, 1)), [53]);
}

#[test]
fn a_two_part_pdf_keeps_separate_context_and_selects_piano_as_candidate() {
    let (doc, _) = import_pdf(PARTS, "part-study.pdf", None).unwrap();
    assert_eq!(doc.parts.len(), 2);
    assert!(!doc.parts[0].piano_candidate);
    assert!(doc.parts[1].piano_candidate);
    assert_eq!(active(&doc, 0, q(0, 1)), [84]);
    assert_eq!(active(&doc, 1, q(0, 1)), [48, 72]);
    assert_eq!(
        doc.marks
            .iter()
            .filter(|m| m.binding == Binding::Exact)
            .count(),
        12
    );
}
