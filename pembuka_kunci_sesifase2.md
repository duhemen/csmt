# PEMBUKA KUNCI SESI FASE 2 — PROYEK CSMT (RUST PQC CLOUD STORAGE)

Halo! Saya ingin melanjutkan pengembangan proyek **CSMT (Cloud Storage Mandiri Terintegrasi)** berbasis **Rust (Edition 2024)** di Windows PowerShell (`C:\Users\muham\Desktop\csmt`).

## Ringkasan Kondisi Proyek (Fase 1 Selesai)
1. **Stack Aktif:** Rust (`tokio`, `axum 0.8`, `axum-server` + `rustls` `aws-lc-rs`, `sqlx 0.8`, `ml-kem 0.2`, `ml-dsa 0.1`, `aes-gcm 0.10`, `argon2`, `blake3`).
2. **Keamanan Berjalan:**
   - HTTPS TLS 1.3 Hibrida (`X25519MLKEM768`) aktif di `https://127.0.0.1:8443`.
   - Enkripsi file `Data-at-Rest` menggunakan `ML-KEM-1024 + AES-256-GCM` dan tanda tangan digital `ML-DSA-65` di `src/crypto/mod.rs`.
3. **Database:** PostgreSQL 17 + `pgvector` berjalan di Docker (`csmt-postgres`, port `5433`, database `csmt_db`) dengan skema `users`, `folders`, `files`, dan `file_embeddings` sudah terpasang.
4. **Endpoint Fase 1 Aktif (`src/api/mod.rs`):** `GET /health`, `POST /api/v1/register`, `POST /api/v1/files/upload`, dan `GET /api/v1/files/{file_id}/download`.

## Target Kerja Hari Ini (Memasuki Fase 2)
Bantu saya melanjutkan langkah demi langkah (satu file per langkah untuk PowerShell) untuk membangun:
1. **Login & PQC Session Token (`POST /api/v1/login`):** Autentikasi `Argon2id` dan penerbitan *Bearer Token* yang ditandatangani menggunakan **ML-DSA-65**.
2. **Middleware Autentikasi Axum:** Mengamankan endpoint file & folder agar tidak lagi mengirim `user_id` secara manual.
3. **Manajemen Folder Virtual & Daftar File (`POST /api/v1/folders`, `GET /api/v1/files`):** Membuat folder bertingkat (`parent_id`), mengunggah file ke folder spesifik, dan melihat daftar isi folder.

Catatan teknis: Gunakan `Set-Content -Path ... -Value @' ... '@` untuk menulis kode di PowerShell dan hindari simbol `$` mentah di dalam string SQL agar tidak terpotong. Mari mulai dari langkah pertama Fase 2!
