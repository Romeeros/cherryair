import { invoke } from "@tauri-apps/api/core";
import { ArrowUpRight, Captions, PencilLine, Plus } from "lucide-react";
import { type FormEvent, useEffect, useMemo, useRef, useState } from "react";
import { messageFor } from "./shared";

interface Line {
  time: number;
  text: string;
}

function timedLines(text: string): Line[] {
  const lines: Line[] = [];
  for (const line of text.split(/\r?\n/)) {
    const stamps = [...line.matchAll(/\[(\d{1,4}):([0-5]\d)(?:[.:](\d{1,3}))?\]/g)];
    if (stamps.length === 0 || line.slice(0, stamps[0].index).trim()) continue;
    const last = stamps[stamps.length - 1];
    const words = line.slice(last.index + last[0].length).trim();
    for (const [, minutes, seconds, fraction = ""] of stamps) {
      const time = (Number(minutes) * 60 + Number(seconds)) * 1000 + Number(fraction.padEnd(3, "0"));
      lines.push({ time, text: words });
    }
  }
  return lines.some((line) => line.text) ? lines.sort((first, second) => first.time - second.time) : [];
}

export function MusicLyrics({ title, artist, duration, position, openSpotifyTrack }: {
  title: string;
  artist: string;
  duration: number | null;
  position: number | null;
  openSpotifyTrack: () => void;
}) {
  const [text, setText] = useState("");
  const [draft, setDraft] = useState("");
  const [loaded, setLoaded] = useState(false);
  const [editing, setEditing] = useState(false);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState("");
  const viewport = useRef<HTMLDivElement>(null);
  const currentLine = useRef<HTMLParagraphElement>(null);
  const lines = useMemo(() => timedLines(text), [text]);
  let currentTime: number | null = null;
  if (position !== null) {
    for (const line of lines) {
      if (line.time > position) break;
      currentTime = line.time;
    }
  }

  useEffect(() => {
    let stopped = false;
    setText("");
    setError("");
    setLoaded(false);
    invoke<string | null>("read_lyrics", { title, artist, durationMs: duration }).then((result) => {
      if (!stopped) setText(result ?? "");
    }).catch((error) => {
      if (!stopped) setError(messageFor(error));
    }).finally(() => {
      if (!stopped) setLoaded(true);
    });
    return () => { stopped = true; };
  }, [title, artist, duration]);

  useEffect(() => {
    const panel = viewport.current;
    const active = currentLine.current;
    if (panel && active) {
      panel.scrollTop = active.offsetTop - (panel.clientHeight - active.offsetHeight) / 2;
    }
  }, [currentTime, editing, lines]);

  async function save(event: FormEvent) {
    event.preventDefault();
    if (saving) return;
    setSaving(true);
    setError("");
    try {
      const content = draft.trim();
      await invoke("save_lyrics", { title, artist, text: content });
      setText(content);
      setEditing(false);
    } catch (error) {
      setError(messageFor(error));
    } finally {
      setSaving(false);
    }
  }

  return (
    <section className="music-lyrics" aria-labelledby="music-lyrics-title">
      <header>
        <h2 id="music-lyrics-title"><Captions size={17} /> Lirik</h2>
        <button type="button" className="music-link music-spotify" onClick={openSpotifyTrack}>
          Buka di Spotify <ArrowUpRight size={14} />
        </button>
      </header>
      {!editing && !loaded && <p className="lyrics-empty">Mencari lirik di YouTube Music…</p>}
      {!editing && loaded && !text && !error && <p className="lyrics-empty">Lirik tidak ditemukan di YouTube Music. Kamu bisa menambahkan lirik lokal.</p>}
      {editing ? (
        <form className="lyrics-editor" onSubmit={save}>
          <textarea autoFocus aria-label="Lirik lagu" aria-describedby="lyric-format" value={draft}
            onChange={(event) => setDraft(event.target.value)} maxLength={65536} rows={4}
            placeholder="Tempel lirik teks atau isi berkas .lrc" />
          <p id="lyric-format">Beri penanda waktu seperti <code>[01:23.45]</code> untuk mengikuti lagu.</p>
          <div>
            <button type="button" className="music-link" disabled={saving} onClick={() => {
              setEditing(false);
              setError("");
            }}>Batal</button>
            <button type="submit" className="button lyrics-save" disabled={saving || !draft.trim()}>
              {saving ? "Menyimpan…" : "Simpan lirik"}
            </button>
          </div>
        </form>
      ) : text ? (
        <div ref={viewport} className="lyrics-scroll" role="region" aria-label="Teks lirik" tabIndex={0}>
          {lines.length ? lines.map((line, index) => {
            const current = currentTime === line.time;
            const first = index === 0 || lines[index - 1].time !== line.time;
            return <p key={index} ref={current && first ? currentLine : undefined}
              aria-current={current ? "true" : undefined}>{line.text || " "}</p>;
          }) : <p className="lyrics-plain">{text}</p>}
        </div>
      ) : null}
      {!editing && <button type="button" className="music-link lyrics-local" disabled={!loaded} onClick={() => {
        setDraft(text);
        setError("");
        setEditing(true);
      }}>
        {text ? <PencilLine size={14} /> : <Plus size={15} />}{text ? "Edit lirik lokal" : "Tambah lirik lokal"}
      </button>}
      {error && <p className="feedback error" role="alert">{error}</p>}
    </section>
  );
}
