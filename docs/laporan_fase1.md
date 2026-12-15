# Laporan Penyelesaian Fase 1 — CSMT (Cloud Storage Mandiri Terintegrasi)
**Tanggal:** 15 Desember 2026  
**Status:** SELESAI & TERUJI END-TO-END (100% PASS)

---

## 1. Pencapaian Teknis Fase 1
Seluruh fondasi keamanan Post-Quantum dan layanan inti berhasil dibangun dan diuji secara nyata:
* **Transport Layer Security (Data-in-Transit):** Server HTTPS `axum-server` + `rustls` dengan `aws-lc-rs` mengaktifkan pertukaran kunci hibrida tahan kuantum **TLS 1.3 `X25519MLKEM768`** di `https://127.0.0.1:8443`.
* **Modul Kriptografi PQE & PQC (`src/crypto/mod.rs`):**
  * Pembangkitan identitas pengguna dengan **ML-KEM-1024** (NIST FIPS 203) & **ML-DSA-65** (NIST FIPS 204).
  * Enkripsi file hibrida (**ML-KEM-1024 + AES-256-GCM**) dan tanda tangan digital **ML-DSA-65** atas setiap *ciphertext*.
* **Database & Vektor AI (`migrations/0001_init_schema.sql`):**
  * PostgreSQL 17 + ekstensi `pgvector` dan `uuid-ossp` berjalan di kontainer Docker `csmt-postgres` pada port `5433`.
  * Tabel siap pakai: `users`, `folders`, `files`, dan `file_embeddings` (indeks HNSW `vector(768)`).
* **Core REST API (`src/api/mod.rs`):**
  * `GET /health` — Pemeriksaan status mesin server.
  * `POST /api/v1/register` — Registrasi akun, hashing password `Argon2id`, dan pembangkitan kunci PQC.
  * `POST /api/v1/files/upload` — Hashing integritas `BLAKE3`, enkripsi PQE ke `storage_data/`, dan penyimpanan metadata.
  * `GET /api/v1/files/{file_id}/download` — Verifikasi tanda tangan digital `ML-DSA-65`, dekripsi PQE, dan pengiriman ulang file asli.

---

## 2. Struktur Direktori Proyek Saat Ini
```text
csmt/
+-- certs/                  # Sertifikat TLS pengembangan lokal (cert.pem, key.pem)
+-- docs/                   # Dokumentasi cetak biru & laporan progres
+-- migrations/             # 0001_init_schema.sql (PostgreSQL 17 + pgvector)
+-- storage_data/           # Penyimpanan blob ciphertext terenkripsi PQE
+-- src/
¦   +-- main.rs             # Entry point server HTTPS TLS 1.3 X25519MLKEM768
¦   +-- config.rs           # Konfigurasi environment (.env)
¦   +-- crypto/mod.rs       # Mesin kriptografi ML-KEM-1024, ML-DSA-65, AES-256-GCM
¦   +-- db/mod.rs           # Connection pool SQLx PostgreSQL
¦   +-- api/mod.rs          # Endpoint register, upload, dan download terenkripsi
+-- Cargo.toml              # Dependensi Rust (Edition 2024)
+-- docker-compose.yml      # Kontainer PostgreSQL 17 + pgvector (port 5433)
+-- .env                    # Konfigurasi lokal (port 8443 & DB port 5433)
```

---

## 3. Cara Menyalakan Kembali Lingkungan Kerja
1. Nyalakan database PostgreSQL: `docker compose up -d`
2. Jalankan backend Rust: `cargo run`
