import { invoke } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { BarChart3, ChevronDown, ChevronUp, Circle, Cpu, FileText, MemoryStick, Music2, RectangleHorizontal, Sparkles } from "lucide-react";
import { useEffect, useRef, useState, type PointerEvent } from "react";
import { flushSync } from "react-dom";
import logo from "../logo.png";
import { Chat, useChat } from "./Chat";
import { Music } from "./Music";
import { Notes, useNotes } from "./Notes";
import { type OverlaySize, paintOverlayBeforeResize, waitForOverlaySize } from "./overlayLayout";
import { type Metrics, type MetricSummary, initialMetrics, ramPercent, Performance } from "./Performance";
import { messageFor, percent, useNativeEvent } from "./shared";

const tabs = [
  { id: "performance", label: "Performa", icon: BarChart3 },
  { id: "chat", label: "Chat AI", icon: Sparkles },
  { id: "notes", label: "Catatan", icon: FileText },
  { id: "music", label: "Musik", icon: Music2 },
] as const;

type Tab = typeof tabs[number]["id"];
export type CollapsedMode = "compact" | "logo";
type OverlayMode = CollapsedMode | "expanded";

export function App({ initialMode }: { initialMode: CollapsedMode }) {
  const [mode, setMode] = useState<OverlayMode>(initialMode);
  const [collapsedMode, setCollapsedMode] = useState(initialMode);
  const expanded = mode === "expanded";
  const [collapsing, setCollapsing] = useState(false);
  const [tab, setTab] = useState<Tab>("performance");
  const [visible, setVisible] = useState(false);
  const [sizing, setSizing] = useState(true);
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [metrics, setMetrics] = useState(initialMetrics);
  const [metricsError, setMetricsError] = useState("");
  const [error, setError] = useState("");
  const toggleButton = useRef<HTMLButtonElement>(null);
  const measured = useRef(false);
  const changing = useRef(false);
  const dragStart = useRef<{ x: number; y: number } | null>(null);
  const dragged = useRef(false);
  const notes = useNotes();
  const chat = useChat();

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
  useNativeEvent<"hide" | "exit">("overlay-lifecycle", ({ payload }) => { void finishLifecycle(payload); });
  useNativeEvent("overlay-blur", () => {
    if (visible && expanded && chat.recording.phase !== "permission") {
      void resize(collapsedMode, "outside");
    }
  });

  useEffect(() => {
    invoke<Metrics>("read_metrics").then((sample) => {
      if (!measured.current) setMetrics(sample);
    }).catch((error) => setMetricsError(messageFor(error)));
    invoke<{ size: OverlaySize; visible: boolean }>("overlay_ready", { mode: initialMode })
      .then(async ({ size, visible }) => {
        if (visible) await waitForOverlaySize(size);
        setVisible(visible);
      })
      .catch((error) => setError(messageFor(error)))
      .finally(() => setSizing(false));
  }, [initialMode]);

  const reportLevel = !visible || mode === "logo" ? "silent"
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

  async function resize(next: OverlayMode, trigger: "manual" | "outside" | "preference") {
    if (changing.current) return;
    changing.current = true;
    setError("");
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
          await applyLayout(next, trigger === "preference");
          if (trigger !== "outside") {
            setSettingsOpen(false);
            toggleButton.current?.focus({ preventScroll: true });
          }
        }, true);
      } else {
        await applyLayout(next, false);
        toggleButton.current?.focus({ preventScroll: true });
      }
    } catch (error) {
      setError(messageFor(error));
    } finally {
      changing.current = false;
      setCollapsing(false);
      setSizing(false);
    }
  }

  async function applyLayout(next: OverlayMode, remember: boolean) {
    flushSync(() => setSizing(true));
    await paintOverlayBeforeResize();
    const size = await invoke<OverlaySize>("set_overlay", { mode: next, remember });
    await waitForOverlaySize(size);
    flushSync(() => {
      setMode(next);
      setSizing(false);
      setCollapsing(false);
      if (remember && next !== "expanded") setCollapsedMode(next);
    });
  }

  function toggle() {
    return resize(expanded ? collapsedMode : "expanded", "manual");
  }

  function startDrag(event: PointerEvent<HTMLSpanElement>) {
    if (event.button !== 0) return;
    dragStart.current = { x: event.clientX, y: event.clientY };
    dragged.current = false;
  }

  function moveDrag(event: PointerEvent<HTMLSpanElement>) {
    const start = dragStart.current;
    if (!start || dragged.current) return;
    if (Math.hypot(event.clientX - start.x, event.clientY - start.y) < 4) return;
    dragged.current = true;
    dragStart.current = null;
    event.preventDefault();
    void getCurrentWindow().startDragging();
  }

  function endDrag() {
    dragStart.current = null;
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
  const modeLabel = otherMode === "logo" ? "Ringkas ke logo saja" : "Ringkas ke kapsul";

  return (
    <main className={`shell ${mode}${sizing ? " sizing" : ""}${expanded && tab === "music" ? " listening" : ""}`} onKeyDown={(event) => {
      if (!event.nativeEvent.isComposing && event.key === "Escape" && expanded) {
        event.preventDefault();
        if (tab === "chat" && settingsOpen) setSettingsOpen(false);
        else void toggle();
      }
    }}>
      <header className="overlay-header">
        <button ref={toggleButton} className="capsule" aria-expanded={expanded}
          aria-label={expanded ? "Ringkas CherryAir" : "Buka CherryAir"}
          aria-description={mode === "logo" ? undefined : metrics.cpu === null ? "Sedang mengukur CPU dan RAM" : `CPU ${percent(metrics.cpu)}, RAM ${percent(ramPercent(metrics))}`}
          onClick={() => void toggle()}>
          <span className="brand drag-region"
            onPointerDown={startDrag} onPointerMove={moveDrag} onPointerUp={endDrag}
            onPointerCancel={endDrag}
            onClick={(event) => {
              if (dragged.current) {
                event.preventDefault();
                event.stopPropagation();
                dragged.current = false;
              }
            }}>
            <img className="brand-icon" src={logo} width={38} height={38} alt="" draggable={false} />
            {mode !== "logo" && <span>CherryAir</span>}
          </span>
          {mode !== "logo" && <>
            <span className="capsule-metrics">
              <span className="mini-metric cpu"><Cpu size={13} /><span>CPU</span><strong>{percent(metrics.cpu)}</strong></span>
              <span className="mini-metric ram"><MemoryStick size={13} /><span>RAM</span><strong>{percent(ramPercent(metrics))}</strong></span>
            </span>
            <span className="chevron">{expanded ? <ChevronUp size={16} /> : <ChevronDown size={16} />}</span>
          </>}
        </button>
        {expanded && <button className="icon-button mode-button" aria-label={modeLabel} title={modeLabel}
          onClick={() => void resize(otherMode, "preference")}>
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
          {tab === "music" && <Music active={visible} />}
        </div>
      </div>}
    </main>
  );
}
