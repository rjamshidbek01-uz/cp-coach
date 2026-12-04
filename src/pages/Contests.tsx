import { useState } from "react";
import { ArrowLeft, ExternalLink, Plus, Trash2 } from "lucide-react";
import { mutate, openExternal } from "../lib/api";
import { useLocalState, useNow, useQuery } from "../lib/hooks";
import { countdown, fmtDate, fmtDateTime, fmtDuration, localInputToIso, platformName, tzLabel } from "../lib/format";
import { go, useRoute } from "../lib/router";
import { Badge, Button, Card, Confirm, Empty, ErrorBox, Field, IconButton, Input, Loading, Modal, Note, PageHeader, Select, Table, Tabs, Td, useAction } from "../components/ui";
import { ContestRunner } from "../components/contest";

function AddContest({ onClose }: { onClose: () => void }) {
  const [f, setF] = useState<any>({ name: "", platform: "", start: "", duration_min: "", url: "", registration: "", eligibility: "" });
  const { run, busy } = useAction();
  const set = (k: string) => (e: any) => setF({ ...f, [k]: e.target.value });
  return (
    <Modal open onClose={onClose} title="Add a contest manually"
      footer={<><Button variant="ghost" onClick={onClose}>Cancel</Button><Button variant="primary" busy={!!busy} disabled={!f.name || !f.start} onClick={async () => {
        const r = await run("a", () => mutate("contests.add_manual", { name: f.name, platform: f.platform || null, start_time: localInputToIso(f.start), duration_min: f.duration_min ? Number(f.duration_min) : null, url: f.url || null, registration_deadline: localInputToIso(f.registration), eligibility: f.eligibility || null }), "Contest added (unverified)");
        if (r) onClose();
      }}>Add contest</Button></>}>
      <div className="grid grid-cols-2 gap-3">
        <Field label="Name *" className="col-span-2">{(id) => <Input id={id} value={f.name} onChange={set("name")} placeholder="e.g. Uzbekistan IOI TST — Day 1" />}</Field>
        <Field label={`Start (${tzLabel()}) *`}>{(id) => <Input id={id} type="datetime-local" value={f.start} onChange={set("start")} />}</Field>
        <Field label="Duration (minutes)">{(id) => <Input id={id} type="number" value={f.duration_min} onChange={set("duration_min")} />}</Field>
        <Field label="Platform / organiser">{(id) => <Input id={id} value={f.platform} onChange={set("platform")} />}</Field>
        <Field label={`Registration deadline (${tzLabel()})`}>{(id) => <Input id={id} type="datetime-local" value={f.registration} onChange={set("registration")} />}</Field>
        <Field label="Official URL" className="col-span-2">{(id) => <Input id={id} value={f.url} onChange={set("url")} />}</Field>
        <Field label="Eligibility" className="col-span-2">{(id) => <Input id={id} value={f.eligibility} onChange={set("eligibility")} />}</Field>
      </div>
      <div className="mt-3"><Note>Manually entered contests are always marked <b>unverified</b>. Check dates on the official page.</Note></div>
    </Modal>
  );
}

