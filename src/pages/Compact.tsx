import { CalendarClock, CheckSquare, Coffee, Flame, Maximize2, Play, Square, Timer, Trophy } from "lucide-react";
import { isDesktop, mutate } from "../lib/api";
import { useNow, useQuery } from "../lib/hooks";
import { countdown, fmtDateTime, fmtSeconds, fmtTime, platformName } from "../lib/format";
import { go } from "../lib/router";
import { Badge, Button, useAction } from "../components/ui";

async function openMain(route: string) {
  if (isDesktop()) {
    const { invoke } = await import("@tauri-apps/api/core");
    await invoke("open_main", { route });
  } else {
    go(route.split("?")[0]);
  }
}

function Row({ icon, title, sub, right, onClick }: { icon: React.ReactNode; title: React.ReactNode; sub?: React.ReactNode; right?: React.ReactNode; onClick?: () => void }) {
  return (
    <button onClick={onClick} className="flex w-full items-center gap-3 rounded-md px-3 py-2.5 text-left hover:bg-ink-850">
      <span className="text-ink-400">{icon}</span>
      <span className="min-w-0 flex-1"><span className="block truncate text-sm text-ink-100">{title}</span>{sub && <span className="block truncate text-xs text-ink-400">{sub}</span>}</span>
      {right}
    </button>
  );
}

/** The small window that opens from the tray icon. */
export default function Compact() {
  const q = useQuery<any>("dashboard.tray", {}, { refreshMs: 30_000 });
  const now = useNow(1000);
  const { run, busy } = useAction();
  const d = q.data;
  const f = d?.focus;
  return (
    <div className="flex h-screen flex-col overflow-hidden border border-ink-700 bg-ink-950 text-ink-100">
      <header className="flex items-center gap-2 border-b border-ink-800 px-4 py-3">
        <img src="/icon.svg" alt="" className="h-5 w-5" />
        <span className="flex-1 text-sm font-semibold">CP Coach</span>
        {d && d.streak > 0 && <Badge tone="amber" title="Days in a row with recorded training"><Flame className="h-3 w-3" />{d.streak}</Badge>}
        <button aria-label="Open CP Coach" title="Open CP Coach" className="rounded p-1 text-ink-400 hover:bg-ink-800 hover:text-ink-100" onClick={() => openMain("dashboard")}><Maximize2 className="h-4 w-4" /></button>
      </header>
      {!d ? <div className="p-4 text-sm text-ink-400">{q.error ? q.error.message : "Loading…"}</div> : (
        <div className="flex-1 space-y-1 overflow-y-auto p-2">
          {f?.active ? (
            <div className="m-1 rounded-lg border border-ink-700 bg-ink-900 p-3">
              <div className="flex items-center gap-2"><Badge tone={f.state === "work" ? "green" : "blue"}>{f.state === "work" ? "Focusing" : "Break"}</Badge><span className="truncate text-sm">{f.label}</span></div>
              <div className="mt-2 font-mono text-3xl tabular-nums">{fmtSeconds(f.focused_seconds + (f.state === "work" ? Math.floor((now - q.updatedAt) / 1000) : 0))}</div>
              <div className="text-xs text-ink-400">focused this session</div>
              <div className="mt-3 flex gap-2">
                {f.state === "work" ? <Button size="sm" icon={<Coffee className="h-3.5 w-3.5" />} busy={busy === "b"} onClick={() => run("b", () => mutate("focus.break"))}>Break</Button>
                  : <Button size="sm" variant="primary" icon={<Play className="h-3.5 w-3.5" />} busy={busy === "r"} onClick={() => run("r", () => mutate("focus.resume"))}>Resume</Button>}
                <Button size="sm" variant="ghost" icon={<Square className="h-3.5 w-3.5" />} busy={busy === "s"} onClick={() => run("s", () => mutate("focus.stop", {}))}>Stop</Button>
              </div>
            </div>
          ) : (
            <Row icon={<Timer className="h-4 w-4" />} title="Start a focus session" sub="Opens Focus Mode" onClick={() => openMain("focus")} />
          )}
          {d.next_session ? (
            <Row icon={<CalendarClock className="h-4 w-4" />} title={d.next_session.title} sub={d.next_session.planned_start ? `${fmtTime(d.next_session.planned_start)} · ${d.next_session.status}` : d.next_session.status} onClick={() => openMain(`sessions?id=${d.next_session.id}`)}
              right={d.next_session.planned_start && <span className="font-mono text-xs text-ink-300">{countdown(d.next_session.planned_start, now)}</span>} />
          ) : <Row icon={<CalendarClock className="h-4 w-4" />} title="No session planned today" sub="Plan your week" onClick={() => openMain("plan")} />}
          <Row icon={<CheckSquare className="h-4 w-4" />} title={`${d.open_tasks} open task${d.open_tasks === 1 ? "" : "s"} today`} onClick={() => openMain("plan")} />
          {d.reviews_due > 0 && <Row icon={<Timer className="h-4 w-4" />} title={`${d.reviews_due} recall item${d.reviews_due === 1 ? "" : "s"} due`} onClick={() => openMain("notebook?tab=recall")} />}
          {d.next_contest && (
            <Row icon={<Trophy className="h-4 w-4" />} title={d.next_contest.name} sub={`${platformName(d.next_contest.platform)} · ${fmtDateTime(d.next_contest.start_time)}${d.next_contest.verified ? "" : " · unverified"}`} onClick={() => openMain("contests")}
              right={<span className="font-mono text-xs text-ink-300">{countdown(d.next_contest.start_time, now)}</span>} />
          )}
        </div>
      )}
    </div>
  );
}
