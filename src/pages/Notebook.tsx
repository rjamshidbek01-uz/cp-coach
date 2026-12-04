import { useEffect, useRef, useState } from "react";
import { Brain, Check, Eye, Plus, Trash2 } from "lucide-react";
import { mutate } from "../lib/api";
import { useQuery } from "../lib/hooks";
import { fmtDate, relTime } from "../lib/format";
import { useRoute } from "../lib/router";
import { Badge, Button, Card, Confirm, Empty, ErrorBox, Field, IconButton, Input, Loading, Modal, Note, PageHeader, Select, Tabs, Textarea, useAction } from "../components/ui";
import { ObservationForm, PlatformBadge, useProblemDrawer } from "../components/domain";
import { TopicSelect } from "./Problems";

function MistakeModal({ m, onClose }: { m: any; onClose: () => void }) {
  const cats = useQuery<any[]>("notebook.categories");
  const [f, setF] = useState<any>({ category: "observation", title: "", description: "", failed_approach: "", lesson: "", topic: "", ...m });
  const { run, busy } = useAction();
  const set = (k: string) => (e: any) => setF({ ...f, [k]: e.target.value });
  return (
    <Modal open onClose={onClose} title={m?.id ? "Edit mistake" : "Record a mistake"} wide
      footer={<><Button variant="ghost" onClick={onClose}>Cancel</Button><Button variant="primary" busy={!!busy} disabled={!f.title.trim()} onClick={async () => {
        const r = await run("s", () => mutate("notebook.save_mistake", { ...f, topic: f.topic || null, problem_id: f.problem_id ?? null }), "Mistake saved");
        if (r) onClose();
      }}>Save mistake</Button></>}>
      <div className="grid grid-cols-2 gap-3">
        <Field label="Title *" className="col-span-2">{(id) => <Input id={id} value={f.title} onChange={set("title")} placeholder="e.g. Assumed the greedy order without proof" />}</Field>
        <Field label="Category">{(id) => <Select id={id} value={f.category} onChange={set("category")}>{(cats.data ?? []).map((c) => <option key={c.id} value={c.id}>{c.name}</option>)}</Select>}</Field>
        <Field label="Topic">{(id) => <TopicSelect id={id} allowGroups={false} value={f.topic ?? ""} onChange={(v) => setF({ ...f, topic: v })} />}</Field>
        <Field label="What happened" className="col-span-2">{(id) => <Textarea id={id} value={f.description ?? ""} onChange={set("description")} />}</Field>
        <Field label="Approach that failed" className="col-span-2">{(id) => <Textarea id={id} value={f.failed_approach ?? ""} onChange={set("failed_approach")} />}</Field>
        <Field label="Lesson" hint="A lesson schedules this mistake for active recall" className="col-span-2">{(id) => <Textarea id={id} value={f.lesson ?? ""} onChange={set("lesson")} />}</Field>
      </div>
    </Modal>
  );
}

function Mistakes({ open }: { open: (id: number) => void }) {
  const cats = useQuery<any[]>("notebook.categories");
  const [cat, setCat] = useState("");
  const q = useQuery<any[]>("notebook.mistakes", { category: cat || null });
  const [edit, setEdit] = useState<any>(null);
  const [del, setDel] = useState<any>(null);
  const catName = (id: string) => cats.data?.find((c) => c.id === id)?.name ?? id;
  return (
    <Card title="Mistake notebook" subtitle="Each entry records why an attempt failed, not just that it failed"
      actions={<>
        <Select aria-label="Category" value={cat} onChange={(e) => setCat(e.target.value)} className="h-7 w-56 text-xs"><option value="">All categories</option>{(cats.data ?? []).map((c) => <option key={c.id} value={c.id}>{c.name}</option>)}</Select>
        <Button size="sm" icon={<Plus className="h-3.5 w-3.5" />} onClick={() => setEdit({})}>Record mistake</Button>
      </>}>
      {q.loading && !q.data ? <Loading /> : q.error ? <ErrorBox error={q.error} /> : !q.data?.length ? (
        <Empty title={cat ? "No mistakes in this category" : "No mistakes recorded"}>Record mistakes from a problem's attempt form, from the AI coach's failure diagnosis, or here.</Empty>
      ) : (
        <ul className="divide-y divide-ink-800">
          {q.data.map((m) => (
            <li key={m.id} className="py-3">
              <div className="flex flex-wrap items-center gap-2">
                <button className="font-medium text-ink-100 hover:underline" onClick={() => setEdit(m)}>{m.title}</button>
                <Badge tone="amber">{catName(m.category)}</Badge>
                {m.topic && <Badge>{m.topic}</Badge>}
                <span className="text-xs text-ink-500">{fmtDate(m.created_at)}</span>
                <div className="ml-auto"><IconButton label={`Delete ${m.title}`} onClick={() => setDel(m)}><Trash2 className="h-3.5 w-3.5" /></IconButton></div>
              </div>
              {m.problem_name && <div className="mt-1 flex items-center gap-2 text-xs"><button className="text-ink-300 hover:underline" onClick={() => open(m.problem_id)}>{m.problem_name}</button><PlatformBadge p={m.platform} /></div>}
              {m.description && <p className="mt-1 text-sm text-ink-300">{m.description}</p>}
              {m.lesson && <p className="mt-1 text-sm"><span className="text-xs uppercase tracking-wider text-accent-400">Lesson</span> <span className="text-ink-200">{m.lesson}</span></p>}
            </li>
          ))}
        </ul>
      )}
      {edit && <MistakeModal m={edit} onClose={() => setEdit(null)} />}
      <Confirm open={!!del} onClose={() => setDel(null)} title="Delete mistake?" confirmLabel={`Delete “${del?.title ?? ""}”`} body={<p>Its recall schedule is removed too.</p>} onConfirm={() => mutate("notebook.delete_mistake", { id: del.id })} />
    </Card>
  );
}

