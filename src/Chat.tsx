import { Channel, invoke } from "@tauri-apps/api/core";
import { ArrowDownToLine, ArrowLeft, AudioLines, KeyRound, Mic, RotateCw, Send, Settings2, Sparkles, Square, Volume2, X } from "lucide-react";
import { type FormEvent, type SetStateAction, useEffect, useMemo, useRef, useState } from "react";
import { useRecording } from "./recording";
import { messageFor } from "./shared";

type Provider = "openai" | "gemini" | "claude" | "ollama";
const providerNames: Record<Provider, string> = {
  openai: "OpenAI",
  gemini: "Google Gemini",
  claude: "Anthropic Claude",
  ollama: "Ollama lokal",
};

interface Profile {
  provider: Provider;
  model: string;
  hasApiKey: boolean;
}

interface AiSettings {
  provider: Provider;
  profiles: Profile[];
}

interface SettingsDraft {
  provider: Provider;
  model: string;
}

type TurnState = "streaming" | "done" | "cancelled" | "failed";
interface Turn {
  id: string;
  provider: Provider;
  question: string;
  answer: string;
  state: TurnState;
  error?: string;
}

export function useChat() {
  const [settings, setSettings] = useState<AiSettings | null>(null);
  const [settingsError, setSettingsError] = useState("");
  const [allTurns, setTurns] = useState<Turn[]>([]);
  const [drafts, setDrafts] = useState<Partial<Record<Provider, string>>>({});
  const [settingsDraft, setSettingsDraft] = useState<SettingsDraft | null>(null);
  const [speaking, setSpeaking] = useState<string | null>(null);
  const [error, setError] = useState("");
  const running = useRef<string | null>(null);
  const provider = settings?.provider ?? "openai";
  const profile = settings?.profiles.find((item) => item.provider === provider);
  const canSend = Boolean(profile && (provider === "ollama" || profile.hasApiKey));
  const audioProvider = provider === "openai" || provider === "gemini" ? provider : null;
  const canDictate = Boolean(profile?.hasApiKey && audioProvider);
  const turns = useMemo(() => allTurns.filter((turn) => turn.provider === provider), [allTurns, provider]);
  const input = drafts[provider] ?? "";

  function setInput(value: SetStateAction<string>) {
    setDrafts((previous) => ({
      ...previous,
      [provider]: typeof value === "function" ? value(previous[provider] ?? "") : value,
    }));
  }

  async function loadSettings() {
    setSettingsError("");
    try {
      setSettings(await invoke<AiSettings>("get_ai_settings"));
    } catch (error) {
      setSettingsError(messageFor(error));
    }
  }

  useEffect(() => { void loadSettings(); }, []);

  async function updateSettings({ provider, model }: SettingsDraft, key: string) {
    setSettings(await invoke<AiSettings>("save_ai_settings", { provider, model, apiKey: key.trim() || null }));
    setSettingsDraft(null);
    setSettingsError("");
    setError("");
  }

  async function removeKey(provider: Provider) {
    setSettings(await invoke<AiSettings>("remove_api_key", { provider }));
    setSettingsError("");
  }

  function updateTurn(id: string, update: Partial<Turn>) {
    setTurns((previous) => previous.map((turn) => turn.id === id ? { ...turn, ...update } : turn));
  }

  async function send(retry?: Turn) {
    const question = retry?.question ?? input.trim();
    if (!question || running.current || !canSend || (retry && retry.provider !== provider)) return;
    const id = retry?.id ?? crypto.randomUUID();
    const requestId = crypto.randomUUID();
    running.current = requestId;
    setError("");
    const context = (retry ? turns.slice(0, turns.findIndex((turn) => turn.id === retry.id)) : turns)
      .filter((turn) => turn.state === "done")
      .flatMap((turn) => [
        { role: "user", content: turn.question },
        { role: "assistant", content: turn.answer },
      ]);

    if (retry) updateTurn(id, { answer: "", state: "streaming", error: undefined });
    else {
      setTurns((previous) => [...previous, { id, provider, question, answer: "", state: "streaming" }]);
      setInput("");
    }

    const onChunk = new Channel<{ type: "delta"; text: string }>();
    let answer = "";
    onChunk.onmessage = (chunk) => {
      if (running.current !== requestId) return;
      answer += chunk.text;
      updateTurn(id, { answer });
    };

    try {
      const finalAnswer = await invoke<string | null>("stream_chat", {
        provider, requestId, messages: [...context, { role: "user", content: question }], onChunk,
      });
      updateTurn(id, finalAnswer === null ? { state: "cancelled" } : { state: "done", answer: finalAnswer });
    } catch (error) {
      updateTurn(id, { state: "failed", error: messageFor(error) });
    } finally {
      running.current = null;
    }
  }

  async function stop() {
    if (!running.current) return;
    try {
      await invoke("stop_chat", { requestId: running.current });
    } catch (error) {
      setError(messageFor(error));
    }
  }

  async function stopSpeaking() {
    if (!speaking) return;
    try {
      await invoke("stop_speaking");
    } catch (error) {
      setError(messageFor(error));
    }
  }

  async function speak(turn: Turn) {
    if (speaking) return;
    setError("");
    setSpeaking(turn.id);
    try {
      await invoke("speak_reply", { text: turn.answer });
    } catch (error) {
      setError(messageFor(error));
    } finally {
      setSpeaking(null);
    }
  }

  const recording = useRecording(audioProvider, (text) => setInput((previous) => previous.trim() ? `${previous.trimEnd()} ${text}` : text));
  return {
    settings, settingsError, loadSettings, updateSettings, removeKey, settingsDraft, setSettingsDraft,
    provider, canSend, canDictate, turns, input, setInput, error,
    sending: allTurns.some((turn) => turn.state === "streaming"), send, stop, speaking, speak, stopSpeaking, recording,
  };
}

