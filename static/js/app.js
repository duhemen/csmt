window.APP_STATE = {
    user: null,
    myFolders: [],
    myFiles: [],
    sharedFiles: [],
    currentFolderId: null,
    currentTab: "shared", // "shared" | "mine"
    selectedRegionCode: null,
    selectedRegionName: null,
    activeShareFileId: null,
    authMode: "login",
};

function populateRegionDropdowns() {
    const selects = [
        document.getElementById("filter-region-select"),
        document.getElementById("upload-region-select"),
    ];
    selects.forEach((sel, idx) => {
        if (!sel) return;
        sel.innerHTML = idx === 0
            ? `<option value="">  Semua Zona Provinsi</option>`
            : `<option value="">-- Pilih Zona Provinsi (Opsional) --</option>`;
        window.INDONESIA_REGIONS.forEach((r) => {
            const opt = document.createElement("option");
            opt.value = r.code;
            opt.textContent = `${r.name} (${r.code})`;
            sel.appendChild(opt);
        });
    });
}

function showAuthModal() {
    document.getElementById("auth-modal").classList.remove("hidden");
}

function hideAuthModal() {
    document.getElementById("auth-modal").classList.add("hidden");
}

function setAuthMode(mode) {
    window.APP_STATE.authMode = mode;
    const isLogin = mode === "login";
    document.getElementById("auth-tab-login").className = isLogin
        ? "flex-1 py-1.5 rounded-lg text-xs font-bold bg-sky-500 text-slate-950"
        : "flex-1 py-1.5 rounded-lg text-xs font-bold text-slate-300";
    document.getElementById("auth-tab-register").className = !isLogin
        ? "flex-1 py-1.5 rounded-lg text-xs font-bold bg-sky-500 text-slate-950"
        : "flex-1 py-1.5 rounded-lg text-xs font-bold text-slate-300";
    document.getElementById("auth-submit-btn").textContent = isLogin
        ? "Autentikasi & Buka Vault"
        : "Bangkitkan Kunci PQC & Daftar";
}

async function refreshSessionAndData() {
    if (!getToken()) {
        updateAuthUI(null);
        return;
    }
    try {
        const me = await apiFetch("/api/v1/me");
        window.APP_STATE.user = me;
        updateAuthUI(me);
        hideAuthModal();
        await Promise.all([loadMyDirectory(), loadSharedWithMe()]);
        refreshMapPolygons();
        renderWorkspace();
        updateTelemetry();
    } catch (err) {
        console.warn("Sesi tidak valid:", err.message);
        setToken(null);
        updateAuthUI(null);
        showAuthModal();
    }
}

function updateAuthUI(user) {
    const authBtn = document.getElementById("btn-open-auth");
    const badgeBox = document.getElementById("user-badge-box");
    const adminBtn = document.getElementById("btn-view-admin");
    const telVault = document.getElementById("tel-vault");

    if (!user) {
        authBtn.classList.remove("hidden");
        badgeBox.classList.add("hidden");
        badgeBox.classList.remove("flex");
        adminBtn.classList.add("hidden");
        if (telVault) {
            telVault.textContent = "LOCKED";
            telVault.className = "text-rose-400 font-mono-code";
        }
        return;
    }

    authBtn.classList.add("hidden");
    badgeBox.classList.remove("hidden");
    badgeBox.classList.add("flex");
    document.getElementById("user-email-label").textContent = user.email;
    document.getElementById("user-role-badge").textContent = user.role.toUpperCase();
    document.getElementById("user-quota-label").textContent = `${formatBytes(user.storage_used_bytes)} / ${formatBytes(user.storage_quota_bytes)}`;

    if (user.role === "admin") {
        adminBtn.classList.remove("hidden");
        window.APP_STATE.currentTab = "mine";
    } else {
        adminBtn.classList.add("hidden");
        window.APP_STATE.currentTab = "shared";
    }

    if (telVault) {
        telVault.textContent = "UNLOCKED (RAM)";
        telVault.className = "text-emerald-400 font-mono-code";
    }
}
async function loadMyDirectory(folderId = window.APP_STATE.currentFolderId) {
    window.APP_STATE.currentFolderId = folderId;
    const query = folderId ? `?folder_id=${folderId}` : "";
    const data = await apiFetch(`/api/v1/files${query}`);
    window.APP_STATE.myFolders = data.folders || [];
    window.APP_STATE.myFiles = data.files || [];
}

