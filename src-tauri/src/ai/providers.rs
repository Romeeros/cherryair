use super::{openai_error, Message, Role};
use crate::credentials;
use reqwest::{header::HeaderValue, Client, RequestBuilder, StatusCode};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

pub(super) const OPENAI: &str = "https://api.openai.com/v1";
pub(super) const GEMINI: &str = "https://generativelanguage.googleapis.com/v1beta";
const CLAUDE: &str = "https://api.anthropic.com/v1";
const OLLAMA: &str = "http://127.0.0.1:11434/v1";

#[derive(Clone, Copy, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Provider {
    #[default]
    OpenAi,
    Gemini,
    Claude,
    Ollama,
}

impl Provider {
    pub(super) const ALL: [Self; 4] = [Self::OpenAi, Self::Gemini, Self::Claude, Self::Ollama];

    pub(super) fn id(self) -> &'static str {
        match self {
            Self::OpenAi => "openai",
            Self::Gemini => "gemini",
            Self::Claude => "claude",
            Self::Ollama => "ollama",
        }
    }

    pub(super) fn label(self) -> &'static str {
        match self {
            Self::OpenAi => "OpenAI",
            Self::Gemini => "Gemini",
            Self::Claude => "Claude",
            Self::Ollama => "Ollama",
        }
    }

    pub(super) fn model_key(self) -> &'static str {
        match self {
            Self::OpenAi => "chat_model",
            Self::Gemini => "gemini_model",
            Self::Claude => "claude_model",
            Self::Ollama => "ollama_model",
        }
    }

    pub(super) fn default_model(self) -> &'static str {
        match self {
            Self::OpenAi => "gpt-5.4-mini",
            Self::Gemini => "gemini-3.5-flash-lite",
            Self::Claude => "claude-haiku-5-5",
            Self::Ollama => "qwen2.5:1.5b",
        }
    }

    pub(super) fn needs_key(self) -> bool {
        self != Self::Ollama
    }

    pub(super) fn api_key(self) -> Result<String, String> {
        credentials::read(self.label())?
            .ok_or_else(|| format!("Tambahkan API key {} di Pengaturan Chat AI.", self.label()))
    }

    pub(super) fn validate_model(self, value: &str) -> Result<&str, String> {
        let model = value.trim();
        let model = if self == Self::Gemini {
            model.strip_prefix("models/").unwrap_or(model)
        } else {
            model
        };
        let punctuation = if self == Self::Ollama {
            "-._:/"
        } else if self == Self::Gemini {
            "-._"
        } else {
            "-._:"
        };
        if model.is_empty()
            || model.len() > 128
            || !model
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || punctuation.as_bytes().contains(&byte))
        {
            return Err(format!("ID model {} tidak valid.", self.label()));
        }
        if self == Self::Ollama {
            let normalized = model.to_ascii_lowercase();
            if normalized.ends_with(":cloud") || normalized.ends_with("-cloud") {
                return Err("Pilih model Ollama yang diunduh untuk dijalankan di PC ini.".into());
            }
        }
        Ok(model)
    }
}

pub(super) fn gemini_key(key: &str) -> Result<HeaderValue, String> {
    let mut header =
        HeaderValue::from_str(key).map_err(|_| "Format API key Gemini tidak valid.")?;
    header.set_sensitive(true);
    Ok(header)
}

pub(super) fn chat_request(
    client: &Client,
    provider: Provider,
    model: &str,
    messages: &[Message],
    key: &str,
) -> Result<RequestBuilder, String> {
    let request = match provider {
        Provider::OpenAi => client
            .post(format!("{OPENAI}/responses"))
            .bearer_auth(key)
            .json(&json!({ "model": model, "input": messages, "stream": true, "store": false })),
        Provider::Gemini => {
            let contents: Vec<_> = messages.iter().map(|message| {
                let role = match message.role {
                    Role::User => "user",
                    Role::Assistant => "model",
                };
                json!({ "role": role, "parts": [{ "text": message.content }] })
            }).collect();
            client
                .post(format!("{GEMINI}/models/{model}:streamGenerateContent"))
                .query(&[("alt", "sse")])
                .header("x-goog-api-key", gemini_key(key)?)
                .json(&json!({ "contents": contents }))
        }
        Provider::Claude => client
            .post(format!("{CLAUDE}/messages"))
            .bearer_auth(key)
            .header("anthropic-version", "2026-10-21")
            .json(&json!({ "model": model, "messages": messages, "max_tokens": 4096, "stream": true })),
        Provider::Ollama => client
            .post(format!("{OLLAMA}/chat/completions"))
            .json(&json!({ "model": model, "messages": messages, "stream": true })),
    };
    Ok(request)
}

