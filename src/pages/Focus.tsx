import { useEffect, useState } from "react";
import { Coffee, Play, Square, Timer } from "lucide-react";
import { call, mutate } from "../lib/api";
import { useNow, useQuery } from "../lib/hooks";
import { fmtDateTime, fmtSeconds } from "../lib/format";
import { useRoute } from "../lib/router";
import { Badge, Button, Card, Checkbox, Empty, ErrorBox, Field, Input, Loading, Modal, Note, PageHeader, Progress, Select, Stat, Table, Td, Textarea, useAction } from "../components/ui";
import { BarChart } from "../components/charts";

function Ring({ value, label, sub, tone }: { value: number; label: string; sub: string; tone: string }) {
  const r = 88, c = 2 * Math.PI * r;
  return (
    <div className="relative h-52 w-52">
      <svg viewBox="0 0 200 200" className="h-full w-full -rotate-90" aria-hidden>
        <circle cx={100} cy={100} r={r} fill="none" stroke="#1f2733" strokeWidth={8} />
        <circle cx={100} cy={100} r={r} fill="none" stroke={tone} strokeWidth={8} strokeLinecap="round" strokeDasharray={c} strokeDashoffset={c * (1 - Math.min(1, Math.max(0, value)))} style={{ transition: "stroke-dashoffset 1s linear" }} />
      </svg>
      <div className="absolute inset-0 flex flex-col items-center justify-center">
        <div className="font-mono text-4xl tabular-nums text-ink-50">{label}</div>
        <div className="mt-1 text-xs text-ink-400">{sub}</div>
      </div>
    </div>
  );
}

function Active({ s }: { s: any }) {
  const now = useNow(1000);
  const [fetchedAt, setFetchedAt] = useState(() => Date.now());
  useEffect(() => setFetchedAt(Date.now()), [s]);
  const [stopping, setStopping] = useState(false);
  const [notes, setNotes] = useState("");
  const { run, busy } = useAction();
  useEffect(() => {
    // Keep the session alive while this page is open (the desktop app also does this from the tray loop).
    const t = setInterval(() => call("focus.heartbeat").catch(() => {}), 60_000);
    return () => clearInterval(t);
  }, []);
  const elapsed = Math.max(0, Math.floor((now - fetchedAt) / 1000));
  const working = s.state === "work";
  const cur = (s.current_interval_seconds ?? 0) + elapsed;
  const focused = s.focused_seconds + (working ? elapsed : 0);
  const target = (working ? s.work_minutes : s.break_minutes) * 60;
  const remaining = target - cur;
  return (
    <Card>
      <div className="flex flex-col items-center gap-6 py-4 md:flex-row md:items-center md:justify-center md:gap-12">
        <Ring value={cur / target} tone={working ? "#34d399" : "#60a5fa"} label={fmtSeconds(Math.abs(remaining))} sub={working ? (remaining >= 0 ? "until break" : "past planned break") : remaining >= 0 ? "break left" : "break over"} />
        <div className="space-y-4">
          <div>
            <div className="flex items-center gap-2"><Badge tone={working ? "green" : "blue"}>{working ? "Working" : "On break"}</Badge>{s.suppress_notifications && working && <Badge>Notifications held</Badge>}</div>
            <h2 className="mt-2 text-xl font-semibold text-ink-50">{s.label}</h2>
            <div className="text-xs text-ink-400">Started {fmtDateTime(s.started_at)}</div>
          </div>
          <div className="grid grid-cols-3 gap-6">
            <Stat label="Focused" value={fmtSeconds(focused)} />
            <Stat label="Breaks" value={fmtSeconds(s.break_seconds + (working ? 0 : elapsed))} />
            <Stat label="Interrupted" value={fmtSeconds(s.interrupted_seconds)} hint="Sleep / app closed" />
          </div>
          {working && remaining < 0 && <Note>You planned a break {Math.round(-remaining / 60)} min ago. Short breaks keep long sessions productive.</Note>}
          <div className="flex flex-wrap gap-2">
            {working ? <Button icon={<Coffee className="h-4 w-4" />} busy={busy === "b"} onClick={() => run("b", () => mutate("focus.break"))}>Take a break</Button>
              : <Button variant="primary" icon={<Play className="h-4 w-4" />} busy={busy === "r"} onClick={() => run("r", () => mutate("focus.resume"))}>Resume work</Button>}
            <Button variant="ghost" icon={<Square className="h-4 w-4" />} onClick={() => setStopping(true)}>Stop session</Button>
          </div>
        </div>
      </div>
      <Modal open={stopping} onClose={() => setStopping(false)} title="End focus session"
        footer={<><Button variant="ghost" onClick={() => setStopping(false)}>Keep going</Button><Button variant="primary" busy={busy === "s"} onClick={async () => { const r = await run("s", () => mutate("focus.stop", { notes: notes || null }), (x: any) => `Session saved: ${fmtSeconds(x.focused_seconds)} focused`); if (r) setStopping(false); }}>End session</Button></>}>
        <Field label="Notes (optional)" hint="What you worked on, what distracted you">{(id) => <Textarea id={id} rows={3} value={notes} onChange={(e) => setNotes(e.target.value)} />}</Field>
      </Modal>
    </Card>
  );
}

