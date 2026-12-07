use crate::dto::{Binding, ScoreDocument, Time};
use crate::{ADAPTER_VERSION, COPYIST_REVISION, SCHEMA_VERSION};
use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{BufReader, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

const MAX_ENTRY_BYTES: u64 = 64 * 1024 * 1024;
const MAX_CACHE_BYTES: u64 = 128 * 1024 * 1024;
const MAX_ENTRIES: usize = 16;

pub(crate) fn load(dir: &Path, key: &str, sha: &str) -> Option<ScoreDocument> {
    let path = entry(dir, key);
    let file = File::open(&path).ok()?;
    (file.metadata().ok()?.len() <= MAX_ENTRY_BYTES)
        .then(|| serde_json::from_reader::<_, ScoreDocument>(BufReader::new(file)).ok())
        .flatten()
        .filter(|doc| valid(doc, key, sha))
}

pub(crate) fn save(dir: &Path, key: &str, document: &ScoreDocument) {
    let persist = || -> Result<(), Box<dyn std::error::Error>> {
        fs::create_dir_all(dir)?;
        let mut temp = tempfile::NamedTempFile::new_in(dir)?;
        let mut writer = BufWriter::new(temp.as_file_mut());
        serde_json::to_writer(&mut writer, document)?;
        writer.flush()?;
        drop(writer);
        if temp.as_file().metadata()?.len() <= MAX_ENTRY_BYTES {
            temp.as_file().sync_all()?;
            temp.persist(entry(dir, key))?;
        }
        Ok(())
    };
    let _ = persist();
    prune(dir);
}

fn entry(dir: &Path, key: &str) -> PathBuf {
    dir.join(format!("{key}.json"))
}

fn prune(dir: &Path) {
    let Ok(files) = fs::read_dir(dir) else { return };
    let mut entries: Vec<_> = files
        .flatten()
        .filter_map(|file| {
            let path = file.path();
            let key = path.file_stem()?.to_str()?;
            if path.extension()?.to_str()? != "json"
                || key.len() != 64
                || !key.bytes().all(|b| b.is_ascii_hexdigit())
                || !file.file_type().ok()?.is_file()
            {
                return None;
            }
            let meta = file.metadata().ok()?;
            Some((
                meta.modified().unwrap_or(SystemTime::UNIX_EPOCH),
                meta.len(),
                path,
            ))
        })
        .collect();
    entries.sort_unstable_by(|a, b| b.cmp(a));
    let mut bytes = 0u64;
    for (index, (_, len, path)) in entries.into_iter().enumerate() {
        bytes = bytes.saturating_add(len);
        if index >= MAX_ENTRIES || bytes > MAX_CACHE_BYTES {
            let _ = fs::remove_file(path);
        }
    }
}

pub(crate) fn valid(doc: &ScoreDocument, key: &str, sha: &str) -> bool {
    if doc.schema_version != SCHEMA_VERSION
        || doc.document_id != key
        || doc.pdf_sha256 != sha
        || doc.copyist_revision != COPYIST_REVISION
        || doc.adapter_version != ADAPTER_VERSION
        || doc.pages.is_empty()
        || sha.len() != 64
        || !sha.bytes().all(|v| v.is_ascii_hexdigit())
        || (!doc.context_available && (!doc.steps.is_empty() || !doc.spans.is_empty()))
    {
        return false;
    }
    let ns = format!("{key}/");
    let mut ids = HashSet::new();
    let mut record = |id: &'_ String| id.starts_with(&ns) && ids.insert(id.clone());
    let part: HashMap<_, _> = doc.parts.iter().map(|p| (&p.id, p)).collect();
    let staff: HashMap<_, _> = doc
        .parts
        .iter()
        .flat_map(|p| p.staff_ids.iter().map(move |s| (s, &p.id)))
        .collect();
    let measure: HashMap<_, _> = doc.measures.iter().map(|m| (&m.id, m)).collect();
    let note: HashMap<_, _> = doc.notes.iter().map(|n| (&n.id, n)).collect();
    let span: HashMap<_, _> = doc.spans.iter().map(|s| (&s.id, s)).collect();
    let mark: HashSet<_> = doc.marks.iter().map(|m| &m.id).collect();
    let issue: HashMap<_, _> = doc.issues.iter().map(|i| (&i.id, i)).collect();
    let zero = Time::default();
    let mut next = zero.clone();
    let page = |i| i < doc.pages.len();
    let geometry = |point: &[f64]| point.iter().all(|p| p.is_finite());
    let absolute = |n: &&crate::dto::ScoreNote| &measure[&n.measure_id].start_q + &n.onset_q;
    doc.pages.iter().enumerate().all(|(i, p)| {
        p.index == i
            && geometry(&[p.width_pt, p.height_pt])
            && p.width_pt > 0.0
            && p.height_pt > 0.0
    }) && doc
        .parts
        .iter()
        .all(|p| record(&p.id) && !p.staff_ids.is_empty() && p.staff_ids.iter().all(&mut record))
        && doc.measures.iter().enumerate().all(|(i, m)| {
            if !record(&m.id) || m.index != i || m.start_q != next || m.length_q < zero {
                return false;
            }
            next = &m.start_q + &m.length_q;
            m.issue_ids.iter().all(|id| {
                issue
                    .get(id)
                    .is_some_and(|i| i.measure_id.as_ref() == Some(&m.id))
            })
        })
        && doc.notes.iter().all(|n| {
            record(&n.id)
                && measure.contains_key(&n.measure_id)
                && part.contains_key(&n.part_id)
                && staff.get(&n.drawn_staff_id) == Some(&&n.part_id)
                && staff.get(&n.voice_staff_id) == Some(&&n.part_id)
                && n.voice_index > 0
                && n.onset_q >= zero
                && n.duration_q >= zero
                && n.sounding_midi.is_none_or(|m| m <= 127 && !n.unpitched)
                && note
                    .get(&n.tie_head_id)
                    .is_some_and(|h| h.part_id == n.part_id)
                && n.tie_next_id.as_ref().is_none_or(|next| {
                    note.get(next).is_some_and(|t| {
                        t.tied_into && t.tie_head_id == n.tie_head_id && t.part_id == n.part_id
                    })
                })
        })
        && doc.marks.iter().all(|m| {
            record(&m.id)
                && page(m.page_index)
                && geometry(&m.at_pt)
                && m.head.is_none_or(|head| {
                    geometry(&[head.width_pt, head.height_pt])
                        && head.width_pt > 0.0
                        && head.height_pt > 0.0
                })
                && m.measure_id
                    .as_ref()
                    .is_none_or(|id| measure.contains_key(id))
                && match m.binding {
                    Binding::Exact => {
                        !m.note_ids.is_empty()
                            && m.candidate_note_ids.is_empty()
                            && m.note_ids.iter().all(|id| {
                                note.get(id)
                                    .is_some_and(|n| Some(&n.measure_id) == m.measure_id.as_ref())
                            })
                    }
                    Binding::Ambiguous => {
                        m.note_ids.is_empty()
                            && !m.candidate_note_ids.is_empty()
                            && m.candidate_note_ids.iter().all(|id| note.contains_key(id))
                    }
                    Binding::Unmatched => m.note_ids.is_empty() && m.candidate_note_ids.is_empty(),
                }
        })
        && doc.issues.iter().all(|i| {
            record(&i.id)
                && i.page_index.is_none_or(page)
                && i.measure_id
                    .as_ref()
                    .is_none_or(|id| measure.contains_key(id))
                && i.staff_id.as_ref().is_none_or(|id| staff.contains_key(id))
                && i.mark_ids.iter().all(|id| mark.contains(id))
        })
        && doc.regions.iter().all(|r| {
            page(r.page_index)
                && geometry(&r.bounds_pt)
                && r.bounds_pt[0] <= r.bounds_pt[2]
                && r.bounds_pt[1] <= r.bounds_pt[3]
                && r.measure_id
                    .as_ref()
                    .is_none_or(|id| measure.contains_key(id))
                && r.staff_id.as_ref().is_none_or(|id| staff.contains_key(id))
                && r.issue_id.as_ref().is_none_or(|id| issue.contains_key(id))
        })
        && doc.spans.iter().all(|s| {
            record(&s.id)
                && part.contains_key(&s.part_id)
                && s.sounding_midi <= 127
                && s.start_q < s.end_q
                && s.note_ids.first() == Some(&s.head_note_id)
                && note
                    .get(&s.head_note_id)
                    .is_some_and(|n| s.start_q == absolute(n))
                && s.note_ids.iter().all(|id| {
                    note.get(id).is_some_and(|n| {
                        n.part_id == s.part_id
                            && n.sounding_midi == Some(s.sounding_midi)
                            && !n.silent
                            && !n.grace
                            && !n.unpitched
                    })
                })
        })
        && doc
            .steps
            .windows(2)
            .all(|w| (&w[0].part_id, &w[0].absolute_q) < (&w[1].part_id, &w[1].absolute_q))
        && doc.steps.iter().all(|s| {
            record(&s.id)
                && part.contains_key(&s.part_id)
                && measure
                    .get(&s.measure_id)
                    .is_some_and(|m| &m.start_q + &s.offset_q == s.absolute_q)
                && s.onset_note_ids.iter().all(|id| {
                    note.get(id)
                        .is_some_and(|n| n.part_id == s.part_id && absolute(n) == s.absolute_q)
                })
                && s.attack_span_ids.iter().all(|id| {
                    span.get(id)
                        .is_some_and(|p| p.part_id == s.part_id && p.start_q == s.absolute_q)
                })
        })
}