pub(super) fn provider_error(
    provider: Provider,
    payload: &Value,
    status: Option<StatusCode>,
) -> String {
    if provider == Provider::OpenAi {
        return openai_error(payload, status);
    }
    let error = payload
        .get("error")
        .filter(|entry| entry.is_object())
        .unwrap_or(payload);
    let code = error["status"].as_str().or_else(|| error["type"].as_str());
    let invalid_gemini_key = provider == Provider::Gemini
        && error["details"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|detail| detail["reason"] == "API_KEY_INVALID");
    let name = provider.label();
    match (code, status) {
        _ if invalid_gemini_key => "API key Gemini ditolak. Periksa kunci di pengaturan.".into(),
        (
            Some(
                "UNAUTHENTICATED"
                | "PERMISSION_DENIED"
                | "authentication_error"
                | "permission_error",
            ),
            _,
        )
        | (_, Some(StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN)) => {
            format!("Akses {name} ditolak. Periksa API key dan izin proyek.")
        }
        (Some("RESOURCE_EXHAUSTED" | "rate_limit_error"), _)
        | (_, Some(StatusCode::TOO_MANY_REQUESTS)) => format!(
            "Kuota atau batas permintaan {name} tercapai. Cek kuota akun atau coba lagi sebentar."
        ),
        (Some("NOT_FOUND" | "not_found_error"), _) | (_, Some(StatusCode::NOT_FOUND)) => {
            if provider == Provider::Ollama {
                "Model Ollama belum tersedia. Unduh model yang sama dengan ID di pengaturan, lalu coba lagi.".into()
            } else {
                format!("Model {name} tidak tersedia untuk proyek ini. Periksa ID model.")
            }
        }
        (Some("billing_error" | "payment_required"), _)
        | (_, Some(StatusCode::PAYMENT_REQUIRED)) => {
            format!("Akun {name} memerlukan saldo atau pengaturan tagihan yang aktif.")
        }
        (Some("overloaded_error" | "api_error" | "UNAVAILABLE"), _) => {
            format!("Layanan {name} sedang mengalami gangguan. Coba lagi sebentar.")
        }
        (_, Some(status)) if status.is_server_error() => {
            format!("Layanan {name} mengalami gangguan (HTTP {status}).")
        }
        (_, Some(status)) => format!(
            "{name} menolak permintaan (HTTP {}). Periksa model dan pengaturan.",
            status.as_u16()
        ),
        _ => format!("{name} gagal membuat jawaban. Coba lagi."),
    }
}

#[derive(Default)]
pub(super) struct StreamUpdate {
    pub text: String,
    pub done: bool,
}

pub(super) fn gemini_text(candidate: &Value) -> String {
    candidate["content"]["parts"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|part| part["thought"] != true)
        .filter_map(|part| part["text"].as_str())
        .collect()
}

