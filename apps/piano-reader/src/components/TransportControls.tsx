import { useState } from "react";
import type { PlaybackSnapshot } from "../lib/player";
import { MAX_BPM, MIN_BPM } from "../lib/transport-clock";

type Props = {
  snapshot: PlaybackSnapshot;
  measure?: string;
  onPlay(): void;
  onStop(): void;
  onSeek(q: number): void;
  onTempo(bpm: number): void;
  onSound(sound: boolean): void;
};

export function TransportControls({ snapshot, measure, onPlay, onStop, onSeek, onTempo, onSound }: Props) {
  const { mode, q, end, sound, soundLoading, soundError, bpm } = snapshot;
  const [tempoInput, setTempoInput] = useState(String(bpm));
  const playing = mode === "playing";
  const enabled = end > 0;

  function applyTempo() {
    const value = tempoInput.trim() ? Math.round(Number(tempoInput)) : bpm;
    const next = Number.isFinite(value) ? Math.min(MAX_BPM, Math.max(MIN_BPM, value)) : bpm;
    setTempoInput(String(next));
    if (next !== bpm) onTempo(next);
  }

  return <div className="transport" role="group" aria-label="Playback" data-mode={mode}>
    <button type="button" className="transport-play" disabled={!enabled || (soundLoading && !playing)} onClick={onPlay}>
      <span aria-hidden="true">{playing ? "Ⅱ" : "▶"}</span> {playing ? "Pause" : "Play"}
    </button>
    <button type="button" className="transport-stop" disabled={!enabled || (!soundLoading && mode === "stopped" && q === 0)} onClick={onStop}>
      <span aria-hidden="true">■</span> Stop
    </button>
    <input type="range" className="transport-seek" aria-label="Playback position"
      aria-valuetext={measure ? "Measure " + measure + ", " + Math.round(q / (end || 1) * 100) + "%" : undefined}
      min={0} max={end || 1} step="any" value={q} disabled={!enabled} onChange={(event) => onSeek(Number(event.target.value))} />
    <label className="transport-tempo" title="Quarter-note beats per minute">
      <span aria-hidden="true">♩</span>
      <input aria-label="Quarter-note BPM" type="number" min={MIN_BPM} max={MAX_BPM} step={1}
        value={tempoInput} onChange={(event) => setTempoInput(event.target.value)} onBlur={applyTempo}
        onKeyDown={(event) => { if (event.key === "Enter") event.currentTarget.blur(); }} />
      <span aria-hidden="true">BPM</span>
    </label>
    <label className="transport-sound" title="Grand piano sound">
      <input type="checkbox" checked={sound} onChange={(event) => onSound(event.target.checked)} /> Sound
    </label>
    {soundLoading && <span role="status">Loading grand piano...</span>}
    {soundError && <span className="transport-error caution" role="status">{soundError}</span>}
  </div>;
}
