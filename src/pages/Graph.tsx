import { useMemo, useState } from "react";
import { Check, Plus, Sparkles, Trash2, X } from "lucide-react";
import { mutate } from "../lib/api";
import { useLocalState, useQuery } from "../lib/hooks";
import { Badge, Button, Card, Empty, ErrorBox, Field, IconButton, Input, Loading, Note, PageHeader, Select, Table, Td, cx, useAction } from "../components/ui";
import { SERIES } from "../components/charts";

const LABEL_COLOR: Record<string, string> = { strong: SERIES[5], solid: SERIES[0], developing: SERIES[3], weak: SERIES[7] };
const nodeColor = (n: any) => LABEL_COLOR[n?.label] ?? "#3a4352";

/** Prerequisites → topic → dependents, drawn as three columns. */
function Neighbourhood({ topic, nodes, edges, onPick }: { topic: string; nodes: Record<string, any>; edges: any[]; onPick: (id: string) => void }) {
  const live = edges.filter((e) => e.status !== "rejected" && e.relation === "prerequisite");
  const pre = live.filter((e) => e.to === topic);
  const post = live.filter((e) => e.from === topic);
  const rows = Math.max(pre.length, post.length, 1);
  const H = Math.max(120, rows * 40 + 20), W = 720, colX = [20, 270, 520], bw = 180, bh = 30;
  const y = (i: number, n: number) => H / 2 - (n * 40) / 2 + i * 40 + 5;
  const box = (id: string, x: number, yy: number, e?: any, center?: boolean) => {
    const n = nodes[id];
    return (
      <g key={id + x} className="cursor-pointer" onClick={() => onPick(id)}>
        <title>{`${n?.name ?? id} — ${n?.label ?? "no data"}${e?.status === "suggested" ? " (AI suggestion, not approved)" : ""}`}</title>
        <rect x={x} y={yy} width={bw} height={bh} rx={6} fill={center ? "#18202b" : "#121821"} stroke={e?.status === "suggested" ? SERIES[6] : center ? "#34d399" : "#2a3340"} strokeDasharray={e?.status === "suggested" ? "4 3" : undefined} strokeWidth={center ? 2 : 1} />
        <circle cx={x + 14} cy={yy + bh / 2} r={5} fill={nodeColor(n)} />
        <text x={x + 26} y={yy + bh / 2 + 4} fontSize={12} fill="#d6dce5">{(n?.name ?? id).slice(0, 24)}</text>
      </g>
    );
  };
  const cy = H / 2 - bh / 2;
  return (
    <svg viewBox={`0 0 ${W} ${H}`} className="w-full" role="img" aria-label={`Prerequisites and dependents of ${nodes[topic]?.name}`}>
      {pre.map((e, i) => <path key={"pl" + i} d={`M${colX[0] + bw},${y(i, pre.length) + bh / 2} C${colX[1] - 40},${y(i, pre.length) + bh / 2} ${colX[0] + bw + 40},${cy + bh / 2} ${colX[1]},${cy + bh / 2}`} fill="none" stroke={e.status === "suggested" ? SERIES[6] : "#4b5563"} strokeDasharray={e.status === "suggested" ? "4 3" : undefined} strokeWidth={1.5} />)}
      {post.map((e, i) => <path key={"ql" + i} d={`M${colX[1] + bw},${cy + bh / 2} C${colX[2] - 40},${cy + bh / 2} ${colX[1] + bw + 40},${y(i, post.length) + bh / 2} ${colX[2]},${y(i, post.length) + bh / 2}`} fill="none" stroke={e.status === "suggested" ? SERIES[6] : "#4b5563"} strokeDasharray={e.status === "suggested" ? "4 3" : undefined} strokeWidth={1.5} />)}
      {pre.map((e, i) => box(e.from, colX[0], y(i, pre.length), e))}
      {box(topic, colX[1], cy, undefined, true)}
      {post.map((e, i) => box(e.to, colX[2], y(i, post.length), e))}
      {!pre.length && <text x={colX[0]} y={H / 2} fontSize={11} fill="#6b7280">no prerequisites recorded</text>}
      {!post.length && <text x={colX[2]} y={H / 2} fontSize={11} fill="#6b7280">nothing depends on this yet</text>}
    </svg>
  );
}

