import { ReactNode, useLayoutEffect, useRef, useState } from "react";

// Categorical slots (dark-surface steps), validated on #10141c: adjacent CVD ΔE ≥ 10.1.
export const SERIES = ["#338ced", "#e76624", "#00a888", "#d28e05", "#e24d8b", "#0aac23", "#9887ef", "#eb6263"];
const GRID = "#262e3b";
const AXIS_TEXT = "#8590a2";

function niceTicks(min: number, max: number, count = 4) {
  if (min === max) {
    max = min + 1;
  }
  const span = max - min;
  const step0 = Math.pow(10, Math.floor(Math.log10(span / count)));
  const err = (count * step0) / span;
  const step = step0 * (err <= 0.15 ? 10 : err <= 0.35 ? 5 : err <= 0.75 ? 2 : 1);
  const lo = Math.floor(min / step) * step;
  const hi = Math.ceil(max / step) * step;
  const ticks = [];
  for (let v = lo; v <= hi + step / 2; v += step) ticks.push(+v.toFixed(10));
  return { lo, hi, ticks };
}

function useWidth(initial = 600) {
  const ref = useRef<HTMLDivElement>(null);
  const [w, setW] = useState(initial);
  useLayoutEffect(() => {
    if (!ref.current) return;
    setW(Math.max(200, ref.current.clientWidth));
    if (typeof ResizeObserver === "undefined") return;
    const ro = new ResizeObserver((e) => setW(Math.max(200, e[0].contentRect.width)));
    ro.observe(ref.current);
    return () => ro.disconnect();
  }, []);
  return [ref, w] as const;
}

function Tooltip({ x, y, children, width }: { x: number; y: number; children: ReactNode; width: number }) {
  const left = Math.min(Math.max(x + 12, 0), width - 190);
  return (
    <div className="pointer-events-none absolute z-10 w-[180px] rounded-md border border-ink-700 bg-ink-850 px-2.5 py-1.5 text-xs text-ink-200 shadow-lg" style={{ left, top: Math.max(0, y - 10) }}>
      {children}
    </div>
  );
}

export type Pt = { x: string; y: number | null; label?: string };

/** Single-series line over time with crosshair + tooltip. */
export function LineChart({ data, height = 180, color = SERIES[0], yLabel, format = (v: number) => String(Math.round(v)), refLine }: { data: Pt[]; height?: number; color?: string; yLabel?: string; format?: (v: number) => string; refLine?: { y: number; label: string } }) {
  const [ref, width] = useWidth();
  const [hover, setHover] = useState<number | null>(null);
  const pad = { l: 44, r: 12, t: 10, b: 24 };
  const vals = data.map((d) => d.y).filter((v): v is number => v != null);
  if (refLine) vals.push(refLine.y);
  const { lo, hi, ticks } = niceTicks(Math.min(...vals), Math.max(...vals));
  const iw = width - pad.l - pad.r;
  const ih = height - pad.t - pad.b;
  const X = (i: number) => pad.l + (data.length <= 1 ? iw / 2 : (i * iw) / (data.length - 1));
  const Y = (v: number) => pad.t + ih - ((v - lo) / (hi - lo || 1)) * ih;
  let path = "";
  data.forEach((d, i) => {
    if (d.y == null) return;
    path += `${path && data[i - 1]?.y != null ? "L" : "M"}${X(i).toFixed(1)},${Y(d.y).toFixed(1)}`;
  });
  const labelEvery = Math.ceil(data.length / Math.max(2, Math.floor(iw / 70)));
  return (
    <div ref={ref} className="relative w-full" onMouseLeave={() => setHover(null)}>
      <svg width={width} height={height} role="img" aria-label={yLabel ?? "line chart"}
        onMouseMove={(e) => {
          const r = (e.currentTarget as SVGSVGElement).getBoundingClientRect();
          const i = Math.round(((e.clientX - r.left - pad.l) / (iw || 1)) * (data.length - 1));
          setHover(i >= 0 && i < data.length ? i : null);
        }}>
        {ticks.map((t) => (
          <g key={t}>
            <line x1={pad.l} x2={width - pad.r} y1={Y(t)} y2={Y(t)} stroke={GRID} strokeWidth={1} />
            <text x={pad.l - 6} y={Y(t) + 3.5} textAnchor="end" fontSize={10} fill={AXIS_TEXT} className="tabular">{format(t)}</text>
          </g>
        ))}
        {refLine && (
          <g>
            <line x1={pad.l} x2={width - pad.r} y1={Y(refLine.y)} y2={Y(refLine.y)} stroke="#8590a2" strokeDasharray="4 4" strokeWidth={1} />
            <text x={width - pad.r} y={Y(refLine.y) - 4} textAnchor="end" fontSize={10} fill={AXIS_TEXT}>{refLine.label}</text>
          </g>
        )}
        {data.map((d, i) => i % labelEvery === 0 && (
          <text key={i} x={X(i)} y={height - 6} textAnchor="middle" fontSize={10} fill={AXIS_TEXT}>{d.label ?? d.x}</text>
        ))}
        <path d={path} fill="none" stroke={color} strokeWidth={2} strokeLinejoin="round" strokeLinecap="round" />
        {data.length <= 40 && data.map((d, i) => d.y != null && <circle key={i} cx={X(i)} cy={Y(d.y)} r={hover === i ? 4.5 : 3} fill={color} stroke="#10141c" strokeWidth={2} />)}
        {hover != null && <line x1={X(hover)} x2={X(hover)} y1={pad.t} y2={pad.t + ih} stroke="#5b6678" strokeWidth={1} />}
      </svg>
      {hover != null && data[hover] && (
        <Tooltip x={X(hover)} y={data[hover].y != null ? Y(data[hover].y!) : pad.t} width={width}>
          <div className="text-ink-400">{data[hover].label ?? data[hover].x}</div>
          <div className="font-mono text-ink-100">{data[hover].y == null ? "no data" : format(data[hover].y!)}{yLabel ? ` ${yLabel}` : ""}</div>
        </Tooltip>
      )}
    </div>
  );
}

