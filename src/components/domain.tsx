import { useEffect, useState } from "react";
import { ExternalLink, Lightbulb, Lock, Play, ShieldAlert, Timer } from "lucide-react";
import { call, mutate, openExternal } from "../lib/api";
import { useQuery } from "../lib/hooks";
import { ASSISTANCE_LABELS, fmtDateTime, platformName, relTime } from "../lib/format";
import { go } from "../lib/router";
import { Badge, Button, Checkbox, Confirm, Drawer, Empty, ErrorBox, Field, Input, Loading, Note, Select, Tabs, Textarea, Tone, useAction } from "./ui";

export function PlatformBadge({ p }: { p?: string | null }) {
  return <Badge tone="neutral">{platformName(p)}</Badge>;
}

export function StatusBadge({ status, assistance }: { status?: string; assistance?: string | null }) {
  if (status === "solved") {
    const independent = assistance === "independent";
    return <Badge tone={independent ? "green" : "amber"} title={assistance ? ASSISTANCE_LABELS[assistance] : "judge-verified; assistance not recorded"}>{independent ? "Solved" : `Solved · ${assistance ? ASSISTANCE_LABELS[assistance] : "assistance unknown"}`}</Badge>;
  }
  if (status === "attempted") return <Badge tone="blue">Attempted</Badge>;
  return <Badge>Unseen</Badge>;
}

export function DifficultyBadge({ p }: { p: any }) {
  if (p.rating == null && !p.difficulty_label) return <Badge title="No difficulty data">?</Badge>;
  const conf = p.rating_confidence ?? 1;
  const tone: Tone = conf >= 0.8 ? "neutral" : "violet";
  return (
    <Badge tone={tone} title={p.rating != null ? `≈${Math.round(p.rating)} on the Codeforces scale (mapping confidence ${Math.round(conf * 100)}%)` : "Platform difficulty label"}>
      {p.difficulty_label ?? "?"}{p.rating != null && p.platform !== "codeforces" ? ` ≈${Math.round(p.rating)}` : ""}
    </Badge>
  );
}

export const OUTCOMES = [
  { id: "solved", name: "Solved" },
  { id: "partial", name: "Partial (subtasks)" },
  { id: "failed", name: "Failed" },
  { id: "abandoned", name: "Abandoned" },
];
export const ASSISTANCE = ["independent", "small_hint", "multiple_hints", "editorial", "external_solution"];

function AttemptForm({ p, onDone }: { p: any; onDone: () => void }) {
  const cats = useQuery<any[]>("notebook.categories");
  const [f, setF] = useState<any>({ outcome: "solved", minutes: "", assistance: "independent", confidence: "3", learned: "", mistake_category: "" });
  const { run, busy } = useAction();
  const recorded = p.recorded_assistance;
  return (
    <form className="grid grid-cols-2 gap-3" onSubmit={async (e) => {
      e.preventDefault();
      const r = await run("save", () => mutate("problems.attempt", {
        problem_id: p.id, outcome: f.outcome, minutes: f.minutes ? Number(f.minutes) : null,
        assistance: f.outcome === "solved" ? f.assistance : null, confidence: Number(f.confidence), learned: f.learned || null,
        mistake_category: f.mistake_category || null, source: "manual",
      }), (r: any) => `Recorded as ${ASSISTANCE_LABELS[r.assistance_recorded] ?? r.assistance_recorded}`);
      if (r) onDone();
    }}>
      <Field label="Outcome">{(id) => <Select id={id} value={f.outcome} onChange={(e) => setF({ ...f, outcome: e.target.value })}>{OUTCOMES.map((o) => <option key={o.id} value={o.id}>{o.name}</option>)}</Select>}</Field>
      <Field label="Minutes spent">{(id) => <Input id={id} type="number" min={1} value={f.minutes} onChange={(e) => setF({ ...f, minutes: e.target.value })} />}</Field>
      {f.outcome === "solved" && (
        <Field label="Assistance used" className="col-span-2" hint={recorded && recorded !== "independent" ? `The app recorded at least “${ASSISTANCE_LABELS[recorded]}” for this problem (hints / editorial / solution mode). A lower level cannot be claimed.` : "Be honest: assisted solves are never counted as independent."}>
          {(id) => <Select id={id} value={f.assistance} onChange={(e) => setF({ ...f, assistance: e.target.value })}>{ASSISTANCE.map((a) => <option key={a} value={a}>{ASSISTANCE_LABELS[a]}</option>)}</Select>}
        </Field>
      )}
      <Field label="Confidence (1–5)">{(id) => <Select id={id} value={f.confidence} onChange={(e) => setF({ ...f, confidence: e.target.value })}>{[1, 2, 3, 4, 5].map((n) => <option key={n}>{n}</option>)}</Select>}</Field>
      <Field label="Main difficulty (optional)">{(id) => <Select id={id} value={f.mistake_category} onChange={(e) => setF({ ...f, mistake_category: e.target.value })}><option value="">—</option>{(cats.data ?? []).map((c) => <option key={c.id} value={c.id}>{c.name}</option>)}</Select>}</Field>
      <Field label="What did you learn?" className="col-span-2">{(id) => <Textarea id={id} value={f.learned} onChange={(e) => setF({ ...f, learned: e.target.value })} placeholder="The reusable idea, in one or two sentences" />}</Field>
      <div className="col-span-2 flex justify-end"><Button variant="primary" type="submit" busy={busy === "save"}>Record attempt</Button></div>
    </form>
  );
}

