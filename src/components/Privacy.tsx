import { useEffect, useState } from "react";
import { ShieldCheck, Trash2 } from "lucide-react";
import { call, mutate } from "../lib/api";
import { useQuery } from "../lib/hooks";
import { createActivityTracker, documentInForeground, INTERACTION_EVENTS } from "../lib/activity";
import { fmtDateTime } from "../lib/format";
import { Badge, Button, Card, ErrorBox, Loading, Modal, Note, useAction } from "./ui";

type Status = {
  available: boolean;
  consent: "unset" | "granted" | "denied";
  decided_at: string | null;
  enabled: boolean;
  queued: number;
  installation_id: string;
  host: string;
  categories: { category: string; detail: string }[];
  session_gap_minutes: number;
};

function Categories({ s }: { s: Status }) {
  return (
    <ul className="space-y-1.5 text-sm">
      {s.categories.map((c) => (
        <li key={c.category}><span className="font-medium text-ink-100">{c.category}.</span> <span className="text-ink-400">{c.detail}</span></li>
      ))}
    </ul>
  );
}

/** First-launch notice: analytics are on by default; the user can keep them or turn them off. */
export function ConsentDialog() {
  const q = useQuery<Status>("telemetry.status");
  const [hidden, setHidden] = useState(false);
  const { run, busy } = useAction();
  const s = q.data;
  if (!s || hidden || !s.available || s.consent !== "unset") return null;
  const choose = (granted: boolean) => run(granted ? "y" : "n", async () => { await mutate("telemetry.set_consent", { granted }); setHidden(true); },
    granted ? "Thanks. You can turn usage analytics off any time in Settings → Privacy." : "Analytics turned off. Unsent events were deleted and nothing more is sent.");
  return (
    <Modal open wide onClose={() => setHidden(true)} title="Anonymous usage analytics are on"
      footer={<>
        <Button variant="ghost" busy={busy === "n"} onClick={() => choose(false)}>Turn off</Button>
        <Button variant="primary" busy={busy === "y"} onClick={() => choose(true)}>Keep on</Button>
      </>}>
      <div className="space-y-3 text-sm text-ink-300">
        <p>CP Coach sends a few anonymous usage events to PostHog so its developer can see how many installations are actually used. <b className="text-ink-100">You can turn this off now or at any time</b> in Settings → Privacy, and every feature works the same either way.</p>
        <p>Your training data stays on this computer. Problems, handles, code, notes, task titles, AI chats and results are never sent.</p>
        <details className="rounded-md border border-ink-800 bg-ink-850 px-3 py-2">
          <summary className="cursor-pointer text-ink-200">What would be sent</summary>
          <div className="mt-2"><Categories s={s} /></div>
        </details>
        <p className="text-xs text-ink-500">Turning it off deletes any events not yet sent. If you close this notice, analytics stay on and it is shown again next time.</p>
      </div>
    </Modal>
  );
}

/** Reports real foreground interaction while analytics are enabled. Renders nothing. */
export function ActivityTracker() {
  const q = useQuery<Status>("telemetry.status");
  const enabled = !!q.data?.enabled;
  useEffect(() => {
    if (!enabled) return;
    const track = createActivityTracker({
      isForeground: documentInForeground,
      send: () => { call("telemetry.activity", { foreground: true }).catch(() => {}); },
    });
    const opts = { passive: true, capture: true } as const;
    INTERACTION_EVENTS.forEach((e) => window.addEventListener(e, track, opts));
    return () => INTERACTION_EVENTS.forEach((e) => window.removeEventListener(e, track, opts));
  }, [enabled]);
  return null;
}

export function PrivacySettings() {
  const q = useQuery<Status>("telemetry.status");
  const { run, busy } = useAction();
  if (q.loading && !q.data) return <Loading rows={4} />;
  if (q.error) return <ErrorBox error={q.error} onRetry={q.reload} />;
  const s = q.data!;
  const set = (granted: boolean) => run(granted ? "on" : "off", () => mutate("telemetry.set_consent", { granted }),
    granted ? "Anonymous usage analytics turned on" : "Analytics turned off; unsent events deleted");
  return (
    <div className="space-y-4">
      <Card title="Usage analytics" subtitle="On by default; you can turn it off at any time"
        actions={s.enabled ? <Badge tone="green">On</Badge> : <Badge>Off</Badge>}>
        <div className="space-y-3">
          {!s.available && <Note>Analytics are not configured in this build, so nothing can be sent, whatever the setting below.</Note>}
          <p className="text-sm text-ink-300">
            {s.consent === "granted" ? "You chose to keep anonymous usage analytics on" : s.consent === "denied" ? "You turned analytics off" : "Anonymous usage analytics are on (the default)"}
            {s.decided_at && <span className="text-ink-500"> ({fmtDateTime(s.decided_at)})</span>}.
            {" "}With analytics off nothing is collected or sent, and every feature works normally.
          </p>
          <div className="flex flex-wrap gap-2">
            {s.consent !== "denied"
              ? <Button busy={busy === "off"} onClick={() => set(false)}>Disable analytics</Button>
              : <Button variant="primary" icon={<ShieldCheck className="h-4 w-4" />} busy={busy === "on"} disabled={!s.available} onClick={() => set(true)}>Enable anonymous usage analytics</Button>}
            <Button variant="ghost" icon={<Trash2 className="h-4 w-4" />} busy={busy === "clear"} disabled={!s.queued}
              onClick={() => run("clear", () => mutate("telemetry.clear_queue"), (r: any) => `${r.deleted} queued event${r.deleted === 1 ? "" : "s"} deleted`)}>
              Delete queued events ({s.queued})
            </Button>
          </div>
          <p className="text-xs text-ink-500">
            Queued events wait on this computer until they are sent (at most {500} are kept, for up to 30 days). Disabling analytics deletes them.
          </p>
        </div>
      </Card>
      <Card title="What is collected" subtitle="Only these events exist; anything else is rejected by the app before sending">
        <Categories s={s} />
      </Card>
      <Card title="Identifier and destination">
        <dl className="grid grid-cols-[140px_1fr] gap-y-1.5 text-sm">
          <dt className="text-ink-500">Installation ID</dt><dd className="break-all font-mono text-xs text-ink-300">{s.installation_id}</dd>
          <dt className="text-ink-500">Sent to</dt><dd className="font-mono text-xs text-ink-300">{s.host}</dd>
        </dl>
        <p className="mt-2 text-xs text-ink-500">The ID is random and was created on this computer. It identifies this installation, not you: it is not derived from your name, account, hardware or network address, and it is not included in exports or backups. A new session is counted after {s.session_gap_minutes} minutes without interaction; time in the tray is never counted.</p>
      </Card>
    </div>
  );
}
