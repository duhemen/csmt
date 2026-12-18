use argon2::{
    password_hash::{phc::PasswordHash, PasswordHasher, PasswordVerifier},
    Argon2,
};
use axum::{
    extract::{Path, State},
    http::StatusCode,
    routing::{get, patch, post},
    Json, Router,
};
use rand::RngCore;
use serde::{Deserialize, Serialize};
use sqlx::Row;
use uuid::Uuid;

use crate::{
    api::AppState,
    auth::{revoke_session, AdminUser, AuthenticatedUser},
    crypto::{derive_kek_from_password, wrap_private_key},
};

fn pg_param(n: usize) -> String {
    format!("{}{}", '$', n)
}

#[derive(Serialize)]
pub struct ActionMessageResponse {
    pub message: String,
    pub target_id: Option<Uuid>,
}

#[derive(Serialize)]
pub struct UserProfileResponse {
    pub user_id: Uuid,
    pub email: String,
    pub role: String,
    pub is_active: bool,
    pub storage_quota_bytes: i64,
    pub storage_used_bytes: i64,
    pub created_at: String,
}

#[derive(Deserialize)]
pub struct ChangePasswordRequest {
    pub current_password: String,
    pub new_password: String,
}

#[derive(Deserialize)]
pub struct AdminUpdateUserRequest {
    pub role: Option<String>,
    pub is_active: Option<bool>,
    pub storage_quota_bytes: Option<i64>,
}

pub fn user_routes() -> Router<AppState> {
    Router::new()
        .route("/api/v1/me", get(get_my_profile))
        .route("/api/v1/logout", post(logout_user))
        .route("/api/v1/me/password", patch(change_password))
        .route("/api/v1/admin/users", get(admin_list_users))
        .route("/api/v1/admin/users/{target_user_id}", patch(admin_update_user))
}

async fn get_my_profile(
    auth_user: AuthenticatedUser,
    State(state): State<AppState>,
) -> Result<Json<UserProfileResponse>, (StatusCode, String)> {
    let sql = format!(
        "SELECT id, email, role, is_active, storage_quota_bytes, storage_used_bytes, created_at::text FROM users WHERE id = {}",
        pg_param(1)
    );
    let row = sqlx::query(&sql)
        .bind(auth_user.user_id)
        .fetch_one(&state.db)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    Ok(Json(UserProfileResponse {
        user_id: row.get("id"),
        email: row.get("email"),
        role: row.get("role"),
        is_active: row.get("is_active"),
        storage_quota_bytes: row.get("storage_quota_bytes"),
        storage_used_bytes: row.get("storage_used_bytes"),
        created_at: row.get("created_at"),
    }))
}

async fn logout_user(
    auth_user: AuthenticatedUser,
    State(state): State<AppState>,
) -> Result<Json<ActionMessageResponse>, (StatusCode, String)> {
    revoke_session(auth_user.session_id, &state.auth_keys)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    Ok(Json(ActionMessageResponse {
        message: "Logout berhasil: kunci privat PQC telah dihapus dari RAM Vault".into(),
        target_id: Some(auth_user.session_id),
    }))
}
async fn change_password(
    auth_user: AuthenticatedUser,
    State(state): State<AppState>,
    Json(payload): Json<ChangePasswordRequest>,
) -> Result<Json<ActionMessageResponse>, (StatusCode, String)> {
    if payload.new_password.len() < 8 {
        return Err((StatusCode::BAD_REQUEST, "Password baru minimal 8 karakter".into()));
    }

    let sql_get = format!("SELECT password_hash FROM users WHERE id = {}", pg_param(1));
    let row = sqlx::query(&sql_get)
        .bind(auth_user.user_id)
        .fetch_one(&state.db)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    let stored_hash: String = row.get("password_hash");
    let parsed_hash = PasswordHash::new(&stored_hash)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    Argon2::default()
        .verify_password(payload.current_password.as_bytes(), &parsed_hash)
        .map_err(|_| (StatusCode::UNAUTHORIZED, "Password lama tidak sesuai".into()))?;

    let new_password_hash = Argon2::default()
        .hash_password(payload.new_password.as_bytes())
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .to_string();

    let mut new_key_salt = [0u8; 16];
    rand::rngs::OsRng.fill_bytes(&mut new_key_salt);

    let new_kek = derive_kek_from_password(&payload.new_password, &new_key_salt)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    let rewrapped_kem = wrap_private_key(&auth_user.kem_decaps_key, &new_kek)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    let rewrapped_dsa = wrap_private_key(&auth_user.dsa_sign_seed, &new_kek)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    let sql_update = format!(
        "UPDATE users SET password_hash = {}, encrypted_kem_decaps_key = {}, encrypted_dsa_sign_seed = {}, key_salt = {}, updated_at = NOW() WHERE id = {}",
        pg_param(1), pg_param(2), pg_param(3), pg_param(4), pg_param(5)
    );

    sqlx::query(&sql_update)
        .bind(&new_password_hash)
        .bind(&rewrapped_kem)
        .bind(&rewrapped_dsa)
        .bind(&new_key_salt[..])
        .bind(auth_user.user_id)
        .execute(&state.db)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    Ok(Json(ActionMessageResponse {
        message: "Password berhasil diubah dan kunci privat PQC telah di-rewrap dengan KEK baru".into(),
        target_id: Some(auth_user.user_id),
    }))
}

