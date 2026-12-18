use axum::{
    extract::{Path, State},
    http::StatusCode,
    routing::post,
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
    crypto::{unwrap_private_key, verify_and_decrypt_pqe, wrap_private_key, PqeEncryptedPayload},
};

const EMBEDDING_DIM: usize = 768;

#[derive(Deserialize)]
pub struct IndexFileRequest {
    pub custom_text: Option<String>,
    pub embedding: Option<Vec<f32>>,
}

#[derive(Serialize)]
pub struct IndexFileResponse {
    pub file_id: Uuid,
    pub original_name: String,
    pub chunks_indexed: usize,
    pub vector_dimension: usize,
    pub message: &'static str,
}

#[derive(Deserialize)]
pub struct SemanticSearchRequest {
    pub query: String,
    pub limit: Option<i64>,
    pub query_embedding: Option<Vec<f32>>,
}

#[derive(Serialize)]
pub struct SemanticSearchHit {
    pub file_id: Uuid,
    pub original_name: String,
    pub chunk_index: i32,
    pub similarity_score: f64,
    pub access_source: &'static str,
    pub region_code: Option<String>,
    pub region_name: Option<String>,
    pub decrypted_snippet: String,
}

#[derive(Serialize)]
pub struct SemanticSearchResponse {
    pub query: String,
    pub total_hits: usize,
    pub results: Vec<SemanticSearchHit>,
}

pub fn ai_routes() -> Router<AppState> {
    Router::new()
        .route("/api/v1/files/{file_id}/index", post(index_file_embedding))
        .route("/api/v1/search/semantic", post(semantic_search))
}

fn pg_param(n: usize) -> String {
    format!("{}{}", char::from(36), n)
}

pub fn compute_text_embedding_768(text: &str) -> Vec<f32> {
    let mut vec = vec![0.0f32; EMBEDDING_DIM];
    let normalized = text
        .to_lowercase()
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { ' ' })
        .collect::<String>();

    let tokens: Vec<&str> = normalized.split_whitespace().collect();
    for token in &tokens {
        let h = blake3::hash(token.as_bytes());
        let bytes = h.as_bytes();
        let idx = u16::from_le_bytes([bytes[0], bytes[1]]) as usize % EMBEDDING_DIM;
        let sign = if bytes[2] & 1 == 0 { 1.0 } else { -1.0 };
        vec[idx] += 2.0 * sign;

        let chars: Vec<char> = token.chars().collect();
        if chars.len() >= 3 {
            for win in chars.windows(3) {
                let tri: String = win.iter().collect();
                let th = blake3::hash(tri.as_bytes());
                let tb = th.as_bytes();
                let tidx = u16::from_le_bytes([tb[0], tb[1]]) as usize % EMBEDDING_DIM;
                let tsign = if tb[2] & 1 == 0 { 1.0 } else { -1.0 };
                vec[tidx] += 1.0 * tsign;
            }
        }
    }

    let norm: f32 = vec.iter().map(|x| x * x).sum::<f32>().sqrt();
    if norm > 0.0 {
        for v in &mut vec { *v /= norm; }
    } else {
        vec[0] = 1.0;
    }
    vec
}

fn format_pgvector(v: &[f32]) -> String {
    let inner: Vec<String> = v.iter().map(|x| format!("{:.6}", x)).collect();
    format!("[{}]", inner.join(","))
}