async function loadSharedWithMe() {
    const items = await apiFetch("/api/v1/shared/with-me");
    window.APP_STATE.sharedFiles = items || [];
}

function updateTelemetry() {
    const total = window.APP_STATE.myFiles.length + window.APP_STATE.sharedFiles.length;
    const el = document.getElementById("tel-docs");
    if (el) el.textContent = `${total} File`;
}

function switchView(view) {
    const views = ["map", "files", "admin"];
    views.forEach((v) => {
        const btn = document.getElementById(`btn-view-${v}`);
        if (btn) {
            btn.className = v === view
                ? "px-3 py-1.5 rounded-lg text-xs font-semibold bg-sky-500 text-slate-950 transition"
                : "px-3 py-1.5 rounded-lg text-xs font-semibold text-slate-300 hover:text-white transition";
        }
    });
    document.getElementById("map-telemetry").classList.toggle("hidden", view !== "map");
    document.getElementById("view-files").classList.toggle("hidden", view !== "files");
    document.getElementById("view-admin").classList.toggle("hidden", view !== "admin");

    if (view !== "map") { closeRegionDrawer(); }
    if (view === "files") {
        switchFileTab(window.APP_STATE.currentTab);
    } else if (view === "admin") {
        loadAdminUsers();
    }
}

function openRegionDrawer(regionCode, regionName) {
    window.APP_STATE.selectedRegionCode = regionCode;
    window.APP_STATE.selectedRegionName = regionName;
    document.getElementById("drawer-region-code").textContent = regionCode;
    document.getElementById("drawer-region-name").textContent = regionName;

    const drawer = document.getElementById("region-drawer");
    drawer.classList.remove("translate-x-[120%]");

    const listEl = document.getElementById("drawer-file-list");
    if (!window.APP_STATE.user) {
        listEl.innerHTML = `<div class="p-4 rounded-xl bg-slate-900/90 border border-slate-700 text-xs text-slate-300 text-center">Silakan login terlebih dahulu untuk membuka brankas wilayah ini.</div>`;
        return;
    }

    const myInZone = window.APP_STATE.myFiles.filter((f) => f.region_code === regionCode);
    const sharedInZone = window.APP_STATE.sharedFiles.filter((f) => f.region_code === regionCode);

    if (myInZone.length === 0 && sharedInZone.length === 0) {
        listEl.innerHTML = `<div class="p-4 rounded-xl bg-slate-900/80 border border-slate-800 text-xs text-slate-400 text-center">Belum ada dokumen terenkripsi yang dibagikan atau tersimpan di zona <strong>${regionName}</strong>.</div>`;
        return;
    }

    let html = "";
    sharedInZone.forEach((f) => {
        html += renderFileCardHTML(f, "shared");
    });
    myInZone.forEach((f) => {
        html += renderFileCardHTML(f, "mine");
    });
    listEl.innerHTML = html;
}

function closeRegionDrawer() {
    document.getElementById("region-drawer").classList.add("translate-x-[120%]");
}

function switchFileTab(tab) {
    window.APP_STATE.currentTab = tab;
    const isShared = tab === "shared";
    document.getElementById("tab-shared-files").className = isShared
        ? "px-4 py-2 rounded-xl text-xs font-bold bg-sky-500 text-slate-950 transition"
        : "px-4 py-2 rounded-xl text-xs font-bold bg-slate-800 text-slate-300 hover:text-white transition";
    document.getElementById("tab-my-files").className = !isShared
        ? "px-4 py-2 rounded-xl text-xs font-bold bg-sky-500 text-slate-950 transition"
        : "px-4 py-2 rounded-xl text-xs font-bold bg-slate-800 text-slate-300 hover:text-white transition";
    renderWorkspace();
}

