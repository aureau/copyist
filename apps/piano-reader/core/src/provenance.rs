use crate::adapter::Musical;
use crate::dto::{Binding, IssueCode, NoteheadAppearance, SourceMark};
use fm_vector::NoteMark;
use std::collections::{BTreeSet, HashMap};

pub(crate) fn bind(music: &mut Musical, raw: &[NoteMark]) {
    // Only bit-identical positions share a hit target. Proximity is used by the UI
    // to choose among distinct targets, never to supply a missing event identity.
    let mut by_position = HashMap::new();
    let mut groups: Vec<Vec<&NoteMark>> = vec![];
    for mark in raw {
        if mark.page >= music.document.pages.len() || !mark.at.iter().all(|v| v.is_finite()) {
            music.issue(
                IssueCode::UnsupportedLayout,
                "A notehead has invalid page geometry.",
                Some(mark.page),
                None,
                None,
                vec![],
            );
            continue;
        }
        let key = (mark.page, mark.at.map(f64::to_bits));
        let i = *by_position.entry(key).or_insert_with(|| {
            groups.push(vec![]);
            groups.len() - 1
        });
        groups[i].push(mark);
    }
    for group in groups {
        let first = group[0];
        let mut unbound = false;
        let mut ambiguous = false;
        let mut indices = BTreeSet::new();
        for mark in &group {
            ambiguous |= mark.source_ambiguous;
            let mut found = false;
            for key in &mark.sources {
                if let Some(&index) = music.note_by_pitch.get(key) {
                    indices.insert(index);
                    found = true;
                }
            }
            unbound |= !found;
        }
        let doc = &music.document;
        let mut candidates = indices.into_iter().map(|i| &doc.notes[i]);
        let primary = candidates.next();
        let mut ids = vec![];
        if let Some(note) = primary {
            ids.push(note.id.clone());
            for other in candidates {
                // A shared unison is exact only when the PDF sources lead to the
                // same written position, staff, and pitch in the same part.
                ambiguous |= note.measure_id != other.measure_id
                    || note.onset_q != other.onset_q
                    || note.part_id != other.part_id
                    || note.drawn_staff_id != other.drawn_staff_id
                    || note.written_pitch != other.written_pitch;
                ids.push(other.id.clone());
            }
        }
        let measure_id = primary.map(|n| n.measure_id.clone()).or_else(|| {
            doc.regions
                .iter()
                .find(|r| {
                    r.issue_id.is_none()
                        && r.page_index == first.page
                        && r.bounds_pt[0] <= first.at[0]
                        && r.bounds_pt[2] >= first.at[0]
                        && music
                            .measure_by_label
                            .get(&first.bar)
                            .is_some_and(|&i| r.measure_id.as_ref() == Some(&doc.measures[i].id))
                })
                .and_then(|r| r.measure_id.clone())
        });
        let id = format!("{}/mark/{}", doc.document_id, doc.marks.len());
        let binding = if ids.is_empty() {
            Binding::Unmatched
        } else if ambiguous || unbound {
            Binding::Ambiguous
        } else {
            Binding::Exact
        };
        let (note_ids, candidate_note_ids) = if binding == Binding::Exact {
            (ids, vec![])
        } else {
            (vec![], ids)
        };
        if binding != Binding::Exact {
            let (code, text) = if binding == Binding::Ambiguous {
                (
                    IssueCode::AmbiguousSourceLink,
                    "This printed notehead has conflicting source associations.",
                )
            } else {
                (
                    IssueCode::UnmatchedSourceLink,
                    "This printed notehead has no surviving association in the reading.",
                )
            };
            let staff = music.staff_by_name.get(&first.staff).cloned();
            music.issue(
                code,
                text,
                Some(first.page),
                measure_id.clone(),
                staff,
                vec![id.clone()],
            );
        }
        music.document.marks.push(SourceMark {
            id,
            page_index: first.page,
            measure_id,
            at_pt: first.at,
            head: first
                .head
                .filter(|head| group.iter().all(|mark| mark.head == Some(*head)))
                .map(|head| NoteheadAppearance {
                    width_pt: head.width,
                    height_pt: head.height,
                    hollow: head.hollow,
                }),
            binding,
            note_ids,
            candidate_note_ids,
        });
    }
}
