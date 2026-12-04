import { useState } from "react";
import { CalendarPlus, CheckCircle2, Plus, Trash2 } from "lucide-react";
import { mutate, openExternal } from "../lib/api";
import { useLocalState, useQuery } from "../lib/hooks";
import { addDays, ASSISTANCE_LABELS, fmtDateTime, fmtDay, fmtDuration, fmtTime, isoToLocalInput, localInputToIso, localToIso, shifted, todayStr } from "../lib/format";
import { go, useRoute } from "../lib/router";
import { Badge, Button, Card, Confirm, Empty, ErrorBox, Field, IconButton, Input, Loading, Modal, Note, PageHeader, Select, Table, Tabs, Td, Textarea, useAction } from "../components/ui";
import { ASSISTANCE } from "../components/domain";

const KIND_NAMES: Record<string, string> = {
  solve: "Solve problem", review_topic: "Review topic", read_concept: "Read concept", usaco_module: "USACO Guide module", contest: "Contest",
  upsolve: "Upsolve", virtual_contest: "Virtual contest", review_mistakes: "Review mistakes", custom: "Custom",
};
const EVIDENCE: Record<string, { label: string; tone: any; title: string }> = {
  judge_verified: { label: "Judge-verified", tone: "green", title: "An accepted submission was found on the judge" },
  contest_recorded: { label: "Contest recorded", tone: "green", title: "A finished contest participation was recorded" },
  focus_tracked: { label: "Focus-tracked", tone: "blue", title: "At least 10 focused minutes were tracked on this task" },
  self_reported: { label: "Self-reported", tone: "neutral", title: "Completed by your own report; not verified" },
};

export function CompleteTaskModal({ task, onClose }: { task: any | null; onClose: () => void }) {
  const cats = useQuery<any[]>("notebook.categories");
  const [f, setF] = useState<any>({ solved: "yes", actual_minutes: "", attempts: "", assistance: "independent", confidence: "3", learned: "", mistake_category: "" });
  const [err, setErr] = useState<any>(null);
  const [busy, setBusy] = useState(false);
  if (!task) return null;
  const isSolve = ["solve", "upsolve"].includes(task.kind);
  const needsLearned = ["review_topic", "read_concept", "usaco_module", "review_mistakes"].includes(task.kind);
  const set = (k: string) => (e: any) => setF({ ...f, [k]: e.target.value });
  return (
    <Modal open onClose={onClose} title={`Complete: ${task.title}`}
      footer={<><Button variant="ghost" onClick={onClose}>Cancel</Button><Button variant="primary" busy={busy} onClick={async () => {
        setBusy(true); setErr(null);
        try {
          await mutate("tasks.complete", {
            task_id: task.id, actual_minutes: f.actual_minutes ? Number(f.actual_minutes) : null, attempts: f.attempts ? Number(f.attempts) : null,
            assistance: isSolve && f.solved === "yes" ? f.assistance : null, confidence: Number(f.confidence), learned: f.learned || null,
            solved: isSolve ? f.solved === "yes" : null, mistake_category: f.mistake_category || null,
          });
          onClose();
        } catch (e) { setErr(e); } finally { setBusy(false); }
      }}>Complete task</Button></>}>
      <div className="grid grid-cols-2 gap-3">
        {isSolve && <Field label="Did you solve it?">{(id) => <Select id={id} value={f.solved} onChange={set("solved")}><option value="yes">Yes</option><option value="no">No</option></Select>}</Field>}
        <Field label="Time spent (minutes)">{(id) => <Input id={id} type="number" min={1} value={f.actual_minutes} onChange={set("actual_minutes")} />}</Field>
        {isSolve && <Field label="Submissions / attempts">{(id) => <Input id={id} type="number" min={0} value={f.attempts} onChange={set("attempts")} />}</Field>}
        {isSolve && f.solved === "yes" && <Field label="Assistance used" hint="Recorded hints / editorial views raise this automatically.">{(id) => <Select id={id} value={f.assistance} onChange={set("assistance")}>{ASSISTANCE.map((a) => <option key={a} value={a}>{ASSISTANCE_LABELS[a]}</option>)}</Select>}</Field>}
        <Field label="Confidence (1–5)">{(id) => <Select id={id} value={f.confidence} onChange={set("confidence")}>{[1, 2, 3, 4, 5].map((n) => <option key={n}>{n}</option>)}</Select>}</Field>
        {isSolve && f.solved === "no" && <Field label="Main difficulty">{(id) => <Select id={id} value={f.mistake_category} onChange={set("mistake_category")}><option value="">—</option>{(cats.data ?? []).map((c) => <option key={c.id} value={c.id}>{c.name}</option>)}</Select>}</Field>}
        <Field label={needsLearned ? "What did you learn? *" : "What did you learn?"} className="col-span-2">{(id) => <Textarea id={id} value={f.learned} onChange={set("learned")} />}</Field>
      </div>
      <div className="mt-3"><Note>Completion is labelled by its evidence: judge-verified (accepted submission synced), contest recorded, focus-tracked (≥10 focused min on this task), or self-reported.</Note></div>
      <div className="mt-3"><ErrorBox error={err} /></div>
    </Modal>
  );
}

