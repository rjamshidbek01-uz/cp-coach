import { useState } from "react";
import { Link2, Sparkles } from "lucide-react";
import { call, mutate } from "../lib/api";
import { useLocalState, useQuery } from "../lib/hooks";
import { platformName, relTime } from "../lib/format";
import { useRoute } from "../lib/router";
import { Badge, Button, Card, Empty, ErrorBox, Field, FileButton, Input, Loading, Note, PageHeader, Select, Table, Tabs, Td, Textarea, useAction } from "../components/ui";
import { DifficultyBadge, PlatformBadge, StatusBadge, useProblemDrawer } from "../components/domain";

function TopicSelect({ value, onChange, id, allowGroups = true }: { value: string; onChange: (v: string) => void; id?: string; allowGroups?: boolean }) {
  const t = useQuery<any>("taxonomy.topics");
  return (
    <Select id={id} value={value} onChange={(e) => onChange(e.target.value)}>
      <option value="">Any topic</option>
      {allowGroups && <optgroup label="Topic groups">{(t.data?.groups ?? []).map((g: any) => <option key={"g" + g.id} value={g.id}>{g.name}</option>)}</optgroup>}
      <optgroup label="Topics">{(t.data?.topics ?? []).map((x: any) => <option key={x.id} value={x.id}>{x.name}</option>)}</optgroup>
    </Select>
  );
}
export { TopicSelect };

function Explorer({ open }: { open: (id: number) => void }) {
  const facets = useQuery<any>("problems.facets");
  const [f, setF] = useLocalState<any>("problems.filters", { query: "", platform: "", min_rating: "", max_rating: "", topic: "", status: "", max_minutes: "", sort: "rating", contest: "" });
  const [page, setPage] = useState(0);
  const limit = 50;
  const args = {
    query: f.query || null, platforms: f.platform ? [f.platform] : null, min_rating: f.min_rating ? Number(f.min_rating) : null, max_rating: f.max_rating ? Number(f.max_rating) : null,
    topic: f.topic || null, status: f.status || null, max_minutes: f.max_minutes ? Number(f.max_minutes) : null, sort: f.sort, contest: f.contest || null, limit, offset: page * limit,
  };
  const q = useQuery<any>("problems.search", args);
  const set = (k: string) => (e: any) => { setPage(0); setF({ ...f, [k]: e.target.value }); };
  const topics = (facets.data?.topics ?? []).filter((t: any) => t.group === t.id || true);
  return (
    <div className="space-y-3">
      <div className="grid grid-cols-2 gap-2 md:grid-cols-4 xl:grid-cols-8">
        <Input aria-label="Search" placeholder="Name, ID or contest" value={f.query} onChange={set("query")} className="col-span-2" />
        <Select aria-label="Platform" value={f.platform} onChange={set("platform")}><option value="">All platforms</option>{(facets.data?.platforms ?? []).map((p: any) => <option key={p.platform} value={p.platform}>{platformName(p.platform)} ({p.count})</option>)}</Select>
        <Select aria-label="Topic" value={f.topic} onChange={set("topic")}><option value="">Any topic</option>{topics.map((t: any) => <option key={t.id} value={t.id}>{t.name}</option>)}</Select>
        <Input aria-label="Minimum rating" type="number" placeholder="Min rating" value={f.min_rating} onChange={set("min_rating")} />
        <Input aria-label="Maximum rating" type="number" placeholder="Max rating" value={f.max_rating} onChange={set("max_rating")} />
        <Select aria-label="Status" value={f.status} onChange={set("status")}>
          <option value="">Any status</option><option value="unsolved">Not solved</option><option value="untouched">Never attempted</option><option value="attempted_unsolved">Attempted, not solved</option><option value="solved">Solved</option>
        </Select>
        <Select aria-label="Sort" value={f.sort} onChange={set("sort")}>
          <option value="rating">Difficulty ↑</option><option value="rating_desc">Difficulty ↓</option><option value="recent">Newest contests</option><option value="last_attempt">Last attempted</option><option value="priority">Priority</option><option value="name">Name</option>
        </Select>
        <Input aria-label="Contest" placeholder="Contest (e.g. IOI, Gold)" value={f.contest} onChange={set("contest")} className="col-span-2" />
        <Input aria-label="Max estimated minutes" type="number" placeholder="Max est. minutes" value={f.max_minutes} onChange={set("max_minutes")} />
        <Button variant="ghost" onClick={() => { setPage(0); setF({ query: "", platform: "", min_rating: "", max_rating: "", topic: "", status: "", max_minutes: "", sort: "rating", contest: "" }); }}>Clear filters</Button>
      </div>
      <Card pad={false} title={q.data ? `${q.data.total.toLocaleString()} problems` : "Problems"} subtitle="Difficulty is mapped to the Codeforces scale; the original label is shown first."
        actions={q.data && q.data.total > limit && <>
          <Button size="sm" variant="ghost" disabled={page === 0} onClick={() => setPage(page - 1)}>← Prev</Button>
          <span className="text-xs text-ink-400">{page * limit + 1}–{Math.min(q.data.total, (page + 1) * limit)}</span>
          <Button size="sm" variant="ghost" disabled={(page + 1) * limit >= q.data.total} onClick={() => setPage(page + 1)}>Next →</Button>
        </>}>
        {q.error ? <div className="p-4"><ErrorBox error={q.error} /></div> : q.loading && !q.data ? <div className="p-4"><Loading rows={8} /></div> : !q.data.items.length ? (
          <Empty title="No problems match">{facets.data?.platforms?.length ? "Widen the filters." : "The catalogue is empty — synchronise sources first (Sources & Sync)."}</Empty>
        ) : (
          <Table head={["Problem", "Platform", "Difficulty", "Topics", "Est.", "Status"]}>
            {q.data.items.map((p: any) => (
              <tr key={p.id} className="cursor-pointer hover:bg-ink-850" onClick={() => open(p.id)}>
                <Td><div className="text-ink-100">{p.name}</div><div className="text-xs text-ink-500">{p.external_id}{p.contest_name ? ` · ${p.contest_name}` : ""}</div></Td>
                <Td><PlatformBadge p={p.platform} /></Td>
                <Td><DifficultyBadge p={p} /></Td>
                <Td className="max-w-[260px]"><div className="truncate text-xs text-ink-400">{(p.tags ?? []).join(", ")}</div></Td>
                <Td className="whitespace-nowrap text-xs text-ink-400">{p.est_minutes ? `${p.est_minutes}m` : "—"}</Td>
                <Td><StatusBadge status={p.status} assistance={p.assistance} />{p.last_attempt_at && <div className="mt-0.5 text-[11px] text-ink-500">{relTime(p.last_attempt_at)}</div>}</Td>
              </tr>
            ))}
          </Table>
        )}
      </Card>
    </div>
  );
}

