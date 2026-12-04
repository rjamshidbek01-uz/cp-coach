import { useCallback, useEffect, useRef, useState } from "react";
import { call, onInvalidate } from "./api";

export function useQuery<T = any>(cmd: string | null, args: Record<string, unknown> = {}, opts: { refreshMs?: number } = {}) {
  const [data, setData] = useState<T | undefined>(undefined);
  const [error, setError] = useState<Error | null>(null);
  const [loading, setLoading] = useState(true);
  const [updatedAt, setUpdatedAt] = useState(() => Date.now());
  const key = cmd ? cmd + JSON.stringify(args) : "";
  const seq = useRef(0);
  const load = useCallback(async () => {
    if (!cmd) return;
    const n = ++seq.current;
    try {
      const r = await call<T>(cmd, args);
      if (n === seq.current) {
        setData(r);
        setError(null);
        setUpdatedAt(Date.now());
      }
    } catch (e: any) {
      if (n === seq.current) setError(e);
    } finally {
      if (n === seq.current) setLoading(false);
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [key]);
  useEffect(() => {
    setLoading(true);
    load();
    const off = onInvalidate(load);
    const onRefresh = () => load();
    window.addEventListener("coach:refresh", onRefresh);
    let t: number | undefined;
    if (opts.refreshMs) t = window.setInterval(load, opts.refreshMs);
    return () => {
      off();
      window.removeEventListener("coach:refresh", onRefresh);
      if (t) clearInterval(t);
    };
  }, [load, opts.refreshMs]);
  return { data, error, loading, reload: load, setData, updatedAt };
}

export function useNow(ms = 1000) {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    const t = setInterval(() => setNow(Date.now()), ms);
    return () => clearInterval(t);
  }, [ms]);
  return now;
}

export function useLocalState<T>(key: string, initial: T) {
  const [v, setV] = useState<T>(() => {
    try {
      const s = localStorage.getItem("cpcoach:" + key);
      return s ? (JSON.parse(s) as T) : initial;
    } catch {
      return initial;
    }
  });
  useEffect(() => {
    try {
      localStorage.setItem("cpcoach:" + key, JSON.stringify(v));
    } catch {
      /* storage unavailable */
    }
  }, [key, v]);
  return [v, setV] as const;
}