function renderWorkspace() {
    const grid = document.getElementById("workspace-grid");
    if (!grid) return;
    if (!window.APP_STATE.user) {
        grid.innerHTML = `<div class="col-span-full text-center text-xs text-slate-400 py-12">Silakan masuk untuk mengelola berkas Anda.</div>`;
        return;
    }

    const regionFilter = document.getElementById("filter-region-select")?.value || "";
    const isShared = window.APP_STATE.currentTab === "shared";

    if (isShared) {
        const list = window.APP_STATE.sharedFiles.filter((f) => !regionFilter || f.region_code === regionFilter);
        if (list.length === 0) {
            grid.innerHTML = `<div class="col-span-full text-center text-xs text-slate-400 py-12">Belum ada berkas yang dibagikan oleh Pusat pada filter zona ini.</div>`;
            return;
        }
        grid.innerHTML = list.map((f) => renderFileCardHTML(f, "shared")).join("");
    } else {
        const folders = window.APP_STATE.myFolders.filter((d) => !regionFilter || d.region_code === regionFilter);
        const files = window.APP_STATE.myFiles.filter((f) => !regionFilter || f.region_code === regionFilter);
        if (folders.length === 0 && files.length === 0) {
            grid.innerHTML = `<div class="col-span-full text-center text-xs text-slate-400 py-12">Brankas pribadi masih kosong. Klik "Upload & Enkripsi PQC" untuk menambahkan berkas.</div>`;
            return;
        }
        const folderCards = folders.map((d) => `
            <div onclick="openFolder('${d.id}')" class="glass-card rounded-xl p-3.5 cursor-pointer flex items-center justify-between">
                <div class="flex items-center gap-3">
                    <span class="px-2 py-1 rounded bg-sky-500/20 text-sky-300 font-mono-code text-xs font-bold">DIR</span>
                    <div>
                        <div class="text-xs font-bold text-white">${d.name}</div>
                        <div class="text-[11px] font-mono-code text-sky-400">${d.region_name || "Global"}</div>
                    </div>
                </div>
                <span class="text-xs text-slate-400">Buka &gt;</span>
            </div>
        `).join("");
        grid.innerHTML = folderCards + files.map((f) => renderFileCardHTML(f, "mine")).join("");
    }
}
function renderFileCardHTML(file, source) {
    const isShared = source === "shared";
    const fileId = isShared ? file.file_id : file.id;
    const perm = isShared ? file.permission : "owner";
    const canEdit = !isShared || perm === "editor";
    const regionBadge = file.region_name
        ? `<span class="px-2 py-0.5 rounded bg-sky-500/15 text-sky-300 border border-sky-500/30 font-mono-code text-[10px]">  ${file.region_name}</span>`
        : "";
    const roleBadge = isShared
        ? `<span class="px-2 py-0.5 rounded bg-emerald-500/15 text-emerald-300 border border-emerald-500/30 font-mono-code text-[10px]">SHARED (${perm.toUpperCase()})</span>`
        : `<span class="px-2 py-0.5 rounded bg-indigo-500/15 text-indigo-300 border border-indigo-500/30 font-mono-code text-[10px]">OWNER PQC</span>`;

    return `
        <div class="glass-card rounded-xl p-3.5 flex flex-col justify-between gap-3">
            <div>
                <div class="flex items-start justify-between gap-2">
                    <div class="text-xs font-bold text-white break-all">  ${file.original_name}</div>
                    <span class="text-[11px] font-mono-code text-slate-400 shrink-0">${formatBytes(file.size_bytes)}</span>
                </div>
                <div class="flex flex-wrap items-center gap-1.5 mt-2">
                    ${roleBadge}
                    ${regionBadge}
                </div>
                ${isShared ? `<div class="text-[10px] text-slate-400 mt-1.5">Dari Pusat: <span class="text-slate-300">${file.owner_email}</span></div>` : ""}
            </div>
            <div class="flex flex-wrap items-center gap-1.5 pt-2 border-t border-slate-800">
                <button onclick="handleDownload('${fileId}', '${file.original_name.replace(/'/g, "")}', ${isShared})"
                    class="px-2.5 py-1 rounded-lg bg-sky-500/20 hover:bg-sky-500/30 text-sky-300 text-[11px] font-semibold">
                      Decrypt
                </button>
                ${!isShared ? `
                    <button onclick="openShareModal('${fileId}', '${file.original_name.replace(/'/g, "")}')"
                        class="px-2.5 py-1 rounded-lg bg-emerald-500/20 hover:bg-emerald-500/30 text-emerald-300 text-[11px] font-semibold">
                          Share
                    </button>
                    <button onclick="handleIndexAI('${fileId}')"
                        class="px-2.5 py-1 rounded-lg bg-purple-500/20 hover:bg-purple-500/30 text-purple-300 text-[11px] font-semibold">
                          Index AI
                    </button>
                ` : ""}
                ${canEdit ? `
                    <button onclick="handleRename('${fileId}', '${file.original_name.replace(/'/g, "")}', ${isShared})"
                        class="px-2 py-1 rounded-lg bg-slate-800 hover:bg-slate-700 text-slate-300 text-[11px] font-semibold">Rename</button>
                ` : ""}
                ${!isShared ? `
                    <button onclick="handleDelete('${fileId}')"
                        class="px-2 py-1 rounded-lg bg-rose-500/20 hover:bg-rose-500/30 text-rose-300 text-[11px] font-semibold ml-auto">Hapus</button>
                ` : ""}
            </div>
        </div>
    `;
}

