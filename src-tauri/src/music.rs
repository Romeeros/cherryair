mod spotify;

use crate::notes::Storage;
use base64::{engine::general_purpose::STANDARD, Engine as _};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    sync::Mutex,
    time::{SystemTime, UNIX_EPOCH},
};
use tauri::{AppHandle, Manager, State};
use windows::{
    Media::Control::{
        GlobalSystemMediaTransportControlsSession as Session,
        GlobalSystemMediaTransportControlsSessionManager as SessionManager,
        GlobalSystemMediaTransportControlsSessionPlaybackStatus as PlaybackStatus,
    },
    Storage::Streams::DataReader,
    Win32::System::WinRT::{RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED},
};

const WINDOWS_TO_UNIX_EPOCH_MS: i64 = 11_644_473_600_000;
const MAX_COVER_BYTES: u32 = 1024 * 1024;
const MAX_LYRIC_BYTES: usize = 64 * 1024;
const YTMUSIC_API_KEY: &str = "AIzaSyC9XL3ZjWddXya6X74dJoCTL-WEYFDNX30";
const YTMUSIC_ORIGIN: &str = "https://music.youtube.com";

#[derive(Default)]
pub struct Music(Mutex<MusicState>);

#[derive(Default)]
struct MusicState {
    manager: Option<SessionManager>,
    sources: Vec<Source>,
    next_id: u64,
}

#[derive(Clone)]
struct Source {
    id: u64,
    app: &'static str,
    session: Session,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MusicSnapshot {
    current_id: Option<u64>,
    tracks: Vec<Track>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Track {
    id: u64,
    app: &'static str,
    title: String,
    artist: String,
    album: String,
    playing: bool,
    can_previous: bool,
    can_toggle_play: bool,
    can_next: bool,
    position_ms: Option<u64>,
    duration_ms: Option<u64>,
    rate: f64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Action {
    Previous,
    TogglePlay,
    Next,
}

struct Apartment;

impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { RoUninitialize() };
    }
}

fn start_apartment() -> Result<Apartment, String> {
    unsafe { RoInitialize(RO_INIT_MULTITHREADED) }
        .map_err(|_| "Layanan media Windows tidak dapat dibuka.".to_string())?;
    Ok(Apartment)
}

async fn with_music<T: Send + 'static>(
    app: AppHandle,
    action: impl FnOnce(&Music) -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let _apartment = start_apartment()?;
        action(&app.state::<Music>())
    })
    .await
    .map_err(|_| "Layanan media Windows terputus.".to_string())?
}

impl Music {
    fn read(&self) -> Result<MusicSnapshot, String> {
        let (sources, current) = {
            let mut state = self.0.lock().map_err(|_| "Status musik tidak tersedia.")?;
            if state.manager.is_none() {
                state.manager = Some(
                    SessionManager::RequestAsync()
                        .and_then(|operation| operation.join())
                        .map_err(|_| "Windows belum menyediakan sesi media.")?,
                );
            }
            let manager = state.manager.as_ref().expect("manager initialized");
            let sessions = manager
                .GetSessions()
                .map_err(|_| "Daftar sesi media tidak dapat dibaca.")?;
            let current = manager.GetCurrentSession().ok();
            let count = sessions
                .Size()
                .map_err(|_| "Daftar sesi media tidak dapat dibaca.")?;
            let mut sources = Vec::new();
            for index in 0..count {
                let Ok(session) = sessions.GetAt(index) else {
                    continue;
                };
                let Ok(app_id) = session.SourceAppUserModelId() else {
                    continue;
                };
                let Some(app) = source_label(&app_id.to_string_lossy()) else {
                    continue;
                };
                let id = if let Some(previous) =
                    state.sources.iter().find(|entry| entry.session == session)
                {
                    previous.id
                } else {
                    state.next_id += 1;
                    state.next_id
                };
                sources.push(Source { id, app, session });
            }
            state.sources.clone_from(&sources);
            (sources, current)
        };
        let current_id = current.and_then(|session| {
            sources
                .iter()
                .find(|entry| entry.session == session)
                .map(|entry| entry.id)
        });
        let tracks = sources
            .iter()
            .filter_map(|source| source.track().ok())
            .collect();
        Ok(MusicSnapshot { current_id, tracks })
    }