fn chunk_text(text: &str, max_chars: usize) -> Vec<String> {
    let cleaned = text.trim();
    if cleaned.is_empty() { return vec![]; }
    let chars: Vec<char> = cleaned.chars().collect();
    chars.chunks(max_chars).map(|c| c.iter().collect::<String>().trim().to_string()).filter(|s| !s.is_empty()).collect()
}
async fn index_file_embedding(
    auth_user: AuthenticatedUser,
    State(state): State<AppState>,
    Path(file_id): Path<Uuid>,
    payload: Option<Json<IndexFileRequest>>,
) -> Result<Json<IndexFileResponse>, (StatusCode, String)> {
    let req = payload.map(|p| p.0).unwrap_or(IndexFileRequest { custom_text: None, embedding: None });

    let sql_get = format!(
        "SELECT f.original_name, f.storage_id, f.kem_ciphertext, f.aes_nonce, f.pqc_signature, u.dsa_verify_key FROM files f JOIN users u ON f.owner_id = u.id WHERE f.id = {} AND f.owner_id = {}",
        pg_param(1), pg_param(2)
    );
    let row = sqlx::query(&sql_get).bind(file_id).bind(auth_user.user_id).fetch_optional(&state.db).await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .ok_or((StatusCode::NOT_FOUND, "File tidak ditemukan atau akses ditolak".into()))?;

    let original_name: String = row.get("original_name");

    let source_text = if let Some(txt) = req.custom_text {
        txt
    } else {
        let storage_id: Uuid = row.get("storage_id");
        let kem_ciphertext: Vec<u8> = row.get("kem_ciphertext");
        let aes_nonce_vec: Vec<u8> = row.get("aes_nonce");
        let pqc_signature: Vec<u8> = row.get("pqc_signature");
        let dsa_vk: Vec<u8> = row.get("dsa_verify_key");

        let nonce: [u8; 12] = aes_nonce_vec.try_into().map_err(|_| (StatusCode::INTERNAL_SERVER_ERROR, "Nonce korup".into()))?;
        let mut disk_path = PathBuf::from(&state.config.storage_dir);
        disk_path.push(storage_id.to_string());
        let encrypted_data = fs::read(&disk_path).await.map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, format!("Gagal baca file: {}", e)))?;

        let pqe_payload = PqeEncryptedPayload { kem_ciphertext, nonce, encrypted_data, signature: pqc_signature };
        let plaintext = verify_and_decrypt_pqe(&pqe_payload, &auth_user.kem_decaps_key, &dsa_vk)
            .map_err(|e| (StatusCode::FORBIDDEN, e.to_string()))?;
        String::from_utf8_lossy(&plaintext).to_string()
    };

    let chunks = chunk_text(&source_text, 400);
    if chunks.is_empty() {
        return Err((StatusCode::BAD_REQUEST, "Konten teks file kosong untuk diindeks".into()));
    }

    let sql_del = format!("DELETE FROM file_embeddings WHERE file_id = {} AND owner_id = {}", pg_param(1), pg_param(2));
    sqlx::query(&sql_del).bind(file_id).bind(auth_user.user_id).execute(&state.db).await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    for (idx, chunk) in chunks.iter().enumerate() {
        let emb = match (&req.embedding, idx) {
            (Some(custom_vec), 0) if custom_vec.len() == EMBEDDING_DIM => custom_vec.clone(),
            _ => compute_text_embedding_768(chunk),
        };
        let vec_literal = format_pgvector(&emb);
        let enc_chunk = wrap_private_key(chunk.as_bytes(), &auth_user.dsa_sign_seed)
            .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

        let sql_ins = format!(
            "INSERT INTO file_embeddings (file_id, owner_id, chunk_index, encrypted_chunk_text, embedding) VALUES ({}, {}, {}, {}, {}::vector)",
            pg_param(1), pg_param(2), pg_param(3), pg_param(4), pg_param(5)
        );
        sqlx::query(&sql_ins).bind(file_id).bind(auth_user.user_id).bind(idx as i32).bind(&enc_chunk).bind(&vec_literal)
            .execute(&state.db).await.map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, format!("Gagal simpan embedding: {}", e)))?;
    }

    Ok(Json(IndexFileResponse {
        file_id, original_name, chunks_indexed: chunks.len(), vector_dimension: EMBEDDING_DIM,
        message: "Dokumen berhasil dienkripsi & diindeks ke pgvector (768-dimensi)",
    }))
}

async fn semantic_search(
    auth_user: AuthenticatedUser,
    State(state): State<AppState>,
    Json(req): Json<SemanticSearchRequest>,
) -> Result<Json<SemanticSearchResponse>, (StatusCode, String)> {
    let query_text = req.query.trim();
    if query_text.is_empty() {
        return Err((StatusCode::BAD_REQUEST, "Query pencarian tidak boleh kosong".into()));
    }

    let q_emb = match req.query_embedding {
        Some(v) if v.len() == EMBEDDING_DIM => v,
        _ => compute_text_embedding_768(query_text),
    };
    let vec_literal = format_pgvector(&q_emb);
    let top_k = req.limit.unwrap_or(5).clamp(1, 25);

    let sql_search = format!(
        "SELECT e.file_id, e.owner_id, f.original_name, f.region_code, f.region_name, e.chunk_index, e.encrypted_chunk_text, \
         (1.0 - (e.embedding <=> {}::vector))::float8 AS similarity \
         FROM file_embeddings e JOIN files f ON e.file_id = f.id \
         WHERE (f.owner_id = {} OR EXISTS (SELECT 1 FROM shared_resources sr WHERE sr.file_id = f.id AND sr.shared_with_user_id = {})) \
         ORDER BY e.embedding <=> {}::vector ASC LIMIT {}",
        pg_param(1), pg_param(2), pg_param(2), pg_param(1), pg_param(3)
    );

    let rows = sqlx::query(&sql_search).bind(&vec_literal).bind(auth_user.user_id).bind(top_k)
        .fetch_all(&state.db).await.map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, format!("Gagal query pgvector: {}", e)))?;

    let mut results = Vec::with_capacity(rows.len());
    for r in rows {
        let row_owner_id: Uuid = r.get("owner_id");
        let (access_source, snippet) = if row_owner_id == auth_user.user_id {
            let enc_chunk: Vec<u8> = r.get("encrypted_chunk_text");
            let plain_bytes = unwrap_private_key(&enc_chunk, &auth_user.dsa_sign_seed)
                .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
            ("owner", String::from_utf8_lossy(&plain_bytes).to_string())
        } else {
            ("shared", "[Dokumen Terenkripsi dari Pusat — Klik untuk Unduh & Dekripsi Zero-Knowledge]".to_string())
        };

        results.push(SemanticSearchHit {
            file_id: r.get("file_id"), original_name: r.get("original_name"), chunk_index: r.get("chunk_index"),
            similarity_score: r.get("similarity"), access_source,
            region_code: r.get("region_code"), region_name: r.get("region_name"), decrypted_snippet: snippet,
        });
    }

    Ok(Json(SemanticSearchResponse { query: query_text.to_string(), total_hits: results.len(), results }))
}