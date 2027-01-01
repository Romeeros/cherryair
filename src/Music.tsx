import { invoke } from "@tauri-apps/api/core";
import { ArrowUpRight, Music2, Pause, Play, Search, SkipBack, SkipForward } from "lucide-react";
import { type FormEvent, useEffect, useState } from "react";
import { MusicLyrics, type useMusicLyrics } from "./MusicLyrics";
import { type Track, type usePlayback } from "./playback";
import { messageFor } from "./shared";

type Action = "previous" | "togglePlay" | "next";

function timestamp(milliseconds: number | null) {
  if (milliseconds === null) return "–:––";
  const seconds = Math.floor(milliseconds / 1000);
  return `${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, "0")}`;
}

function Cover({ track, active, compact = false }: { track: Track; active: boolean; compact?: boolean }) {
  const [image, setImage] = useState<string | null>(null);
  const { id, title, artist, album } = track;
  useEffect(() => {
    if (!active) return;
    let stopped = false;
    let retry = 0;
    async function load(attempt: number) {
      const cover = await invoke<string | null>("read_cover", { id, title, artist, album }).catch(() => null);
      if (stopped) return;
      if (cover) setImage(cover);
      else if (attempt < 2) retry = window.setTimeout(() => void load(attempt + 1), 2400);
    }
    void load(0);
    return () => { stopped = true; window.clearTimeout(retry); };
  }, [active, id, title, artist, album]);

  return <span className={compact ? "player-artwork" : "music-cover"}>
    {image ? <img src={image} alt="" decoding="async" draggable={false} onError={() => setImage(null)} /> : <Music2 size={compact ? 16 : 35} />}
  </span>;
}

export function MusicCapsule({ track, lyric, active }: { track: Track; lyric: string; active: boolean }) {
  return <>
    <Cover key={JSON.stringify([track.id, track.title, track.artist, track.album])} track={track} active={active} compact />
    <span className="player-caption">
      <span className="player-title">{track.title}</span>
      <span className={lyric ? "player-lyric" : "player-artist"}>{lyric || track.artist || track.app}</span>
    </span>
  </>;
}

export function Music({ active, playback, lyrics }: {
  active: boolean;
  playback: ReturnType<typeof usePlayback>;
  lyrics: ReturnType<typeof useMusicLyrics>;
}) {
  const [query, setQuery] = useState("");
  const [busy, setBusy] = useState(false);
  const [actionError, setActionError] = useState("");
  const { tracks, track, playing, position, duration, ready, statusError, selectTrack, refresh } = playback;

  async function openSpotify(search: string | null) {
    setActionError("");
    try {
      await invoke("open_spotify_web", { query: search });
    } catch (error) {
      setActionError(messageFor(error));
    }
  }

  async function openSpotifyTrack() {
    if (!track) return;
    setActionError("");
    try {
      await invoke("open_track_in_spotify", { id: track.id, title: track.title, artist: track.artist });
    } catch (error) {
      setActionError(messageFor(error));
    }
  }

  function search(event: FormEvent) {
    event.preventDefault();
    const text = query.trim();
    if (text) void openSpotify(text);
  }

  async function control(action: Action) {
    if (!track || busy) return;
    setBusy(true);
    setActionError("");
    try {
      await invoke("control_music", { id: track.id, action });
      await refresh();
    } catch (error) {
      setActionError(messageFor(error));
    } finally {
      setBusy(false);
    }
  }

  return (
    <section id="panel-music" role="tabpanel" aria-labelledby="tab-music" className="panel music">
      <div className="music-heading">
        <h1>Musik</h1>
        <button type="button" className="music-link music-spotify" onClick={() => void openSpotify(null)}>
          Spotify Web <ArrowUpRight size={15} />
        </button>
      </div>

      <form className="music-search" role="search" aria-label="Cari di Spotify" onSubmit={search}>
        <Search size={17} />
        <input aria-label="Judul lagu atau artis" placeholder="Cari lagu atau artis…" maxLength={160}
          value={query} onChange={(event) => setQuery(event.target.value)} />
        <button type="submit" className="music-link" disabled={!query.trim()}>Cari di Spotify</button>
      </form>

      {tracks.length > 1 && (
        <label className="music-source">Sumber media
          <select value={track?.id ?? ""} onChange={(event) => {
            selectTrack(Number(event.target.value));
            setActionError("");
          }}>
            {tracks.map((item) => <option key={item.id} value={item.id}>{item.app} · {item.title || "Tanpa judul"}</option>)}
          </select>
        </label>
      )}

      {track ? (
        <>
          <div className="music-player">
            <div className="music-track">
              <Cover key={JSON.stringify([track.id, track.title, track.artist, track.album])} track={track} active={active} />
              <div className="music-track-text">
                <p className={`music-status${playing ? " is-playing" : ""}`}>
                  <span className="status-dot" /> {playing ? "Sedang diputar" : "Dijeda"}
                </p>
                <h2 title={track.title}>{track.title || "Tanpa judul"}</h2>
                {track.artist && <p className="music-artist" title={track.artist}>{track.artist}</p>}
                <p className="music-album" title={track.album}>{track.album || track.app}</p>
              </div>
            </div>
            <div className="music-timeline">
              <span>{timestamp(position)}</span>
              {duration !== null && position !== null
                ? <progress aria-label="Progres lagu" value={position} max={duration} />
                : <span className="music-timeline-track" />}
              <span>{timestamp(duration)}</span>
            </div>
            <div className="music-controls" role="group" aria-label="Kontrol pemutaran">
              <button type="button" title="Lagu sebelumnya" aria-label="Lagu sebelumnya"
                disabled={busy || !track.canPrevious} onClick={() => void control("previous")}><SkipBack size={19} /></button>
              <button type="button" className="music-play" title={playing ? "Jeda" : "Putar"} aria-label={playing ? "Jeda" : "Putar"}
                disabled={busy || !track.canTogglePlay} onClick={() => void control("togglePlay")}>
                {playing ? <Pause size={20} fill="currentColor" /> : <Play size={20} fill="currentColor" />}
              </button>
              <button type="button" title="Lagu berikutnya" aria-label="Lagu berikutnya"
                disabled={busy || !track.canNext} onClick={() => void control("next")}><SkipForward size={19} /></button>
            </div>
          </div>
          {track.title.trim() && <MusicLyrics key={JSON.stringify([track.title, track.artist])}
            lyrics={lyrics} openSpotifyTrack={() => void openSpotifyTrack()} />}
        </>
      ) : (
        <div className="music-player empty-state music-empty">
          <div className="music-cover"><Music2 size={32} /></div>
          <h2>{ready || statusError ? "Belum ada musik yang terdeteksi" : "Memeriksa pemutar Windows…"}</h2>
          <p>Putar lagu di Spotify Web untuk melihat sampul, progres, dan kontrolnya di sini.</p>
        </div>
      )}
      {statusError && <p className="feedback error" role="alert">{statusError}</p>}
      {actionError && <p className="feedback error" role="alert">{actionError}</p>}
    </section>
  );
}