function TaskModal({ open, onClose, task }: { open: boolean; onClose: () => void; task?: any }) {
  const [f, setF] = useState<any>(() => ({ title: task?.title ?? "", kind: task?.kind ?? "custom", priority: String(task?.priority ?? 2), est_minutes: task?.est_minutes ?? "", deadline: isoToLocalInput(task?.deadline), description: task?.description ?? "", links: (task?.links ?? []).join("\n") }));
  const { run, busy } = useAction();
  const set = (k: string) => (e: any) => setF({ ...f, [k]: e.target.value });
  return (
    <Modal open={open} onClose={onClose} title={task ? "Edit task" : "New task"}
      footer={<><Button variant="ghost" onClick={onClose}>Cancel</Button><Button variant="primary" busy={!!busy} disabled={!f.title.trim()} onClick={async () => {
        const r = await run("save", () => mutate("tasks.save", { id: task?.id, problem_id: task?.problem_id, session_id: task?.session_id, title: f.title, kind: f.kind, priority: Number(f.priority), est_minutes: f.est_minutes ? Number(f.est_minutes) : null, deadline: localInputToIso(f.deadline), description: f.description || null, links: f.links.split("\n").map((s: string) => s.trim()).filter(Boolean) }), "Task saved");
        if (r) onClose();
      }}>Save task</Button></>}>
      <div className="grid grid-cols-2 gap-3">
        <Field label="Title *" className="col-span-2">{(id) => <Input id={id} value={f.title} onChange={set("title")} />}</Field>
        <Field label="Type">{(id) => <Select id={id} value={f.kind} onChange={set("kind")}>{Object.entries(KIND_NAMES).filter(([k]) => task?.problem_id || !["solve", "upsolve"].includes(k)).map(([k, v]) => <option key={k} value={k}>{v}</option>)}</Select>}</Field>
        <Field label="Priority">{(id) => <Select id={id} value={f.priority} onChange={set("priority")}><option value="1">Low</option><option value="2">Normal</option><option value="3">High</option><option value="4">Critical</option></Select>}</Field>
        <Field label="Estimated minutes">{(id) => <Input id={id} type="number" min={5} value={f.est_minutes} onChange={set("est_minutes")} />}</Field>
        <Field label="Deadline">{(id) => <Input id={id} type="datetime-local" value={f.deadline} onChange={set("deadline")} />}</Field>
        <Field label="Description" className="col-span-2">{(id) => <Textarea id={id} value={f.description} onChange={set("description")} />}</Field>
        <Field label="Links (one per line)" className="col-span-2">{(id) => <Textarea id={id} value={f.links} onChange={set("links")} className="min-h-[60px]" />}</Field>
      </div>
      {!task && <p className="mt-2 text-xs text-ink-500">To create a problem-solving task, open a problem in the Problems page and choose “Add as task”.</p>}
    </Modal>
  );
}

