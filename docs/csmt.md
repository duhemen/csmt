# Dokumen Arsitektur & Spesifikasi Sistem Cloud Storage Berbasis Rust dengan Keamanan Post-Quantum (PQE & PQC) serta Integrasi Ekosistem.

## 1. Gambaran Umum & Desain Arsitektur

Sistem ini dirancang sebagai platform penyimpanan awan (cloud storage) berkinerja tinggi dengan pendekatan Zero-Trust dan tahan terhadap serangan komputer kuantum (Quantum-Resistant).

### Aliran Data & Keamanan Kriptografi

* Data-in-Transit (PQC TLS 1.3): Seluruh komunikasi jaringan menggunakan protokol TLS 1.3 dengan pertukaran kunci hibrida X25519MLKEM768 (menggabungkan kurva eliptik klasik X25519 dengan algoritma standar NIST FIPS 203 ML-KEM-768) untuk mencegah serangan Harvest Now, Decrypt Later.
* Data-at-Rest (PQE - Post-Quantum Encryption): Setiap file yang diunggah dipecah menjadi potongan (chunk), dienkripsi menggunakan AES-256-GCM atau XChaCha20-Poly1305 dengan kunci simetris unik (Data Encryption Key / DEK). DEK tersebut kemudian dibungkus (key wrapping) menggunakan kunci publik ML-KEM-1024 milik pengguna.
* Tanda Tangan Digital & Autentikasi (PQC Signatures): Integritas file, token sesi, dan sertifikat internal ditandatangani menggunakan ML-DSA-65 (NIST FIPS 204 / Dilithium) agar tidak dapat dipalsukan.
* Pemisahan Metadata & Blob: Metadata (struktur folder, izin akses, indeks pencarian AI) disimpan di database relasional, sementara ciphertext file fisik disimpan secara terdistribusi pada object/disk storage.

## 2. Kebutuhan Perangkat Lunak (Software Stack)

Seluruh backend dibangun menggunakan Rust (Edisi 2024/2026) untuk menjamin keamanan memori (memory safety) tanpa garbage collector.

| Lapisan Sistem | Teknologi / Crate Rust |	Fungsi & Keterangan Teknis |
| :--- | :--- | :--- |
| Core Runtime & Web | tokio, axum | Pemrosesan I/O asinkron dan HTTP/2/3 API dengan streaming rendah RAM. |
| PQC Transport (TLS) | rustls (dengan aws-lc-rs) |	 Mengaktifkan pertukaran kunci hibrida X25519MLKEM768 secara bawaan. |
| PQE & PQC Primitives | ml-kem, ml-dsa, aes-gcm (RustCrypto) | Implementasi murni Rust untuk enkripsi file (ML-KEM) dan tanda tangan digital (ML-DSA). |
| Database & Vektor | PostgreSQL 17+ + pgvector (sqlx) |  Menyimpan metadata pengguna, izin, dan embedding vektor untuk fitur pencarian AI. |
| Antrean Tugas (Queue) | Valkey / NATS | Menangani pemrosesan asinkron (enkripsi latar belakang, transcoding video, indeksasi AI). |
| Reverse Proxy | Caddy / Nginx (OpenSSL 3.5+) |  Terminasi TLS 1.3 PQC dan rate limiting di lapisan terluar. |

## 3. Kebutuhan Perangkat Keras (Hardware Requirements)

Operasi kriptografi Post-Quantum (khususnya pembangkitan kunci ML-KEM dan tanda tangan ML-DSA) membutuhkan ukuran payload kunci yang lebih besar dibanding RSA/ECC klasik, serta pemrosesan AI membutuhkan akselerasi komputasi.

### A. Skala Pribadi / Tim Kecil (1–25 Pengguna)

* CPU: 4 vCPU Modern (mendukung instruksi AES-NI dan AVX2 untuk mempercepat operasi polinomial ML-KEM/ML-DSA).
* RAM: 8 GB DDR4/DDR5.
* Penyimpanan: 100 GB NVMe SSD (OS & Database) + 1–4 TB HDD/SSD (Penyimpanan Blob terenkripsi).
* Jaringan: 1 Gbps unmetered dengan dukungan MTU standar (minimal 1500 bytes agar handshake PQC tidak terfragmentasi).

