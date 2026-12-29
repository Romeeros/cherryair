mod providers;

use crate::{credentials, notes::Storage};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use eventsource_stream::Eventsource;
use futures_util::StreamExt;
use providers::{
    chat_request, gemini_key, gemini_text, provider_error, stream_update, Provider, GEMINI, OPENAI,
};
use reqwest::{multipart, Client, Response, StatusCode};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{sync::Mutex, time::Duration};
use tauri::{
    ipc::{Channel, InvokeBody, Request},
    State,
};
use tokio_util::sync::CancellationToken;

const TRANSCRIPTION_MODEL: &str = "gpt-transcribe";
const MAX_AUDIO_BYTES: usize = 25_000_000;
const MAX_GEMINI_AUDIO_BYTES: usize = 14_000_000;

pub struct Ai {
    client: Client,
    local_client: Client,
    active: Mutex<Option<(String, CancellationToken)>>,
}

impl Ai {
    pub fn new() -> reqwest::Result<Self> {
        let client = || {
            Client::builder()
                .connect_timeout(Duration::from_secs(12))
                .timeout(Duration::from_secs(180))
                .redirect(reqwest::redirect::Policy::none())
        };
        Ok(Self {
            client: client().build()?,
            local_client: client().no_proxy().build()?,
            active: Mutex::new(None),
        })
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AiSettings {
    provider: Provider,
    profiles: Vec<Profile>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Profile {
    provider: Provider,
    model: String,
    has_api_key: bool,
}

#[tauri::command]
pub fn get_ai_settings(storage: State<'_, Storage>) -> Result<AiSettings, String> {
    settings(&storage)
}

fn settings(storage: &Storage) -> Result<AiSettings, String> {
    let profiles = Provider::ALL
        .into_iter()
        .map(|provider| {
            Ok(Profile {
                provider,
                model: saved_model(storage, provider)?,
                has_api_key: provider.needs_key() && credentials::read(provider.label())?.is_some(),
            })
        })
        .collect::<Result<_, String>>()?;
    Ok(AiSettings {
        provider: saved_provider(storage)?,
        profiles,
    })
}

fn saved_provider(storage: &Storage) -> Result<Provider, String> {
    let selected = storage.setting("chat_provider")?;
    Ok(Provider::ALL
        .into_iter()
        .find(|provider| selected.as_deref() == Some(provider.id()))
        .unwrap_or_default())
}

fn saved_model(storage: &Storage, provider: Provider) -> Result<String, String> {
    Ok(storage
        .setting(provider.model_key())?
        .unwrap_or_else(|| provider.default_model().into()))
}

#[tauri::command]
pub fn save_ai_settings(
    storage: State<'_, Storage>,
    provider: Provider,
    model: String,
    api_key: Option<String>,
) -> Result<AiSettings, String> {
    let model = provider.validate_model(&model)?;
    if let Some(key) = api_key
        .as_deref()
        .map(str::trim)
        .filter(|key| !key.is_empty())
    {
        if !provider.needs_key() {
            return Err("Ollama lokal tidak memerlukan API key.".into());
        }
        if key.len() > 2560
            || !key.bytes().all(|byte| byte.is_ascii_graphic())
            || (provider == Provider::OpenAi && !key.starts_with("sk-"))
        {
            return Err(format!("Format API key {} tidak valid.", provider.label()));
        }
        credentials::write(provider.label(), key)?;
    }
    storage.save_chat_selection(provider.id(), provider.model_key(), model)?;
    settings(&storage)
}

#[tauri::command]
pub fn remove_api_key(
    storage: State<'_, Storage>,
    provider: Provider,
) -> Result<AiSettings, String> {
    if provider.needs_key() {
        credentials::remove(provider.label())?;
    }
    settings(&storage)
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Role {
    User,
    Assistant,
}

#[derive(Serialize, Deserialize)]
pub struct Message {
    role: Role,
    content: String,
}

#[derive(Serialize, Clone)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Chunk {
    Delta { text: String },
}

fn openai_error(payload: &Value, status: Option<StatusCode>) -> String {
    let error = payload
        .get("error")
        .filter(|detail| detail.is_object())
        .unwrap_or(payload);
    let code = error["code"]
        .as_str()
        .filter(|code| !code.is_empty())
        .or_else(|| error["type"].as_str().filter(|kind| *kind != "error"));
    match (code, status) {
        (Some("credit_balance_exhausted"), _) => {
            "Saldo kredit OpenAI API habis. Buka Billing di OpenAI Platform untuk menambah kredit."
                .into()
        }
        (Some("insufficient_quota" | "billing_not_active"), _) => {
            "Saldo atau kuota OpenAI API tidak tersedia. Periksa saldo di Billing OpenAI Platform."
                .into()
        }
        (Some("api_key_spend_limit_exceeded"), _) => {
            "API key ini mencapai batas pengeluarannya. Periksa batasnya di OpenAI Platform.".into()
        }
        (Some("billing_hard_limit_reached" | "organization_spend_limit_exceeded" | "organization_usage_limit_exceeded" | "project_spend_limit_exceeded"), _) => {
            "Proyek atau organisasi mencapai batas pemakaian OpenAI API. Periksa Limits di OpenAI Platform.".into()
        }
        (Some("rate_limit_exceeded" | "rate_limit_error" | "slow_down"), _) => {
            "Permintaan terlalu cepat. Tunggu sebentar, lalu coba lagi.".into()
        }
        (Some("invalid_api_key"), _) | (_, Some(StatusCode::UNAUTHORIZED)) => {
            "API key OpenAI ditolak. Periksa kunci di pengaturan.".into()
        }
        (Some("model_not_found"), _) | (_, Some(StatusCode::NOT_FOUND)) => {
            "Model tidak tersedia untuk proyek OpenAI ini. Periksa ID model.".into()
        }
        (Some("server_error" | "server_is_overloaded" | "service_unavailable_error"), _) => {
            "Layanan OpenAI mengalami gangguan sementara. Coba lagi sebentar lagi.".into()
        }
        (_, Some(StatusCode::FORBIDDEN)) => {
            "OpenAI menolak akses. Periksa izin API key dan proyeknya.".into()
        }
        (_, Some(StatusCode::TOO_MANY_REQUESTS)) => {
            "Batas permintaan OpenAI tercapai (HTTP 429). Periksa saldo atau coba lagi sebentar."
                .into()
        }
        (_, Some(status)) if status.is_server_error() => {
            format!("Layanan OpenAI mengalami gangguan (HTTP {}).", status.as_u16())
        }
        (_, Some(status)) => format!("OpenAI menolak permintaan (HTTP {}).", status.as_u16()),
        (Some(code), None)
            if code.len() <= 64
                && code.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'_') =>
        {
            format!("OpenAI gagal membuat jawaban (kode {code}).")
        }
        _ => "OpenAI gagal membuat jawaban. Coba lagi.".into(),
    }
}

async fn checked(
    provider: Provider,
    response: Result<Response, reqwest::Error>,
) -> Result<Response, String> {
    let response = response.map_err(|error| {
        if error.is_timeout() {
            format!("Permintaan ke {} melewati batas waktu.", provider.label())
        } else if provider == Provider::Ollama {
            "Ollama lokal tidak dapat dihubungi. Pastikan Ollama berjalan di PC ini.".into()
        } else {
            format!(
                "{} tidak dapat dihubungi. Periksa koneksi internet dan coba lagi.",
                provider.label()
            )
        }
    })?;
    let status = response.status();
    if status.is_success() {
        return Ok(response);
    }
    let payload: Value = response.json().await.unwrap_or(Value::Null);
    Err(provider_error(provider, &payload, Some(status)))
}

#[tauri::command]
pub async fn stream_chat(
    ai: State<'_, Ai>,
    storage: State<'_, Storage>,
    provider: Provider,
    request_id: String,
    messages: Vec<Message>,
    on_chunk: Channel<Chunk>,
) -> Result<Option<String>, String> {
    if messages.is_empty() || !matches!(messages.last().map(|item| &item.role), Some(Role::User)) {
        return Err("Pesan pengguna diperlukan.".into());
    }
    let model = saved_model(&storage, provider)?;
    let model = provider.validate_model(&model)?;
    let key = if provider.needs_key() {
        provider.api_key()?
    } else {
        String::new()
    };
    let client = if provider == Provider::Ollama {
        &ai.local_client
    } else {
        &ai.client
    };
    let request = chat_request(client, provider, model, &messages, &key)?;

    let token = CancellationToken::new();
    {
        let mut active = ai
            .active
            .lock()
            .map_err(|_| "Status percakapan tidak tersedia.")?;
        if active.is_some() {
            return Err("Tunggu jawaban yang sedang dibuat.".into());
        }
        *active = Some((request_id, token.clone()));
    }
    let result = tokio::select! {
        biased;
        _ = token.cancelled() => Ok(None),
        result = stream(provider, request, on_chunk) => result.map(Some),
    };
    *ai.active
        .lock()
        .map_err(|_| "Status percakapan tidak tersedia.")? = None;
    result
}

async fn stream(
    provider: Provider,
    request: reqwest::RequestBuilder,
    output: Channel<Chunk>,
) -> Result<String, String> {
    let mut events = checked(provider, request.send().await)
        .await?
        .bytes_stream()
        .eventsource();
    let mut answer = String::new();
    while let Some(event) = events.next().await {
        let event = event.map_err(|_| format!("Aliran jawaban {} terputus.", provider.label()))?;
        if event.data == "[DONE]" {
            if provider == Provider::Ollama && !answer.trim().is_empty() {
                return Ok(answer);
            }
            break;
        }
        let data: Value = serde_json::from_str(&event.data).map_err(|_| {
            format!(
                "Format aliran jawaban {} tidak dapat dibaca.",
                provider.label()
            )
        })?;
        let event_name = data["type"].as_str().unwrap_or(&event.event);
        let update = stream_update(provider, event_name, &data, !answer.is_empty())?;
        if !update.text.is_empty() {
            answer.push_str(&update.text);
            output
                .send(Chunk::Delta { text: update.text })
                .map_err(|_| "Jendela chat ditutup.")?;
        }
        if update.done {
            return if answer.trim().is_empty() {
                Err(format!(
                    "{} tidak mengembalikan jawaban teks.",
                    provider.label()
                ))
            } else {
                Ok(answer)
            };
        }
    }
    Err("Aliran jawaban berakhir sebelum selesai.".into())
}

#[tauri::command]
pub fn stop_chat(ai: State<'_, Ai>, request_id: String) {
    if let Ok(active) = ai.active.lock() {
        if let Some((id, token)) = active.as_ref() {
            if id == &request_id {
                token.cancel();
            }
        }
    }
}

#[tauri::command]
pub async fn transcribe_audio(ai: State<'_, Ai>, request: Request<'_>) -> Result<String, String> {
    let InvokeBody::Raw(bytes) = request.body() else {
        return Err("Format rekaman tidak dapat dibaca.".into());
    };
    if bytes.is_empty() || bytes.len() > MAX_AUDIO_BYTES {
        return Err("Rekaman kosong atau melebihi batas 25 MB.".into());
    }
    let (filename, mime) = match request
        .headers()
        .get("x-audio-format")
        .and_then(|value| value.to_str().ok())
    {
        Some("webm") => ("rekaman.webm", "audio/webm"),
        Some("ogg") => ("rekaman.ogg", "audio/ogg"),
        Some("mp4") => ("rekaman.mp4", "audio/mp4"),
        _ => return Err("Format rekaman tidak didukung.".into()),
    };
    let provider = match request
        .headers()
        .get("x-cherryair-provider")
        .and_then(|value| value.to_str().ok())
    {
        Some("openai") => Provider::OpenAi,
        Some("gemini") => Provider::Gemini,
        _ => return Err("Dikte tersedia saat OpenAI atau Gemini dipilih.".into()),
    };
    let upload = match provider {
        Provider::OpenAi => {
            let file = multipart::Part::bytes(bytes.clone())
                .file_name(filename)
                .mime_str(mime)
                .map_err(|_| "Format audio tidak valid.")?;
            let form = multipart::Form::new()
                .text("model", TRANSCRIPTION_MODEL)
                .part("file", file);
            ai.client
                .post(format!("{OPENAI}/audio/transcriptions"))
                .bearer_auth(provider.api_key()?)
                .multipart(form)
        }
        Provider::Gemini => {
            if bytes.len() > MAX_GEMINI_AUDIO_BYTES {
                return Err("Rekaman terlalu besar untuk transkripsi Gemini.".into());
            }
            let audio_mime = if mime == "audio/mp4" {
                "audio/m4a"
            } else {
                mime
            };
            ai.client.post(format!("{GEMINI}/models/{}:generateContent", provider.default_model()))
                .header("x-goog-api-key", gemini_key(&provider.api_key()?)?)
                .json(&json!({
                    "contents": [{ "role": "user", "parts": [
                        { "text": "Transkripsikan ucapan dalam rekaman dalam bahasa aslinya. Tulis hanya transkrip. Jika tidak ada ucapan, kembalikan tepat [TANPA_UCAPAN]." },
                        { "inline_data": { "mime_type": audio_mime, "data": STANDARD.encode(bytes) } }
                    ]}]
                }))
        }
        Provider::Claude | Provider::Ollama => {
            return Err("Dikte tersedia saat OpenAI atau Gemini dipilih.".into());
        }
    };
    let response = checked(provider, upload.send().await).await?;
    let data: Value = response
        .json()
        .await
        .map_err(|_| "Format transkrip tidak dapat dibaca.")?;
    let transcript = if provider == Provider::Gemini {
        gemini_text(&data["candidates"][0])
    } else {
        data["text"].as_str().unwrap_or_default().to_owned()
    };
    let transcript = transcript.trim();
    if transcript.is_empty() || transcript == "[TANPA_UCAPAN]" {
        return Err("Tidak ada ucapan yang terdeteksi dalam rekaman.".into());
    }
    Ok(transcript.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distinguishes_billing_from_rate_limits_over_http_and_streaming() {
        let billing = json!({ "code": "credit_balance_exhausted" });
        let rate = json!({ "code": "rate_limit_exceeded" });
        for status in [None, Some(StatusCode::TOO_MANY_REQUESTS)] {
            assert!(openai_error(&billing, status).contains("Billing"));
            assert!(openai_error(&rate, status).contains("Tunggu sebentar"));
        }
        let spending = json!({ "code": "api_key_spend_limit_exceeded" });
        assert!(openai_error(&spending, None).contains("batas pengeluarannya"));
    }

    #[test]
    fn reads_credit_exhaustion_from_an_error_event() {
        let event = json!({
            "type": "error",
            "error": {
                "type": "insufficient_quota",
                "code": "credit_balance_exhausted"
            }
        });
        assert!(openai_error(&event, None).contains("Saldo kredit OpenAI API habis"));
        assert_eq!(
            openai_error(&json!({ "type": "error", "code": null }), None),
            "OpenAI gagal membuat jawaban. Coba lagi."
        );
    }

    #[test]
    fn never_shows_openai_error_message_with_key_material() {
        let error = json!({ "code": "invalid_api_key", "message": "Incorrect API key: sk-test" });
        let message = openai_error(&error, Some(StatusCode::UNAUTHORIZED));
        assert!(message.contains("API key OpenAI ditolak"));
        assert!(!message.contains("sk-test"));
    }
}
