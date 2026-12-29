import { invoke } from "@tauri-apps/api/core";
import { ArrowLeft, Check, FileText, Plus, Trash2 } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { messageFor } from "./shared";

interface Note {
  id: number;
  title: string;
  body: string;
  updatedAt: number;
}

type EditStatus = "clean" | "dirty" | "saving" | "failed";

export function useNotes() {
  const [items, setItems] = useState<Note[]>([]);
  const [draft, setDraft] = useState<Note | null>(null);
  const [status, setStatus] = useState<EditStatus>("clean");
  const [loading, setLoading] = useState(true);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const dirty = useRef<Note | null>(null);
  const inFlight = useRef<Promise<boolean> | null>(null);
  const switching = useRef<Promise<boolean> | null>(null);

  async function load() {
    setLoading(true);
    setError("");
    try {
      setItems(await invoke<Note[]>("list_notes"));
    } catch (error) {
      setError(messageFor(error));
    } finally {
      setLoading(false);
    }
  }

  useEffect(() => { void load(); }, []);

  function updateItems(saved: Note) {
    setItems((previous) => [saved, ...previous.filter((item) => item.id !== saved.id)]);
  }

  function flush(): Promise<boolean> {
    if (inFlight.current) return inFlight.current;
    if (!dirty.current) return Promise.resolve(true);

    const saving = async () => {
      setStatus("saving");
      setError("");
      try {
        while (dirty.current) {
          const next = dirty.current;
          const saved = await invoke<Note>("save_note", { id: next.id, title: next.title, body: next.body });
          updateItems(saved);
          if (dirty.current === next) {
            dirty.current = null;
            setDraft(saved);
          }
        }
        setStatus("clean");
        return true;
      } catch (error) {
        setError(messageFor(error));
        setStatus("failed");
        return false;
      }
    };

    inFlight.current = saving().finally(() => { inFlight.current = null; });
    return inFlight.current;
  }

  useEffect(() => {
    if (status !== "dirty" || busy) return;
    const timer = window.setTimeout(() => void flush(), 480);
    return () => window.clearTimeout(timer);
  }, [draft, status, busy]);

  function edit(field: "title" | "body", value: string) {
    if (!draft || switching.current) return;
    const next = { ...(dirty.current ?? draft), [field]: value };
    dirty.current = next;
    setDraft(next);
    if (!inFlight.current) setStatus("dirty");
  }

  async function transition(action: () => void | Promise<void>, wait = false): Promise<boolean> {
    if (switching.current) {
      if (!wait) return false;
      await switching.current;
      return transition(action, true);
    }
    const perform = async () => {
      setBusy(true);
      try {
        if (!await flush()) return false;
        setError("");
        await action();
        return true;
      } catch (error) {
        setError(messageFor(error));
        return false;
      }
    };
    switching.current = perform().finally(() => {
      switching.current = null;
      setBusy(false);
    });
    return switching.current;
  }

  return {
    items, draft, status, busy, loading, error, edit, load, flush, transition,
    open: (note: Note | null) => transition(() => setDraft(note)),
    create: (title = "", body = "") => transition(async () => {
      const note = await invoke<Note>("create_note", { title, body });
      updateItems(note);
      setDraft(note);
    }),
    remove: (id: number) => transition(async () => {
      await invoke("delete_note", { id });
      setItems((previous) => previous.filter((note) => note.id !== id));
      setDraft(null);
    }),
  };
}

export function Notes({ notes }: { notes: ReturnType<typeof useNotes> }) {
  const { items, draft, loading, busy, status, error } = notes;
  const [confirmRemove, setConfirmRemove] = useState(false);
  const titleInput = useRef<HTMLInputElement>(null);
  const noteId = draft?.id;

  useEffect(() => {
    setConfirmRemove(false);
    if (noteId) titleInput.current?.focus();
  }, [noteId]);

  return (
    <section id="panel-notes" role="tabpanel" aria-labelledby="tab-notes" className="panel notes">
      <div className="section-heading">
        <div><span className="eyebrow">RUANG KERJA</span><h1>Catatan</h1></div>
        <button className="button primary" disabled={busy || loading} onClick={() => void notes.create()}><Plus size={16} /> Catatan baru</button>
      </div>
      {error && <div className="feedback error" role="alert">{error} {status === "failed" && <button className="text-button" onClick={() => void notes.flush()}>Coba simpan lagi</button>}{!draft && status !== "failed" && <button className="text-button" onClick={() => void notes.load()}>Muat ulang</button>}</div>}
      {draft ? (
        <div className="note-editor">
          <div className="editor-toolbar">
            <button className="text-button" disabled={busy} onClick={() => void notes.open(null)}><ArrowLeft size={15} /> Semua catatan</button>
            <div className="editor-actions">
              <span className="save-state" role="status">{status === "clean" ? <><Check size={13} /> Tersimpan</> : status === "failed" ? "Gagal menyimpan" : "Menyimpan…"}</span>
              <button type="button" className="icon-button danger" disabled={busy || confirmRemove} aria-label="Hapus catatan" title="Hapus catatan" onClick={() => setConfirmRemove(true)}><Trash2 size={15} /></button>
            </div>
          </div>
          {confirmRemove && <div className="feedback" role="group" aria-label="Konfirmasi hapus">Hapus catatan ini? <button disabled={busy} className="text-button danger" onClick={() => void notes.remove(draft.id)}>Hapus</button> <button className="text-button" onClick={() => setConfirmRemove(false)}>Batal</button></div>}
          <input ref={titleInput} aria-label="Judul catatan" placeholder="Judul catatan" className="note-title" value={draft.title} readOnly={busy} onChange={(event) => notes.edit("title", event.target.value)} />
          <textarea aria-label="Isi catatan" className="note-body" placeholder="Mulai menulis…" value={draft.body} readOnly={busy} onChange={(event) => notes.edit("body", event.target.value)} />
        </div>
      ) : loading ? <p className="muted">Memuat catatan…</p> : items.length ? (
        <ul className="note-list">
          {items.map((note) => (
            <li key={note.id}><button disabled={busy} onClick={() => void notes.open(note)}>
              <FileText size={18} />
              <span><strong>{note.title.trim() || "Tanpa judul"}</strong><small>{note.body.trim() || "Catatan kosong"}</small></span>
              <time dateTime={new Date(note.updatedAt * 1000).toISOString()}>{new Date(note.updatedAt * 1000).toLocaleDateString("id-ID", { day: "numeric", month: "short" })}</time>
            </button></li>
          ))}
        </ul>
      ) : !error && (
        <div className="empty-state"><span className="empty-icon"><FileText size={25} /></span><h2>Belum ada catatan</h2><p>Buat catatan baru untuk menyimpan ide dan pengingatmu.</p></div>
      )}
    </section>
  );
}
