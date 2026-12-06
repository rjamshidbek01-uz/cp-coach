import { useEffect, useState, type ReactNode } from "react";
import { Bell, Database, Download, HardDriveDownload, KeyRound, RefreshCw, RotateCcw, Upload } from "lucide-react";
import { call, isDesktop, mutate, pickDirectory, pickOpenPath, pickSavePath } from "../lib/api";
import { useQuery } from "../lib/hooks";
import { PrivacySettings } from "../components/Privacy";
import { fmtDateTime, setDisplayOffset } from "../lib/format";
import { go, useRoute } from "../lib/router";
import { Badge, Button, Card, Checkbox, Confirm, ErrorBox, Field, Input, Loading, Note, PageHeader, Select, Table, Td, Textarea, cx, useAction } from "../components/ui";

type Draft = [any, (patch: any) => void];

/** Loads one settings group into a local draft and saves it as a whole. */
function SettingsGroup({ k, title, subtitle, children, onSaved }: { k: string; title: string; subtitle?: string; children: (d: Draft) => ReactNode; onSaved?: (v: any) => void }) {
  const q = useQuery<any>("settings.get", { key: k });
  const [draft, setDraft] = useState<any>(null);
  const { run, busy } = useAction();
  useEffect(() => { if (q.data) setDraft(q.data); }, [q.data]);
  if (q.error) return <ErrorBox error={q.error} />;
  if (!draft) return <Loading rows={4} />;
  const dirty = JSON.stringify(draft) !== JSON.stringify(q.data);
  const patch = (p: any) => setDraft((d: any) => ({ ...d, ...p }));
  return (
    <Card title={title} subtitle={subtitle}>
      <div className="space-y-4">{children([draft, patch])}</div>
      <div className="mt-5 flex items-center justify-end gap-2 border-t border-ink-800 pt-4">
        {dirty && <span className="mr-auto text-xs text-amber-200">Unsaved changes</span>}
        <Button variant="ghost" disabled={!dirty} onClick={() => setDraft(q.data)}>Discard</Button>
        <Button variant="primary" disabled={!dirty} busy={busy === "s"} onClick={async () => { const r = await run("s", () => mutate("settings.save", { key: k, value: draft }), "Settings saved"); if (r) onSaved?.(r); }}>Save changes</Button>
      </div>
    </Card>
  );
}

const num = (v: string) => (v === "" ? null : Number(v));

