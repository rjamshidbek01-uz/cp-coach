import { useState } from "react";
import { CheckCircle2, Flag, Undo2 } from "lucide-react";
import { mutate } from "../lib/api";
import { useNow, useQuery } from "../lib/hooks";
import { fmtSeconds, fmtTime } from "../lib/format";
import { Badge, Button, Card, Confirm, ErrorBox, Field, IconButton, Input, Loading, Modal, Note, Progress, Select, Stat, Table, Td, useAction } from "./ui";

const EV_LABEL: Record<string, string> = {
  open: "Opened", start_solving: "Started solving", switch_away: "Switched away", return: "Returned", submit: "Submitted", solved: "Solved", abandon: "Abandoned", note: "Note",
};

/** Retrospective entry: an event at a minute offset, marked as estimated. */
function AddPastEvent({ p, onClose }: { p: any; onClose: () => void }) {
  const [f, setF] = useState<any>({ problem_label: p.problems[0]?.label ?? "", event_type: "open", minute_offset: "", verdict: "", note: "" });
  const { run, busy } = useAction();
  return (
    <Modal open onClose={onClose} title="Add an estimated event"
      footer={<><Button variant="ghost" onClick={onClose}>Cancel</Button><Button variant="primary" busy={!!busy} disabled={f.minute_offset === ""} onClick={async () => {
        const r = await run("e", () => mutate("contests.event", { participation_id: p.id, problem_label: f.problem_label || null, event_type: f.event_type, minute_offset: Number(f.minute_offset), verdict: f.verdict || null, note: f.note || null }));
        if (r) onClose();
      }}>Add event</Button></>}>
      <div className="grid grid-cols-2 gap-3">
        <Field label="Problem">{(id) => <Select id={id} value={f.problem_label} onChange={(e) => setF({ ...f, problem_label: e.target.value })}>{p.problems.map((x: any) => <option key={x.label} value={x.label}>{x.label}. {x.name}</option>)}</Select>}</Field>
        <Field label="Event">{(id) => <Select id={id} value={f.event_type} onChange={(e) => setF({ ...f, event_type: e.target.value })}>{Object.entries(EV_LABEL).map(([k, v]) => <option key={k} value={k}>{v}</option>)}</Select>}</Field>
        <Field label="Minute from contest start">{(id) => <Input id={id} type="number" min={0} value={f.minute_offset} onChange={(e) => setF({ ...f, minute_offset: e.target.value })} />}</Field>
        {f.event_type === "submit" && <Field label="Verdict">{(id) => <Select id={id} value={f.verdict} onChange={(e) => setF({ ...f, verdict: e.target.value })}><option value="WA">Wrong answer</option><option value="TLE">Time limit</option><option value="RE">Runtime error</option><option value="MLE">Memory limit</option><option value="AC">Accepted</option></Select>}</Field>}
      </div>
      <div className="mt-3"><Note>Events added afterwards are stored as <b>estimates</b> and are weighted accordingly in the analysis.</Note></div>
    </Modal>
  );
}

export function Analysis({ id }: { id: number }) {
  const q = useQuery<any>("contests.analyse", { id });
  if (q.loading && !q.data) return <Loading />;
  if (q.error) return <ErrorBox error={q.error} />;
  const a = q.data;
  if (!a.enough_data) return <Note>Not enough timeline data for an analysis. Record at least when you opened and solved problems.</Note>;
  return (
    <div className="space-y-4">
      <div className="grid grid-cols-2 gap-4 md:grid-cols-4">
        <Stat label="Execution score" value={a.execution_score != null ? Math.round(a.execution_score) : "—"} hint="Order, productive time, start choice, switching" />
        <Stat label="Productive time" value={`${Math.round(a.productive_minutes)}m`} hint={`of ${Math.round(a.tracked_minutes)}m tracked`} />
        <Stat label="Switches" value={a.switches} />
        <Stat label="Score" value={a.score != null ? `${a.score}${a.max_score ? ` / ${a.max_score}` : ""}` : "—"} />
      </div>
      <div className="text-sm">
        <span className="text-ink-400">Your order:</span> <span className="font-mono">{a.actual_order.join(" → ") || "—"}</span>
        <span className="ml-4 text-ink-400">Recommended (by estimated difficulty):</span> <span className="font-mono">{a.recommended_order.join(" → ")}</span>
      </div>
      <ul className="space-y-2">
        {a.findings.map((f: any) => (
          <li key={f.key} className="flex items-start gap-2 text-sm">
            {f.ok ? <CheckCircle2 className="mt-0.5 h-4 w-4 shrink-0 text-accent-400" /> : <Flag className="mt-0.5 h-4 w-4 shrink-0 text-amber-300" />}
            <div><div className="text-ink-100">{f.title}</div>{f.detail && <div className="text-xs text-ink-400">{f.detail}</div>}</div>
          </li>
        ))}
      </ul>
      <Table head={["Problem", "First opened", "Solved at", "Time spent", "Visits", "Wrong subs"]}>
        {a.per_problem.map((r: any) => (
          <tr key={r.label}>
            <Td className="font-mono">{r.label}</Td>
            <Td className="font-mono text-xs">{r.first_open_min != null ? `${Math.round(r.first_open_min)}m` : "—"}</Td>
            <Td className="font-mono text-xs">{r.solved_at_min != null ? `${Math.round(r.solved_at_min)}m` : "—"}</Td>
            <Td className="font-mono text-xs">{Math.round(r.minutes)}m</Td>
            <Td className="font-mono text-xs">{r.visits}</Td>
            <Td className="font-mono text-xs">{r.wrong_submissions}</Td>
          </tr>
        ))}
      </Table>
      <p className="text-xs text-ink-500">{a.data_quality.live_events} live event(s), {a.data_quality.estimated_events} estimated. {a.data_quality.note}</p>
    </div>
  );
}