function Calendar() {
  const [rel, setRel] = useLocalState("contests.minRel", "0.5");
  const [platform, setPlatform] = useLocalState("contests.platform", "");
  const q = useQuery<any[]>("contests.list", { min_relevance: Number(rel), platforms: platform ? [platform] : null });
  const now = useNow(1000);
  const [add, setAdd] = useState(false);
  const [del, setDel] = useState<any>(null);
  const items = q.data ?? [];
  const byDay: Record<string, any[]> = {};
  items.forEach((c) => (byDay[fmtDate(c.start_time)] ??= []).push(c));
  return (
    <Card title="Upcoming contests" subtitle={`All times ${tzLabel()}. Dates come from the platforms; manual entries are marked unverified.`}
      actions={<>
        <Select aria-label="Relevance" value={rel} onChange={(e) => setRel(e.target.value)} className="h-7 w-44 text-xs"><option value="0.75">Most relevant</option><option value="0.5">Relevant</option><option value="0">All</option></Select>
        <Select aria-label="Platform" value={platform} onChange={(e) => setPlatform(e.target.value)} className="h-7 w-36 text-xs"><option value="">All platforms</option>{["codeforces", "atcoder", "codechef", "usaco", "dmoj", "robocontest", "manual"].map((p) => <option key={p} value={p}>{platformName(p)}</option>)}</Select>
        <Button size="sm" icon={<Plus className="h-3.5 w-3.5" />} onClick={() => setAdd(true)}>Add manually</Button>
      </>}>
      {q.loading && !q.data ? <Loading /> : q.error ? <ErrorBox error={q.error} /> : !items.length ? <Empty title="No upcoming contests">Synchronise Codeforces, AtCoder, CodeChef, DMOJ and RoboContest in Sources & Sync.</Empty> : (
        <div className="space-y-4">
          {Object.entries(byDay).map(([day, cs]) => (
            <div key={day}>
              <div className="mb-1.5 text-xs font-semibold uppercase tracking-wider text-ink-400">{day}</div>
              <ul className="divide-y divide-ink-800 rounded-md border border-ink-800">
                {cs.map((c) => (
                  <li key={c.id} className="flex flex-wrap items-center gap-3 px-3 py-2.5">
                    <div className="w-12 font-mono text-sm text-ink-200">{fmtDateTime(c.start_time).split(", ")[1]}</div>
                    <div className="min-w-0 flex-1">
                      <div className="text-ink-100">{c.name}</div>
                      <div className="flex flex-wrap gap-1.5 text-xs text-ink-400">
                        <span>{platformName(c.platform)}</span>
                        {c.duration_sec && <span>· {fmtDuration(c.duration_sec / 60)}</span>}
                        {c.eligibility && <span>· {c.eligibility}</span>}
                        {c.registration_deadline && <span className="text-amber-200">· register by {fmtDateTime(c.registration_deadline)}</span>}
                      </div>
                    </div>
                    {!c.verified && <Badge tone="amber" title="Entered manually or from an unofficial source">Unverified</Badge>}
                    {c.relevance >= 0.75 && <Badge tone="green" title="Relevant to your goals">Relevant</Badge>}
                    <span className="w-20 text-right font-mono text-xs text-ink-200">{countdown(c.start_time, now)}</span>
                    {c.url && <IconButton label="Open contest page" onClick={() => openExternal(c.url)}><ExternalLink className="h-3.5 w-3.5" /></IconButton>}
                    {c.source === "manual" && <IconButton label={`Delete ${c.name}`} onClick={() => setDel(c)}><Trash2 className="h-3.5 w-3.5" /></IconButton>}
                  </li>
                ))}
              </ul>
            </div>
          ))}
        </div>
      )}
      {add && <AddContest onClose={() => setAdd(false)} />}
      <Confirm open={!!del} onClose={() => setDel(null)} title="Delete contest?" confirmLabel={`Delete “${del?.name ?? ""}”`} body={<p>Removes this manually entered contest from your calendar.</p>} onConfirm={() => mutate("contests.delete_manual", { id: del.id })} />
    </Card>
  );
}

