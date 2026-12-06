#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use piano_reader_core::{dto::ScoreDocument, import_pdf, ImportError, MAX_PDF_BYTES};
use serde::Serialize;
use std::collections::HashMap;
use std::io::Read;
use std::sync::{Mutex, MutexGuard};
use tauri::{AppHandle, Manager, State};
use tauri_plugin_dialog::DialogExt;

#[derive(Default)]
struct Imports {
    latest: u64,
    snapshots: HashMap<String, Vec<u8>>,
}

impl Imports {
    fn begin(&mut self, request: u64) -> bool {
        if request <= self.latest {
            return false;
        }
        self.latest = request;
        true
    }

    fn accept(&mut self, request: u64, bytes: Vec<u8>) -> Option<String> {
        if self.latest != request {
            return None;
        }
        let handle = request.to_string();
        self.snapshots.insert(handle.clone(), bytes);
        Some(handle)
    }
}

#[derive(Default)]
struct Reader(Mutex<Imports>);

impl Reader {
    fn lock(&self) -> Result<MutexGuard<'_, Imports>, ImportError> {
        self.0
            .lock()
            .map_err(|_| ImportError::new("reader-state", "The reader state is unavailable."))
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Opened {
    handle: String,
    document: ScoreDocument,
    cache_hit: bool,
}

#[tauri::command]
async fn open_score(
    app: AppHandle,
    state: State<'_, Reader>,
    request: u64,
) -> Result<Option<Opened>, ImportError> {
    {
        let mut reader = state.lock()?;
        if !reader.begin(request) {
            return Ok(None);
        }
    }
    let selector = app.clone();
    let path = tauri::async_runtime::spawn_blocking(move || {
        selector
            .dialog()
            .file()
            .set_title("Open a sheet music PDF")
            .add_filter("Sheet music PDF", &["pdf"])
            .blocking_pick_file()
    })
    .await
    .map_err(worker_error)?;
    let Some(path) = path else { return Ok(None) };
    if state.lock()?.latest != request {
        return Ok(None);
    }
    let path = path
        .into_path()
        .map_err(|e| ImportError::new("local-file", e.to_string()))?;
    let cache_dir = app
        .path()
        .app_cache_dir()
        .ok()
        .map(|dir| dir.join("scores"));
    let result = tauri::async_runtime::spawn_blocking(move || {
        let file_name = path.file_name().unwrap_or_default().to_string_lossy();
        let input = std::fs::File::open(&path).map_err(|e| {
            ImportError::new("file-read", format!("Could not open {file_name}. {e}"))
        })?;
        let mut bytes = Vec::new();
        input
            .take(MAX_PDF_BYTES + 1)
            .read_to_end(&mut bytes)
            .map_err(|e| {
                ImportError::new("file-read", format!("Could not read {file_name}. {e}"))
            })?;
        let (document, cache_hit) = import_pdf(&bytes, &file_name, cache_dir.as_deref())?;
        Ok::<_, ImportError>((bytes, document, cache_hit))
    })
    .await
    .map_err(worker_error)?;
    let mut reader = state.lock()?;
    if reader.latest != request {
        return Ok(None);
    }
    let (bytes, document, cache_hit) = result?;
    Ok(reader.accept(request, bytes).map(|handle| Opened {
        handle,
        document,
        cache_hit,
    }))
}

fn worker_error(error: impl std::fmt::Display) -> ImportError {
    ImportError::new("worker-failed", error.to_string())
}

#[tauri::command]
fn read_score_pdf(
    state: State<'_, Reader>,
    handle: String,
) -> Result<tauri::ipc::Response, ImportError> {
    let bytes = state
        .lock()?
        .snapshots
        .get(&handle)
        .cloned()
        .ok_or_else(|| ImportError::new("missing-snapshot", "This PDF snapshot was closed."))?;
    Ok(tauri::ipc::Response::new(bytes))
}

#[tauri::command]
fn close_score(state: State<'_, Reader>, handle: String) -> Result<(), ImportError> {
    state.lock()?.snapshots.remove(&handle);
    Ok(())
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(Reader::default())
        .invoke_handler(tauri::generate_handler![
            open_score,
            read_score_pdf,
            close_score
        ])
        .run(tauri::generate_context!())
        .expect("could not start Piano Reader");
}

#[cfg(test)]
mod tests {
    use super::Imports;

    #[test]
    fn a_late_job_cannot_replace_or_retain_a_newer_snapshot() {
        let mut reader = Imports::default();
        assert!(reader.begin(1));
        assert!(reader.begin(2));
        let handle = reader.accept(2, vec![2]).unwrap();
        assert!(!reader.begin(1));
        assert!(reader.accept(1, vec![1]).is_none());
        assert_eq!(reader.snapshots.len(), 1);
        assert_eq!(reader.snapshots[&handle], [2]);
    }
}
