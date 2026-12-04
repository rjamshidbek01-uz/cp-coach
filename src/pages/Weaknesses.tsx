import { useState } from "react";
import { AlertTriangle, FileText, TrendingDown, TrendingUp } from "lucide-react";
import { mutate } from "../lib/api";
import { useQuery } from "../lib/hooks";
import { addDays, fmtDateTime, fmtDay, todayStr } from "../lib/format";
import { useRoute } from "../lib/router";
import { Badge, Button, Card, Empty, ErrorBox, Loading, Note, PageHeader, Select, Stat, Table, Tabs, Td, useAction } from "../components/ui";
import { DifficultyBadge, PlatformBadge, useProblemDrawer } from "../components/domain";
import { BarChart, MeterRows, SERIES, StackBar } from "../components/charts";
import { TqiDetail } from "./Analytics";

function WeaknessCard({ w, open }: { w: any; open: (id: number) => void }) {
  return (
    <Card>
      <div className="flex items-start gap-3">
        <AlertTriangle className="mt-0.5 h-5 w-5 shrink-0 text-amber-300" />
        <div className="min-w-0 flex-1 space-y-3">
          <div className="flex flex-wrap items-center gap-2">
            <h3 className="font-semibold text-ink-100">{w.title}</h3>
            <Badge>{w.category.replace(/_/g, " ")}</Badge>
            <Badge tone="neutral" title="Severity 0–1">severity {w.severity.toFixed(2)}</Badge>
            <Badge tone="neutral">n = {w.sample_size}</Badge>
            {w.trend && (w.trend.direction === "improving" ? <Badge tone="green"><TrendingDown className="h-3 w-3" /> improving</Badge> : w.trend.direction === "worsening" ? <Badge tone="red"><TrendingUp className="h-3 w-3" /> worsening</Badge> : <Badge>{w.trend.direction}</Badge>)}
          </div>
          <div>
            <div className="mb-1 text-xs font-medium uppercase tracking-wider text-ink-400">Evidence</div>
            <ul className="list-disc space-y-0.5 pl-5 text-sm text-ink-300">{w.evidence.map((e: string, i: number) => <li key={i}>{e}</li>)}</ul>
          </div>
          <div className="grid gap-3 md:grid-cols-2">
            <div><div className="mb-1 text-xs font-medium uppercase tracking-wider text-ink-400">Why it matters</div><p className="text-sm text-ink-300">{w.why_it_matters}</p></div>
            <div><div className="mb-1 text-xs font-medium uppercase tracking-wider text-ink-400">Strategy</div><p className="text-sm text-ink-300">{w.strategy}</p></div>
          </div>
          {w.practice?.length > 0 && (
            <div>
              <div className="mb-1 text-xs font-medium uppercase tracking-wider text-ink-400">Targeted practice</div>
              <ul className="space-y-1">
                {w.practice.map((p: any) => (
                  <li key={p.id} className="flex flex-wrap items-center gap-2 text-sm">
                    <button className="text-ink-100 hover:underline" onClick={() => open(p.id)}>{p.name}</button>
                    <PlatformBadge p={p.platform} /><DifficultyBadge p={p} />
                  </li>
                ))}
              </ul>
            </div>
          )}
        </div>
      </div>
    </Card>
  );
}

