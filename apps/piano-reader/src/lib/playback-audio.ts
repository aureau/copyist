import { after, type PlaybackPlan, type Voice } from "./playback-plan";

export type ScheduledTone = { voice: Voice; start: number; end: number; resumed: boolean };
export const LOOKAHEAD_SECONDS = 0.12;

// A single scheduler feeds the audio clock in small batches. Each restart drops
// its index and gives any still-held span a new attack at the restart position.
export class VoiceSchedule {
  private current = -1;
  private index = 0;

  tick(
    generation: number,
    plan: PlaybackPlan,
    q: number,
    now: number,
    bpm: number,
    schedule: (tone: ScheduledTone) => void,
  ) {
    if (generation < this.current) return;
    const secondsPerQuarter = 60 / bpm;
    const queue = (voice: Voice) => {
      const end = now + (voice.end - q) * secondsPerQuarter;
      if (end <= now) return;
      schedule({
        voice,
        start: now + Math.max(0, (voice.start - q) * secondsPerQuarter),
        end,
        resumed: voice.start < q,
      });
    };
    if (generation !== this.current) {
      this.current = generation;
      this.index = after(plan.voices, q, (voice) => voice.start);
      for (const voice of plan.voicesAt(q)) queue(voice);
    }
    const horizon = q + LOOKAHEAD_SECONDS / secondsPerQuarter;
    while (this.index < plan.voices.length && plan.voices[this.index].start <= horizon) {
      queue(plan.voices[this.index++]);
    }
  }
}

export class LocalSynth {
  private readonly context = new AudioContext({ latencyHint: "interactive" });
  private readonly output = this.context.createDynamicsCompressor();
  private readonly voices = new Set<OscillatorNode>();

  constructor() {
    this.output.connect(this.context.destination);
  }

  get now() { return this.context.currentTime; }

  resume() { return this.context.resume(); }

  schedule = ({ voice, start, end, resumed }: ScheduledTone) => {
    start = Math.max(start, this.now);
    if (end <= start) return;
    const oscillator = this.context.createOscillator();
    const gain = this.context.createGain();
    const amplitude = resumed ? 0.045 : 0.075;
    const fade = Math.min(0.012, (end - start) / 3);
    oscillator.type = "triangle";
    oscillator.frequency.value = 440 * 2 ** ((voice.midi - 69) / 12);
    gain.gain.setValueAtTime(0, start);
    gain.gain.linearRampToValueAtTime(amplitude, start + fade);
    gain.gain.linearRampToValueAtTime(amplitude * 0.75, end - fade);
    gain.gain.linearRampToValueAtTime(0, end);
    oscillator.connect(gain).connect(this.output);
    this.voices.add(oscillator);
    oscillator.onended = () => {
      this.voices.delete(oscillator);
      oscillator.disconnect();
      gain.disconnect();
    };
    oscillator.start(start);
    oscillator.stop(end);
  };

  silence() {
    const now = this.now;
    for (const oscillator of this.voices) oscillator.stop(now);
    this.voices.clear();
  }

  close() {
    this.silence();
    void this.context.close().catch(() => {});
  }
}
