mod encoder;
mod images;

use std::{
    path::PathBuf,
    process::Command,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
};
use tauri::{Emitter, Manager};

#[derive(Default)]
struct App {
    sequence: Mutex<Option<Arc<images::Sequence>>>,
    running: AtomicBool,
    cancelled: AtomicBool,
    last: Mutex<Option<PathBuf>>,
}

#[tauri::command]
async fn choose() -> Option<PathBuf> {
    rfd::AsyncFileDialog::new()
        .pick_folder()
        .await
        .map(|f| f.path().to_owned())
}

#[tauri::command]
async fn save_as(path: PathBuf) -> Option<PathBuf> {
    let mut dialog = rfd::AsyncFileDialog::new().add_filter("QuickTime", &["mov"]);
    if let Some(folder) = path.parent() {
        dialog = dialog.set_directory(folder);
    }
    if let Some(file) = path.file_name() {
        dialog = dialog.set_file_name(file.to_string_lossy());
    }
    dialog.save_file().await.map(|f| f.path().to_owned())
}

#[tauri::command]
async fn inspect(
    folder: PathBuf,
    state: tauri::State<'_, App>,
) -> Result<Arc<images::Sequence>, String> {
    let seq = tauri::async_runtime::spawn_blocking(move || images::scan(&folder))
        .await
        .map_err(|e| e.to_string())??;
    let seq = Arc::new(seq);
    *state.sequence.lock().unwrap() = Some(seq.clone());
    Ok(seq)
}

#[tauri::command]
async fn create(
    app: tauri::AppHandle,
    settings: encoder::Settings,
    dest: PathBuf,
) -> Result<(), String> {
    let state = app.state::<App>();
    let seq = state
        .sequence
        .lock()
        .unwrap()
        .clone()
        .ok_or("フォルダを選択してください")?;
    let ffmpeg = std::env::current_exe()
        .map_err(|e| e.to_string())?
        .with_file_name("ffmpeg");
    if state.running.swap(true, Ordering::SeqCst) {
        return Err("動画を作成中です".into());
    }
    state.cancelled.store(false, Ordering::SeqCst);
    let handle = app.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        let state = handle.state::<App>();
        encoder::encode(&ffmpeg, &seq, &settings, &dest, &state.cancelled, |count| {
            let _ = handle.emit("frames", count);
        })?;
        *state.last.lock().unwrap() = Some(dest);
        Ok(())
    })
    .await;
    state.running.store(false, Ordering::SeqCst);
    result.map_err(|e| e.to_string())?
}

#[tauri::command]
fn cancel(state: tauri::State<App>) {
    state.cancelled.store(true, Ordering::SeqCst);
}

#[tauri::command]
fn show(state: tauri::State<App>, reveal: bool) -> Result<(), String> {
    let path = state
        .last
        .lock()
        .unwrap()
        .clone()
        .ok_or("動画がありません")?;
    let mut open = Command::new("/usr/bin/open");
    if reveal {
        open.arg("-R");
    } else {
        open.args(["-a", "QuickTime Player"]);
    }
    if open
        .arg(path)
        .status()
        .map_err(|e| e.to_string())?
        .success()
    {
        Ok(())
    } else {
        Err("動画を開けません".into())
    }
}

fn main() {
    tauri::Builder::default()
        .manage(App::default())
        .invoke_handler(tauri::generate_handler![
            choose, save_as, inspect, create, cancel, show
        ])
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event
                && window.state::<App>().running.load(Ordering::SeqCst)
            {
                api.prevent_close();
                let _ = window.emit("busy", ());
            }
        })
        .run(tauri::generate_context!())
        .expect("MakeLapse を起動できません");
}