export function TaskRow({ t, onComplete, onEdit }: { t: any; onComplete: (t: any) => void; onEdit?: (t: any) => void }) {
  const { run } = useAction();
  const [del, setDel] = useState(false);
  const done = t.status === "completed" || t.status === "skipped";
  return (
    <tr className={done ? "opacity-60" : ""}>
      <Td>
        <button className="text-left text-ink-100 hover:underline" onClick={() => onEdit?.(t)}>{t.title}</button>
        <div className="text-xs text-ink-500">{KIND_NAMES[t.kind] ?? t.kind}{t.problem_rating ? ` · ${Math.round(t.problem_rating)}` : ""}{t.reschedule_count ? ` · rescheduled ${t.reschedule_count}×` : ""}</div>
      </Td>
      <Td className="whitespace-nowrap text-xs text-ink-400">{t.deadline ? fmtDateTime(t.deadline) : t.planned_start ? fmtDateTime(t.planned_start) : "—"}</Td>
      <Td className="whitespace-nowrap text-xs">{t.est_minutes ? fmtDuration(t.est_minutes) : "—"}{t.actual_minutes ? <span className="text-ink-400"> / {fmtDuration(t.actual_minutes)}</span> : ""}</Td>
      <Td>
        {t.status === "completed" ? (
          <div className="flex flex-wrap gap-1">
            <Badge tone={EVIDENCE[t.evidence]?.tone ?? "neutral"} title={EVIDENCE[t.evidence]?.title}>{EVIDENCE[t.evidence]?.label ?? t.evidence}</Badge>
            {t.assistance && <Badge tone={t.assistance === "independent" ? "green" : t.assistance === "not_solved" ? "red" : "amber"}>{ASSISTANCE_LABELS[t.assistance]}</Badge>}
          </div>
        ) : (
          <Select aria-label="Status" value={t.status} className="h-7 w-36 text-xs" onChange={(e) => run("s", () => mutate("tasks.set_status", { id: t.id, status: e.target.value }))}>
            {["not_started", "in_progress", "skipped", "rescheduled"].map((s) => <option key={s} value={s}>{s.replace("_", " ")}</option>)}
          </Select>
        )}
      </Td>
      <Td className="whitespace-nowrap text-right">
        {(t.links ?? [])[0] && <Button size="sm" variant="ghost" onClick={() => openExternal(t.links[0])}>Open</Button>}
        {!done && <Button size="sm" icon={<CheckCircle2 className="h-3.5 w-3.5" />} onClick={() => onComplete(t)}>Complete</Button>}
        <IconButton label={`Delete task ${t.title}`} onClick={() => setDel(true)}><Trash2 className="h-3.5 w-3.5" /></IconButton>
        <Confirm open={del} onClose={() => setDel(false)} title="Delete task?" confirmLabel={`Delete “${t.title.slice(0, 40)}”`} body={<p>This removes the task. Recorded attempts and solves are kept.</p>} onConfirm={() => mutate("tasks.delete", { id: t.id })} />
      </Td>
    </tr>
  );
}

function WeekView() {
  const [start, setStart] = useLocalState("plan.weekStart", todayStr());
  const from = start;
  const days = Array.from({ length: 7 }, (_, i) => addDays(from, i));
  const toIso = (d: string) => localToIso(d, "00:00");
  const sessions = useQuery<any[]>("sessions.list", { from: toIso(from), to: toIso(addDays(from, 7)) });
  const avail = useQuery<any[]>("timetable.week", { start: from, days: 7 });
  const { run, busy } = useAction();
  const byDay: Record<string, any[]> = {};
  (sessions.data ?? []).forEach((s) => {
    if (!s.planned_start) return;
    const d = shifted(s.planned_start).toISOString().slice(0, 10);
    (byDay[d] ??= []).push(s);
  });
  return (
    <Card title="Week plan" subtitle="Sessions are generated from your available time; existing days are never overwritten."
      actions={<>
        <Button size="sm" variant="ghost" onClick={() => setStart(addDays(start, -7))}>← Prev</Button>
        <Button size="sm" variant="ghost" onClick={() => setStart(todayStr())}>Today</Button>
        <Button size="sm" variant="ghost" onClick={() => setStart(addDays(start, 7))}>Next →</Button>
        <Button size="sm" variant="primary" icon={<CalendarPlus className="h-3.5 w-3.5" />} busy={busy === "plan"} onClick={() => run("plan", () => mutate("sessions.plan_week", { start: from, days: 7 }), (r: any) => `${r.created.length} session(s) created${r.skipped.length ? `, ${r.skipped.length} day(s) skipped` : ""}`)}>Generate sessions for empty days</Button>
      </>}>
      {sessions.error && <ErrorBox error={sessions.error} />}
      <div className="grid grid-cols-7 gap-2">
        {days.map((d, i) => {
          const a = avail.data?.[i];
          return (
            <div key={d} className="min-h-[160px] rounded-md border border-ink-800 bg-ink-850 p-2">
              <div className="mb-1 flex items-baseline justify-between">
                <span className={d === todayStr() ? "text-xs font-semibold text-accent-300" : "text-xs font-medium text-ink-300"}>{fmtDay(d)}</span>
              </div>
              <div className="mb-2 text-[11px] text-ink-500">{a ? (a.rest_day ? "Rest day" : `${fmtDuration(a.training_minutes)} free`) : ""}</div>
              <div className="space-y-1.5">
                {(byDay[d] ?? []).map((s) => (
                  <button key={s.id} onClick={() => go("sessions", { id: s.id })} className="block w-full rounded border border-ink-700 bg-ink-900 px-2 py-1.5 text-left hover:border-ink-600">
                    <div className="text-[11px] text-ink-400">{fmtTime(s.planned_start)} · {fmtDuration(s.planned_minutes)}</div>
                    <div className="line-clamp-2 text-xs text-ink-100">{s.title}</div>
                    {s.status !== "planned" && <Badge tone={s.status === "completed" ? "green" : s.status === "missed" ? "red" : "neutral"} className="mt-1">{s.status}</Badge>}
                  </button>
                ))}
              </div>
            </div>
          );
        })}
      </div>
    </Card>
  );
}

