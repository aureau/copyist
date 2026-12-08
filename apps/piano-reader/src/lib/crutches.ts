import type { NoteheadAppearance } from "../types";

export const NOTE_NAME_FONT_SIZE = 32;
export const NOTE_NAME_FONT = "700 " + NOTE_NAME_FONT_SIZE + "px Arial, sans-serif";

export function writtenNoteName(pitch: string) {
  return /^[A-G][♯♭]*(?=-?\d+$)/u.exec(pitch)?.[0];
}

type Ink = Pick<TextMetrics, "actualBoundingBoxLeft" | "actualBoundingBoxRight"
  | "actualBoundingBoxAscent" | "actualBoundingBoxDescent">;

export function fitNoteName(head: NoteheadAppearance, scale: number, ink: Ink) {
  const { actualBoundingBoxLeft: left, actualBoundingBoxRight: right,
    actualBoundingBoxAscent: ascent, actualBoundingBoxDescent: descent } = ink;
  const width = left + right;
  const height = ascent + descent;
  if (width <= 0 || height <= 0) return;

  // An open notehead has less room inside its opening than a filled head.
  const widthBudget = head.widthPt * scale * (head.hollow ? 0.64 : 0.77);
  const heightBudget = head.heightPt * scale * (head.hollow ? 0.64 : 0.76);
  const scaleY = heightBudget / height;
  return {
    scaleX: Math.min(scaleY, widthBudget / width),
    scaleY,
    offsetX: (left - right) / 2,
    offsetY: (ascent - descent) / 2,
  };
}
