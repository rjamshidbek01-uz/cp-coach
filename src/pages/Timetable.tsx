import { useState } from "react";
import { Download, Plus, Trash2, Upload } from "lucide-react";
import { call, isDesktop, mutate, pickSavePath } from "../lib/api";
import { useQuery } from "../lib/hooks";
import { addDays, fmtDay, fmtDuration, todayStr } from "../lib/format";
import { Badge, Button, Card, Checkbox, Confirm, Empty, ErrorBox, Field, FileButton, IconButton, Input, Loading, Modal, Note, PageHeader, Select, Table, Td, cx, useAction, useToast } from "../components/ui";

const DAYS = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
const KINDS: { id: string; name: string; free?: boolean }[] = [
  { id: "school", name: "School" }, { id: "lesson", name: "Lesson / tutoring" }, { id: "activity", name: "Activity" },
  { id: "commitment", name: "Commitment" }, { id: "sleep", name: "Sleep" }, { id: "rest", name: "Rest" },
  { id: "free", name: "Free time", free: true }, { id: "preferred_training", name: "Preferred training time", free: true },
];
const KIND_CLS: Record<string, string> = {
  school: "bg-sky-500/20 border-sky-400/40 text-sky-100", lesson: "bg-violet-500/20 border-violet-400/40 text-violet-100",
  activity: "bg-amber-500/20 border-amber-400/40 text-amber-100", commitment: "bg-rose-500/20 border-rose-400/40 text-rose-100",
  sleep: "bg-ink-700/60 border-ink-600 text-ink-300", rest: "bg-ink-700/40 border-ink-600 text-ink-300",
  free: "bg-emerald-500/10 border-emerald-400/30 text-emerald-100", preferred_training: "bg-emerald-500/25 border-emerald-400/60 text-emerald-50",
};
const kindName = (k: string) => KINDS.find((x) => x.id === k)?.name ?? k;
const toMin = (hm: string) => { const [h, m] = hm.split(":").map(Number); return h * 60 + m; };
const START_H = 6, END_H = 24, PX = 0.7; // px per minute

function EntryModal({ e, onClose }: { e: any; onClose: () => void }) {
  const [f, setF] = useState<any>({ title: "", kind: "school", recurrence: "weekly", day_of_week: 0, date: todayStr(), start: "08:00", end: "13:00", valid_from: "", valid_to: "", ...e });
  const { run, busy } = useAction();
  const set = (k: string) => (ev: any) => setF({ ...f, [k]: ev.target.value });
  return (
    <Modal open onClose={onClose} title={e.id ? "Edit timetable entry" : "Add timetable entry"}
      footer={<>{e.id && <Button variant="danger" className="mr-auto" busy={busy === "d"} onClick={async () => { const r = await run("d", () => mutate("timetable.delete", { id: e.id }).then(() => true), "Entry deleted"); if (r) onClose(); }}>Delete</Button>}<Button variant="ghost" onClick={onClose}>Cancel</Button><Button variant="primary" busy={busy === "s"} disabled={!f.title.trim()} onClick={async () => {
        const r = await run("s", () => mutate("timetable.save", {
          ...f, day_of_week: f.recurrence === "weekly" ? Number(f.day_of_week) : null, date: f.recurrence === "once" ? f.date : null,
          valid_from: f.valid_from || null, valid_to: f.valid_to || null,
        }), "Timetable updated");
        if (r) onClose();
      }}>Save entry</Button></>}>
      <div className="grid grid-cols-2 gap-3">
        <Field label="Title *" className="col-span-2">{(id) => <Input id={id} value={f.title} onChange={set("title")} placeholder="e.g. School, Physics tutor, Training" />}</Field>
        <Field label="Kind">{(id) => <Select id={id} value={f.kind} onChange={set("kind")}>{KINDS.map((k) => <option key={k.id} value={k.id}>{k.name}</option>)}</Select>}</Field>
        <Field label="Repeats">{(id) => <Select id={id} value={f.recurrence} onChange={set("recurrence")}><option value="weekly">Weekly</option><option value="daily">Every day</option><option value="once">Once</option></Select>}</Field>
        {f.recurrence === "weekly" && <Field label="Day">{(id) => <Select id={id} value={f.day_of_week ?? 0} onChange={set("day_of_week")}>{DAYS.map((d, i) => <option key={d} value={i}>{d}</option>)}</Select>}</Field>}
        {f.recurrence === "once" && <Field label="Date">{(id) => <Input id={id} type="date" value={f.date ?? ""} onChange={set("date")} />}</Field>}
        <div className="col-span-2 grid grid-cols-2 gap-3">
          <Field label="Start">{(id) => <Input id={id} type="time" value={f.start} onChange={set("start")} />}</Field>
          <Field label="End" hint="Sleep and rest may cross midnight">{(id) => <Input id={id} type="time" value={f.end} onChange={set("end")} />}</Field>
        </div>
        {f.recurrence !== "once" && <>
          <Field label="Valid from (optional)">{(id) => <Input id={id} type="date" value={f.valid_from ?? ""} onChange={set("valid_from")} />}</Field>
          <Field label="Valid until (optional)" hint="e.g. end of term">{(id) => <Input id={id} type="date" value={f.valid_to ?? ""} onChange={set("valid_to")} />}</Field>
        </>}
      </div>
    </Modal>
  );
}