function HintPanel({ p }: { p: any }) {
  const levels = useQuery<any[]>("ai.levels");
  const status = useQuery<any>("ai.status");
  const threads = useQuery<any[]>("ai.threads", { kind: "hint", problem_id: p.id });
  const tid = threads.data?.[0]?.id;
  const thread = useQuery<any>(tid ? "ai.thread" : null, { id: tid });
  const solThreads = useQuery<any[]>("ai.threads", { kind: "solution", problem_id: p.id });
  const solTid = solThreads.data?.[0]?.id;
  const solThread = useQuery<any>(solTid ? "ai.thread" : null, { id: solTid });
  const [statement, setStatement] = useState("");
  const [attempt, setAttempt] = useState("");
  const [q, setQ] = useState("");
  const [err, setErr] = useState<any>(null);
  const [busy, setBusy] = useState<string | null>(null);
  const [confirmSol, setConfirmSol] = useState(false);
  const level = thread.data?.hint_level ?? 0;
  const next = (levels.data ?? []).find((l) => l.level === level + 1);
  const hints = (thread.data?.messages ?? []).filter((m: any) => m.role === "assistant");
  const doCall = async (key: string, cmd: string, args: any) => {
    setBusy(key);
    setErr(null);
    try {
      await mutate(cmd, args);
      threads.reload();
      thread.reload();
      solThreads.reload();
      solThread.reload();
    } catch (e) {
      setErr(e);
    } finally {
      setBusy(null);
    }
  };
  if (status.data && !status.data.configured) {
    return <Note tone="warn">The AI coach needs a Groq API key. Add it in <button className="underline" onClick={() => go("settings", { tab: "ai" })}>Settings → AI Coach</button> or set the <code>GROQ_API_KEY</code> environment variable.</Note>;
  }
  return (
    <div className="space-y-4">
      <Note>Hints come one at a time (Hint 1 → 4) and never contain code. Every hint is recorded: a solve after Hint 1 counts as “small hint”, after Hint 2+ as “multiple hints”.</Note>
      {level === 0 && (
        <div className="grid gap-3">
          <Field label="Statement (optional, recommended)" hint="The coach does not download statements. Paste it so hints are about the right problem.">{(id) => <Textarea id={id} value={statement} onChange={(e) => setStatement(e.target.value)} className="min-h-[100px]" />}</Field>
          <Field label="What you have tried so far (optional)">{(id) => <Textarea id={id} value={attempt} onChange={(e) => setAttempt(e.target.value)} />}</Field>
        </div>
      )}
      <ol className="space-y-3">
        {hints.map((m: any) => (
          <li key={m.id} className="rounded-md border border-ink-700 bg-ink-850 p-3">
            <div className="mb-1 flex items-center gap-2 text-xs text-ink-400"><Lightbulb className="h-3.5 w-3.5 text-amber-300" /> Hint {m.hint_level} · {(levels.data ?? []).find((l) => l.level === m.hint_level)?.name} · {fmtDateTime(m.created_at)}</div>
            <div className="whitespace-pre-wrap text-sm leading-relaxed text-ink-100">{m.content}</div>
          </li>
        ))}
      </ol>
      <ErrorBox error={err} />
      {next ? (
        <div className="flex flex-wrap items-center gap-3">
          <Button variant="primary" icon={<Lightbulb className="h-4 w-4" />} busy={busy === "hint"} onClick={() => doCall("hint", "ai.hint", { problem_id: p.id, statement: statement || null, attempt: attempt || null })}>Reveal Hint {next.level}: {next.name}</Button>
          <span className="text-xs text-ink-400">{next.description}</span>
        </div>
      ) : (
        <Note>All four hints used. The full solution is only available in solution-review mode.</Note>
      )}
      {level > 0 && (
        <form className="flex gap-2" onSubmit={(e) => { e.preventDefault(); if (q.trim()) doCall("q", "ai.hint_followup", { problem_id: p.id, question: q }).then(() => setQ("")); }}>
          <Input value={q} onChange={(e) => setQ(e.target.value)} placeholder="Ask about the current hint (stays at this level)" aria-label="Question about the current hint" />
          <Button type="submit" busy={busy === "q"}>Ask</Button>
        </form>
      )}
      <div className="border-t border-ink-800 pt-4">
        {solTid ? (
          <div className="space-y-3">
            <div className="flex items-center gap-2"><Badge tone="red">Solution-review mode enabled</Badge>{solThread.data?.context?.before_solving && <span className="text-xs text-ink-400">Enabled before solving — a later solve is recorded as “external solution”.</span>}</div>
            {(solThread.data?.messages ?? []).filter((m: any) => m.role === "assistant").map((m: any) => <div key={m.id} className="whitespace-pre-wrap rounded-md border border-ink-700 bg-ink-850 p-3 font-mono text-[13px] leading-relaxed text-ink-100">{m.content}</div>)}
            <Button busy={busy === "sol"} onClick={() => doCall("sol", "ai.solution", { problem_id: p.id })}>Explain the full solution</Button>
          </div>
        ) : (
          <Button variant="danger" size="sm" icon={<ShieldAlert className="h-3.5 w-3.5" />} onClick={() => setConfirmSol(true)}>Enable solution-review mode…</Button>
        )}
      </div>
      <Confirm open={confirmSol} onClose={() => setConfirmSol(false)} title={`Enable solution review for “${p.name}”?`} confirmLabel="Enable solution review"
        body={<><p>The coach will explain the complete solution with code.</p>{p.status !== "solved" && <p className="text-amber-200">You have not solved this problem yet: any later solve will be recorded as <b>external solution</b>, not independent. This cannot be undone.</p>}</>}
        onConfirm={async () => { await mutate("ai.enable_solution", { problem_id: p.id, confirm: true }); solThreads.reload(); }} />
    </div>
  );
}

