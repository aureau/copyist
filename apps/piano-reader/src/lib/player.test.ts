import { strict as assert } from "node:assert";
import { test } from "node:test";
import { Player } from "./player";
import type { PlaybackPlan } from "./playback-plan";

test("audible playback starts on Play and can resume after the audio context is suspended", async (t) => {
  let context: TestAudioContext | undefined;
  class TestAudioContext extends EventTarget {
    state = "suspended";
    currentTime = 0;
    resumeCalls = 0;
    destination = {};
    constructor() {
      super();
      context = this;
    }
    createDynamicsCompressor() { return { connect() {} }; }
    decodeAudioData() { return Promise.resolve({}); }
    close() { return Promise.resolve(); }
    resume() {
      this.resumeCalls++;
      this.state = "running";
      return Promise.resolve();
    }
    interrupt() {
      this.state = "suspended";
      this.dispatchEvent(new Event("statechange"));
    }
  }

  const globals = {
    AudioContext: TestAudioContext,
    window: { location: { href: "https://example.test/copyist/" } },
    requestAnimationFrame: () => 1,
    cancelAnimationFrame: () => {},
    fetch: async () => new Response(new Uint8Array()),
  };
  for (const [key, value] of Object.entries(globals)) {
    const prior = Object.getOwnPropertyDescriptor(globalThis, key);
    Object.defineProperty(globalThis, key, { value, configurable: true });
    t.after(() => {
      if (prior) Object.defineProperty(globalThis, key, prior);
      else Reflect.deleteProperty(globalThis, key);
    });
  }
  const plan: PlaybackPlan = { end: 4, frames: [], voices: [], voicesAt: () => [] };
  const player = new Player(true);
  const playAndWait = async () => {
    player.play();
    assert.equal(player.read().soundLoading, true);
    await new Promise<void>((resolve, reject) => {
      const timeout = setTimeout(() => {
        unsubscribe();
        reject(new Error("Piano playback did not start"));
      }, 1000);
      const unsubscribe = player.subscribe(() => {
        if (player.read().mode !== "playing") return;
        clearTimeout(timeout);
        unsubscribe();
        resolve();
      });
    });
  };
  try {
    player.load(plan);
    assert.equal(context, undefined);
    await playAndWait();
    assert.equal(context!.resumeCalls, 1);
    context!.currentTime = 1;
    context!.interrupt();
    assert.equal(player.read().mode, "paused");
    const position = player.read().q;
    assert.ok(position > 0);
    await playAndWait();
    assert.equal(context!.resumeCalls, 2);
    assert.equal(player.read().q, position);
  } finally {
    player.dispose();
  }
});
