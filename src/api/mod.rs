use argon2::{
    password_hash::{phc::PasswordHash, PasswordHasher},
    Argon2,
};
use axum::{
    extract::{Multipart, Path, State},
    http::{header, StatusCode},
    response::IntoResponse,
    routing::{get, post},
    Json, Router,
};
use rand::RngCore;
use serde::{Deserialize, Serialize};
use sqlx::{PgPool, Row};
use std::{path::PathBuf, sync::Arc};
use tokio::fs;
use uuid::Uuid;

use crate::{
    config::AppConfig,
    crypto::{encrypt_and_sign_pqe, generate_user_pqc_keys, verify_and_decrypt_pqe, PqeEncryptedPayload},
};

#[derive(Clone)]
pub struct AppState {
    pub db: PgPool,
    pub config: Arc<AppConfig>,
}

#[derive(Deserialize)]
pub struct RegisterRequest {
    pub email: String,
    pub password: String,
}

#[derive(Serialize)]
pub struct RegisterResponse {
    pub user_id: Uuid,
    pub email: String,
    pub pqc_algorithm: &'static str,
    pub message: &'static str,
}

#[derive(Serialize)]
pub struct UploadResponse {
    pub file_id: Uuid,
    pub original_name: String,
    pub size_bytes: i64,
    pub blake3_hash: String,
    pub message: &'static str,
}

pub fn create_router(state: AppState) -> Router {
    Router::new()
        .route("/health", get(health_check))
        .route("/api/v1/register", post(register_user))
        .route("/api/v1/files/upload", post(upload_file))
        .route("/api/v1/files/{file_id}/download", get(download_file))
        .with_state(state)
}

async fn health_check() -> &'static str {
    "CSMT PQC Cloud Storage Engine: ONLINE"
}

fn pg_param(n: usize) -> String {
    format!("{}{}", char::from(36), n)
}

/// 1. Registrasi Pengguna & Pembangkitan Identitas Kunci PQC (ML-KEM-1024 + ML-DSA-65)
async fn register_user(
    State(state): State<AppState>,
    Json(payload): Json<RegisterRequest>,
) -> Result<Json<RegisterResponse>, (StatusCode, String)> {
    let argon2 = Argon2::default();
    let hash_obj: PasswordHash = argon2
        .hash_password(payload.password.as_bytes())
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    let password_hash = hash_obj.to_string();

    let mut key_salt = [0u8; 16];
    rand::rngs::OsRng.fill_bytes(&mut key_salt);

    let pqc_keys = generate_user_pqc_keys();

    let sql_insert_user = format!(
        "INSERT INTO users (email, password_hash, kem_encaps_key, dsa_verify_key, encrypted_kem_decaps_key, encrypted_dsa_sign_seed, key_salt) VALUES ({}, {}, {}, {}, {}, {}, {}) RETURNING id",
        pg_param(1), pg_param(2), pg_param(3), pg_param(4), pg_param(5), pg_param(6), pg_param(7)
    );

    let row = sqlx::query(&sql_insert_user)
        .bind(&payload.email)
        .bind(&password_hash)
        .bind(&pqc_keys.kem_encaps_key)
        .bind(&pqc_keys.dsa_verify_key)
        .bind(&pqc_keys.kem_decaps_key)
        .bind(pqc_keys.dsa_sign_seed.as_slice())
        .bind(key_salt.as_slice())
        .fetch_one(&state.db)
        .await
        .map_err(|e| (StatusCode::BAD_REQUEST, format!("Gagal registrasi: {}", e)))?;

    let user_id: Uuid = row.get("id");

    Ok(Json(RegisterResponse {
        user_id,
        email: payload.email,
        pqc_algorithm: "ML-KEM-1024 + ML-DSA-65 + AES-256-GCM",
        message: "Akun dan identitas Post-Quantum berhasil dibuat",
    }))
}

