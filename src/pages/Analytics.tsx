import { useState } from "react";
import { useQuery } from "../lib/hooks";
import { fmtDate, platformName } from "../lib/format";
import { Badge, Card, ErrorBox, Loading, Note, PageHeader, Stat, Table, Tabs, Td } from "../components/ui";
import { BarChart, LineChart, MeterRows, SERIES } from "../components/charts";

const LABEL_TONE: Record<string, any> = { strong: "green", solid: "blue", developing: "amber", weak: "red", "insufficient data": "neutral" };

export function TqiDetail({ tqi }: { tqi: any }) {
  const names: Record<string, string> = { independent: "Independent solving", retention: "Retention (recall)", progression: "Difficulty progression", coverage: "Topic coverage", contest: "Contest execution", reflection: "Reflection" };
  return (
    <div className="space-y-4">
      <div className="flex flex-wrap items-end gap-8">
        <Stat label="Training Quality Index" value={tqi.index != null ? Math.round(tqi.index) : "—"} hint={tqi.index == null ? "Not enough data yet: components covering at least half of the weight are needed" : `Last ${tqi.window_days} days`} />
        <Stat label="Consistency (separate)" value={`${Math.round(tqi.consistency.score)}%`} hint={`${tqi.consistency.active_days} active of ${tqi.consistency.eligible_days} eligible days`} />
      </div>
      <Table head={["Component", "Weight", "Value", "Sample", "How it is computed"]}>
        {Object.entries(tqi.components).map(([k, c]: any) => (
          <tr key={k}>
            <Td className="whitespace-nowrap text-ink-100">{names[k] ?? k}</Td>
            <Td className="font-mono text-xs">{tqi.weights[k]}</Td>
            <Td className="font-mono">{c.value != null && c.sufficient ? Math.round(c.value) : <Badge>excluded</Badge>}</Td>
            <Td className="font-mono text-xs">{c.sample_size}{!c.sufficient && <span className="ml-1 text-ink-500">(insufficient)</span>}</Td>
            <Td className="text-xs text-ink-400">{c.how}</Td>
          </tr>
        ))}
      </Table>
      <p className="text-xs text-ink-500">{tqi.formula} Consistency: {tqi.consistency.how} Weights are configurable in Settings.</p>
    </div>
  );
}

