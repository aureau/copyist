import type { PageRegion, SourceMark } from "../types";

export type ScrollTarget = {
  page: number;
  atPt?: readonly [number, number];
  staffPt?: readonly [number, number];
};

export function scoreTarget(mark?: SourceMark, regions?: readonly PageRegion[]): ScrollTarget | undefined {
  const region = mark ? regions?.find((r) => r.pageIndex === mark.pageIndex &&
    r.boundsPt[0] <= mark.atPt[0] && mark.atPt[0] <= r.boundsPt[2]) : regions?.[0];
  if (!region) return mark && { page: mark.pageIndex, atPt: mark.atPt };
  const [left, top, , bottom] = region.boundsPt;
  return { page: region.pageIndex, atPt: mark?.atPt ?? [left, top], staffPt: [top, bottom] };
}

export function followOffset(
  position: number,
  size: number,
  staff?: readonly [number, number],
): number {
  const margin = Math.min(28, size * 0.12);
  // Keep both staves in view when they fit, so alternating hands don't move the page.
  if (staff) {
    const start = Math.min(position, staff[0]);
    const end = Math.max(position, staff[1]);
    if (end - start <= size - margin * 2) return start < 0 || end > size ? start - margin : 0;
  }
  if (position < margin || position > size - margin) return position - size * 0.32;
  return 0;
}
