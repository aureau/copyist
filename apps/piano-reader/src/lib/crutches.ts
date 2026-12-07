type Box = { left: number; top: number; right: number; bottom: number };
type Point = { x: number; y: number };
type Leader = { from: Point; to: Point };
type Occupied = Box & { headId?: string; leader?: Leader };
export type NamedHead = { id: string; x: number; y: number; name?: string };
export type CrutchLabel = Box & { id: string; name: string; leader: Leader };

const LABEL_GAP = 1;
const LABEL_PADDING = 1;
const NOTEHEAD_ANCHOR = 0.65;

export function writtenNoteName(pitch: string) {
  return /^[A-G][♯♭]*(?=-?\d+$)/u.exec(pitch)?.[0];
}

export function crutchFontSize(scale: number) {
  return Math.min(10.5, Math.max(7.5, Math.round((5.25 + 2.5 * scale) * 2) / 2));
}

function leaderBounds({ from, to }: Leader): Box {
  return { left: Math.min(from.x, to.x), right: Math.max(from.x, to.x),
    top: Math.min(from.y, to.y), bottom: Math.max(from.y, to.y) };
}

function crossesBox({ from, to }: Leader, box: Box) {
  let enter = 0;
  let leave = 1;
  for (const [start, end, min, max] of [
    [from.x, to.x, box.left, box.right],
    [from.y, to.y, box.top, box.bottom],
  ]) {
    if (start === end) {
      if (start <= min || start >= max) return false;
      continue;
    }
    const a = (min - start) / (end - start);
    const b = (max - start) / (end - start);
    enter = Math.max(enter, Math.min(a, b));
    leave = Math.min(leave, Math.max(a, b));
  }
  return enter < leave;
}

function crossesLeader(a: Leader, b: Leader) {
  const side = ({ from, to }: Leader, point: Point) =>
    (to.x - from.x) * (point.y - from.y) - (to.y - from.y) * (point.x - from.x);
  return side(a, b.from) * side(a, b.to) < 0 && side(b, a.from) * side(b, a.to) < 0;
}

export function placeCrutches(
  heads: readonly NamedHead[],
  page: { width: number; height: number },
  scale: number,
  measureText: (name: string) => number,
): CrutchLabel[] {
  const height = crutchFontSize(scale) + LABEL_PADDING;
  const headWidth = Math.max(4, Math.min(10, scale * 4));
  const headHeight = Math.max(3, Math.min(7, scale * 2.7));
  const occupied = new Map<number, Occupied[]>();
  const column = (x: number) => Math.floor(x / 48);

  function add(box: Occupied) {
    for (let col = column(box.left); col <= column(box.right); col++) {
      const entries = occupied.get(col);
      if (entries) entries.push(box);
      else occupied.set(col, [box]);
    }
  }

  function conflicts(box: Box, overlaps: (item: Occupied) => boolean) {
    for (let col = column(box.left); col <= column(box.right); col++) {
      if (occupied.get(col)?.some(overlaps)) return true;
    }
    return false;
  }

  function fits(box: Box) {
    if (box.left < 1 || box.top < 1 || box.right > page.width - 1 || box.bottom > page.height - 1) return false;
    return !conflicts(box, (item) => !item.leader && box.left < item.right && item.left < box.right
      && box.top < item.bottom && item.top < box.bottom);
  }

  const visible = heads.filter(({ x, y }) => x >= 0 && y >= 0 && x <= page.width && y <= page.height);
  for (const { id, x, y } of visible) {
    add({ headId: id, left: x - headWidth, right: x + headWidth, top: y - headHeight, bottom: y + headHeight });
  }

  const labels: CrutchLabel[] = [];
  for (const { id, x, y, name } of visible.sort((a, b) => a.x - b.x || a.y - b.y)) {
    if (!name) continue;
    const width = Math.ceil(measureText(name)) + LABEL_PADDING;
    const dx = headWidth + LABEL_GAP + width / 2;
    const dy = headHeight + LABEL_GAP + height / 2;
    // Prefer the right side of the notehead. Spread dense chords outward only as needed.
    const candidateOffsets = [
      [dx, 0], [dx, -height * 0.75], [dx, height * 0.75],
      [0, -dy], [0, dy], [-dx, 0], [-dx, -height * 0.75], [-dx, height * 0.75],
      [dx, -height], [dx, height], [dx + 8, 0], [-dx - 8, 0],
      [dx + 8, -height], [dx + 8, height], [-dx, -height], [-dx, height],
      [dx, -height * 1.6], [dx, height * 1.6], [-dx, -height * 1.6], [-dx, height * 1.6],
      [dx + width + 8, -height * 0.5], [dx + width + 8, height * 0.5],
      [0, -height * 2], [0, height * 2],
    ];

    let chosen: CrutchLabel | undefined;
    for (const [ox, oy] of candidateOffsets) {
      const left = x + ox - width / 2;
      const top = y + oy - height / 2;
      const box = { left, top, right: left + width, bottom: top + height };
      if (!fits(box)) continue;
      const to = { x: Math.max(box.left, Math.min(x, box.right)), y: Math.max(box.top, Math.min(y, box.bottom)) };
      const edgeX = to.x - x;
      const edgeY = to.y - y;
      const anchor = NOTEHEAD_ANCHOR / Math.hypot(edgeX / headWidth, edgeY / headHeight);
      const leader = { from: { x: x + edgeX * anchor, y: y + edgeY * anchor }, to };
      const label = { ...box, id, name, leader };
      chosen ??= label;
      if (conflicts(box, (item) => !!item.leader && crossesBox(item.leader, box))) continue;
      if (conflicts(leaderBounds(leader), (item) => item.headId !== id
        && (item.leader ? crossesLeader(leader, item.leader) : crossesBox(leader, item)))) continue;
      chosen = label;
      break;
    }
    if (!chosen) continue;
    labels.push(chosen);
    add({ left: chosen.left - 1, right: chosen.right + 1, top: chosen.top - 1, bottom: chosen.bottom + 1 });
    add({ ...leaderBounds(chosen.leader), leader: chosen.leader });
  }
  return labels;
}
