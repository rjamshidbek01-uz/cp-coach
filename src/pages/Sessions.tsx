import { useState } from "react";
import { ArrowLeft, Coffee, ExternalLink, Play, Plus, Timer } from "lucide-react";
import { mutate, openExternal } from "../lib/api";
import { useQuery } from "../lib/hooks";
import { fmtDateTime, fmtDuration, localInputToIso, platformName } from "../lib/format";
import { go, useRoute } from "../lib/router";
import { Badge, Button, Card, Confirm, Empty, ErrorBox, Field, Input, Loading, Note, PageHeader, Select, Table, Td, useAction } from "../components/ui";
import { useProblemDrawer } from "../components/domain";
import { ContestRunner } from "../components/contest";
import { TopicSelect } from "./Problems";
import { CompleteTaskModal, TaskRow } from "./Plan";

const TYPE_HELP: Record<string, string> = {
  topic: "A graded ladder of problems on one topic, with prerequisite revision when gaps are detected.",
  mixed: "Problems without topic labels: practise recognising the technique from the statement.",
  virtual: "A full past contest near your level that you have not touched, with timeline tracking.",
  tst_sim: "Olympiad-style problems (oj.uz / USACO first), 4–5 h, subtask scoring and post-contest analysis.",
  cf_prep: "Codeforces Div. 2 B–D pacing before a rated round.",
  upsolve: "Problems you attempted and did not solve.",
  revision: "Due active-recall items plus re-solving mistake-linked problems.",
};

function Generator({ onCreated }: { onCreated: (id: number) => void }) {
  const types = useQuery<any[]>("sessions.types");
  const [f, setF] = useState<any>({ session_type: "topic", topic: "", minutes: "", planned_start: "", problem_count: "", points_per_problem: "100" });
  const { run, busy } = useAction();
  const t = f.session_type;
  return (
    <Card title="Create a session">
      <div className="grid grid-cols-2 gap-3 md:grid-cols-4">
        <Field label="Type">{(id) => <Select id={id} value={t} onChange={(e) => setF({ ...f, session_type: e.target.value })}>{(types.data ?? []).map((x: any) => <option key={x.id} value={x.id}>{x.name}</option>)}</Select>}</Field>
        {t === "topic" && <Field label="Topic" hint="Empty = your weakest area">{(id) => <TopicSelect id={id} value={f.topic} onChange={(v) => setF({ ...f, topic: v })} />}</Field>}
        <Field label="Length (minutes)" hint={t === "tst_sim" ? "Default 300" : "Default from plan"}>{(id) => <Input id={id} type="number" min={30} value={f.minutes} onChange={(e) => setF({ ...f, minutes: e.target.value })} />}</Field>
        <Field label="Planned start (optional)">{(id) => <Input id={id} type="datetime-local" value={f.planned_start} onChange={(e) => setF({ ...f, planned_start: e.target.value })} />}</Field>
        {["topic", "tst_sim", "upsolve"].includes(t) && <Field label="Problems">{(id) => <Input id={id} type="number" min={2} max={5} value={f.problem_count} onChange={(e) => setF({ ...f, problem_count: e.target.value })} />}</Field>}
        {t === "tst_sim" && <Field label="Points per problem">{(id) => <Input id={id} type="number" value={f.points_per_problem} onChange={(e) => setF({ ...f, points_per_problem: e.target.value })} />}</Field>}
      </div>
      <p className="mt-2 text-xs text-ink-400">{TYPE_HELP[t]}</p>
      <div className="mt-3">
        <Button variant="primary" icon={<Plus className="h-4 w-4" />} busy={busy === "gen"} onClick={async () => {
          const r: any = await run("gen", () => mutate("sessions.generate", {
            session_type: t, topic: f.topic || null, minutes: f.minutes ? Number(f.minutes) : null, planned_start: localInputToIso(f.planned_start),
            problem_count: f.problem_count ? Number(f.problem_count) : null, points_per_problem: f.points_per_problem ? Number(f.points_per_problem) : null,
          }), "Session created");
          if (r) onCreated(r.id);
        }}>Generate session</Button>
      </div>
    </Card>
  );
}

