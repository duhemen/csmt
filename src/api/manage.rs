use axum::{
    extract::{Path, State},
    http::StatusCode,
    routing::{delete, patch},
    Json, Router,
};
use serde::{Deserialize, Deserializer, Serialize};
use sqlx::Row;
use std::path::PathBuf;
use tokio::fs;
use uuid::Uuid;

use crate::{api::AppState, auth::AuthenticatedUser};

fn pg_param(n: usize) -> String {
    format!("{}{}", char::from(36), n)
}

/// Membedakan field JSON yang tidak dikirim (None) vs dikirim eksplisit null (Some(None))
fn deserialize_double_option<'de, T, D>(deserializer: D) -> Result<Option<Option<T>>, D::Error>
where
    T: Deserialize<'de>,
    D: Deserializer<'de>,
{
    Deserialize::deserialize(deserializer).map(Some)
}

#[derive(Serialize)]
pub struct DeleteResponse {
    pub deleted_id: Uuid,
    pub deleted_files_count: usize,
    pub message: &'static str,
}

#[derive(Deserialize)]
pub struct UpdateFileRequest {
    pub original_name: Option<String>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub folder_id: Option<Option<Uuid>>,
}

#[derive(Serialize)]
pub struct UpdateFileResponse {
    pub id: Uuid,
    pub folder_id: Option<Uuid>,
    pub original_name: String,
    pub message: &'static str,
}

#[derive(Deserialize)]
pub struct UpdateFolderRequest {
    pub name: Option<String>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub parent_id: Option<Option<Uuid>>,
}

#[derive(Serialize)]
pub struct UpdateFolderResponse {
    pub id: Uuid,
    pub parent_id: Option<Uuid>,
    pub name: String,
    pub message: &'static str,
}

pub fn manage_routes() -> Router<AppState> {
    Router::new()
        .route("/api/v1/files/{file_id}", delete(delete_file))
        .route("/api/v1/files/{file_id}", patch(update_file))
        .route("/api/v1/folders/{folder_id}", delete(delete_folder))
        .route("/api/v1/folders/{folder_id}", patch(update_folder))
}

/// 1. Hapus File (Database + File Terenkripsi di Disk)
async fn delete_file(
    auth_user: AuthenticatedUser,
    State(state): State<AppState>,
    Path(file_id): Path<Uuid>,
) -> Result<Json<DeleteResponse>, (StatusCode, String)> {
    let sql_del = format!(
        "DELETE FROM files WHERE id = {} AND owner_id = {} RETURNING storage_id, size_bytes",
        pg_param(1),
        pg_param(2)
    );

    let row = sqlx::query(&sql_del)
        .bind(file_id)
        .bind(auth_user.user_id)
        .fetch_optional(&state.db)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .ok_or((StatusCode::NOT_FOUND, "File tidak ditemukan atau akses ditolak".into()))?;

    let storage_id: Uuid = row.get("storage_id");
    let deleted_size: i64 = row.get("size_bytes");
    let mut disk_path = PathBuf::from(&state.config.storage_dir);
    disk_path.push(storage_id.to_string());

    if let Err(e) = fs::remove_file(&disk_path).await {
        if e.kind() != std::io::ErrorKind::NotFound {
            return Err((StatusCode::INTERNAL_SERVER_ERROR, format!("Gagal menghapus file di disk: {}", e)));
        }
    }

    let sql_dec = format!("UPDATE users SET storage_used_bytes = GREATEST(0, storage_used_bytes - {}), updated_at = NOW() WHERE id = {}", pg_param(1), pg_param(2));
    sqlx::query(&sql_dec).bind(deleted_size).bind(auth_user.user_id).execute(&state.db).await.map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    Ok(Json(DeleteResponse {
        deleted_id: file_id,
        deleted_files_count: 1,
        message: "File berhasil dihapus permanen dari database dan disk",
    }))
}