function Profile() {
  return (
    <SettingsGroup k="profile" title="Profile & goals" subtitle="Used for recommendations, planning and every AI prompt" onSaved={(v) => setDisplayOffset(v.timezone_offset_min)}>
      {([d, p]) => <>
        <div className="grid gap-3 md:grid-cols-3">
          <Field label="Display name">{(id) => <Input id={id} value={d.display_name} onChange={(e) => p({ display_name: e.target.value })} />}</Field>
          <Field label="Country">{(id) => <Input id={id} value={d.country} onChange={(e) => p({ country: e.target.value })} />}</Field>
          <Field label="Time zone" hint="Contest times and plans are shown in this zone">{(id) => <Select id={id} value={d.timezone_offset_min} onChange={(e) => { const m = Number(e.target.value); p({ timezone_offset_min: m, timezone_label: m === 300 ? "Uzbekistan (UTC+5)" : `UTC${m >= 0 ? "+" : "-"}${Math.floor(Math.abs(m) / 60)}${Math.abs(m) % 60 ? ":" + String(Math.abs(m) % 60).padStart(2, "0") : ""}` }); }}>
            {Array.from({ length: 27 }, (_, i) => (i - 12) * 60).concat([330, 345, 270, 210, 570]).sort((a, b) => a - b).map((m) => <option key={m} value={m}>UTC{m >= 0 ? "+" : "-"}{Math.floor(Math.abs(m) / 60)}{Math.abs(m) % 60 ? ":" + String(Math.abs(m) % 60).padStart(2, "0") : ""}{m === 300 ? " (Tashkent)" : ""}</option>)}
          </Select>}</Field>
        </div>
        <div className="grid gap-3 md:grid-cols-4">
          <Field label="Codeforces handle" hint="Public submissions are synced to mark solves as judge-verified">{(id) => <Input id={id} value={d.cf_handle} onChange={(e) => p({ cf_handle: e.target.value.trim() })} />}</Field>
          <Field label="AtCoder handle">{(id) => <Input id={id} value={d.atcoder_handle} onChange={(e) => p({ atcoder_handle: e.target.value.trim() })} />}</Field>
          <Field label="DMOJ handle">{(id) => <Input id={id} value={d.dmoj_handle} onChange={(e) => p({ dmoj_handle: e.target.value.trim() })} />}</Field>
          <Field label="Current CF rating">{(id) => <Input id={id} type="number" value={d.current_cf_rating ?? ""} onChange={(e) => p({ current_cf_rating: num(e.target.value) })} />}</Field>
        </div>
        <div className="grid gap-3 md:grid-cols-3">
          <Field label="Main target" className="md:col-span-1">{(id) => <Input id={id} value={d.main_target_label} onChange={(e) => p({ main_target_label: e.target.value })} />}</Field>
          <Field label="Target month">{(id) => <Input id={id} type="month" value={d.main_target_month ?? ""} onChange={(e) => p({ main_target_month: e.target.value })} />}</Field>
          <Field label="Exact date (once announced)" hint="Leave empty until the official date is known">{(id) => <Input id={id} type="date" value={d.main_target_date ?? ""} onChange={(e) => p({ main_target_date: e.target.value || null })} />}</Field>
        </div>
        <Field label="Main objective">{(id) => <Textarea id={id} rows={2} value={d.main_objective} onChange={(e) => p({ main_objective: e.target.value })} />}</Field>
        <div className="grid gap-3 md:grid-cols-[1fr_180px]">
          <Field label="Secondary objective">{(id) => <Input id={id} value={d.secondary_objective} onChange={(e) => p({ secondary_objective: e.target.value })} />}</Field>
          <Field label="Target CF rating">{(id) => <Input id={id} type="number" value={d.secondary_target_rating ?? ""} onChange={(e) => p({ secondary_target_rating: num(e.target.value) })} />}</Field>
        </div>
        <div className="grid gap-3 md:grid-cols-2">
          <Field label="Current level">{(id) => <Input id={id} value={d.current_level} onChange={(e) => p({ current_level: e.target.value })} />}</Field>
          <Field label="Curriculum progress">{(id) => <Input id={id} value={d.curriculum} onChange={(e) => p({ curriculum: e.target.value })} />}</Field>
        </div>
        <div className="grid gap-3 md:grid-cols-5">
          <Field label="Daily hours (min)">{(id) => <Input id={id} type="number" step={0.5} value={d.daily_hours_min} onChange={(e) => p({ daily_hours_min: Number(e.target.value) })} />}</Field>
          <Field label="Daily hours (max)">{(id) => <Input id={id} type="number" step={0.5} value={d.daily_hours_max} onChange={(e) => p({ daily_hours_max: Number(e.target.value) })} />}</Field>
          <Field label="Primary language">{(id) => <Input id={id} value={d.primary_language} onChange={(e) => p({ primary_language: e.target.value })} />}</Field>
          <Field label="Secondary language">{(id) => <Input id={id} value={d.secondary_language} onChange={(e) => p({ secondary_language: e.target.value })} />}</Field>
          <Field label="Explanations in">{(id) => <Input id={id} value={d.explanation_language} onChange={(e) => p({ explanation_language: e.target.value })} />}</Field>
        </div>
        <Field label="Code style" hint="Passed to the AI for code review comments">{(id) => <Textarea id={id} rows={2} value={d.code_style} onChange={(e) => p({ code_style: e.target.value })} />}</Field>
        <Field label="Priorities">{(id) => <Textarea id={id} rows={2} value={d.priority_statement} onChange={(e) => p({ priority_statement: e.target.value })} />}</Field>
      </>}
    </SettingsGroup>
  );
}