function TopicPanel({ topic, g, onPick }: { topic: string; g: any; onPick: (id: string) => void }) {
  const nodes = useMemo(() => Object.fromEntries(g.nodes.map((n: any) => [n.id, n])), [g.nodes]);
  const n = nodes[topic];
  const check = useQuery<any>("graph.check", { topic });
  const { run, busy } = useAction();
  const [newPre, setNewPre] = useState("");
  const [aiNote, setAiNote] = useState<any>(null);
  const related = g.edges.filter((e: any) => (e.to === topic || e.from === topic) && e.status !== "rejected");
  return (
    <div className="space-y-4">
      <Card title={n.name} subtitle={`${n.attempts} attempts · ${n.independent} independent`}
        actions={<Badge tone={n.label === "weak" ? "red" : n.label === "strong" ? "green" : "neutral"}>{n.confidence != null && n.label !== "insufficient data" ? `${n.label} · ${Math.round(n.confidence * 100)}%` : n.label}</Badge>}>
        <Neighbourhood topic={topic} nodes={nodes} edges={g.edges} onPick={onPick} />
        <div className="mt-3 flex flex-wrap items-center gap-3 border-t border-ink-800 pt-3">
          <span className="text-sm text-ink-300">Your confidence</span>
          <div className="flex gap-1" role="radiogroup" aria-label="Self-assessed confidence">
            {[1, 2, 3, 4, 5].map((c) => (
              <button key={c} role="radio" aria-checked={n.self_assessment === c} onClick={() => run("sa", () => mutate("graph.self_assess", { topic, confidence: c }))}
                className={cx("h-7 w-7 rounded-md border text-sm", n.self_assessment === c ? "border-accent-500 bg-accent-500/15 text-accent-300" : "border-ink-700 text-ink-300 hover:bg-ink-800")}>{c}</button>
            ))}
          </div>
          <span className="text-xs text-ink-500">Used when there is no problem evidence yet.</span>
        </div>
      </Card>
      <Card title="Prerequisite check" subtitle="Walks approved prerequisites up to three levels deep">
        {check.loading && !check.data ? <Loading rows={2} /> : check.error ? <ErrorBox error={check.error} /> : (
          <div className="space-y-3 text-sm">
            {check.data.gaps.length === 0 && check.data.unverified.length === 0 && check.data.ok.length === 0 && <p className="text-ink-400">No approved prerequisites recorded for this topic.</p>}
            {check.data.gaps.length > 0 && <div><div className="mb-1 text-xs font-medium uppercase tracking-wider text-red-300">Missing prerequisites</div><ul className="space-y-1">{check.data.gaps.map((x: any) => <li key={x.id}><button className="text-ink-100 hover:underline" onClick={() => onPick(x.id)}>{x.name}</button> <span className="text-ink-400">— {x.reason}</span></li>)}</ul></div>}
            {check.data.unverified.length > 0 && <div><div className="mb-1 text-xs font-medium uppercase tracking-wider text-amber-300">Not yet assessed</div><ul className="space-y-1">{check.data.unverified.map((x: any) => <li key={x.id}><button className="text-ink-100 hover:underline" onClick={() => onPick(x.id)}>{x.name}</button> <span className="text-ink-400">— {x.reason}</span></li>)}</ul></div>}
            {check.data.ok.length > 0 && <div><div className="mb-1 text-xs font-medium uppercase tracking-wider text-ink-400">In place</div><ul className="space-y-1">{check.data.ok.map((x: any) => <li key={x.id} className="text-ink-300">{x.name} <span className="text-ink-500">— {x.reason}</span></li>)}</ul></div>}
          </div>
        )}
      </Card>
      <Card title="Edges" pad={false} actions={<Button size="sm" icon={<Sparkles className="h-3.5 w-3.5" />} busy={busy === "ai"} onClick={async () => { const r = await run("ai", () => mutate("ai.suggest_edges", { topic })); if (r) setAiNote(r); }}>Suggest prerequisites (AI)</Button>}>
        {aiNote && <div className="p-3"><Note>{aiNote.suggested.length} suggestion(s) added as unapproved edges{aiNote.rejected.length ? `; ${aiNote.rejected.length} rejected (unknown topic or cycle)` : ""}. {aiNote.note}</Note></div>}
        {related.length ? (
          <Table head={["From", "", "To", "Origin", "Status", ""]}>
            {related.map((e: any) => (
              <tr key={e.from + e.to + e.relation}>
                <Td><button className="hover:underline" onClick={() => onPick(e.from)}>{nodes[e.from]?.name ?? e.from}</button></Td>
                <Td className="text-xs text-ink-500">{e.relation}</Td>
                <Td><button className="hover:underline" onClick={() => onPick(e.to)}>{nodes[e.to]?.name ?? e.to}</button></Td>
                <Td><Badge tone={e.origin === "ai_suggested" ? "violet" : "neutral"}>{e.origin === "ai_suggested" ? "AI suggestion" : e.origin}</Badge>{e.note && <div className="mt-0.5 max-w-xs text-xs text-ink-500">{e.note}</div>}</Td>
                <Td><Badge tone={e.status === "approved" ? "green" : "amber"}>{e.status}</Badge></Td>
                <Td className="whitespace-nowrap text-right">
                  {e.status === "suggested" && <><IconButton label="Approve edge" onClick={() => run("e", () => mutate("graph.set_edge_status", { ...e, status: "approved" }))}><Check className="h-3.5 w-3.5" /></IconButton><IconButton label="Reject edge" onClick={() => run("e", () => mutate("graph.set_edge_status", { ...e, status: "rejected" }))}><X className="h-3.5 w-3.5" /></IconButton></>}
                  {e.origin === "user" && <IconButton label="Delete edge" onClick={() => run("e", () => mutate("graph.delete_edge", e))}><Trash2 className="h-3.5 w-3.5" /></IconButton>}
                </Td>
              </tr>
            ))}
          </Table>
        ) : <div className="p-4 text-sm text-ink-400">No edges.</div>}
        <div className="flex items-end gap-2 border-t border-ink-800 p-3">
          <Field label="Add a prerequisite" className="flex-1">{(id) => <Select id={id} value={newPre} onChange={(e) => setNewPre(e.target.value)}><option value="">Choose a topic…</option>{g.nodes.filter((x: any) => x.id !== topic).map((x: any) => <option key={x.id} value={x.id}>{x.name}</option>)}</Select>}</Field>
          <Button icon={<Plus className="h-4 w-4" />} disabled={!newPre} busy={busy === "add"} onClick={async () => { const r = await run("add", () => mutate("graph.add_edge", { from: newPre, to: topic, relation: "prerequisite" }), "Edge added"); if (r) setNewPre(""); }}>Add</Button>
        </div>
      </Card>
    </div>
  );
}