function ChatSettings({ chat, close }: { chat: ReturnType<typeof useChat>; close: () => void }) {
  const [key, setKey] = useState("");
  const [busy, setBusy] = useState(false);
  const [feedback, setFeedback] = useState("");
  const activeProfile = chat.settings?.profiles.find((item) => item.provider === chat.provider);
  const form = chat.settingsDraft ?? { provider: chat.provider, model: activeProfile?.model ?? "" };
  const profile = chat.settings?.profiles.find((item) => item.provider === form.provider);
  const local = form.provider === "ollama";
  const locked = busy || chat.sending || chat.recording.phase === "transcribing";

  async function save(event: FormEvent) {
    event.preventDefault();
    if (!profile || locked) return;
    setBusy(true);
    setFeedback("");
    try {
      await chat.updateSettings(form, key);
      setKey("");
      close();
    } catch (error) {
      setFeedback(messageFor(error));
    } finally {
      setBusy(false);
    }
  }

  async function remove() {
    setBusy(true);
    setFeedback("");
    try {
      await chat.removeKey(form.provider);
      setKey("");
      setFeedback("API key dihapus.");
    } catch (error) {
      setFeedback(messageFor(error));
    } finally {
      setBusy(false);
    }
  }

  return (
    <div className="settings">
      <button className="text-button" onClick={() => { chat.setSettingsDraft(null); close(); }}><ArrowLeft size={16} /> Kembali ke chat</button>
      <h2>Pengaturan penyedia AI</h2>
      {chat.settingsError && <p className="feedback error" role="alert">{chat.settingsError} <button type="button" className="text-button" onClick={() => void chat.loadSettings()}>Coba ulang</button></p>}
      {chat.settings && <form onSubmit={(event) => void save(event)}>
        <fieldset disabled={locked}>
          <label>Penyedia
            <select value={form.provider} onChange={(event) => {
              const next = chat.settings?.profiles.find((item) => item.provider === event.target.value);
              if (next) {
                chat.setSettingsDraft({ provider: next.provider, model: next.model });
                setKey("");
                setFeedback("");
              }
            }}>
              {chat.settings.profiles.map((item) => <option key={item.provider} value={item.provider}>{providerNames[item.provider]}</option>)}
            </select>
          </label>
          <label>ID model <input value={form.model} onChange={(event) => chat.setSettingsDraft({ ...form, model: event.target.value })} required spellCheck={false} /></label>
          {!local && <label>API key <input type="password" value={key} onChange={(event) => setKey(event.target.value)} placeholder={profile?.hasApiKey ? "API key sudah tersimpan" : `Masukkan API key ${providerNames[form.provider]}`} autoComplete="off" spellCheck={false} /></label>}
          <p className="muted small">{local ? "Jalankan Ollama di PC ini dan unduh model sesuai ID di atas." : "API key disimpan di Windows Credential Manager."}</p>
          {feedback && <p className="feedback" role="status">{feedback}</p>}
          <div className="settings-actions">
            <button type="submit" className="button primary" disabled={!profile || !form.model.trim()}>Simpan pengaturan</button>
            {profile?.hasApiKey && <button type="button" className="text-button danger" onClick={() => void remove()}>Hapus API key</button>}
          </div>
        </fieldset>
        {!busy && locked && <p className="muted small">Tunggu permintaan yang sedang berlangsung selesai.</p>}
      </form>}
    </div>
  );
}