function Notifications() {
  const hist = useQuery<any[]>("notify.history", { limit: 30 });
  const { run, busy } = useAction();
  const toggles: [string, string, string?][] = [
    ["session_start", "Before a planned session starts"], ["unfinished_tasks", "Unfinished tasks in the evening"], ["contests", "Upcoming contests"],
    ["registration_reminders", "Registration deadlines"], ["overload_warning", "Overloaded days"], ["missed_sessions", "Missed sessions (with replanning suggestions)"],
    ["review_due", "Recall items due"], ["weekly_report", "Weekly report ready (Monday)"],
  ];
  return (
    <div className="space-y-4">
      <SettingsGroup k="notifications" title="Notifications" subtitle="Windows notifications from the tray app. Each reminder is sent once.">
        {([d, p]) => <>
          <Checkbox checked={d.enabled} onChange={(v) => p({ enabled: v })} label="Enable notifications" />
          <div className={cx("grid gap-x-6 gap-y-2 md:grid-cols-2", !d.enabled && "pointer-events-none opacity-50")}>{toggles.map(([k, l]) => <Checkbox key={k} checked={!!d[k]} onChange={(v) => p({ [k]: v })} label={l} />)}</div>
          <div className={cx("grid gap-3 md:grid-cols-5", !d.enabled && "pointer-events-none opacity-50")}>
            <Field label="Quiet hours from">{(id) => <Input id={id} type="time" value={d.quiet_start} onChange={(e) => p({ quiet_start: e.target.value })} />}</Field>
            <Field label="until">{(id) => <Input id={id} type="time" value={d.quiet_end} onChange={(e) => p({ quiet_end: e.target.value })} />}</Field>
            <Field label="Session lead (min)">{(id) => <Input id={id} type="number" min={0} value={d.session_lead_min} onChange={(e) => p({ session_lead_min: Number(e.target.value) })} />}</Field>
            <Field label="Contest leads (hours)" hint="Comma-separated">{(id) => <Input id={id} value={(d.contest_lead_hours ?? []).join(", ")} onChange={(e) => p({ contest_lead_hours: e.target.value.split(",").map((x) => Number(x.trim())).filter((x) => x > 0) })} />}</Field>
            <Field label="Max per hour">{(id) => <Input id={id} type="number" min={1} max={30} value={d.max_per_hour} onChange={(e) => p({ max_per_hour: Number(e.target.value) })} />}</Field>
            <Field label="Evening task reminder">{(id) => <Input id={id} type="time" value={d.unfinished_reminder_hour} onChange={(e) => p({ unfinished_reminder_hour: e.target.value })} />}</Field>
          </div>
          <p className="text-xs text-ink-500">During quiet hours and focus sessions, reminders are held back rather than dropped; contest reminders within an hour of the start always come through.</p>
        </>}
      </SettingsGroup>
      <Card title="Recent notifications" pad={false} actions={<Button size="sm" icon={<Bell className="h-3.5 w-3.5" />} busy={busy === "t"} onClick={() => run("t", () => call("notify.test"), (r: any) => r.delivered ? "Test notification sent" : "Notifications are only shown in the desktop app")}>Send test</Button>}>
        {!hist.data?.length ? <p className="p-4 text-sm text-ink-400">Nothing sent yet.</p> : (
          <Table head={["When", "Notification", ""]}>{hist.data.map((n) => <tr key={n.key + n.sent_at}><Td className="whitespace-nowrap text-xs text-ink-400">{fmtDateTime(n.sent_at)}</Td><Td><div className="text-ink-100">{n.title}</div><div className="text-xs text-ink-400">{n.body}</div></Td><Td>{!n.delivered && <Badge tone="amber">not shown</Badge>}</Td></tr>)}</Table>
        )}
      </Card>
    </div>
  );
}

