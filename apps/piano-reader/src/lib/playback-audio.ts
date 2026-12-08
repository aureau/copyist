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

const ROOT_NAMES = ["A", "C", "Ds", "Fs"] as const;
const ROOT_COUNT = 30;
const LOW_ROOT = 21;
const AUDIO_START_TIMEOUT_MS = 4000;

export function grandSample(midi: number) {
  const index = Math.max(0, Math.min(ROOT_COUNT - 1, Math.round((midi - LOW_ROOT) / 3)));
  const root = LOW_ROOT + index * 3;
  const octave = Math.floor(root / 12) - 1;
  return { root, file: ROOT_NAMES[index % 4] + octave + ".mp3", rate: 2 ** ((midi - root) / 12) };
}

export class SampledPiano {
  private readonly context = new AudioContext({ latencyHint: "interactive" });
  private readonly output = this.context.createDynamicsCompressor();
  private readonly voices = new Set<AudioBufferSourceNode>();
  private buffers = new Map<number, AudioBuffer>();
  private loading?: Promise<void>;

  constructor(onInterrupted: () => void) {
    this.output.connect(this.context.destination);
    this.context.addEventListener("statechange", () => {
      if (!this.running) onInterrupted();
    });
  }

  get now() { return this.context.currentTime; }
  get running() { return this.context.state === "running"; }

  private async resume() {
    try {
      const session = (navigator as Navigator & { audioSession?: { type: string } }).audioSession;
      if (session) session.type = "playback";
    } catch {
      // Browsers can expose the optional API without allowing the page to set its type.
    }
    let timeout: ReturnType<typeof setTimeout> | undefined;
    try {
      const resume = this.context.resume();
      await Promise.race([resume, new Promise<never>((_, reject) => {
        timeout = setTimeout(() => reject(new Error("Audio did not resume")), AUDIO_START_TIMEOUT_MS);
      })]);
      if (!this.running) throw new Error("Audio is interrupted");
    } finally {
      clearTimeout(timeout);
    }
  }

  async prepare() {
    // Resume synchronously from the tap while the samples load in parallel.
    const resume = this.resume();
    if (!this.loading) {
      const directory = new URL("./instruments/grand/", window.location.href);
      this.loading = Promise.all(Array.from({ length: ROOT_COUNT }, async (_, index) => {
        const { root, file } = grandSample(LOW_ROOT + index * 3);
        const response = await fetch(new URL(file, directory));
        if (!response.ok) throw new Error("Piano sample could not load: " + file);
        const buffer = await this.context.decodeAudioData(await response.arrayBuffer());
        return [root, buffer] as const;
      })).then((samples) => {
        this.buffers = new Map(samples);
      }).catch((error: unknown) => {
        this.loading = undefined;
        throw error;
      });
    }
    await Promise.all([resume, this.loading]);
    if (!this.running) throw new Error("Audio was interrupted while loading");
  }

  schedule = ({ voice, start, end, resumed }: ScheduledTone) => {
    start = Math.max(start, this.now);
    if (end <= start) return;
    const { root, rate } = grandSample(voice.midi);
    const buffer = this.buffers.get(root);
    if (!buffer) return;

    const source = this.context.createBufferSource();
    const gain = this.context.createGain();
    const amplitude = resumed ? 0.36 : 0.56;
    const attack = Math.min(resumed ? 0.018 : 0.003, (end - start) / 3);
    const release = 0.12;
    source.buffer = buffer;
    source.playbackRate.value = rate;
    gain.gain.setValueAtTime(0, start);
    gain.gain.linearRampToValueAtTime(amplitude, start + attack);
    gain.gain.setValueAtTime(amplitude, end);
    gain.gain.exponentialRampToValueAtTime(0.001, end + release);
    source.connect(gain).connect(this.output);
    this.voices.add(source);
    source.onended = () => {
      this.voices.delete(source);
      source.disconnect();
      gain.disconnect();
    };
    source.start(start);
    source.stop(end + release);
  };

  silence() {
    const now = this.now;
    for (const source of this.voices) source.stop(now);
    this.voices.clear();
  }

  close() {
    this.silence();
    void this.context.close().catch(() => {});
  }
}
