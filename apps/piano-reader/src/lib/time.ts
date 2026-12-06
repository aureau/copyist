import type { Q } from "../types";

export type Time = { n: bigint; d: bigint };
export const ZERO: Time = { n: 0n, d: 1n };

export function decode(q: Q): Time {
  const n = BigInt(q.n);
  const d = BigInt(q.d);
  if (d <= 0n) throw new Error("Invalid score denominator");
  return { n, d };
}

export function add(a: Time, b: Time): Time {
  let x = a.n * b.d + b.n * a.d;
  let y = a.d * b.d;
  let divisor = x < 0n ? -x : x;
  for (let rest = y; rest !== 0n; ) {
    [divisor, rest] = [rest, divisor % rest];
  }
  return { n: x / divisor, d: y / divisor };
}

export function compare(a: Time, b: Time): number {
  const delta = a.n * b.d - b.n * a.d;
  return delta < 0n ? -1 : delta === 0n ? 0 : 1;
}

export function text(t: Time): string {
  return t.d === 1n ? String(t.n) : String(t.n) + "/" + String(t.d);
}

export function bound<T>(items: T[], at: Time, time: (item: T) => Time, inclusive: boolean) {
  let start = 0;
  let end = items.length;
  while (start < end) {
    const middle = (start + end) >>> 1;
    const order = compare(time(items[middle]), at);
    if (order < 0 || (inclusive && order === 0)) start = middle + 1;
    else end = middle;
  }
  return start;
}
