import { createContext, ReactNode, useCallback, useContext, useEffect, useId, useRef, useState } from "react";
import { X, AlertTriangle, Info, CheckCircle2, Loader2 } from "lucide-react";

export const cx = (...c: (string | false | null | undefined)[]) => c.filter(Boolean).join(" ");

export function Card({ children, className, title, actions, subtitle, pad = true }: { children?: ReactNode; className?: string; title?: ReactNode; actions?: ReactNode; subtitle?: ReactNode; pad?: boolean }) {
  return (
    <section className={cx("rounded-lg border border-ink-800 bg-ink-900", className)}>
      {(title || actions) && (
        <header className="flex items-center justify-between gap-3 border-b border-ink-800 px-4 py-2.5">
          <div className="min-w-0">
            {title && <h2 className="truncate text-[13px] font-semibold tracking-wide text-ink-100">{title}</h2>}
            {subtitle && <p className="truncate text-xs text-ink-400">{subtitle}</p>}
          </div>
          {actions && <div className="flex shrink-0 items-center gap-2">{actions}</div>}
        </header>
      )}
      <div className={pad ? "p-4" : ""}>{children}</div>
    </section>
  );
}

export function PageHeader({ title, subtitle, actions }: { title: string; subtitle?: ReactNode; actions?: ReactNode }) {
  return (
    <div className="mb-5 flex flex-wrap items-end justify-between gap-3">
      <div>
        <h1 className="text-xl font-semibold text-ink-100">{title}</h1>
        {subtitle && <p className="mt-0.5 text-sm text-ink-400">{subtitle}</p>}
      </div>
      {actions && <div className="flex flex-wrap items-center gap-2">{actions}</div>}
    </div>
  );
}

type BtnProps = React.ButtonHTMLAttributes<HTMLButtonElement> & { variant?: "primary" | "secondary" | "ghost" | "danger"; size?: "sm" | "md"; busy?: boolean; icon?: ReactNode };
export function Button({ variant = "secondary", size = "md", busy, icon, className, children, disabled, ...rest }: BtnProps) {
  const v = {
    primary: "bg-accent-500 text-ink-950 hover:bg-accent-400 font-semibold",
    secondary: "bg-ink-800 text-ink-100 hover:bg-ink-700 border border-ink-700",
    ghost: "text-ink-300 hover:bg-ink-800 hover:text-ink-100",
    danger: "bg-red-500/15 text-red-300 border border-red-500/30 hover:bg-red-500/25",
  }[variant];
  const s = size === "sm" ? "h-7 px-2.5 text-xs gap-1.5" : "h-9 px-3.5 text-sm gap-2";
  return (
    <button {...rest} disabled={disabled || busy} className={cx("inline-flex shrink-0 select-none items-center justify-center whitespace-nowrap rounded-md transition-colors disabled:cursor-not-allowed disabled:opacity-50", v, s, className)}>
      {busy ? <Loader2 className="h-3.5 w-3.5 animate-spin" /> : icon}
      {children}
    </button>
  );
}

export function IconButton({ label, children, className, ...rest }: React.ButtonHTMLAttributes<HTMLButtonElement> & { label: string }) {
  return (
    <button {...rest} aria-label={label} title={label} className={cx("inline-flex h-8 w-8 items-center justify-center rounded-md text-ink-400 transition-colors hover:bg-ink-800 hover:text-ink-100 disabled:opacity-40", className)}>
      {children}
    </button>
  );
}

const TONES = {
  neutral: "bg-ink-800 text-ink-300 border-ink-700",
  green: "bg-emerald-500/10 text-emerald-300 border-emerald-500/25",
  amber: "bg-amber-500/10 text-amber-300 border-amber-500/25",
  red: "bg-red-500/10 text-red-300 border-red-500/25",
  blue: "bg-sky-500/10 text-sky-300 border-sky-500/25",
  violet: "bg-violet-500/10 text-violet-300 border-violet-500/25",
};
export type Tone = keyof typeof TONES;
export function Badge({ tone = "neutral", children, title, className }: { tone?: Tone; children: ReactNode; title?: string; className?: string }) {
  return (
    <span title={title} className={cx("inline-flex items-center gap-1 whitespace-nowrap rounded border px-1.5 py-px text-[11px] font-medium", TONES[tone], className)}>
      {children}
    </span>
  );
}

export function Stat({ label, value, hint, tone }: { label: string; value: ReactNode; hint?: ReactNode; tone?: "good" | "warn" | "bad" }) {
  const c = tone === "good" ? "text-accent-400" : tone === "warn" ? "text-amber-300" : tone === "bad" ? "text-red-300" : "text-ink-100";
  return (
    <div className="min-w-0">
      <div className="text-[11px] font-medium uppercase tracking-wider text-ink-400">{label}</div>
      <div className={cx("mt-0.5 font-mono text-2xl tabular-nums", c)}>{value}</div>
      {hint && <div className="mt-0.5 text-xs text-ink-400">{hint}</div>}
    </div>
  );
}

