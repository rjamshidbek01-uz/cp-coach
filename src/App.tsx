import { lazy, Suspense, useEffect, useState } from "react";
import { BarChart3, BookOpen, Bot, CalendarClock, CalendarDays, Database, Gauge, GitBranch, LayoutDashboard, ListChecks, Search, Settings as SettingsIcon, Target, Timer, Trophy } from "lucide-react";
import { call } from "./lib/api";
import { setDisplayOffset, tzLabel } from "./lib/format";
import { useQuery } from "./lib/hooks";
import { go, useRoute } from "./lib/router";
import { cx, Loading, ToastProvider } from "./components/ui";
import { ErrorBoundary } from "./components/ErrorBoundary";
import { ActivityTracker, ConsentDialog } from "./components/Privacy";

const Dashboard = lazy(() => import("./pages/Dashboard"));
const Plan = lazy(() => import("./pages/Plan"));
const Problems = lazy(() => import("./pages/Problems"));
const Sessions = lazy(() => import("./pages/Sessions"));
const Contests = lazy(() => import("./pages/Contests"));
const Analytics = lazy(() => import("./pages/Analytics"));
const Weaknesses = lazy(() => import("./pages/Weaknesses"));
const Notebook = lazy(() => import("./pages/Notebook"));
const Graph = lazy(() => import("./pages/Graph"));
const Timetable = lazy(() => import("./pages/Timetable"));
const Coach = lazy(() => import("./pages/Coach"));
const Focus = lazy(() => import("./pages/Focus"));
const Sources = lazy(() => import("./pages/Sources"));
const Settings = lazy(() => import("./pages/Settings"));
const Compact = lazy(() => import("./pages/Compact"));

const NAV = [
  { id: "dashboard", label: "Dashboard", icon: LayoutDashboard, el: Dashboard },
  { id: "plan", label: "Training Plan", icon: ListChecks, el: Plan },
  { id: "problems", label: "Problems", icon: Search, el: Problems },
  { id: "sessions", label: "Sessions", icon: Target, el: Sessions },
  { id: "contests", label: "Contests", icon: Trophy, el: Contests },
  { id: "analytics", label: "Analytics", icon: BarChart3, el: Analytics },
  { id: "weaknesses", label: "Weaknesses & Reports", icon: Gauge, el: Weaknesses },
  { id: "notebook", label: "Notebook & Recall", icon: BookOpen, el: Notebook },
  { id: "graph", label: "Knowledge Graph", icon: GitBranch, el: Graph },
  { id: "timetable", label: "Timetable", icon: CalendarDays, el: Timetable },
  { id: "coach", label: "AI Coach", icon: Bot, el: Coach },
  { id: "focus", label: "Focus", icon: Timer, el: Focus },
  { id: "sources", label: "Sources & Sync", icon: Database, el: Sources },
  { id: "settings", label: "Settings", icon: SettingsIcon, el: Settings },
];

function FocusPill() {
  const f = useQuery<any>("focus.status", {}, { refreshMs: 15000 });
  if (!f.data?.active) return null;
  return (
    <button onClick={() => go("focus")} className="mx-3 mb-3 flex items-center gap-2 rounded-md border border-accent-500/30 bg-accent-500/10 px-3 py-2 text-left text-xs text-accent-300">
      <Timer className="h-3.5 w-3.5" /> Focus: {Math.floor((f.data.focused_seconds ?? 0) / 60)} min {f.data.state === "break" ? "(break)" : ""}
    </button>
  );
}

export default function App() {
  const route = useRoute();
  const [ready, setReady] = useState(false);
  useEffect(() => {
    call("settings.get", { key: "profile" })
      .then((p: any) => setDisplayOffset(p.timezone_offset_min ?? 300))
      .catch(() => {})
      .finally(() => setReady(true));
  }, []);
  if (!ready) return null;
  if (route.path === "compact") {
    return (
      <ToastProvider>
        <ErrorBoundary label="The compact view"><Suspense fallback={null}><Compact /></Suspense></ErrorBoundary>
      </ToastProvider>
    );
  }
  const page = NAV.find((n) => n.id === route.path) ?? NAV[0];
  const Page = page.el;
  return (
    <ToastProvider>
      <div className="flex h-full">
        <nav aria-label="Main" className="flex w-56 shrink-0 flex-col border-r border-ink-800 bg-ink-900">
          <div className="flex items-center gap-2 px-4 py-4">
            <img src="/icon.svg" alt="" className="h-7 w-7" />
            <div>
              <div className="text-sm font-semibold text-ink-100">CP Coach</div>
              <div className="text-[11px] text-ink-500">Times in {tzLabel()}</div>
            </div>
          </div>
          <ul className="flex-1 space-y-0.5 overflow-y-auto px-2 pb-4">
            {NAV.map((n) => {
              const active = n.id === page.id;
              return (
                <li key={n.id}>
                  <a href={`#/${n.id}`} aria-current={active ? "page" : undefined}
                    className={cx("flex items-center gap-2.5 rounded-md px-2.5 py-1.5 text-[13px] transition-colors", active ? "bg-ink-800 text-ink-100" : "text-ink-400 hover:bg-ink-850 hover:text-ink-200")}>
                    <n.icon className={cx("h-4 w-4", active && "text-accent-400")} />
                    {n.label}
                  </a>
                </li>
              );
            })}
          </ul>
          <FocusPill />
          <div className="flex items-center gap-1.5 border-t border-ink-800 px-4 py-2 text-[11px] text-ink-500"><CalendarClock className="h-3 w-3" /> Training data stored locally</div>
        </nav>
        <main className="min-w-0 flex-1 overflow-y-auto">
          <div className="mx-auto max-w-[1280px] px-6 py-6">
            <ErrorBoundary key={page.id + route.params.toString()} label={page.label}>
              <Suspense fallback={<Loading rows={6} />}>
                <Page key={page.id} />
              </Suspense>
            </ErrorBoundary>
          </div>
        </main>
      </div>
      <ErrorBoundary label="Privacy">
        <ConsentDialog />
        <ActivityTracker />
      </ErrorBoundary>
    </ToastProvider>
  );
}