async fn admin_list_users(
    AdminUser(_admin): AdminUser,
    State(state): State<AppState>,
) -> Result<Json<Vec<UserProfileResponse>>, (StatusCode, String)> {
    let rows = sqlx::query(
        "SELECT id, email, role, is_active, storage_quota_bytes, storage_used_bytes, created_at::text FROM users ORDER BY created_at ASC"
    )
    .fetch_all(&state.db)
    .await
    .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    let users = rows.into_iter().map(|row| UserProfileResponse {
        user_id: row.get("id"),
        email: row.get("email"),
        role: row.get("role"),
        is_active: row.get("is_active"),
        storage_quota_bytes: row.get("storage_quota_bytes"),
        storage_used_bytes: row.get("storage_used_bytes"),
        created_at: row.get("created_at"),
    }).collect();

    Ok(Json(users))
}

async fn admin_update_user(
    AdminUser(admin): AdminUser,
    State(state): State<AppState>,
    Path(target_user_id): Path<Uuid>,
    Json(payload): Json<AdminUpdateUserRequest>,
) -> Result<Json<ActionMessageResponse>, (StatusCode, String)> {
    if let Some(ref role) = payload.role {
        if role != "admin" && role != "user" {
            return Err((StatusCode::BAD_REQUEST, "Role harus 'admin' atau 'user'".into()));
        }
        if target_user_id == admin.user_id && role != "admin" {
            return Err((StatusCode::BAD_REQUEST, "Admin tidak dapat menurunkan role dirinya sendiri".into()));
        }
    }

    if let Some(is_active) = payload.is_active {
        if target_user_id == admin.user_id && !is_active {
            return Err((StatusCode::BAD_REQUEST, "Admin tidak dapat menonaktifkan akunnya sendiri".into()));
        }
    }

    let sql = format!(
        "UPDATE users SET role = COALESCE({}, role), is_active = COALESCE({}, is_active), storage_quota_bytes = COALESCE({}, storage_quota_bytes), updated_at = NOW() WHERE id = {} RETURNING id",
        pg_param(1), pg_param(2), pg_param(3), pg_param(4)
    );

    let updated = sqlx::query(&sql)
        .bind(&payload.role)
        .bind(payload.is_active)
        .bind(payload.storage_quota_bytes)
        .bind(target_user_id)
        .fetch_optional(&state.db)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    if updated.is_none() {
        return Err((StatusCode::NOT_FOUND, "Target pengguna tidak ditemukan".into()));
    }

    Ok(Json(ActionMessageResponse {
        message: "Data RBAC dan kuota pengguna berhasil diperbarui".into(),
        target_id: Some(target_user_id),
    }))
}