export function Empty({ title, children, action, icon }: { title: string; children?: ReactNode; action?: ReactNode; icon?: ReactNode }) {
  return (
    <div className="flex flex-col items-center justify-center gap-2 px-6 py-10 text-center">
      {icon && <div className="text-ink-500">{icon}</div>}
      <div className="font-medium text-ink-200">{title}</div>
      {children && <div className="max-w-md text-sm text-ink-400">{children}</div>}
      {action && <div className="mt-2">{action}</div>}
    </div>
  );
}

export function ErrorBox({ error, onRetry }: { error: any; onRetry?: () => void }) {
  if (!error) return null;
  const needsConfig = error.kind === "needs_config";
  return (
    <div className={cx("flex items-start gap-3 rounded-md border px-3 py-2.5 text-sm", needsConfig ? "border-amber-500/30 bg-amber-500/10 text-amber-200" : "border-red-500/30 bg-red-500/10 text-red-200")}>
      <AlertTriangle className="mt-0.5 h-4 w-4 shrink-0" />
      <div className="min-w-0 flex-1 break-words">{error.message || String(error)}</div>
      {onRetry && <Button size="sm" variant="ghost" onClick={onRetry}>Try again</Button>}
    </div>
  );
}

export function Note({ children, tone = "info" }: { children: ReactNode; tone?: "info" | "warn" }) {
  return (
    <div className={cx("flex items-start gap-2 rounded-md border px-3 py-2 text-xs", tone === "warn" ? "border-amber-500/25 bg-amber-500/5 text-amber-200/90" : "border-ink-700 bg-ink-850 text-ink-300")}>
      <Info className="mt-px h-3.5 w-3.5 shrink-0" />
      <div className="min-w-0">{children}</div>
    </div>
  );
}

export function Skeleton({ className }: { className?: string }) {
  return <div className={cx("animate-pulse rounded bg-ink-800", className)} />;
}
export function Loading({ rows = 3 }: { rows?: number }) {
  return (
    <div className="space-y-2" aria-busy="true">
      {Array.from({ length: rows }).map((_, i) => (
        <Skeleton key={i} className="h-5 w-full" />
      ))}
    </div>
  );
}

export function Field({ label, hint, children, error, className }: { label: string; hint?: ReactNode; children: (id: string) => ReactNode; error?: string | null; className?: string }) {
  const id = useId();
  return (
    <div className={cx("flex flex-col gap-1", className)}>
      <label htmlFor={id} className="text-xs font-medium text-ink-300">{label}</label>
      {children(id)}
      {error ? <div className="text-xs text-red-300">{error}</div> : hint ? <div className="text-xs text-ink-500">{hint}</div> : null}
    </div>
  );
}

const inputCls = "h-9 w-full rounded-md border border-ink-700 bg-ink-850 px-2.5 text-sm text-ink-100 placeholder:text-ink-500 focus:border-accent-500 focus:outline-none";
export const Input = (p: React.InputHTMLAttributes<HTMLInputElement>) => <input {...p} className={cx(inputCls, p.className)} />;
export const Select = (p: React.SelectHTMLAttributes<HTMLSelectElement>) => <select {...p} className={cx(inputCls, "pr-7", p.className)} />;
export const Textarea = (p: React.TextareaHTMLAttributes<HTMLTextAreaElement>) => <textarea {...p} className={cx(inputCls, "h-auto min-h-[84px] py-2 leading-relaxed", p.className)} />;

export function Checkbox({ checked, onChange, label, hint }: { checked: boolean; onChange: (v: boolean) => void; label: ReactNode; hint?: ReactNode }) {
  const id = useId();
  return (
    <div className="flex items-start gap-2.5">
      <input id={id} type="checkbox" checked={checked} onChange={(e) => onChange(e.target.checked)} className="mt-0.5 h-4 w-4 accent-emerald-500" />
      <label htmlFor={id} className="text-sm text-ink-200">
        {label}
        {hint && <div className="text-xs text-ink-500">{hint}</div>}
      </label>
    </div>
  );
}