async function openFolder(folderId) {
    await loadMyDirectory(folderId);
    renderWorkspace();
}

async function promptCreateFolder() {
    const name = prompt("Masukkan nama folder baru:");
    if (!name || !name.trim()) return;
    const regionCode = document.getElementById("filter-region-select")?.value || null;
    const regObj = window.INDONESIA_REGIONS.find((r) => r.code === regionCode);
    try {
        await apiFetch("/api/v1/folders", {
            method: "POST",
            body: JSON.stringify({
                name: name.trim(),
                parent_id: window.APP_STATE.currentFolderId,
                region_code: regObj ? regObj.code : null,
                region_name: regObj ? regObj.name : null,
            }),
        });
        showToast("Folder berhasil dibuat", "success");
        await loadMyDirectory();
        renderWorkspace();
    } catch (err) {
        showToast(err.message, "error");
    }
}

function openUploadModal() {
    document.getElementById("upload-modal").classList.remove("hidden");
}

function openUploadModalForCurrentRegion() {
    const sel = document.getElementById("upload-region-select");
    if (sel && window.APP_STATE.selectedRegionCode) {
        sel.value = window.APP_STATE.selectedRegionCode;
    }
    openUploadModal();
}

function closeUploadModal() {
    document.getElementById("upload-modal").classList.add("hidden");
}
async function handleDownload(fileId, filename, isShared) {
    try {
        showToast("Mendekapsulasi ML-KEM-1024 & mendekripsi AES-256-GCM...", "info");
        const endpoint = isShared
            ? `/api/v1/shared/files/${fileId}/download`
            : `/api/v1/files/${fileId}/download`;
        await apiDownload(endpoint, filename);
        showToast(`Berhasil mendekripsi & mengunduh: ${filename}`, "success");
    } catch (err) {
        showToast(err.message, "error");
    }
}

async function handleRename(fileId, oldName, isShared) {
    const newName = prompt("Masukkan nama berkas baru:", oldName);
    if (!newName || !newName.trim() || newName.trim() === oldName) return;
    try {
        if (isShared) {
            await apiFetch(`/api/v1/shared/files/${fileId}`, {
                method: "PATCH",
                body: JSON.stringify({ new_name: newName.trim() }),
            });
        } else {
            await apiFetch(`/api/v1/files/${fileId}`, {
                method: "PATCH",
                body: JSON.stringify({ new_name: newName.trim() }),
            });
        }
        showToast("Nama berkas berhasil diperbarui", "success");
        await refreshSessionAndData();
        if (window.APP_STATE.selectedRegionCode) {
            openRegionDrawer(window.APP_STATE.selectedRegionCode, window.APP_STATE.selectedRegionName);
        }
    } catch (err) {
        showToast(err.message, "error");
    }
}

async function handleDelete(fileId) {
    if (!confirm("Hapus permanen berkas terenkripsi ini dari brankas?")) return;
    try {
        await apiFetch(`/api/v1/files/${fileId}`, { method: "DELETE" });
        showToast("Berkas dihapus & kuota diperbarui", "success");
        await refreshSessionAndData();
        if (window.APP_STATE.selectedRegionCode) {
            openRegionDrawer(window.APP_STATE.selectedRegionCode, window.APP_STATE.selectedRegionName);
        }
    } catch (err) {
        showToast(err.message, "error");
    }
}

async function handleIndexAI(fileId) {
    try {
        showToast("Mengekstrak & mengindeks vektor 768-dimensi ke pgvector...", "info");
        const res = await apiFetch(`/api/v1/files/${fileId}/index`, { method: "POST" });
        showToast(`${res.message} (${res.chunks_indexed} chunk)`, "success");
    } catch (err) {
        showToast(err.message, "error");
    }
}

