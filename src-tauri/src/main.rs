#![cfg_attr(not(test), windows_subsystem = "windows")]

mod ai;
mod credentials;
mod music;
mod notes;
mod overlay;
mod performance;
mod voice;

use tauri::{Manager, RunEvent};

fn main() {
    let app = tauri::Builder::default()
        .setup(|app| {
            let window = app
                .get_webview_window("main")
                .ok_or("Jendela utama tidak tersedia")?;
            let data_dir = app.path().app_local_data_dir()?;
            #[cfg(debug_assertions)]
            let data_dir =
                std::env::var_os("CHERRYAIR_DATA_DIR").map_or(data_dir, std::path::PathBuf::from);
            app.manage(notes::Storage::open(&data_dir)?);
            app.manage(ai::Ai::new()?);
            app.manage(music::Music::default());
            app.manage(voice::Voice::default());
            app.manage(overlay::Overlay::default());
            app.manage(performance::Monitor::start(window.clone())?);
            overlay::setup(app, &window)?;
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            overlay::get_collapsed_mode,
            overlay::drag_overlay,
            overlay::set_overlay,
            overlay::overlay_ready,
            overlay::finish_lifecycle,
            music::read_music,
            music::read_cover,
            music::control_music,
            music::open_spotify_web,
            music::open_track_in_spotify,
            music::read_lyrics,
            music::save_lyrics,
            performance::read_metrics,
            performance::watch_metrics,
            notes::list_notes,
            notes::create_note,
            notes::save_note,
            notes::delete_note,
            ai::get_ai_settings,
            ai::save_ai_settings,
            ai::remove_api_key,
            ai::stream_chat,
            ai::stop_chat,
            ai::transcribe_audio,
            voice::speak_reply,
            voice::stop_speaking
        ])
        .build(tauri::generate_context!())
        .expect("CherryAir gagal dimulai");

    app.run(|handle, event| {
        if matches!(event, RunEvent::Exit) {
            if let Some(voice) = handle.try_state::<voice::Voice>() {
                voice.stop();
            }
            if let Some(monitor) = handle.try_state::<performance::Monitor>() {
                monitor.stop();
            }
        }
    });
}