/** Live contest / simulation tracker: timer, one-click timeline events, scores. */
export function ContestRunner({ id }: { id: number }) {
  const q = useQuery<any>("contests.get", { id });
  const now = useNow(1000);
  const { run, busy } = useAction();
  const [past, setPast] = useState(false);
  const [finish, setFinish] = useState(false);
  const [fin, setFin] = useState<any>({ rank: "", rating_change: "", notes: "" });
  if (q.loading && !q.data) return <Loading />;
  if (q.error) return <ErrorBox error={q.error} />;
  const p = q.data;
  const running = p.status === "running";
  const elapsed = (now - Date.parse(p.started_at)) / 1000;
  const total = p.duration_min * 60;
  const left = total - elapsed;
  const ev = (label: string | null, event_type: string, extra: any = {}) => run(event_type + label, () => mutate("contests.event", { participation_id: p.id, problem_label: label, event_type, ...extra }));
  const lastFor = (label: string) => [...p.events].reverse().find((e: any) => e.problem_label === label);
  return (
    <div className="space-y-4">
      <Card>
        <div className="flex flex-wrap items-center gap-6">
          <div>
            <div className="text-[11px] uppercase tracking-wider text-ink-400">{running ? "Time left" : "Status"}</div>
            <div className={`font-mono text-3xl tabular-nums ${running && left < 15 * 60 ? "text-amber-300" : "text-ink-100"}`}>{running ? (left > 0 ? fmtSeconds(left) : "Time over") : p.status}</div>
          </div>
          <div className="min-w-[200px] flex-1">
            <Progress value={Math.min(elapsed, total)} max={total} tone={left < 15 * 60 ? "amber" : "accent"} />
            <div className="mt-1 text-xs text-ink-400">Started {fmtTime(p.started_at)} · {p.duration_min} min · {p.kind === "tst_sim" ? "TST simulation" : p.kind}</div>
          </div>
          <div className="flex gap-2">
            <Button size="sm" variant="ghost" onClick={() => setPast(true)}>Add estimated event</Button>
            {running && <Button variant="primary" onClick={() => setFinish(true)}>Finish contest</Button>}
          </div>
        </div>
      </Card>
      <Card pad={false} title="Problems" subtitle={running ? "Click an action when it happens — events are timestamped live." : undefined}>
        <Table head={["", "Problem", "Last event", p.kind === "tst_sim" ? "Score" : "Solved", running ? "Record" : ""]}>
          {p.problems.map((x: any) => {
            const last = lastFor(x.label);
            return (
              <tr key={x.label}>
                <Td className="w-8 font-mono text-ink-300">{x.label}</Td>
                <Td><div className="text-ink-100">{x.name}</div>{x.est_difficulty && <div className="text-xs text-ink-500">est. {Math.round(x.est_difficulty)}</div>}</Td>
                <Td className="text-xs text-ink-400">{last ? `${EV_LABEL[last.event_type]} ${fmtTime(last.at)}${last.recorded_live ? "" : " (est.)"}` : "—"}</Td>
                <Td>
                  {p.kind === "tst_sim" || x.max_score ? (
                    <div className="flex items-center gap-1">
                      <Input aria-label={`Score for ${x.label}`} type="number" min={0} max={x.max_score ?? undefined} defaultValue={x.score ?? ""} className="h-7 w-20 text-xs"
                        onBlur={(e) => e.target.value !== String(x.score ?? "") && run("s" + x.label, () => mutate("contests.set_result", { id: p.id, label: x.label, score: e.target.value === "" ? null : Number(e.target.value), solved: x.max_score ? Number(e.target.value) >= x.max_score : null }))} />
                      <span className="text-xs text-ink-500">/ {x.max_score ?? "?"}</span>
                    </div>
                  ) : x.solved ? <Badge tone="green">Solved</Badge> : <span className="text-xs text-ink-500">—</span>}
                </Td>
                <Td className="whitespace-nowrap">
                  {running && (
                    <div className="flex flex-wrap gap-1">
                      <Button size="sm" variant="ghost" busy={busy === "open" + x.label} onClick={() => ev(x.label, last && last.event_type === "switch_away" ? "return" : "open")}>{last?.event_type === "switch_away" ? "Return" : "Open"}</Button>
                      <Button size="sm" variant="ghost" onClick={() => ev(x.label, "switch_away")}>Switch away</Button>
                      <Select aria-label={`Submission verdict for ${x.label}`} className="h-7 w-28 text-xs" value="" onChange={(e) => { if (e.target.value) ev(x.label, e.target.value === "AC" ? "solved" : "submit", { verdict: e.target.value }); }}>
                        <option value="">Submit…</option><option value="WA">WA</option><option value="TLE">TLE</option><option value="RE">RE</option><option value="MLE">MLE</option><option value="AC">Accepted</option>
                      </Select>
                      <Button size="sm" variant="ghost" onClick={() => ev(x.label, "abandon")}>Abandon</Button>
                    </div>
                  )}
                </Td>
              </tr>
            );
          })}
        </Table>
      </Card>
      <Card title="Timeline" pad={false}>
        {p.events.length === 0 ? <div className="p-4 text-sm text-ink-400">No events yet.</div> : (
          <Table head={["Time", "Min", "Problem", "Event", "Kind", ""]}>
            {p.events.map((e: any) => (
              <tr key={e.id}>
                <Td className="font-mono text-xs">{fmtTime(e.at)}</Td>
                <Td className="font-mono text-xs">{Math.round((Date.parse(e.at) - Date.parse(p.started_at)) / 60000)}</Td>
                <Td className="font-mono">{e.problem_label ?? "—"}</Td>
                <Td>{EV_LABEL[e.event_type]}{e.verdict ? ` (${e.verdict})` : ""}{e.note ? ` — ${e.note}` : ""}</Td>
                <Td>{e.recorded_live ? <Badge tone="green">live</Badge> : <Badge tone="amber">estimated</Badge>}</Td>
                <Td className="text-right"><IconButton label="Remove event" onClick={() => run("d" + e.id, () => mutate("contests.delete_event", { id: e.id }))}><Undo2 className="h-3.5 w-3.5" /></IconButton></Td>
              </tr>
            ))}
          </Table>
        )}
      </Card>
      {!running && <Card title="Post-contest analysis"><Analysis id={p.id} /></Card>}
      {past && <AddPastEvent p={p} onClose={() => setPast(false)} />}
      <Confirm open={finish} onClose={() => setFinish(false)} danger={false} title="Finish the contest?" confirmLabel="Finish and analyse"
        body={<div className="grid grid-cols-2 gap-3">
          <Field label="Rank (optional)">{(id) => <Input id={id} type="number" value={fin.rank} onChange={(e) => setFin({ ...fin, rank: e.target.value })} />}</Field>
          <Field label="Rating change (optional)">{(id) => <Input id={id} type="number" value={fin.rating_change} onChange={(e) => setFin({ ...fin, rating_change: e.target.value })} />}</Field>
          <Field label="Notes" className="col-span-2">{(id) => <Input id={id} value={fin.notes} onChange={(e) => setFin({ ...fin, notes: e.target.value })} />}</Field>
        </div>}
        onConfirm={() => mutate("contests.finish", { id: p.id, rank: fin.rank ? Number(fin.rank) : null, rating_change: fin.rating_change ? Number(fin.rating_change) : null, notes: fin.notes || null })} />
    </div>
  );
}
