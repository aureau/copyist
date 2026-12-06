import type { PageInfo } from "../types";

type PdfLayout = {
  rotate: number;
  userUnit: number;
  view: readonly number[];
};

export function overlaySupported(info: PageInfo, page: PdfLayout) {
  const [left, bottom, right, top] = page.view;
  const near = (a: number, b: number) => Math.abs(a - b) < 0.02;
  return page.rotate === 0 && page.userUnit === 1 && near(left, 0) && near(bottom, 0)
    && near(info.widthPt, right - left) && near(info.heightPt, top - bottom);
}

// For the checked layout, Hayro and PDF.js use the same top-left visible origin.
// The ratio is in CSS pixels (the canvas alone is scaled for devicePixelRatio).
export function pagePoint(at: readonly [number, number], scale: number) {
  return { x: at[0] * scale, y: at[1] * scale };
}

export function nearest<T extends { atPt: [number, number] }>(
  marks: readonly T[], x: number, y: number, scale: number, radius: number,
) {
  let result: T | undefined;
  let best = radius * radius;
  for (const mark of marks) {
    const at = pagePoint(mark.atPt, scale);
    const distance = (at.x - x) ** 2 + (at.y - y) ** 2;
    if (distance < best) {
      result = mark;
      best = distance;
    }
  }
  return result;
}
