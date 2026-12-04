// Single entry point to the Rust core. Inside the desktop app this goes through
// Tauri IPC; in a plain browser (UI tests) it goes to the local dev bridge.

export class ApiError extends Error {
  kind: string;
  constructor(kind: string, message: string) {
    super(message);
    this.kind = kind;
  }
}

declare global {
  interface Window {
    __TAURI_INTERNALS__?: unknown;
  }
}

export const isDesktop = () => typeof window !== "undefined" && !!window.__TAURI_INTERNALS__;

type Listener = () => void;
const listeners = new Set<Listener>();
/** Notify all live queries that data changed (after a mutation). */
export function invalidate() {
  listeners.forEach((l) => l());
}
export function onInvalidate(l: Listener) {
  listeners.add(l);
  return () => {
    listeners.delete(l);
  };
}

export async function call<T = any>(cmd: string, args: Record<string, unknown> = {}): Promise<T> {
  if (isDesktop()) {
    const { invoke } = await import("@tauri-apps/api/core");
    try {
      return (await invoke("invoke_core", { cmd, args })) as T;
    } catch (e: any) {
      if (e && typeof e === "object" && "kind" in e) throw new ApiError(e.kind, e.message);
      throw new ApiError("other", String(e));
    }
  }
  const res = await fetch(`/api/${cmd}`, { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify(args) });
  if (!res.ok) throw new ApiError("network", `HTTP ${res.status}`);
  const body = await res.json();
  if (!body.ok) throw new ApiError(body.error.kind, body.error.message);
  return body.data as T;
}

/** Call a mutating command, then refresh every live query. */
export async function mutate<T = any>(cmd: string, args: Record<string, unknown> = {}): Promise<T> {
  const r = await call<T>(cmd, args);
  invalidate();
  return r;
}

export async function openExternal(url: string) {
  if (isDesktop()) {
    const { openUrl } = await import("@tauri-apps/plugin-opener");
    await openUrl(url);
  } else {
    window.open(url, "_blank", "noopener");
  }
}

export async function pickSavePath(defaultPath: string, ext: string): Promise<string | null> {
  if (!isDesktop()) return prompt("Save to path:", defaultPath);
  const { save } = await import("@tauri-apps/plugin-dialog");
  return await save({ defaultPath, filters: [{ name: ext.toUpperCase(), extensions: [ext] }] });
}

export async function pickOpenPath(ext: string[]): Promise<string | null> {
  if (!isDesktop()) return prompt("Path to file:");
  const { open } = await import("@tauri-apps/plugin-dialog");
  const r = await open({ multiple: false, filters: [{ name: ext.join("/").toUpperCase(), extensions: ext }] });
  return typeof r === "string" ? r : null;
}

export async function pickDirectory(): Promise<string | null> {
  if (!isDesktop()) return prompt("Directory path:");
  const { open } = await import("@tauri-apps/plugin-dialog");
  const r = await open({ directory: true, multiple: false });
  return typeof r === "string" ? r : null;
}
