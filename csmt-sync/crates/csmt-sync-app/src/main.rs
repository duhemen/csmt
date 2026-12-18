#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use chrono::Local;
use csmt_sync_core::{
    client::{CsmtApiClient, SyncConfig},
    config::SavedAppConfig,
    engine::sync_vault_once,
    watcher::run_realtime_sync_loop,
};
use serde::Serialize;
use std::{path::PathBuf, process::Command, sync::Arc};
use tauri::{
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Emitter, Manager, State, WindowEvent,
};
use tokio::{sync::Mutex, task::JoinHandle};

#[derive(Default)]
struct SyncController {
    worker: Mutex<Option<JoinHandle<()>>>,
    running: Mutex<bool>,
    logs: Mutex<Vec<String>>,
}

#[derive(Serialize)]
struct StatusPayload {
    running: bool,
    vault_dir: String,
    logs: Vec<String>,
}

async fn append_log(app: &AppHandle, state: &SyncController, msg: impl Into<String>) {
    let line = format!("[{}] {}", Local::now().format("%H:%M:%S"), msg.into());
    {
        let mut logs = state.logs.lock().await;
        logs.push(line.clone());
        if logs.len() > 150 {
            let excess = logs.len() - 150;
            logs.drain(0..excess);
        }
    }
    let _ = app.emit("sync-log", line);
}

#[tauri::command]
fn load_config() -> Result<SavedAppConfig, String> {
    SavedAppConfig::load_or_create().map_err(|e| e.to_string())
}

#[tauri::command]
fn save_config(cfg: SavedAppConfig) -> Result<String, String> {
    cfg.save().map_err(|e| e.to_string())?;
    let path = SavedAppConfig::config_file_path().map_err(|e| e.to_string())?;
    Ok(path.display().to_string())
}

#[tauri::command]
async fn get_status(state: State<'_, Arc<SyncController>>) -> Result<StatusPayload, String> {
    let cfg = SavedAppConfig::load_or_create().map_err(|e| e.to_string())?;
    let running = *state.running.lock().await;
    let logs = state.logs.lock().await.clone();
    Ok(StatusPayload {
        running,
        vault_dir: cfg.local_vault_dir,
        logs,
    })
}

#[tauri::command]
async fn start_sync(
    app: AppHandle,
    state: State<'_, Arc<SyncController>>,
) -> Result<(), String> {
    {
        let running = state.running.lock().await;
        if *running {
            return Ok(());
        }
    }

    let saved = SavedAppConfig::load_or_create().map_err(|e| e.to_string())?;
    if saved.password.trim().is_empty() {
        return Err("Password akun belum diisi. Simpan konfigurasi terlebih dahulu.".into());
    }

    let client_cfg = SyncConfig::from(&saved);
    let vault_path = PathBuf::from(&client_cfg.local_vault_dir);
    tokio::fs::create_dir_all(vault_path.join("PROV-62"))
        .await
        .map_err(|e| e.to_string())?;

    append_log(
        &app,
        &state,
        format!("Menghubungkan ke {} sebagai {}...", client_cfg.server_url, client_cfg.email),
    )
    .await;

    let mut client = CsmtApiClient::new(&client_cfg).map_err(|e| e.to_string())?;
    let session = client
        .login(&client_cfg.email, &client_cfg.password)
        .await
        .map_err(|e| format!("Gagal autentikasi PQC: {}", e))?;

    append_log(
        &app,
        &state,
        format!("✅ Autentikasi ML-DSA-65 berhasil (User ID: {})", session.user_id),
    )
    .await;

    *state.running.lock().await = true;
    let _ = app.emit("sync-state", true);

    let app_clone = app.clone();
    let state_clone = state.inner().clone();
    let interval = saved.sync_interval_secs;

    let handle = tokio::spawn(async move {
        append_log(
            &app_clone,
            &state_clone,
            format!("👁️ Pemantau real-time aktif di {}", vault_path.display()),
        )
        .await;

        if let Err(e) = run_realtime_sync_loop(client, vault_path, interval).await {
            append_log(&app_clone, &state_clone, format!("❌ Loop sync berhenti: {}", e)).await;
        }
        *state_clone.running.lock().await = false;
        let _ = app_clone.emit("sync-state", false);
    });

    *state.worker.lock().await = Some(handle);
    Ok(())
}

#[tauri::command]
async fn stop_sync(app: AppHandle, state: State<'_, Arc<SyncController>>) -> Result<(), String> {
    if let Some(handle) = state.worker.lock().await.take() {
        handle.abort();
    }
    *state.running.lock().await = false;
    let _ = app.emit("sync-state", false);
    append_log(&app, &state, "⏸️ Sinkronisasi latar belakang dijeda.").await;
    Ok(())
}