function Report({ r }: { r: any }) {
  const p = r.productivity;
  const hist = r.history ?? [];
  return (
    <div className="space-y-4">
      {r.partial_week && <Note>This week is still in progress; the report covers the days so far.</Note>}
      <Card title={`Week of ${fmtDay(r.week_start)} – ${fmtDay(r.week_end)}`} subtitle={`Generated ${fmtDateTime(r.generated_at)}`}>
        <p className="text-sm text-ink-200">{r.summary}</p>
        {r.data_sufficiency.length > 0 && <div className="mt-3 space-y-1">{r.data_sufficiency.map((s: string, i: number) => <Note key={i} tone="warn">{s}</Note>)}</div>}
      </Card>
      <div className="grid grid-cols-2 gap-4 lg:grid-cols-4">
        <Card><Stat label="Attempted" value={p.problems_attempted} /></Card>
        <Card><Stat label="Solved independently" value={p.solved_independently} hint={`of ${p.solved} solved`} tone={p.solved_independently ? "good" : undefined} /></Card>
        <Card><Stat label="Focused time" value={`${Math.round(p.focused_minutes / 60 * 10) / 10} h`} /></Card>
        <Card><Stat label="Sessions" value={`${p.sessions_completed}/${p.sessions_planned}`} hint={p.sessions_missed ? `${p.sessions_missed} missed` : undefined} /></Card>
      </div>
      <div className="grid gap-4 lg:grid-cols-2">
        <Card title="How problems were solved">
          <StackBar parts={[
            { label: "Independent", value: p.solved_independently }, { label: "After hints", value: p.solved_after_hints },
            { label: "After editorial", value: p.solved_after_editorial }, { label: "Judge-verified, assistance unknown", value: p.solved_judge_only_assistance_unknown },
          ]} />
        </Card>
        <Card title="Independent solves per week" subtitle={`Trend: ${r.independence_trend.direction}`}>
          {hist.length ? <BarChart data={hist.map((h: any) => ({ x: h.week, y: h.independent, label: h.week.slice(5) }))} height={130} /> : <div className="text-sm text-ink-400">No history.</div>}
          {r.independence_trend.note && <p className="mt-1 text-xs text-ink-500">{r.independence_trend.note}</p>}
        </Card>
      </div>
      <div className="grid gap-4 lg:grid-cols-3">
        <Card title="Strongest areas">{r.strongest.length ? <MeterRows rows={r.strongest.map((g: any) => ({ key: g.name, label: g.name, value: g.score, tone: SERIES[5], detail: `${Math.round(g.score * 100)}% · n=${g.n}` }))} /> : <div className="text-sm text-ink-400">Needs ≥ 4 attempts per area.</div>}</Card>
        <Card title="Weakest areas">{r.weakest.length ? <MeterRows rows={r.weakest.map((g: any) => ({ key: g.name, label: g.name, value: g.score, tone: SERIES[7], detail: `${Math.round(g.score * 100)}% · n=${g.n}` }))} /> : <div className="text-sm text-ink-400">Needs ≥ 4 attempts per area.</div>}</Card>
        <Card title="Notable">
          <dl className="space-y-2 text-sm">
            <div><dt className="text-xs text-ink-400">Biggest improvement</dt><dd>{r.biggest_improvement ? `${r.biggest_improvement.group} (+${Math.round(r.biggest_improvement.delta * 100)} pts)` : "Not enough data"}</dd></div>
            <div><dt className="text-xs text-ink-400">Most common mistake</dt><dd>{r.most_common_mistake ? `${r.most_common_mistake.category.replace(/_/g, " ")} (${r.most_common_mistake.count})` : "None recorded"}</dd></div>
            <div><dt className="text-xs text-ink-400">Recall</dt><dd>{r.recall.attempts ? `${r.recall.recalled}/${r.recall.attempts} recalled, ${r.recall.forgotten} forgotten` : "No recall sessions"}</dd></div>
            <div><dt className="text-xs text-ink-400">Contest decisions</dt><dd>{r.contest_decisions.this_week_avg != null ? `Execution ${Math.round(r.contest_decisions.this_week_avg)}${r.contest_decisions.previous_6_weeks_avg != null ? ` (prev. ${Math.round(r.contest_decisions.previous_6_weeks_avg)})` : ""}` : r.contest_decisions.note}</dd></div>
            <div><dt className="text-xs text-ink-400">Consistency</dt><dd>{Math.round(r.consistency.score)}% ({r.consistency.active_days}/{r.consistency.eligible_days} days)</dd></div>
          </dl>
        </Card>
      </div>
      {r.unusually_long.length > 0 && (
        <Card title="Problems that took much longer than expected" pad={false}>
          <Table head={["Problem", "Minutes", "Expected", "Outcome"]}>{r.unusually_long.map((x: any, i: number) => <tr key={i}><Td>{x.name}</Td><Td className="font-mono text-xs">{x.minutes}</Td><Td className="font-mono text-xs">{x.expected}</Td><Td>{x.outcome}</Td></tr>)}</Table>
        </Card>
      )}
      {r.prerequisite_limits.length > 0 && <Card title="Missing prerequisites limiting progress"><ul className="list-disc pl-5 text-sm">{r.prerequisite_limits.map((w: any) => <li key={w.key}>{w.title}</li>)}</ul></Card>}
      <Card title="Recommendations for next week">
        <ol className="space-y-3">
          {r.recommendations.map((x: any, i: number) => (
            <li key={i} className="text-sm"><div className="font-medium text-ink-100">{i + 1}. {x.priority}</div><div className="text-ink-300">{x.action}</div><div className="text-xs text-ink-500">Based on: {(x.based_on ?? []).join(" ")}</div></li>
          ))}
        </ol>
      </Card>
      <Card title="Training Quality Index"><TqiDetail tqi={r.tqi} /></Card>
    </div>
  );
}

