import { strict as assert } from "node:assert";
import { test } from "node:test";
import { add, compare, decode } from "./time";
import { adjacent, heldAt, practiceModel, selectMark } from "./practice";
import { nearest, overlaySupported, pagePoint } from "./pdfCoordinates";
import type { ScoreDocument, ScoreNote, SourceMark } from "../types";

const q = (n: number, d = 1) => ({ n: String(n), d: String(d) });
const note = (id: string, midi: number, onset: number): ScoreNote => ({
  id, measureId: "m", partId: "p", voiceStaffId: "s", drawnStaffId: "s", voiceIndex: 1,
  writtenPitch: "C4", soundingMidi: midi, onsetQ: q(onset), durationQ: q(1),
  tieHeadId: id, tieNextId: null, tiedInto: false, grace: false, silent: false, unpitched: false,
});
const mark: SourceMark = { id: "mark", pageIndex: 0, measureId: "m", atPt: [15, 40], binding: "exact", noteIds: ["a"] };
const doc: ScoreDocument = {
  schemaVersion: 1, documentId: "test", pdfSha256: "", sourceFileName: "", copyistRevision: "", adapterVersion: "",
  measures: [{ id: "m", label: "1", index: 0, startQ: q(0), lengthQ: q(4), issueIds: [] }],
  parts: [{ id: "p", name: "Piano", staffIds: ["s"], pianoCandidate: true },
    { id: "other", name: "Other", staffIds: ["o"], pianoCandidate: false }],
  notes: [note("a", 60, 0), note("b", 60, 1), note("c", 67, 1)],
  spans: [["a", 60, 0, 2], ["b", 60, 1, 3], ["c", 67, 1, 4]].map(([id, midi, start, end]) => ({
    id: String(id), soundingMidi: Number(midi), startQ: q(Number(start)), endQ: q(Number(end)),
    partId: "p", headNoteId: String(id), noteIds: [String(id)],
  })),
  steps: [0, 1, 3].map((pos) => ({
    id: String(pos), partId: "p", measureId: "m", absoluteQ: q(pos), offsetQ: q(pos),
    onsetNoteIds: [], attackSpanIds: [],
  })),
  pages: [{ index: 0, widthPt: 100, heightPt: 120 }], regions: [], issues: [], marks: [mark],
  contextAvailable: true,
};

test("strict stepping works from attacks and from positions between them", () => {
  const model = practiceModel(doc);
  const piano = model.parts.get("p");
  assert.equal(adjacent(piano, decode(q(1)), -1)?.at.n, 0n);
  assert.equal(adjacent(piano, decode(q(1)), 1)?.at.n, 3n);
  assert.equal(adjacent(piano, decode(q(2)), -1)?.at.n, 1n);
  assert.equal(adjacent(piano, decode(q(2)), 1)?.at.n, 3n);
  assert.equal(adjacent(piano, decode(q(3)), 1), undefined);
});

test("same-pitch spans release independently at exact boundaries", () => {
  const piano = practiceModel(doc).parts.get("p");
  const counts = (n: number) => heldAt(piano, decode(q(n))).map((k) => [k.midi, k.notes.length]);
  assert.deepEqual(counts(1), [[60, 2], [67, 1]]);
  assert.deepEqual(counts(2), [[60, 1], [67, 1]]);
  assert.deepEqual(counts(3), [[67, 1]]);
  assert.deepEqual(counts(4), []);
});

test("source inspection uses authoritative bindings and the enabled part", () => {
  const model = practiceModel(doc);
  assert.equal(selectMark(model, mark, "p")[0].note.id, "a");
  assert.deepEqual(selectMark(model, mark, "other"), []);
  assert.deepEqual(selectMark(model, { ...mark, binding: "ambiguous", candidateNoteIds: ["a", "b"] }, "p"), []);
  assert.deepEqual(selectMark(model, { ...mark, binding: "unmatched", noteIds: [] }, "p"), []);
  assert.deepEqual(heldAt(model.parts.get("other"), decode(q(0))), []);
});

test("tuplet positions and unsafe JS integer sizes remain exact", () => {
  const t = decode(q(1, 3));
  assert.equal(compare(add(add(t, t), t), decode(q(1))), 0);
  const a = decode({ n: "9007199254740992", d: "1" });
  assert.equal(compare(a, decode({ n: "9007199254740993", d: "1" })), -1);
});

test("zoom scales top-left point geometry and hit proximity in CSS pixels", () => {
  const far: SourceMark = { ...mark, id: "far", atPt: [22, 40] };
  for (const scale of [0.65, 1, 1.75]) {
    const css = pagePoint(mark.atPt, scale);
    assert.equal(nearest([far, mark], css.x, css.y, scale, 16)?.id, mark.id);
    assert.equal(nearest([far, mark], css.x, css.y + 20, scale, 16), undefined);
  }
});

test("rotation, offset crop and changed units disable the overlay", () => {
  const page = doc.pages[0];
  const layout = { rotate: 0, userUnit: 1, view: [0, 0, 100, 120] };
  assert.equal(overlaySupported(page, layout), true);
  assert.equal(overlaySupported(page, { ...layout, rotate: 90 }), false);
  assert.equal(overlaySupported(page, { ...layout, view: [10, 12, 110, 132] }), false);
  assert.equal(overlaySupported(page, { ...layout, view: [0, 0, 90, 110] }), false);
  assert.equal(overlaySupported(page, { ...layout, userUnit: 2 }), false);
});
