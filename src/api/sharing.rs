use ml_kem::{kem::Decapsulate, EncodedSizeUser};
use axum::{
    extract::{Path, State},
    http::{header, StatusCode},
    response::IntoResponse,
    routing::{delete, get, patch, post},
    Json, Router,
};
use serde::{Deserialize, Serialize};
use sqlx::Row;
use std::path::PathBuf;
use tokio::fs;
use uuid::Uuid;

use crate::{
    api::AppState,
    auth::AuthenticatedUser,
    crypto::{encrypt_and_sign_pqe, verify_and_decrypt_pqe, PqeEncryptedPayload},
};

fn pg_param(n: usize) -> String {
    format!("{}{}", char::from(36), n)
}

#[derive(Deserialize)]
pub struct ShareFileRequest {
    pub target_email: String,
    pub permission: String, // "viewer" atau "editor"
}

#[derive(Deserialize)]
pub struct EditSharedFileRequest {
    pub new_name: String,
}

#[derive(Serialize)]
pub struct SharedFileItem {
    pub share_id: Uuid,
    pub file_id: Uuid,
    pub original_name: String,
    pub mime_type: String,
    pub size_bytes: i64,
    pub owner_email: String,
    pub permission: String,
    pub region_code: Option<String>,
    pub region_name: Option<String>,
    pub shared_at: String,
}

#[derive(Serialize)]
pub struct FileRecipientItem {
    pub share_id: Uuid,
    pub target_user_id: Uuid,
    pub target_email: String,
    pub permission: String,
    pub shared_at: String,
}

#[derive(Serialize)]
pub struct ShareActionResponse {
    pub message: String,
    pub file_id: Uuid,
    pub target_user_id: Option<Uuid>,
    pub permission: Option<String>,
}

pub fn sharing_routes() -> Router<AppState> {
    Router::new()
        .route("/api/v1/files/{file_id}/share", post(share_file))
        .route("/api/v1/files/{file_id}/shares", get(list_file_shares))
        .route("/api/v1/files/{file_id}/share/{target_user_id}", delete(revoke_share))
        .route("/api/v1/shared/with-me", get(list_shared_with_me))
        .route("/api/v1/shared/files/{file_id}/download", get(download_shared_file))
        .route("/api/v1/shared/files/{file_id}", patch(edit_shared_file))
}
async fn share_file(
    auth_user: AuthenticatedUser,
    State(state): State<AppState>,
    Path(file_id): Path<Uuid>,
    Json(payload): Json<ShareFileRequest>,
) -> Result<Json<ShareActionResponse>, (StatusCode, String)> {
    if payload.permission != "viewer" && payload.permission != "editor" {
        return Err((StatusCode::BAD_REQUEST, "Permission harus 'viewer' atau 'editor'".into()));
    }

    let sql_file = format!(
        "SELECT storage_id, kem_ciphertext, aes_nonce, pqc_signature FROM files WHERE id = {} AND owner_id = {}",
        pg_param(1), pg_param(2)
    );
    let f_row = sqlx::query(&sql_file)
        .bind(file_id)
        .bind(auth_user.user_id)
        .fetch_optional(&state.db)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .ok_or((StatusCode::NOT_FOUND, "File tidak ditemukan atau Anda bukan pemiliknya".into()))?;

    let sql_owner = format!("SELECT dsa_verify_key FROM users WHERE id = {}", pg_param(1));
    let o_row = sqlx::query(&sql_owner).bind(auth_user.user_id).fetch_one(&state.db).await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    let owner_vk: Vec<u8> = o_row.get("dsa_verify_key");

    let sql_target = format!("SELECT id, kem_encaps_key, is_active FROM users WHERE email = {}", pg_param(1));
    let t_row = sqlx::query(&sql_target)
        .bind(&payload.target_email)
        .fetch_optional(&state.db)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .ok_or((StatusCode::NOT_FOUND, "Akun penerima tidak ditemukan".into()))?;

    let target_id: Uuid = t_row.get("id");
    let target_active: bool = t_row.get("is_active");
    if target_id == auth_user.user_id {
        return Err((StatusCode::BAD_REQUEST, "Tidak dapat membagikan file ke akun sendiri".into()));
    }
    if !target_active {
        return Err((StatusCode::BAD_REQUEST, "Akun penerima sedang dinonaktifkan".into()));
    }
    let target_ek: Vec<u8> = t_row.get("kem_encaps_key");

    let storage_id: Uuid = f_row.get("storage_id");
    let mut disk_path = PathBuf::from(&state.config.storage_dir);
    disk_path.push(storage_id.to_string());
    let encrypted_data = fs::read(&disk_path).await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, format!("Gagal membaca file disk: {}", e)))?;

    let nonce_vec: Vec<u8> = f_row.get("aes_nonce");
    let nonce_arr: [u8; 12] = nonce_vec.try_into()
        .map_err(|_| (StatusCode::INTERNAL_SERVER_ERROR, "Nonce AES tidak valid".into()))?;

    let orig_payload = PqeEncryptedPayload {
        kem_ciphertext: f_row.get("kem_ciphertext"),
        nonce: nonce_arr,
        encrypted_data,
        signature: f_row.get("pqc_signature"),
    };

    let plaintext = verify_and_decrypt_pqe(&orig_payload, &auth_user.kem_decaps_key, &owner_vk)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    let re_encrypted = encrypt_and_sign_pqe(&plaintext, &target_ek, &auth_user.dsa_sign_seed)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    let sql_upsert = format!(
        "INSERT INTO shared_resources (file_id, owner_id, shared_with_user_id, permission, shared_kem_ciphertext, wrapped_dek, wrapped_dek_nonce) \
         VALUES ({}, {}, {}, {}, {}, {}, {}) \
         ON CONFLICT (file_id, shared_with_user_id) DO UPDATE SET \
         permission = EXCLUDED.permission, shared_kem_ciphertext = EXCLUDED.shared_kem_ciphertext, \
         wrapped_dek = EXCLUDED.wrapped_dek, wrapped_dek_nonce = EXCLUDED.wrapped_dek_nonce",
        pg_param(1), pg_param(2), pg_param(3), pg_param(4), pg_param(5), pg_param(6), pg_param(7)
    );

    sqlx::query(&sql_upsert)
        .bind(file_id).bind(auth_user.user_id).bind(target_id).bind(&payload.permission)
        .bind(&re_encrypted.kem_ciphertext).bind(&re_encrypted.encrypted_data).bind(re_encrypted.nonce.as_slice())
        .execute(&state.db).await.map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    Ok(Json(ShareActionResponse {
        message: "File berhasil dibagikan dengan re-enkapsulasi kunci publik ML-KEM-1024 penerima".into(),
        file_id, target_user_id: Some(target_id), permission: Some(payload.permission),
    }))
}

