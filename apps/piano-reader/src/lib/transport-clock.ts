export type PlaybackMode = "stopped" | "playing" | "paused" | "ended";
export const MIN_BPM = 20;
export const MAX_BPM = 300;
export const DEFAULT_BPM = 90;

export class TransportClock {
  mode: PlaybackMode = "stopped";
  bpm = DEFAULT_BPM;
  end = 0;
  private q = 0;
  private time = 0;

  position(now: number) {
    return this.mode === "playing"
      ? Math.min(this.end, this.q + Math.max(0, now - this.time) * this.bpm / 60)
      : this.q;
  }

  load(end: number, q = 0) {
    this.end = end;
    this.mode = "stopped";
    this.q = this.clamp(q);
  }

  play(now: number) {
    if (!this.end || this.mode === "playing") return;
    if (this.q >= this.end) this.q = 0;
    this.anchor(this.q, now);
    this.mode = "playing";
  }

  pause(now: number) {
    if (this.mode !== "playing") return;
    this.anchor(this.position(now), now);
    this.mode = this.q === this.end ? "ended" : "paused";
  }

  seek(q: number, now: number, cue = false) {
    this.anchor(this.clamp(q), now);
    if (cue) this.mode = "stopped";
    else if (this.q === this.end) this.mode = "ended";
    else if (this.mode !== "playing") this.mode = "paused";
  }

  tempo(bpm: number, now: number) {
    if (!Number.isFinite(bpm)) return;
    this.anchor(this.position(now), now);
    this.bpm = Math.max(MIN_BPM, Math.min(MAX_BPM, Math.round(bpm)));
  }

  rebase(before: number, after: number) {
    this.anchor(this.position(before), after);
  }

  private anchor(q: number, now: number) {
    this.q = q;
    this.time = now;
  }

  private clamp(q: number) {
    return Number.isFinite(q) ? Math.max(0, Math.min(this.end, q)) : 0;
  }
}
