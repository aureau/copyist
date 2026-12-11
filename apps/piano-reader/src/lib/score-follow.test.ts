import { strict as assert } from "node:assert";
import { test } from "node:test";
import { followOffset, scoreTarget } from "./score-follow";

test("moves to a clipped line once and keeps both hands in the same view", () => {
  const height = 340;
  const offset = followOffset(286, height, [240, 418]);
  assert.equal(offset, 212);
  assert.equal(followOffset(286 - offset, height, [240 - offset, 418 - offset]), 0);
  assert.equal(followOffset(416 - offset, height, [240 - offset, 418 - offset]), 0);
});

test("follows zoomed note positions across the width and very tall staves", () => {
  assert.equal(followOffset(500, 400), 372);
  assert.equal(followOffset(-40, 400), -168);
  assert.equal(followOffset(380, 300, [20, 900]), 284);
  assert.deepEqual(scoreTarget(undefined, [{
    pageIndex: 2, boundsPt: [43, 57, 179, 96], measureId: "m", issueId: null, staffId: null,
  }]), { page: 2, atPt: [43, 57], staffPt: [57, 96] });
});