async fn list_file_shares(
    auth_user: AuthenticatedUser,
    State(state): State<AppState>,
    Path(file_id): Path<Uuid>,
) -> Result<Json<Vec<FileRecipientItem>>, (StatusCode, String)> {
    let sql = format!(
        "SELECT sr.id AS share_id, u.id AS target_user_id, u.email AS target_email, sr.permission, sr.created_at::text AS shared_at \
         FROM shared_resources sr JOIN users u ON sr.shared_with_user_id = u.id \
         WHERE sr.file_id = {} AND sr.owner_id = {} ORDER BY sr.created_at DESC",
        pg_param(1), pg_param(2)
    );
    let rows = sqlx::query(&sql).bind(file_id).bind(auth_user.user_id).fetch_all(&state.db).await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    let list = rows.into_iter().map(|r| FileRecipientItem {
        share_id: r.get("share_id"), target_user_id: r.get("target_user_id"),
        target_email: r.get("target_email"), permission: r.get("permission"), shared_at: r.get("shared_at"),
    }).collect();
    Ok(Json(list))
}
async fn list_shared_with_me(
    auth_user: AuthenticatedUser,
    State(state): State<AppState>,
) -> Result<Json<Vec<SharedFileItem>>, (StatusCode, String)> {
    let sql = format!(
        "SELECT sr.id AS share_id, f.id AS file_id, f.original_name, f.mime_type, f.size_bytes, \
         u.email AS owner_email, sr.permission, f.region_code, f.region_name, sr.created_at::text AS shared_at \
         FROM shared_resources sr \
         JOIN files f ON sr.file_id = f.id \
         JOIN users u ON sr.owner_id = u.id \
         WHERE sr.shared_with_user_id = {} ORDER BY sr.created_at DESC",
        pg_param(1)
    );

    let rows = sqlx::query(&sql)
        .bind(auth_user.user_id)
        .fetch_all(&state.db)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    let items = rows.into_iter().map(|r| SharedFileItem {
        share_id: r.get("share_id"),
        file_id: r.get("file_id"),
        original_name: r.get("original_name"),
        mime_type: r.get("mime_type"),
        size_bytes: r.get("size_bytes"),
        owner_email: r.get("owner_email"),
        permission: r.get("permission"),
        region_code: r.get("region_code"),
        region_name: r.get("region_name"),
        shared_at: r.get("shared_at"),
    }).collect();

    Ok(Json(items))
}

