# Dokumen Arsitektur & Spesifikasi Sistem CSMT (Cloud Storage Mandiri Terintegrasi)

## Platform Penyimpanan Awan Geospasial Terpusat-Terdistribusi Berbasis Rust dengan Keamanan Post-Quantum (PQE & PQC), RBAC, dan AI Semantic Search

### 1. Gambaran Umum & Desain Arsitektur

CSMT (Cloud Storage Mandiri Terintegrasi) dirancang sebagai platform penyimpanan awan berdaulat (sovereign cloud storage) dengan model Centralized-Distributed Regional Zoning dan pendekatan Zero-Knowledge / Zero-Trust yang tahan terhadap ancaman serangan komputer kuantum (Quantum-Resistant).

#### A. Model Distribusi Terpusat & Zonasi Geospasial

* Otoritas Pusat (role: admin): Bertindak sebagai pengendali master repositori nasional yang mengklasifikasikan dokumen berdasarkan Zonasi Wilayah Administrasi Indonesia (kode & poligon provinsi), mengindeks dokumen ke mesin AI, mengelola kuota/status akun daerah, serta mendistribusikan file secara selektif.
* Unit / Pengguna Daerah (role: user): Mengakses dashboard melalui antarmuka Geospatial Command Center (peta interaktif poligon Indonesia). Pengguna daerah hanya dapat melihat, mencari (termasuk lewat AI Semantic Search), dan mendekripsi dokumen yang secara resmi telah dibagikan oleh Pusat kepada akunnya (berdasarkan izin viewer atau editor) serta brankas regional miliknya sendiri.

#### B. Aliran Data & Keamanan Kriptografi

* Data-in-Transit (PQC TLS 1.3 Hibrida): Seluruh lalu lintas API dan antarmuka web diamankan menggunakan protokol TLS 1.3 dengan pertukaran kunci hibrida X25519MLKEM768 (menggabungkan kurva eliptik klasik X25519 dengan algoritma standar NIST FIPS 203 ML-KEM-768) untuk mencegah serangan Harvest Now, Decrypt Later.
* Data-at-Rest (PQE — Post-Quantum Encryption): Setiap file yang diunggah dienkripsi menggunakan AES-256-GCM dengan Data Encryption Key (DEK) unik yang dienkapsulasi menggunakan kunci publik ML-KEM-1024 milik pemilik.
* Tanda Tangan Digital & Autentikasi (PQC Signatures): Integritas blob file dan token sesi terikat RAM Vault (<hex_payload>.<hex_ml_dsa_65_sig>) ditandatangani menggunakan ML-DSA-65 (NIST FIPS 204).
* Zero-Knowledge Key Wrapping & Re-Encapsulation: Kunci privat pengguna (ML-KEM-1024 DecapsulationKey & ML-DSA-65 Seed) disimpan dalam keadaan terbungkus oleh KEK turunan password (Argon2id). Saat Pusat membagikan file ke pengguna daerah, server melakukan Zero-Knowledge Re-Encapsulation menggunakan kunci publik ML-KEM-1024 penerima tanpa mengekspos kunci privat pihak mana pun.

### 2. Software Stack & Arsitektur Implementasi Aktual

Seluruh mesin backend dan penyaji antarmuka web dibangun dalam satu kesatuan biner Rust (Edition 2024) untuk menjamin keamanan memori (memory safety) tanpa garbage collector.