function Ai() {
  const st = useQuery<any>("ai.status");
  const [key, setKey] = useState("");
  const [models, setModels] = useState<any[] | null>(null);
  const { run, busy } = useAction();
  const s = st.data;
  // Groq returns model objects ({id, owned_by, context_window}); older caches may hold plain ids.
  const raw: any[] = models ?? s?.cached_models ?? [];
  const modelList = raw.map((m: any) => (typeof m === "string" ? { id: m } : m)).filter((m: any) => typeof m?.id === "string");
  const ctx = (id: string) => modelList.find((m: any) => m.id === id)?.context_window;
  return (
    <div className="space-y-4">
      <Card title="Groq API key" subtitle="Stored in the Windows Credential Manager. Never written to the database, exports, logs or the interface.">
        {!s ? <Loading /> : (
          <div className="space-y-3">
            <div className="flex items-center gap-2 text-sm">{s.configured ? <Badge tone="green">Configured</Badge> : <Badge tone="amber">Not configured</Badge>}{s.key_source && <span className="text-ink-400">source: {s.key_source === "environment" ? "GROQ_API_KEY environment variable" : s.key_source.replace(/_/g, " ")}</span>}</div>
            <form className="flex gap-2" onSubmit={async (e) => { e.preventDefault(); const r: any = await run("k", () => mutate("ai.set_key", { key }), (x: any) => x.persistent ? "Key stored securely" : "Key kept for this session only (credential store unavailable)"); if (r) setKey(""); }}>
              <Input aria-label="Groq API key" type="password" autoComplete="off" className="max-w-md" placeholder="gsk_…" value={key} onChange={(e) => setKey(e.target.value)} />
              <Button type="submit" variant="primary" icon={<KeyRound className="h-4 w-4" />} busy={busy === "k"} disabled={key.trim().length < 20}>Save key</Button>
              {s.configured && s.key_source !== "environment" && <Button variant="ghost" busy={busy === "c"} onClick={() => run("c", () => mutate("ai.clear_key"), "Key removed")}>Remove key</Button>}
            </form>
          </div>
        )}
      </Card>
      <SettingsGroup k="ai" title="Model">
        {([d, p]) => <>
          <div className="grid gap-3 md:grid-cols-[1fr_auto_140px_140px] md:items-end">
            <Field label="Model">{(id) => <Select id={id} value={d.model} onChange={(e) => p({ model: e.target.value })}>{[...new Set<string>([d.model, ...modelList.map((m: any) => m.id)])].map((m) => <option key={m} value={m}>{m}{ctx(m) ? ` (${Math.round(ctx(m) / 1000)}k context)` : ""}</option>)}</Select>}</Field>
            <Button icon={<RefreshCw className="h-4 w-4" />} busy={busy === "m"} disabled={!s?.configured} onClick={async () => { const r: any = await run("m", () => call("ai.models"), (x: any) => `${x.length} models available`); if (r) setModels(r); }}>Load models</Button>
            <Field label="Temperature">{(id) => <Input id={id} type="number" step={0.1} min={0} max={1.5} value={d.temperature} onChange={(e) => p({ temperature: Number(e.target.value) })} />}</Field>
            <Field label="Max tokens">{(id) => <Input id={id} type="number" min={200} max={4000} value={d.max_tokens} onChange={(e) => p({ max_tokens: Number(e.target.value) })} />}</Field>
          </div>
        </>}
      </SettingsGroup>
      <Note>Hints are given one level at a time and never contain code. Viewing a full solution is a separate mode behind a confirmation, and solves after it are counted as assisted, not independent.</Note>
    </div>
  );
}

const TQI_NAMES: Record<string, string> = { independent: "Independent solving", retention: "Retention (recall)", progression: "Difficulty progression", coverage: "Topic coverage", contest: "Contest execution", reflection: "Reflection" };