    fn session(&self, id: u64) -> Result<Session, String> {
        self.0
            .lock()
            .map_err(|_| "Status musik tidak tersedia.")?
            .sources
            .iter()
            .find(|entry| entry.id == id)
            .map(|entry| entry.session.clone())
            .ok_or_else(|| "Sesi musik sudah berubah. Pilih sumber yang sedang aktif.".into())
    }

    fn control(&self, id: u64, action: Action) -> Result<(), String> {
        let session = self.session(id)?;
        let operation = match action {
            Action::Previous => session.TrySkipPreviousAsync(),
            Action::Next => session.TrySkipNextAsync(),
            Action::TogglePlay => match session
                .GetPlaybackInfo()
                .and_then(|info| info.PlaybackStatus())
            {
                Ok(PlaybackStatus::Playing) => session.TryPauseAsync(),
                Ok(_) => session.TryPlayAsync(),
                Err(error) => Err(error),
            },
        };
        match operation.and_then(|operation| operation.join()) {
            Ok(true) => Ok(()),
            _ => Err("Pemutar tidak menerima kontrol ini. Cek Spotify di browser.".into()),
        }
    }
}

impl Source {
    fn track(&self) -> windows::core::Result<Track> {
        let properties = self.session.TryGetMediaPropertiesAsync()?.join()?;
        let playback = self.session.GetPlaybackInfo()?;
        let controls = playback.Controls()?;
        let playing = playback.PlaybackStatus()? == PlaybackStatus::Playing;
        let rate = playback
            .PlaybackRate()
            .and_then(|value| value.Value())
            .ok()
            .filter(|rate| rate.is_finite() && *rate > 0.0)
            .unwrap_or(1.0);
        let (position_ms, duration_ms) = self
            .session
            .GetTimelineProperties()
            .ok()
            .and_then(|timeline| {
                let start = timeline.StartTime().ok()?.Duration;
                let end = timeline.EndTime().ok()?.Duration;
                let position = timeline.Position().ok()?.Duration;
                let updated = timeline
                    .LastUpdatedTime()
                    .ok()
                    .map(|time| time.UniversalTime);
                let advance = if playing {
                    updated
                        .filter(|time| *time > 0)
                        .zip(windows_clock_ms())
                        .map_or(0.0, |(updated, now)| {
                            now.saturating_sub(updated / 10_000).max(0) as f64 * rate
                        })
                } else {
                    0.0
                };
                Some(progress(start, end, position, advance as u64))
            })
            .unwrap_or((None, None));
        Ok(Track {
            id: self.id,
            app: self.app,
            title: properties.Title()?.to_string_lossy(),
            artist: properties.Artist()?.to_string_lossy(),
            album: properties
                .AlbumTitle()
                .map(|album| album.to_string_lossy())
                .unwrap_or_default(),
            playing,
            can_previous: controls.IsPreviousEnabled()?,
            can_toggle_play: if playing {
                controls.IsPauseEnabled()?
            } else {
                controls.IsPlayEnabled()?
            },
            can_next: controls.IsNextEnabled()?,
            position_ms,
            duration_ms,
            rate,
        })
    }
}

fn track_cover(session: &Session, title: &str, artist: &str, album: &str) -> Option<String> {
    let properties = session.TryGetMediaPropertiesAsync().ok()?.join().ok()?;
    if properties.Title().ok()?.to_string_lossy() != title
        || properties.Artist().ok()?.to_string_lossy() != artist
        || properties
            .AlbumTitle()
            .map(|value| value.to_string_lossy())
            .unwrap_or_default()
            != album
    {
        return None;
    }
    let stream = properties
        .Thumbnail()
        .ok()?
        .OpenReadAsync()
        .ok()?
        .join()
        .ok()?;
    let size = u32::try_from(stream.Size().ok()?).ok()?;
    if !(1..=MAX_COVER_BYTES).contains(&size) {
        return None;
    }
    let reader = DataReader::CreateDataReader(&stream.GetInputStreamAt(0).ok()?).ok()?;
    if reader.LoadAsync(size).ok()?.join().ok()? != size {
        return None;
    }
    let mut bytes = vec![0; size as usize];
    reader.ReadBytes(&mut bytes).ok()?;
    let mime = match bytes.as_slice() {
        [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, ..] => "image/png",
        [0xff, 0xd8, 0xff, ..] => "image/jpeg",
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => "image/webp",
        [b'B', b'M', ..] => "image/bmp",
        [b'G', b'I', b'F', b'8', b'7' | b'9', b'a', ..] => "image/gif",
        _ => return None,
    };
    Some(format!("data:{mime};base64,{}", STANDARD.encode(bytes)))
}

