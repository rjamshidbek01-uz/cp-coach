import { afterEach, describe, expect, it } from "vitest";
import { addDays, countdown, fmtDateTime, fmtDuration, fmtSeconds, fmtTime, isoToLocalInput, localInputToIso, localToIso, relTime, setDisplayOffset, todayStr, tzLabel } from "./format";

afterEach(() => setDisplayOffset(300));

describe("Uzbekistan time (UTC+5)", () => {
  it("shows UTC instants in local time", () => {
    setDisplayOffset(300);
    expect(tzLabel()).toBe("UTC+5");
    // Codeforces rounds at 14:35 UTC are 19:35 in Tashkent
    expect(fmtTime("2026-12-05T14:35:00Z")).toBe("19:35");
    expect(fmtDateTime("2026-12-05T20:00:00Z")).toBe("Sun 6 Dec, 01:00");
  });
  it("round-trips local input to UTC", () => {
    expect(localToIso("2026-12-05", "09:00")).toBe("2026-12-05T04:00:00Z");
    expect(localInputToIso("2026-12-05T02:30")).toBe("2026-12-04T21:30:00Z");
    expect(isoToLocalInput("2026-12-04T21:30:00Z")).toBe("2026-12-05T02:30");
    expect(localInputToIso("")).toBeNull();
  });
  it("uses the local date for 'today'", () => {
    // 20:00 UTC on 4 Dec is already 5 Dec in Tashkent
    expect(todayStr(Date.parse("2026-12-04T20:00:00Z"))).toBe("2026-12-05");
    expect(todayStr(Date.parse("2026-12-04T18:59:00Z"))).toBe("2026-12-04");
  });
  it("follows a changed profile offset", () => {
    setDisplayOffset(-330);
    expect(tzLabel()).toBe("UTC−5:30");
    expect(fmtTime("2026-12-05T14:35:00Z")).toBe("09:05");
  });
});

describe("durations", () => {
  it("formats", () => {
    expect(fmtSeconds(59)).toBe("0:59");
    expect(fmtSeconds(3725)).toBe("1:02:05");
    expect(fmtSeconds(null)).toBe("—");
    expect(fmtDuration(90)).toMatch(/1 h 30|1h 30/);
    expect(addDays("2026-12-31", 1)).toBe("2027-01-01");
  });
  it("counts down and describes relative time", () => {
    const now = Date.parse("2026-12-04T10:00:00Z");
    expect(countdown("2026-12-05T12:30:00Z", now)).toBe("1d 2h");
    expect(countdown("2026-12-04T10:45:10Z", now)).toBe("45m 10s");
    expect(countdown("2026-12-04T09:00:00Z", now)).toBe("started");
    expect(relTime("2026-12-04T09:00:00Z", now)).toBe("1 h ago");
    expect(relTime(null, now)).toBe("never");
  });
});