function Tqi() {
  return (
    <SettingsGroup k="tqi" title="Training Quality Index" subtitle="Weights are normalised; components without enough data are excluded rather than guessed">
      {([d, p]) => {
        const total = Object.values(d.weights).reduce((a: number, x: any) => a + Number(x || 0), 0) as number;
        return <>
          <div className="grid gap-3 md:grid-cols-3">
            {Object.keys(TQI_NAMES).map((k) => <Field key={k} label={TQI_NAMES[k]} hint={total ? `${Math.round((Number(d.weights[k] || 0) / total) * 100)}% of the index` : undefined}>{(id) => <Input id={id} type="number" min={0} value={d.weights[k]} onChange={(e) => p({ weights: { ...d.weights, [k]: Number(e.target.value) } })} />}</Field>)}
          </div>
          <Field label="Window (days)" className="max-w-[160px]">{(id) => <Input id={id} type="number" min={7} max={120} value={d.window_days} onChange={(e) => p({ window_days: Number(e.target.value) })} />}</Field>
        </>;
      }}
    </SettingsGroup>
  );
}

function AppSettings() {
  const info = useQuery<any>("app.info");
  const [auto, setAuto] = useState<boolean | null>(null);
  const { run } = useAction();
  useEffect(() => {
    if (!isDesktop()) return;
    import("@tauri-apps/plugin-autostart").then((m) => m.isEnabled()).then(setAuto).catch(() => setAuto(null));
  }, []);
  return (
    <div className="space-y-4">
      <Card title="Start with Windows">
        {isDesktop() ? (
          <Checkbox checked={!!auto} onChange={async (v) => {
            await run("a", async () => { const m = await import("@tauri-apps/plugin-autostart"); if (v) await m.enable(); else await m.disable(); setAuto(await m.isEnabled()); await mutate("settings.save", { key: "app", value: { autostart: v } }); }, v ? "CP Coach will start minimised when you sign in" : "Autostart disabled");
          }} label="Launch CP Coach in the tray when I sign in to Windows" hint="Starts minimised; no window opens until you click the tray icon" />
        ) : <p className="text-sm text-ink-400">Available in the desktop app.</p>}
      </Card>
      <SettingsGroup k="app" title="Behaviour">
        {([d, p]) => <>
          <Checkbox checked={d.minimize_to_tray} onChange={(v) => p({ minimize_to_tray: v })} label="Closing the window keeps CP Coach running in the tray" hint="Needed for reminders. Quit from the tray menu." />
          <Checkbox checked={d.start_minimized} onChange={(v) => p({ start_minimized: v })} label="Start minimised to the tray" />
          <Checkbox checked={d.background_sync} onChange={(v) => p({ background_sync: v })} label="Sync sources in the background when they are due" hint="Uses each source's interval; nothing runs while the computer sleeps" />
        </>}
      </SettingsGroup>
      <SettingsGroup k="focus" title="Focus defaults">
        {([d, p]) => <div className="grid gap-3 md:grid-cols-3 md:items-end">
          <Field label="Work interval (min)">{(id) => <Input id={id} type="number" value={d.work_minutes} onChange={(e) => p({ work_minutes: Number(e.target.value) })} />}</Field>
          <Field label="Break (min)">{(id) => <Input id={id} type="number" value={d.break_minutes} onChange={(e) => p({ break_minutes: Number(e.target.value) })} />}</Field>
          <Checkbox checked={d.suppress_notifications} onChange={(v) => p({ suppress_notifications: v })} label="Hold notifications while focusing" />
        </div>}
      </SettingsGroup>
      {info.data && (
        <Card title="About">
          <dl className="grid gap-y-1 text-sm md:grid-cols-[160px_1fr]">
            <dt className="text-ink-400">Version</dt><dd className="font-mono">{info.data.version}</dd>
            <dt className="text-ink-400">Database schema</dt><dd className="font-mono">v{info.data.schema_version}</dd>
            <dt className="text-ink-400">Data folder</dt><dd className="break-all font-mono text-xs">{info.data.data_dir}</dd>
          </dl>
        </Card>
      )}
    </div>
  );
}

