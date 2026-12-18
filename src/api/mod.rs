pub mod ai;
pub mod manage;
pub mod sharing;
pub mod users;

use argon2::{
    password_hash::{phc::PasswordHash, PasswordHasher, PasswordVerifier},
    Argon2,
};
use axum::{
    extract::{Multipart, Path, Query, State},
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
use tower_http::services::ServeDir;
use uuid::Uuid;

use crate::{
    auth::{issue_pqc_token, AuthenticatedUser, ServerAuthKeys, UnlockedUserKeys},
    config::AppConfig,
    crypto::{
        derive_kek_from_password, encrypt_and_sign_pqe, generate_user_pqc_keys,
        unwrap_private_key, verify_and_decrypt_pqe, wrap_private_key, PqeEncryptedPayload,
    },
};

#[derive(Clone)]
pub struct AppState {
    pub db: PgPool,
    pub config: Arc<AppConfig>,
    pub auth_keys: ServerAuthKeys,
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

#[derive(Deserialize)]
pub struct LoginRequest {
    pub email: String,
    pub password: String,
}

#[derive(Serialize)]
pub struct LoginResponse {
    pub user_id: Uuid,
    pub email: String,
    pub access_token: String,
    pub token_type: &'static str,
    pub signature_algorithm: &'static str,
    pub expires_in_seconds: u64,
}

#[derive(Serialize)]
pub struct UploadResponse {
    pub file_id: Uuid,
    pub folder_id: Option<Uuid>,
    pub original_name: String,
    pub size_bytes: i64,
    pub blake3_hash: String,
    pub region_code: Option<String>,
    pub region_name: Option<String>,
    pub message: &'static str,
}

#[derive(Deserialize)]
pub struct CreateFolderRequest {
    pub name: String,
    pub parent_id: Option<Uuid>,
    pub region_code: Option<String>,
    pub region_name: Option<String>,
}

#[derive(Serialize)]
pub struct FolderItem {
    pub id: Uuid,
    pub parent_id: Option<Uuid>,
    pub name: String,
    pub source_integration: String,
    pub region_code: Option<String>,
    pub region_name: Option<String>,
}

#[derive(Serialize)]
pub struct FileItem {
    pub id: Uuid,
    pub folder_id: Option<Uuid>,
    pub original_name: String,
    pub mime_type: String,
    pub size_bytes: i64,
    pub blake3_hash: String,
    pub region_code: Option<String>,
    pub region_name: Option<String>,
}
#[derive(Deserialize)]
pub struct ListDirectoryQuery {
    pub folder_id: Option<Uuid>,
    pub region_code: Option<String>,
}

#[derive(Serialize)]
pub struct ListDirectoryResponse {
    pub current_folder_id: Option<Uuid>,
    pub folders: Vec<FolderItem>,
    pub files: Vec<FileItem>,
}

pub fn create_router(state: AppState) -> Router {
    Router::new()
        .route("/health", get(health_check))
        .route("/api/v1/register", post(register_user))
        .route("/api/v1/login", post(login_user))
        .route("/api/v1/folders", post(create_folder))
        .route("/api/v1/files", get(list_directory))
        .route("/api/v1/files/upload", post(upload_file))
        .route("/api/v1/files/{file_id}/download", get(download_file))
        .merge(manage::manage_routes())
        .merge(ai::ai_routes())
        .merge(users::user_routes())
        .merge(sharing::sharing_routes())
        .fallback_service(ServeDir::new("static"))
        .with_state(state)
}

async fn health_check() -> &'static str {
    "CSMT PQC Cloud Storage Engine: ONLINE"
}

fn pg_param(n: usize) -> String {
    format!("{}{}", char::from(36), n)
}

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

    let kek = derive_kek_from_password(&payload.password, &key_salt)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    let wrapped_kem_dk = wrap_private_key(&pqc_keys.kem_decaps_key, &kek)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    let wrapped_dsa_seed = wrap_private_key(pqc_keys.dsa_sign_seed.as_slice(), &kek)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    let sql_insert_user = format!(
        "INSERT INTO users (email, password_hash, kem_encaps_key, dsa_verify_key, encrypted_kem_decaps_key, encrypted_dsa_sign_seed, key_salt) VALUES ({}, {}, {}, {}, {}, {}, {}) RETURNING id",
        pg_param(1), pg_param(2), pg_param(3), pg_param(4), pg_param(5), pg_param(6), pg_param(7)
    );

    let row = sqlx::query(&sql_insert_user)
        .bind(&payload.email)
        .bind(&password_hash)
        .bind(&pqc_keys.kem_encaps_key)
        .bind(&pqc_keys.dsa_verify_key)
        .bind(&wrapped_kem_dk)
        .bind(&wrapped_dsa_seed)
        .bind(key_salt.as_slice())
        .fetch_one(&state.db)
        .await
        .map_err(|e| (StatusCode::BAD_REQUEST, format!("Gagal registrasi: {}", e)))?;

    Ok(Json(RegisterResponse {
        user_id: row.get("id"),
        email: payload.email,
        pqc_algorithm: "ML-KEM-1024 + ML-DSA-65 + AES-256-GCM (Zero-Knowledge Wrapped)",
        message: "Akun dan identitas Post-Quantum Zero-Knowledge berhasil dibuat",
    }))
}
async fn login_user(
    State(state): State<AppState>,
    Json(payload): Json<LoginRequest>,
) -> Result<Json<LoginResponse>, (StatusCode, String)> {
    let sql_get_user = format!(
        "SELECT id, email, password_hash, encrypted_kem_decaps_key, encrypted_dsa_sign_seed, key_salt FROM users WHERE email = {}",
        pg_param(1)
    );

    let row = sqlx::query(&sql_get_user)
        .bind(&payload.email)
        .fetch_optional(&state.db)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .ok_or((StatusCode::UNAUTHORIZED, "Email atau password salah".into()))?;

    let user_id: Uuid = row.get("id");
    let email: String = row.get("email");
    let stored_hash: String = row.get("password_hash");

    let parsed_hash = PasswordHash::new(&stored_hash)
        .map_err(|_| (StatusCode::INTERNAL_SERVER_ERROR, "Format hash password korup".into()))?;

    Argon2::default()
        .verify_password(payload.password.as_bytes(), &parsed_hash)
        .map_err(|_| (StatusCode::UNAUTHORIZED, "Email atau password salah".into()))?;

    let key_salt: Vec<u8> = row.get("key_salt");
    let wrapped_kem_dk: Vec<u8> = row.get("encrypted_kem_decaps_key");
    let wrapped_dsa_seed: Vec<u8> = row.get("encrypted_dsa_sign_seed");

    let kek = derive_kek_from_password(&payload.password, &key_salt)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    let kem_decaps_key = unwrap_private_key(&wrapped_kem_dk, &kek)
        .map_err(|e| (StatusCode::UNAUTHORIZED, e.to_string()))?;
    let dsa_seed_vec = unwrap_private_key(&wrapped_dsa_seed, &kek)
        .map_err(|e| (StatusCode::UNAUTHORIZED, e.to_string()))?;
    let dsa_sign_seed: [u8; 32] = dsa_seed_vec
        .try_into()
        .map_err(|_| (StatusCode::INTERNAL_SERVER_ERROR, "Panjang seed ML-DSA tidak valid".into()))?;

    let ttl_seconds = 86_400;
    let unlocked = UnlockedUserKeys { kem_decaps_key, dsa_sign_seed, exp: 0 };
    let token = issue_pqc_token(user_id, &email, ttl_seconds, unlocked, &state.auth_keys)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    Ok(Json(LoginResponse {
        user_id, email, access_token: token, token_type: "Bearer",
        signature_algorithm: "ML-DSA-65", expires_in_seconds: ttl_seconds,
    }))
}