export function Tabs<T extends string>({ value, onChange, tabs }: { value: T; onChange: (v: T) => void; tabs: { id: T; label: ReactNode; count?: number }[] }) {
  return (
    <div role="tablist" className="mb-4 flex flex-wrap gap-1 border-b border-ink-800">
      {tabs.map((t) => (
        <button key={t.id} role="tab" aria-selected={value === t.id} onClick={() => onChange(t.id)}
          className={cx("-mb-px border-b-2 px-3 py-2 text-sm transition-colors", value === t.id ? "border-accent-400 text-ink-100" : "border-transparent text-ink-400 hover:text-ink-200")}>
          {t.label}
          {t.count != null && <span className="ml-1.5 rounded bg-ink-800 px-1.5 text-[11px] text-ink-300">{t.count}</span>}
        </button>
      ))}
    </div>
  );
}

export function Progress({ value, max = 1, tone = "accent", className }: { value: number; max?: number; tone?: "accent" | "amber" | "red" | "sky"; className?: string }) {
  const p = Math.max(0, Math.min(1, max ? value / max : 0));
  const c = { accent: "bg-accent-500", amber: "bg-amber-400", red: "bg-red-400", sky: "bg-sky-400" }[tone];
  return (
    <div className={cx("h-1.5 w-full overflow-hidden rounded-full bg-ink-800", className)}>
      <div className={cx("h-full rounded-full transition-[width]", c)} style={{ width: `${p * 100}%` }} />
    </div>
  );
}

function useFocusTrap(open: boolean, onClose: () => void) {
  const ref = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!open) return;
    const prev = document.activeElement as HTMLElement | null;
    const el = ref.current;
    const first = el?.querySelector<HTMLElement>("input,select,textarea,button:not([data-close])");
    (first ?? el)?.focus();
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.stopPropagation();
        onClose();
      }
      if (e.key === "Tab" && el) {
        const f = Array.from(el.querySelectorAll<HTMLElement>("a,button,input,select,textarea,[tabindex]:not([tabindex='-1'])")).filter((x) => !x.hasAttribute("disabled"));
        if (!f.length) return;
        const a = f[0], z = f[f.length - 1];
        if (e.shiftKey && document.activeElement === a) {
          e.preventDefault();
          z.focus();
        } else if (!e.shiftKey && document.activeElement === z) {
          e.preventDefault();
          a.focus();
        }
      }
    };
    document.addEventListener("keydown", onKey);
    return () => {
      document.removeEventListener("keydown", onKey);
      prev?.focus?.();
    };
  }, [open, onClose]);
  return ref;
}

export function Modal({ open, onClose, title, children, footer, wide }: { open: boolean; onClose: () => void; title: ReactNode; children: ReactNode; footer?: ReactNode; wide?: boolean }) {
  const ref = useFocusTrap(open, onClose);
  if (!open) return null;
  return (
    <div className="fixed inset-0 z-50 flex items-start justify-center overflow-y-auto bg-black/60 p-6 pt-[8vh]" onMouseDown={(e) => e.target === e.currentTarget && onClose()}>
      <div ref={ref} role="dialog" aria-modal="true" tabIndex={-1} className={cx("w-full rounded-lg border border-ink-700 bg-ink-900 shadow-2xl", wide ? "max-w-3xl" : "max-w-lg")}>
        <div className="flex items-center justify-between border-b border-ink-800 px-4 py-3">
          <h2 className="font-semibold text-ink-100">{title}</h2>
          <IconButton label="Close" data-close onClick={onClose}><X className="h-4 w-4" /></IconButton>
        </div>
        <div className="max-h-[70vh] overflow-y-auto p-4">{children}</div>
        {footer && <div className="flex justify-end gap-2 border-t border-ink-800 px-4 py-3">{footer}</div>}
      </div>
    </div>
  );
}

export function Drawer({ open, onClose, title, children, footer }: { open: boolean; onClose: () => void; title: ReactNode; children: ReactNode; footer?: ReactNode }) {
  const ref = useFocusTrap(open, onClose);
  if (!open) return null;
  return (
    <div className="fixed inset-0 z-40 flex justify-end bg-black/40" onMouseDown={(e) => e.target === e.currentTarget && onClose()}>
      <div ref={ref} role="dialog" aria-modal="true" tabIndex={-1} className="flex h-full w-full max-w-[720px] flex-col border-l border-ink-700 bg-ink-900 shadow-2xl">
        <div className="flex items-center justify-between gap-3 border-b border-ink-800 px-5 py-3">
          <div className="min-w-0 flex-1">{title}</div>
          <IconButton label="Close" data-close onClick={onClose}><X className="h-4 w-4" /></IconButton>
        </div>
        <div className="flex-1 overflow-y-auto p-5">{children}</div>
        {footer && <div className="flex justify-end gap-2 border-t border-ink-800 px-5 py-3">{footer}</div>}
      </div>
    </div>
  );
}