function Planning() {
  const DAYS = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
  return (
    <SettingsGroup k="planning" title="Planning" subtitle="How sessions are placed into your free time">
      {([d, p]) => <>
        <div className="grid gap-3 md:grid-cols-3">
          <Field label="Max training per day (min)">{(id) => <Input id={id} type="number" value={d.max_daily_minutes} onChange={(e) => p({ max_daily_minutes: Number(e.target.value) })} />}</Field>
          <Field label="Shortest useful block (min)">{(id) => <Input id={id} type="number" value={d.min_block_minutes} onChange={(e) => p({ min_block_minutes: Number(e.target.value) })} />}</Field>
          <Field label="Buffer around commitments (min)">{(id) => <Input id={id} type="number" value={d.buffer_minutes} onChange={(e) => p({ buffer_minutes: Number(e.target.value) })} />}</Field>
          <Field label="Recommendation band: above ability" hint="Lower edge, rating points">{(id) => <Input id={id} type="number" value={d.target_band_low} onChange={(e) => p({ target_band_low: Number(e.target.value) })} />}</Field>
          <Field label="Recommendation band: upper edge" hint="Rating points above ability">{(id) => <Input id={id} type="number" value={d.target_band_high} onChange={(e) => p({ target_band_high: Number(e.target.value) })} />}</Field>
        </div>
        <div>
          <div className="mb-1.5 text-sm text-ink-300">Rest days</div>
          <div className="flex flex-wrap gap-1.5">{DAYS.map((n, i) => { const on = (d.rest_days ?? []).includes(i); return <button key={n} aria-pressed={on} onClick={() => p({ rest_days: on ? d.rest_days.filter((x: number) => x !== i) : [...(d.rest_days ?? []), i] })} className={cx("h-8 w-12 rounded-md border text-sm", on ? "border-accent-500 bg-accent-500/15 text-accent-300" : "border-ink-700 text-ink-300 hover:bg-ink-800")}>{n}</button>; })}</div>
        </div>
      </>}
    </SettingsGroup>
  );
}

