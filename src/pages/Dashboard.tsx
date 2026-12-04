import { AlertTriangle, ArrowRight, CalendarClock, Flame, RefreshCw, Sparkles, Target } from "lucide-react";
import { useQuery, useNow } from "../lib/hooks";
import { countdown, fmtDate, fmtDateTime, fmtDuration, fmtTime, platformName, tzLabel } from "../lib/format";
import { go } from "../lib/router";
import { Badge, Button, Card, Empty, ErrorBox, Loading, Note, PageHeader, Progress, Stat } from "../components/ui";
import { DifficultyBadge, PlatformBadge, useProblemDrawer } from "../components/domain";
import { LineChart } from "../components/charts";

export function TqiCard({ tqi }: { tqi: any }) {
  return (
    <Card title="Training Quality Index" actions={<Button size="sm" variant="ghost" onClick={() => go("analytics")}>Details</Button>}>
      {tqi.index == null ? (
        <div className="text-sm text-ink-400">Not enough recorded data in the last {tqi.window_days} days. The index appears once components carrying at least half of the weight have a sufficient sample.</div>
      ) : (
        <Stat label={`Last ${tqi.window_days} days`} value={Math.round(tqi.index)} hint={`${Object.keys(tqi.components).length - tqi.excluded_for_insufficient_data.length} of ${Object.keys(tqi.components).length} components have enough data`} />
      )}
      <div className="mt-3 text-xs text-ink-400">Consistency (reported separately): <span className="font-mono text-ink-200">{Math.round(tqi.consistency.score)}%</span> · {tqi.consistency.active_days}/{tqi.consistency.eligible_days} days</div>
    </Card>
  );
}