pub(super) fn stream_update(
    provider: Provider,
    event_name: &str,
    data: &Value,
    has_text: bool,
) -> Result<StreamUpdate, String> {
    if event_name == "error" || data.get("error").is_some_and(|error| !error.is_null()) {
        return Err(provider_error(provider, data, None));
    }
    let mut update = StreamUpdate::default();
    match provider {
        Provider::OpenAi => match event_name {
            "response.output_text.delta" | "response.refusal.delta" => {
                update.text = data["delta"].as_str().unwrap_or_default().into();
            }
            "response.completed" => {
                if !has_text {
                    update.text = data["response"]["output"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(|item| item["content"].as_array())
                        .flatten()
                        .filter_map(|part| {
                            part["text"].as_str().or_else(|| part["refusal"].as_str())
                        })
                        .collect::<Vec<_>>()
                        .join("\n");
                }
                update.done = true;
            }
            "response.failed" => {
                return Err(provider_error(provider, &data["response"]["error"], None))
            }
            "response.incomplete" => {
                return Err("OpenAI menghentikan jawaban sebelum selesai.".into())
            }
            _ => {}
        },
        Provider::Gemini => {
            if data["promptFeedback"]["blockReason"]
                .as_str()
                .is_some_and(|reason| reason != "BLOCK_REASON_UNSPECIFIED")
            {
                return Err("Gemini memblokir permintaan ini.".into());
            }
            let candidate = &data["candidates"][0];
            update.text = gemini_text(candidate);
            match candidate["finishReason"].as_str() {
                Some("STOP" | "MAX_TOKENS") => update.done = true,
                Some("FINISH_REASON_UNSPECIFIED") | None => {}
                Some(_) => return Err("Gemini menghentikan jawaban sebelum selesai.".into()),
            }
        }
        Provider::Claude => match event_name {
            "content_block_start" if data["content_block"]["type"] == "text" => {
                update.text = data["content_block"]["text"]
                    .as_str()
                    .unwrap_or_default()
                    .into();
            }
            "content_block_delta" if data["delta"]["type"] == "text_delta" => {
                update.text = data["delta"]["text"].as_str().unwrap_or_default().into();
            }
            "message_stop" => update.done = true,
            _ => {}
        },
        Provider::Ollama => {
            let choice = &data["choices"][0];
            update.text = choice["delta"]["content"]
                .as_str()
                .unwrap_or_default()
                .into();
            update.done = choice["finish_reason"].as_str().is_some();
        }
    }
    Ok(update)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_chat_requests_for_the_selected_provider() {
        let client = Client::new();
        let messages = [Message {
            role: Role::Assistant,
            content: "Sebelumnya".into(),
        }];
        for (provider, host, path) in [
            (Provider::OpenAi, "api.openai.com", "/v1/responses"),
            (
                Provider::Gemini,
                "generativelanguage.googleapis.com",
                "/v1beta/models/gemini-3.5-flash-lite:streamGenerateContent",
            ),
            (Provider::Claude, "api.anthropic.com", "/v1/messages"),
            (Provider::Ollama, "127.0.0.1", "/v1/chat/completions"),
        ] {
            let request = chat_request(
                &client,
                provider,
                provider.default_model(),
                &messages,
                "test-key",
            )
            .unwrap()
            .build()
            .unwrap();
            assert_eq!(request.url().host_str(), Some(host));
            assert_eq!(request.url().path(), path);
            assert!(request
                .url()
                .query()
                .is_none_or(|query| !query.contains("test-key")));
            let body: Value =
                serde_json::from_slice(request.body().unwrap().as_bytes().unwrap()).unwrap();
            if provider == Provider::Gemini {
                assert_eq!(request.url().query(), Some("alt=sse"));
                assert!(request.headers()["x-goog-api-key"].is_sensitive());
                assert_eq!(body["contents"][0]["role"], "model");
                assert_eq!(body["contents"][0]["parts"][0]["text"], "Sebelumnya");
            } else {
                assert_eq!(body["stream"], true);
                let field = if provider == Provider::OpenAi {
                    "input"
                } else {
                    "messages"
                };
                assert_eq!(body[field][0]["role"], "assistant");
                if provider == Provider::Ollama {
                    assert!(!request.headers().contains_key("authorization"));
                }
            }
        }
        assert!(Provider::Gemini
            .validate_model("models/test:generateContent")
            .is_err());
        assert!(Provider::Ollama.validate_model("gemma4:cloud").is_err());
    }

    #[test]
    fn extracts_only_public_text_and_recognizes_each_stream_end() {
        let gemini = json!({"candidates":[{"content":{"parts":[{"thought":true,"text":"internal"}, {"text":"halo"}]}, "finishReason":"STOP"}]});
        let update = stream_update(Provider::Gemini, "", &gemini, false).unwrap();
        assert_eq!(update.text, "halo");
        assert!(update.done);
        let claude = json!({"delta":{"type":"text_delta","text":"halo"}});
        let update =
            stream_update(Provider::Claude, "content_block_delta", &claude, false).unwrap();
        assert_eq!(update.text, "halo");
        assert!(
            stream_update(Provider::Claude, "message_stop", &Value::Null, true)
                .unwrap()
                .done
        );
        let ollama = json!({"choices":[{"delta":{"content":"halo"},"finish_reason":"stop"}]});
        let update = stream_update(Provider::Ollama, "", &ollama, false).unwrap();
        assert_eq!(update.text, "halo");
        assert!(update.done);
        let rejection = json!({"error":{"type":"overloaded_error"}});
        assert!(stream_update(Provider::Claude, "error", &rejection, false).is_err());
    }
}
