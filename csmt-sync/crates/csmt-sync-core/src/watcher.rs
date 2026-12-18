use std::{path::PathBuf, time::Duration};
use notify::{Event, RecursiveMode, Watcher};
use tokio::sync::mpsc;
use tracing::{error, info};
use crate::{
client::{CsmtApiClient, SyncError},
engine::sync_vault_once,
};
pub async fn run_realtime_sync_loop(
client: CsmtApiClient,
local_root: PathBuf,
poll_interval_secs: u64,
) -> Result<(), SyncError> {
// Sinkronisasi awal saat agen menyala
let initial = sync_vault_once(&client, &local_root).await?;
info!(
"✅ Sinkronisasi awal selesai | Upload: {}, Download: {}, Folder baru: {}, Lewati (identik): {}",
initial.uploaded, initial.downloaded, initial.folders_created, initial.skipped_unchanged
);
let (tx, mut rx) = mpsc::channel::<()>(32);
let mut watcher = notify::recommended_watcher(move |res: Result<Event, notify::Error>| {
if let Ok(event) = res {
if event.kind.is_create() || event.kind.is_modify() || event.kind.is_remove() {
let _ = tx.try_send(());
}
}
})
.map_err(|e| SyncError::Config(format!("Gagal inisialisasi file watcher: {}", e)))?;
watcher
.watch(&local_root, RecursiveMode::Recursive)
.map_err(|e| SyncError::Config(format!("Gagal memantau direktori lokal: {}", e)))?;
info!("👁️ Memantau perubahan lokal secara real-time di: {}", local_root.display());
let mut periodic_tick = tokio::time::interval(Duration::from_secs(poll_interval_secs));
periodic_tick.tick().await;
loop {
tokio::select! {
Some(_) = rx.recv() => {
// Debounce singkat agar file selesai ditulis oleh OS/aplikasi
tokio::time::sleep(Duration::from_millis(800)).await;
while rx.try_recv().is_ok() {}
match sync_vault_once(&client, &local_root).await {
Ok(s) if s.uploaded > 0 || s.downloaded > 0 || s.folders_created > 0 => {
info!("🔄 Sinkronisasi real-time: +{} upload, +{} download, +{} folder", s.uploaded, s.downloaded, s.folders_created);
}
Err(e) => error!("⚠️ Gagal sinkronisasi real-time: {}", e),
_ => {}
}
}
_ = periodic_tick.tick() => {
if let Err(e) = sync_vault_once(&client, &local_root).await {
error!("⚠️ Gagal sinkronisasi berkala: {}", e);
}
}
}
}
}
