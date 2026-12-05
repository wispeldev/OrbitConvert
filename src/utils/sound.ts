/**
 * Subtle Web Audio API synthesizer for OrbitConvert radial menu feedback.
 * All cues are gated by `enabled` and degrade silently if AudioContext is unavailable.
 */

let sharedCtx: AudioContext | null = null;
let lastHoverTickAt = 0;

function getAudioContext(): AudioContext | null {
  if (typeof window === "undefined") return null;
  const Ctor =
    window.AudioContext ||
    (window as unknown as { webkitAudioContext?: typeof AudioContext })
      .webkitAudioContext;
  if (!Ctor) return null;

  try {
    if (!sharedCtx) {
      sharedCtx = new Ctor();
    }
    if (sharedCtx.state === "suspended") {
      void sharedCtx.resume().catch(() => {});
    }
    return sharedCtx;
  } catch {
    return null;
  }
}

function playTone(
  ctx: AudioContext,
  options: {
    freqStart: number;
    freqEnd: number;
    duration: number;
    gainPeak: number;
    type?: OscillatorType;
    delay?: number;
  }
): void {
  const now = ctx.currentTime + (options.delay ?? 0);
  const osc = ctx.createOscillator();
  const gain = ctx.createGain();

  osc.type = options.type ?? "sine";
  osc.frequency.setValueAtTime(options.freqStart, now);
  osc.frequency.exponentialRampToValueAtTime(
    Math.max(20, options.freqEnd),
    now + options.duration
  );

  gain.gain.setValueAtTime(0.0001, now);
  gain.gain.linearRampToValueAtTime(options.gainPeak, now + 0.008);
  gain.gain.exponentialRampToValueAtTime(0.0001, now + options.duration);

  osc.connect(gain);
  gain.connect(ctx.destination);

  osc.start(now);
  osc.stop(now + options.duration + 0.015);
}

/** Crystalline bloom cue when radial wheel opens. */
export function playOpenSound(enabled = true): void {
  if (!enabled) return;
  try {
    const ctx = getAudioContext();
    if (!ctx) return;
    playTone(ctx, {
      freqStart: 420,
      freqEnd: 660,
      duration: 0.11,
      gainPeak: 0.04,
      type: "sine",
    });
    playTone(ctx, {
      freqStart: 660,
      freqEnd: 880,
      duration: 0.12,
      gainPeak: 0.025,
      type: "triangle",
      delay: 0.035,
    });
  } catch {
    // Ignore Web Audio failures
  }
}

/** Crisp, throttled mechanical-glass tick when hovering a new slice. */
export function playHoverTick(enabled = true): void {
  if (!enabled) return;
  const nowMs = performance.now();
  if (nowMs - lastHoverTickAt < 35) return;
  lastHoverTickAt = nowMs;

  try {
    const ctx = getAudioContext();
    if (!ctx) return;
    playTone(ctx, {
      freqStart: 920,
      freqEnd: 680,
      duration: 0.028,
      gainPeak: 0.022,
      type: "sine",
    });
  } catch {
    // Ignore Web Audio failures
  }
}

/** Confirmatory two-note glass chime when triggering a conversion. */
export function playSelectSound(enabled = true): void {
  if (!enabled) return;
  try {
    const ctx = getAudioContext();
    if (!ctx) return;
    playTone(ctx, {
      freqStart: 587.33, // D5
      freqEnd: 659.25, // E5
      duration: 0.075,
      gainPeak: 0.05,
      type: "sine",
    });
    playTone(ctx, {
      freqStart: 880, // A5
      freqEnd: 1046.5, // C6
      duration: 0.13,
      gainPeak: 0.045,
      type: "triangle",
      delay: 0.045,
    });
  } catch {
    // Ignore Web Audio failures
  }
}

/** Soft descending fade when dismissing the radial wheel. */
export function playDismissSound(enabled = true): void {
  if (!enabled) return;
  try {
    const ctx = getAudioContext();
    if (!ctx) return;
    playTone(ctx, {
      freqStart: 440,
      freqEnd: 240,
      duration: 0.09,
      gainPeak: 0.03,
      type: "sine",
    });
  } catch {
    // Ignore Web Audio failures
  }
}
