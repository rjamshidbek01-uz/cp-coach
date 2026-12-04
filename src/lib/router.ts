import { useEffect, useState } from "react";

export function parseHash(h = window.location.hash) {
  const raw = h.replace(/^#\/?/, "");
  const [path, q] = raw.split("?");
  const params = new URLSearchParams(q || "");
  return { path: path || "dashboard", params };
}

export function useRoute() {
  const [r, setR] = useState(parseHash());
  useEffect(() => {
    const on = () => setR(parseHash());
    window.addEventListener("hashchange", on);
    return () => window.removeEventListener("hashchange", on);
  }, []);
  return r;
}

export function go(path: string, params?: Record<string, string | number | undefined>) {
  const q = params ? new URLSearchParams(Object.entries(params).filter(([, v]) => v !== undefined).map(([k, v]) => [k, String(v)])).toString() : "";
  window.location.hash = `#/${path}${q ? "?" + q : ""}`;
}