function Data() {
  const b = useQuery<any>("data.backups");
  const { run, busy } = useAction();
  const [restore, setRestore] = useState<string | null>(null);
  const [importPath, setImportPath] = useState<string | null>(null);
  const stamp = new Date().toISOString().slice(0, 10);
  return (
    <div className="space-y-4">
      <Card title="Export" subtitle="Everything you recorded, in open formats. Secrets are never included.">
        <div className="flex flex-wrap gap-2">
          <Button icon={<Download className="h-4 w-4" />} busy={busy === "j"} onClick={async () => { const p = await pickSavePath(`cp-coach-export-${stamp}.json`, "json"); if (p) await run("j", () => call("data.export_json", { path: p }), (r: any) => `Exported to ${r.path}`); }}>Export everything (JSON)</Button>
          <Button icon={<Download className="h-4 w-4" />} busy={busy === "c"} onClick={async () => { const p = await pickDirectory(); if (p) await run("c", () => call("data.export_csv", { dir: p }), (r: any) => `${r.files.length} CSV files written to ${r.dir}`); }}>Export tables (CSV)</Button>
        </div>
      </Card>
      <Card title="Backups" subtitle="A backup is taken automatically once a day while the app runs; the last 10 are kept"
        actions={<Button size="sm" icon={<HardDriveDownload className="h-3.5 w-3.5" />} busy={busy === "b"} onClick={() => run("b", () => mutate("data.backup"), "Backup created")}>Back up now</Button>}>
        {b.loading && !b.data ? <Loading /> : b.error ? <ErrorBox error={b.error} /> : (
          <>
            <div className="mb-2 break-all font-mono text-xs text-ink-500">{b.data.dir}</div>
            {!b.data.backups.length ? <p className="text-sm text-ink-400">No backups yet.</p> : (
              <Table head={["File", "Created", "Size", ""]}>
                {b.data.backups.slice(0, 20).map((x: any) => (
                  <tr key={x.path}>
                    <Td className="font-mono text-xs">{x.name}</Td>
                    <Td className="text-xs text-ink-400">{fmtDateTime(x.modified)}</Td>
                    <Td className="font-mono text-xs">{x.bytes ? `${(x.bytes / 1048576).toFixed(1)} MB` : "—"}</Td>
                    <Td className="text-right"><Button size="sm" variant="ghost" icon={<RotateCcw className="h-3.5 w-3.5" />} onClick={() => setRestore(x.path)}>Restore</Button></Td>
                  </tr>
                ))}
              </Table>
            )}
          </>
        )}
        <div className="mt-3 flex flex-wrap gap-2 border-t border-ink-800 pt-3">
          <Button variant="ghost" icon={<Database className="h-4 w-4" />} onClick={async () => { const p = await pickOpenPath(["db"]); if (p) setRestore(p); }}>Restore from a backup file…</Button>
          <Button variant="ghost" icon={<Upload className="h-4 w-4" />} onClick={async () => { const p = await pickOpenPath(["json"]); if (p) setImportPath(p); }}>Import a JSON export…</Button>
        </div>
      </Card>
      <Confirm open={!!restore} onClose={() => setRestore(null)} title="Restore this backup?" confirmLabel="Replace current data"
        body={<p>Your current data is replaced by <span className="break-all font-mono text-xs">{restore}</span>. A safety backup of the current data is taken first, so this can be undone.</p>}
        onConfirm={() => run("r", () => mutate("data.restore", { path: restore }), (r: any) => `Restored. Safety backup: ${r.safety_backup}`)} />
      <Confirm open={!!importPath} onClose={() => setImportPath(null)} title="Import JSON export?" confirmLabel="Replace current data"
        body={<p>All current data is replaced by the contents of the export. A safety backup is taken first.</p>}
        onConfirm={() => run("i", () => mutate("data.import_json", { path: importPath }), "Import complete")} />
    </div>
  );
}

const TABS = [
  { id: "profile", label: "Profile & goals" }, { id: "planning", label: "Planning" }, { id: "notifications", label: "Notifications" },
  { id: "ai", label: "AI" }, { id: "tqi", label: "TQI weights" }, { id: "app", label: "App" }, { id: "privacy", label: "Privacy" }, { id: "data", label: "Data & backup" },
] as const;

export default function Settings() {
  const route = useRoute();
  const tab = (route.params.get("tab") as (typeof TABS)[number]["id"]) || "profile";
  return (
    <div>
      <PageHeader title="Settings" />
      <div className="grid gap-6 md:grid-cols-[190px_1fr]">
        <nav className="flex gap-1 overflow-x-auto md:flex-col" aria-label="Settings sections">
          {TABS.map((t) => <button key={t.id} onClick={() => go("settings", { tab: t.id })} aria-current={tab === t.id ? "page" : undefined} className={cx("whitespace-nowrap rounded-md px-3 py-1.5 text-left text-sm", tab === t.id ? "bg-ink-800 text-ink-50" : "text-ink-400 hover:bg-ink-850 hover:text-ink-200")}>{t.label}</button>)}
        </nav>
        <div className="min-w-0 max-w-4xl">
          {tab === "profile" && <Profile />}
          {tab === "planning" && <Planning />}
          {tab === "notifications" && <Notifications />}
          {tab === "ai" && <Ai />}
          {tab === "tqi" && <Tqi />}
          {tab === "app" && <AppSettings />}
          {tab === "privacy" && <PrivacySettings />}
          {tab === "data" && <Data />}
        </div>
      </div>
    </div>
  );
}
