import { SampledPiano, VoiceSchedule } from "./playback-audio";
import { after, type PlaybackFrame, type PlaybackPlan } from "./playback-plan";
import { DEFAULT_BPM, TransportClock, type PlaybackMode } from "./transport-clock";

export type PlaybackSnapshot = {
  mode: PlaybackMode;
  q: number;
  bpm: number;
  end: number;
  frame?: PlaybackFrame;
  sound: boolean;
  soundLoading: boolean;
  soundError: string;
};

export class Player {
  private readonly clock = new TransportClock();
  private readonly scheduler = new VoiceSchedule();
  private readonly listeners = new Set<() => void>();
  private plan?: PlaybackPlan;
  private visibilityFrame = 0;
  private audioTimer?: ReturnType<typeof setInterval>;
  private piano?: SampledPiano;
  private sound = false;
  private soundLoading = false;
  private usingAudio = false;
  private soundError = "";
  private soundRequest = 0;
  private generation = 0;
  private shownAt = -Infinity;
  private snapshot: PlaybackSnapshot = { mode: "stopped", q: 0, bpm: DEFAULT_BPM, end: 0, sound: false, soundLoading: false, soundError: "" };

  subscribe = (listener: () => void) => {
    this.listeners.add(listener);
    return () => { this.listeners.delete(listener); };
  };

  read = () => this.snapshot;

  position() { return this.clock.position(this.now()); }

  load(plan?: PlaybackPlan, q = 0) {
    this.plan = plan;
    this.clock.load(plan?.end ?? 0, q);
    this.restart();
  }

  play() {
    if (this.soundLoading) return;
    this.clock.play(this.now());
    this.restart();
  }

  pause() {
    if (this.clock.mode !== "playing") return;
    this.clock.pause(this.now());
    this.restart();
  }

  stop() { this.cue(0); }

  cue(q: number) {
    this.clock.seek(q, this.now(), true);
    this.restart();
  }

  seek(q: number) {
    this.clock.seek(q, this.now());
    this.restart();
  }

  tempo(bpm: number) {
    this.clock.tempo(bpm, this.now());
    this.restart();
  }

  setSound(enabled: boolean) {
    if (this.sound === enabled) return;
    this.sound = enabled;
    this.soundLoading = enabled;
    this.soundError = "";
    const request = ++this.soundRequest;
    if (enabled) {
      void this.startAudio(request);
      this.publish(true);
    } else {
      const before = this.now();
      this.usingAudio = false;
      this.clock.rebase(before, this.now());
      this.restart();
    }
  }

  dispose() {
    this.soundRequest++;
    this.load();
    this.piano?.close();
    this.piano = undefined;
    this.usingAudio = false;
  }

  private now() {
    return this.usingAudio && this.piano ? this.piano.now : performance.now() / 1000;
  }

  private async startAudio(request: number) {
    try {
      const piano = this.piano ??= new SampledPiano();
      await piano.prepare();
      if (request !== this.soundRequest) return;
      const before = this.now();
      this.soundLoading = false;
      this.usingAudio = true;
      this.clock.rebase(before, piano.now);
      this.restart();
    } catch {
      if (request !== this.soundRequest) return;
      this.sound = false;
      this.soundLoading = false;
      this.soundError = "The grand piano could not load. Playback can continue silently.";
      this.publish(true);
    }
  }

  private restart() {
    const generation = ++this.generation;
    cancelAnimationFrame(this.visibilityFrame);
    clearInterval(this.audioTimer);
    this.visibilityFrame = 0;
    this.audioTimer = undefined;
    this.piano?.silence();
    this.publish(true);
    if (this.clock.mode !== "playing" || !this.plan) return;

    const render = () => {
      if (generation !== this.generation) return;
      if (this.position() >= this.clock.end) {
        this.clock.pause(this.now());
        this.restart();
        return;
      }
      this.publish(false);
      this.visibilityFrame = requestAnimationFrame(render);
    };
    this.visibilityFrame = requestAnimationFrame(render);
    if (this.usingAudio && this.piano) {
      const piano = this.piano;
      const plan = this.plan;
      const fill = () => {
        if (generation !== this.generation) return;
        const now = piano.now;
        this.scheduler.tick(generation, plan, this.clock.position(now), now, this.clock.bpm, piano.schedule);
      };
      fill();
      this.audioTimer = setInterval(fill, 25);
    }
  }

  private publish(force: boolean) {
    const now = this.now();
    const q = this.clock.position(now);
    const mode = this.clock.mode;
    const frames = this.plan?.frames;
    const frame = mode === "stopped" || !frames ? undefined : frames[after(frames, q, (row) => row.q) - 1];
    if (!force && frame === this.snapshot.frame && now - this.shownAt < 1 / 15) return;
    this.shownAt = now;
    this.snapshot = { mode, q, bpm: this.clock.bpm, end: this.clock.end, frame, sound: this.sound, soundLoading: this.soundLoading, soundError: this.soundError };
    for (const listener of this.listeners) listener();
  }
}
