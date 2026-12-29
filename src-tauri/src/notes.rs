use rusqlite::{params, Connection, OptionalExtension, Row};
use serde::Serialize;
use std::{path::Path, sync::Mutex, time::Duration};
use tauri::State;

pub struct Storage(Mutex<Connection>);

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Note {
    id: i64,
    title: String,
    body: String,
    updated_at: i64,
}

fn note_from_row(row: &Row<'_>) -> rusqlite::Result<Note> {
    Ok(Note {
        id: row.get(0)?,
        title: row.get(1)?,
        body: row.get(2)?,
        updated_at: row.get(3)?,
    })
}

impl Storage {
    pub fn open(directory: &Path) -> Result<Self, Box<dyn std::error::Error>> {
        std::fs::create_dir_all(directory)?;
        let connection = Connection::open(directory.join("cherryair.sqlite3"))?;
        connection.busy_timeout(Duration::from_secs(2))?;
        connection.execute_batch(
            "PRAGMA journal_mode = WAL;
             CREATE TABLE IF NOT EXISTS notes (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                title TEXT NOT NULL,
                body TEXT NOT NULL,
                updated_at INTEGER NOT NULL
             );
             CREATE TABLE IF NOT EXISTS settings (
                key TEXT PRIMARY KEY,
                value TEXT NOT NULL
             );",
        )?;
        Ok(Self(Mutex::new(connection)))
    }

    fn query<T>(
        &self,
        action: impl FnOnce(&Connection) -> rusqlite::Result<T>,
    ) -> Result<T, String> {
        let connection = self
            .0
            .lock()
            .map_err(|_| "Penyimpanan lokal tidak tersedia.")?;
        action(&connection).map_err(|error| match error {
            rusqlite::Error::QueryReturnedNoRows => "Catatan tidak ditemukan.".into(),
            _ => format!("Penyimpanan lokal gagal. {error}"),
        })
    }

    pub fn setting(&self, key: &str) -> Result<Option<String>, String> {
        self.query(|db| {
            db.query_row("SELECT value FROM settings WHERE key = ?1", [key], |row| {
                row.get(0)
            })
            .optional()
        })
    }

    pub fn save_setting(&self, key: &str, value: &str) -> Result<(), String> {
        self.query(|db| {
            db.execute(
                "INSERT INTO settings (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                [key, value],
            )
            .map(|_| ())
        })
    }

    pub fn save_chat_selection(
        &self,
        provider: &str,
        model_key: &str,
        model: &str,
    ) -> Result<(), String> {
        self.query(|db| {
            db.execute(
                "INSERT INTO settings (key, value) VALUES ('chat_provider', ?1), (?2, ?3)
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                [provider, model_key, model],
            )
            .map(|_| ())
        })
    }
}

#[tauri::command]
pub fn list_notes(storage: State<'_, Storage>) -> Result<Vec<Note>, String> {
    storage.query(|db| {
        let mut statement = db.prepare(
            "SELECT id, title, body, updated_at FROM notes ORDER BY updated_at DESC, id DESC",
        )?;
        let rows = statement.query_map([], note_from_row)?;
        rows.collect()
    })
}

#[tauri::command]
pub fn create_note(
    storage: State<'_, Storage>,
    title: String,
    body: String,
) -> Result<Note, String> {
    storage.query(|db| {
        db.query_row(
            "INSERT INTO notes (title, body, updated_at) VALUES (?1, ?2, unixepoch())
         RETURNING id, title, body, updated_at",
            params![title, body],
            note_from_row,
        )
    })
}

#[tauri::command]
pub fn save_note(
    storage: State<'_, Storage>,
    id: i64,
    title: String,
    body: String,
) -> Result<Note, String> {
    storage.query(|db| {
        db.query_row(
            "UPDATE notes SET title = ?2, body = ?3, updated_at = unixepoch() WHERE id = ?1
         RETURNING id, title, body, updated_at",
            params![id, title, body],
            note_from_row,
        )
    })
}

#[tauri::command]
pub fn delete_note(storage: State<'_, Storage>, id: i64) -> Result<(), String> {
    storage.query(|db| {
        db.execute("DELETE FROM notes WHERE id = ?1", [id])
            .map(|_| ())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_settings_persist_between_connections() {
        let directory =
            std::env::temp_dir().join(format!("cherryair-db-test-{}", std::process::id()));
        let storage = Storage::open(&directory).unwrap();
        assert_eq!(storage.setting("chat_model").unwrap(), None);
        storage.save_setting("chat_model", "gpt-5.4-mini").unwrap();
        storage
            .save_chat_selection("gemini", "gemini_model", "gemini-3.5-flash-lite")
            .unwrap();
        storage.save_setting("overlay_mode", "logo").unwrap();
        drop(storage);
        let storage = Storage::open(&directory).unwrap();
        assert_eq!(
            storage.setting("chat_model").unwrap().as_deref(),
            Some("gpt-5.4-mini")
        );
        assert_eq!(
            storage.setting("chat_provider").unwrap().as_deref(),
            Some("gemini")
        );
        assert_eq!(
            storage.setting("gemini_model").unwrap().as_deref(),
            Some("gemini-3.5-flash-lite")
        );
        assert_eq!(
            storage.setting("overlay_mode").unwrap().as_deref(),
            Some("logo")
        );
        drop(storage);
        std::fs::remove_file(directory.join("cherryair.sqlite3")).unwrap();
        std::fs::remove_dir(directory).unwrap();
    }
}
