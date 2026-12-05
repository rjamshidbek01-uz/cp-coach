import { Component, type ErrorInfo, type ReactNode } from "react";
import { AlertTriangle } from "lucide-react";

/** Keeps a rendering error in one page from blanking the whole window. */
export class ErrorBoundary extends Component<{ children: ReactNode; label?: string }, { error: Error | null }> {
  state = { error: null as Error | null };
  static getDerivedStateFromError(error: Error) {
    return { error };
  }
  componentDidCatch(error: Error, info: ErrorInfo) {
    console.error("UI error", error, info.componentStack);
  }
  render() {
    const e = this.state.error;
    if (!e) return this.props.children;
    return (
      <div role="alert" className="m-6 rounded-lg border border-red-500/30 bg-ink-900 p-5">
        <div className="flex items-center gap-2 font-semibold text-red-200"><AlertTriangle className="h-5 w-5" /> {this.props.label ?? "This page"} hit an error</div>
        <p className="mt-2 text-sm text-ink-300">Your data is safe; nothing was lost. You can go back to the dashboard or reload the window.</p>
        <pre className="mt-3 max-h-40 overflow-auto rounded bg-ink-950 p-2 font-mono text-xs text-ink-400">{e.message}</pre>
        <div className="mt-4 flex gap-2">
          <button className="rounded-md bg-accent-600 px-3 py-1.5 text-sm text-white hover:bg-accent-500" onClick={() => { window.location.hash = "#/dashboard"; this.setState({ error: null }); }}>Go to dashboard</button>
          <button className="rounded-md border border-ink-700 px-3 py-1.5 text-sm text-ink-200 hover:bg-ink-800" onClick={() => window.location.reload()}>Reload window</button>
        </div>
      </div>
    );
  }
}
