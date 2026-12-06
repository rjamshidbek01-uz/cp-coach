import { describe, expect, it } from "vitest";
import { createActivityTracker } from "./activity";

describe("activity tracker", () => {
  it("never reports while the app is not in the foreground", () => {
    let sent = 0;
    const track = createActivityTracker({ send: () => sent++, isForeground: () => false, now: () => 0 });
    for (let i = 0; i < 100; i++) track();
    expect(sent).toBe(0);
  });

  it("throttles bursts of interaction to one report per minute", () => {
    let sent = 0;
    let t = 0;
    const track = createActivityTracker({ send: () => sent++, isForeground: () => true, now: () => t });
    for (let i = 0; i < 50; i++) { track(); t += 1000; } // 50 s of clicking
    expect(sent).toBe(1);
    t += 15_000;
    track();
    expect(sent).toBe(2);
  });

  it("reports again after the window regains the foreground", () => {
    let sent = 0;
    let fg = true;
    let t = 0;
    const track = createActivityTracker({ send: () => sent++, isForeground: () => fg, now: () => t });
    track();
    fg = false;
    t += 3_600_000;
    track();
    expect(sent).toBe(1);
    fg = true;
    track();
    expect(sent).toBe(2);
  });
});
