--
-- PostgreSQL database dump
--

\restrict 9NTBcrxBTyDAzxebF3zovw2awZXCFJ1956bIkThO3HdbC9S2PXBRXK2eoDDz4pT

-- Dumped from database version 17.12 (Debian 17.12-1.pgdg13+1)
-- Dumped by pg_dump version 17.12 (Debian 17.12-1.pgdg13+1)

SET statement_timeout = 0;
SET lock_timeout = 0;
SET idle_in_transaction_session_timeout = 0;
SET transaction_timeout = 0;
SET client_encoding = 'UTF8';
SET standard_conforming_strings = on;
SELECT pg_catalog.set_config('search_path', '', false);
SET check_function_bodies = false;
SET xmloption = content;
SET client_min_messages = warning;
SET row_security = off;

--
-- Name: uuid-ossp; Type: EXTENSION; Schema: -; Owner: -
--

CREATE EXTENSION IF NOT EXISTS "uuid-ossp" WITH SCHEMA public;


--
-- Name: EXTENSION "uuid-ossp"; Type: COMMENT; Schema: -; Owner: -
--

COMMENT ON EXTENSION "uuid-ossp" IS 'generate universally unique identifiers (UUIDs)';


--
-- Name: vector; Type: EXTENSION; Schema: -; Owner: -
--

CREATE EXTENSION IF NOT EXISTS vector WITH SCHEMA public;


--
-- Name: EXTENSION vector; Type: COMMENT; Schema: -; Owner: -
--

COMMENT ON EXTENSION vector IS 'vector data type and ivfflat and hnsw access methods';


SET default_tablespace = '';

SET default_table_access_method = heap;

--
-- Name: file_embeddings; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.file_embeddings (
    id uuid DEFAULT public.uuid_generate_v4() NOT NULL,
    file_id uuid NOT NULL,
    owner_id uuid NOT NULL,
    chunk_index integer NOT NULL,
    encrypted_chunk_text bytea NOT NULL,
    embedding public.vector(768) NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL
);


--
-- Name: files; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.files (
    id uuid DEFAULT public.uuid_generate_v4() NOT NULL,
    owner_id uuid NOT NULL,
    folder_id uuid,
    original_name character varying(255) NOT NULL,
    mime_type character varying(127) NOT NULL,
    size_bytes bigint NOT NULL,
    storage_id uuid NOT NULL,
    blake3_hash bytea NOT NULL,
    kem_ciphertext bytea NOT NULL,
    aes_nonce bytea NOT NULL,
    pqc_signature bytea NOT NULL,
    is_indexed_by_ai boolean DEFAULT false NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    region_code character varying(16),
    region_name character varying(120)
);


--
-- Name: folders; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.folders (
    id uuid DEFAULT public.uuid_generate_v4() NOT NULL,
    owner_id uuid NOT NULL,
    parent_id uuid,
    name character varying(255) NOT NULL,
    source_integration character varying(50) DEFAULT 'manual'::character varying,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    region_code character varying(16),
    region_name character varying(120)
);


--
-- Name: shared_resources; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.shared_resources (
    id uuid DEFAULT public.uuid_generate_v4() NOT NULL,
    file_id uuid NOT NULL,
    owner_id uuid NOT NULL,
    shared_with_user_id uuid NOT NULL,
    permission character varying(16) NOT NULL,
    shared_kem_ciphertext bytea NOT NULL,
    wrapped_dek bytea NOT NULL,
    wrapped_dek_nonce bytea NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT shared_resources_permission_check CHECK (((permission)::text = ANY ((ARRAY['viewer'::character varying, 'editor'::character varying])::text[])))
);


--
-- Name: users; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.users (
    id uuid DEFAULT public.uuid_generate_v4() NOT NULL,
    email character varying(255) NOT NULL,
    password_hash text NOT NULL,
    kem_encaps_key bytea NOT NULL,
    dsa_verify_key bytea NOT NULL,
    encrypted_kem_decaps_key bytea NOT NULL,
    encrypted_dsa_sign_seed bytea NOT NULL,
    key_salt bytea NOT NULL,
    storage_quota_bytes bigint DEFAULT '10737418240'::bigint NOT NULL,
    storage_used_bytes bigint DEFAULT 0 NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    role character varying(32) DEFAULT 'user'::character varying NOT NULL,
    is_active boolean DEFAULT true NOT NULL
);