export default function Graph() {
  const q = useQuery<any>("graph.get");
  const tax = useQuery<any>("taxonomy.topics");
  const [topic, setTopic] = useLocalState("graph.topic", "");
  const [filter, setFilter] = useState("");
  if (q.loading && !q.data) return <Loading rows={8} />;
  if (q.error) return <ErrorBox error={q.error} onRetry={q.reload} />;
  const g = q.data;
  const suggested = g.edges.filter((e: any) => e.status === "suggested");
  const groups = tax.data?.groups ?? [];
  const sel = topic && g.nodes.some((n: any) => n.id === topic) ? topic : "";
  const f = filter.toLowerCase();
  return (
    <div>
      <PageHeader title="Dependency Graph" subtitle="Topic prerequisites, your evidence per topic, and gaps that block progress" />
      {suggested.length > 0 && <div className="mb-4"><Note>{suggested.length} AI-suggested edge(s) await review. Suggestions are never used for gap detection until you approve them.</Note></div>}
      <div className="grid gap-4 lg:grid-cols-[280px_1fr]">
        <Card pad={false} className="lg:max-h-[calc(100vh-170px)] lg:overflow-y-auto">
          <div className="sticky top-0 z-10 border-b border-ink-800 bg-ink-900 p-2"><Input aria-label="Filter topics" placeholder="Filter topics…" value={filter} onChange={(e) => setFilter(e.target.value)} /></div>
          {groups.map((gr: any) => {
            const ns = g.nodes.filter((n: any) => n.group === gr.id && n.name.toLowerCase().includes(f));
            if (!ns.length) return null;
            return (
              <div key={gr.id} className="py-1">
                <div className="px-3 pb-1 pt-2 text-[11px] font-semibold uppercase tracking-wider text-ink-500">{gr.name}</div>
                {ns.map((n: any) => (
                  <button key={n.id} onClick={() => setTopic(n.id)} className={cx("flex w-full items-center gap-2 px-3 py-1.5 text-left text-sm", sel === n.id ? "bg-ink-800 text-ink-50" : "text-ink-300 hover:bg-ink-850")}>
                    <span className="h-2 w-2 shrink-0 rounded-full" style={{ background: nodeColor(n) }} />
                    <span className="flex-1 truncate">{n.name}</span>
                    {n.attempts > 0 && <span className="font-mono text-[11px] text-ink-500">{n.attempts}</span>}
                  </button>
                ))}
              </div>
            );
          })}
          <div className="flex flex-wrap gap-3 border-t border-ink-800 p-3 text-[11px] text-ink-400">
            {Object.entries(LABEL_COLOR).map(([k, c]) => <span key={k} className="flex items-center gap-1"><span className="h-2 w-2 rounded-full" style={{ background: c }} />{k}</span>)}
            <span className="flex items-center gap-1"><span className="h-2 w-2 rounded-full bg-[#3a4352]" />no data</span>
          </div>
        </Card>
        <div>{sel ? <TopicPanel key={sel} topic={sel} g={g} onPick={setTopic} /> : <Card><Empty title="Choose a topic">Select a topic to see its prerequisites, what depends on it, and whether any prerequisite is a gap.</Empty></Card>}</div>
      </div>
    </div>
  );
}
