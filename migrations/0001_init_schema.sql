-- Aktifkan ekstensi UUID dan pgvector untuk pencarian semantik AI
CREATE EXTENSION IF NOT EXISTS "uuid-ossp";
CREATE EXTENSION IF NOT EXISTS "vector";

-- 1. Tabel Pengguna & Identitas Kriptografi Post-Quantum
CREATE TABLE users (
    id UUID PRIMARY KEY DEFAULT uuid_generate_v4(),
    email VARCHAR(255) UNIQUE NOT NULL,
    password_hash TEXT NOT NULL,
    
    -- Kunci Publik PQC (disimpan terbuka untuk enkripsi file masuk & verifikasi)
    kem_encaps_key BYTEA NOT NULL, -- ML-KEM-1024 Public Key
    dsa_verify_key BYTEA NOT NULL, -- ML-DSA-65 Public Key
    
    -- Kunci Privat PQC (disimpan terenkripsi dengan kunci turunan password user / Zero-Knowledge)
    encrypted_kem_decaps_key BYTEA NOT NULL,
    encrypted_dsa_sign_seed BYTEA NOT NULL,
    key_salt BYTEA NOT NULL,
    
    storage_quota_bytes BIGINT NOT NULL DEFAULT 10737418240, -- Default 10 GB
    storage_used_bytes BIGINT NOT NULL DEFAULT 0,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

-- 2. Tabel Folder Virtual (Memudahkan pemindahan/rename tanpa menyentuh disk)
CREATE TABLE folders (
    id UUID PRIMARY KEY DEFAULT uuid_generate_v4(),
    owner_id UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    parent_id UUID REFERENCES folders(id) ON DELETE CASCADE, -- NULL berarti root folder
    name VARCHAR(255) NOT NULL,
    source_integration VARCHAR(50) DEFAULT 'manual', -- 'manual', 'zoom_meeting', 'email_attachment'
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    UNIQUE(owner_id, parent_id, name)
);

-- 3. Tabel Metadata File Terenkripsi (Blob fisik ada di storage_data/<storage_id>)
CREATE TABLE files (
    id UUID PRIMARY KEY DEFAULT uuid_generate_v4(),
    owner_id UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    folder_id UUID REFERENCES folders(id) ON DELETE SET NULL,
    
    original_name VARCHAR(255) NOT NULL,
    mime_type VARCHAR(127) NOT NULL,
    size_bytes BIGINT NOT NULL,
    storage_id UUID UNIQUE NOT NULL, -- Nama file fisik acak di disk/object storage
    blake3_hash BYTEA NOT NULL,      -- Hash integritas & deduplikasi
    
    -- Metadata Kriptografi PQE (Amplop Kunci per File)
    kem_ciphertext BYTEA NOT NULL,   -- Kunci simetris dibungkus ML-KEM-1024
    aes_nonce BYTEA NOT NULL,        -- 12-byte Nonce AES-256-GCM
    pqc_signature BYTEA NOT NULL,    -- Tanda tangan ML-DSA-65 atas ciphertext
    
    is_indexed_by_ai BOOLEAN NOT NULL DEFAULT FALSE,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

-- 4. Tabel Potongan Teks & Vektor AI (Zero-Knowledge RAG)
CREATE TABLE file_embeddings (
    id UUID PRIMARY KEY DEFAULT uuid_generate_v4(),
    file_id UUID NOT NULL REFERENCES files(id) ON DELETE CASCADE,
    owner_id UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    chunk_index INT NOT NULL,
    encrypted_chunk_text BYTEA NOT NULL, -- Teks potongan yang tetap dienkripsi
    embedding vector(768) NOT NULL,      -- Dimensi vektor (cocok untuk Nomic/BGE/Gemini embedding)
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

-- Indeks HNSW untuk pencarian vektor AI super cepat
CREATE INDEX idx_file_embeddings_vector ON file_embeddings USING hnsw (embedding vector_cosine_ops);
CREATE INDEX idx_files_owner_folder ON files(owner_id, folder_id);
CREATE INDEX idx_folders_owner_parent ON folders(owner_id, parent_id);