fn source_label(id: &str) -> Option<&'static str> {
    let id = id.to_ascii_lowercase();
    [
        ("spotify", "Spotify"),
        ("edge", "Microsoft Edge"),
        ("firefox", "Firefox"),
        ("brave", "Brave"),
        ("opera", "Opera"),
        ("vivaldi", "Vivaldi"),
        ("chrome", "Chrome"),
        ("chromium", "Chromium"),
    ]
    .into_iter()
    .find_map(|(name, label)| id.contains(name).then_some(label))
}

fn windows_clock_ms() -> Option<i64> {
    let elapsed = SystemTime::now().duration_since(UNIX_EPOCH).ok()?;
    i64::try_from(elapsed.as_millis())
        .ok()?
        .checked_add(WINDOWS_TO_UNIX_EPOCH_MS)
}

fn progress(start: i64, end: i64, position: i64, advance_ms: u64) -> (Option<u64>, Option<u64>) {
    let duration = (end > start && end != i64::MAX)
        .then(|| (end.saturating_sub(start) / 10_000) as u64)
        .filter(|duration| *duration > 0);
    if position == i64::MAX || (duration.is_none() && position <= start) {
        return (None, duration);
    }
    let position = (position.saturating_sub(start).max(0) / 10_000) as u64;
    let position = position.saturating_add(advance_ms);
    (
        Some(duration.map_or(position, |duration| position.min(duration))),
        duration,
    )
}

#[tauri::command]
pub async fn read_music(app: AppHandle) -> Result<MusicSnapshot, String> {
    with_music(app, Music::read).await
}

#[tauri::command]
pub async fn read_cover(
    app: AppHandle,
    id: u64,
    title: String,
    artist: String,
    album: String,
) -> Result<Option<String>, String> {
    with_music(app, move |music| {
        Ok(track_cover(&music.session(id)?, &title, &artist, &album))
    })
    .await
}

fn lyric_key(title: &str, artist: &str) -> Result<String, String> {
    let title = title.trim();
    let artist = artist.trim();
    if title.is_empty() || title.len() > 2048 || artist.len() > 2048 {
        return Err("Identitas lagu tidak tersedia.".into());
    }
    Ok(format!(
        "music.lyrics:{}",
        serde_json::json!([title, artist])
    ))
}

#[tauri::command]
pub async fn read_lyrics(
    storage: State<'_, Storage>,
    title: String,
    artist: String,
    duration_ms: Option<u64>,
) -> Result<Option<String>, String> {
    let key = lyric_key(&title, &artist)?;
    if let Some(local) = storage.setting(&key)? {
        return Ok(Some(local));
    }
    if let Ok(lyrics) = fetch_lrclib_lyrics(&title, &artist, duration_ms).await {
        return Ok(Some(lyrics));
    }
    match fetch_ytmusic_lyrics(&title, &artist).await {
        Ok(lyrics) => Ok(Some(lyrics)),
        Err(_) => Ok(None),
    }
}

#[tauri::command]
pub fn save_lyrics(
    storage: State<'_, Storage>,
    title: String,
    artist: String,
    text: String,
) -> Result<(), String> {
    if text.trim().is_empty() || text.len() > MAX_LYRIC_BYTES {
        return Err("Isi lirik terlebih dahulu. Panjang maksimum 64 KB.".into());
    }
    storage.save_setting(&lyric_key(&title, &artist)?, &text)
}

