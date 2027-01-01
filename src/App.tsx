import { invoke } from "@tauri-apps/api/core";
import { BarChart3, ChevronDown, ChevronUp, Circle, Cpu, FileText, MemoryStick, Music2, RectangleHorizontal, Sparkles } from "lucide-react";
import { useEffect, useEffectEvent, useRef, useState, type PointerEvent } from "react";
import { flushSync } from "react-dom";
import logo from "../logo.png";
import { Chat, useChat } from "./Chat";
import { Music, MusicCapsule } from "./Music";
import { useMusicLyrics } from "./MusicLyrics";
import { Notes, useNotes } from "./Notes";
import { type OverlayView, paintOverlayBeforeResize, waitForOverlaySize } from "./overlayLayout";
import { type Metrics, type MetricSummary, initialMetrics, ramPercent, Performance } from "./Performance";
import { usePlayback } from "./playback";
import { messageFor, percent, useNativeEvent } from "./shared";

const tabs = [
  { id: "performance", label: "Performa", icon: BarChart3 },
  { id: "chat", label: "Chat AI", icon: Sparkles },
  { id: "notes", label: "Catatan", icon: FileText },
  { id: "music", label: "Musik", icon: Music2 },
] as const;

type Tab = typeof tabs[number]["id"];
export type CollapsedMode = "compact" | "logo";
type OverlayMode = CollapsedMode | "player" | "expanded";