| Lapisan Sistem | Teknologi / Crate Rust | Fungsi & Implementasi Teknis |
| :--- | :--- | :--- |
| Core Runtime & Web | tokio, axum 0.8, tower-http | 	Pemrosesan I/O asinkron, REST API terintegrasi, dan penyajian Embedded Geospatial SPA (static/). |
| PQC Transport (TLS) | axum-server, rustls 0.23 (aws-lc-rs) | Terminasi HTTPS TLS 1.3 Hibrida (X25519MLKEM768) langsung dari aplikasi Rust. |
| PQE & PQC Primitives | ml-kem 0.2, ml-dsa 0.1, aes-gcm 0.10, argon2, blake3 | Enkripsi Data-at-Rest, tanda tangan digital PQC, key wrapping Zero-Knowledge, dan verifikasi hash integritas. |
| Database & Vektor | PostgreSQL + pgvector (sqlx 0.8) |  Menyimpan tabel users (RBAC & kuota), folders & files (dengan metadata region_code & region_name), shared_resources, dan file_embeddings (vector(768) + indeks HNSW). |
| Geospatial & UI/UX | Leaflet.js + GeoJSON Administrasi RI + Tailwind CSS | Peta gelap interaktif poligon provinsi Indonesia (spatial heatmap), Regional Slide-Over Drawer, File Workspace RBAC, dan Admin Console. |

### 3. Kebutuhan Perangkat Keras AI-Native (Topologi Hub-and-Spoke Berbasis Zonasi)

Arsitektur perangkat keras CSMT dirancang secara Terpusat-Terdistribusi (Centralized Hub & Regional Edge Nodes) menggunakan perangkat AI-Native Workstation & Mini-PC lokal sehingga 100% data, kunci PQC (ML-KEM-1024), dan pemrosesan vektor AI berada di bawah kendali fisik instansi (Zero Cloud Dependency).

#### A. Node Pusat — Central Sovereign Hub (Master Repository & AI Indexing Engine)

Bertugas mengelola database utama PostgreSQL + pgvector, Zero-Knowledge RAM Vault nasional, pemrosesan embedding dokumen masif, dan distribusi PQC ke seluruh daerah.
* Rekomendasi Utama: Lenovo ThinkStation P3 Tower / P5 Workstation
	* Prosesor: Intel Core i9-14900K (24-Core, AVX2, AES-NI) atau AMD Ryzen Threadripper PRO 7945WX (untuk skala nasional).
	* Memori (RAM): 64 GB – 128 GB DDR5 ECC RAM (menjaga indeks HNSW pgvector dan session vault tetap berada di RAM berkecepatan tinggi).
	* Akselerator AI (GPU): NVIDIA RTX 4000 Ada (20 GB ECC VRAM) atau NVIDIA RTX 4090 (24 GB VRAM) untuk menjalankan model embedding 768/1024-dimensi dan LLM RAG lokal secara instan.
	* Penyimpanan: 2× 2 TB NVMe Gen4 RAID-1 (OS & PostgreSQL pgvector) + 2× 8 TB Enterprise HDD/SSD RAID-1 (Penyimpanan ciphertext blob terenkripsi).

#### B. Node Daerah / Zona — Regional Edge Node (Kantor Provinsi / Unit Cabang)

Bertugas melayani akses dashboard geospasial lokal, cache terenkripsi zona, dan inferensi AI ringan di tingkat provinsi/cabang dengan konsumsi daya rendah (< 65 Watt).
* Rekomendasi Utama (Best Price-to-Performance): Minisforum MS-01 / ASUS NUC 14 Pro (AI Mini Workstation)
	* Prosesor: Intel Core Ultra 9 185H / i9-13900H (14–16 Core + Intel AI Boost NPU + AVX2/AES-NI).
	* Memori (RAM): 32 GB – 64 GB DDR5 Dual-Channel.
	* Penyimpanan & Jaringan: 2× 2 TB NVMe SSD + Dual 10GbE SFP+ / 2.5GbE LAN (memastikan throughput transfer ciphertext PQC bebas bottleneck).

#### C. Subsistem Penyimpanan Lokal & Mobile Storage (Encrypted PQE Blob Repository)