### B. Skala Perusahaan / Produksi (100–1.000+ Pengguna + AI Lokal)

* CPU: 16–32 Core (AMD EPYC / Intel Xeon Scalable dengan dukungan AVX-512).
* RAM: 64 GB ECC RAM (untuk caching metadata dan antrean streaming).
* GPU (Opsional untuk AI Lokal): NVIDIA RTX 4090 / L4 (24 GB VRAM) jika menjalankan model embedding dan LLM secara mandiri (self-hosted).
* Penyimpanan: Konfigurasi RAID-10 NVMe untuk database PostgreSQL + ZFS Storage Pool (RAID-Z2) untuk integritas data blob jangka panjang.

## 4. Desain Integrasi Ekosistem (Email, Video Conference, & AI)

Arsitektur menggunakan pola Event-Driven Microservices / Webhooks sehingga modul eksternal terhubung tanpa mengekspos kunci dekripsi utama pengguna.

### 1. Integrasi Email (Notifikasi & Berbagi File Aman)

* Protokol: SMTP/IMAP melalui crate lettre atau API transaksional (Resend/Postmark/Self-hosted Stalwart Mail).
* Mekanisme: Saat pengguna membagikan file, sistem membuat tautan sementara (Signed URL bertanda tangan ML-DSA). Jika penerima eksternal membalas email dengan lampiran, inbound webhook otomatis mengenkripsi lampiran tersebut dengan kunci publik PQC penerima dan menyimpannya ke folder tujuan.

### 2. Integrasi Video Conference (Zoom / Jitsi / LiveKit)

* Mekanisme Webhook & API:
	* Pengguna dapat menjadwalkan rapat langsung dari folder proyek di cloud storage.
	* Setelah rapat selesai, webhook dari Zoom API (atau server LiveKit/Jitsi mandiri) memicu worker Rust untuk mengunduh rekaman video dan transkrip secara streaming, langsung mengenkripsinya dengan PQE, dan menyimpannya ke dalam folder rapat terkait.

### 3. Integrasi Kecerdasan Buatan (AI & RAG)

* Arsitektur Zero-Knowledge RAG (Retrieval-Augmented Generation):
	* Indeksasi: Saat dokumen diunggah, worker mengekstrak teks di dalam enclave memori yang aman, mengubahnya menjadi vektor melalui model embedding (via API eksternal atau lokal seperti Ollama / Candle Rust), lalu menyimpan vektor ke pgvector.
	* Fitur Utama: Pencarian semantik (mencari file berdasarkan makna, bukan hanya nama file), ringkasan otomatis dokumen/rekaman rapat, dan asisten tanya-jawab berbasis dokumen pribadi.
	* Konektivitas Agen: Menyediakan endpoint MCP (Model Context Protocol) agar asisten AI dapat membaca atau merapikan file secara aman sesuai izin pengguna.

## 5. Tabel Komparasi Alternatif (Kuantisasi AI, Infrastruktur, & Biaya)

Untuk menyesuaikan dengan anggaran dan kebutuhan privasi, berikut perbandingan opsi arsitektur deployment dan model AI yang dapat dipilih:

### A. Komparasi Infrastruktur Deployment

| Aspek | Opsi 1: Bare-Metal / VPS Mandiri | Opsi 2: Hybrid Cloud (VPS + S3 Object Storage) | Opsi 3: Full Managed Cloud (Kubernetes + Managed DB) |
| :--- | :--- | :--- | :--- |
| Kontrol PQC & Hardware | Penuh (100% kendali atas HSM & disk fisik). | Tinggi pada komputasi, bergantung pada provider untuk disk. | Menengah (mengikuti konfigurasi load balancer cloud). |
| Skalabilitas Storage | Terbatas kapasitas disk fisik server. | Hampir tak terbatas (pay-as-you-go). | Otomatis (auto-scaling). |
| Kompleksitas Setup | Rendah–Menengah (Single binary + Docker Compose). | Menengah. | Tinggi (butuh tim DevOps). |
| Estimasi Biaya / Bulan | Rp 300.000 – Rp 1.200.000 (untuk 2–4 TB storage). | Rp 500.000 – Rp 2.500.000 (tergantung trafik egress). | Rp 4.500.000 – Rp 15.000.000+ |