async function openShareModal(fileId, fileName) {
    window.APP_STATE.activeShareFileId = fileId;
    document.getElementById("share-file-title").textContent = fileName;
    document.getElementById("share-modal").classList.remove("hidden");
    await loadShareRecipients(fileId);
}

function closeShareModal() {
    document.getElementById("share-modal").classList.add("hidden");
}

async function loadShareRecipients(fileId) {
    const listEl = document.getElementById("share-recipients-list");
    listEl.innerHTML = `<div class="text-slate-400">Memuat daftar penerima...</div>`;
    try {
        const items = await apiFetch(`/api/v1/files/${fileId}/shares`);
        if (!items || items.length === 0) {
            listEl.innerHTML = `<div class="text-slate-400">Belum dibagikan ke akun daerah manapun.</div>`;
            return;
        }
        listEl.innerHTML = items.map((s) => `
            <div class="flex items-center justify-between bg-slate-900/90 border border-slate-700/70 rounded-xl px-3 py-2">
                <div>
                    <div class="font-semibold text-white">${s.target_email}</div>
                    <div class="text-[10px] font-mono-code text-emerald-400">Akses: ${s.permission.toUpperCase()}</div>
                </div>
                <button onclick="handleRevokeShare('${fileId}', '${s.target_user_id}')" class="px-2.5 py-1 rounded-lg bg-rose-500/20 hover:bg-rose-500/30 text-rose-300 text-[11px] font-semibold">
                    Revoke
                </button>
            </div>
        `).join("");
    } catch (err) {
        listEl.innerHTML = `<div class="text-rose-400">${err.message}</div>`;
    }
}

async function handleRevokeShare(fileId, targetUserId) {
    try {
        await apiFetch(`/api/v1/files/${fileId}/share/${targetUserId}`, { method: "DELETE" });
        showToast("Akses berbagi PQC dicabut!", "success");
        await loadShareRecipients(fileId);
    } catch (err) {
        showToast(err.message, "error");
    }
}
async function loadAdminUsers() {
    const tbody = document.getElementById("admin-users-tbody");
    if (!tbody) return;
    tbody.innerHTML = `<tr><td colspan="5" class="py-6 text-center text-slate-400">Memuat daftar akun RBAC...</td></tr>`;
    try {
        const users = await apiFetch("/api/v1/admin/users");
        tbody.innerHTML = users.map((u) => `
            <tr class="hover:bg-slate-900/60">
                <td class="py-3 px-3 font-medium text-white">${u.email}</td>
                <td class="py-3 px-3 font-mono-code">
                    <span class="px-2 py-0.5 rounded ${u.role === "admin" ? "bg-amber-500/20 text-amber-300" : "bg-sky-500/20 text-sky-300"}">${u.role.toUpperCase()}</span>
                </td>
                <td class="py-3 px-3">
                    <span class="px-2 py-0.5 rounded ${u.is_active ? "bg-emerald-500/20 text-emerald-300" : "bg-rose-500/20 text-rose-300"}">${u.is_active ? "AKTIF" : "NONAKTIF"}</span>
                </td>
                <td class="py-3 px-3 font-mono-code text-slate-300">${formatBytes(u.storage_used_bytes)} / ${formatBytes(u.storage_quota_bytes)}</td>
                <td class="py-3 px-3 text-right space-x-1">
                    <button onclick="toggleUserRole('${u.id}', '${u.role === "admin" ? "user" : "admin"}')" class="px-2.5 py-1 rounded-lg bg-slate-800 hover:bg-slate-700 text-amber-300 text-[11px]">
                        Ubah Role
                    </button>
                    <button onclick="toggleUserActive('${u.id}', ${!u.is_active})" class="px-2.5 py-1 rounded-lg bg-slate-800 hover:bg-slate-700 text-sky-300 text-[11px]">
                        ${u.is_active ? "Nonaktifkan" : "Aktifkan"}
                    </button>
                </td>
            </tr>
        `).join("");
    } catch (err) {
        tbody.innerHTML = `<tr><td colspan="5" class="py-4 text-center text-rose-400">${err.message}</td></tr>`;
    }
}

async function toggleUserRole(userId, newRole) {
    try {
        await apiFetch(`/api/v1/admin/users/${userId}`, {
            method: "PATCH",
            body: JSON.stringify({ role: newRole }),
        });
        showToast(`Peran pengguna diubah menjadi ${newRole.toUpperCase()}`, "success");
        loadAdminUsers();
    } catch (err) { showToast(err.message, "error"); }
}

