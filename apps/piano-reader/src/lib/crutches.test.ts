import { strict as assert } from "node:assert";
import { test } from "node:test";
import { placeCallouts } from "./crutch-callouts";
import { fitNoteName, writtenNoteName } from "./crutches";

const oval = { widthPt: 10, heightPt: 8, hollow: false };
const ink = { actualBoundingBoxLeft: -1, actualBoundingBoxRight: 21,
  actualBoundingBoxAscent: 24, actualBoundingBoxDescent: 0 };

test("Crutches retain written accidentals and omit the octave", () => {
  assert.equal(writtenNoteName("C♯4"), "C♯");
  assert.equal(writtenNoteName("B♭2"), "B♭");
  assert.equal(writtenNoteName("F♯♯5"), "F♯♯");
  assert.equal(writtenNoteName("D-1"), "D");
  assert.equal(writtenNoteName("unpitched"), undefined);
});

test("inside labels center the actual letter ink and follow zoom", () => {
  const fit = fitNoteName(oval, 1, ink)!;
  assert.equal(fit.offsetX, -11);
  assert.equal(fit.offsetY, 12);
  assert.equal(fit.scaleX, fit.scaleY);
  const zoomed = fitNoteName(oval, 1.5, ink)!;
  assert.ok(Math.abs(zoomed.scaleY - fit.scaleY * 1.5) < 1e-9);
});

test("wide accidental names fit the available width and open notes keep their opening", () => {
  const doubleSharp = { ...ink, actualBoundingBoxRight: 63 };
  const filled = fitNoteName(oval, 1, doubleSharp)!;
  const hollow = fitNoteName({ ...oval, hollow: true }, 1, doubleSharp)!;
  assert.ok(filled.scaleX < filled.scaleY);
  assert.ok(hollow.scaleX < filled.scaleX);
  assert.ok(hollow.scaleY < filled.scaleY);
  assert.equal(fitNoteName(oval, 1, { ...ink, actualBoundingBoxRight: 1 }), undefined);
});

test("open noteheads give the label more room while keeping it inside at high zoom", () => {
  const head = { ...oval, hollow: true };
  const fit = fitNoteName(head, 1, ink)!;
  const zoomed = fitNoteName(head, 2.5, ink)!;
  const inkHeight = (value: typeof fit) => value.scaleY * ink.actualBoundingBoxAscent;
  assert.ok(inkHeight(fit) > head.heightPt * 0.6);
  assert.ok(inkHeight(zoomed) < head.heightPt * 2.5 * 0.7);
  assert.equal(inkHeight(zoomed) / inkHeight(fit), 2.5);
});

test("larger chord names stay separate and point to their own heads", () => {
  const heads = ["G", "E", "C♯"].map((name, index) => ({
    id: name, name, x: 48, y: 32 + index * 5, headWidth: 3, headHeight: 2,
  }));
  const labels = placeCallouts(heads, { width: 180, height: 120 }, 11, (text) => text.length * 7);
  assert.equal(labels.length, heads.length);
  for (const [index, label] of labels.entries()) {
    const head = heads.find(({ id }) => label.id === id)!;
    assert.ok(Math.hypot(label.leader.from.x - head.x, label.leader.from.y - head.y) <= 2);
    for (const other of labels.slice(index + 1)) {
      assert.ok(label.right <= other.left || other.right <= label.left
        || label.bottom <= other.top || other.bottom <= label.top);
    }
  }
});