function ReviewPanel({ p }: { p: any }) {
  const [code, setCode] = useState("");
  const [notes, setNotes] = useState("");
  const [ans, setAns] = useState<string | null>(null);
  const [err, setErr] = useState<any>(null);
  const [busy, setBusy] = useState(false);
  if (p.status !== "solved") return <Note>Post-solve review becomes available once you record this problem as solved.</Note>;
  return (
    <div className="space-y-3">
      <Field label="Your solution">{(id) => <Textarea id={id} value={code} onChange={(e) => setCode(e.target.value)} className="min-h-[200px] font-mono text-xs" spellCheck={false} />}</Field>
      <Field label="Questions for the reviewer (optional)">{(id) => <Input id={id} value={notes} onChange={(e) => setNotes(e.target.value)} />}</Field>
      <ErrorBox error={err} />
      <Button variant="primary" busy={busy} disabled={!code.trim()} onClick={async () => {
        setBusy(true); setErr(null);
        try { const r = await call("ai.review", { problem_id: p.id, code, notes }); setAns(r.answer); } catch (e) { setErr(e); } finally { setBusy(false); }
      }}>Review my solution</Button>
      {ans && <div className="whitespace-pre-wrap rounded-md border border-ink-700 bg-ink-850 p-3 text-sm leading-relaxed">{ans}</div>}
    </div>
  );
}