export function Chat({ chat, settingsOpen, setSettingsOpen, saveNote }: {
  chat: ReturnType<typeof useChat>;
  settingsOpen: boolean;
  setSettingsOpen: (open: boolean) => void;
  saveNote: (answer: string) => void;
}) {
  const scroll = useRef<HTMLDivElement>(null);
  const input = useRef<HTMLTextAreaElement>(null);
  const { recording } = chat;
  const voiceSupported = chat.provider === "openai" || chat.provider === "gemini";

  useEffect(() => {
    if (scroll.current) scroll.current.scrollTop = scroll.current.scrollHeight;
  }, [chat.turns, settingsOpen]);

  return (
    <section id="panel-chat" role="tabpanel" aria-labelledby="tab-chat" className="panel chat">
      <div className="section-heading">
        <div><span className="eyebrow">{providerNames[chat.provider]}</span><h1>Chat AI</h1></div>
        <button className="button subtle" aria-expanded={settingsOpen} onClick={() => { if (!settingsOpen && recording.phase !== "transcribing") recording.cancel(); setSettingsOpen(!settingsOpen); }}><Settings2 size={16} /> Pengaturan</button>
      </div>
      {settingsOpen ? <ChatSettings chat={chat} close={() => setSettingsOpen(false)} /> : (
        <>
          <div className="conversation" ref={scroll}>
            {chat.turns.length === 0 && (
              <div className="empty-state chat-empty">
                <span className="empty-icon"><Sparkles size={25} /></span>
                <h2>Apa yang ingin kamu bahas?</h2>
                <p>{voiceSupported ? "Ketik pertanyaan atau gunakan mikrofon untuk membuat draf pesan." : "Ketik pesan untuk memulai percakapan."}</p>
                {chat.settings && !chat.canSend && <button className="button subtle" onClick={() => setSettingsOpen(true)}><KeyRound size={15} /> Tambahkan API key</button>}
                {chat.settingsError && <div className="feedback error" role="alert">{chat.settingsError} <button className="text-button" onClick={() => void chat.loadSettings()}>Coba ulang</button></div>}
              </div>
            )}
            {chat.turns.map((turn, index) => (
              <article className="turn" key={turn.id}>
                <div className="user-message"><span className="sr-only">Kamu: </span>{turn.question}</div>
                <div className="assistant-message">
                  <span className="reply-label"><Sparkles size={13} /> CherryAir</span>
                  {turn.answer && <div className="answer-text">{turn.answer}</div>}
                  {turn.state === "streaming" && !turn.answer && <p className="muted small" role="status">Menyiapkan jawaban…</p>}
                  {turn.state === "cancelled" && <p className="muted small">Jawaban dihentikan.</p>}
                  {turn.error && <p className="feedback error" role="alert">{turn.error}</p>}
                  <div className="reply-actions">
                    {turn.answer && turn.state !== "streaming" && <>
                      <button className="text-button" disabled={Boolean(chat.speaking) && chat.speaking !== turn.id} onClick={() => void (chat.speaking === turn.id ? chat.stopSpeaking() : chat.speak(turn))}>
                        {chat.speaking === turn.id ? <><Square size={13} /> Hentikan audio</> : <><Volume2 size={15} /> Bacakan</>}
                      </button>
                      <button className="text-button" onClick={() => saveNote(turn.answer)}><ArrowDownToLine size={15} /> Simpan ke Catatan</button>
                    </>}
                    {(turn.state === "failed" || turn.state === "cancelled") && index === chat.turns.length - 1 && (
                      <button className="text-button" disabled={chat.sending || !chat.canSend} onClick={() => void chat.send(turn)}><RotateCw size={13} /> Coba ulang</button>
                    )}
                  </div>
                </div>
              </article>
            ))}
          </div>
          {chat.error && <p className="feedback error" role="alert">{chat.error}</p>}
          {recording.error && <p className="feedback error" role="alert">{recording.error}</p>}
          {recording.phase !== "idle" && (
            <div className="voice-status" role="status">
              {recording.phase === "recording" ? <><span className="recording-dot" /> Merekam · {recording.seconds} dtk</>
                : recording.phase === "permission" ? "Menunggu izin mikrofon…"
                : recording.phase === "finishing" ? "Menyiapkan rekaman…"
                : recording.phase === "transcribing" ? "Mentranskripsikan…"
                : <button className="text-button" onClick={() => void recording.transcribe().then(() => input.current?.focus())}><AudioLines size={16} /> Kirim rekaman ke {providerNames[chat.provider]}</button>}
              {recording.phase !== "transcribing" && <button className="icon-button" aria-label="Batalkan rekaman" title="Batalkan rekaman" onClick={recording.cancel}><X size={15} /></button>}
            </div>
          )}
          <form className="composer" onSubmit={(event) => { event.preventDefault(); void chat.send(); }}>
            {voiceSupported && <button type="button" className={recording.phase === "recording" ? "icon-button recording" : "icon-button"} aria-label={recording.phase === "recording" ? "Hentikan rekaman" : "Mulai rekaman"} title={recording.phase === "recording" ? "Hentikan rekaman" : "Mulai rekaman"}
              disabled={!chat.canDictate || !["idle", "recording"].includes(recording.phase)}
              onClick={() => void (recording.phase === "recording" ? recording.stop() : recording.start())}>{recording.phase === "recording" ? <Square size={17} /> : <Mic size={18} />}</button>}
            <textarea ref={input} rows={2} aria-label="Pesan chat" placeholder="Tulis pesan…" value={chat.input} onChange={(event) => chat.setInput(event.target.value)}
              onKeyDown={(event) => {
                if (event.key === "Enter" && !event.shiftKey && !event.nativeEvent.isComposing) {
                  event.preventDefault();
                  void chat.send();
                }
              }} />
            {chat.sending ? <button type="button" className="button primary icon-only" aria-label="Hentikan jawaban" title="Hentikan jawaban" onClick={() => void chat.stop()}><Square size={17} /></button>
              : <button type="submit" className="button primary icon-only" disabled={!chat.canSend || !chat.input.trim()} aria-label="Kirim pesan" title="Kirim pesan"><Send size={17} /></button>}
          </form>
        </>
      )}
    </section>
  );
}