export function App({ initialMode }: { initialMode: CollapsedMode }) {
  const [mode, setMode] = useState<OverlayMode>(initialMode);
  const [collapsedMode, setCollapsedMode] = useState(initialMode);
  const expanded = mode === "expanded";
  const [collapsing, setCollapsing] = useState(false);
  const [tab, setTab] = useState<Tab>("performance");
  const [visible, setVisible] = useState(false);
  const [sizing, setSizing] = useState(true);
  const [pointerBusy, setPointerBusy] = useState(false);
  const [opensUp, setOpensUp] = useState(false);
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [metrics, setMetrics] = useState(initialMetrics);
  const [metricsError, setMetricsError] = useState("");
  const [error, setError] = useState("");
  const toggleButton = useRef<HTMLButtonElement>(null);
  const measured = useRef(false);
  const changing = useRef(false);
  const automaticAttempt = useRef<OverlayMode | null>(null);
  const dragStart = useRef<{ x: number; y: number; screenX: number; screenY: number; pointer: number } | null>(null);
  const dragFrame = useRef(0);
  const dragMove = useRef<Promise<void> | null>(null);
  const dragSettling = useRef(false);
  const dragged = useRef(false);
  const notes = useNotes();
  const chat = useChat();
  const playback = usePlayback(visible, mode === "player" || (expanded && tab === "music"));
  const playingTrack = playback.playing && Boolean(playback.track?.title.trim());
  const wantedCollapsedMode = playingTrack ? "player" : collapsedMode;
  const playerTrack = mode === "player" ? playback.track : undefined;
  const showLyrics = expanded ? tab === "music" : playingTrack;
  const lyrics = useMusicLyrics(playback.track, visible && showLyrics, playback.position);

  const syncCapsule = useEffectEvent(() => {
    if (!visible || expanded || mode === wantedCollapsedMode) {
      automaticAttempt.current = null;
      return;
    }
    if (sizing || pointerBusy || changing.current || automaticAttempt.current === wantedCollapsedMode) return;
    automaticAttempt.current = wantedCollapsedMode;
    void resize(wantedCollapsedMode, "automatic");
  });
  useEffect(() => {
    syncCapsule();
  }, [visible, expanded, mode, wantedCollapsedMode, sizing, pointerBusy]);

  useNativeEvent<Metrics>("performance-sample", ({ payload }) => {
    measured.current = true;
    setMetrics(payload);
    setMetricsError("");
  });
  useNativeEvent<MetricSummary>("performance-summary", ({ payload }) => {
    measured.current = true;
    setMetrics((previous) => ({ ...previous, ...payload, processesReady: false }));
    setMetricsError("");
  });
  useNativeEvent("overlay-visible", () => setVisible(true));
  useNativeEvent<boolean>("overlay-opens-up", ({ payload }) => setOpensUp(payload));
  useNativeEvent<"hide" | "exit">("overlay-lifecycle", ({ payload }) => { void finishLifecycle(payload); });
  useNativeEvent("overlay-blur", () => {
    if (visible && expanded && chat.recording.phase !== "permission") {
      void resize(wantedCollapsedMode, "outside");
    }
  });

  useEffect(() => {
    invoke<Metrics>("read_metrics").then((sample) => {
      if (!measured.current) setMetrics(sample);
    }).catch((error) => setMetricsError(messageFor(error)));
    invoke<{ view: OverlayView; visible: boolean }>("overlay_ready", { mode: initialMode })
      .then(async ({ view, visible }) => {
        if (visible) await waitForOverlaySize(view.size);
        setOpensUp(view.opensUp);
        setVisible(visible);
      })
      .catch((error) => setError(messageFor(error)))
      .finally(() => setSizing(false));
  }, [initialMode]);

  const reportLevel = !visible || mode === "logo" || mode === "player" ? "silent"
    : expanded && tab === "performance" ? "detailed" : "summary";
  useEffect(() => {
    invoke("watch_metrics", { level: reportLevel }).catch((error) => setMetricsError(messageFor(error)));
  }, [reportLevel]);

  async function finishLifecycle(action: "hide" | "exit") {
    const finished = await notes.transition(async () => {
      if (chat.recording.phase !== "transcribing") chat.recording.cancel();
      await chat.stopSpeaking();
      await invoke("finish_lifecycle", { action });
      if (action === "hide") setVisible(false);
    }, true);
    if (!finished) setError("CherryAir masih terbuka karena perubahan catatan belum tersimpan.");
  }

  async function resize(next: OverlayMode, trigger: "manual" | "outside" | "preference" | "automatic", preference?: CollapsedMode) {
    if (changing.current || dragStart.current || dragSettling.current) return;
    changing.current = true;
    setError("");
    let focusHeader = false;
    try {
      if (expanded) {
        await notes.transition(async () => {
          if (trigger === "outside") {
            if (chat.recording.phase === "recording") chat.recording.stop();
          } else if (chat.recording.phase !== "transcribing") {
            chat.recording.cancel();
          }
          if (!window.matchMedia("(prefers-reduced-motion: reduce)").matches) {
            setCollapsing(true);
            await new Promise((resolve) => window.setTimeout(resolve, 105));
          }
          await applyLayout(next, preference);
          if (trigger !== "outside") {
            setSettingsOpen(false);
            focusHeader = true;
          }
        }, true);
      } else {
        await applyLayout(next, preference);
        focusHeader = trigger !== "automatic";
      }
    } catch (error) {
      setError(messageFor(error));
    } finally {
      changing.current = false;
      setCollapsing(false);
      if (focusHeader) {
        flushSync(() => setSizing(false));
        toggleButton.current?.focus({ preventScroll: true });
      } else {
        setSizing(false);
      }
    }
  }

  async function applyLayout(next: OverlayMode, preference?: CollapsedMode) {
    flushSync(() => setSizing(true));
    await paintOverlayBeforeResize();
    const view = await invoke<OverlayView>("set_overlay", { mode: next, preference: preference ?? null });
    await waitForOverlaySize(view.size);
    flushSync(() => {
      setMode(next);
      setOpensUp(view.opensUp);
      if (preference) setCollapsedMode(preference);
    });
  }

  function toggle() {
    if (mode === "player") {
      setTab("music");
      setSettingsOpen(false);
    }
    return resize(expanded ? wantedCollapsedMode : "expanded", "manual");
  }

  function startDrag(event: PointerEvent<HTMLButtonElement>) {
    if (!event.isPrimary || event.button !== 0 || changing.current || dragSettling.current) return;
    dragged.current = false;
    dragStart.current = { x: event.clientX, y: event.clientY, screenX: event.screenX, screenY: event.screenY, pointer: event.pointerId };
    setPointerBusy(true);
    event.currentTarget.setPointerCapture(event.pointerId);
  }

  function moveDrag(event: PointerEvent<HTMLButtonElement>) {
    const start = dragStart.current;
    if (!start || start.pointer !== event.pointerId || !(event.buttons & 1)) return;
    if (!dragged.current && Math.hypot(event.screenX - start.screenX, event.screenY - start.screenY) < 4) return;
    dragged.current = true;
    event.preventDefault();
    if (!dragFrame.current) {
      dragFrame.current = window.requestAnimationFrame(() => {
        dragFrame.current = 0;
        if (dragMove.current) return;
        dragMove.current = invoke<void>("drag_overlay", { grabX: start.x, grabY: start.y, done: false })
          .catch((error) => setError(messageFor(error)))
          .finally(() => { dragMove.current = null; });
      });
    }
  }

  function cancelDrag() {
    window.cancelAnimationFrame(dragFrame.current);
    dragFrame.current = 0;
    dragStart.current = null;
    if (!dragSettling.current) setPointerBusy(false);
  }

  async function endDrag(event: PointerEvent<HTMLButtonElement>) {
    const start = dragStart.current;
    if (!start || start.pointer !== event.pointerId) return;
    const moved = dragged.current || Math.hypot(event.screenX - start.screenX, event.screenY - start.screenY) >= 4;
    dragged.current = moved;
    dragSettling.current = moved;
    cancelDrag();
    if (!moved) return;
    try {
      await dragMove.current;
      await invoke("drag_overlay", { grabX: start.x, grabY: start.y, done: true });
    } catch (error) {
      setError(messageFor(error));
    } finally {
      dragSettling.current = false;
      setPointerBusy(false);
    }
  }

  async function select(next: Tab) {
    if (next === tab || changing.current) return;
    setError("");
    if (tab === "notes") {
      await notes.transition(() => {
        setTab(next);
        setSettingsOpen(false);
      });
      return;
    }
    if (tab === "chat" && chat.recording.phase !== "transcribing") chat.recording.cancel();
    setTab(next);
    setSettingsOpen(false);
  }

  async function saveAnswer(answer: string) {
    const saved = await notes.create("Jawaban CherryAir", answer);
    if (saved) {
      await select("notes");
    } else {
      setError("Jawaban gagal disimpan sebagai catatan.");
    }
  }

  const otherMode = collapsedMode === "logo" ? "compact" : "logo";
  const modeLabel = playingTrack
    ? (otherMode === "logo" ? "Pakai logo saat musik berhenti" : "Pakai kapsul CPU/RAM saat musik berhenti")
    : (otherMode === "logo" ? "Ringkas ke logo saja" : "Ringkas ke kapsul");
  const capsuleLabel = playerTrack ? "Buka kontrol musik" : expanded ? "Ringkas CherryAir" : "Buka CherryAir";
  const capsuleDescription = playerTrack?.title ?? (mode === "logo" ? undefined : metrics.cpu === null
    ? "Sedang mengukur CPU dan RAM" : `CPU ${percent(metrics.cpu)}, RAM ${percent(ramPercent(metrics))}`);

  return (
    <main className={`shell ${mode}${sizing ? " sizing" : ""}${expanded && opensUp ? " opens-up" : ""}${expanded && tab === "music" ? " listening" : ""}`} onKeyDown={(event) => {
      if (!event.nativeEvent.isComposing && event.key === "Escape" && expanded) {
        event.preventDefault();
        if (tab === "chat" && settingsOpen) setSettingsOpen(false);
        else void toggle();
      }
    }}>
      <header className="overlay-header">
        <button ref={toggleButton} className="capsule" aria-expanded={expanded}
          aria-label={capsuleLabel} aria-description={capsuleDescription}
          onPointerDown={startDrag} onPointerMove={moveDrag} onPointerUp={endDrag}
          onPointerCancel={cancelDrag} onLostPointerCapture={cancelDrag}
          onClick={(event) => {
            if (event.detail !== 0 && dragged.current) return;
            void toggle();
          }}>
          {playerTrack ? <>
            <MusicCapsule track={playerTrack} lyric={lyrics.currentText} active={visible} />
            <ChevronDown className="chevron" size={15} />
          </> : <>
            <span className="brand">
              <img className="brand-icon" src={logo} width={38} height={38} alt="" draggable={false} />
              {mode !== "logo" && <span>CherryAir</span>}
            </span>
            {mode !== "logo" && <>
              <span className="capsule-metrics">
                <span className="mini-metric cpu"><Cpu size={13} /><span>CPU</span><strong>{percent(metrics.cpu)}</strong></span>
                <span className="mini-metric ram"><MemoryStick size={13} /><span>RAM</span><strong>{percent(ramPercent(metrics))}</strong></span>
              </span>
              <span className="chevron">{expanded && !opensUp ? <ChevronUp size={16} /> : <ChevronDown size={16} />}</span>
            </>}
          </>}
        </button>
        {expanded && <button className="icon-button mode-button" aria-label={modeLabel} title={modeLabel}
          onClick={() => void resize(playingTrack ? "player" : otherMode, "preference", otherMode)}>
          {otherMode === "logo" ? <Circle size={16} /> : <RectangleHorizontal size={17} />}
        </button>}
      </header>
      {expanded && <div className={collapsing ? "panel-wrap closing" : "panel-wrap"}>
        <div className="tabs" role="tablist" aria-label="Fitur CherryAir" onKeyDown={(event) => {
          const index = tabs.findIndex((item) => item.id === tab);
          const next = event.key === "ArrowRight" ? (index + 1) % tabs.length
            : event.key === "ArrowLeft" ? (index + tabs.length - 1) % tabs.length
            : event.key === "Home" ? 0 : event.key === "End" ? tabs.length - 1 : -1;
          if (next === -1) return;
          event.preventDefault();
          const id = tabs[next].id;
          void select(id).then(() => document.getElementById(`tab-${id}`)?.focus());
        }}>
          {tabs.map(({ id, label, icon: Icon }) => (
            <button id={`tab-${id}`} key={id} type="button" role="tab" aria-selected={tab === id} tabIndex={tab === id ? 0 : -1}
              aria-controls={`panel-${id}`} onClick={() => void select(id)}><Icon size={16} /> {label}</button>
          ))}
        </div>
        {error && <div className="global-error feedback error" role="alert">{error}</div>}
        <div className="workspace">
          {tab === "performance" && <Performance metrics={metrics} error={metricsError} />}
          {tab === "chat" && <Chat chat={chat} settingsOpen={settingsOpen} setSettingsOpen={setSettingsOpen} saveNote={(answer) => void saveAnswer(answer)} />}
          {tab === "notes" && <Notes notes={notes} />}
          {tab === "music" && <Music active={visible} playback={playback} lyrics={lyrics} />}
        </div>
      </div>}
    </main>
  );
}
