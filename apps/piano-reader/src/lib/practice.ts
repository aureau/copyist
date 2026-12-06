import type { Id, PartInfo, ScoreDocument, ScoreNote, SourceMark, WrittenSoundSpan } from "../types";
import { add, bound, compare, decode, type Time, ZERO } from "./time";

export type Position = { at: Time; offset: Time; measureId: Id };
export type NoteAt = { note: ScoreNote; at: Time; offset: Time };
export type HeldKey = { midi: number; notes: ScoreNote[] };
type Span = { span: WrittenSoundSpan; notes: NoteAt[]; start: Time; end: Time };
type Boundary = { at: Time; active: Span[] };
export type PartPractice = { part: PartInfo; steps: Position[]; boundaries: Boundary[]; spans: Span[] };

export const midiName = (midi: number) =>
  ["C", "C♯", "D", "E♭", "E", "F", "F♯", "G", "A♭", "A", "B♭", "B"][midi % 12]
  + (Math.floor(midi / 12) - 1);

function indexBy<T, K>(values: T[], key: (value: T) => K) {
  const result = new Map<K, T[]>();
  for (const value of values) {
    const id = key(value);
    const row = result.get(id);
    if (row) row.push(value);
    else result.set(id, [value]);
  }
  return result;
}

export function practiceModel(doc: ScoreDocument) {
  const measures = new Map(doc.measures.map((m) => [m.id, m]));
  const starts = new Map(doc.measures.map((m) => [m.id, decode(m.startQ)]));
  const notes = new Map<Id, NoteAt>();
  for (const note of doc.notes) {
    const offset = decode(note.onsetQ);
    notes.set(note.id, { note, offset, at: add(starts.get(note.measureId)!, offset) });
  }
  const steps = indexBy(doc.steps, (step) => step.partId);
  const spans = indexBy(doc.spans, (span) => span.partId);
  const parts = new Map<Id, PartPractice>();
  for (const part of doc.parts) {
    const partSpans: Span[] = (spans.get(part.id) ?? []).map((span) => ({
      span, notes: span.noteIds.map((id) => notes.get(id)!),
      start: decode(span.startQ), end: decode(span.endQ),
    }));
    const events = partSpans.flatMap((entry) => [
      { entry, at: entry.start, starts: true },
      { entry, at: entry.end, starts: false },
    ]);
    events.sort((a, b) => compare(a.at, b.at) || Number(a.starts) - Number(b.starts));
    const active = new Set<Span>();
    const boundaries: Boundary[] = [];
    for (let index = 0; index < events.length; ) {
      const { at } = events[index];
      do {
        const event = events[index++];
        if (event.starts) active.add(event.entry);
        else active.delete(event.entry);
      } while (index < events.length && compare(at, events[index].at) === 0);
      boundaries.push({ at, active: [...active] });
    }
    parts.set(part.id, {
      part,
      spans: partSpans,
      boundaries,
      steps: (steps.get(part.id) ?? []).map((s) => ({
        at: decode(s.absoluteQ), offset: decode(s.offsetQ), measureId: s.measureId,
      })),
    });
  }
  const markByNote = new Map<Id, SourceMark>();
  for (const mark of doc.marks) {
    for (const id of mark.noteIds) if (!markByNote.has(id)) markByNote.set(id, mark);
  }
  const regionByMeasure = indexBy(
    doc.regions.filter((r) => !r.issueId),
    (r) => r.measureId,
  );
  return {
    measures, starts, notes, parts, markByNote, regionByMeasure,
    marksByPage: indexBy(doc.marks, (m) => m.pageIndex),
    regionsByPage: indexBy(doc.regions, (r) => r.pageIndex),
    defaultPart: doc.parts.find((p) => p.pianoCandidate)?.id ?? doc.parts[0]?.id ?? "",
  };
}
export type PracticeModel = ReturnType<typeof practiceModel>;

export function adjacent(part: PartPractice | undefined, at: Time, direction: -1 | 1) {
  const steps = part?.steps ?? [];
  const index = bound(steps, at, (step) => step.at, direction === 1);
  return steps[direction === -1 ? index - 1 : index];
}

export function heldAt(part: PartPractice | undefined, at: Time): HeldKey[] {
  if (!part) return [];
  const index = bound(part.boundaries, at, (boundary) => boundary.at, true) - 1;
  const keys = new Map<number, ScoreNote[]>();
  for (const entry of part.boundaries[index]?.active ?? []) {
    const segment = bound(entry.notes, at, (n) => n.at, true) - 1;
    const midi = entry.span.soundingMidi;
    const note = entry.notes[Math.max(0, segment)].note;
    const row = keys.get(midi);
    if (row) row.push(note);
    else keys.set(midi, [note]);
  }
  return [...keys].sort(([a], [b]) => a - b).map(([midi, notes]) => ({ midi, notes }));
}

export function initialPosition(model: PracticeModel, id: Id): Position | undefined {
  return model.parts.get(id)?.steps[0] ?? (
    model.measures.size ? { at: ZERO, offset: ZERO, measureId: model.measures.keys().next().value! }
      : undefined
  );
}

export function selectMark(model: PracticeModel, mark: SourceMark, partId: Id) {
  if (mark.binding !== "exact") return [];
  return mark.noteIds.flatMap((id) => {
    const entry = model.notes.get(id);
    return entry?.note.partId === partId ? [entry] : [];
  });
}