function ObservationForm({ problemId, onDone }: { problemId?: number | null; onDone?: () => void }) {
  const [f, setF] = useState<any>({ key_observation: "", math_property: "", tempting_failure: "", central_insight: "", technique: "", edge_cases: "", learned: "", confidence: 3 });
  const [raw, setRaw] = useState("");
  const { run, busy } = useAction();
  const set = (k: string) => (e: any) => setF({ ...f, [k]: e.target.value });
  return (
    <div className="space-y-3">
      <form className="grid grid-cols-2 gap-3" onSubmit={async (e) => {
        e.preventDefault();
        const r = await run("save", () => mutate("notebook.save_observation", { ...f, problem_id: problemId ?? null, confidence: Number(f.confidence) }), "Observation saved and scheduled for recall");
        if (r) { setF({ key_observation: "", math_property: "", tempting_failure: "", central_insight: "", technique: "", edge_cases: "", learned: "", confidence: 3 }); onDone?.(); }
      }}>
        <Field label="Key observation *" className="col-span-2">{(id) => <Textarea id={id} required value={f.key_observation} onChange={set("key_observation")} />}</Field>
        <Field label="Mathematical property">{(id) => <Input id={id} value={f.math_property} onChange={set("math_property")} />}</Field>
        <Field label="Tempting approach that fails">{(id) => <Input id={id} value={f.tempting_failure} onChange={set("tempting_failure")} />}</Field>
        <Field label="Central insight">{(id) => <Input id={id} value={f.central_insight} onChange={set("central_insight")} />}</Field>
        <Field label="Technique">{(id) => <Input id={id} value={f.technique} onChange={set("technique")} />}</Field>
        <Field label="Edge cases">{(id) => <Input id={id} value={f.edge_cases} onChange={set("edge_cases")} />}</Field>
        <Field label="Confidence (1–5)">{(id) => <Select id={id} value={f.confidence} onChange={set("confidence")}>{[1, 2, 3, 4, 5].map((n) => <option key={n}>{n}</option>)}</Select>}</Field>
        <div className="col-span-2 flex justify-end"><Button variant="primary" type="submit" busy={busy === "save"}>Save observation</Button></div>
      </form>
      <details className="rounded-md border border-ink-800 p-3">
        <summary className="cursor-pointer text-sm text-ink-300">Structure rough notes with AI</summary>
        <div className="mt-3 space-y-2">
          <Textarea value={raw} onChange={(e) => setRaw(e.target.value)} placeholder="Paste your rough notes. Only what you wrote is used; anything the AI adds is flagged." aria-label="Rough notes" />
          <Button size="sm" busy={busy === "ai"} disabled={raw.trim().length < 10} onClick={async () => {
            const r: any = await run("ai", () => mutate("ai.structure_notes", { problem_id: problemId ?? null, notes: raw }));
            if (r) { setRaw(""); onDone?.(); }
          }}>Create draft observation</Button>
          <p className="text-xs text-ink-500">Drafts are not scheduled for recall until you approve them in the Notebook.</p>
        </div>
      </details>
    </div>
  );
}
export { ObservationForm };

