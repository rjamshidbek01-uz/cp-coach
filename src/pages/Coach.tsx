import { useEffect, useRef, useState } from "react";
import { MessageSquare, Plus, Search, Send, Stethoscope, Trash2 } from "lucide-react";
import { call, mutate } from "../lib/api";
import { useQuery } from "../lib/hooks";
import { relTime } from "../lib/format";
import { go, useRoute } from "../lib/router";
import { Badge, Button, Card, Confirm, Empty, ErrorBox, Field, IconButton, Input, Loading, Note, PageHeader, Tabs, Textarea, cx, useAction } from "../components/ui";
import { PlatformBadge, useProblemDrawer } from "../components/domain";
import { TopicSelect } from "./Problems";

export function ProblemPicker({ value, onChange }: { value: any; onChange: (p: any) => void }) {
  const [q, setQ] = useState("");
  const [res, setRes] = useState<any[]>([]);
  useEffect(() => {
    if (q.trim().length < 2) { setRes([]); return; }
    const t = setTimeout(() => call("problems.search", { query: q, limit: 8, }).then((r: any) => setRes(r.items)).catch(() => setRes([])), 250);
    return () => clearTimeout(t);
  }, [q]);
  if (value) return (
    <div className="flex items-center gap-2 rounded-md border border-ink-700 px-3 py-1.5 text-sm">
      <span className="flex-1 truncate text-ink-100">{value.name}</span><PlatformBadge p={value.platform} />
      <button className="text-xs text-ink-400 hover:text-ink-100" onClick={() => onChange(null)}>Change</button>
    </div>
  );
  return (
    <div className="relative">
      <Search className="pointer-events-none absolute left-2.5 top-2.5 h-4 w-4 text-ink-500" />
      <Input aria-label="Find a problem" className="pl-8" placeholder="Search by name or ID (optional)" value={q} onChange={(e) => setQ(e.target.value)} />
      {res.length > 0 && (
        <ul className="absolute z-20 mt-1 max-h-72 w-full overflow-y-auto rounded-md border border-ink-700 bg-ink-900 shadow-lg">
          {res.map((p) => <li key={p.id}><button className="flex w-full items-center gap-2 px-3 py-2 text-left text-sm hover:bg-ink-800" onClick={() => { onChange(p); setQ(""); setRes([]); }}><span className="flex-1 truncate">{p.name}</span><PlatformBadge p={p.platform} /></button></li>)}
        </ul>
      )}
    </div>
  );
}

function AiStatus() {
  const s = useQuery<any>("ai.status");
  if (!s.data || s.data.configured) return null;
  return <div className="mb-4"><Note tone="warn">No Groq API key is configured. Add one in <button className="underline" onClick={() => go("settings", { tab: "ai" })}>Settings → AI</button> or set the <code className="font-mono">GROQ_API_KEY</code> environment variable. Everything else in the app works without it.</Note></div>;
}

function Bubble({ m }: { m: any }) {
  const user = m.role === "user";
  return (
    <div className={cx("flex", user ? "justify-end" : "justify-start")}>
      <div className={cx("max-w-[80%] whitespace-pre-wrap rounded-lg px-3.5 py-2.5 text-sm leading-relaxed", user ? "bg-accent-600/20 text-ink-100" : "border border-ink-800 bg-ink-850 text-ink-200")}>{m.content}</div>
    </div>
  );
}