async fn create_folder(
    auth_user: AuthenticatedUser,
    State(state): State<AppState>,
    Json(payload): Json<CreateFolderRequest>,
) -> Result<(StatusCode, Json<FolderItem>), (StatusCode, String)> {
    let folder_name = payload.name.trim();
    if folder_name.is_empty() {
        return Err((StatusCode::BAD_REQUEST, "Nama folder tidak boleh kosong".into()));
    }

    let mut reg_code = payload.region_code.filter(|s| !s.trim().is_empty());
    let mut reg_name = payload.region_name.filter(|s| !s.trim().is_empty());

    if let Some(pid) = payload.parent_id {
        let sql_check = format!("SELECT region_code, region_name FROM folders WHERE id = {} AND owner_id = {}", pg_param(1), pg_param(2));
        let prow = sqlx::query(&sql_check).bind(pid).bind(auth_user.user_id).fetch_optional(&state.db).await.map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
            .ok_or((StatusCode::NOT_FOUND, "Folder induk (parent_id) tidak ditemukan".into()))?;
        if reg_code.is_none() { reg_code = prow.get("region_code"); }
        if reg_name.is_none() { reg_name = prow.get("region_name"); }
    }

    let sql_insert = format!(
        "INSERT INTO folders (owner_id, parent_id, name, region_code, region_name) VALUES ({}, {}, {}, {}, {}) RETURNING id, parent_id, name, source_integration, region_code, region_name",
        pg_param(1), pg_param(2), pg_param(3), pg_param(4), pg_param(5)
    );
    let row = sqlx::query(&sql_insert)
        .bind(auth_user.user_id).bind(payload.parent_id).bind(folder_name).bind(&reg_code).bind(&reg_name)
        .fetch_one(&state.db).await.map_err(|e| (StatusCode::BAD_REQUEST, format!("Gagal membuat folder: {}", e)))?;

    Ok((StatusCode::CREATED, Json(FolderItem {
        id: row.get("id"), parent_id: row.get("parent_id"), name: row.get("name"),
        source_integration: row.get("source_integration"), region_code: row.get("region_code"), region_name: row.get("region_name"),
    })))
}
async fn list_directory(
    auth_user: AuthenticatedUser,
    State(state): State<AppState>,
    Query(query): Query<ListDirectoryQuery>,
) -> Result<Json<ListDirectoryResponse>, (StatusCode, String)> {
    if let Some(fid) = query.folder_id {
        let sql_check = format!("SELECT id FROM folders WHERE id = {} AND owner_id = {}", pg_param(1), pg_param(2));
        let exists = sqlx::query(&sql_check).bind(fid).bind(auth_user.user_id).fetch_optional(&state.db).await.map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
        if exists.is_none() { return Err((StatusCode::NOT_FOUND, "Folder tidak ditemukan".into())); }
    }

    let folder_rows = if let Some(fid) = query.folder_id {
        let sql = format!("SELECT id, parent_id, name, source_integration, region_code, region_name FROM folders WHERE owner_id = {} AND parent_id = {} ORDER BY name ASC", pg_param(1), pg_param(2));
        sqlx::query(&sql).bind(auth_user.user_id).bind(fid).fetch_all(&state.db).await
    } else if let Some(ref rcode) = query.region_code {
        let sql = format!("SELECT id, parent_id, name, source_integration, region_code, region_name FROM folders WHERE owner_id = {} AND parent_id IS NULL AND region_code = {} ORDER BY name ASC", pg_param(1), pg_param(2));
        sqlx::query(&sql).bind(auth_user.user_id).bind(rcode.trim()).fetch_all(&state.db).await
    } else {
        let sql = format!("SELECT id, parent_id, name, source_integration, region_code, region_name FROM folders WHERE owner_id = {} AND parent_id IS NULL ORDER BY name ASC", pg_param(1));
        sqlx::query(&sql).bind(auth_user.user_id).fetch_all(&state.db).await
    }.map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    let folders: Vec<FolderItem> = folder_rows.into_iter().map(|r| FolderItem {
        id: r.get("id"), parent_id: r.get("parent_id"), name: r.get("name"),
        source_integration: r.get("source_integration"), region_code: r.get("region_code"), region_name: r.get("region_name"),
    }).collect();

    let file_rows = if let Some(fid) = query.folder_id {
        let sql = format!("SELECT id, folder_id, original_name, mime_type, size_bytes, blake3_hash, region_code, region_name FROM files WHERE owner_id = {} AND folder_id = {} ORDER BY original_name ASC", pg_param(1), pg_param(2));
        sqlx::query(&sql).bind(auth_user.user_id).bind(fid).fetch_all(&state.db).await
    } else if let Some(ref rcode) = query.region_code {
        let sql = format!("SELECT id, folder_id, original_name, mime_type, size_bytes, blake3_hash, region_code, region_name FROM files WHERE owner_id = {} AND region_code = {} ORDER BY original_name ASC", pg_param(1), pg_param(2));
        sqlx::query(&sql).bind(auth_user.user_id).bind(rcode.trim()).fetch_all(&state.db).await
    } else {
        let sql = format!("SELECT id, folder_id, original_name, mime_type, size_bytes, blake3_hash, region_code, region_name FROM files WHERE owner_id = {} AND folder_id IS NULL ORDER BY original_name ASC", pg_param(1));
        sqlx::query(&sql).bind(auth_user.user_id).fetch_all(&state.db).await
    }.map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    let files: Vec<FileItem> = file_rows.into_iter().map(|r| {
        let hash_bytes: Vec<u8> = r.get("blake3_hash");
        FileItem {
            id: r.get("id"), folder_id: r.get("folder_id"), original_name: r.get("original_name"),
            mime_type: r.get("mime_type"), size_bytes: r.get("size_bytes"), blake3_hash: hex::encode(hash_bytes),
            region_code: r.get("region_code"), region_name: r.get("region_name"),
        }
    }).collect();

    Ok(Json(ListDirectoryResponse { current_folder_id: query.folder_id, folders, files }))
}

