export type Id = string;
export type Q = { n: string; d: string };
export type Binding = "exact" | "ambiguous" | "unmatched";
export type IssueCode =
  | "unread-bar"
  | "ambiguous-source-link"
  | "unmatched-source-link"
  | "unsupported-layout"
  | "unsupported-local-meter"
  | "invalid-pitch"
  | "out-of-piano-range"
  | "grace-timing-deferred"
  | "reader-notice";

export interface ImportIssue {
  id: Id;
  code: IssueCode;
  message: string;
  pageIndex?: number;
  measureId?: Id;
  staffId?: Id;
  markIds?: Id[];
}

export interface PageInfo {
  index: number;
  widthPt: number;
  heightPt: number;
}

export interface PartInfo {
  id: Id;
  name: string;
  staffIds: Id[];
  pianoCandidate: boolean;
}

export interface MeasureInfo {
  id: Id;
  index: number;
  label: string;
  startQ: Q;
  lengthQ: Q;
  issueIds: Id[];
}

export interface ScoreNote {
  id: Id;
  measureId: Id;
  partId: Id;
  voiceStaffId: Id;
  voiceIndex: number;
  drawnStaffId: Id;
  writtenPitch: string;
  soundingMidi: number | null;
  onsetQ: Q;
  durationQ: Q;
  tieHeadId: Id;
  tieNextId: Id | null;
  tiedInto: boolean;
  grace: boolean;
  silent: boolean;
  unpitched: boolean;
}

export interface NoteheadAppearance {
  widthPt: number;
  heightPt: number;
  hollow: boolean;
}

export interface SourceMark {
  id: Id;
  pageIndex: number;
  measureId: Id | null;
  atPt: [number, number];
  head?: NoteheadAppearance;
  binding: Binding;
  noteIds: Id[];
  candidateNoteIds?: Id[];
}

export interface PageRegion {
  pageIndex: number;
  boundsPt: [number, number, number, number];
  measureId: Id | null;
  staffId: Id | null;
  issueId: Id | null;
}

export interface WrittenSoundSpan {
  id: Id;
  partId: Id;
  headNoteId: Id;
  noteIds: Id[];
  soundingMidi: number;
  startQ: Q;
  endQ: Q;
}

export interface PracticeStep {
  id: Id;
  partId: Id;
  measureId: Id;
  offsetQ: Q;
  absoluteQ: Q;
  onsetNoteIds: Id[];
  attackSpanIds: Id[];
}

export interface ScoreDocument {
  schemaVersion: 1;
  documentId: Id;
  pdfSha256: string;
  sourceFileName: string;
  copyistRevision: string;
  adapterVersion: string;
  pages: PageInfo[];
  parts: PartInfo[];
  measures: MeasureInfo[];
  notes: ScoreNote[];
  marks: SourceMark[];
  spans: WrittenSoundSpan[];
  steps: PracticeStep[];
  issues: ImportIssue[];
  regions: PageRegion[];
  contextAvailable: boolean;
}
