type Box = { left: number; top: number; right: number; bottom: number };
export type NamedHead = { id: string; x: number; y: number; name?: string };
export type CrutchLabel = Box & { id: string; name: string; leader?: { x: number; y: number; length: number; angle: number } };

const LABEL_GAP = 1;
const LABEL_PADDING = 1;
const LEADER_MIN_GAP = 4;

export function writtenNoteName(pitch: string) {
  return /^[A-G][♯♭]*(?=-?\d+$)/u.exec(pitch)?.[0];
}

export function crutchFontSize(scale: number) {
  return Math.min(11, Math.max(8, Math.round((5.75 + 2.5 * scale) * 2) / 2));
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
  const occupied = new Map<number, Box[]>();
  const column = (x: number) => Math.floor(x / 48);

  function add(box: Box) {
    for (let col = column(box.left); col <= column(box.right); col++) {
      const entries = occupied.get(col);
      if (entries) entries.push(box);
      else occupied.set(col, [box]);
    }
  }

  function fits(box: Box) {
    if (box.left < 1 || box.top < 1 || box.right > page.width - 1 || box.bottom > page.height - 1) return false;
    for (let col = column(box.left); col <= column(box.right); col++) {
      if (occupied.get(col)?.some((item) => box.left < item.right && item.left < box.right
        && box.top < item.bottom && item.top < box.bottom)) return false;
    }
    return true;
  }

  const visible = heads.filter(({ x, y }) => x >= 0 && y >= 0 && x <= page.width && y <= page.height);
  for (const { x, y } of visible) {
    add({ left: x - headWidth, right: x + headWidth, top: y - headHeight, bottom: y + headHeight });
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

    for (const [ox, oy] of candidateOffsets) {
      const left = x + ox - width / 2;
      const top = y + oy - height / 2;
      const box = { left, top, right: left + width, bottom: top + height };
      if (!fits(box)) continue;
      const edgeX = Math.max(box.left, Math.min(x, box.right)) - x;
      const edgeY = Math.max(box.top, Math.min(y, box.bottom)) - y;
      const distance = Math.hypot(edgeX, edgeY);
      const headEdge = Math.hypot(headWidth * edgeX, headHeight * edgeY) / distance;
      const leader = distance - headEdge > LEADER_MIN_GAP ? {
        x: x + edgeX * headEdge / distance,
        y: y + edgeY * headEdge / distance,
        length: distance - headEdge - 1,
        angle: Math.atan2(edgeY, edgeX),
      } : undefined;
      labels.push({ ...box, id, name, leader });
      add({ left: box.left - 1, right: box.right + 1, top: box.top - 1, bottom: box.bottom + 1 });
      break;
    }
  }
  return labels;
}
