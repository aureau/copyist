import { useEffect, useRef } from "react";
import { midiName, type HeldKey } from "../lib/practice";
import type { PartInfo, ScoreNote } from "../types";

const BLACK = new Set([1, 3, 6, 8, 10]);
let whiteIndex = 0;
const layout = Array.from({ length: 88 }, (_, i) => {
  const midi = i + 21;
  const black = BLACK.has(midi % 12);
  const index = black ? whiteIndex : whiteIndex++;
  return { midi, black, index };
});

export function Piano({ keys, selected, part }: {
  keys: HeldKey[];
  selected: ScoreNote[];
  part: PartInfo | undefined;
}) {
  const wrap = useRef<HTMLDivElement>(null);
  const active = new Map(keys.map((key) => [key.midi, key.notes]));
  const selectedKeys = new Set(selected.flatMap((n) => n.soundingMidi !== null ? [n.soundingMidi] : []));
  const focusKey = selected[0]?.soundingMidi;

  useEffect(() => {
    if (focusKey == null || focusKey < 21 || focusKey > 108) return;
    const container = wrap.current!;
    const item = container.querySelector<HTMLElement>("[data-midi='" + focusKey + "']");
    if (!item) return;
    const box = container.getBoundingClientRect();
    const key = item.getBoundingClientRect();
    if (key.left < box.left || key.right > box.right) {
      container.scrollBy({ left: key.left - box.left - box.width / 2, behavior: "smooth" });
    }
  }, [focusKey]);

  return (
    <div className="piano-scroll" ref={wrap} role="img" tabIndex={0}
      aria-label={"88-key piano. " + (keys.length ? "Held " + keys.map((k) => midiName(k.midi)).join(", ") : "No held keys.")}>
      <div className="piano">
        {layout.map(({ midi, black, index }) => {
          const notes = active.get(midi) ?? [];
          const slots = new Set(notes.map((n) => part?.staffIds.indexOf(n.drawnStaffId) ?? 0));
          const className = "key " + (black ? "black" : "white")
            + (notes.length ? " sounding" : "") + (selectedKeys.has(midi) ? " inspected" : "")
            + (slots.size > 1 ? " multiple" : slots.has(1) ? " lower" : "");
          const name = midiName(midi);
          return (
            <div key={midi} className={className} data-midi={midi}
              data-held={notes.length > 0 ? "true" : undefined}
              data-selected={selectedKeys.has(midi) ? "true" : undefined}
              style={{ left: (index / 52) * 100 + "%" }} title={name + " · MIDI " + midi}>
              {midi % 12 === 0 && <span>{name}</span>}
            </div>
          );
        })}
      </div>
    </div>
  );
}