function WeekGrid({ entries, onEdit }: { entries: any[]; onEdit: (e: any) => void }) {
  const hours = Array.from({ length: END_H - START_H + 1 }, (_, i) => START_H + i);
  const H = (END_H - START_H) * 60 * PX;
  const blocks = (dow: number) => entries.filter((e) => e.recurrence === "daily" || (e.recurrence === "weekly" && e.day_of_week === dow)).flatMap((e) => {
    let s = toMin(e.start), en = toMin(e.end);
    const parts: [number, number][] = en > s ? [[s, en]] : [[s, 24 * 60], [0, en]];
    return parts.map(([a, b]) => ({ e, a: Math.max(a, START_H * 60), b: Math.min(b, END_H * 60) })).filter((x) => x.b > x.a);
  });
  return (
    <div className="flex overflow-x-auto">
      <div className="relative w-12 shrink-0" style={{ height: H + 24 }}>
        {hours.map((h) => <div key={h} className="absolute right-2 -translate-y-1/2 font-mono text-[10px] text-ink-500" style={{ top: 24 + (h - START_H) * 60 * PX }}>{String(h % 24).padStart(2, "0")}:00</div>)}
      </div>
      {DAYS.map((d, dow) => (
        <div key={d} className="min-w-[96px] flex-1 border-l border-ink-800">
          <div className="h-6 text-center text-xs font-medium text-ink-300">{d}</div>
          <div className="relative" style={{ height: H }}>
            {hours.slice(0, -1).map((h) => <div key={h} className="absolute inset-x-0 border-t border-ink-800/60" style={{ top: (h - START_H) * 60 * PX }} />)}
            {blocks(dow).map(({ e, a, b }, i) => (
              <button key={e.id + "-" + i} onClick={() => onEdit(e)} title={`${e.title} · ${kindName(e.kind)} · ${e.start}–${e.end}`}
                className={cx("absolute inset-x-1 overflow-hidden rounded border px-1.5 py-0.5 text-left text-[11px] leading-tight hover:brightness-125", KIND_CLS[e.kind])}
                style={{ top: (a - START_H * 60) * PX + 1, height: Math.max(14, (b - a) * PX - 2) }}>
                <div className="truncate font-medium">{e.title}</div>
                {(b - a) * PX > 28 && <div className="truncate opacity-70">{e.start}–{e.end}</div>}
              </button>
            ))}
          </div>
        </div>
      ))}
    </div>
  );
}

function Availability() {
  const [start, setStart] = useState(() => { const d = new Date(todayStr() + "T00:00:00Z"); return addDays(todayStr(), -((d.getUTCDay() + 6) % 7)); });
  const q = useQuery<any[]>("timetable.week", { start, days: 7 });
  return (
    <Card title="Training availability" subtitle="Free time minus your planning buffer; used for scheduling and replanning"
      actions={<><Button size="sm" variant="ghost" onClick={() => setStart(addDays(start, -7))}>Previous</Button><Button size="sm" variant="ghost" onClick={() => setStart(addDays(start, 7))}>Next</Button></>}>
      {q.loading && !q.data ? <Loading /> : q.error ? <ErrorBox error={q.error} /> : (
        <div className="grid grid-cols-2 gap-2 sm:grid-cols-4 lg:grid-cols-7">
          {q.data!.map((d: any) => (
            <div key={d.date} className={cx("rounded-md border p-2.5", d.date === todayStr() ? "border-accent-500/60" : "border-ink-800")}>
              <div className="text-xs text-ink-400">{fmtDay(d.date)}</div>
              <div className="mt-1 font-mono text-lg text-ink-100">{d.rest_day ? "Rest" : fmtDuration(d.training_minutes)}</div>
              <div className="mt-1 space-y-0.5">{d.slots.slice(0, 4).map((s: any, i: number) => <div key={i} className={cx("font-mono text-[11px]", s.preferred ? "text-emerald-300" : "text-ink-400")}>{String(Math.floor(s.start / 60)).padStart(2, "0")}:{String(s.start % 60).padStart(2, "0")}–{String(Math.floor(s.end / 60) % 24).padStart(2, "0")}:{String(s.end % 60).padStart(2, "0")}</div>)}</div>
              {d.note && <div className="mt-1 text-[11px] text-amber-200">{d.note}</div>}
            </div>
          ))}
        </div>
      )}
    </Card>
  );
}

