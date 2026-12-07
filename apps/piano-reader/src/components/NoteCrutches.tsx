import { memo } from "react";
import type { Id } from "../types";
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

export const NoteCrutches = memo(function NoteCrutches({ model, partId, pageIndex, width, height, scale }: Props) {
  const measure = document.createElement("canvas").getContext("2d");
  if (!measure) return null;
  measure.font = NOTE_NAME_FONT;
  const metrics = new Map<string, TextMetrics>();

  return (
    <svg className="crutches-layer" width={width} height={height} viewBox={"0 0 " + width + " " + height}
      aria-hidden="true">
      {(model.marksByPage.get(pageIndex) ?? []).map((mark) => {
        if (!mark.head) return null;
        const pitched = selectMark(model, mark, partId).find(({ note }) => !note.unpitched);
        const name = pitched && writtenNoteName(pitched.note.writtenPitch);
        if (!name) return null;
        const ink = metrics.get(name) ?? measure.measureText(name);
        metrics.set(name, ink);
        const fit = fitNoteName(mark.head, scale, ink);
        if (!fit) return null;
        const { x, y } = pagePoint(mark.atPt, scale);
        const { scaleX, scaleY, offsetX, offsetY } = fit;
        return <text key={mark.id} data-crutch-mark={mark.id} fontSize={NOTE_NAME_FONT_SIZE}
          className={mark.head.hollow ? "crutch-label hollow" : "crutch-label"}
          transform={`translate(${x} ${y}) scale(${scaleX} ${scaleY}) translate(${offsetX} ${offsetY})`}>
          {name}
        </text>;
      })}
    </svg>
  );
});