function StartParticipation({ onClose }: { onClose: () => void }) {
  const [f, setF] = useState<any>({ title: "", kind: "live", duration_min: "120", labels: "A,B,C,D,E", started_at: "", points: "" });
  const { run, busy } = useAction();
  const set = (k: string) => (e: any) => setF({ ...f, [k]: e.target.value });
  return (
    <Modal open onClose={onClose} title="Record a contest"
      footer={<><Button variant="ghost" onClick={onClose}>Cancel</Button><Button variant="primary" busy={!!busy} disabled={!f.title} onClick={async () => {
        const r: any = await run("s", () => mutate("contests.start", {
          title: f.title, kind: f.kind, duration_min: Number(f.duration_min), started_at: f.kind === "past" ? localInputToIso(f.started_at) : null,
          problems: f.labels.split(",").map((l: string) => l.trim()).filter(Boolean).map((l: string) => ({ label: l, max_score: f.points ? Number(f.points) : null })),
        }));
        if (r) { onClose(); go("contests", { pid: r.id }); }
      }}>{f.kind === "past" ? "Create record" : "Start timer"}</Button></>}>
      <div className="grid grid-cols-2 gap-3">
        <Field label="Contest name *" className="col-span-2">{(id) => <Input id={id} value={f.title} onChange={set("title")} placeholder="e.g. Codeforces Round 1139 (Div. 2)" />}</Field>
        <Field label="Kind">{(id) => <Select id={id} value={f.kind} onChange={set("kind")}><option value="live">Live (now)</option><option value="virtual">Virtual (now)</option><option value="past">Already finished (estimated timeline)</option></Select>}</Field>
        <Field label="Duration (minutes)">{(id) => <Input id={id} type="number" value={f.duration_min} onChange={set("duration_min")} />}</Field>
        <Field label="Problem labels" hint="Comma-separated">{(id) => <Input id={id} value={f.labels} onChange={set("labels")} />}</Field>
        <Field label="Points per problem" hint="For olympiad scoring">{(id) => <Input id={id} type="number" value={f.points} onChange={set("points")} />}</Field>
        {f.kind === "past" && <Field label="Started at" className="col-span-2">{(id) => <Input id={id} type="datetime-local" value={f.started_at} onChange={set("started_at")} />}</Field>}
      </div>
    </Modal>
  );
}

function History() {
  const q = useQuery<any[]>("contests.participations", { limit: 200 });
  const [start, setStart] = useState(false);
  return (
    <Card title="Your contests" pad={false} actions={<Button size="sm" icon={<Plus className="h-3.5 w-3.5" />} onClick={() => setStart(true)}>Record a contest</Button>}>
      {q.loading && !q.data ? <div className="p-4"><Loading /></div> : q.error ? <div className="p-4"><ErrorBox error={q.error} /></div> : !q.data?.length ? (
        <Empty title="No contests recorded">Track live contests with the timeline tracker, or log past contests with estimated timings.</Empty>
      ) : (
        <Table head={["Contest", "Kind", "Date", "Result", "Status"]}>
          {q.data.map((p) => (
            <tr key={p.id} className="cursor-pointer hover:bg-ink-850" onClick={() => go("contests", { pid: p.id })}>
              <Td className="text-ink-100">{p.title}</Td>
              <Td><Badge tone={p.kind === "tst_sim" ? "violet" : "neutral"}>{p.kind === "tst_sim" ? "TST simulation" : p.kind}</Badge></Td>
              <Td className="text-xs text-ink-400">{fmtDateTime(p.started_at)}</Td>
              <Td className="font-mono text-xs">{`${p.solved_count}/${p.problems.length} solved`}{p.problems.some((x: any) => x.score != null) ? ` · ${p.problems.reduce((a: number, x: any) => a + (x.score ?? 0), 0)} pts` : ""}{p.rating_change != null ? ` · ${p.rating_change > 0 ? "+" : ""}${p.rating_change}` : ""}</Td>
              <Td><Badge tone={p.status === "running" ? "blue" : "neutral"}>{p.status}</Badge></Td>
            </tr>
          ))}
        </Table>
      )}
      {start && <StartParticipation onClose={() => setStart(false)} />}
    </Card>
  );
}

export default function Contests() {
  const route = useRoute();
  const pid = route.params.get("pid");
  const [tab, setTab] = useState<"calendar" | "history">(pid ? "history" : "calendar");
  if (pid) {
    return (
      <div className="space-y-4">
        <Button variant="ghost" size="sm" icon={<ArrowLeft className="h-3.5 w-3.5" />} onClick={() => go("contests")}>Contests</Button>
        <ContestRunner id={Number(pid)} />
      </div>
    );
  }
  return (
    <div>
      <PageHeader title="Contests" subtitle="Calendar, live timeline tracking and post-contest analysis" />
      <Tabs value={tab} onChange={setTab} tabs={[{ id: "calendar", label: "Calendar" }, { id: "history", label: "History & analysis" }]} />
      {tab === "calendar" ? <Calendar /> : <History />}
    </div>
  );
}