function Tutor() {
  const threads = useQuery<any[]>("ai.threads", { kind: "tutor" });
  const [sel, setSel] = useState<number | null>(null);
  const th = useQuery<any>(sel ? "ai.thread" : null, { id: sel });
  const [topic, setTopic] = useState("");
  const [msg, setMsg] = useState("");
  const [pending, setPending] = useState<string | null>(null);
  const [del, setDel] = useState<any>(null);
  const { run, busy } = useAction();
  const end = useRef<HTMLDivElement>(null);
  useEffect(() => { end.current?.scrollIntoView({ block: "end" }); }, [th.data, pending]);
  const send = async () => {
    const text = msg.trim();
    if (!text) return;
    setPending(text); setMsg("");
    const r: any = await run("send", () => mutate("ai.tutor", { thread_id: sel, topic: sel ? null : topic || null, message: text }));
    setPending(null);
    if (r) setSel(r.thread_id); else setMsg(text);
  };
  const messages = (th.data?.messages ?? []).filter((m: any) => m.role !== "system");
  return (
    <div className="grid gap-4 lg:grid-cols-[260px_1fr]">
      <Card pad={false} title="Conversations" actions={<IconButton label="New conversation" onClick={() => setSel(null)}><Plus className="h-4 w-4" /></IconButton>}>
        {threads.loading && !threads.data ? <div className="p-3"><Loading /></div> : !threads.data?.length ? <p className="p-4 text-sm text-ink-400">No conversations yet.</p> : (
          <ul className="max-h-[60vh] overflow-y-auto">
            {threads.data.map((t) => (
              <li key={t.id} className={cx("group flex items-center gap-1 border-b border-ink-800 px-3 py-2", sel === t.id && "bg-ink-800")}>
                <button className="min-w-0 flex-1 text-left" onClick={() => setSel(t.id)}><div className="truncate text-sm text-ink-100">{t.title || "Conversation"}</div><div className="text-xs text-ink-500">{relTime(t.updated_at)}</div></button>
                <IconButton label="Delete conversation" className="opacity-0 group-hover:opacity-100 focus:opacity-100" onClick={() => setDel(t)}><Trash2 className="h-3.5 w-3.5" /></IconButton>
              </li>
            ))}
          </ul>
        )}
      </Card>
      <Card title={sel ? th.data?.title ?? "Conversation" : "New conversation"} subtitle="Theory explanations in English. The tutor explains ideas, not contest solutions, and never writes full code.">
        <div className="flex min-h-[360px] flex-col">
          <div className="flex-1 space-y-3 overflow-y-auto pb-3" style={{ maxHeight: "55vh" }}>
            {!sel && !pending && (
              <div className="space-y-3">
                <Field label="Topic (optional)">{(id) => <TopicSelect id={id} allowGroups={false} value={topic} onChange={setTopic} />}</Field>
                <p className="text-sm text-ink-400">Ask about a technique, a proof, or why an approach works, e.g. “When does the convex hull trick apply, and how do I recognise it?”</p>
              </div>
            )}
            {sel && th.loading && !th.data ? <Loading /> : th.error ? <ErrorBox error={th.error} /> : messages.map((m: any) => <Bubble key={m.id} m={m} />)}
            {pending && <><Bubble m={{ role: "user", content: pending }} /><div className="text-xs text-ink-500">Thinking…</div></>}
            <div ref={end} />
          </div>
          <form className="flex gap-2 border-t border-ink-800 pt-3" onSubmit={(e) => { e.preventDefault(); send(); }}>
            <Textarea aria-label="Message" rows={2} className="flex-1" value={msg} onChange={(e) => setMsg(e.target.value)} onKeyDown={(e) => { if (e.key === "Enter" && (e.ctrlKey || e.metaKey)) { e.preventDefault(); send(); } }} placeholder="Ask the tutor… (Ctrl+Enter to send)" />
            <Button type="submit" variant="primary" icon={<Send className="h-4 w-4" />} busy={busy === "send"} disabled={!msg.trim()}>Send</Button>
          </form>
        </div>
      </Card>
      <Confirm open={!!del} onClose={() => setDel(null)} title="Delete conversation?" confirmLabel="Delete conversation" body={<p>“{del?.title}” and its messages are removed.</p>} onConfirm={async () => { await mutate("ai.delete_thread", { id: del.id }); if (sel === del.id) setSel(null); }} />
    </div>
  );
}