#[tauri::command]
async fn sync_now(app: AppHandle, state: State<'_, Arc<SyncController>>) -> Result<String, String> {
    let saved = SavedAppConfig::load_or_create().map_err(|e| e.to_string())?;
    if saved.password.trim().is_empty() {
        return Err("Password akun belum diisi.".into());
    }
    let client_cfg = SyncConfig::from(&saved);
    let vault_path = PathBuf::from(&client_cfg.local_vault_dir);

    append_log(&app, &state, "🔄 Menjalankan sinkronisasi manual sekarang...").await;
    let mut client = CsmtApiClient::new(&client_cfg).map_err(|e| e.to_string())?;
    client
        .login(&client_cfg.email, &client_cfg.password)
        .await
        .map_err(|e| e.to_string())?;

    let stats = sync_vault_once(&client, &vault_path)
        .await
        .map_err(|e| e.to_string())?;

    let summary = format!(
        "✅ Sync manual selesai: +{} upload, +{} download, +{} folder, {} identik",
        stats.uploaded, stats.downloaded, stats.folders_created, stats.skipped_unchanged
    );
    append_log(&app, &state, &summary).await;
    Ok(summary)
}

#[tauri::command]
fn open_vault_folder() -> Result<(), String> {
    let cfg = SavedAppConfig::load_or_create().map_err(|e| e.to_string())?;
    let path = PathBuf::from(&cfg.local_vault_dir);
    std::fs::create_dir_all(&path).map_err(|e| e.to_string())?;

    #[cfg(target_os = "windows")]
    Command::new("explorer")
        .arg(&path)
        .spawn()
        .map_err(|e| e.to_string())?;

    #[cfg(target_os = "macos")]
    Command::new("open")
        .arg(&path)
        .spawn()
        .map_err(|e| e.to_string())?;

    #[cfg(target_os = "linux")]
    Command::new("xdg-open")
        .arg(&path)
        .spawn()
        .map_err(|e| e.to_string())?;

    Ok(())
}

fn main() {
    let controller = Arc::new(SyncController::default());

    tauri::Builder::default()
        .manage(controller.clone())
        .setup(|app| {
            let show_i = MenuItem::with_id(app, "show", "Buka Dashboard CSMT Sync", true, None::<&str>)?;
            let vault_i = MenuItem::with_id(app, "vault", "Buka Folder CSMT-Vault", true, None::<&str>)?;
            let quit_i = MenuItem::with_id(app, "quit", "Keluar Sepenuhnya", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&show_i, &vault_i, &quit_i])?;

            let mut tray_builder = TrayIconBuilder::new()
                .menu(&menu)
                .tooltip("CSMT Vault Sync (PQC)")
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "show" => {
                        if let Some(win) = app.get_webview_window("main") {
                            let _ = win.show();
                            let _ = win.set_focus();
                        }
                    }
                    "vault" => {
                        let _ = open_vault_folder();
                    }
                    "quit" => {
                        app.exit(0);
                    }
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        let app = tray.app_handle();
                        if let Some(win) = app.get_webview_window("main") {
                            let _ = win.show();
                            let _ = win.set_focus();
                        }
                    }
                });

            if let Some(icon) = app.default_window_icon().cloned() {
                tray_builder = tray_builder.icon(icon);
            }
            let _tray = tray_builder.build(app)?;

            // Auto-start sync jika password sudah tersimpan
            let app_handle = app.handle().clone();
            let ctrl = app.state::<Arc<SyncController>>().inner().clone();
            tauri::async_runtime::spawn(async move {
                if let Ok(cfg) = SavedAppConfig::load_or_create() {
                    if cfg.auto_start_sync && !cfg.password.trim().is_empty() {
                        let state_ref: State<'_, Arc<SyncController>> = app_handle.state();
                        let _ = start_sync(app_handle.clone(), state_ref).await;
                    } else {
                        append_log(
                            &app_handle,
                            &ctrl,
                            "ℹ️ Siap. Masukkan kredensial akun CSMT dan klik Simpan & Mulai.",
                        )
                        .await;
                    }
                }
            });

            Ok(())
        })
        .on_window_event(|window, event| {
            // Minimalkan ke System Tray saat tombol X diklik
            if let WindowEvent::CloseRequested { api, .. } = event {
                let _ = window.hide();
                api.prevent_close();
            }
        })
        .invoke_handler(tauri::generate_handler![
            load_config,
            save_config,
            get_status,
            start_sync,
            stop_sync,
            sync_now,
            open_vault_folder
        ])
        .run(tauri::generate_context!())
        .expect("Gagal menjalankan aplikasi CSMT Vault Sync");
}