/// 2. Hapus Folder Rekursif (Subfolder + Semua File di Database & Disk)
async fn delete_folder(
    auth_user: AuthenticatedUser,
    State(state): State<AppState>,
    Path(folder_id): Path<Uuid>,
) -> Result<Json<DeleteResponse>, (StatusCode, String)> {
    // Pastikan folder ada dan milik pengguna
    let sql_check = format!("SELECT id FROM folders WHERE id = {} AND owner_id = {}", pg_param(1), pg_param(2));
    let exists = sqlx::query(&sql_check)
        .bind(folder_id)
        .bind(auth_user.user_id)
        .fetch_optional(&state.db)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    if exists.is_none() {
        return Err((StatusCode::NOT_FOUND, "Folder tidak ditemukan atau akses ditolak".into()));
    }

    // Ambil semua storage_id file di folder ini & seluruh turunannya
    let sql_collect = format!(
        "WITH RECURSIVE sub AS (
            SELECT id FROM folders WHERE id = {} AND owner_id = {}
            UNION ALL
            SELECT f.id FROM folders f INNER JOIN sub s ON f.parent_id = s.id
        )
        DELETE FROM files WHERE owner_id = {} AND folder_id IN (SELECT id FROM sub) RETURNING storage_id, size_bytes",
        pg_param(1), pg_param(2), pg_param(2)
    );

    let file_rows = sqlx::query(&sql_collect)
        .bind(folder_id)
        .bind(auth_user.user_id)
        .fetch_all(&state.db)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    let deleted_count = file_rows.len();

    // Hapus folder utama (subfolder otomatis terhapus via ON DELETE CASCADE)
    let sql_del_folder = format!("DELETE FROM folders WHERE id = {} AND owner_id = {}", pg_param(1), pg_param(2));
    sqlx::query(&sql_del_folder)
        .bind(folder_id)
        .bind(auth_user.user_id)
        .execute(&state.db)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    // Bersihkan seluruh file fisik terenkripsi dari disk
    for r in file_rows {
        let storage_id: Uuid = r.get("storage_id");
        let mut disk_path = PathBuf::from(&state.config.storage_dir);
        disk_path.push(storage_id.to_string());
        let _ = fs::remove_file(&disk_path).await;
    }

    Ok(Json(DeleteResponse {
        deleted_id: folder_id,
        deleted_files_count: deleted_count,
        message: "Folder beserta seluruh isi di dalamnya berhasil dihapus permanen",
    }))
}

/// 3. Ubah Nama atau Pindahkan File (PATCH /api/v1/files/{file_id})
async fn update_file(
    auth_user: AuthenticatedUser,
    State(state): State<AppState>,
    Path(file_id): Path<Uuid>,
    Json(payload): Json<UpdateFileRequest>,
) -> Result<Json<UpdateFileResponse>, (StatusCode, String)> {
    let sql_get = format!(
        "SELECT original_name, folder_id FROM files WHERE id = {} AND owner_id = {}",
        pg_param(1), pg_param(2)
    );
    let current = sqlx::query(&sql_get)
        .bind(file_id)
        .bind(auth_user.user_id)
        .fetch_optional(&state.db)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .ok_or((StatusCode::NOT_FOUND, "File tidak ditemukan".into()))?;

    let new_name = match payload.original_name {
        Some(n) => {
            let trimmed = n.trim();
            if trimmed.is_empty() {
                return Err((StatusCode::BAD_REQUEST, "Nama file tidak boleh kosong".into()));
            }
            trimmed.to_string()
        }
        None => current.get("original_name"),
    };

    let new_folder_id: Option<Uuid> = match payload.folder_id {
        Some(target) => {
            if let Some(fid) = target {
                let sql_chk = format!("SELECT id FROM folders WHERE id = {} AND owner_id = {}", pg_param(1), pg_param(2));
                let ok = sqlx::query(&sql_chk)
                    .bind(fid)
                    .bind(auth_user.user_id)
                    .fetch_optional(&state.db)
                    .await
                    .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
                if ok.is_none() {
                    return Err((StatusCode::NOT_FOUND, "Folder tujuan tidak ditemukan".into()));
                }
            }
            target
        }
        None => current.get("folder_id"),
    };

    let sql_upd = format!(
        "UPDATE files SET original_name = {}, folder_id = {} WHERE id = {} AND owner_id = {} RETURNING id, folder_id, original_name",
        pg_param(1), pg_param(2), pg_param(3), pg_param(4)
    );
    let row = sqlx::query(&sql_upd)
        .bind(&new_name)
        .bind(new_folder_id)
        .bind(file_id)
        .bind(auth_user.user_id)
        .fetch_one(&state.db)
        .await
        .map_err(|e| (StatusCode::BAD_REQUEST, format!("Gagal memperbarui file: {}", e)))?;

    Ok(Json(UpdateFileResponse {
        id: row.get("id"),
        folder_id: row.get("folder_id"),
        original_name: row.get("original_name"),
        message: "Metadata file berhasil diperbarui",
    }))
}

