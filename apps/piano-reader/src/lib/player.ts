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
  private sound: boolean;
  private soundLoading = false;
  private playAfterAudio = false;
  private usingAudio = false;
  private soundError = "";
  private soundRequest = 0;
  private generation = 0;
  private shownAt = -Infinity;
  private snapshot: PlaybackSnapshot;

  constructor(sound = false) {
    this.sound = sound;
    this.snapshot = { mode: "stopped", q: 0, bpm: DEFAULT_BPM, end: 0, sound, soundLoading: false, soundError: "" };
  }

  subscribe = (listener: () => void) => {
    this.listeners.add(listener);
    return () => { this.listeners.delete(listener); };
  };

  read = () => this.snapshot;

  position() { return this.clock.position(this.now()); }

  load(plan?: PlaybackPlan, q = 0) {
    this.playAfterAudio = false;
    this.plan = plan;
    this.clock.load(plan?.end ?? 0, q);
    this.restart();
  }

  play() {
    if (!this.plan) return;
    if (this.sound && (!this.usingAudio || !this.piano?.running)) {
      this.playAfterAudio = true;
      if (!this.soundLoading) this.enableAudio();
      return;
    }
    this.clock.play(this.now());
    this.restart();
  }

  pause() {
    this.playAfterAudio = false;
    if (this.clock.mode !== "playing") return;
    this.clock.pause(this.now());
    this.restart();
  }

  stop() { this.cue(0); }

  cue(q: number) {
    this.playAfterAudio = false;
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
    this.soundError = "";
    if (enabled) {
      this.enableAudio();
    } else {
      this.soundRequest++;
      this.soundLoading = false;
      const before = this.now();
      this.usingAudio = false;
      this.clock.rebase(before, this.now());
      this.playIfRequested();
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

  private enableAudio() {
    this.soundLoading = true;
    this.soundError = "";
    void this.startAudio(++this.soundRequest);
    this.publish(true);
  }

  private playIfRequested() {
    if (!this.playAfterAudio) return;
    this.playAfterAudio = false;
    this.clock.play(this.now());
  }

  private audioInterrupted = () => {
    if (!this.usingAudio) return;
    const before = this.now();
    this.clock.pause(before);
    this.usingAudio = false;
    this.clock.rebase(before, this.now());
    this.restart();
  };

  private async startAudio(request: number) {
    try {
      const piano = this.piano ??= new SampledPiano(this.audioInterrupted);
      await piano.prepare();
      if (request !== this.soundRequest) return;
      const before = this.now();
      this.soundLoading = false;
      this.usingAudio = true;
      this.clock.rebase(before, piano.now);
      this.playIfRequested();
      this.restart();
    } catch {
      if (request !== this.soundRequest) return;
      this.soundLoading = false;
      this.playAfterAudio = false;
      this.soundError = typeof AudioContext === "undefined"
        ? "Piano audio is unavailable in this browser. Turn Sound off for visual playback."
        : "Piano audio couldn’t start. Tap Play to retry, or turn Sound off.";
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