/** Destructive confirmation that names the thing being changed. */
export function Confirm({ open, onClose, onConfirm, title, body, confirmLabel, danger = true }: { open: boolean; onClose: () => void; onConfirm: () => Promise<void> | void; title: string; body: ReactNode; confirmLabel: string; danger?: boolean }) {
  const [busy, setBusy] = useState(false);
  const [err, setErr] = useState<any>(null);
  return (
    <Modal open={open} onClose={onClose} title={title}
      footer={<>
        <Button variant="ghost" onClick={onClose}>Cancel</Button>
        <Button variant={danger ? "danger" : "primary"} busy={busy} onClick={async () => {
          setBusy(true);
          setErr(null);
          try {
            await onConfirm();
            onClose();
          } catch (e) {
            setErr(e);
          } finally {
            setBusy(false);
          }
        }}>{confirmLabel}</Button>
      </>}>
      <div className="space-y-3 text-sm text-ink-300">{body}<ErrorBox error={err} /></div>
    </Modal>
  );
}

type ToastT = { id: number; text: string; tone: "ok" | "err" | "info" };
const ToastCtx = createContext<(text: string, tone?: ToastT["tone"]) => void>(() => {});
export function ToastProvider({ children }: { children: ReactNode }) {
  const [items, setItems] = useState<ToastT[]>([]);
  const push = useCallback((text: string, tone: ToastT["tone"] = "ok") => {
    const id = Date.now() + Math.random();
    setItems((x) => [...x, { id, text, tone }]);
    setTimeout(() => setItems((x) => x.filter((t) => t.id !== id)), tone === "err" ? 7000 : 3500);
  }, []);
  return (
    <ToastCtx.Provider value={push}>
      {children}
      <div className="pointer-events-none fixed bottom-4 right-4 z-[60] flex w-[360px] flex-col gap-2" aria-live="polite">
        {items.map((t) => (
          <div key={t.id} className={cx("pointer-events-auto flex items-start gap-2 rounded-md border px-3 py-2.5 text-sm shadow-lg",
            t.tone === "err" ? "border-red-500/30 bg-ink-900 text-red-200" : t.tone === "info" ? "border-ink-700 bg-ink-900 text-ink-200" : "border-accent-500/30 bg-ink-900 text-ink-100")}>
            {t.tone === "err" ? <AlertTriangle className="mt-0.5 h-4 w-4 shrink-0" /> : <CheckCircle2 className="mt-0.5 h-4 w-4 shrink-0 text-accent-400" />}
            <span className="break-words">{t.text}</span>
          </div>
        ))}
      </div>
    </ToastCtx.Provider>
  );
}
export const useToast = () => useContext(ToastCtx);

/** Run an async action with busy state + toast on error. */
export function useAction() {
  const toast = useToast();
  const [busy, setBusy] = useState<string | null>(null);
  const run = useCallback(async <T,>(key: string, fn: () => Promise<T>, okMsg?: string | ((r: T) => string)): Promise<T | undefined> => {
    setBusy(key);
    try {
      const r = await fn();
      if (okMsg) toast(typeof okMsg === "function" ? okMsg(r) : okMsg);
      return r;
    } catch (e: any) {
      toast(e?.message || String(e), "err");
      return undefined;
    } finally {
      setBusy(null);
    }
  }, [toast]);
  return { run, busy };
}

export function Kbd({ children }: { children: ReactNode }) {
  return <kbd className="rounded border border-ink-700 bg-ink-850 px-1 font-mono text-[10px] text-ink-300">{children}</kbd>;
}

export function Table({ head, children, className }: { head: ReactNode[]; children: ReactNode; className?: string }) {
  return (
    <div className={cx("overflow-x-auto", className)}>
      <table className="w-full text-left text-sm">
        <thead>
          <tr className="border-b border-ink-800 text-[11px] uppercase tracking-wider text-ink-400">
            {head.map((h, i) => <th key={i} className="whitespace-nowrap px-3 py-2 font-medium">{h}</th>)}
          </tr>
        </thead>
        <tbody className="divide-y divide-ink-800/70">{children}</tbody>
      </table>
    </div>
  );
}
export const Td = ({ children, className, ...rest }: React.TdHTMLAttributes<HTMLTableCellElement>) => <td {...rest} className={cx("px-3 py-2 align-top", className)}>{children}</td>;

/** Reads a local text file chosen by the user (works in the desktop webview and the browser). */
export function FileButton({ accept, onText, children }: { accept: string; onText: (text: string, name: string) => void; children: ReactNode }) {
  const ref = useRef<HTMLInputElement>(null);
  return (
    <>
      <input ref={ref} type="file" accept={accept} className="hidden" onChange={async (e) => {
        const f = e.target.files?.[0];
        if (f) onText(await f.text(), f.name.toLowerCase());
        e.target.value = "";
      }} />
      <Button type="button" variant="ghost" onClick={() => ref.current?.click()}>{children}</Button>
    </>
  );
}