function Recommend({ open }: { open: (id: number) => void }) {
  const [r, setR] = useLocalState<any>("problems.rec", { topic: "", count: 8, rating_offset: 200, purpose: "tst", max_minutes: "", platform: "" });
  const [res, setRes] = useState<any[] | null>(null);
  const { run, busy } = useAction();
  const set = (k: string) => (e: any) => setR({ ...r, [k]: e.target.value });
  const go = async () => {
    const x = await run("rec", () => call<any[]>("recommend", { topic: r.topic || null, count: Number(r.count), rating_offset: Number(r.rating_offset), purpose: r.purpose, max_minutes: r.max_minutes ? Number(r.max_minutes) : null, platforms: r.platform ? [r.platform] : null }));
    if (x) setRes(x);
  };
  return (
    <div className="space-y-4">
      <Card>
        <div className="grid grid-cols-2 gap-3 md:grid-cols-6">
          <Field label="Topic" className="col-span-2">{(id) => <TopicSelect id={id} value={r.topic} onChange={(v) => setR({ ...r, topic: v })} />}</Field>
          <Field label="Purpose">{(id) => <Select id={id} value={r.purpose} onChange={set("purpose")}><option value="tst">TST / olympiad</option><option value="cf">Codeforces rating</option><option value="upsolve">Upsolve</option><option value="general">General</option></Select>}</Field>
          <Field label="Above your level" hint="rating points">{(id) => <Input id={id} type="number" step={50} value={r.rating_offset} onChange={set("rating_offset")} />}</Field>
          <Field label="Max minutes">{(id) => <Input id={id} type="number" value={r.max_minutes} onChange={set("max_minutes")} />}</Field>
          <Field label="How many">{(id) => <Input id={id} type="number" min={1} max={30} value={r.count} onChange={set("count")} />}</Field>
        </div>
        <div className="mt-3 flex items-center gap-3">
          <Button variant="primary" icon={<Sparkles className="h-4 w-4" />} busy={busy === "rec"} onClick={go}>Recommend</Button>
          <span className="text-xs text-ink-400">Scored on difficulty fit, your weaknesses, goal relevance, problem quality and novelty — never just the easiest unsolved problems.</span>
        </div>
      </Card>
      {res && (res.length === 0 ? <Card><Empty title="No candidates">Nothing in the local catalogue fits these settings. Widen the topic or synchronise more sources.</Empty></Card> : (
        <div className="grid gap-3 md:grid-cols-2">
          {res.map((p) => (
            <Card key={p.id}>
              <div className="flex items-start justify-between gap-3">
                <button className="text-left font-medium text-ink-100 hover:underline" onClick={() => open(p.id)}>{p.name}</button>
                <span className="font-mono text-xs text-ink-400" title="Overall score">{(p.score * 100).toFixed(0)}</span>
              </div>
              <div className="mt-1.5 flex flex-wrap gap-1.5"><PlatformBadge p={p.platform} /><DifficultyBadge p={p} /><Badge>~{p.est_minutes} min</Badge>{(p.topic_names ?? []).slice(0, 3).map((t: string) => <Badge key={t}>{t}</Badge>)}</div>
              <p className="mt-2 text-xs leading-relaxed text-ink-400">{p.reason}</p>
              <div className="mt-2 flex flex-wrap gap-x-3 gap-y-0.5 text-[11px] text-ink-500">
                {Object.entries(p.score_breakdown ?? {}).map(([k, v]: any) => <span key={k}>{k.replace("_", " ")} <span className="font-mono text-ink-300">{(v * 100).toFixed(0)}</span></span>)}
              </div>
            </Card>
          ))}
        </div>
      ))}
    </div>
  );
}