function Reports() {
  const list = useQuery<any[]>("reports.list");
  const [week, setWeek] = useState<string>("");
  const sel = week || list.data?.[0]?.week_start || "";
  const rep = useQuery<any>(sel ? "reports.get" : null, { week: sel });
  const { run, busy } = useAction();
  const thisMonday = (() => { const d = new Date(todayStr() + "T00:00:00Z"); return addDays(todayStr(), -((d.getUTCDay() + 6) % 7)); })();
  return (
    <div className="space-y-4">
      <div className="flex flex-wrap items-center gap-2">
        <Select aria-label="Report week" value={sel} onChange={(e) => setWeek(e.target.value)} className="w-56">
          {!list.data?.length && <option value="">No reports yet</option>}
          {(list.data ?? []).map((r) => <option key={r.week_start} value={r.week_start}>Week of {fmtDay(r.week_start)}</option>)}
        </Select>
        <Button icon={<FileText className="h-4 w-4" />} busy={busy === "g"} onClick={async () => { const r: any = await run("g", () => mutate("reports.generate", { week_start: thisMonday }), "Report generated"); if (r) setWeek(r.week_start); }}>Generate this week (so far)</Button>
        <Button variant="ghost" busy={busy === "p"} onClick={async () => { const r: any = await run("p", () => mutate("reports.generate", { week_start: addDays(thisMonday, -7) }), "Report generated"); if (r) setWeek(r.week_start); }}>Generate last week</Button>
        <span className="text-xs text-ink-500">Last week's report is generated automatically on Monday.</span>
      </div>
      {rep.error && <ErrorBox error={rep.error} />}
      {!sel ? <Card><Empty title="No weekly reports yet">Reports use only your recorded data and say when the sample is too small to conclude anything.</Empty></Card> : rep.loading && !rep.data ? <Loading rows={8} /> : rep.data && <Report r={rep.data} />}
    </div>
  );
}

export default function Weaknesses() {
  const route = useRoute();
  const [tab, setTab] = useState<"weak" | "reports">((route.params.get("tab") as any) || "weak");
  const q = useQuery<any>(tab === "weak" ? "analytics.weaknesses" : null, { with_practice: true });
  const pd = useProblemDrawer();
  return (
    <div>
      <PageHeader title="Weaknesses & Reports" subtitle="Each weakness is backed by evidence and a minimum sample size" />
      <Tabs value={tab} onChange={setTab} tabs={[{ id: "weak", label: "Current weaknesses" }, { id: "reports", label: "Weekly reports" }]} />
      {tab === "weak" && (q.loading && !q.data ? <Loading rows={6} /> : q.error ? <ErrorBox error={q.error} /> : (
        <div className="space-y-4">
          {q.data.weaknesses.length === 0 && <Card><Empty title="No weakness has enough evidence yet">Weaknesses are reported only when the data supports them (at least 4 attempts in an area, or repeated mistakes). Keep recording attempts, mistakes and recalls.</Empty></Card>}
          {q.data.weaknesses.map((w: any) => <WeaknessCard key={w.key} w={w} open={pd.open} />)}
          {q.data.insufficient.length > 0 && (
            <Card title="Not enough data to conclude">
              <ul className="list-disc space-y-1 pl-5 text-sm text-ink-400">{q.data.insufficient.map((s: string, i: number) => <li key={i}>{s}</li>)}</ul>
            </Card>
          )}
        </div>
      ))}
      {tab === "reports" && <Reports />}
      {pd.drawer}
    </div>
  );
}