async fn fetch_lrclib_lyrics(
    title: &str,
    artist: &str,
    duration_ms: Option<u64>,
) -> Result<String, String> {
    let client = reqwest::Client::builder()
        .user_agent("CherryAir/0.1")
        .build()
        .map_err(|_| "Klien lirik sinkron tidak dapat dibuat.".to_string())?;
    let query = format!("{} {}", title.trim(), artist.trim());
    let response = client
        .get("https://lrclib.net/api/search")
        .query(&[("q", query)])
        .send()
        .await
        .map_err(|_| "Tidak dapat terhubung ke layanan lirik sinkron.".to_string())?;
    if !response.status().is_success() {
        return Err("Layanan lirik sinkron menolak permintaan.".into());
    }
    let results: Value = response
        .json()
        .await
        .map_err(|_| "Respons lirik sinkron tidak dapat dibaca.".to_string())?;
    let items = results
        .as_array()
        .ok_or_else(|| "Lirik sinkron tidak ditemukan.".to_string())?;
    let duration_seconds = duration_ms.map(|duration| duration as f64 / 1000.0);
    let timed = items
        .iter()
        .filter(|item| {
            item.get("syncedLyrics")
                .and_then(Value::as_str)
                .is_some_and(|lyrics| !lyrics.trim().is_empty())
        })
        .min_by_key(|item| {
            duration_seconds
                .and_then(|duration| {
                    item.get("duration")
                        .and_then(Value::as_f64)
                        .map(|candidate| (candidate - duration).abs() as i64)
                })
                .unwrap_or(i64::MAX)
        })
        .ok_or_else(|| "Lirik sinkron tidak ditemukan.".to_string())?;
    timed
        .get("syncedLyrics")
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| "Lirik sinkron tidak ditemukan.".into())
}

async fn fetch_ytmusic_lyrics(title: &str, artist: &str) -> Result<String, String> {
    let client = reqwest::Client::builder()
        .user_agent(
            "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 Chrome/131 Safari/537.36",
        )
        .build()
        .map_err(|_| "Klien YouTube Music tidak dapat dibuat.".to_string())?;
    let context = json!({
        "client": {
            "clientName": "WEB_REMIX",
            "clientVersion": "1.20251210.01.00",
            "hl": "id",
            "gl": "ID"
        }
    });
    let query = format!("{} {}", title.trim(), artist.trim())
        .trim()
        .to_string();
    let search = post_ytmusic(
        &client,
        "search",
        json!({ "context": context.clone(), "query": query, "params": "EgWKAQIIAWoKEAkQBRAKEAMQBA==" }),
    )
    .await?;
    let video_id = find_search_video(&search)
        .ok_or_else(|| "Lagu tidak ditemukan di YouTube Music.".to_string())?;
    let next = post_ytmusic(
        &client,
        "next",
        json!({ "context": context.clone(), "videoId": video_id }),
    )
    .await?;
    let browse_id = find_lyrics_browse_id(&next)
        .ok_or_else(|| "Lirik tidak tersedia di YouTube Music.".to_string())?;
    let lyrics = post_ytmusic(
        &client,
        "browse",
        json!({ "context": context, "browseId": browse_id }),
    )
    .await?;
    extract_lyrics(&lyrics).ok_or_else(|| "Lirik tidak tersedia di YouTube Music.".to_string())
}

async fn post_ytmusic(
    client: &reqwest::Client,
    endpoint: &str,
    body: Value,
) -> Result<Value, String> {
    let response = client
        .post(format!(
            "{YTMUSIC_ORIGIN}/youtubei/v1/{endpoint}?key={YTMUSIC_API_KEY}&prettyPrint=false"
        ))
        .json(&body)
        .send()
        .await
        .map_err(|_| "Tidak dapat terhubung ke YouTube Music.".to_string())?;
    if !response.status().is_success() {
        return Err("YouTube Music menolak permintaan lirik.".into());
    }
    response
        .json()
        .await
        .map_err(|_| "Respons YouTube Music tidak dapat dibaca.".into())
}

fn find_search_video(value: &Value) -> Option<String> {
    fn visit(value: &Value) -> Option<String> {
        match value {
            Value::Object(map) => {
                if let Some(id) = map.get("videoId").and_then(Value::as_str) {
                    return Some(id.to_string());
                }
                for child in map.values() {
                    if let Some(id) = visit(child) {
                        return Some(id);
                    }
                }
            }
            Value::Array(items) => {
                for child in items {
                    if let Some(id) = visit(child) {
                        return Some(id);
                    }
                }
            }
            _ => {}
        }
        None
    }

    visit(value)
}