Dalam arsitektur CSMT, database metadata (PostgreSQL + pgvector) disimpan pada NVMe internal Compute Node, sedangkan berkas fisik yang telah dienkripsi (ML-KEM-1024 + AES-256-GCM) disimpan pada Dedicated Storage Pool yang terhubung melalui jaringan berkecepatan tinggi (10GbE / 2.5GbE) atau USB4/Thunderbolt 4:
1. Storage Utama Pusat (High-Capacity & Redundant NAS):
	* Rekomendasi Utama (Best Value & Performa): UGREEN NASync DXP4800 Plus / DXP6800 Pro (4–6 Bay + Dual 10GbE + Slot M.2 NVMe Cache) atau Synology DS923+ / DS1522+ (mendukung ECC RAM & Btrfs self-healing).
	* Alternatif Paling Ekonomis & Fleksibel (DIY TrueNAS SCALE): Merakit mini-tower ZFS NAS (menggunakan motherboard Intel N100/N305 atau Ryzen 5 + 4× HDD Enterprise 8TB dalam konfigurasi RAID-Z1/Z2). Memberikan perlindungan bit-rot tingkat militer dengan biaya jauh lebih murah daripada NAS komersial.
2. Mobile & Tactical Edge Storage (Untuk Tim Lapangan / Kantor Cabang Mobile):
	* All-Flash Pocket NAS (Super Ringkas & Tahan Guncangan): Asustor Flashstor 6 (FS6706T) atau TerraMaster F4-424 / F8 SSD Plus — hanya seukuran buku tulis kecil, 100% menggunakan NVMe SSD tanpa komponen mekanis berputar, sangat aman dibawa berpindah-pindah antar lokasi proyek/daerah dengan kecepatan baca/tulis hingga 10Gbps!
	* Ultra-Mobile Field Vault (Saku / Laptop Lapangan): Enclosure NVMe Thunderbolt 4 / USB4 (40Gbps) + SSD NVMe 4TB (misal Acasis / UGREEN USB4 NVMe Enclosure + Samsung 990 PRO / WD Black SN850X 4TB). Berukuran sebesar korek api, langsung berfungsi sebagai penyimpanan blob portabel bagi operator daerah yang bertugas mobile.

##### Tabel Komparasi Perangkat Storage (Pusat, Zona, & Mobile)

| Kategori & Perangkat | Kapasitas & Media | Konektivitas & Fitur Kunci | Keunggulan Utama untuk CSMT | Estimasi Biaya (Sekali Beli) |
| :--- | :--- | :--- | :--- | :--- |
| 1. DIY TrueNAS SCALE (Intel N100/N305 + 4× 8TB HDD) (Pusat Paling Ekonomis) | 24 TB Usable (RAID-Z1 ZFS) + 1TB NVMe Cache | 2.5GbE / 10GbE LAN, ZFS Snapshots & Bit-rot Protection | Kapasitas raksasa dengan biaya per-TB termurah; tahan kerusakan 1 disk penuh tanpa hilang data. | Rp 13.500.000 – Rp 16.500.000 (Sudah termasuk 4× HDD 8TB) |
| 2. UGREEN NASync DXP4800 Plus / Synology DS923+ (Pusat Siap Pakai) | 4-Bay HDD + 2× M.2 NVMe (hingga 80+ TB) | Dual 10GbE / 2.5GbE, Docker/SMB/NFS native | 	Plug-and-play kelas bisnis, hemat daya (~30W), sangat stabil untuk mount volume blob Rust. | Rp 9.500.000 – Rp 11.500.000 (Unit NAS tanpa disk) |
| 3. Asustor Flashstor 6 (FS6706T) / TerraMaster F8 SSD (Mobile All-Flash NAS) | 6 hingga 8 Slot M.2 NVMe (hingga 32 TB All-Flash) | Dual 2.5GbE / 10GbE, berat hanya ~1.3 kg, senyap | Mobile & Tahan Guncangan (tanpa piringan HDD); ideal dibawa ke kantor cabang atau posko lapangan. |	Rp 7.500.000 – Rp 10.500.000 (Unit NAS tanpa SSD) |
| 4. USB4 / Thunderbolt 4 NVMe Enclosure + 4TB SSD (Ultra-Mobile Saku) | 4 TB – 8 TB NVMe Gen4 | USB4 40Gbps (kecepatan hingga 3.800 MB/s) | Seukuran saku celana, tanpa adaptor listrik eksternal; storage blob portabel super cepat. | Rp 4.800.000 – Rp 6.200.000 (Lengkap dengan SSD 4TB) |


