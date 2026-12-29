use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};
use tauri::State;
use windows::{
    core::PCWSTR,
    Win32::{
        Foundation::{WAIT_OBJECT_0, WAIT_TIMEOUT},
        Media::Speech::{ISpVoice, SpVoice, SPF_ASYNC, SPF_IS_NOT_XML, SPF_PURGEBEFORESPEAK},
        System::{
            Com::{
                CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_ALL, COINIT_MULTITHREADED,
            },
            Threading::WaitForSingleObject,
        },
    },
};

#[derive(Default)]
pub struct Voice(Mutex<Option<Arc<AtomicBool>>>);

impl Voice {
    pub fn stop(&self) {
        if let Ok(active) = self.0.lock() {
            if let Some(cancel) = &*active {
                cancel.store(true, Ordering::Relaxed);
            }
        }
    }
}

#[tauri::command]
pub async fn speak_reply(voice: State<'_, Voice>, text: String) -> Result<(), String> {
    if text.trim().is_empty() {
        return Err("Jawaban belum berisi teks.".into());
    }
    let cancel = Arc::new(AtomicBool::new(false));
    {
        let mut active = voice
            .0
            .lock()
            .map_err(|_| "Suara Windows tidak tersedia.")?;
        if active.is_some() {
            return Err("Tunggu pemutaran sebelumnya berhenti.".into());
        }
        *active = Some(cancel.clone());
    }
    let result = tauri::async_runtime::spawn_blocking(move || speak(&text, &cancel)).await;
    *voice
        .0
        .lock()
        .map_err(|_| "Suara Windows tidak tersedia.")? = None;
    result.map_err(|_| "Pemutaran suara Windows gagal.")?
}

#[tauri::command]
pub fn stop_speaking(voice: State<'_, Voice>) {
    voice.stop();
}

struct ComSession;

impl Drop for ComSession {
    fn drop(&mut self) {
        unsafe { CoUninitialize() };
    }
}

fn speak(text: &str, cancel: &AtomicBool) -> Result<(), String> {
    let text: Vec<u16> = text.replace('\0', " ").encode_utf16().chain([0]).collect();
    // Keep the SAPI object and COM session on the same worker thread.
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED)
            .ok()
            .map_err(|_| "Mesin suara Windows tidak tersedia.")?;
        let _session = ComSession;
        let voice: ISpVoice = CoCreateInstance(&SpVoice, None, CLSCTX_ALL)
            .map_err(|_| "Suara Windows tidak tersedia. Periksa pengaturan suara Windows.")?;
        let flags = (SPF_ASYNC.0 | SPF_IS_NOT_XML.0) as u32;
        voice
            .Speak(PCWSTR(text.as_ptr()), flags, None)
            .map_err(|_| "Windows gagal memutar jawaban.")?;
        let completed = voice.SpeakCompleteEvent();
        loop {
            if cancel.load(Ordering::Relaxed) {
                voice
                    .Speak(PCWSTR::null(), flags | SPF_PURGEBEFORESPEAK.0 as u32, None)
                    .map_err(|_| "Windows gagal menghentikan suara.")?;
                return Ok(());
            }
            match WaitForSingleObject(completed, 70) {
                WAIT_OBJECT_0 => return Ok(()),
                WAIT_TIMEOUT => {}
                _ => return Err("Status suara Windows tidak dapat dibaca.".into()),
            }
        }
    }
}