async function toggleUserActive(userId, newActive) {
    try {
        await apiFetch(`/api/v1/admin/users/${userId}`, {
            method: "PATCH",
            body: JSON.stringify({ is_active: newActive }),
        });
        showToast("Status aktif pengguna diperbarui", "success");
        loadAdminUsers();
    } catch (err) { showToast(err.message, "error"); }
}

function openPasswordModal() { document.getElementById("password-modal").classList.remove("hidden"); }

async function logoutUser() {
    try { await apiFetch("/api/v1/logout", { method: "POST" }); } catch (_) {}
    setToken(null);
    window.APP_STATE.user = null;
    window.APP_STATE.myFiles = [];
    window.APP_STATE.sharedFiles = [];
    updateAuthUI(null);
    refreshMapPolygons();
    closeRegionDrawer();
    switchView("map");
    showAuthModal();
    showToast("Sesi RAM Vault berhasil dihapus", "info");
}

document.addEventListener("DOMContentLoaded", async () => {
    await initGeospatialMap();
    const shareModalBox = document.querySelector("#share-modal > div");
    if (shareModalBox && !document.getElementById("btn-close-share")) {
        const footer = document.createElement("div");
        footer.className = "flex justify-end pt-3 mt-3 border-t border-slate-800";
        const closeBtn = document.createElement("button");
        closeBtn.type = "button";
        closeBtn.id = "btn-close-share";
        closeBtn.textContent = "Tutup";
        closeBtn.className = "px-4 py-2 rounded-xl bg-slate-800 hover:bg-slate-700 text-slate-300 text-xs font-semibold transition";
        closeBtn.onclick = closeShareModal;
        footer.appendChild(closeBtn);
        shareModalBox.appendChild(footer);
    }
    const upForm = document.getElementById("upload-form");
    if (upForm && !document.getElementById("btn-cancel-upload")) {
        const subBtn = upForm.querySelector('button[type="submit"]');
        if (subBtn) {
            const row = document.createElement("div");
            row.className = "flex items-center gap-2 pt-1";
            subBtn.parentNode.insertBefore(row, subBtn);
            subBtn.classList.remove("w-full");
            subBtn.classList.add("flex-1");
            const cancelBtn = document.createElement("button");
            cancelBtn.type = "button";
            cancelBtn.id = "btn-cancel-upload";
            cancelBtn.textContent = "Batal";
            cancelBtn.className = "px-4 py-2.5 rounded-xl bg-slate-800 hover:bg-slate-700 text-slate-300 text-xs font-semibold transition";
            cancelBtn.onclick = closeUploadModal;
            row.appendChild(cancelBtn);
            row.appendChild(subBtn);
        }
    }
    document.addEventListener("keydown", (ev) => {
        if (ev.key === "Escape") {
            closeUploadModal();
            closeShareModal();
            document.getElementById("password-modal")?.classList.add("hidden");
        }
    });

    document.getElementById("auth-form").addEventListener("submit", async (e) => {
        e.preventDefault();
        const email = document.getElementById("auth-email").value.trim();
        const password = document.getElementById("auth-password").value;
        try {
            if (window.APP_STATE.authMode === "register") {
                await apiFetch("/api/v1/register", { method: "POST", body: JSON.stringify({ email, password }) });
                showToast("Identitas Post-Quantum berhasil dibuat! Melakukan login...", "success");
            }
            const res = await apiFetch("/api/v1/login", { method: "POST", body: JSON.stringify({ email, password }) });
            setToken(res.access_token);
            showToast("Brankas Zero-Knowledge terbuka!", "success");
            await refreshSessionAndData();
        } catch (err) { showToast(err.message, "error"); }
    });

    document.getElementById("upload-form").addEventListener("submit", async (e) => {
        e.preventDefault();
        const fileInput = document.getElementById("upload-file-input");
        if (!fileInput.files.length) return;
        const regCode = document.getElementById("upload-region-select").value;
        const regObj = window.INDONESIA_REGIONS.find((r) => r.code === regCode);
        const fd = new FormData();
        if (window.APP_STATE.currentFolderId) fd.append("folder_id", window.APP_STATE.currentFolderId);
        if (regObj) { fd.append("region_code", regObj.code); fd.append("region_name", regObj.name); }
        fd.append("file", fileInput.files[0]);

        try {
            showToast("[1/2] Mengenkripsi ML-KEM-1024 + AES-256-GCM...", "info");
            const up = await apiFetch("/api/v1/files/upload", { method: "POST", body: fd });
            if (document.getElementById("upload-auto-index").checked) {
                await apiFetch(`/api/v1/files/${up.file_id}/index`, { method: "POST" }).catch(() => {});
            }
            closeUploadModal();
            fileInput.value = "";
            showToast("Berkas terenkripsi & tersimpan!", "success");
            await refreshSessionAndData();
            if (window.APP_STATE.selectedRegionCode) {
                openRegionDrawer(window.APP_STATE.selectedRegionCode, window.APP_STATE.selectedRegionName);
            }
        } catch (err) { showToast(err.message, "error"); }
    });

    document.getElementById("share-form").addEventListener("submit", async (e) => {
        e.preventDefault();
        const target_email = document.getElementById("share-target-email").value.trim();
        const permission = document.getElementById("share-permission").value;
        const fid = window.APP_STATE.activeShareFileId;
        try {
            await apiFetch(`/api/v1/files/${fid}/share`, { method: "POST", body: JSON.stringify({ target_email, permission }) });
            document.getElementById("share-target-email").value = "";
            showToast("Re-enkapsulasi ML-KEM-1024 berhasil dibagikan!", "success");
            await loadShareRecipients(fid);
        } catch (err) { showToast(err.message, "error"); }
    });

    document.getElementById("ai-search-form").addEventListener("submit", async (e) => {
        e.preventDefault();
        const query = document.getElementById("ai-search-input").value.trim();
        if (!query) return;
        const dd = document.getElementById("ai-search-dropdown");
        const box = document.getElementById("ai-search-results");
        dd.classList.remove("hidden");
        box.innerHTML = `<div class="text-slate-400">Memindai vektor semantik...</div>`;
        try {
            const res = await apiFetch("/api/v1/search/semantic", { method: "POST", body: JSON.stringify({ query, limit: 6 }) });
            if (!res.results || res.results.length === 0) {
                box.innerHTML = `<div class="text-slate-400">Tidak ditemukan dokumen relevan pada hak akses Anda.</div>`;
                return;
            }
            box.innerHTML = res.results.map((hit) => `
                <div class="p-2.5 rounded-xl bg-slate-900/90 border border-slate-700/70">
                    <div class="flex items-center justify-between gap-2">
                        <span class="font-bold text-white">  ${hit.original_name}</span>
                        <span class="font-mono-code text-[10px] text-emerald-400">${(hit.similarity_score * 100).toFixed(1)}% Match</span>
                    </div>
                    <p class="text-[11px] text-slate-300 mt-1 line-clamp-2">${hit.decrypted_snippet}</p>
                    <div class="flex items-center justify-between mt-2">
                        <span class="text-[10px] font-mono-code text-sky-400">${hit.region_name ? "  " + hit.region_name : "Global"}</span>
                        <div class="space-x-1">
                            ${hit.region_code ? `<button type="button" onclick="focusRegionOnMap('${hit.region_code}'); document.getElementById('ai-search-dropdown').classList.add('hidden');" class="px-2 py-0.5 rounded bg-sky-500/20 text-sky-300 text-[10px]">  Peta</button>` : ""}
                            <button type="button" onclick="handleDownload('${hit.file_id}', '${hit.original_name.replace(/'/g, "")}', ${hit.access_source === "shared"})" class="px-2 py-0.5 rounded bg-emerald-500/20 text-emerald-300 text-[10px]">  Unduh</button>
                        </div>
                    </div>
                </div>
            `).join("");
        } catch (err) { box.innerHTML = `<div class="text-rose-400">${err.message}</div>`; }
    });

    document.getElementById("password-form").addEventListener("submit", async (e) => {
        e.preventDefault();
        try {
            await apiFetch("/api/v1/me/password", {
                method: "PATCH",
                body: JSON.stringify({
                    old_password: document.getElementById("old-password").value,
                    new_password: document.getElementById("new-password").value,
                }),
            });
            document.getElementById("password-modal").classList.add("hidden");
            showToast("Password & Re-wrap kunci privat PQC berhasil!", "success");
        } catch (err) { showToast(err.message, "error"); }
    });

    await refreshSessionAndData();
});