import { strict as assert } from "node:assert";
import { test } from "node:test";
import { crutchFontSize, placeCrutches, writtenNoteName, type NamedHead } from "./crutches";

const page = { width: 320, height: 180 };
const measure = (name: string) => name.length * 7;

test("Crutches retain written accidentals and omit the octave", () => {
  assert.equal(writtenNoteName("C♯4"), "C♯");
  assert.equal(writtenNoteName("B♭2"), "B♭");
  assert.equal(writtenNoteName("F♯♯5"), "F♯♯");
  assert.equal(writtenNoteName("D-1"), "D");
  assert.equal(writtenNoteName("unpitched"), undefined);
});

test("isolated names sit beside the note and stay on the page at the edge", () => {
  const labels = placeCrutches([
    { id: "normal", x: 50, y: 40, name: "A" },
    { id: "edge", x: 317, y: 40, name: "B♭" },
  ], page, 1.25, measure);
  assert.equal(labels.length, 2);
  assert.equal(labels[0].left, 56);
  assert.deepEqual(labels[0].leader, { from: { x: 53.25, y: 40 }, to: { x: 56, y: 40 } });
  assert(labels[1].right < 317);
  assert(labels.every((label) => label.left >= 0 && label.right <= page.width));
});

test("a chord and close notes keep separate labels without covering noteheads", () => {
  const heads: NamedHead[] = [
    { id: "chord-high", x: 65, y: 49, name: "G" },
    { id: "chord-middle", x: 65, y: 55, name: "E♭" },
    { id: "chord-low", x: 65, y: 61, name: "C" },
    { id: "follow", x: 88, y: 58, name: "D♯" },
    { id: "unread", x: 100, y: 54 },
  ];
  for (const scale of [0.6, 0.9, 1.25, 1.8]) {
    const labels = placeCrutches(heads, page, scale, measure);
    assert.equal(labels.length, 4);
    assert(!labels.some(({ id }) => id === "unread"));
    labels.forEach((label, i) => {
      const head = heads.find(({ id }) => id === label.id)!;
      const { from, to } = label.leader;
      assert.equal(label.name, head.name);
      assert(Math.hypot(from.x - head.x, from.y - head.y) <= Math.max(4, scale * 4) * 0.65 + 1e-9);
      assert.equal(to.x, Math.max(label.left, Math.min(head.x, label.right)));
      assert.equal(to.y, Math.max(label.top, Math.min(head.y, label.bottom)));
      assert(!heads.some(({ x, y }) => label.left <= x && x <= label.right
        && label.top <= y && y <= label.bottom), label.id);
      assert(!labels.slice(i + 1).some((other) => label.left < other.right && other.left < label.right
        && label.top < other.bottom && other.top < label.bottom), label.id);
    });
  }
});

test("phone-scale names stay compact and close to the notehead", () => {
  const scale = 0.6;
  const [label] = placeCrutches([{ id: "sharp", x: 50, y: 40, name: "C♯" }], page, scale, measure);
  assert.equal(crutchFontSize(scale), 7.5);
  assert.equal(label.left, 55);
  assert.equal(label.bottom - label.top, 8.5);
  assert.equal(crutchFontSize(3), 10.5);
});

test("out-of-page heads do not take space in the layout", () => {
  const labels = placeCrutches([
    { id: "clipped", x: Number.MAX_VALUE, y: 40, name: "A" },
    { id: "visible", x: 80, y: 40, name: "B" },
  ], page, 1, measure);
  assert.deepEqual(labels.map(({ id }) => id), ["visible"]);
});