export function ProblemDrawer({ id, onClose }: { id: number | null; onClose: () => void }) {
  const q = useQuery<any>(id ? "problems.get" : null, { id });
  const obs = useQuery<any[]>(id ? "notebook.observations" : null, { problem_id: id });
  const [tab, setTab] = useState<"overview" | "attempt" | "hints" | "notes" | "review">("overview");
  const [confirmEd, setConfirmEd] = useState(false);
  const { run, busy } = useAction();
  useEffect(() => setTab("overview"), [id]);
  const p = q.data;
  return (
    <Drawer open={id != null} onClose={onClose}
      title={p ? (
        <div className="min-w-0">
          <div className="flex items-center gap-2"><PlatformBadge p={p.platform} /><DifficultyBadge p={p} /><StatusBadge status={p.status} assistance={p.assistance} />{p.judge_verified && <Badge tone="green" title={p.verification_source}>Judge-verified</Badge>}</div>
          <div className="mt-1 truncate text-base font-semibold text-ink-100">{p.name}</div>
        </div>
      ) : "Problem"}
      footer={p && <>
        <Button variant="ghost" icon={<Timer className="h-4 w-4" />} onClick={async () => { const r = await run("focus", () => mutate("focus.start", { problem_id: p.id, label: p.name }), "Focus session started"); if (r) go("focus"); }}>Focus on this</Button>
        <Button icon={<ExternalLink className="h-4 w-4" />} onClick={() => openExternal(p.url)}>Open on {platformName(p.platform)}</Button>
      </>}>
      {q.loading && !p ? <Loading rows={6} /> : q.error ? <ErrorBox error={q.error} /> : p && (
        <>
          <Tabs value={tab} onChange={setTab} tabs={[{ id: "overview", label: "Overview" }, { id: "attempt", label: "Log attempt" }, { id: "hints", label: "Hints" }, { id: "notes", label: "Observations", count: obs.data?.length }, { id: "review", label: "Review" }]} />
          {tab === "overview" && (
            <div className="space-y-4 text-sm">
              <dl className="grid grid-cols-[140px_1fr] gap-x-4 gap-y-2">
                <dt className="text-ink-400">Contest</dt><dd>{p.contest_name ?? p.contest_id ?? "—"}</dd>
                <dt className="text-ink-400">Topics</dt><dd className="flex flex-wrap gap-1">{(p.topic_names ?? p.topics ?? []).map((t: string) => <Badge key={t}>{t}</Badge>)}{!(p.topics ?? []).length && "—"}</dd>
                <dt className="text-ink-400">Platform tags</dt><dd className="text-ink-300">{(p.tags ?? []).join(", ") || "—"}</dd>
                <dt className="text-ink-400">Estimated time</dt><dd>{p.est_minutes ? `~${p.est_minutes} min (at your level)` : "—"}</dd>
                <dt className="text-ink-400">Limits</dt><dd>{p.time_limit_ms ? `${p.time_limit_ms / 1000} s` : "—"} / {p.memory_limit_mb ? `${p.memory_limit_mb} MB` : "—"}</dd>
                <dt className="text-ink-400">Attempts</dt><dd>{p.attempts} {p.last_attempt_at && <span className="text-ink-400">· last {relTime(p.last_attempt_at)}</span>}</dd>
                <dt className="text-ink-400">Hints used</dt><dd>{p.hints_used}</dd>
                <dt className="text-ink-400">Editorial</dt><dd>{p.editorial_viewed ? <Badge tone="amber">Viewed before solving</Badge> : "Not viewed"}</dd>
                <dt className="text-ink-400">Source</dt><dd className="text-ink-300">{p.source === "sync" ? "Collected from the platform" : p.source === "url" ? "Imported from URL" : p.source}</dd>
              </dl>
              <div className="flex flex-wrap gap-2 border-t border-ink-800 pt-4">
                <Button size="sm" icon={<Play className="h-3.5 w-3.5" />} onClick={() => setTab("attempt")}>Log an attempt</Button>
                <Button size="sm" onClick={() => run("task", () => mutate("tasks.save", { title: `Solve: ${p.name}`, kind: "solve", problem_id: p.id, est_minutes: p.est_minutes, links: [p.url] }), "Added to tasks")}>Add as task</Button>
                <Button size="sm" variant="ghost" icon={<Lock className="h-3.5 w-3.5" />} onClick={() => setConfirmEd(true)}>Open editorial…</Button>
              </div>
              <Confirm open={confirmEd} onClose={() => setConfirmEd(false)} danger={p.status !== "solved"} title="Open the editorial?" confirmLabel="Open editorial"
                body={p.status !== "solved" ? <p>You have not solved <b>{p.name}</b>. Opening the editorial is recorded, and a later solve will count as <b>editorial-assisted</b>, not independent.</p> : <p>You already solved this problem; reading the editorial does not change how the solve is counted.</p>}
                onConfirm={async () => {
                  const r: any = await mutate("problems.reveal_editorial", { id: p.id, confirm: true });
                  if (r.url) await openExternal(r.url);
                  else throw new Error("No editorial link is known for this platform. The access was still recorded.");
                }} />
            </div>
          )}
          {tab === "attempt" && <AttemptForm p={p} onDone={() => setTab("overview")} />}
          {tab === "hints" && <HintPanel p={p} />}
          {tab === "notes" && (
            <div className="space-y-4">
              {(obs.data ?? []).map((o: any) => (
                <div key={o.id} className="rounded-md border border-ink-800 p-3 text-sm">
                  <div className="mb-1 flex gap-2">{!o.approved && <Badge tone="amber">Unapproved AI draft</Badge>}<span className="text-xs text-ink-500">{fmtDateTime(o.created_at)}</span></div>
                  <div className="text-ink-100">{o.key_observation}</div>
                  {o.technique && <div className="mt-1 text-xs text-ink-400">Technique: {o.technique}</div>}
                </div>
              ))}
              {!obs.data?.length && <Empty title="No observations yet">Record the key observation after solving — it becomes an active-recall item.</Empty>}
              <ObservationForm problemId={p.id} onDone={() => obs.reload()} />
            </div>
          )}
          {tab === "review" && <ReviewPanel p={p} />}
          {busy && null}
        </>
      )}
    </Drawer>
  );
}

export function useProblemDrawer() {
  const [id, setId] = useState<number | null>(null);
  return { open: setId, drawer: <ProblemDrawer id={id} onClose={() => setId(null)} /> };
}

export { Checkbox };