function Diagnose() {
  const [problem, setProblem] = useState<any>(null);
  const [desc, setDesc] = useState("");
  const [res, setRes] = useState<any>(null);
  const [saved, setSaved] = useState(false);
  const { run, busy } = useAction();
  const past = useQuery<any[]>("ai.threads", { kind: "coach" });
  const pd = useProblemDrawer();
  return (
    <div className="grid gap-4 lg:grid-cols-2">
      <Card title="Diagnose a failed or difficult attempt" subtitle="The coach classifies the failure into one of 8 categories, using only what you write">
        <div className="space-y-3">
          <Field label="Problem">{() => <ProblemPicker value={problem} onChange={setProblem} />}</Field>
          <Field label="What did you try, and where did you get stuck?" hint="A few honest sentences: your idea, why you believed it, what went wrong (WA, TLE, no idea…)">{(id) => <Textarea id={id} rows={7} value={desc} onChange={(e) => setDesc(e.target.value)} />}</Field>
          <Button variant="primary" icon={<Stethoscope className="h-4 w-4" />} busy={busy === "d"} disabled={desc.trim().length < 15} onClick={async () => { setSaved(false); const r = await run("d", () => mutate("ai.coach", { problem_id: problem?.id ?? null, description: desc })); if (r) setRes(r); }}>Diagnose</Button>
        </div>
      </Card>
      <div className="space-y-4">
        {res ? (
          <Card title={<span className="flex flex-wrap items-center gap-2">{res.category_name}<Badge tone={res.confidence === "high" ? "green" : res.confidence === "low" ? "amber" : "neutral"}>{res.confidence ?? "?"} confidence</Badge></span>}>
            <div className="space-y-3 text-sm">
              {res.category_note && <Note tone="warn">{res.category_note}</Note>}
              <p className="text-ink-200">{res.explanation}</p>
              {res.secondary?.length > 0 && <div className="flex flex-wrap gap-1.5"><span className="text-xs text-ink-500">Also:</span>{res.secondary.map((s: string) => <Badge key={s}>{s.replace(/_/g, " ")}</Badge>)}</div>}
              {res.evidence?.length > 0 && <div><div className="mb-1 text-xs uppercase tracking-wider text-ink-500">From your description</div><ul className="list-disc pl-5 text-ink-300">{res.evidence.map((e: string, i: number) => <li key={i}>{e}</li>)}</ul></div>}
              {res.next_actions?.length > 0 && <div><div className="mb-1 text-xs uppercase tracking-wider text-ink-500">Next actions</div><ol className="list-decimal pl-5 text-ink-200">{res.next_actions.map((e: string, i: number) => <li key={i}>{e}</li>)}</ol></div>}
              {res.drill && <p><span className="text-xs uppercase tracking-wider text-ink-500">Drill </span>{res.drill}</p>}
              {res.lesson && <p><span className="text-xs uppercase tracking-wider text-accent-400">Lesson </span>{res.lesson}</p>}
              <div className="flex gap-2 pt-1">
                <Button disabled={saved} busy={busy === "s"} onClick={async () => {
                  const r = await run("s", () => mutate("notebook.save_mistake", { problem_id: problem?.id ?? null, category: res.category, title: problem ? `${problem.name}: ${res.category_name}` : res.category_name, description: desc, lesson: res.lesson ?? null }), "Saved to the mistake notebook");
                  if (r) setSaved(true);
                }}>{saved ? "Saved" : "Save as mistake"}</Button>
              </div>
            </div>
          </Card>
        ) : <Card><Empty icon={<Stethoscope className="h-6 w-6" />} title="No diagnosis yet">Categories: weak theory, technique recognition, missing observation, wrong proof/greedy, DP state/transition, implementation, time management, edge cases.</Empty></Card>}
        {past.data && past.data.length > 0 && (
          <Card title="Earlier diagnoses" pad={false}>
            <ul className="divide-y divide-ink-800">{past.data.slice(0, 8).map((t) => <li key={t.id} className="flex items-center gap-2 px-4 py-2 text-sm"><span className="flex-1 text-ink-300">{t.title}</span>{t.problem_id && <button className="text-xs text-ink-400 hover:underline" onClick={() => pd.open(t.problem_id)}>problem</button>}<span className="text-xs text-ink-500">{relTime(t.created_at)}</span></li>)}</ul>
          </Card>
        )}
      </div>
      {pd.drawer}
    </div>
  );
}

function History() {
  const q = useQuery<any[]>("ai.threads", {});
  const pd = useProblemDrawer();
  const KIND: Record<string, string> = { hint: "Hint ladder", solution: "Solution review", review: "Code review", tutor: "Tutor", coach: "Diagnosis", notes: "Notes" };
  return (
    <Card pad={false} subtitle="Hint and solution threads are kept permanently because they determine how a solve is classified">
      {q.loading && !q.data ? <div className="p-4"><Loading /></div> : !q.data?.length ? <Empty icon={<MessageSquare className="h-6 w-6" />} title="No AI activity yet">Hints are requested from a problem's Hints tab, one level at a time.</Empty> : (
        <ul className="divide-y divide-ink-800">
          {q.data.map((t) => (
            <li key={t.id} className="flex flex-wrap items-center gap-2 px-4 py-2.5 text-sm">
              <Badge tone={t.kind === "solution" ? "red" : t.kind === "hint" ? "amber" : "neutral"}>{KIND[t.kind] ?? t.kind}</Badge>
              <span className="flex-1 text-ink-200">{t.title}</span>
              {t.kind === "hint" && <span className="text-xs text-ink-400">reached level {t.hint_level}/4</span>}
              {t.problem_id && <button className="text-xs text-ink-400 hover:underline" onClick={() => pd.open(t.problem_id)}>open problem</button>}
              <span className="w-24 text-right text-xs text-ink-500">{relTime(t.updated_at)}</span>
            </li>
          ))}
        </ul>
      )}
      {pd.drawer}
    </Card>
  );
}

export default function Coach() {
  const route = useRoute();
  const [tab, setTab] = useState<"tutor" | "diagnose" | "history">((route.params.get("tab") as any) || "tutor");
  return (
    <div>
      <PageHeader title="AI Coach" subtitle="Groq-powered tutor and failure diagnosis. Hints and solution review live on each problem." />
      <AiStatus />
      <Tabs value={tab} onChange={setTab} tabs={[{ id: "tutor", label: "Tutor" }, { id: "diagnose", label: "Failure diagnosis" }, { id: "history", label: "All AI activity" }]} />
      {tab === "tutor" && <Tutor />}
      {tab === "diagnose" && <Diagnose />}
      {tab === "history" && <History />}
    </div>
  );
}