function Detail({ id }: { id: number }) {
  const q = useQuery<any>("sessions.get", { id });
  const { run, busy } = useAction();
  const [completing, setCompleting] = useState<any>(null);
  const [del, setDel] = useState(false);
  const [evalRes, setEvalRes] = useState<any>(null);
  const pd = useProblemDrawer();
  if (q.loading && !q.data) return <Loading rows={6} />;
  if (q.error) return <ErrorBox error={q.error} />;
  const s = q.data;
  const contest = ["virtual", "tst_sim"].includes(s.session_type);
  return (
    <div className="space-y-4">
      <Button variant="ghost" size="sm" icon={<ArrowLeft className="h-3.5 w-3.5" />} onClick={() => go("sessions")}>All sessions</Button>
      <PageHeader title={s.title} subtitle={<>{s.planned_start ? fmtDateTime(s.planned_start) : "Unscheduled"} · {fmtDuration(s.planned_minutes)} · <Badge tone={s.status === "completed" ? "green" : s.status === "missed" ? "red" : s.status === "active" ? "blue" : "neutral"}>{s.status}</Badge></>}
        actions={<>
          {["planned", "missed"].includes(s.status) && <Button variant="primary" icon={<Play className="h-4 w-4" />} busy={busy === "start"} onClick={() => run("start", () => mutate("sessions.start", { id }), contest ? "Contest timer started" : "Session started")}>Start session</Button>}
          {s.status === "active" && !contest && <Button icon={<Timer className="h-4 w-4" />} onClick={async () => { const r = await run("f", () => mutate("focus.start", { session_id: id, label: s.title })); if (r) go("focus"); }}>Start focus timer</Button>}
          {s.status === "active" && <Button busy={busy === "done"} onClick={async () => { const r = await run("done", () => mutate("sessions.complete", { id })); if (r) setEvalRes((r as any).evaluation); }}>Complete session</Button>}
          {["planned", "missed"].includes(s.status) && <Button variant="ghost" onClick={() => run("c", () => mutate("sessions.cancel", { id }), "Session cancelled")}>Cancel</Button>}
          {["planned", "cancelled", "missed"].includes(s.status) && <Button variant="ghost" onClick={() => setDel(true)}>Delete</Button>}
        </>} />
      {evalRes && <Note>Completed {evalRes.tasks_completed}/{evalRes.tasks_total} tasks · {evalRes.solved} solved ({evalRes.independent} independently) · {evalRes.focused_minutes} focused minutes. {evalRes.note}</Note>}
      <div className="grid gap-4 lg:grid-cols-3">
        <Card title="Objective" className="lg:col-span-2">
          <p className="text-sm text-ink-200">{s.objective}</p>
          {(s.plan.notes ?? []).length > 0 && <ul className="mt-2 list-disc pl-5 text-xs text-ink-400">{s.plan.notes.map((n: string, i: number) => <li key={i}>{n}</li>)}</ul>}
        </Card>
        <Card title="Completion criteria">
          <ul className="space-y-1.5 text-sm text-ink-300">{s.completion_criteria.map((c: string, i: number) => <li key={i} className="flex gap-2"><span className="text-ink-500">{i + 1}.</span>{c}</li>)}</ul>
        </Card>
      </div>
      {contest && s.participation_id ? <ContestRunner id={s.participation_id} /> : (
        <Card title="Plan" pad={false}>
          <ol className="divide-y divide-ink-800">
            {s.plan.blocks.map((b: any, i: number) => (
              <li key={i} className="flex items-start gap-4 px-4 py-3">
                <div className="w-16 shrink-0 pt-0.5 font-mono text-xs text-ink-400">{b.minutes ? fmtDuration(b.minutes) : ""}</div>
                {b.kind === "problem" ? (
                  <div className="min-w-0 flex-1">
                    <div className="flex flex-wrap items-center gap-2">
                      {b.label && <span className="font-mono text-ink-400">{b.label}.</span>}
                      <button className="font-medium text-ink-100 hover:underline" onClick={() => b.problem_id && pd.open(b.problem_id)}>{b.title}</button>
                      <Badge>{platformName(b.platform)}</Badge>
                      {b.difficulty_label && <Badge>{b.difficulty_label}{b.rating && b.platform !== "codeforces" ? ` ≈${Math.round(b.rating)}` : ""}</Badge>}
                      {!b.hide_topics && (b.topics ?? []).slice(0, 3).map((t: string) => <Badge key={t}>{t}</Badge>)}
                      {b.hide_topics && <Badge tone="violet">topics hidden</Badge>}
                    </div>
                    {b.reason && <p className="mt-1 text-xs text-ink-400">{b.reason}</p>}
                  </div>
                ) : (
                  <div className="flex flex-1 items-center gap-2 text-sm text-ink-300">{b.kind === "break" && <Coffee className="h-4 w-4 text-ink-500" />}<span className="text-xs uppercase tracking-wider text-ink-500">{b.kind}</span> {b.title}</div>
                )}
                {b.url && <Button size="sm" variant="ghost" icon={<ExternalLink className="h-3.5 w-3.5" />} onClick={() => openExternal(b.url)}>Open</Button>}
              </li>
            ))}
          </ol>
        </Card>
      )}
      {contest && !s.participation_id && <Note>Start the session to begin the contest timer. Open the problems on their platforms and record events here as they happen.</Note>}
      {s.tasks.length > 0 && (
        <Card title="Tasks" pad={false}>
          <Table head={["Task", "When", "Time", "Status", ""]}>{s.tasks.map((t: any) => <TaskRow key={t.id} t={t} onComplete={setCompleting} />)}</Table>
        </Card>
      )}
      <CompleteTaskModal task={completing} onClose={() => setCompleting(null)} />
      <Confirm open={del} onClose={() => setDel(false)} title="Delete session?" confirmLabel={`Delete “${s.title}”`} body={<p>Its unstarted tasks are removed too. Completed work is kept.</p>} onConfirm={async () => { await mutate("sessions.delete", { id }); go("sessions"); }} />
      {pd.drawer}
    </div>
  );
}