function StartForm() {
  const route = useRoute();
  const tasks = useQuery<any[]>("tasks.list", { limit: 100 });
  const [f, setF] = useState({ label: route.params.get("label") ?? "", task_id: route.params.get("task") ?? "", work_minutes: "50", break_minutes: "10", suppress: true });
  const { run, busy } = useAction();
  return (
    <Card title="Start a focus session" subtitle="Only time inside work intervals counts as focused time. App uptime is never counted.">
      <div className="grid gap-3 md:grid-cols-4">
        <Field label="What are you working on?" className="md:col-span-2">{(id) => <Input id={id} value={f.label} onChange={(e) => setF({ ...f, label: e.target.value })} placeholder="e.g. Segment tree beats practice" />}</Field>
        <Field label="Work interval (min)">{(id) => <Input id={id} type="number" min={5} max={180} value={f.work_minutes} onChange={(e) => setF({ ...f, work_minutes: e.target.value })} />}</Field>
        <Field label="Break (min)">{(id) => <Input id={id} type="number" min={1} max={60} value={f.break_minutes} onChange={(e) => setF({ ...f, break_minutes: e.target.value })} />}</Field>
        <Field label="Link to a task (optional)" className="md:col-span-2">{(id) => <Select id={id} value={f.task_id} onChange={(e) => setF({ ...f, task_id: e.target.value })}><option value="">No task</option>{(tasks.data ?? []).filter((t) => ["not_started", "in_progress", "rescheduled"].includes(t.status)).map((t) => <option key={t.id} value={t.id}>{t.title}</option>)}</Select>}</Field>
        <div className="flex items-end md:col-span-2"><Checkbox checked={f.suppress} onChange={(v) => setF({ ...f, suppress: v })} label="Hold non-urgent notifications while working" hint="Contest reminders within an hour still come through" /></div>
      </div>
      <div className="mt-4">
        <Button variant="primary" icon={<Timer className="h-4 w-4" />} busy={busy === "go"} onClick={() => {
          const task = tasks.data?.find((t) => String(t.id) === f.task_id);
          return run("go", () => mutate("focus.start", { label: f.label || task?.title || "Focus session", task_id: f.task_id ? Number(f.task_id) : null, problem_id: task?.problem_id ?? null, work_minutes: Number(f.work_minutes) || 50, break_minutes: Number(f.break_minutes) || 10, suppress_notifications: f.suppress }));
        }}>Start focusing</Button>
      </div>
    </Card>
  );
}

function History() {
  const q = useQuery<any[]>("focus.history", { limit: 60 });
  const daily = useQuery<any>("analytics.overview");
  if (q.loading && !q.data) return <Loading rows={4} />;
  if (q.error) return <ErrorBox error={q.error} />;
  const done = (q.data ?? []).filter((s) => !s.active);
  const d = daily.data?.daily_focus ?? [];
  const week = d.slice(-7).reduce((a: number, x: any) => a + x.minutes, 0);
  return (
    <div className="space-y-4">
      <div className="grid gap-4 lg:grid-cols-[1fr_2fr]">
        <Card>
          <div className="grid grid-cols-2 gap-4">
            <Stat label="Focused, last 7 days" value={`${Math.floor(week / 60)} h ${week % 60} min`} />
            <Stat label="Sessions recorded" value={done.length} />
          </div>
          {done.length > 0 && (() => { const tot = done.reduce((a, s) => a + s.wall_seconds, 0), foc = done.reduce((a, s) => a + s.focused_seconds, 0); return <div className="mt-4"><div className="mb-1 flex justify-between text-xs text-ink-400"><span>Focused share of session time</span><span>{tot ? Math.round((foc / tot) * 100) : 0}%</span></div><Progress value={tot ? foc / tot : 0} /></div>; })()}
        </Card>
        <Card title="Focused minutes per day (28 days)">{d.some((x: any) => x.minutes > 0) ? <BarChart data={d.map((x: any) => ({ x: x.date, y: x.minutes, label: x.date.slice(5) }))} unit=" min" height={140} /> : <p className="text-sm text-ink-400">No focused time yet.</p>}</Card>
      </div>
      <Card title="Sessions" pad={false}>
        {!done.length ? <Empty title="No finished focus sessions">Start one above, from a task, or from the tray menu.</Empty> : (
          <Table head={["Session", "Started", "Focused", "Breaks", "Interrupted", "Total"]}>
            {done.map((s) => (
              <tr key={s.id}>
                <Td className="text-ink-100">{s.label}</Td>
                <Td className="text-xs text-ink-400">{fmtDateTime(s.started_at)}</Td>
                <Td className="font-mono text-xs text-emerald-300">{fmtSeconds(s.focused_seconds)}</Td>
                <Td className="font-mono text-xs">{fmtSeconds(s.break_seconds)}</Td>
                <Td className="font-mono text-xs">{s.interrupted_seconds ? fmtSeconds(s.interrupted_seconds) : "—"}</Td>
                <Td className="font-mono text-xs text-ink-400">{fmtSeconds(s.wall_seconds)}</Td>
              </tr>
            ))}
          </Table>
        )}
      </Card>
    </div>
  );
}

export default function Focus() {
  const st = useQuery<any>("focus.status", {}, { refreshMs: 30_000 });
  return (
    <div className="space-y-4">
      <PageHeader title="Focus Mode" subtitle="A work/break timer whose time is tracked separately from how long the app is open" />
      {st.loading && !st.data ? <Loading rows={3} /> : st.error ? <ErrorBox error={st.error} /> : st.data.active ? <Active key={`${st.data.id}-${st.data.state}`} s={st.data} /> : <StartForm />}
      <History />
    </div>
  );
}