fn find_lyrics_browse_id(value: &Value) -> Option<String> {
    fn visit(value: &Value) -> Option<String> {
        match value {
            Value::Object(map) => {
                if let Some(browse_id) = map
                    .get("browseEndpoint")
                    .and_then(|endpoint| endpoint.get("browseId"))
                    .and_then(Value::as_str)
                    .filter(|id| id.starts_with("MPLY"))
                {
                    return Some(browse_id.to_string());
                }
                for child in map.values() {
                    if let Some(id) = visit(child) {
                        return Some(id);
                    }
                }
            }
            Value::Array(items) => {
                for child in items {
                    if let Some(id) = visit(child) {
                        return Some(id);
                    }
                }
            }
            _ => {}
        }
        None
    }
    visit(value)
}

fn extract_lyrics(value: &Value) -> Option<String> {
    fn visit(value: &Value) -> Option<String> {
        match value {
            Value::Object(map) => {
                if map.contains_key("musicLyricsRenderer") {
                    return text_from_runs(map.get("musicLyricsRenderer")?);
                }
                if let Some(shelf) = map.get("musicDescriptionShelfRenderer") {
                    if let Some(description) = shelf.get("description") {
                        return text_from_runs(description);
                    }
                }
                for child in map.values() {
                    if let Some(text) = visit(child) {
                        return Some(text);
                    }
                }
            }
            Value::Array(items) => {
                for child in items {
                    if let Some(text) = visit(child) {
                        return Some(text);
                    }
                }
            }
            _ => {}
        }
        None
    }
    visit(value).filter(|text| !text.trim().is_empty())
}

fn text_from_runs(value: &Value) -> Option<String> {
    fn collect(value: &Value, output: &mut String) {
        match value {
            Value::Object(map) => {
                if let Some(text) = map.get("text").and_then(Value::as_str) {
                    output.push_str(text);
                }
                for child in map.values() {
                    collect(child, output);
                }
            }
            Value::Array(items) => {
                for item in items {
                    collect(item, output);
                }
            }
            _ => {}
        }
    }
    let mut text = String::new();
    collect(value, &mut text);
    (!text.is_empty()).then(|| text.replace("\r\n", "\n"))
}

#[tauri::command]
pub async fn control_music(app: AppHandle, id: u64, action: Action) -> Result<(), String> {
    with_music(app, move |music| music.control(id, action)).await
}

#[tauri::command]
pub fn open_spotify_web(query: Option<String>) -> Result<(), String> {
    spotify::open_web(query.as_deref())
}

#[tauri::command]
pub fn open_track_in_spotify(
    music: State<'_, Music>,
    id: u64,
    title: String,
    artist: String,
) -> Result<(), String> {
    let app = music.0.lock().ok().and_then(|state| {
        state
            .sources
            .iter()
            .find(|source| source.id == id)
            .map(|source| source.app)
    });
    if app.is_some_and(|app| spotify::focus_player(app, &title)) {
        return Ok(());
    }
    spotify::open_web(Some(&format!("{title} {artist}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timeline_accounts_for_the_start_and_stops_at_duration() {
        assert_eq!(progress(10_000, 50_000, 20_000, 2), (Some(3), Some(4)));
        assert_eq!(progress(10_000, 50_000, 20_000, 10), (Some(4), Some(4)));
        assert_eq!(progress(0, 0, 0, 0), (None, None));
        assert_eq!(progress(0, 50_000, i64::MAX, 0), (None, Some(5)));
    }

    #[test]
    #[ignore = "requires a Windows desktop with the media service available"]
    fn connects_to_windows_media_sessions() {
        let _apartment = start_apartment().unwrap();
        let music = Music::default();
        let snapshot = music.read().unwrap();
        let available_covers = snapshot
            .tracks
            .iter()
            .filter(|track| {
                let session = music.session(track.id).unwrap();
                track_cover(&session, &track.title, &track.artist, &track.album).is_some()
            })
            .count();
        println!(
            "Windows media tracks: {}, readable covers: {available_covers}",
            snapshot.tracks.len()
        );
    }
}
