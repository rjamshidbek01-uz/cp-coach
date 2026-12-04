import { useState } from "react";
import { ExternalLink, KeyRound, RefreshCw } from "lucide-react";
import { mutate, openExternal } from "../lib/api";
import { useQuery } from "../lib/hooks";
import { fmtDateTime, relTime } from "../lib/format";
import { Badge, Button, Card, ErrorBox, Field, IconButton, Input, Loading, Modal, Note, PageHeader, Select, Table, Tabs, Td, useAction } from "../components/ui";

const STATUS_TONE: Record<string, any> = { ok: "green", degraded: "amber", error: "red", needs_config: "amber", running: "blue", never: "neutral", manual_only: "neutral" };
const STATUS_LABEL: Record<string, string> = { ok: "Healthy", degraded: "Degraded", error: "Failing", needs_config: "Needs setup", running: "Syncing", never: "Never synced", manual_only: "Manual import" };
const CAPS: [string, string][] = [["catalogue", "Problem list"], ["metadata", "Ratings / tags"], ["contests", "Contest calendar"], ["statements", "Statements"], ["submissions", "Your submissions"], ["solved_status", "Solved status"], ["incremental", "Incremental sync"], ["url_import", "URL import"]];
const CAP_CELL: Record<string, [string, string]> = { yes: ["●", "text-emerald-400"], partial: ["◐", "text-amber-300"], manual: ["✎", "text-sky-300"], no: ["—", "text-ink-600"] };

function ClistCredentials({ onClose }: { onClose: () => void }) {
  const [u, setU] = useState("");
  const [k, setK] = useState("");
  const { run, busy } = useAction();
  return (
    <Modal open onClose={onClose} title="CLIST API credentials"
      footer={<><Button variant="ghost" busy={busy === "c"} onClick={async () => { await run("c", async () => { await mutate("sources.set_secret", { name: "clist_username", value: null }); await mutate("sources.set_secret", { name: "clist_api_key", value: null }); }, "CLIST credentials removed"); onClose(); }}>Remove stored credentials</Button>
        <Button variant="primary" busy={busy === "s"} disabled={!u.trim() || !k.trim()} onClick={async () => {
          const r = await run("s", async () => { await mutate("sources.set_secret", { name: "clist_username", value: u.trim() }); return mutate("sources.set_secret", { name: "clist_api_key", value: k.trim() }); }, "Credentials stored securely");
          if (r) onClose();
        }}>Save credentials</Button></>}>
      <div className="space-y-3">
        <Field label="Username">{(id) => <Input id={id} value={u} onChange={(e) => setU(e.target.value)} autoComplete="off" />}</Field>
        <Field label="API key" hint="From clist.by → API. Stored in the Windows Credential Manager, never in the database or logs.">{(id) => <Input id={id} type="password" value={k} onChange={(e) => setK(e.target.value)} autoComplete="off" />}</Field>
        <Note>CLIST adds contest dates from many smaller judges. It is optional; the main platforms sync without it.</Note>
      </div>
    </Modal>
  );
}

function StatusTab() {
  const q = useQuery<any[]>("sync.status");
  const { run, busy } = useAction();
  const [clist, setClist] = useState(false);
  const [lastAll, setLastAll] = useState<any[] | null>(null);
  if (q.loading && !q.data) return <Loading rows={8} />;
  if (q.error) return <ErrorBox error={q.error} onRetry={q.reload} />;
  const rows = q.data!;
  const summarise = (r: any) => r.ok ? `${r.source}: ${r.new_problems} new, ${r.updated_problems} updated, ${r.duplicates} duplicates skipped${r.new_contests ? `, ${r.new_contests} contests` : ""}` : `${r.source}: ${r.error ?? r.status}`;
  return (
    <div className="space-y-4">
      <div className="flex flex-wrap items-center gap-2">
        <Button variant="primary" icon={<RefreshCw className="h-4 w-4" />} busy={busy === "all"} onClick={async () => { const r: any = await run("all", () => mutate("sync.run_all")); if (r) setLastAll(r); }}>Sync all enabled sources</Button>
        <span className="text-xs text-ink-500">Sources run one after another with rate limiting. A failing source never blocks the others.</span>
      </div>
      {lastAll && <Note tone={lastAll.some((r) => !r.ok) ? "warn" : "info"}><ul className="space-y-0.5">{lastAll.map((r) => <li key={r.source}>{summarise(r)}</li>)}</ul></Note>}
      <Card pad={false}>
        <Table head={["Source", "Status", "Data", "Last success", "Interval", "Enabled", ""]}>
          {rows.map((s) => {
            const st = s.state.status ?? "never";
            return (
              <tr key={s.info.id} className="align-top">
                <Td>
                  <div className="flex items-center gap-1.5 text-ink-100">{s.info.name}<IconButton label={`Open ${s.info.name}`} onClick={() => openExternal(s.info.homepage)}><ExternalLink className="h-3 w-3" /></IconButton></div>
                  <div className="text-xs text-ink-500">{s.info.access_method}</div>
                </Td>
                <Td>
                  <Badge tone={!s.configured ? "amber" : STATUS_TONE[st]}>{!s.configured ? "Needs setup" : STATUS_LABEL[st] ?? st}</Badge>
                  {s.state.last_error && st !== "ok" && <div className="mt-1 max-w-xs text-xs text-red-300/90">{s.state.last_error}</div>}
                  {s.state.consecutive_failures > 1 && <div className="text-xs text-ink-500">{s.state.consecutive_failures} failures in a row; retrying with backoff</div>}
                </Td>
                <Td className="whitespace-nowrap font-mono text-xs">{s.problem_count.toLocaleString()} problems<br />{s.contest_count} contests</Td>
                <Td className="whitespace-nowrap text-xs text-ink-400" title={s.state.last_success_at ? fmtDateTime(s.state.last_success_at) : undefined}>{s.state.last_success_at ? relTime(s.state.last_success_at) : "—"}</Td>
                <Td>{s.info.syncable ? (
                  <Select aria-label={`${s.info.name} interval`} className="h-7 w-28 text-xs" value={s.state.interval_hours} onChange={(e) => run("i", () => mutate("sync.configure", { source: s.info.id, interval_hours: Number(e.target.value) }))}>
                    {[6, 12, 24, 48, 168].includes(s.state.interval_hours) ? null : <option value={s.state.interval_hours}>{s.state.interval_hours} h</option>}
                    <option value={6}>6 h</option><option value={12}>12 h</option><option value={24}>daily</option><option value={48}>2 days</option><option value={168}>weekly</option>
                  </Select>) : <span className="text-xs text-ink-500">—</span>}</Td>
                <Td>{s.info.syncable ? <input type="checkbox" aria-label={`Enable ${s.info.name}`} className="h-4 w-4 accent-emerald-500" checked={!!s.state.enabled} onChange={(e) => run("e", () => mutate("sync.configure", { source: s.info.id, enabled: e.target.checked }))} /> : <span className="text-xs text-ink-500">manual</span>}</Td>
                <Td className="whitespace-nowrap text-right">
                  {s.info.id === "clist" && <Button size="sm" variant="ghost" icon={<KeyRound className="h-3.5 w-3.5" />} onClick={() => setClist(true)}>Credentials</Button>}
                  {s.info.syncable && <Button size="sm" busy={busy === s.info.id} disabled={!s.configured} onClick={async () => { const r: any = await run(s.info.id, () => mutate("sync.run", { source: s.info.id })); if (r) setLastAll([r]); }}>Sync now</Button>}
                </Td>
              </tr>
            );
          })}
        </Table>
      </Card>
      {clist && <ClistCredentials onClose={() => setClist(false)} />}
    </div>
  );
}