export default function Analytics() {
  const q = useQuery<any>("analytics.overview");
  const [tab, setTab] = useState<"overview" | "topics" | "tqi" | "calibration">("overview");
  if (q.loading && !q.data) return <Loading rows={8} />;
  if (q.error) return <ErrorBox error={q.error} onRetry={q.reload} />;
  const d = q.data;
  const ab = d.ability_estimate;
  const groups = [...d.groups].sort((a: any, b: any) => b.attempts - a.attempts);
  const totalFocus = d.daily_focus.reduce((a: number, x: any) => a + x.minutes, 0);
  return (
    <div>
      <PageHeader title="Analytics" subtitle="Computed only from what you recorded; small samples are labelled" />
      <Tabs value={tab} onChange={setTab} tabs={[{ id: "overview", label: "Overview" }, { id: "topics", label: "Topics" }, { id: "tqi", label: "Training Quality Index" }, { id: "calibration", label: "Difficulty calibration" }]} />
      {tab === "overview" && (
        <div className="space-y-4">
          <div className="grid grid-cols-2 gap-4 lg:grid-cols-4">
            <Card><Stat label="Ability estimate" value={Math.round(ab.value)} hint={ab.note} /></Card>
            <Card><Stat label="Rated attempts (90 d)" value={ab.sample_size} /></Card>
            <Card><Stat label="Focused (28 d)" value={`${Math.round(totalFocus / 60)} h`} hint={`${Math.round(totalFocus / 28)} min/day average`} /></Card>
            <Card><Stat label="TQI" value={d.tqi.index != null ? Math.round(d.tqi.index) : "—"} hint={`Consistency ${Math.round(d.tqi.consistency.score)}%`} /></Card>
          </div>
          <Card title="Focused minutes per day" subtitle="Only time inside focus sessions (work intervals); app uptime is not counted">
            {totalFocus === 0 ? <div className="text-sm text-ink-400">No focus sessions recorded in the last 28 days.</div> : (
              <BarChart data={d.daily_focus.map((x: any) => ({ x: x.date, y: x.minutes, label: x.date.slice(5) }))} unit=" min" />
            )}
          </Card>
          <Card title="Topic groups" subtitle="Recency- and difficulty-weighted independent-solve confidence">
            <MeterRows rows={groups.map((g: any) => ({
              key: g.key, label: g.name, value: g.attempts ? g.score : null,
              tone: g.label === "weak" ? SERIES[7] : g.label === "strong" ? SERIES[5] : SERIES[0],
              detail: g.attempts ? `${Math.round(g.score * 100)}% · n=${g.attempts}${g.attempts < 4 ? " (low)" : ""}` : "no data",
            }))} />
          </Card>
          {d.rating_history.length >= 2 && (
            <Card title="Codeforces rating">
              <LineChart data={d.rating_history.map((r: any) => ({ x: r.at, y: r.rating, label: fmtDate(r.at) }))} />
            </Card>
          )}
        </div>
      )}
      {tab === "topics" && (
        <Card pad={false}>
          <Table head={["Topic", "Assessment", "Confidence (95% CI)", "Attempts", "Independent", "Hinted", "Editorial", "Failed", "Avg rating"]}>
            {[...d.topics].filter((t: any) => t.attempts > 0).sort((a: any, b: any) => a.score - b.score).map((t: any) => (
              <tr key={t.key}>
                <Td className="text-ink-100">{t.name}</Td>
                <Td><Badge tone={LABEL_TONE[t.label]}>{t.label}</Badge></Td>
                <Td className="font-mono text-xs">{Math.round(t.score * 100)}% <span className="text-ink-500">({Math.round(t.ci_low * 100)}–{Math.round(t.ci_high * 100)})</span></Td>
                <Td className="font-mono text-xs">{t.attempts}</Td>
                <Td className="font-mono text-xs">{t.independent}</Td>
                <Td className="font-mono text-xs">{t.hinted}</Td>
                <Td className="font-mono text-xs">{t.editorial}</Td>
                <Td className="font-mono text-xs">{t.failed}</Td>
                <Td className="font-mono text-xs">{t.avg_rating ? Math.round(t.avg_rating) : "—"}</Td>
              </tr>
            ))}
          </Table>
          {!d.topics.some((t: any) => t.attempts > 0) && <div className="p-4"><Note>No attempts recorded yet. Log attempts or sync your submissions to see per-topic statistics.</Note></div>}
        </Card>
      )}
      {tab === "tqi" && <Card><TqiDetail tqi={d.tqi} /></Card>}
      {tab === "calibration" && (
        <Card pad={false} subtitle="How each platform's difficulty is mapped to the Codeforces scale, and how your results compare">
          <Table head={["Platform", "Mapping confidence", "Your attempts", "Personal offset"]}>
            {d.calibration.map((c: any) => (
              <tr key={c.platform}>
                <Td className="text-ink-100">{platformName(c.platform)}</Td>
                <Td className="font-mono text-xs">{c.mapping_confidence != null ? `${Math.round(c.mapping_confidence * 100)}%` : "—"}</Td>
                <Td className="font-mono text-xs">{c.your_attempts}</Td>
                <Td className="text-xs">{c.personal ? <span>{c.personal.suggested_offset > 0 ? "+" : ""}{Math.round(c.personal.suggested_offset)} · <span className="text-ink-400">{c.personal.interpretation} (suggested personal offset)</span></span> : <span className="text-ink-500">needs ≥ 8 rated attempts</span>}</Td>
              </tr>
            ))}
          </Table>
        </Card>
      )}
    </div>
  );
}
