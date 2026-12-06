import { memo } from "react";
import type { Id } from "../types";
import { crutchFontSize, placeCrutches, writtenNoteName } from "../lib/crutches";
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
  const fontSize = crutchFontSize(scale);
  const measure = document.createElement("canvas").getContext("2d");
  if (measure) measure.font = '700 ' + fontSize + 'px "Segoe UI", "Segoe UI Symbol", sans-serif';

  const heads = (model.marksByPage.get(pageIndex) ?? []).map((mark) => {
    const pitched = selectMark(model, mark, partId).find(({ note }) => !note.unpitched);
    return { ...pagePoint(mark.atPt, scale), id: mark.id, name: pitched && writtenNoteName(pitched.note.writtenPitch) };
  });
  const labels = placeCrutches(heads, { width, height }, scale,
    (name) => measure?.measureText(name).width ?? name.length * fontSize);
  return (
    <div className="crutches-layer" style={{ fontSize }} aria-hidden="true">
      {labels.map(({ id, name, left, top, right, bottom, leader }) => (
        <div key={id} className="crutch">
          {leader && <i className="crutch-leader" style={{
            left: leader.x, top: leader.y, width: leader.length, transform: "rotate(" + leader.angle + "rad)",
          }} />}
          <span className="crutch-label" data-crutch-mark={id}
            style={{ left, top, width: right - left, height: bottom - top }}>{name}</span>
        </div>
      ))}
    </div>
  );
});