export default function Timetable() {
  const q = useQuery<any[]>("timetable.list");
  const [edit, setEdit] = useState<any>(null);
  const [del, setDel] = useState<any>(null);
  const [replace, setReplace] = useState(false);
  const [importRes, setImportRes] = useState<any>(null);
  const { run, busy } = useAction();
  const toast = useToast();
  const entries = q.data ?? [];
  const once = entries.filter((e) => e.recurrence === "once");
  const exportCsv = async () => {
    if (isDesktop()) {
      const path = await pickSavePath("timetable.csv", "csv");
      if (!path) return;
      await run("x", () => call("timetable.export_csv", { path }), "Timetable exported");
    } else {
      const r: any = await run("x", () => call("timetable.export_csv"));
      if (!r) return;
      const a = document.createElement("a");
      a.href = URL.createObjectURL(new Blob([r.text], { type: "text/csv" }));
      a.download = "timetable.csv";
      a.click();
      toast("Timetable exported");
    }
  };
  return (
    <div className="space-y-4">
      <PageHeader title="Timetable" subtitle="School, lessons and commitments; training is planned only into free time"
        actions={<>
          <FileButton accept=".csv,text/csv" onText={async (text) => { const r = await run("i", () => mutate("timetable.import_csv", { text, replace })); if (r) setImportRes(r); }}><Upload className="h-4 w-4" /> Import CSV</FileButton>
          <Button variant="ghost" icon={<Download className="h-4 w-4" />} busy={busy === "x"} disabled={!entries.length} onClick={exportCsv}>Export CSV</Button>
          <Button variant="primary" icon={<Plus className="h-4 w-4" />} onClick={() => setEdit({})}>Add entry</Button>
        </>} />
      <div className="flex flex-wrap items-center gap-4">
        <Checkbox checked={replace} onChange={setReplace} label="Replace the existing timetable when importing" />
        <span className="text-xs text-ink-500">CSV columns: <code className="font-mono">title, kind, day, start, end</code> (optional <code className="font-mono">date, notes</code>). Day is Mon–Sun, "daily", or empty with a date.</span>
      </div>
      {importRes && <Note tone={importRes.errors.length ? "warn" : "info"}>Imported {importRes.imported} entr{importRes.imported === 1 ? "y" : "ies"}.{importRes.errors.length > 0 && <> Skipped rows: {importRes.errors.slice(0, 5).join("; ")}{importRes.errors.length > 5 ? ` and ${importRes.errors.length - 5} more` : ""}</>}</Note>}
      {q.loading && !q.data ? <Loading rows={6} /> : q.error ? <ErrorBox error={q.error} /> : !entries.length ? (
        <Card><Empty title="No timetable yet" action={<Button variant="primary" onClick={() => setEdit({})}>Add your first entry</Button>}>Without a timetable, sessions are planned using your daily hours from Settings. Add school hours and fixed commitments so plans and notifications respect them.</Empty></Card>
      ) : (
        <>
          <Card title="Weekly timetable" pad={false}>
            <div className="p-3"><WeekGrid entries={entries} onEdit={setEdit} /></div>
            <div className="flex flex-wrap gap-2 border-t border-ink-800 px-3 py-2">{KINDS.map((k) => <span key={k.id} className={cx("rounded border px-1.5 py-0.5 text-[11px]", KIND_CLS[k.id])}>{k.name}</span>)}</div>
          </Card>
          {once.length > 0 && (
            <Card title="One-off entries" pad={false}>
              <Table head={["Date", "Time", "Title", "Kind", ""]}>
                {once.map((e) => (
                  <tr key={e.id}>
                    <Td className="text-xs">{fmtDay(e.date)}</Td><Td className="font-mono text-xs">{e.start}–{e.end}</Td>
                    <Td><button className="text-ink-100 hover:underline" onClick={() => setEdit(e)}>{e.title}</button></Td>
                    <Td><Badge>{kindName(e.kind)}</Badge></Td>
                    <Td className="text-right"><IconButton label={`Delete ${e.title}`} onClick={() => setDel(e)}><Trash2 className="h-3.5 w-3.5" /></IconButton></Td>
                  </tr>
                ))}
              </Table>
            </Card>
          )}
          <Availability />
        </>
      )}
      {edit && <EntryModal e={edit} onClose={() => setEdit(null)} />}
      <Confirm open={!!del} onClose={() => setDel(null)} title="Delete entry?" confirmLabel={`Delete “${del?.title ?? ""}”`} body={<p>Future plans will treat this time as free.</p>} onConfirm={() => mutate("timetable.delete", { id: del.id })} />
    </div>
  );
}