async fn upload_file(
    auth_user: AuthenticatedUser,
    State(state): State<AppState>,
    mut multipart: Multipart,
) -> Result<Json<UploadResponse>, (StatusCode, String)> {
    let mut target_folder_id: Option<Uuid> = None;
    let mut reg_code: Option<String> = None;
    let mut reg_name: Option<String> = None;
    let mut file_name = String::from("unnamed.bin");
    let mut mime_type = String::from("application/octet-stream");
    let mut file_bytes: Option<Vec<u8>> = None;

    while let Some(field) = multipart.next_field().await.map_err(|e| (StatusCode::BAD_REQUEST, e.to_string()))? {
        let name = field.name().unwrap_or("").to_string();
        if name == "folder_id" {
            let txt = field.text().await.map_err(|e| (StatusCode::BAD_REQUEST, e.to_string()))?;
            if !txt.trim().is_empty() {
                target_folder_id = Some(Uuid::parse_str(txt.trim()).map_err(|_| (StatusCode::BAD_REQUEST, "folder_id tidak valid".into()))?);
            }
        } else if name == "region_code" {
            let txt = field.text().await.map_err(|e| (StatusCode::BAD_REQUEST, e.to_string()))?;
            if !txt.trim().is_empty() { reg_code = Some(txt.trim().to_string()); }
        } else if name == "region_name" {
            let txt = field.text().await.map_err(|e| (StatusCode::BAD_REQUEST, e.to_string()))?;
            if !txt.trim().is_empty() { reg_name = Some(txt.trim().to_string()); }
        } else if name == "file" {
            if let Some(fname) = field.file_name() { file_name = fname.to_string(); }
            if let Some(ct) = field.content_type() { mime_type = ct.to_string(); }
            file_bytes = Some(field.bytes().await.map_err(|e| (StatusCode::BAD_REQUEST, e.to_string()))?.to_vec());
        }
    }

    if let Some(fid) = target_folder_id {
        let sql_check = format!("SELECT region_code, region_name FROM folders WHERE id = {} AND owner_id = {}", pg_param(1), pg_param(2));
        let frow = sqlx::query(&sql_check).bind(fid).bind(auth_user.user_id).fetch_optional(&state.db).await.map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
            .ok_or((StatusCode::NOT_FOUND, "Folder tujuan tidak ditemukan".into()))?;
        if reg_code.is_none() { reg_code = frow.get("region_code"); }
        if reg_name.is_none() { reg_name = frow.get("region_name"); }
    }
    let plaintext = file_bytes.ok_or((StatusCode::BAD_REQUEST, "Field file wajib disertakan".into()))?;
    let original_size = plaintext.len() as i64;
    let hash_bytes = blake3::hash(&plaintext).as_bytes().to_vec();

    let sql_user = format!("SELECT kem_encaps_key, storage_quota_bytes, storage_used_bytes FROM users WHERE id = {}", pg_param(1));
    let user_row = sqlx::query(&sql_user).bind(auth_user.user_id).fetch_optional(&state.db).await.map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?.ok_or((StatusCode::NOT_FOUND, "Pengguna tidak ditemukan".into()))?;
    let kem_ek: Vec<u8> = user_row.get("kem_encaps_key");
    let quota_bytes: i64 = user_row.get("storage_quota_bytes");
    let used_bytes: i64 = user_row.get("storage_used_bytes");
    if used_bytes + original_size > quota_bytes {
        return Err((StatusCode::PAYLOAD_TOO_LARGE, format!("Kuota penyimpanan penuh ({} / {} bytes terpakai)", used_bytes, quota_bytes)));
    }

    let pqe_payload = encrypt_and_sign_pqe(&plaintext, &kem_ek, &auth_user.dsa_sign_seed).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    let storage_id = Uuid::new_v4();
    let mut disk_path = PathBuf::from(&state.config.storage_dir);
    disk_path.push(storage_id.to_string());
    fs::write(&disk_path, &pqe_payload.encrypted_data).await.map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, format!("Gagal menulis ke disk: {}", e)))?;

    let sql_insert = format!(
        "INSERT INTO files (owner_id, folder_id, original_name, mime_type, size_bytes, storage_id, blake3_hash, kem_ciphertext, aes_nonce, pqc_signature, region_code, region_name) VALUES ({}, {}, {}, {}, {}, {}, {}, {}, {}, {}, {}, {}) RETURNING id",
        pg_param(1), pg_param(2), pg_param(3), pg_param(4), pg_param(5), pg_param(6), pg_param(7), pg_param(8), pg_param(9), pg_param(10), pg_param(11), pg_param(12)
    );
    let file_row = sqlx::query(&sql_insert)
        .bind(auth_user.user_id).bind(target_folder_id).bind(&file_name).bind(&mime_type).bind(original_size)
        .bind(storage_id).bind(&hash_bytes).bind(&pqe_payload.kem_ciphertext).bind(pqe_payload.nonce.as_slice())
        .bind(&pqe_payload.signature).bind(&reg_code).bind(&reg_name)
        .fetch_one(&state.db).await.map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    let sql_upd_quota = format!("UPDATE users SET storage_used_bytes = storage_used_bytes + {}, updated_at = NOW() WHERE id = {}", pg_param(1), pg_param(2));
    sqlx::query(&sql_upd_quota).bind(original_size).bind(auth_user.user_id).execute(&state.db).await.map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    Ok(Json(UploadResponse {
        file_id: file_row.get("id"), folder_id: target_folder_id, original_name: file_name,
        size_bytes: original_size, blake3_hash: hex::encode(hash_bytes), region_code: reg_code, region_name: reg_name,
        message: "File berhasil dienkripsi PQE dan disimpan",
    }))
}