async fn download_shared_file(
    auth_user: AuthenticatedUser,
    State(state): State<AppState>,
    Path(file_id): Path<Uuid>,
) -> Result<impl IntoResponse, (StatusCode, String)> {
    let sql = format!(
        "SELECT f.original_name, f.mime_type, sr.shared_kem_ciphertext, sr.wrapped_dek, sr.wrapped_dek_nonce \
         FROM shared_resources sr \
         JOIN files f ON sr.file_id = f.id \
         WHERE sr.file_id = {} AND sr.shared_with_user_id = {}",
        pg_param(1), pg_param(2)
    );

    let row = sqlx::query(&sql)
        .bind(file_id)
        .bind(auth_user.user_id)
        .fetch_optional(&state.db)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .ok_or((StatusCode::FORBIDDEN, "Anda tidak memiliki akses berbagi untuk file ini".into()))?;

    let nonce_vec: Vec<u8> = row.get("wrapped_dek_nonce");
    let nonce_arr: [u8; 12] = nonce_vec.try_into()
        .map_err(|_| (StatusCode::INTERNAL_SERVER_ERROR, "Nonce dekripsi tidak valid".into()))?;
    let kem_ct: Vec<u8> = row.get("shared_kem_ciphertext");
    let wrapped_dek: Vec<u8> = row.get("wrapped_dek");

    let dk_array = auth_user.kem_decaps_key.as_slice().try_into()
        .map_err(|_| (StatusCode::INTERNAL_SERVER_ERROR, "Kunci privat ML-KEM penerima tidak valid".into()))?;
    let dk = <ml_kem::MlKem1024 as ml_kem::KemCore>::DecapsulationKey::from_bytes(dk_array);
    let ct_array = kem_ct.as_slice().try_into()
        .map_err(|_| (StatusCode::INTERNAL_SERVER_ERROR, "KEM ciphertext tidak valid".into()))?;
    let shared_secret = <ml_kem::MlKem1024 as ml_kem::KemCore>::DecapsulationKey::decapsulate(&dk, ct_array)
        .map_err(|_| (StatusCode::INTERNAL_SERVER_ERROR, "Gagal mendekapsulasi kunci bersama".into()))?;

    let cipher = <aes_gcm::Aes256Gcm as aes_gcm::KeyInit>::new_from_slice(shared_secret.as_slice())
        .map_err(|_| (StatusCode::INTERNAL_SERVER_ERROR, "Kunci AES tidak valid".into()))?;
    let plaintext = <aes_gcm::Aes256Gcm as aes_gcm::aead::Aead>::decrypt(
        &cipher,
        aes_gcm::Nonce::from_slice(&nonce_arr),
        wrapped_dek.as_ref(),
    ).map_err(|_| (StatusCode::INTERNAL_SERVER_ERROR, "Gagal mendekripsi file bersama".into()))?;

    let orig_name: String = row.get("original_name");
    let mime_type: String = row.get("mime_type");
    let disposition = format!("attachment; filename=\"{}\"", orig_name);

    Ok(([(header::CONTENT_TYPE, mime_type), (header::CONTENT_DISPOSITION, disposition)], plaintext))
}

async fn edit_shared_file(
    auth_user: AuthenticatedUser,
    State(state): State<AppState>,
    Path(file_id): Path<Uuid>,
    Json(payload): Json<EditSharedFileRequest>,
) -> Result<Json<ShareActionResponse>, (StatusCode, String)> {
    let trimmed_name = payload.new_name.trim();
    if trimmed_name.is_empty() {
        return Err((StatusCode::BAD_REQUEST, "Nama file baru tidak boleh kosong".into()));
    }

    let sql_perm = format!(
        "SELECT permission FROM shared_resources WHERE file_id = {} AND shared_with_user_id = {}",
        pg_param(1), pg_param(2)
    );
    let row = sqlx::query(&sql_perm)
        .bind(file_id).bind(auth_user.user_id).fetch_optional(&state.db).await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .ok_or((StatusCode::FORBIDDEN, "File bersama tidak ditemukan".into()))?;

    let perm: String = row.get("permission");
    if perm != "editor" {
        return Err((StatusCode::FORBIDDEN, "Akses ditolak: Anda hanya memiliki izin 'viewer' (baca saja)".into()));
    }

    let sql_upd = format!("UPDATE files SET original_name = {}, updated_at = NOW() WHERE id = {}", pg_param(1), pg_param(2));
    sqlx::query(&sql_upd).bind(trimmed_name).bind(file_id).execute(&state.db).await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    Ok(Json(ShareActionResponse {
        message: "Nama file bersama berhasil diperbarui oleh editor".into(),
        file_id, target_user_id: Some(auth_user.user_id), permission: Some(perm),
    }))
}

async fn revoke_share(
    auth_user: AuthenticatedUser,
    State(state): State<AppState>,
    Path((file_id, target_user_id)): Path<(Uuid, Uuid)>,
) -> Result<Json<ShareActionResponse>, (StatusCode, String)> {
    let sql_del = format!(
        "DELETE FROM shared_resources WHERE file_id = {} AND owner_id = {} AND shared_with_user_id = {} RETURNING id",
        pg_param(1), pg_param(2), pg_param(3)
    );
    let res = sqlx::query(&sql_del).bind(file_id).bind(auth_user.user_id).bind(target_user_id)
        .fetch_optional(&state.db).await.map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    if res.is_none() {
        return Err((StatusCode::NOT_FOUND, "Izin berbagi tidak ditemukan atau Anda bukan pemilik file".into()));
    }

    Ok(Json(ShareActionResponse {
        message: "Akses berbagi PQC berhasil dicabut".into(),
        file_id, target_user_id: Some(target_user_id), permission: None,
    }))
}