const OBS_FIELDS: [string, string][] = [["math_property", "Mathematical property"], ["tempting_failure", "Tempting approach that fails"], ["central_insight", "Central insight"], ["technique", "Technique"], ["edge_cases", "Edge cases"], ["learned", "Learned"]];

function Observations({ open }: { open: (id: number) => void }) {
  const q = useQuery<any[]>("notebook.observations");
  const [adding, setAdding] = useState(false);
  const [del, setDel] = useState<any>(null);
  const { run, busy } = useAction();
  const drafts = (q.data ?? []).filter((o) => !o.approved);
  const approved = (q.data ?? []).filter((o) => o.approved);
  const Item = ({ o }: { o: any }) => (
    <li className="py-3">
      <div className="flex flex-wrap items-start gap-2">
        <p className="min-w-0 flex-1 text-sm text-ink-100">{o.key_observation}</p>
        {!o.approved && <Button size="sm" variant="primary" icon={<Check className="h-3.5 w-3.5" />} busy={busy === "a" + o.id} onClick={() => run("a" + o.id, () => mutate("notebook.approve_observation", { id: o.id }), "Approved and scheduled for recall")}>Approve</Button>}
        <IconButton label="Delete observation" onClick={() => setDel(o)}><Trash2 className="h-3.5 w-3.5" /></IconButton>
      </div>
      <dl className="mt-1 grid gap-x-6 gap-y-0.5 text-xs md:grid-cols-2">
        {OBS_FIELDS.filter(([k]) => o[k]).map(([k, l]) => <div key={k}><dt className="inline text-ink-500">{l}: </dt><dd className="inline text-ink-300">{o[k]}</dd></div>)}
      </dl>
      <div className="mt-1.5 flex flex-wrap items-center gap-2 text-xs text-ink-500">
        {o.problem_name && <><button className="text-ink-300 hover:underline" onClick={() => open(o.problem_id)}>{o.problem_name}</button><PlatformBadge p={o.platform} /></>}
        {o.ai_structured && <Badge tone="violet" title="Structured by AI from your notes">AI-structured</Badge>}
        {o.approved && o.next_review && <span>next recall {relTime(o.next_review)} · {o.reviews ?? 0} reviews</span>}
      </div>
    </li>
  );
  return (
    <div className="space-y-4">
      {drafts.length > 0 && (
        <Card title={`Drafts awaiting approval (${drafts.length})`} subtitle="AI-structured notes are not used for recall until you check and approve them">
          <ul className="divide-y divide-ink-800">{drafts.map((o) => <Item key={o.id} o={o} />)}</ul>
        </Card>
      )}
      <Card title="Observations" subtitle="Key insights you want to be able to recall without notes" actions={<Button size="sm" icon={<Plus className="h-3.5 w-3.5" />} onClick={() => setAdding(true)}>Add observation</Button>}>
        {q.loading && !q.data ? <Loading /> : q.error ? <ErrorBox error={q.error} /> : !approved.length ? <Empty title="No observations yet">After solving (or failing) a problem, write down the single observation that unlocks it. It is then scheduled for active recall.</Empty> : (
          <ul className="divide-y divide-ink-800">{approved.map((o) => <Item key={o.id} o={o} />)}</ul>
        )}
      </Card>
      <Modal open={adding} onClose={() => setAdding(false)} title="Add an observation" wide><ObservationForm onDone={() => setAdding(false)} /></Modal>
      <Confirm open={!!del} onClose={() => setDel(null)} title="Delete observation?" confirmLabel="Delete observation" body={<p>Its recall history schedule is removed too.</p>} onConfirm={() => mutate("notebook.delete_observation", { id: del.id })} />
    </div>
  );
}

const RECALL_OUTCOMES = [
  { id: "independent", label: "Recalled independently", tone: "primary" },
  { id: "partial", label: "Partially", tone: "secondary" },
  { id: "needed_reminder", label: "Needed a reminder", tone: "secondary" },
  { id: "forgot", label: "Forgot", tone: "ghost" },
];

