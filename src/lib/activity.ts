/**
 * Reports real user interaction for the opt-in "active session" metric.
 *
 * - Only a pointer press, key press or wheel scroll counts. Rendering, timers,
 *   data refreshes and React updates never call this.
 * - Nothing is reported while the page is hidden or the window lacks focus. On
 *   the desktop the Rust shell re-checks the real window state as well.
 * - At most one report per `throttleMs`; the Rust core turns these into a new
 *   `app_session_started` only after 30 minutes without interaction.
 */
export interface TrackerOptions {
  send: () => void;
  isForeground: () => boolean;
  now?: () => number;
  throttleMs?: number;
}

export function createActivityTracker({ send, isForeground, now = Date.now, throttleMs = 60_000 }: TrackerOptions) {
  let last = -Infinity;
  return function onInteraction() {
    if (!isForeground()) return false;
    const t = now();
    if (t - last < throttleMs) return false;
    last = t;
    send();
    return true;
  };
}

export const INTERACTION_EVENTS = ["pointerdown", "keydown", "wheel"] as const;

export function documentInForeground(): boolean {
  return typeof document !== "undefined" && document.visibilityState === "visible" && document.hasFocus();
}
