use crate::adapter::{Musical, Pitch};
use crate::dto::{IssueCode, PracticeStep, Time, WrittenSoundSpan};
use fm_score::sound::Heard;
use std::collections::{BTreeMap, HashMap, HashSet};

pub(crate) fn build(music: &mut Musical, heard: &[Heard], ties: &HashMap<Pitch, Pitch>) {
    let doc = &mut music.document;
    let starts: Vec<_> = heard
        .iter()
        .zip(&doc.notes)
        .map(|(h, n)| &doc.measures[h.bar].start_q + &n.onset_q)
        .collect();
    let ends: Vec<_> = doc
        .notes
        .iter()
        .zip(&starts)
        .map(|(note, start)| start + &note.duration_q)
        .collect();
    let mut invalid = vec![];
    let mut covered = HashSet::new();
    let mut attacks = Vec::new();

    for (head, h) in heard
        .iter()
        .enumerate()
        .filter(|(_, h)| h.head == (h.note, h.pitch))
    {
        let root = &doc.notes[head];
        let mut cursor = Some((h.note, h.pitch));
        let mut previous = None;
        let mut first = None;
        let mut end = None;
        let mut midi = None;
        let mut members = Vec::new();
        let mut consistent = true;
        while let Some(key) = cursor {
            let Some(&i) = music.note_by_pitch.get(&key) else {
                consistent = false;
                break;
            };
            if !covered.insert(i) || heard[i].head != h.head || heard[i].part != h.part {
                consistent = false;
                break;
            }
            cursor = ties.get(&key).copied();
            let note = &doc.notes[i];
            if note.grace {
                continue;
            }
            let Some(pitch) = note
                .sounding_midi
                .filter(|_| !note.grace && !note.silent && !note.unpitched && starts[i] < ends[i])
            else {
                consistent &= i == head && cursor.is_none();
                continue;
            };
            if previous.is_some_and(|before: usize| starts[before] >= starts[i])
                || midi.is_some_and(|prior| prior != pitch)
            {
                consistent = false;
            }
            previous = Some(i);
            first.get_or_insert(i);
            end = Some(end.map_or_else(|| ends[i].clone(), |q: Time| q.max(ends[i].clone())));
            midi = Some(pitch);
            members.push(note.id.clone());
        }
        if !consistent {
            invalid.push((root.measure_id.clone(), root.drawn_staff_id.clone()));
            continue;
        }
        if let (Some(first), Some(end_q), Some(sounding_midi)) = (first, end, midi) {
            let note = &doc.notes[first];
            let id = format!("{}/span/{}", doc.document_id, doc.spans.len());
            attacks.push((first, id.clone()));
            doc.spans.push(WrittenSoundSpan {
                id,
                part_id: note.part_id.clone(),
                head_note_id: note.id.clone(),
                note_ids: members,
                sounding_midi,
                start_q: starts[first].clone(),
                end_q,
            });
        }
    }
    for (_, n) in doc
        .notes
        .iter()
        .enumerate()
        .filter(|(i, _)| !covered.contains(i))
    {
        invalid.push((n.measure_id.clone(), n.drawn_staff_id.clone()));
    }
    let mut positions = BTreeMap::new();
    for part in &doc.parts {
        for measure in &doc.measures {
            positions
                .entry((part.id.clone(), measure.start_q.clone()))
                .or_insert(PracticeStep {
                    id: String::new(),
                    part_id: part.id.clone(),
                    measure_id: measure.id.clone(),
                    offset_q: Time::default(),
                    absolute_q: measure.start_q.clone(),
                    onset_note_ids: vec![],
                    attack_span_ids: vec![],
                });
        }
    }
    for (i, span) in attacks {
        let n = &doc.notes[i];
        let step = positions
            .entry((n.part_id.clone(), starts[i].clone()))
            .or_insert_with(|| PracticeStep {
                id: String::new(),
                part_id: n.part_id.clone(),
                measure_id: n.measure_id.clone(),
                offset_q: n.onset_q.clone(),
                absolute_q: starts[i].clone(),
                onset_note_ids: vec![],
                attack_span_ids: vec![],
            });
        step.attack_span_ids.push(span);
    }
    for (i, n) in doc.notes.iter().enumerate() {
        if let Some(step) = positions.get_mut(&(n.part_id.clone(), starts[i].clone())) {
            step.onset_note_ids.push(n.id.clone());
        }
    }
    doc.steps = positions
        .into_values()
        .enumerate()
        .map(|(index, mut step)| {
            step.id = format!("{}/step/{index}", doc.document_id);
            step
        })
        .collect();
    for (measure, staff) in invalid {
        music.issue(
            IssueCode::ReaderNotice,
            "An inconsistent tie could not be shown as a held key.",
            None,
            Some(measure),
            Some(staff),
            vec![],
        );
    }
}
