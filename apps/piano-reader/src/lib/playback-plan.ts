import type { Id } from "../types";
import type { PartPractice, Position, PracticeModel } from "./practice";
import { scoreTarget, type ScrollTarget } from "./score-follow";
import { add, bound, compare, decode, type Time } from "./time";

export type PlaybackFrame = { q: number; position: Position; noteIds: Id[]; target?: ScrollTarget };
export type Voice = { id: Id; midi: number; start: number; end: number };
export type PlaybackPlan = {
  end: number;
  frames: PlaybackFrame[];
  voices: Voice[];
  voicesAt(q: number): Voice[];
};

export function quarterNumber(at: Time) {
  const whole = Number(at.n / at.d);
  if (!Number.isSafeInteger(whole)) return NaN;
  const remainder = Number((at.n % at.d) * 1_000_000_000_000n / at.d);
  return whole + remainder / 1e12;
}

export function after<T>(items: readonly T[], q: number, position: (item: T) => number) {
  let left = 0;
  let right = items.length;
  while (left < right) {
    const middle = (left + right) >>> 1;
    if (position(items[middle]) <= q) left = middle + 1;
    else right = middle;
  }
  return left;
}

export function playbackStep(part: PartPractice | undefined, q: number, direction: -1 | 1) {
  const steps = part?.steps ?? [];
  const index = after(steps, q, (step) => quarterNumber(step.at));
  if (direction === 1) return steps[index];
  const before = steps[index - 1];
  return before && quarterNumber(before.at) === q ? steps[index - 2] : before;
}

export function buildPlayback(model: PracticeModel, part: PartPractice): PlaybackPlan | undefined {
  const bars = [...model.measures.values()].map((measure) => ({
    measure, at: model.starts.get(measure.id)!,
  }));
  if (!bars.length) return;
  const endBar = bars[bars.length - 1];
  let end = quarterNumber(add(endBar.at, decode(endBar.measure.lengthQ)));

  const points: { at: Time; noteId?: Id }[] = bars.map(({ at }) => ({ at }));
  const voices: Voice[] = [];
  const byId = new Map<Id, Voice>();
  for (const entry of part.spans) {
    const start = quarterNumber(entry.start);
    const finish = quarterNumber(entry.end);
    if (!Number.isFinite(start) || !Number.isFinite(finish) || finish <= start) return;
    const voice = { id: entry.span.id, midi: entry.span.soundingMidi, start, end: finish };
    end = Math.max(end, finish);
    voices.push(voice);
    byId.set(voice.id, voice);
    points.push({ at: entry.end });
    for (const note of entry.notes) points.push({ at: note.at, noteId: note.note.id });
  }
  if (!Number.isFinite(end) || end <= 0) return;

  points.sort((a, b) => compare(a.at, b.at));
  const frames: PlaybackFrame[] = [];
  for (let i = 0; i < points.length;) {
    const { at } = points[i];
    const q = quarterNumber(at);
    const noteIds: Id[] = [];
    do {
      const noteId = points[i++].noteId;
      if (noteId) noteIds.push(noteId);
    } while (i < points.length && compare(at, points[i].at) === 0);
    if (!Number.isFinite(q) || (frames.length && q <= frames[frames.length - 1].q)) return;
    const bar = bars[bound(bars, at, (m) => m.at, true) - 1] ?? bars[0];
    const offset = add(at, { n: -bar.at.n, d: bar.at.d });
    const measureId = bar.measure.id;
    const previous = frames.at(-1);
    const mark = noteIds.map((id) => model.markByNote.get(id)).find(Boolean);
    const target = mark || previous?.position.measureId !== measureId
      ? scoreTarget(mark, model.regionByMeasure.get(measureId))
      : previous.target;
    frames.push({ q, position: { at, offset, measureId }, noteIds, target });
  }

  // The end frame clears all held keys even when the score ends with a rest.
  if (frames[frames.length - 1].q < end) {
    const at = add(endBar.at, decode(endBar.measure.lengthQ));
    frames.push({ q: end, position: { at, offset: decode(endBar.measure.lengthQ), measureId: endBar.measure.id }, noteIds: [] });
  }
  voices.sort((a, b) => a.start - b.start);
  const active = part.boundaries.map((point) => ({
    q: quarterNumber(point.at),
    voices: point.active.map((entry) => byId.get(entry.span.id)!),
  }));
  return { end, frames, voices, voicesAt: (q) => active[after(active, q, (row) => row.q) - 1]?.voices ?? [] };
}