/** Vertical bars (single series), per-bar hover. */
export function BarChart({ data, height = 160, color = SERIES[0], unit = "", format = (v: number) => String(Math.round(v)), target }: { data: Pt[]; height?: number; color?: string; unit?: string; format?: (v: number) => string; target?: number }) {
  const [ref, width] = useWidth();
  const [hover, setHover] = useState<number | null>(null);
  const pad = { l: 40, r: 8, t: 8, b: 22 };
  const max = Math.max(1, target ?? 0, ...data.map((d) => d.y ?? 0));
  const { hi, ticks } = niceTicks(0, max, 3);
  const iw = width - pad.l - pad.r;
  const ih = height - pad.t - pad.b;
  const slot = iw / Math.max(1, data.length);
  const bw = Math.max(2, Math.min(28, slot - 2));
  const Y = (v: number) => pad.t + ih - (v / (hi || 1)) * ih;
  const labelEvery = Math.ceil(data.length / Math.max(2, Math.floor(iw / 44)));
  return (
    <div ref={ref} className="relative w-full" onMouseLeave={() => setHover(null)}>
      <svg width={width} height={height} role="img" aria-label="bar chart">
        {ticks.map((t) => (
          <g key={t}>
            <line x1={pad.l} x2={width - pad.r} y1={Y(t)} y2={Y(t)} stroke={GRID} />
            <text x={pad.l - 6} y={Y(t) + 3.5} textAnchor="end" fontSize={10} fill={AXIS_TEXT}>{format(t)}</text>
          </g>
        ))}
        {target != null && <line x1={pad.l} x2={width - pad.r} y1={Y(target)} y2={Y(target)} stroke="#8590a2" strokeDasharray="4 4" />}
        {data.map((d, i) => {
          const x = pad.l + i * slot + (slot - bw) / 2;
          const v = d.y ?? 0;
          const h = Math.max(0, pad.t + ih - Y(v));
          const r = Math.min(4, bw / 2, h);
          const y0 = pad.t + ih;
          const p = h <= 0 ? "" : `M${x},${y0} V${y0 - h + r} Q${x},${y0 - h} ${x + r},${y0 - h} H${x + bw - r} Q${x + bw},${y0 - h} ${x + bw},${y0 - h + r} V${y0} Z`;
          return (
            <g key={i} onMouseEnter={() => setHover(i)}>
              <rect x={pad.l + i * slot} y={pad.t} width={slot} height={ih} fill="transparent" />
              {p && <path d={p} fill={color} opacity={hover == null || hover === i ? 1 : 0.55} />}
              {i % labelEvery === 0 && <text x={x + bw / 2} y={height - 6} textAnchor="middle" fontSize={10} fill={AXIS_TEXT}>{d.label ?? d.x}</text>}
            </g>
          );
        })}
      </svg>
      {hover != null && data[hover] && (
        <Tooltip x={pad.l + hover * slot + slot / 2} y={Y(data[hover].y ?? 0)} width={width}>
          <div className="text-ink-400">{data[hover].label ?? data[hover].x}</div>
          <div className="font-mono text-ink-100">{format(data[hover].y ?? 0)}{unit}</div>
        </Tooltip>
      )}
    </div>
  );
}

