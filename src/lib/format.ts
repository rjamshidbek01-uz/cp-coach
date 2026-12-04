// All times are stored in UTC and displayed in the profile's offset (UTC+5 by default).
let OFFSET_MIN = 300;
let OFFSET_LABEL = "UTC+5";
export function setDisplayOffset(min: number) {
  OFFSET_MIN = min;
  const h = Math.trunc(Math.abs(min) / 60);
  const m = Math.abs(min) % 60;
  OFFSET_LABEL = `UTC${min >= 0 ? "+" : "−"}${h}${m ? ":" + String(m).padStart(2, "0") : ""}`;
}
export const tzLabel = () => OFFSET_LABEL;
export const offsetMin = () => OFFSET_MIN;

const pad = (n: number) => String(n).padStart(2, "0");
const DAYS = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
const MONTHS = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

/** A Date whose UTC fields equal the local wall clock in the display offset. */
export function shifted(iso: string | Date): Date {
  const t = typeof iso === "string" ? Date.parse(iso) : iso.getTime();
  return new Date(t + OFFSET_MIN * 60000);
}
export function fmtTime(iso?: string | null) {
  if (!iso) return "—";
  const d = shifted(iso);
  return `${pad(d.getUTCHours())}:${pad(d.getUTCMinutes())}`;
}
export function fmtDate(iso?: string | null) {
  if (!iso) return "—";
  const d = shifted(iso);
  return `${DAYS[d.getUTCDay()]} ${d.getUTCDate()} ${MONTHS[d.getUTCMonth()]}`;
}
export function fmtDateTime(iso?: string | null) {
  if (!iso) return "—";
  return `${fmtDate(iso)}, ${fmtTime(iso)}`;
}
export function fmtDay(ymd: string) {
  const d = new Date(ymd + "T00:00:00Z");
  return `${DAYS[d.getUTCDay()]} ${d.getUTCDate()} ${MONTHS[d.getUTCMonth()]}`;
}
/** Today's date (YYYY-MM-DD) in the display offset. */
export function todayStr(now = Date.now()) {
  const d = new Date(now + OFFSET_MIN * 60000);
  return d.toISOString().slice(0, 10);
}
export function addDays(ymd: string, n: number) {
  const d = new Date(ymd + "T00:00:00Z");
  d.setUTCDate(d.getUTCDate() + n);
  return d.toISOString().slice(0, 10);
}
/** Local date + "HH:MM" → UTC ISO string. */
export function localToIso(ymd: string, hm: string) {
  const [h, m] = hm.split(":").map(Number);
  const t = Date.parse(ymd + "T00:00:00Z") + (h * 60 + m - OFFSET_MIN) * 60000;
  return new Date(t).toISOString().replace(/\.\d{3}Z$/, "Z");
}
/** UTC ISO → value for <input type="datetime-local"> in the display offset. */
export function isoToLocalInput(iso?: string | null) {
  if (!iso) return "";
  return shifted(iso).toISOString().slice(0, 16);
}
export function localInputToIso(v: string) {
  if (!v) return null;
  const [d, t] = v.split("T");
  return localToIso(d, t || "00:00");
}
export function fmtDuration(minutes?: number | null) {
  if (minutes == null || isNaN(minutes)) return "—";
  const m = Math.round(minutes);
  if (m < 60) return `${m} min`;
  const h = Math.floor(m / 60);
  return m % 60 ? `${h} h ${m % 60} min` : `${h} h`;
}
export function fmtSeconds(s?: number | null) {
  if (s == null) return "—";
  const sign = s < 0 ? "-" : "";
  s = Math.abs(Math.floor(s));
  const h = Math.floor(s / 3600);
  const m = Math.floor((s % 3600) / 60);
  const sec = s % 60;
  return h ? `${sign}${h}:${pad(m)}:${pad(sec)}` : `${sign}${m}:${pad(sec)}`;
}
export function countdown(iso: string, now = Date.now()) {
  let s = Math.floor((Date.parse(iso) - now) / 1000);
  if (s <= 0) return "started";
  const d = Math.floor(s / 86400);
  s -= d * 86400;
  const h = Math.floor(s / 3600);
  const m = Math.floor((s % 3600) / 60);
  if (d > 0) return `${d}d ${h}h`;
  if (h > 0) return `${h}h ${m}m`;
  return `${m}m ${s % 60}s`;
}
export function relTime(iso?: string | null, now = Date.now()) {
  if (!iso) return "never";
  const s = Math.round((now - Date.parse(iso)) / 1000);
  const a = Math.abs(s);
  const f = a < 60 ? `${a}s` : a < 3600 ? `${Math.round(a / 60)} min` : a < 86400 ? `${Math.round(a / 3600)} h` : `${Math.round(a / 86400)} d`;
  return s >= 0 ? `${f} ago` : `in ${f}`;
}
export const pct = (v?: number | null, digits = 0) => (v == null ? "—" : `${(v * 100).toFixed(digits)}%`);
export const titleCase = (s: string) => s.replace(/_/g, " ").replace(/\b\w/g, (c) => c.toUpperCase());

export const PLATFORM_NAMES: Record<string, string> = {
  codeforces: "Codeforces", atcoder: "AtCoder", cses: "CSES", usaco: "USACO", dmoj: "DMOJ", "oj.uz": "oj.uz", robocontest: "RoboContest",
  codechef: "CodeChef", kattis: "Kattis", timus: "Timus", spoj: "SPOJ", electicode: "Electicode", polygon: "Polygon", clist: "CLIST", manual: "Manual",
};
export const platformName = (p?: string | null) => (p ? PLATFORM_NAMES[p] ?? p : "—");

export const ASSISTANCE_LABELS: Record<string, string> = {
  independent: "Independent", small_hint: "Small hint", multiple_hints: "Multiple hints", editorial: "Editorial", external_solution: "External solution", not_solved: "Not solved",
};
