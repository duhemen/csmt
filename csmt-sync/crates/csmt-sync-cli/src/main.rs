use csmt_sync_core::{
    client::{CsmtApiClient, SyncConfig},
    config::SavedAppConfig,
    watcher::run_realtime_sync_loop,
};
use std::{error::Error, path::PathBuf};
use tracing::info;

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    tracing_subscriber::fmt::init();

    let saved = SavedAppConfig::load_or_create()?;
    if saved.password.trim().is_empty() {
        let cfg_path = SavedAppConfig::config_file_path()?;
        return Err(format!(
            "Password belum diisi! Isi password di {} atau setel $env:CSMT_PASSWORD",
            cfg_path.display()
        )
        .into());
    }
    // Simpan kembali jika disetel lewat env var agar sesi berikutnya otomatis
    let _ = saved.save();

    let client_cfg = SyncConfig::from(&saved);
    info!(
        "Memulai CSMT Sync Agent ke {} sebagai {}",
        client_cfg.server_url, client_cfg.email
    );

    let mut client = CsmtApiClient::new(&client_cfg)?;
    let session = client.login(&client_cfg.email, &client_cfg.password).await?;
    info!(
        "Login PQC (ML-DSA-65) berhasil! User ID: {}",
        session.user_id
    );

    let vault_path = PathBuf::from(&client_cfg.local_vault_dir);
    tokio::fs::create_dir_all(vault_path.join("PROV-62")).await?;

    run_realtime_sync_loop(client, vault_path, saved.sync_interval_secs).await?;
    Ok(())
}
