import { memo } from "react";
import type { Id } from "../types";
import { placeCallouts } from "../lib/crutch-callouts";
import { fitNoteName, NOTE_NAME_FONT, NOTE_NAME_FONT_SIZE, writtenNoteName } from "../lib/crutches";
import { pagePoint } from "../lib/pdfCoordinates";
import { selectMark, type PracticeModel } from "../lib/practice";

type Props = {
  model: PracticeModel;
  partId: Id;
  pageIndex: number;
  width: number;
  height: number;
  scale: number;
};

const MIN_INK_HEIGHT = 6.5;

export const NoteCrutches = memo(function NoteCrutches({ model, partId, pageIndex, width, height, scale }: Props) {
  const measure = document.createElement("canvas").getContext("2d");
  if (!measure) return null;
  measure.font = NOTE_NAME_FONT;
  const metrics = new Map<string, TextMetrics>();
  const measureName = (name: string) => {
    const ink = metrics.get(name) ?? measure.measureText(name);
    metrics.set(name, ink);
    return ink;
  };
  const heads = (model.marksByPage.get(pageIndex) ?? []).map((mark) => {
    const { x, y } = pagePoint(mark.atPt, scale);
    const head = mark.head;
    const pitched = selectMark(model, mark, partId).find(({ note }) => !note.unpitched);
    const name = pitched && writtenNoteName(pitched.note.writtenPitch);
    const ink = name && measureName(name);
    const fit = head && ink ? fitNoteName(head, scale, ink) : undefined;
    const small = fit && ink && name && (
      (ink.actualBoundingBoxAscent + ink.actualBoundingBoxDescent) * fit.scaleY < MIN_INK_HEIGHT
      || (ink.actualBoundingBoxLeft + ink.actualBoundingBoxRight) * fit.scaleX < 2.8 * name.length
    );
    return {
      id: mark.id, x, y, headWidth: Math.max(2, (head?.widthPt ?? 0) * scale / 2),
      headHeight: Math.max(2, (head?.heightPt ?? 0) * scale / 2),
      name: small || !fit ? name : undefined, inlineName: name, fit, hollow: head?.hollow,
    };
  });
  const fontSize = Math.min(15, 11 + 1.5 * scale);
  const callouts = placeCallouts(heads, { width, height }, fontSize,
    (name) => measureName(name).width * fontSize / NOTE_NAME_FONT_SIZE);
  const outside = new Set(callouts.map(({ id }) => id));

  return (
    <svg className="crutches-layer" width={width} height={height} viewBox={"0 0 " + width + " " + height}
      aria-hidden="true">
      {callouts.map(({ id, leader: { from, to } }) => (
        <line key={id} className="crutch-leader" x1={from.x} y1={from.y} x2={to.x} y2={to.y} />
      ))}
      {heads.map(({ id, x, y, inlineName, fit, hollow }) => {
        if (!fit || !inlineName || outside.has(id)) return null;
        const { scaleX, scaleY, offsetX, offsetY } = fit;
        return <text key={id} data-crutch-mark={id} fontSize={NOTE_NAME_FONT_SIZE}
          className={hollow ? "crutch-label hollow" : "crutch-label"}
          transform={`translate(${x} ${y}) scale(${scaleX} ${scaleY}) translate(${offsetX} ${offsetY})`}>
          {inlineName}
        </text>;
      })}
      {callouts.map(({ id, name, left, right, top, bottom }) => (
        <text key={id} className="crutch-label callout" data-crutch-mark={id} fontSize={fontSize}
          x={(left + right) / 2} y={(top + bottom) / 2} textAnchor="middle" dominantBaseline="central">
          {name}
        </text>
      ))}
    </svg>
  );
});