--
-- Name: file_embeddings file_embeddings_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.file_embeddings
    ADD CONSTRAINT file_embeddings_pkey PRIMARY KEY (id);


--
-- Name: files files_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.files
    ADD CONSTRAINT files_pkey PRIMARY KEY (id);


--
-- Name: files files_storage_id_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.files
    ADD CONSTRAINT files_storage_id_key UNIQUE (storage_id);


--
-- Name: folders folders_owner_id_parent_id_name_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.folders
    ADD CONSTRAINT folders_owner_id_parent_id_name_key UNIQUE (owner_id, parent_id, name);


--
-- Name: folders folders_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.folders
    ADD CONSTRAINT folders_pkey PRIMARY KEY (id);


--
-- Name: shared_resources shared_resources_file_id_shared_with_user_id_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.shared_resources
    ADD CONSTRAINT shared_resources_file_id_shared_with_user_id_key UNIQUE (file_id, shared_with_user_id);


--
-- Name: shared_resources shared_resources_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.shared_resources
    ADD CONSTRAINT shared_resources_pkey PRIMARY KEY (id);


--
-- Name: users users_email_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.users
    ADD CONSTRAINT users_email_key UNIQUE (email);


--
-- Name: users users_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.users
    ADD CONSTRAINT users_pkey PRIMARY KEY (id);


--
-- Name: idx_file_embeddings_vector; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_file_embeddings_vector ON public.file_embeddings USING hnsw (embedding public.vector_cosine_ops);


--
-- Name: idx_files_owner_folder; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_files_owner_folder ON public.files USING btree (owner_id, folder_id);


--
-- Name: idx_folders_owner_parent; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_folders_owner_parent ON public.folders USING btree (owner_id, parent_id);


--
-- Name: idx_shared_resources_target; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_shared_resources_target ON public.shared_resources USING btree (shared_with_user_id);


--
-- Name: file_embeddings file_embeddings_file_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.file_embeddings
    ADD CONSTRAINT file_embeddings_file_id_fkey FOREIGN KEY (file_id) REFERENCES public.files(id) ON DELETE CASCADE;


--
-- Name: file_embeddings file_embeddings_owner_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.file_embeddings
    ADD CONSTRAINT file_embeddings_owner_id_fkey FOREIGN KEY (owner_id) REFERENCES public.users(id) ON DELETE CASCADE;


--
-- Name: files files_folder_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.files
    ADD CONSTRAINT files_folder_id_fkey FOREIGN KEY (folder_id) REFERENCES public.folders(id) ON DELETE SET NULL;


--
-- Name: files files_owner_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.files
    ADD CONSTRAINT files_owner_id_fkey FOREIGN KEY (owner_id) REFERENCES public.users(id) ON DELETE CASCADE;


--
-- Name: folders folders_owner_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.folders
    ADD CONSTRAINT folders_owner_id_fkey FOREIGN KEY (owner_id) REFERENCES public.users(id) ON DELETE CASCADE;


--
-- Name: folders folders_parent_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.folders
    ADD CONSTRAINT folders_parent_id_fkey FOREIGN KEY (parent_id) REFERENCES public.folders(id) ON DELETE CASCADE;


--
-- Name: shared_resources shared_resources_file_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.shared_resources
    ADD CONSTRAINT shared_resources_file_id_fkey FOREIGN KEY (file_id) REFERENCES public.files(id) ON DELETE CASCADE;


--
-- Name: shared_resources shared_resources_owner_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.shared_resources
    ADD CONSTRAINT shared_resources_owner_id_fkey FOREIGN KEY (owner_id) REFERENCES public.users(id) ON DELETE CASCADE;


--
-- Name: shared_resources shared_resources_shared_with_user_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.shared_resources
    ADD CONSTRAINT shared_resources_shared_with_user_id_fkey FOREIGN KEY (shared_with_user_id) REFERENCES public.users(id) ON DELETE CASCADE;


--
-- PostgreSQL database dump complete
--

\unrestrict 9NTBcrxBTyDAzxebF3zovw2awZXCFJ1956bIkThO3HdbC9S2PXBRXK2eoDDz4pT

