// A short, quiet chime for a finished task (Settings > Notifications, off
// by default). Made with Web Audio, so there is no sound file to ship.

let context: AudioContext | null = null;

function chime(): void {
  try {
    context ??= new AudioContext();
    const ctx = context;
    void ctx.resume();
    const start = ctx.currentTime + 0.01;
    // Two soft notes a fifth apart, each fading out.
    for (const [offset, frequency] of [
      [0, 660],
      [0.12, 990],
    ] as const) {
      const tone = ctx.createOscillator();
      const gain = ctx.createGain();
      tone.type = "sine";
      tone.frequency.value = frequency;
      gain.gain.setValueAtTime(0.0001, start + offset);
      gain.gain.exponentialRampToValueAtTime(0.08, start + offset + 0.02);
      gain.gain.exponentialRampToValueAtTime(0.0001, start + offset + 0.35);
      tone.connect(gain).connect(ctx.destination);
      tone.start(start + offset);
      tone.stop(start + offset + 0.4);
    }
  } catch {
    // No audio here (a test page, a blocked context): silence is fine.
  }
}

/** The chime; tests replace `play`. */
export const doneSound = { play: chime };