function Matrix() {
  const q = useQuery<any[]>("sources.list");
  if (q.loading && !q.data) return <Loading rows={6} />;
  if (q.error) return <ErrorBox error={q.error} />;
  return (
    <div className="space-y-3">
      <Card pad={false} subtitle="What each source can actually provide, through official APIs or public data only">
        <Table head={["Source", ...CAPS.map((c) => c[1]), "Notes"]}>
          {q.data!.map((s) => (
            <tr key={s.id}>
              <Td className="whitespace-nowrap text-ink-100">{s.name}{s.requires && <div className="text-xs text-amber-200">needs {s.requires}</div>}</Td>
              {CAPS.map(([k]) => { const [g, c] = CAP_CELL[s.capabilities[k]] ?? CAP_CELL.no; return <Td key={k} className={`text-center ${c}`} title={s.capabilities[k]}>{g}</Td>; })}
              <Td className="min-w-[260px] text-xs text-ink-400">{s.notes}</Td>
            </tr>
          ))}
        </Table>
      </Card>
      <div className="flex flex-wrap gap-4 text-xs text-ink-400">
        {Object.entries({ yes: "Supported", partial: "Partial", manual: "Manual import / user-entered", no: "Not available" }).map(([k, l]) => <span key={k}><span className={CAP_CELL[k][1]}>{CAP_CELL[k][0]}</span> {l}</span>)}
      </div>
      <Note>Statements and editorials are never downloaded. Problems open on their original site. Platforms without a public API (e.g. oj.uz, eolymp) are supported via URL, CSV or JSON import in Problems → Import.</Note>
    </div>
  );
}

function Runs() {
  const q = useQuery<any[]>("sync.runs", { limit: 100 });
  if (q.loading && !q.data) return <Loading rows={6} />;
  if (q.error) return <ErrorBox error={q.error} />;
  return (
    <Card pad={false}>
      {!q.data!.length ? <p className="p-4 text-sm text-ink-400">No sync runs yet.</p> : (
        <Table head={["Source", "Started", "Result", "New", "Updated", "Duplicates", "Contests", "Submissions", "Failed requests"]}>
          {q.data!.map((r) => (
            <tr key={r.id}>
              <Td className="text-ink-100">{r.source}</Td>
              <Td className="whitespace-nowrap text-xs text-ink-400">{fmtDateTime(r.started_at)}</Td>
              <Td>{r.ok ? <Badge tone={r.failed_requests ? "amber" : "green"}>{r.failed_requests ? "partial" : "ok"}</Badge> : <><Badge tone="red">failed</Badge><div className="max-w-xs text-xs text-red-300/90">{r.error}</div></>}</Td>
              {["new_problems", "updated_problems", "duplicates", "new_contests", "submissions", "failed_requests"].map((k) => <Td key={k} className="font-mono text-xs">{r[k]}</Td>)}
            </tr>
          ))}
        </Table>
      )}
    </Card>
  );
}

export default function Sources() {
  const [tab, setTab] = useState<"status" | "matrix" | "runs">("status");
  return (
    <div>
      <PageHeader title="Sources & Sync" subtitle="Where problems, contests and submissions come from, and how healthy each source is" />
      <Tabs value={tab} onChange={setTab} tabs={[{ id: "status", label: "Status" }, { id: "matrix", label: "Capability matrix" }, { id: "runs", label: "Sync history" }]} />
      {tab === "status" && <StatusTab />}
      {tab === "matrix" && <Matrix />}
      {tab === "runs" && <Runs />}
    </div>
  );
}
