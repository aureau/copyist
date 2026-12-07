use fm_score::Q;
use num_bigint::BigInt;
use num_rational::BigRational;
use serde::{Deserialize, Serialize};
use std::ops::Add;

pub type Id = String;

#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "Fraction", into = "Fraction")]
pub struct Time(BigRational);

#[derive(Serialize, Deserialize)]
struct Fraction {
    n: String,
    d: String,
}

impl From<Q> for Time {
    fn from(value: Q) -> Self {
        Self(BigRational::new(value.n().into(), value.d().into()))
    }
}

impl TryFrom<Fraction> for Time {
    type Error = &'static str;

    fn try_from(wire: Fraction) -> Result<Self, Self::Error> {
        if wire.n.len() > 4096 || wire.d.len() > 4096 {
            return Err("fraction exceeds the supported size");
        }
        let n: BigInt = wire.n.parse().map_err(|_| "invalid numerator")?;
        let d: BigInt = wire.d.parse().map_err(|_| "invalid denominator")?;
        if d <= 0.into() {
            return Err("denominator must be positive");
        }
        let value = BigRational::new(n, d);
        if value.numer().to_string() != wire.n || value.denom().to_string() != wire.d {
            return Err("fraction must use canonical decimal integers in lowest terms");
        }
        Ok(Self(value))
    }
}

impl From<Time> for Fraction {
    fn from(value: Time) -> Self {
        Self {
            n: value.0.numer().to_string(),
            d: value.0.denom().to_string(),
        }
    }
}

impl Add for &Time {
    type Output = Time;

    fn add(self, other: &Time) -> Time {
        Time(&self.0 + &other.0)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum IssueCode {
    UnreadBar,
    AmbiguousSourceLink,
    UnmatchedSourceLink,
    UnsupportedLayout,
    UnsupportedLocalMeter,
    InvalidPitch,
    OutOfPianoRange,
    GraceTimingDeferred,
    ReaderNotice,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportIssue {
    pub id: Id,
    pub code: IssueCode,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page_index: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub measure_id: Option<Id>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub staff_id: Option<Id>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mark_ids: Vec<Id>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PageInfo {
    pub index: usize,
    pub width_pt: f64,
    pub height_pt: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PartInfo {
    pub id: Id,
    pub name: String,
    pub staff_ids: Vec<Id>,
    pub piano_candidate: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MeasureInfo {
    pub id: Id,
    pub index: usize,
    pub label: String,
    pub start_q: Time,
    pub length_q: Time,
    pub issue_ids: Vec<Id>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScoreNote {
    pub id: Id,
    pub measure_id: Id,
    pub part_id: Id,
    pub voice_staff_id: Id,
    pub voice_index: u8,
    pub drawn_staff_id: Id,
    pub written_pitch: String,
    pub sounding_midi: Option<u8>,
    pub onset_q: Time,
    pub duration_q: Time,
    pub tie_head_id: Id,
    pub tie_next_id: Option<Id>,
    pub tied_into: bool,
    pub grace: bool,
    pub silent: bool,
    pub unpitched: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Binding {
    Exact,
    Ambiguous,
    Unmatched,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceMark {
    pub id: Id,
    pub page_index: usize,
    pub measure_id: Option<Id>,
    pub at_pt: [f64; 2],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub head: Option<NoteheadAppearance>,
    pub binding: Binding,
    pub note_ids: Vec<Id>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub candidate_note_ids: Vec<Id>,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NoteheadAppearance {
    pub width_pt: f64,
    pub height_pt: f64,
    pub hollow: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WrittenSoundSpan {
    pub id: Id,
    pub part_id: Id,
    pub head_note_id: Id,
    pub note_ids: Vec<Id>,
    pub sounding_midi: u8,
    pub start_q: Time,
    pub end_q: Time,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PracticeStep {
    pub id: Id,
    pub part_id: Id,
    pub measure_id: Id,
    pub offset_q: Time,
    pub absolute_q: Time,
    pub onset_note_ids: Vec<Id>,
    pub attack_span_ids: Vec<Id>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PageRegion {
    pub page_index: usize,
    pub bounds_pt: [f64; 4],
    pub measure_id: Option<Id>,
    pub staff_id: Option<Id>,
    pub issue_id: Option<Id>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScoreDocument {
    pub schema_version: u32,
    pub document_id: Id,
    pub pdf_sha256: String,
    pub source_file_name: String,
    pub copyist_revision: String,
    pub adapter_version: String,
    pub pages: Vec<PageInfo>,
    pub parts: Vec<PartInfo>,
    pub measures: Vec<MeasureInfo>,
    pub notes: Vec<ScoreNote>,
    pub marks: Vec<SourceMark>,
    pub spans: Vec<WrittenSoundSpan>,
    pub steps: Vec<PracticeStep>,
    pub issues: Vec<ImportIssue>,
    pub regions: Vec<PageRegion>,
    pub context_available: bool,
}