/// 2. Unggah File & Enkripsi Otomatis PQE + Tanda Tangan ML-DSA-65
async fn upload_file(
    State(state): State<AppState>,
    mut multipart: Multipart,
) -> Result<Json<UploadResponse>, (StatusCode, String)> {
    let mut owner_id: Option<Uuid> = None;
    let mut file_name = String::from("unnamed.bin");
    let mut mime_type = String::from("application/octet-stream");
    let mut file_bytes: Option<Vec<u8>> = None;

    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|e| (StatusCode::BAD_REQUEST, e.to_string()))?
    {
        let name = field.name().unwrap_or("").to_string();
        if name == "user_id" {
            let txt = field.text().await.map_err(|e| (StatusCode::BAD_REQUEST, e.to_string()))?;
            owner_id = Some(Uuid::parse_str(txt.trim()).map_err(|_| (StatusCode::BAD_REQUEST, "user_id tidak valid".into()))?);
        } else if name == "file" {
            if let Some(fname) = field.file_name() {
                file_name = fname.to_string();
            }
            if let Some(ct) = field.content_type() {
                mime_type = ct.to_string();
            }
            let data = field.bytes().await.map_err(|e| (StatusCode::BAD_REQUEST, e.to_string()))?;
            file_bytes = Some(data.to_vec());
        }
    }

    let user_id = owner_id.ok_or((StatusCode::BAD_REQUEST, "Field user_id wajib disertakan".into()))?;
    let plaintext = file_bytes.ok_or((StatusCode::BAD_REQUEST, "Field file wajib disertakan".into()))?;
    let original_size = plaintext.len() as i64;

    let hash = blake3::hash(&plaintext);
    let hash_bytes = hash.as_bytes().to_vec();

    let sql_get_user = format!(
        "SELECT kem_encaps_key, encrypted_dsa_sign_seed FROM users WHERE id = {}",
        pg_param(1)
    );
    let user_row = sqlx::query(&sql_get_user)
        .bind(user_id)
        .fetch_optional(&state.db)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .ok_or((StatusCode::NOT_FOUND, "Pengguna tidak ditemukan".into()))?;

    let kem_ek: Vec<u8> = user_row.get("kem_encaps_key");
    let dsa_seed_vec: Vec<u8> = user_row.get("encrypted_dsa_sign_seed");
    let dsa_seed: [u8; 32] = dsa_seed_vec
        .try_into()
        .map_err(|_| (StatusCode::INTERNAL_SERVER_ERROR, "Seed ML-DSA rusak".into()))?;

    let pqe_payload = encrypt_and_sign_pqe(&plaintext, &kem_ek, &dsa_seed)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    let storage_id = Uuid::new_v4();
    let mut disk_path = PathBuf::from(&state.config.storage_dir);
    disk_path.push(storage_id.to_string());

    fs::write(&disk_path, &pqe_payload.encrypted_data)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, format!("Gagal menulis ke disk: {}", e)))?;

    let sql_insert_file = format!(
        "INSERT INTO files (owner_id, original_name, mime_type, size_bytes, storage_id, blake3_hash, kem_ciphertext, aes_nonce, pqc_signature) VALUES ({}, {}, {}, {}, {}, {}, {}, {}, {}) RETURNING id",
        pg_param(1), pg_param(2), pg_param(3), pg_param(4), pg_param(5), pg_param(6), pg_param(7), pg_param(8), pg_param(9)
    );

    let file_row = sqlx::query(&sql_insert_file)
        .bind(user_id)
        .bind(&file_name)
        .bind(&mime_type)
        .bind(original_size)
        .bind(storage_id)
        .bind(&hash_bytes)
        .bind(&pqe_payload.kem_ciphertext)
        .bind(pqe_payload.nonce.as_slice())
        .bind(&pqe_payload.signature)
        .fetch_one(&state.db)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    let file_id: Uuid = file_row.get("id");

    Ok(Json(UploadResponse {
        file_id,
        original_name: file_name,
        size_bytes: original_size,
        blake3_hash: hex::encode(hash_bytes),
        message: "File berhasil dienkripsi PQE dan disimpan",
    }))
}

/// 3. Unduh File & Verifikasi Tanda Tangan PQC + Dekripsi Otomatis
async fn download_file(
    State(state): State<AppState>,
    Path(file_id): Path<Uuid>,
) -> Result<impl IntoResponse, (StatusCode, String)> {
    let sql_get_file = format!(
        "SELECT f.original_name, f.mime_type, f.storage_id, f.kem_ciphertext, f.aes_nonce, f.pqc_signature, u.encrypted_kem_decaps_key, u.dsa_verify_key FROM files f JOIN users u ON f.owner_id = u.id WHERE f.id = {}",
        pg_param(1)
    );

    let row = sqlx::query(&sql_get_file)
        .bind(file_id)
        .fetch_optional(&state.db)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .ok_or((StatusCode::NOT_FOUND, "File tidak ditemukan".into()))?;

    let original_name: String = row.get("original_name");
    let mime_type: String = row.get("mime_type");
    let storage_id: Uuid = row.get("storage_id");
    let kem_ciphertext: Vec<u8> = row.get("kem_ciphertext");
    let aes_nonce_vec: Vec<u8> = row.get("aes_nonce");
    let pqc_signature: Vec<u8> = row.get("pqc_signature");
    let kem_dk: Vec<u8> = row.get("encrypted_kem_decaps_key");
    let dsa_vk: Vec<u8> = row.get("dsa_verify_key");

    let nonce: [u8; 12] = aes_nonce_vec
        .try_into()
        .map_err(|_| (StatusCode::INTERNAL_SERVER_ERROR, "Nonce korup".into()))?;

    let mut disk_path = PathBuf::from(&state.config.storage_dir);
    disk_path.push(storage_id.to_string());

    let encrypted_data = fs::read(&disk_path)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, format!("Gagal membaca file dari disk: {}", e)))?;

    let payload = PqeEncryptedPayload {
        kem_ciphertext,
        nonce,
        encrypted_data,
        signature: pqc_signature,
    };

    let decrypted_bytes = verify_and_decrypt_pqe(&payload, &kem_dk, &dsa_vk)
        .map_err(|e| (StatusCode::FORBIDDEN, e.to_string()))?;

    let disposition = format!("attachment; filename=\"{}\"", original_name);

    Ok((
        [
            (header::CONTENT_TYPE, mime_type),
            (header::CONTENT_DISPOSITION, disposition),
        ],
        decrypted_bytes,
    ))
}