function Import() {
  const [urls, setUrls] = useState("");
  const [urlRes, setUrlRes] = useState<any[] | null>(null);
  const [text, setText] = useState("");
  const [fmt, setFmt] = useState<"csv" | "json">("csv");
  const [res, setRes] = useState<any>(null);
  const [att, setAtt] = useState("");
  const [attRes, setAttRes] = useState<any>(null);
  const [err, setErr] = useState<any>(null);
  const { run, busy } = useAction();
  return (
    <div className="grid gap-4 lg:grid-cols-2">
      <Card title="Import from URLs" subtitle="One URL per line. Supports every platform; titles are read from the source where possible.">
        <Textarea aria-label="Problem URLs" value={urls} onChange={(e) => setUrls(e.target.value)} className="min-h-[140px] font-mono text-xs" placeholder={"https://codeforces.com/contest/1903/problem/D2\nhttps://oj.uz/problem/view/IOI11_race\nhttps://cses.fi/problemset/task/1633"} />
        <div className="mt-3"><Button variant="primary" icon={<Link2 className="h-4 w-4" />} busy={busy === "urls"} disabled={!urls.trim()} onClick={async () => {
          const r: any = await run("urls", () => mutate("problems.import_urls", { urls }));
          if (r) setUrlRes(r.results);
        }}>Import URLs</Button></div>
        {urlRes && (
          <ul className="mt-3 space-y-1.5 text-xs">
            {urlRes.map((r, i) => (
              <li key={i} className="flex items-start gap-2">
                <Badge tone={!r.ok ? "red" : r.status === "created" ? "green" : "neutral"}>{!r.ok ? "Failed" : r.status === "created" ? "Created" : "Already exists"}</Badge>
                <div className="min-w-0">
                  <div className="truncate text-ink-200">{r.problem ? `${platformName(r.problem.platform)} · ${r.problem.name}` : r.url}</div>
                  {(r.error || r.note) && <div className="text-ink-500">{r.error || r.note}</div>}
                </div>
              </li>
            ))}
          </ul>
        )}
      </Card>
      <Card title="Import problem list (CSV / JSON)" subtitle="Imported problems are labelled as imported, never as collected from the platform.">
        <div className="mb-2 flex gap-2">
          <Select aria-label="Format" value={fmt} onChange={(e) => setFmt(e.target.value as any)} className="w-32"><option value="csv">CSV</option><option value="json">JSON</option></Select>
          <FileButton accept=".csv,.json,.txt" onText={(t, name) => { setText(t); if (name.endsWith(".json")) setFmt("json"); else if (name.endsWith(".csv")) setFmt("csv"); }}>Load file…</FileButton>
        </div>
        <Textarea aria-label="Problem list" value={text} onChange={(e) => setText(e.target.value)} className="min-h-[140px] font-mono text-xs"
          placeholder={fmt === "csv" ? "platform,external_id,name,url,difficulty,tags\nspoj,FENTREE,Fenwick Trees,https://www.spoj.com/problems/FENTREE/,,data structures" : '[{"platform":"spoj","external_id":"FENTREE","name":"Fenwick Trees","url":"https://www.spoj.com/problems/FENTREE/"}]'} />
        <div className="mt-3 flex gap-2"><Button variant="primary" busy={busy === "list"} disabled={!text.trim()} onClick={async () => {
          setErr(null);
          try { setRes(await mutate(fmt === "csv" ? "problems.import_csv" : "problems.import_json", { text })); } catch (e) { setErr(e); }
        }}>Import list</Button></div>
        <div className="mt-3"><ErrorBox error={err} /></div>
        {res && <pre className="mt-3 overflow-x-auto rounded bg-ink-850 p-2 text-xs text-ink-300">{JSON.stringify(res, null, 2)}</pre>}
      </Card>
      <Card title="Import attempt history (CSV)" subtitle="Columns: url (or platform + id), outcome, date, minutes, assistance, hints, confidence, learned" className="lg:col-span-2">
        <Textarea aria-label="Attempts CSV" value={att} onChange={(e) => setAtt(e.target.value)} className="min-h-[100px] font-mono text-xs" placeholder={"url,outcome,date,minutes,assistance\nhttps://codeforces.com/contest/1903/problem/D2,solved,2026-11-20,45,small_hint"} />
        <div className="mt-3 flex gap-2">
          <Button busy={busy === "att"} disabled={!att.trim()} onClick={async () => { const r = await run("att", () => mutate("data.import_attempts_csv", { text: att })); if (r) setAttRes(r); }}>Import attempts</Button>
          <FileButton accept=".csv,.txt" onText={setAtt}>Load CSV file…</FileButton>
        </div>
        {attRes && <div className="mt-3 text-sm">{attRes.imported} imported{attRes.errors.length ? `, ${attRes.errors.length} row(s) skipped:` : "."}<ul className="mt-1 text-xs text-ink-400">{attRes.errors.slice(0, 10).map((e: any, i: number) => <li key={i}>Line {e.line}: {e.error}</li>)}</ul></div>}
      </Card>
      <div className="lg:col-span-2"><Note>SPOJ and Electicode cannot be synchronised automatically (SPOJ is behind a browser challenge; Electicode loads its list in the browser). Import their problems here by URL or list.</Note></div>
    </div>
  );
}

export default function Problems() {
  const route = useRoute();
  const [tab, setTab] = useState<"explore" | "recommend" | "import">((route.params.get("tab") as any) || "explore");
  const pd = useProblemDrawer();
  return (
    <div>
      <PageHeader title="Problems" subtitle="Your local catalogue: collected from platforms, imported, and tracked" />
      <Tabs value={tab} onChange={setTab} tabs={[{ id: "explore", label: "Explorer" }, { id: "recommend", label: "Recommended" }, { id: "import", label: "Import" }]} />
      {tab === "explore" && <Explorer open={pd.open} />}
      {tab === "recommend" && <Recommend open={pd.open} />}
      {tab === "import" && <Import />}
      {pd.drawer}
    </div>
  );
}
