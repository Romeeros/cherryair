import { invoke } from "@tauri-apps/api/core";
import { useCallback, useEffect, useRef, useState } from "react";
import { messageFor } from "./shared";

export interface Track {
  id: number;
  app: string;
  title: string;
  artist: string;
  album: string;
  playing: boolean;
  canPrevious: boolean;
  canTogglePlay: boolean;
  canNext: boolean;
  positionMs: number | null;
  durationMs: number | null;
  rate: number;
}

interface MusicSnapshot {
  currentId: number | null;
  tracks: Track[];
}

export function usePlayback(active: boolean, showPosition: boolean) {
  const [selectedId, selectTrack] = useState<number | null>(null);
  const [sample, setSample] = useState<{ snapshot: MusicSnapshot; received: number } | null>(null);
  const [clock, setClock] = useState(0);
  const [statusError, setStatusError] = useState("");
  const request = useRef(0);
  const tracks = sample?.snapshot.tracks ?? [];
  const current = tracks.find((item) => item.id === sample?.snapshot.currentId);
  const track = tracks.find((item) => item.id === selectedId)
    ?? tracks.find((item) => item.app === "Spotify" && item.playing)
    ?? (current?.playing ? current : tracks.find((item) => item.playing))
    ?? current
    ?? tracks.find((item) => item.app === "Spotify")
    ?? tracks[0];
  const playing = track?.playing ?? false;

  const refresh = useCallback(async () => {
    const id = ++request.current;
    try {
      const snapshot = await invoke<MusicSnapshot>("read_music");
      if (id !== request.current) return;
      const received = performance.now();
      setSample({ snapshot, received });
      setClock(received);
      setStatusError("");
      return snapshot;
    } catch (error) {
      if (id !== request.current) return;
      setSample(null);
      setStatusError(messageFor(error));
    }
  }, []);

  useEffect(() => {
    if (!active) return;
    let stopped = false;
    let timer = 0;
    async function poll() {
      const snapshot = await refresh();
      if (!stopped) {
        const playing = snapshot?.tracks.some((item) => item.playing);
        timer = window.setTimeout(poll, playing ? 1400 : 2600);
      }
    }
    void poll();
    return () => {
      stopped = true;
      request.current++;
      window.clearTimeout(timer);
    };
  }, [active, refresh]);

  useEffect(() => {
    if (!active || !playing || !showPosition) return;
    const timer = window.setInterval(() => setClock(performance.now()), 250);
    return () => window.clearInterval(timer);
  }, [active, playing, showPosition]);

  const duration = track?.durationMs ?? null;
  const elapsed = (sample && playing) ? Math.max(0, clock - sample.received) : 0;
  const projected = track?.positionMs == null ? null : track.positionMs + elapsed * track.rate;
  const position = duration === null || projected === null ? projected : Math.min(projected, duration);

  return { tracks, track, playing, position, duration, ready: sample !== null, statusError, selectTrack, refresh };
}