export default function Dashboard() {
  const q = useQuery<any>("dashboard.get", {}, { refreshMs: 60000 });
  const now = useNow(30000);
  const pd = useProblemDrawer();
  if (q.loading && !q.data) return <Loading rows={8} />;
  if (q.error) return <ErrorBox error={q.error} onRetry={q.reload} />;
  const d = q.data;
  const t = d.today;
  const week = d.week;
  const tst = d.tst;
  const firstRun = d.catalogue_size === 0;
  return (
    <div className="space-y-5">
      <PageHeader title="Dashboard" subtitle={`${fmtDate(new Date().toISOString())} · times shown in ${tzLabel()}`}
        actions={<Button variant="ghost" size="sm" icon={<RefreshCw className="h-3.5 w-3.5" />} onClick={q.reload}>Refresh</Button>} />
      {firstRun && (
        <Card>
          <Empty title="No problems collected yet" icon={<Sparkles className="h-6 w-6" />} action={<Button variant="primary" onClick={() => go("sources")}>Open Sources & Sync</Button>}>
            Synchronise Codeforces, AtCoder, CSES, USACO and the other sources to build your local problem catalogue. Add your handles in Settings to import your solved problems.
          </Empty>
        </Card>
      )}
      {d.sync_problems.length > 0 && (
        <Note tone="warn">{d.sync_problems.map((s: any) => s.name).join(", ")} failed to synchronise recently. Other sources are unaffected. <button className="underline" onClick={() => go("sources")}>View source status</button></Note>
      )}
      {d.missed > 0 && <Note tone="warn">{d.missed} training session(s) were missed this week. <button className="underline" onClick={() => go("plan", { tab: "missed" })}>Review replanning suggestions</button> — nothing is moved automatically.</Note>}

      <div className="grid grid-cols-2 gap-4 lg:grid-cols-4">
        <Card><Stat label={tst.label ?? "Main target"} value={tst.days_left != null ? `${tst.days_left} d` : "—"} hint={tst.target_date ? `${tst.date_is_exact ? "" : "≈ "}${tst.target_date} · ${tst.tst_simulations_done} TST simulations done` : "Set the target date in Settings"} /></Card>
        <Card><Stat label="CF rating" value={d.rating.current ?? "—"} hint={`Target ${d.rating.target} · ${d.rating.target - d.rating.current > 0 ? `${d.rating.target - d.rating.current} to go` : "reached"}`} /></Card>
        <Card><Stat label="Streak" value={<span className="inline-flex items-center gap-1.5">{d.streak.days}<Flame className={d.streak.trained_today ? "h-5 w-5 text-amber-300" : "h-5 w-5 text-ink-600"} /></span>} hint={d.streak.trained_today ? "Trained today" : "Not yet today"} /></Card>
        <Card><Stat label="Recall due" value={d.reviews_due} hint={d.reviews_due ? <button className="underline" onClick={() => go("notebook", { tab: "recall" })}>Start recall</button> : "Nothing due"} /></Card>
      </div>

      <div className="grid gap-4 lg:grid-cols-3">
        <Card className="lg:col-span-2" title="Today" subtitle={`${fmtDuration(t.availability.training_minutes)} available for training${t.availability.has_timetable ? "" : " (profile estimate — no timetable yet)"}`}
          actions={<Button size="sm" onClick={() => go("plan")}>Open plan</Button>}>
          {t.overload.overloaded && <div className="mb-3"><Note tone="warn">Planned work ({t.overload.total} min) exceeds available time ({t.overload.available} min) by {t.overload.excess} min.</Note></div>}
          {t.sessions.length === 0 && t.tasks.length === 0 ? (
            <Empty title="Nothing planned for today" action={<Button variant="primary" onClick={() => go("plan")}>Plan this week</Button>}>Generate sessions from your available time, or create one from the Sessions page.</Empty>
          ) : (
            <ul className="divide-y divide-ink-800">
              {t.sessions.map((s: any) => (
                <li key={s.id} className="flex items-center gap-3 py-2.5">
                  <div className="w-14 font-mono text-sm text-ink-300">{fmtTime(s.planned_start)}</div>
                  <div className="min-w-0 flex-1">
                    <div className="truncate text-ink-100">{s.title}</div>
                    <div className="truncate text-xs text-ink-400">{s.objective}</div>
                  </div>
                  <Badge tone={s.status === "completed" ? "green" : s.status === "missed" ? "red" : s.status === "active" ? "blue" : "neutral"}>{s.status}</Badge>
                  <span className="w-16 text-right text-xs text-ink-400">{fmtDuration(s.planned_minutes)}</span>
                  <Button size="sm" variant="ghost" onClick={() => go("sessions", { id: s.id })} aria-label={`Open ${s.title}`}><ArrowRight className="h-3.5 w-3.5" /></Button>
                </li>
              ))}
              {t.tasks.filter((x: any) => !x.session_id).slice(0, 6).map((x: any) => (
                <li key={"t" + x.id} className="flex items-center gap-3 py-2 text-sm">
                  <div className="w-14 text-xs text-ink-500">task</div>
                  <div className="min-w-0 flex-1 truncate text-ink-200">{x.title}</div>
                  {x.deadline && <span className="text-xs text-ink-400">due {fmtDateTime(x.deadline)}</span>}
                </li>
              ))}
            </ul>
          )}
        </Card>

        <Card title="Next recommended problem" actions={<Button size="sm" variant="ghost" onClick={() => go("problems", { tab: "recommend" })}>More</Button>}>
          {d.next_problem ? (
            <div className="space-y-2">
              <button className="text-left text-base font-medium text-ink-100 hover:underline" onClick={() => pd.open(d.next_problem.id)}>{d.next_problem.name}</button>
              <div className="flex flex-wrap gap-1.5"><PlatformBadge p={d.next_problem.platform} /><DifficultyBadge p={d.next_problem} /><Badge>~{d.next_problem.est_minutes} min</Badge></div>
              <p className="text-xs leading-relaxed text-ink-400">{d.next_problem.reason}</p>
            </div>
          ) : <div className="text-sm text-ink-400">No candidates in the local catalogue yet.</div>}
        </Card>
      </div>

      <div className="grid gap-4 lg:grid-cols-3">
        <Card title="This week" subtitle={`from ${week.week_start}`}>
          <div className="space-y-3 text-sm">
            <div>
              <div className="mb-1 flex justify-between text-xs text-ink-400"><span>Focused time</span><span className="font-mono text-ink-200">{fmtDuration(week.focused_minutes)} / {fmtDuration(week.available_minutes)}</span></div>
              <Progress value={week.focused_minutes} max={Math.max(1, week.available_minutes)} />
            </div>
            <div>
              <div className="mb-1 flex justify-between text-xs text-ink-400"><span>Sessions</span><span className="font-mono text-ink-200">{week.sessions_completed} / {week.sessions_planned}</span></div>
              <Progress value={week.sessions_completed} max={Math.max(1, week.sessions_planned)} tone="sky" />
            </div>
            <div className="grid grid-cols-3 gap-2 pt-1">
              <Stat label="Attempted" value={week.problems_attempted} />
              <Stat label="Solved" value={week.solved} />
              <Stat label="Independent" value={week.solved_independently} tone={week.solved_independently ? "good" : undefined} />
            </div>
          </div>
        </Card>

        <Card title="Top weakness" actions={<Button size="sm" variant="ghost" onClick={() => go("weaknesses")}>All</Button>}>
          {d.top_weakness ? (
            <div className="space-y-2 text-sm">
              <div className="flex items-start gap-2"><AlertTriangle className="mt-0.5 h-4 w-4 shrink-0 text-amber-300" /><span className="font-medium text-ink-100">{d.top_weakness.title}</span></div>
              <ul className="list-disc space-y-0.5 pl-5 text-xs text-ink-400">{d.top_weakness.evidence.slice(0, 3).map((e: string, i: number) => <li key={i}>{e}</li>)}</ul>
              <div className="text-xs text-ink-500">Based on {d.top_weakness.sample_size} data points</div>
            </div>
          ) : (
            <div className="text-sm text-ink-400">{d.weakness_notes?.length ? d.weakness_notes[0] : "No weakness has enough evidence yet. Weaknesses are only reported once there is a sufficient sample."}</div>
          )}
        </Card>

        <TqiCard tqi={d.tqi} />
      </div>

      <div className="grid gap-4 lg:grid-cols-2">
        <Card title="Upcoming contests" subtitle={`in ${tzLabel()}`} actions={<Button size="sm" variant="ghost" onClick={() => go("contests")}>Calendar</Button>}>
          {d.contests.length === 0 ? <div className="text-sm text-ink-400">No upcoming contests in the local calendar. Synchronise contest sources.</div> : (
            <ul className="divide-y divide-ink-800">
              {d.contests.map((c: any) => (
                <li key={c.id} className="flex items-center gap-3 py-2 text-sm">
                  <CalendarClock className="h-4 w-4 shrink-0 text-ink-500" />
                  <div className="min-w-0 flex-1">
                    <div className="truncate text-ink-100">{c.name}</div>
                    <div className="text-xs text-ink-400">{platformName(c.platform)} · {fmtDateTime(c.start_time)}{!c.verified && <span className="ml-1 text-amber-300">· unverified</span>}</div>
                  </div>
                  <span className="font-mono text-xs text-ink-200">{countdown(c.start_time, now)}</span>
                </li>
              ))}
            </ul>
          )}
        </Card>
        <Card title="Codeforces rating" subtitle={d.rating.history.length ? "From your contest history" : undefined}>
          {d.rating.history.length >= 2 ? (
            <LineChart data={[...d.rating.history].reverse().map((r: any) => ({ x: r.at, y: r.rating, label: fmtDate(r.at) }))} refLine={{ y: d.rating.target, label: `Target ${d.rating.target}` }} />
          ) : (
            <div className="flex items-center gap-2 text-sm text-ink-400"><Target className="h-4 w-4" /> Add your Codeforces handle in Settings and sync to see rating history.</div>
          )}
        </Card>
      </div>
      {pd.drawer}
    </div>
  );
}
