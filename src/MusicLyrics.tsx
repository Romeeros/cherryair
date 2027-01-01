import { invoke } from "@tauri-apps/api/core";
import { ArrowUpRight, Captions, PencilLine, Plus } from "lucide-react";
import { type FormEvent, useEffect, useMemo, useRef, useState } from "react";
import { type Track } from "./playback";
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

export function useMusicLyrics(track: Track | undefined, active: boolean, position: number | null) {
  const title = track?.title.trim() ?? "";
  const artist = track?.artist.trim() ?? "";
  const key = JSON.stringify([title, artist]);
  const [result, setResult] = useState<{ key: string; text: string; error: string } | null>(null);
  const loaded = result?.key === key;
  const text = loaded ? result.text : "";
  const lines = useMemo(() => timedLines(text), [text]);
  let index = -1;
  for (let i = lines.length - 1; position !== null && i >= 0; i--) {
    if (lines[i].time <= position) { index = i; break; }
  }
  const currentTime = lines[index]?.time ?? null;

  useEffect(() => {
    if (!active || !title) return;
    let stopped = false;
    invoke<string | null>("read_lyrics", { title, artist }).then((result) => {
      if (!stopped) setResult({ key, text: result ?? "", error: "" });
    }).catch((error) => {
      if (!stopped) setResult({ key, text: "", error: messageFor(error) });
    });
    return () => { stopped = true; };
  }, [active, key, title, artist]);

  async function saveText(text: string) {
    await invoke("save_lyrics", { title, artist, text });
    setResult((previous) => previous?.key === key ? { key, text, error: "" } : previous);
  }

  return { text, lines, currentTime, currentText: lines[index]?.text ?? "", loaded, loadError: loaded ? result.error : "", saveText };
}

export function MusicLyrics({ lyrics, openSpotifyTrack }: {
  lyrics: ReturnType<typeof useMusicLyrics>;
  openSpotifyTrack: () => void;
}) {
  const { text, lines, currentTime, loaded, loadError, saveText } = lyrics;
  const [draft, setDraft] = useState("");
  const [editing, setEditing] = useState(false);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState("");
  const viewport = useRef<HTMLDivElement>(null);
  const currentLine = useRef<HTMLParagraphElement>(null);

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
      if (!content) return;
      await saveText(content);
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
      {!editing && !text && <p className="lyrics-empty">Tambahkan lirik .lrc milikmu agar barisnya mengikuti lagu di panel dan kapsul.</p>}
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
      {(error || loadError) && <p className="feedback error" role="alert">{error || loadError}</p>}
    </section>
  );
}
