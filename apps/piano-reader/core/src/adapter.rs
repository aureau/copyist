use crate::dto::*;
use crate::{ImportError, ADAPTER_VERSION, COPYIST_REVISION, SCHEMA_VERSION};
use fm_score::{model::Score, sound};
use std::collections::{HashMap, HashSet};

pub(crate) type Pitch = (usize, usize);

pub(crate) struct Musical {
    pub document: ScoreDocument,
    pub note_by_pitch: HashMap<Pitch, usize>,
    pub measure_by_label: HashMap<String, usize>,
    pub staff_by_name: HashMap<String, Id>,
}

impl Musical {
    pub fn issue(
        &mut self,
        code: IssueCode,
        message: impl Into<String>,
        page_index: Option<usize>,
        measure_id: Option<Id>,
        staff_id: Option<Id>,
        mark_ids: Vec<Id>,
    ) -> Id {
        let doc = &mut self.document;
        let id = format!("{}/issue/{}", doc.document_id, doc.issues.len());
        doc.issues.push(ImportIssue {
            id: id.clone(),
            code,
            message: message.into(),
            page_index: page_index.filter(|p| *p < doc.pages.len()),
            measure_id,
            staff_id,
            mark_ids,
        });
        id
    }
}

pub(crate) fn normalize(
    review: fm_vector::Review,
    key: &str,
    pdf_sha: &str,
    file_name: &str,
) -> Result<ScoreDocument, ImportError> {
    let (score, warnings) = fm_score::fmn::parse(&review.reading.fmn)
        .map_err(|err| ImportError::new("score-refused", err.to_string()))?;
    let pages = review
        .pages
        .iter()
        .enumerate()
        .map(|(index, &[width_pt, height_pt])| PageInfo {
            index,
            width_pt,
            height_pt,
        })
        .collect();
    let mut music = musical(&score, key, pdf_sha, file_name, pages);
    for notice in review.reading.notices.iter().chain(&warnings) {
        music.issue(IssueCode::ReaderNotice, notice, None, None, None, vec![]);
    }
    for place in &review.bars {
        let measure_id = music
            .measure_by_label
            .get(&place.bar)
            .map(|&i| music.document.measures[i].id.clone());
        music.document.regions.push(PageRegion {
            page_index: place.page,
            bounds_pt: place.frame,
            measure_id,
            staff_id: None,
            issue_id: None,
        });
    }
    for unread in &review.reading.unread {
        let label = unread.bar.to_string();
        let measure_id = music
            .measure_by_label
            .get(&label)
            .map(|&i| music.document.measures[i].id.clone());
        let staff_id = music.staff_by_name.get(&unread.staff).cloned();
        let bar = review.bars.iter().find(|b| b.bar == label);
        let page = unread
            .place
            .as_ref()
            .and_then(|p| p.page.checked_sub(1))
            .or_else(|| bar.map(|b| b.page));
        let id = music.issue(
            IssueCode::UnreadBar,
            &unread.why,
            page,
            measure_id.clone(),
            staff_id.clone(),
            vec![],
        );
        let region = unread
            .place
            .as_ref()
            .map(|p| [p.x0, p.y0, p.x1, p.y1])
            .or_else(|| bar.map(|b| b.frame));
        if let (Some(page_index), Some(bounds_pt)) = (page, region) {
            music.document.regions.push(PageRegion {
                page_index,
                bounds_pt,
                measure_id,
                staff_id,
                issue_id: Some(id),
            });
        }
    }
    for q in &review.questions {
        if review
            .reading
            .unread
            .iter()
            .any(|u| q.bars.contains(&u.bar.to_string()) && q.staves.contains(&u.staff))
        {
            continue;
        }
        let measure = music
            .measure_by_label
            .get(&q.bar)
            .map(|&i| music.document.measures[i].id.clone());
        let staff = q
            .staves
            .first()
            .and_then(|s| music.staff_by_name.get(s))
            .cloned();
        let id = music.issue(
            IssueCode::ReaderNotice,
            format!("{} {}", q.ask, q.why),
            Some(q.page),
            measure.clone(),
            staff.clone(),
            vec![],
        );
        for &bounds_pt in &q.spot {
            music.document.regions.push(PageRegion {
                page_index: q.page,
                bounds_pt,
                measure_id: measure.clone(),
                staff_id: staff.clone(),
                issue_id: Some(id.clone()),
            });
        }
    }
    crate::provenance::bind(&mut music, &review.marks);
    let mut issue_ids: HashMap<Id, Vec<Id>> = HashMap::new();
    for issue in &music.document.issues {
        if let Some(id) = &issue.measure_id {
            issue_ids
                .entry(id.clone())
                .or_default()
                .push(issue.id.clone());
        }
    }
    for measure in &mut music.document.measures {
        measure.issue_ids = issue_ids.remove(&measure.id).unwrap_or_default();
    }
    Ok(music.document)
}