##### Estimasi Total Paket Lengkap (Compute AI + Storage Lokal/Mobile)

Dengan menggabungkan AI Compute dan Storage NAS/Mobile di atas, berikut perbandingan paket investasi end-to-end yang paling efektif:
* Paket Node Pusat (ThinkStation P3 + DIY ZFS NAS 24TB): Total ~Rp 58.500.000 (sekali beli, kapasitas 24 TB terproteksi RAID-Z1 + GPU RTX 4000 Ada untuk AI lokal).
* Paket Node Zona Daerah (Minisforum MS-01 + Mobile All-Flash NAS / 4TB USB4 Vault): Total ~Rp 16.500.000 – Rp 21.000.000 per wilayah (ringkas, mobile, dan mandiri tanpa biaya sewa cloud bulanan!).

### 4. Komparasi Alternatif Hardware AI-Native (Price-to-Performance)

Tabel berikut membandingkan opsi perangkat keras lokal untuk Node Pusat maupun Node Zona Daerah agar mendapatkan performa komputasi PQC dan AI tertinggi dengan biaya paling efisien:

| Perangkat & Kelas | Spesifikasi Kunci (CPU / GPU / RAM) | Keunggulan untuk CSMT (PQC + AI) | Estimasi Harga Beli (Sekali Bayar) |
| :--- | :--- | :--- | :--- |
| 1. Lenovo ThinkStation P3 Tower (Standar Enterprise Pusat) | Intel Core i9-14900K, 64 GB DDR5, RTX 4000 Ada 20GB, 2TB NVMe | Stabilitas 24/7 kelas workstation, dukungan ECC RAM, garansi on-site korporat. |	Rp 42.000.000 – Rp 55.000.000 |
| 2. Custom AI Workstation (Ryzen 9 + RTX 4090) (Performa AI Tertinggi) | AMD Ryzen 9 7950X (AVX-512), 128 GB DDR5, RTX 4090 24GB |	AVX-512 mempercepat operasi polinomial ML-KEM/ML-DSA hingga 2× lipat; 24GB VRAM melibas LLM 14B–32B lokal. | Rp 38.000.000 – Rp 46.000.000 |
| 3. Apple Mac Mini M4 Pro (48GB) (Efisiensi Daya & Unified Memory) | Apple M4 Pro (14-Core CPU, 20-Core GPU), 48 GB Unified Memory | Bandwidth memori 273 GB/s sangat cepat untuk menjalankan LLM & Embedding lokal dengan daya hanya ~35W. | Rp 26.000.000 – Rp 31.000.000 |
| 4. Minisforum MS-01 / ASUS NUC 14 Pro (Node Zona / Cabang Terbaik) |	Intel Core Ultra 9 / i9-13900H, 32 GB DDR5, Dual 10GbE SFP+, 2TB NVMe |	Ukuran ringkas (mini-PC), jaringan 10Gbps super cepat, sangat hemat biaya untuk disebar ke 38 provinsi. | Rp 11.500.000 – Rp 15.500.000 |


### 5. Strategi Kuantisasi AI Lokal & Komparasi Biaya Operasional (TCO)

Karena CSMT menggunakan arsitektur Zero-Knowledge, seluruh proses ekstraksi vektor (768-dim) dan tanya-jawab dokumen (RAG) idealnya dijalankan 100% lokal (On-Premise) menggunakan runtime Ollama / Candle Rust tanpa mengirim plaintext ke API pihak ketiga.

#### A. Komparasi Tingkat Kuantisasi Model AI Lokal