/// 4. Ubah Nama atau Pindahkan Folder (PATCH /api/v1/folders/{folder_id})
async fn update_folder(
    auth_user: AuthenticatedUser,
    State(state): State<AppState>,
    Path(folder_id): Path<Uuid>,
    Json(payload): Json<UpdateFolderRequest>,
) -> Result<Json<UpdateFolderResponse>, (StatusCode, String)> {
    let sql_get = format!(
        "SELECT name, parent_id FROM folders WHERE id = {} AND owner_id = {}",
        pg_param(1), pg_param(2)
    );
    let current = sqlx::query(&sql_get)
        .bind(folder_id)
        .bind(auth_user.user_id)
        .fetch_optional(&state.db)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .ok_or((StatusCode::NOT_FOUND, "Folder tidak ditemukan".into()))?;

    let new_name = match payload.name {
        Some(n) => {
            let trimmed = n.trim();
            if trimmed.is_empty() {
                return Err((StatusCode::BAD_REQUEST, "Nama folder tidak boleh kosong".into()));
            }
            trimmed.to_string()
        }
        None => current.get("name"),
    };

    let new_parent_id: Option<Uuid> = match payload.parent_id {
        Some(target) => {
            if let Some(pid) = target {
                if pid == folder_id {
                    return Err((StatusCode::BAD_REQUEST, "Folder tidak boleh dipindahkan ke dirinya sendiri".into()));
                }
                // Cegah siklus: pastikan pid bukan turunan dari folder_id
                let sql_cycle = format!(
                    "WITH RECURSIVE sub AS (
                        SELECT id FROM folders WHERE id = {} AND owner_id = {}
                        UNION ALL
                        SELECT f.id FROM folders f INNER JOIN sub s ON f.parent_id = s.id
                    )
                    SELECT id FROM sub WHERE id = {}",
                    pg_param(1), pg_param(2), pg_param(3)
                );
                let is_descendant = sqlx::query(&sql_cycle)
                    .bind(folder_id)
                    .bind(auth_user.user_id)
                    .bind(pid)
                    .fetch_optional(&state.db)
                    .await
                    .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

                if is_descendant.is_some() {
                    return Err((StatusCode::BAD_REQUEST, "Tidak dapat memindahkan folder ke dalam subfoldernya sendiri".into()));
                }

                // Pastikan folder induk tujuan ada dan milik user ini
                let sql_chk = format!("SELECT id FROM folders WHERE id = {} AND owner_id = {}", pg_param(1), pg_param(2));
                let ok = sqlx::query(&sql_chk)
                    .bind(pid)
                    .bind(auth_user.user_id)
                    .fetch_optional(&state.db)
                    .await
                    .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
                if ok.is_none() {
                    return Err((StatusCode::NOT_FOUND, "Folder induk tujuan tidak ditemukan".into()));
                }
            }
            target
        }
        None => current.get("parent_id"),
    };

    let sql_upd = format!(
        "UPDATE folders SET name = {}, parent_id = {}, updated_at = now() WHERE id = {} AND owner_id = {} RETURNING id, parent_id, name",
        pg_param(1), pg_param(2), pg_param(3), pg_param(4)
    );
    let row = sqlx::query(&sql_upd)
        .bind(&new_name)
        .bind(new_parent_id)
        .bind(folder_id)
        .bind(auth_user.user_id)
        .fetch_one(&state.db)
        .await
        .map_err(|e| (StatusCode::BAD_REQUEST, format!("Gagal memperbarui folder: {}", e)))?;

    Ok(Json(UpdateFolderResponse {
        id: row.get("id"),
        parent_id: row.get("parent_id"),
        name: row.get("name"),
        message: "Folder berhasil diperbarui",
    }))
}