pub(crate) fn musical(
    score: &Score,
    key: &str,
    pdf_sha: &str,
    file_name: &str,
    pages: Vec<PageInfo>,
) -> Musical {
    let id = |suffix: &str| format!("{key}/{suffix}");
    let mut staff_by_name = HashMap::new();
    let parts: Vec<_> = score
        .parts
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let part_id = id(&format!("part/{i}"));
            let staff_ids = (1..=p.staves.max(1))
                .map(|s| {
                    let staff_id = format!("{part_id}/staff/{s}");
                    staff_by_name.insert(format!("{}.{s}", p.id), staff_id.clone());
                    if s == 1 {
                        staff_by_name.insert(p.id.clone(), staff_id.clone());
                    }
                    staff_id
                })
                .collect();
            PartInfo {
                id: part_id,
                name: p.name.clone(),
                staff_ids,
                piano_candidate: !p.drums
                    && ((p.staves > 1 && (1..=8).contains(&p.program))
                        || p.name.to_lowercase().contains("piano")),
            }
        })
        .collect();
    let mut absolute = Time::default();
    let mut local_meter = false;
    let mut measure_by_label = HashMap::new();
    let measures: Vec<_> = score
        .bars
        .iter()
        .enumerate()
        .map(|(index, frame)| {
            local_meter |= sound::local_times(score, index);
            let length_q = Time::from(sound::bar_length(score, index));
            let label = frame.number.to_string();
            measure_by_label.insert(label.clone(), index);
            let measure = MeasureInfo {
                id: id(&format!("measure/{index}")),
                index,
                label,
                start_q: absolute.clone(),
                length_q,
                issue_ids: vec![],
            };
            absolute = &absolute + &measure.length_q;
            measure
        })
        .collect();
    let heard = sound::heard(score);
    let mut note_by_pitch = HashMap::new();
    let ids: Vec<_> = heard
        .iter()
        .enumerate()
        .map(|(i, h)| {
            note_by_pitch.insert((h.note, h.pitch), i);
            id(&format!("note/{}/{}", h.note, h.pitch))
        })
        .collect();
    let ties = sound::tie_successors(score);
    let mut diagnostics = Vec::new();
    let mut reported_grace = HashSet::new();
    let staff_id = |part: usize, staff: u8| format!("{}/staff/{staff}", parts[part].id);
    let notes = heard
        .iter()
        .zip(&ids)
        .map(|(h, id)| {
            let measure_id = measures[h.bar].id.clone();
            let drawn_staff_id = staff_id(h.part, h.staff);
            let written_pitch = format!(
                "{}{}{}",
                h.written.step.to_ascii_uppercase(),
                if h.written.alter < 0 {
                    "♭".repeat(h.written.alter.unsigned_abs().into())
                } else {
                    "♯".repeat(h.written.alter as usize)
                },
                h.written.octave
            );
            let midi = u8::try_from(h.midi).ok().filter(|&m| m <= 127);
            if !h.unpitched {
                let diagnostic = match midi {
                    None => Some((
                        IssueCode::InvalidPitch,
                        format!("{written_pitch} has invalid sounding MIDI {}.", h.midi),
                    )),
                    Some(m) if !(21..=108).contains(&m) => Some((
                        IssueCode::OutOfPianoRange,
                        format!("{written_pitch} sounds at MIDI {m}, outside the 88-key piano."),
                    )),
                    _ => None,
                };
                if let Some((code, message)) = diagnostic {
                    diagnostics.push((code, message, measure_id.clone(), drawn_staff_id.clone()));
                }
            }
            if h.grace.is_some() && reported_grace.insert(h.bar) {
                diagnostics.push((
                    IssueCode::GraceTimingDeferred,
                    "Grace notes can be inspected. Their performed timing is deferred.".into(),
                    measure_id.clone(),
                    drawn_staff_id.clone(),
                ));
            }
            let pitch = (h.note, h.pitch);
            ScoreNote {
                id: id.clone(),
                measure_id,
                part_id: parts[h.part].id.clone(),
                voice_staff_id: staff_id(h.part, h.voice.0),
                voice_index: h.voice.1,
                drawn_staff_id,
                written_pitch,
                sounding_midi: midi.filter(|_| !h.unpitched),
                onset_q: h.onset.into(),
                duration_q: h.len.into(),
                tie_head_id: note_by_pitch
                    .get(&h.head)
                    .map_or_else(|| id.clone(), |&i| ids[i].clone()),
                tie_next_id: ties
                    .get(&pitch)
                    .and_then(|p| note_by_pitch.get(p))
                    .map(|&i| ids[i].clone()),
                tied_into: h.tied_into.is_some(),
                grace: h.grace.is_some(),
                silent: h.silent,
                unpitched: h.unpitched,
            }
        })
        .collect();
    let context_available = !local_meter && !parts.is_empty() && !measures.is_empty();
    let document = ScoreDocument {
        schema_version: SCHEMA_VERSION,
        document_id: key.into(),
        pdf_sha256: pdf_sha.into(),
        source_file_name: file_name.into(),
        copyist_revision: COPYIST_REVISION.into(),
        adapter_version: ADAPTER_VERSION.into(),
        pages,
        parts,
        measures,
        notes,
        marks: vec![],
        spans: vec![],
        steps: vec![],
        issues: vec![],
        regions: vec![],
        context_available,
    };
    let mut music = Musical {
        document,
        note_by_pitch,
        measure_by_label,
        staff_by_name,
    };
    for (code, message, measure, staff) in diagnostics {
        music.issue(code, message, None, Some(measure), Some(staff), vec![]);
    }
    if local_meter {
        music.issue(IssueCode::UnsupportedLocalMeter,
            "Simultaneous local meters prevent reliable shared positions. The PDF remains available.",
            None, None, None, vec![]);
    }
    if context_available {
        crate::timeline::build(&mut music, &heard, &ties);
    }
    music
}