function AnswerView({ a }: { a: any }) {
  if (a.observations) {
    return (
      <div className="space-y-2 text-sm">
        {a.observations.length ? a.observations.map((o: any, i: number) => <p key={i} className="text-ink-100">{o.key_observation}{o.technique && <span className="text-ink-400"> — {o.technique}</span>}</p>) : <p className="text-ink-400">No observation recorded for this problem.</p>}
        {a.notes && <p className="whitespace-pre-wrap text-ink-300">{a.notes}</p>}
      </div>
    );
  }
  const labels: Record<string, string> = { key_observation: "Key observation", lesson: "Lesson", description: "What happened", failed_approach: "Failed approach", ...Object.fromEntries(OBS_FIELDS) };
  const entries = Object.entries(a).filter(([, v]) => v);
  if (!entries.length) return <p className="text-sm text-ink-400">No stored answer: compare against your own understanding of the topic, or open its notes in the Dependency Graph.</p>;
  return <dl className="space-y-1.5 text-sm">{entries.map(([k, v]) => <div key={k}><dt className="text-xs uppercase tracking-wider text-ink-500">{labels[k] ?? k}</dt><dd className="text-ink-100">{String(v)}</dd></div>)}</dl>;
}

function Recall() {
  const q = useQuery<any>("srs.due", { limit: 50 });
  const [idx, setIdx] = useState(0);
  const [response, setResponse] = useState("");
  const [answer, setAnswer] = useState<any>(null);
  const [accuracy, setAccuracy] = useState(70);
  const started = useRef(Date.now());
  const { run, busy } = useAction();
  const items = q.data?.due ?? [];
  const item = items[Math.min(idx, items.length - 1)];
  useEffect(() => { started.current = Date.now(); setResponse(""); setAnswer(null); setAccuracy(70); }, [item?.id]);
  if (q.loading && !q.data) return <Loading rows={4} />;
  if (q.error) return <ErrorBox error={q.error} />;
  if (!item) return <Card><Empty icon={<Brain className="h-6 w-6" />} title="Nothing due for recall">{q.data.upcoming_7d ? `${q.data.upcoming_7d} item(s) become due in the next 7 days.` : "Approve observations and record mistakes with lessons to build your recall deck."}</Empty></Card>;
  const submit = async (outcome: string) => {
    const r = await run(outcome, () => mutate("srs.submit", { review_id: item.id, outcome, accuracy: outcome === "forgot" ? 0 : accuracy, seconds: Math.round((Date.now() - started.current) / 1000), response: response || null }));
    if (r) setIdx(0);
  };
  const p = item.prompt;
  return (
    <div className="space-y-4">
      <div className="flex items-center gap-3 text-sm text-ink-400"><Badge tone="blue">{items.length} due</Badge><span>Answer from memory first, then reveal and grade yourself honestly.</span></div>
      <Card title={<span className="flex items-center gap-2">{p.title}<Badge>{item.item_type}</Badge>{p.platform && <PlatformBadge p={p.platform} />}</span>} subtitle={item.repetitions ? `Reviewed ${item.repetitions} time(s); last interval ${Math.round(item.interval_days)} d` : "First recall"}>
        <p className="mb-3 text-ink-200">{p.question}</p>
        <Textarea aria-label="Your answer from memory" rows={4} value={response} onChange={(e) => setResponse(e.target.value)} placeholder="Write what you remember before revealing…" disabled={!!answer} />
        {!answer ? (
          <div className="mt-3 flex gap-2">
            <Button variant="primary" icon={<Eye className="h-4 w-4" />} busy={busy === "rev"} onClick={async () => { const a = await run("rev", () => mutate("srs.reveal", { id: item.id })); if (a) setAnswer(a); }}>Reveal answer</Button>
            <Button variant="ghost" onClick={() => setIdx((idx + 1) % items.length)}>Skip for now</Button>
          </div>
        ) : (
          <div className="mt-4 space-y-4">
            <div className="rounded-md border border-ink-700 bg-ink-850 p-3"><AnswerView a={answer} /></div>
            <Field label={`How accurate was your answer? ${accuracy}%`}>{(id) => <input id={id} type="range" min={0} max={100} step={10} value={accuracy} onChange={(e) => setAccuracy(Number(e.target.value))} className="w-full accent-emerald-500" />}</Field>
            <div className="flex flex-wrap gap-2">{RECALL_OUTCOMES.map((o) => <Button key={o.id} variant={o.tone as any} busy={busy === o.id} onClick={() => submit(o.id)}>{o.label}</Button>)}</div>
          </div>
        )}
      </Card>
      <Note>Intervals follow SM-2: recalls that needed a reminder count as failures for scheduling, so the item comes back sooner.</Note>
    </div>
  );
}

export default function Notebook() {
  const route = useRoute();
  const [tab, setTab] = useState<"recall" | "observations" | "mistakes">((route.params.get("tab") as any) || "recall");
  const pd = useProblemDrawer();
  return (
    <div>
      <PageHeader title="Notebook" subtitle="Observations, mistakes and active recall" />
      <Tabs value={tab} onChange={setTab} tabs={[{ id: "recall", label: "Active recall" }, { id: "observations", label: "Observations" }, { id: "mistakes", label: "Mistakes" }]} />
      {tab === "recall" && <Recall />}
      {tab === "observations" && <Observations open={pd.open} />}
      {tab === "mistakes" && <Mistakes open={pd.open} />}
      {pd.drawer}
    </div>
  );
}
