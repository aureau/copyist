import { strict as assert } from "node:assert";
import { test } from "node:test";
import { readdirSync } from "node:fs";
import type { Q, ScoreDocument, ScoreNote, WrittenSoundSpan } from "../types";
import { grandSample, VoiceSchedule, type ScheduledTone } from "./playback-audio";
import { buildPlayback, playbackStep, quarterNumber } from "./playback-plan";
import { heldAt, practiceModel } from "./practice";
import { decode } from "./time";
import { TransportClock } from "./transport-clock";

const q = (n: number, d = 1): Q => ({ n: String(n), d: String(d) });
const note = (id: string, measureId: string, midi: number, onsetQ: Q, durationQ: Q): ScoreNote => ({
  id, measureId, partId: "p", voiceStaffId: "s", drawnStaffId: "s", voiceIndex: 1,
  writtenPitch: id, soundingMidi: midi, onsetQ, durationQ, tiedInto: false,
  tieHeadId: id, tieNextId: null, grace: false, silent: false, unpitched: false,
});
const span = (noteIds: string[], soundingMidi: number, startQ: Q, endQ: Q): WrittenSoundSpan => ({
  id: noteIds[0], headNoteId: noteIds[0], noteIds, partId: "p", soundingMidi, startQ, endQ,
});
const doc: ScoreDocument = {
  schemaVersion: 1, documentId: "test", pdfSha256: "", sourceFileName: "", copyistRevision: "", adapterVersion: "",
  pages: [], marks: [], regions: [], issues: [], contextAvailable: true,
  parts: [{ id: "p", name: "Piano", staffIds: ["s"], pianoCandidate: true }],
  measures: [0, 4, 8].map((at, index) => ({
    id: "m" + index, index, label: String(index + 1), startQ: q(at), lengthQ: q(index === 2 ? 2 : 4), issueIds: [],
  })),
  notes: [
    note("bass", "m0", 43, q(0), q(4)),
    note("tuplet", "m0", 69, q(1, 3), q(1, 3)),
    { ...note("head", "m0", 76, q(3), q(1)), tieNextId: "continuation" },
    { ...note("continuation", "m1", 76, q(0), q(1)), tieHeadId: "head", tiedInto: true },
  ],
  spans: [
    span(["bass"], 43, q(0), q(4)),
    span(["tuplet"], 69, q(1, 3), q(2, 3)),
    span(["head", "continuation"], 76, q(3), q(5)),
  ],
  steps: [[0,1], [1,3], [3,1], [4,1], [8,1]].map(([n, d], i) => ({
    id: "s"+i, partId: "p", measureId: "m" + (n < 4 ? 0 : n < 8 ? 1 : 2),
    absoluteQ: q(n, d), offsetQ: n < 4 ? q(n, d) : q(0), onsetNoteIds: [], attackSpanIds: [],
  })),
};
const model = practiceModel(doc);
const part = model.parts.get("p")!;
const plan = buildPlayback(model, part)!;
const epsilon = 1e-9;

test("a single clock supports pause, seek, tempo changes, stop, and replay", () => {
  const clock = new TransportClock();
  clock.load(10);
  clock.tempo(120, 0);
  clock.play(7);
  assert.equal(clock.position(7.5), 1);
  clock.pause(7.5);
  assert.equal(clock.position(100), 1);
  clock.seek(4.5, 100);
  assert.equal(clock.mode, "paused");
  clock.play(102);
  clock.tempo(60, 102.25);
  assert.equal(clock.position(102.25), 5);
  assert.equal(clock.position(103.25), 6);
  clock.seek(7, 104);
  assert.equal(clock.mode, "playing");
  assert.equal(clock.position(105), 8);
  clock.pause(110);
  assert.equal(clock.mode, "ended");
  clock.play(111);
  assert.equal(clock.position(111), 0);
  clock.seek(0, 112, true);
  assert.equal(clock.mode, "stopped");
  assert.equal(clock.position(200), 0);
});

test("rebasing to the audio clock retains position and the next beat", () => {
  const clock = new TransportClock();
  clock.load(10);
  clock.tempo(120, 0);
  clock.play(150);
  clock.rebase(151.25, 6);
  assert.equal(clock.position(6), 2.5);
  assert.equal(clock.position(6.25), 3);
});

test("the timeline follows tuplets, sustained notes, tie continuations, and rests", () => {
  assert.equal(plan.end, 10);
  const tuplet = plan.frames.find((frame) => frame.noteIds.includes("tuplet"))!;
  assert.deepEqual(tuplet.position.offset, decode(q(1, 3)));
  assert(Math.abs(tuplet.q - 1 / 3) < epsilon);
  assert.deepEqual(heldAt(part, tuplet.position.at).map((key) => key.midi), [43, 69]);
  const crossing = plan.frames.find((frame) => frame.q === 4)!;
  assert.equal(crossing.position.measureId, "m1");
  assert.deepEqual(crossing.noteIds, ["continuation"]);
  assert.deepEqual(heldAt(part, crossing.position.at).map((key) => key.midi), [76]);
  assert.equal(plan.voices.filter((voice) => voice.midi === 76).length, 1);
  assert.equal(plan.voicesAt(4)[0].id, "head");
  assert.deepEqual(plan.voicesAt(5), []);
  assert.equal(plan.frames.find((frame) => frame.q === 8)?.position.measureId, "m2");
  assert.equal(plan.frames.at(-1)?.q, 10);
});

