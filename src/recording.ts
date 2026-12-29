import { invoke } from "@tauri-apps/api/core";
import { useRef, useState } from "react";
import { messageFor } from "./shared";

const FORMATS = [
  { format: "webm", mime: "audio/webm;codecs=opus" },
  { format: "ogg", mime: "audio/ogg;codecs=opus" },
  { format: "mp4", mime: "audio/mp4" },
];
const LIMIT_SECONDS = 120;

type Phase = "idle" | "permission" | "recording" | "finishing" | "ready" | "transcribing";
type Clip = { data: Blob; format: string };
type Session = { recorder: MediaRecorder; stream: MediaStream; timer: number; started: number };

function captureError(error: unknown) {
  if (error instanceof DOMException) {
    if (["NotAllowedError", "SecurityError"].includes(error.name)) return "Izin mikrofon ditolak. Periksa pengaturan privasi mikrofon Windows.";
    if (["NotFoundError", "DevicesNotFoundError"].includes(error.name)) return "Mikrofon tidak ditemukan.";
    if (error.name === "NotReadableError") return "Mikrofon tidak dapat digunakan. Periksa apakah aplikasi lain sedang memakainya.";
  }
  return messageFor(error);
}

function release(session: Session) {
  window.clearInterval(session.timer);
  session.stream.getTracks().forEach((track) => track.stop());
}

export function useRecording(provider: "openai" | "gemini" | null, onTranscript: (text: string) => void) {
  const [phase, setPhase] = useState<Phase>("idle");
  const [seconds, setSeconds] = useState(0);
  const [error, setError] = useState("");
  const clip = useRef<Clip | null>(null);
  const active = useRef<Session | null>(null);
  const generation = useRef(0);

  function cancel() {
    generation.current++;
    const session = active.current;
    active.current = null;
    if (session) {
      if (session.recorder.state !== "inactive") session.recorder.stop();
      release(session);
    }
    clip.current = null;
    setError("");
    setPhase("idle");
  }

  function stop() {
    const session = active.current;
    if (!session || session.recorder.state === "inactive") return;
    setPhase("finishing");
    window.clearInterval(session.timer);
    session.recorder.stop();
  }

  async function start() {
    if (phase !== "idle") return;
    const id = ++generation.current;
    setError("");
    setSeconds(0);
    setPhase("permission");
    let stream: MediaStream | undefined;
    try {
      if (!navigator.mediaDevices?.getUserMedia || typeof MediaRecorder === "undefined") {
        throw new Error("Perekaman mikrofon tidak tersedia di WebView2 ini.");
      }
      const format = FORMATS.find(({ mime }) => MediaRecorder.isTypeSupported(mime));
      if (!format) throw new Error("WebView2 tidak mendukung format perekaman audio.");
      stream = await navigator.mediaDevices.getUserMedia({ audio: true });
      if (id !== generation.current) {
        stream.getTracks().forEach((track) => track.stop());
        return;
      }
      const recorder = new MediaRecorder(stream, { mimeType: format.mime, audioBitsPerSecond: 64_000 });
      const chunks: Blob[] = [];
      const session: Session = { recorder, stream, timer: 0, started: performance.now() };
      recorder.ondataavailable = ({ data }) => { if (data.size) chunks.push(data); };
      recorder.onerror = () => {
        if (id !== generation.current) return;
        cancel();
        setError("Rekaman gagal. Periksa mikrofon lalu coba lagi.");
      };
      recorder.onstop = () => {
        release(session);
        if (id !== generation.current) return;
        active.current = null;
        const data = new Blob(chunks, { type: recorder.mimeType });
        if (!data.size) {
          setError("Rekaman kosong. Coba bicara setelah mikrofon menyala.");
          setPhase("idle");
          return;
        }
        clip.current = { data, format: format.format };
        setPhase("ready");
      };
      recorder.start(250);
      active.current = session;
      session.timer = window.setInterval(() => {
        const elapsed = Math.floor((performance.now() - session.started) / 1000);
        setSeconds(Math.min(elapsed, LIMIT_SECONDS));
        if (elapsed >= LIMIT_SECONDS) stop();
      }, 250);
      setPhase("recording");
    } catch (error) {
      stream?.getTracks().forEach((track) => track.stop());
      if (id !== generation.current) return;
      setError(captureError(error));
      setPhase("idle");
    }
  }

  async function transcribe() {
    const recording = clip.current;
    if (phase !== "ready" || !recording || !provider) return;
    const id = generation.current;
    setError("");
    setPhase("transcribing");
    try {
      const text = await invoke<string>("transcribe_audio", await recording.data.arrayBuffer(), {
        headers: { "x-audio-format": recording.format, "x-cherryair-provider": provider },
      });
      if (id !== generation.current) return;
      clip.current = null;
      onTranscript(text);
      setPhase("idle");
    } catch (error) {
      if (id !== generation.current) return;
      setError(messageFor(error));
      setPhase("ready");
    }
  }

  return { phase, seconds, error, start, stop, cancel, transcribe };
}