async fn download_file(
    auth_user: AuthenticatedUser,
    State(state): State<AppState>,
    Path(file_id): Path<Uuid>,
) -> Result<impl IntoResponse, (StatusCode, String)> {
    let sql_get = format!("SELECT f.original_name, f.mime_type, f.storage_id, f.kem_ciphertext, f.aes_nonce, f.pqc_signature, u.dsa_verify_key FROM files f JOIN users u ON f.owner_id = u.id WHERE f.id = {} AND f.owner_id = {}", pg_param(1), pg_param(2));
    let row = sqlx::query(&sql_get).bind(file_id).bind(auth_user.user_id).fetch_optional(&state.db).await.map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?.ok_or((StatusCode::NOT_FOUND, "File tidak ditemukan atau akses ditolak".into()))?;

    let original_name: String = row.get("original_name");
    let mime_type: String = row.get("mime_type");
    let storage_id: Uuid = row.get("storage_id");
    let kem_ciphertext: Vec<u8> = row.get("kem_ciphertext");
    let aes_nonce_vec: Vec<u8> = row.get("aes_nonce");
    let pqc_signature: Vec<u8> = row.get("pqc_signature");
    let dsa_vk: Vec<u8> = row.get("dsa_verify_key");

    let nonce: [u8; 12] = aes_nonce_vec.try_into().map_err(|_| (StatusCode::INTERNAL_SERVER_ERROR, "Nonce korup".into()))?;
    let mut disk_path = PathBuf::from(&state.config.storage_dir);
    disk_path.push(storage_id.to_string());
    let encrypted_data = fs::read(&disk_path).await.map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, format!("Gagal membaca file dari disk: {}", e)))?;

    let payload = PqeEncryptedPayload { kem_ciphertext, nonce, encrypted_data, signature: pqc_signature };
    let decrypted_bytes = verify_and_decrypt_pqe(&payload, &auth_user.kem_decaps_key, &dsa_vk).map_err(|e| (StatusCode::FORBIDDEN, e.to_string()))?;
    let disposition = format!("attachment; filename=\"{}\"", original_name);

    Ok(([(header::CONTENT_TYPE, mime_type), (header::CONTENT_DISPOSITION, disposition)], decrypted_bytes))
}