| Aspek Teknis | Kuantisasi 4-Bit (Q4_K_M / AWQ) (Direkomendasikan untuk Node Zona & Umum)|	Kuantisasi 6-Bit / 8-Bit (Q8_0 / FP8) (Direkomendasikan untuk Node Pusat) |	Presisi Penuh (FP16 / BF16) (Benchmark / Lab) |
| :--- | :--- | :--- | :--- |
| Kebutuhan VRAM / RAM | Sangat Hemat: ~5.5 GB untuk model 8B; ~16 GB untuk model 27B/32B. | Menengah: ~9 GB untuk model 8B; ~16–20 GB untuk model 14B. | Tinggi: 16–32+ GB VRAM khusus. |
| Kecepatan Inferensi |	45 – 90 token/detik (RTX 4000 Ada / M4 Pro) atau 15 – 25 token/detik (CPU/NPU Mini-PC). | 35 – 70 token/detik (GPU Dedikasi 20–24 GB VRAM). | 20 – 45 token/detik (membutuhkan GPU kelas server). |
| Akurasi Semantik & RAG | ~96% – 97.5% dari presisi asli (hampir tidak terasa bedanya untuk pencarian dokumen & ringkasan). | ~99.2% – 99.7% (mendekati presisi penuh tanpa halusinasi tambahan). | 100% (referensi dasar). |
| Kesesuaian Perangkat | Cocok untuk Minisforum MS-01 / Mac Mini maupun ThinkStation P3. |Optimal untuk ThinkStation P3 (RTX 4000 Ada) & RTX 4090. | 	Membutuhkan Dual-GPU atau server H100/A100. |


#### B. Analisis Komparasi Biaya 3 Tahun (CapEx vs OpEx)

Menggunakan perangkat keras lokal AI-Native (Hub-and-Spoke) jauh lebih ekonomis dibandingkan menyewa infrastruktur Managed Cloud GPU secara bulanan:

| Komponen Biaya | Arsitektur Lokal AI-Native (1 Pusat ThinkStation + 5 Zona Mini-PC) |	Arsitektur Cloud Managed (VPS PQC + Cloud Vector DB + GPU API) |
| :--- | :--- | :--- |
| Investasi Awal (CapEx) | ~Rp 105.000.000 (1× ThinkStation P3 Rp 45 Jt + 5× Mini-PC MS-01 @ Rp 12 Jt — menjadi aset tetap instansi) | Rp 0 (Sistem sewa penuh) |
| Biaya Operasional Bulanan (OpEx) | ~Rp 650.000 / bulan (Listrik lokal ±250W rata-rata + koneksi IP Publik/VPN) | Rp 6.500.000 – Rp 12.000.000 / bulan (Sewa server, egress bandwidth, & kuota token AI) |
| Total Biaya 3 Tahun (36 Bulan) | ~Rp 128.400.000 (Setelah tahun ke-3 biaya hampir Rp 0/bulan) | Rp 234.000.000 – Rp 432.000.000 (Biaya terus berjalan selamanya & data bergantung pihak ketiga) |
| Kedaulatan & Keamanan PQC | 100% Berdaulat (Fisik disk, RAM Vault, & kunci ML-KEM-1024 dikuasai penuh). | 	Bergantung pada kepatuhan infrastruktur penyedia cloud eksternal. |

### 6. Status & Roadmap Pengembangan Proyek CSMT

* **Fase 1 — Fondasi Kriptografi PQC & TLS 1.3 Hibrida (Selesai 100%):** Implementasi X25519MLKEM768, ML-KEM-1024 + AES-256-GCM, ML-DSA-65, dan Zero-Knowledge Key Wrapping.
* **Fase 2 — Manajemen Direktori, Kuota, & Autentikasi RAM Vault (Selesai 100%):** Operasi folder/file, pelacakan kuota otomatis, dan rotasi password re-wrap.
* **Fase 3 — Kolaborasi Zero-Knowledge Sharing & Admin RBAC (Selesai 100%):** Re-encapsulation kunci publik penerima (viewer/editor), pencabutan akses, dan panel kendali Admin.
* **Fase 4 — Geospatial Command Center UI/UX & AI Semantic Search RBAC (Selesai 100%):** Integrasi antarmuka peta poligon Indonesia, laci dokumen regional, pencarian vektor pgvector lintas hak akses, dan konsol RBAC.
* **Fase 5 — Audit Keamanan, Stress Testing, & Packaging Produksi (Tahap Selanjutnya):** Pengujian beban unggahan paralel, penyusunan skrip deployment produksi (Docker/Systemd), dan dokumentasi operasional pengguna akhir.