test("Previous and Next use the actual playhead between practice steps", () => {
  assert.equal(quarterNumber(playbackStep(part, 3.5, -1)!.at), 3);
  assert.equal(quarterNumber(playbackStep(part, 3.5, 1)!.at), 4);
  assert.equal(playbackStep(part, 4, -1)?.measureId, "m0");
  assert.equal(playbackStep(part, 4, 1)?.measureId, "m2");
});

test("note releases keep their scroll anchor and an empty measure advances it", () => {
  const marked = practiceModel({
    ...doc,
    marks: [{ id: "mark", pageIndex: 0, measureId: "m0", atPt: [90, 40], binding: "exact", noteIds: ["tuplet"] }],
    regions: [
      { pageIndex: 0, boundsPt: [30, 20, 120, 65], measureId: "m0", issueId: null, staffId: null },
      { pageIndex: 1, boundsPt: [45, 70, 180, 118], measureId: "m2", issueId: null, staffId: null },
    ],
  });
  const frames = buildPlayback(marked, marked.parts.get("p")!)!.frames;
  const attack = frames.find((frame) => frame.noteIds.includes("tuplet"))!;
  const release = frames.find((frame) => Math.abs(frame.q - 2 / 3) < epsilon)!;
  assert.equal(release.target, attack.target);
  assert.deepEqual(attack.target, { page: 0, atPt: [90, 40], staffPt: [20, 65] });
  assert.deepEqual(frames.find((frame) => frame.q === 8)?.target, { page: 1, atPt: [45, 70], staffPt: [70, 118] });
});

test("audio batches schedule ahead and a held span resumes once after a seek", () => {
  const scheduler = new VoiceSchedule();
  const events: ScheduledTone[] = [];
  const schedule = (tone: ScheduledTone) => events.push(tone);
  scheduler.tick(1, plan, 0, 1, 120, schedule);
  scheduler.tick(1, plan, 0.2, 1.1, 120, schedule);
  assert.deepEqual(events.map((tone) => tone.voice.id), ["bass", "tuplet"]);
  assert(Math.abs(events[1].start - (1 + 1 / 6)) < epsilon);
  scheduler.tick(2, plan, 4.5, 10, 60, schedule);
  assert.deepEqual(events.slice(2).map((tone) => [tone.voice.id, tone.start, tone.end, tone.resumed]),
    [["head", 10, 10.5, true]]);
  scheduler.tick(1, plan, 3, 11, 120, schedule);
  scheduler.tick(2, plan, 4.75, 10.25, 60, schedule);
  assert.equal(events.length, 3);
});

test("a late audio wakeup skips expired notes and plays only remaining duration", () => {
  const scheduler = new VoiceSchedule();
  const events: ScheduledTone[] = [];
  const schedule = (tone: ScheduledTone) => events.push(tone);
  scheduler.tick(1, plan, 0, 0, 120, schedule);
  scheduler.tick(1, plan, 3.5, 1.75, 120, schedule);
  assert.deepEqual(events.map((tone) => [tone.voice.id, tone.start, tone.end]),
    [["bass", 0, 2], ["head", 1.75, 2.5]]);
});

test("all 88 keys resolve to bundled grand-piano recordings at their written pitch", () => {
  const files = new Set(readdirSync(new URL("../../public/instruments/grand/", import.meta.url))
    .filter((filename) => filename.endsWith(".mp3")));
  const used = new Set<string>();
  for (let midi = 21; midi <= 108; midi++) {
    const sample = grandSample(midi);
    assert(files.has(sample.file), sample.file);
    assert(Math.abs(midi - sample.root) <= 1);
    assert(Math.abs(sample.root + 12 * Math.log2(sample.rate) - midi) < epsilon);
    used.add(sample.file);
  }
  assert.equal(used.size, 30);
  assert.deepEqual(used, files);
  assert.deepEqual(grandSample(21), { root: 21, file: "A0.mp3", rate: 1 });
  assert.deepEqual(grandSample(60), { root: 60, file: "C4.mp3", rate: 1 });
  assert.deepEqual(grandSample(108), { root: 108, file: "C8.mp3", rate: 1 });
});

test("pitches beyond the piano keyboard retain their MIDI pitch for playback", () => {
  const low = grandSample(16);
  const high = grandSample(113);
  assert.equal(low.file, "A0.mp3");
  assert.equal(high.file, "C8.mp3");
  assert(Math.abs(low.root + 12 * Math.log2(low.rate) - 16) < epsilon);
  assert(Math.abs(high.root + 12 * Math.log2(high.rate) - 113) < epsilon);
});