### B. Komparasi Kuantisasi & Deployment Model AI

| Aspek | Kuantisasi 4-Bit (Q4_K_M - Lokal CPU/GPU) | Kuantisasi 8-Bit / FP8 (Lokal GPU Dedikasi) |	Cloud AI API (FP16 - OpenAI / Gemini / Anthropic) |
| :--- | :--- | :--- | :--- |
| Kebutuhan VRAM / RAM | Sangat hemat (~6–8 GB RAM/VRAM untuk model 8B). | Menengah (~12–16 GB VRAM untuk model 8B–14B). | 0 GB (diproses di server penyedia AI). |
| Kecepatan Inferensi | Cepat (20–50 token/detik di GPU modern). | Sangat Cepat (60–120+ token/detik). | 	Sangat Cepat (bergantung latensi internet). |
| Akurasi Pemahaman | ~95–97% dari model asli (cukup untuk ringkasan & RAG). | ~99% mendekati presisi  penuh. | 100% presisi penuh model frontier. |
| Privasi Data (PQE) | Mutlak (data tidak pernah keluar dari server Anda). | Mutlak (data tetap di dalam server internal). | Menengah (data dikirim melalui TLS PQC ke pihak ketiga). |
| Estimasi Biaya / Bulan | Rp 0 (menggunakan resource server yang ada). | Rp 1.500.000 – Rp 4.000.000 (sewa VPS GPU). | Rp 150.000 – Rp 1.500.000 (berdasarkan pemakaian token). |


## 6. Roadmap Pengembangan (24 Minggu)

* **Fase 1:** Fondasi & Kriptografi Inti (Minggu 1–4)
	* Inisialisasi proyek Rust (axum, tokio, sqlx).
	* Implementasi modul PQE & PQC (ml-kem, ml-dsa, aes-gcm) untuk manajemen kunci pengguna (Key Vault) dan enkripsi streaming file.
	* Konfigurasi TLS 1.3 Hibrida (rustls dengan X25519MLKEM768).
* **Fase 2:** Manajemen File, Folder Virtual, & Autentikasi (Minggu 5–8)
	* Sistem registrasi dan login dengan token sesi bertanda tangan ML-DSA.
	* Fitur folder virtual, versioning file, deduplikasi blok terenkripsi, dan berbagi tautan berbatas waktu.
* **Fase 3:** Antarmuka Pengguna / Web Client (Minggu 9–12)
	* Pembuatan antarmuka web modern (SvelteKit / React + WebAssembly untuk enkripsi sisi klien / End-to-End PQE sebelum file dikirim ke server).
* **Fase 4:** Integrasi Ekosistem Komunikasi (Minggu 13–16)
	* Koneksi server Email (notifikasi keamanan & email-to-folder).
	* Integrasi API & Webhook Video Conference (otomatisasi penyimpanan rekaman & transkrip rapat dari Zoom/LiveKit).
* **Fase 5:** Integrasi AI & Pencarian Semantik (Minggu 17–20)
	* Pembangunan pipeline ekstraksi teks dokumen dan penyimpanan vektor di pgvector.
	* Implementasi fitur Chat with Your Files, ringkasan rapat otomatis, dan server MCP.
* **Fase 6:** Audit Keamanan, Stress Test, & Produksi (Minggu 21–24)
	* Pengujian penetrasi kriptografi, simulasi throughput unggahan paralel ribuan file, serta pengemasan kontainer (Docker/Podman) dan automasi CI/CD.

---