/** Horizontal meter rows (e.g. topic confidence). Text stays in text inks. */
export function MeterRows({ rows }: { rows: { key: string; label: ReactNode; value: number | null; detail?: ReactNode; tone?: string }[] }) {
  return (
    <div className="space-y-1.5">
      {rows.map((r) => (
        <div key={r.key} className="grid grid-cols-[minmax(110px,180px)_1fr_auto] items-center gap-3 text-xs" title={typeof r.detail === "string" ? r.detail : undefined}>
          <div className="truncate text-ink-300">{r.label}</div>
          <div className="h-2 rounded-full bg-ink-800">
            {r.value != null && <div className="h-2 rounded-full" style={{ width: `${Math.max(2, r.value * 100)}%`, background: r.tone ?? SERIES[0] }} />}
          </div>
          <div className="w-28 text-right font-mono tabular-nums text-ink-300">{r.detail}</div>
        </div>
      ))}
    </div>
  );
}

/** One horizontal stacked bar with legend (≤ 6 categories), 2px gaps between segments. */
export function StackBar({ parts, total }: { parts: { label: string; value: number }[]; total?: number }) {
  const sum = total ?? parts.reduce((a, b) => a + b.value, 0);
  const [hover, setHover] = useState<number | null>(null);
  if (!sum) return <div className="text-xs text-ink-500">No data</div>;
  return (
    <div>
      <div className="flex h-3 w-full gap-[2px] overflow-hidden rounded" onMouseLeave={() => setHover(null)}>
        {parts.map((p, i) => p.value > 0 && (
          <div key={p.label} onMouseEnter={() => setHover(i)} title={`${p.label}: ${p.value}`} style={{ width: `${(p.value / sum) * 100}%`, background: SERIES[i], opacity: hover == null || hover === i ? 1 : 0.5 }} />
        ))}
      </div>
      <div className="mt-2 flex flex-wrap gap-x-4 gap-y-1 text-xs text-ink-300">
        {parts.map((p, i) => (
          <span key={p.label} className="inline-flex items-center gap-1.5">
            <span className="inline-block h-2.5 w-2.5 rounded-sm" style={{ background: SERIES[i] }} />
            {p.label} <span className="font-mono text-ink-100">{p.value}</span>
          </span>
        ))}
      </div>
    </div>
  );
}

/** Daily heatmap (sequential, one hue) of minutes per day. */
export function DayHeat({ days, max = 300 }: { days: { date: string; minutes: number }[]; max?: number }) {
  const ramp = ["#1b212c", "#0f4a96", "#1b64be", "#2370cd", "#338ced", "#6aabf1"];
  return (
    <div className="flex flex-wrap gap-1">
      {days.map((d) => {
        const k = d.minutes <= 0 ? 0 : Math.min(5, 1 + Math.floor((d.minutes / max) * 5));
        return <div key={d.date} title={`${d.date}: ${d.minutes} focused min`} className="h-4 w-4 rounded-sm" style={{ background: ramp[k] }} />;
      })}
    </div>
  );
}

export function Sparkline({ values, width = 90, height = 24, color = SERIES[0] }: { values: number[]; width?: number; height?: number; color?: string }) {
  if (values.length < 2) return null;
  const mn = Math.min(...values), mx = Math.max(...values);
  const p = values.map((v, i) => `${i ? "L" : "M"}${((i / (values.length - 1)) * (width - 4) + 2).toFixed(1)},${(height - 2 - ((v - mn) / (mx - mn || 1)) * (height - 4)).toFixed(1)}`).join("");
  return <svg width={width} height={height} aria-hidden><path d={p} fill="none" stroke={color} strokeWidth={2} strokeLinecap="round" /></svg>;
}