export default function Sessions() {
  const route = useRoute();
  const id = route.params.get("id");
  const list = useQuery<any[]>(id ? null : "sessions.list", {});
  if (id) return <Detail id={Number(id)} />;
  const sessions = (list.data ?? []).slice().reverse();
  return (
    <div className="space-y-4">
      <PageHeader title="Sessions" subtitle="Topic, mixed, virtual contest, TST simulation, CF preparation, upsolving and revision" />
      <Generator onCreated={(nid) => go("sessions", { id: nid })} />
      <Card title="Sessions" pad={false}>
        {list.loading && !list.data ? <div className="p-4"><Loading /></div> : list.error ? <div className="p-4"><ErrorBox error={list.error} /></div> : !sessions.length ? <Empty title="No sessions yet">Generate one above, or plan your week from the Training Plan.</Empty> : (
          <Table head={["Session", "Planned", "Length", "Status"]}>
            {sessions.map((s) => (
              <tr key={s.id} className="cursor-pointer hover:bg-ink-850" onClick={() => go("sessions", { id: s.id })}>
                <Td><div className="text-ink-100">{s.title}</div><div className="max-w-xl truncate text-xs text-ink-500">{s.objective}</div></Td>
                <Td className="whitespace-nowrap text-xs text-ink-400">{s.planned_start ? fmtDateTime(s.planned_start) : "—"}</Td>
                <Td className="text-xs">{fmtDuration(s.planned_minutes)}</Td>
                <Td><Badge tone={s.status === "completed" ? "green" : s.status === "missed" ? "red" : s.status === "active" ? "blue" : "neutral"}>{s.status}</Badge></Td>
              </tr>
            ))}
          </Table>
        )}
      </Card>
    </div>
  );
}
