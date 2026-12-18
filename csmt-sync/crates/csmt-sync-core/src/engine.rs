use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};
use tracing::{info, warn};
use uuid::Uuid;

use crate::client::{CsmtApiClient, SyncError};

#[derive(Debug, Default, Clone)]
pub struct SyncStats {
    pub uploaded: usize,
    pub downloaded: usize,
    pub skipped_unchanged: usize,
    pub folders_created: usize,
}

pub fn detect_region_code(folder_name: &str) -> Option<String> {
    let upper = folder_name.trim().to_uppercase();
    if upper.starts_with("PROV-") {
        let code: String = upper
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '-')
            .collect();
        if code.len() >= 7 {
            return Some(code);
        }
    }
    None
}

pub fn compute_blake3_hex(path: &Path) -> Result<String, SyncError> {
    let bytes = std::fs::read(path)?;
    Ok(hex::encode(blake3::hash(&bytes).as_bytes()))
}

fn is_ignored_name(name: &str) -> bool {
    name.starts_with('.')
        || name.ends_with(".tmp")
        || name.ends_with(".crdownload")
        || name.ends_with(".part")
        || name.starts_with("~$")
}

pub async fn sync_vault_once(
    client: &CsmtApiClient,
    local_root: &Path,
) -> Result<SyncStats, SyncError> {
    tokio::fs::create_dir_all(local_root).await?;
    let mut stats = SyncStats::default();
    sync_dir_recursive(client, local_root, None, None, &mut stats).await?;
    Ok(stats)
}

fn sync_dir_recursive<'a>(
    client: &'a CsmtApiClient,
    local_dir: &'a Path,
    remote_folder_id: Option<Uuid>,
    inherited_region: Option<String>,
    stats: &'a mut SyncStats,
) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<(), SyncError>> + Send + 'a>> {
    Box::pin(async move {
        let remote_listing = client.list_directory(remote_folder_id).await?;

        let mut remote_folders: HashMap<String, Uuid> = HashMap::new();
        for f in &remote_listing.folders {
            remote_folders.insert(f.name.clone(), f.id);
        }

        let mut remote_files: HashMap<String, (Uuid, String)> = HashMap::new();
        for file in &remote_listing.files {
            remote_files.insert(file.original_name.clone(), (file.id, file.blake3_hash.clone()));
        }

        let mut local_entries = tokio::fs::read_dir(local_dir).await?;
        let mut local_subdirs: Vec<(String, PathBuf)> = Vec::new();

        while let Some(entry) = local_entries.next_entry().await? {
            let file_name = entry.file_name().to_string_lossy().to_string();
            if is_ignored_name(&file_name) {
                continue;
            }

            let path = entry.path();
            let meta = entry.metadata().await?;

            if meta.is_dir() {
                local_subdirs.push((file_name, path));
            } else if meta.is_file() {
                let local_hash = compute_blake3_hex(&path)?;
                match remote_files.get(&file_name) {
                    Some((_, remote_hash)) if remote_hash == &local_hash => {
                        stats.skipped_unchanged += 1;
                    }
                    _ => {
                        info!("Mengunggah ke brankas PQC: {} (wilayah: {:?})", file_name, inherited_region);
                        client
                            .upload_file(&path, remote_folder_id, inherited_region.as_deref())
                            .await?;
                        stats.uploaded += 1;
                    }
                }
            }
        }

        for file in &remote_listing.files {
            if is_ignored_name(&file.original_name) {
                continue;
            }
            let target_local = local_dir.join(&file.original_name);
            if !target_local.exists() {
                info!("Mengunduh dari server CSMT: {}", file.original_name);
                if let Err(e) = client.download_file(file.id, &target_local).await {
                    warn!("Gagal mengunduh {}: {}", file.original_name, e);
                } else {
                    stats.downloaded += 1;
                }
            }
        }

        for (dir_name, sub_path) in local_subdirs {
            let region = detect_region_code(&dir_name).or_else(|| inherited_region.clone());
            let sub_remote_id = if let Some(&existing_id) = remote_folders.get(&dir_name) {
                existing_id
            } else {
                info!("Membuat folder server: {} (wilayah: {:?})", dir_name, region);
                let created = client
                    .create_folder(&dir_name, remote_folder_id, region.as_deref())
                    .await?;
                stats.folders_created += 1;
                created.id
            };

            sync_dir_recursive(client, &sub_path, Some(sub_remote_id), region, stats).await?;
        }

        for rfolder in &remote_listing.folders {
            let sub_local = local_dir.join(&rfolder.name);
            if !sub_local.exists() {
                tokio::fs::create_dir_all(&sub_local).await?;
                let region = rfolder.region_code.clone().or_else(|| inherited_region.clone());
                sync_dir_recursive(client, &sub_local, Some(rfolder.id), region, stats).await?;
            }
        }

        Ok(())
    })
}