function Missed() {
  const q = useQuery<any>("sessions.missed");
  const { run, busy } = useAction();
  if (q.loading && !q.data) return <Loading />;
  if (q.error) return <ErrorBox error={q.error} />;
  const list = q.data?.suggestions ?? [];
  if (!list.length) return <Card><Empty title="No missed sessions" icon={<CheckCircle2 className="h-6 w-6" />}>Missed sessions from the last 10 days would appear here with replanning suggestions.</Empty></Card>;
  const label: Record<string, string> = { reschedule: "Reschedule", return_to_pool: "Return problems to pool", drop: "Drop" };
  return (
    <Card title="Missed sessions" subtitle="Suggestions only — nothing changes until you apply one. Work is spread by priority and spare capacity, not dumped on tomorrow.">
      <ul className="divide-y divide-ink-800">
        {list.map((s: any) => (
          <li key={s.session_id} className="flex flex-wrap items-center gap-3 py-3">
            <div className="min-w-0 flex-1">
              <div className="text-ink-100">{s.title}</div>
              <div className="text-xs text-ink-400">{s.reason}</div>
            </div>
            <Badge tone={s.action === "reschedule" ? "blue" : "neutral"}>{label[s.action]}{s.target_date ? ` → ${fmtDay(s.target_date)}` : ""}</Badge>
            <Button size="sm" variant="primary" busy={busy === "a" + s.session_id} onClick={() => run("a" + s.session_id, () => mutate("sessions.apply", { session_id: s.session_id, action: s.action, target_date: s.target_date }), "Applied")}>Apply</Button>
            {s.action !== "return_to_pool" && <Button size="sm" variant="ghost" onClick={() => run("p" + s.session_id, () => mutate("sessions.apply", { session_id: s.session_id, action: "return_to_pool" }), "Problems returned to pool")}>Return to pool instead</Button>}
          </li>
        ))}
      </ul>
    </Card>
  );
}

export default function Plan() {
  const route = useRoute();
  const [tab, setTab] = useState<"week" | "tasks" | "missed">((route.params.get("tab") as any) || "week");
  const [status, setStatus] = useLocalState("plan.taskFilter", "open");
  const tasks = useQuery<any[]>("tasks.list", { status: status === "open" ? ["not_started", "in_progress", "rescheduled"] : status === "done" ? ["completed", "skipped"] : [] });
  const [completing, setCompleting] = useState<any>(null);
  const [editing, setEditing] = useState<any>(undefined);
  const missed = useQuery<any>("sessions.missed");
  return (
    <div>
      <PageHeader title="Training Plan" subtitle="Sessions, tasks and replanning" actions={<Button icon={<Plus className="h-4 w-4" />} onClick={() => setEditing(null)}>New task</Button>} />
      <Tabs value={tab} onChange={setTab} tabs={[{ id: "week", label: "Week" }, { id: "tasks", label: "Tasks", count: tasks.data?.length }, { id: "missed", label: "Missed sessions", count: missed.data?.suggestions?.length }]} />
      {tab === "week" && <WeekView />}
      {tab === "missed" && <Missed />}
      {tab === "tasks" && (
        <Card pad={false} title="Tasks" actions={<Select aria-label="Filter tasks" value={status} onChange={(e) => setStatus(e.target.value)} className="h-7 w-36 text-xs"><option value="open">Open</option><option value="done">Done / skipped</option><option value="all">All</option></Select>}>
          {tasks.loading && !tasks.data ? <div className="p-4"><Loading /></div> : tasks.error ? <div className="p-4"><ErrorBox error={tasks.error} /></div> : !tasks.data?.length ? (
            <Empty title={status === "open" ? "No open tasks" : "No tasks"}>Generated sessions create tasks automatically. You can also add problems from the Problems page.</Empty>
          ) : (
            <Table head={["Task", "When", "Time", "Status", ""]}>
              {tasks.data.map((t) => <TaskRow key={t.id} t={t} onComplete={setCompleting} onEdit={setEditing} />)}
            </Table>
          )}
        </Card>
      )}
      <CompleteTaskModal task={completing} onClose={() => setCompleting(null)} />
      {editing !== undefined && <TaskModal open onClose={() => setEditing(undefined)} task={editing ?? undefined} />}
    </div>
  );
}
