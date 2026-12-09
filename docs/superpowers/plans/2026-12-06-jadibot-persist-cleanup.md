# Jadibot Persist + Safe Cleanup Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Jadibot hidup lagi setelah restart, session-nya di `storage/jadibot`, cache Signal dibatasi, dan session/prekey/child rusak dibersihkan oleh `.clearsessiondb` serta task runtime dengan log.

**Architecture:** Path session dimigrasikan sekali, manager memulihkan entri persisten setelah boot, dan `FalseLogoutGuard` yang sudah ada menjadi satu-satunya pemicu cleanup logout. Modul `session_cleanup` dipakai bersama plugin dan task prune tiap 10 menit.

**Tech Stack:** Rust, diesel SQLite, libsql (`oktz-store`), wacore-libsignal, tracing, whatsapp-rust.

**Spec:** `docs/superpowers/specs/2026-12-06-jadibot-persist-cleanup-design.md`

## Global Constraints

- Tanpa dependency baru.
- Jangan hapus massal prekey valid, signed prekey, session tanpa registry segar, identity valid, atau sender key valid.
- Path jadibot baru: `storage/jadibot/<owner>/<nomor>/`.
- Restore gagal tidak boleh menghapus creds/session/entry.
- 401 sebelum `Connected` pada jadibot tidak boleh purge.
- Pembersihan berjalan di `spawn_blocking`; jangan blokir worker current-thread.
- Ikuti gaya UI `.clearsessiondb` yang ada.
- Commit identity `OktzO <oktznih@outlook.com>`; jalankan `cargo fmt`, `cargo clippy --release --all-targets`, `cargo check`.

## Review Focus

- Prekey valid yang belum dipakai tidak boleh terhapus.
- Session tanpa registry segar tidak boleh terhapus.
- 401 palsu sebelum `Connected` tidak boleh menghapus session jadibot.
- Restore gagal karena jaringan tidak boleh menghapus session yang masih sah.
- `.clearsessiondb` tidak boleh menghapus folder pairing in-flight atau folder creds-only.

---

### Task 1: Path baru dan migrasi sekali

**Files:**
- Modify: `lib/oktz-wa/jadibot.rs`
- Test: `lib/oktz-wa/jadibot.rs` (module tests)

**Interfaces:**
- Produces: `pub fn path_jadibot(owner: &str, number: &str) -> PathBuf` → `storage/jadibot/<owner>/<number>`
- Produces: `fn path_jadibot_lama(owner: &str, number: &str) -> PathBuf` → `database/wa/jadibot/<owner>/<number>`
- Produces: `fn siapkan_path_jadibot(owner: &str, number: &str)`
- Produces: `fn pindahkan_dir(lama: &Path, baru: &Path) -> std::io::Result<bool>`

- [ ] **Step 1: Write failing tests**

```rust
#[test]
fn scope_dan_path_jadibot_deterministik() {
    assert_eq!(scope_jadibot("6281", "6282"), "main:jadibot:6281:6282");
    assert_eq!(
        path_jadibot("6281", "6282"),
        PathBuf::from("storage/jadibot/6281/6282")
    );
    assert_eq!(
        path_jadibot_lama("6281", "6282"),
        PathBuf::from("database/wa/jadibot/6281/6282")
    );
}

#[test]
fn pindahkan_dir_rename_dan_target_ada_tidak_menimpa() {
    let root = std::env::temp_dir().join(format!("oktz-migrasi-{}", std::process::id()));
    let lama = root.join("lama/x/y");
    let baru = root.join("baru/x/y");
    std::fs::create_dir_all(&lama).unwrap();
    std::fs::write(lama.join("creds.json"), b"s").unwrap();
    assert!(pindahkan_dir(&lama, &baru).unwrap());
    assert!(baru.join("creds.json").exists());
    assert!(!lama.exists());

    std::fs::create_dir_all(&lama).unwrap();
    std::fs::write(lama.join("creds.json"), b"lama").unwrap();
    assert!(!pindahkan_dir(&lama, &baru).unwrap());
    assert_eq!(std::fs::read(baru.join("creds.json")).unwrap(), b"s");
    std::fs::remove_dir_all(&root).ok();
}
```

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test -p oktz-wa --lib jadibot::tests::scope_dan_path -- --nocapture`
Expected: FAIL karena path lama/`pindahkan_dir` belum ada.

- [ ] **Step 3: Implement path + migrasi**

`path_jadibot` memakai `PathBuf::from("storage/jadibot")`. `pindahkan_dir`:
- target ada → `Ok(false)`;
- sumber tidak ada → `Ok(false)`;
- buat parent target, coba `std::fs::rename`; kalau gagal, salin rekursif file+dir lalu hapus sumber; `Ok(true)`.

`siapkan_path_jadibot(owner, number)` memanggil `pindahkan_dir(&path_jadibot_lama(..), &path_jadibot(..))` dan mencatat warning bila gagal. Panggil dari `params_jadibot` sebelum menyusun `ConnectionParams`.

- [ ] **Step 4: Run tests**

Run: `cargo test -p oktz-wa --lib jadibot::tests`
Expected: PASS untuk test path/migrasi dan test lama yang tidak bergantung path.

- [ ] **Step 5: Commit**

```bash
git add lib/oktz-wa/jadibot.rs
git commit -m "feat(jadibot): pindah session ke storage/jadibot dan migrasi sekali"
```

---

### Task 2: Batas cache + gate logout sebelum siap

**Files:**
- Modify: `lib/oktz-wa/bot.rs`
- Modify: `lib/oktz-wa/pairing_run.rs`
- Modify: `lib/oktz-wa/jadibot.rs`
- Test: `lib/oktz-wa/pairing_run.rs`, `lib/oktz-wa/bot.rs`

**Interfaces:**
- Consumes: `path_jadibot` Task 1.
- Produces: `ConnectionParams { signal_cache_max_entries: Option<usize>, tahan_logout_sebelum_siap: bool, on_trusted_logout: Option<Arc<dyn Fn() + Send + Sync>> }`
- Produces: `pairing_run::connect_device_guarded_with_turso_gated(store, creds, plan, turso, signal_cache_max_entries, siap, on_trusted, on_ready)`
- Produces: `JadibotManager::cleanup_session_setelah_logout(scope)`
- Produces: `fn tutup_sesi(..., logout: bool)` di `jadibot.rs`.

- [ ] **Step 1: Write failing purge-gate test**

```rust
#[test]
fn purge_sebelum_siap_tidak_menghapus_dan_tidak_callback() {
    let d = std::env::temp_dir().join(format!("oktz-gate-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    let db = d.join("session.db");
    let creds = d.join("creds.json");
    std::fs::write(&db, b"x").unwrap();
    std::fs::write(&creds, b"x").unwrap();
    let siap = Arc::new(AtomicBool::new(false));
    let n = Arc::new(AtomicUsize::new(0));
    let n2 = Arc::clone(&n);
    let h = purge_handler_gated(
        PurgePlan::new(Some(db.clone()), Some(creds.clone())),
        None,
        Arc::clone(&siap),
        Some(Arc::new(move || {
            n2.fetch_add(1, Ordering::SeqCst);
        })),
    );
    h(CloseAction::PurgeSession);
    assert!(db.exists() && creds.exists(), "sebelum siap tidak purge");
    assert_eq!(n.load(Ordering::SeqCst), 0);

    siap.store(true, Ordering::SeqCst);
    h(CloseAction::PurgeSession);
    assert!(!db.exists() && !creds.exists(), "sesudah siap purge");
    assert_eq!(n.load(Ordering::SeqCst), 1);
    std::fs::remove_dir_all(&d).ok();
}
```

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test -p oktz-wa --lib purge_sebelum_siap -- --nocapture`
Expected: FAIL karena `purge_handler_gated` belum ada.

- [ ] **Step 3: Implement fields and gated connect**

- Tambah tiga field `ConnectionParams`; isi `from_env`/`params_cli` dengan `None/false/None`.
- `params_jadibot`: `signal_cache_max_entries = Some(env_usize("JADIBOT_SIGNAL_CACHE_MAX").unwrap_or(256))`, `tahan_logout_sebelum_siap = true`, `on_trusted_logout = Some(callback)`.
- Callback memakai `tokio::runtime::Handle` yang disimpan `OnceLock` saat manager dipasang, lalu `cleanup_session_setelah_logout(scope)`.
- `pairing_run::purge_handler_gated(plan, turso, siap, on_trusted)`: `PurgeSession` saat `siap == false` → `tracing::warn!` dan return; saat `true` → jalankan isi `purge_handler_with_turso` lama lalu panggil callback.
- `purge_handler_with_turso` mendelegasikan ke versi gated dengan `AtomicBool::new(true)` dan `None`.
- `connect_device_guarded_with_turso_gated` menerima `signal_cache_max_entries`; buat `CacheConfig::default().with_recent_messages(...)`, set `cache.signal_cache_max_entries = max`, lalu `with_cache_config(cache)`.
- `connect_device_guarded_with_turso` lama mendelegasikan dengan `None`, `AtomicBool::new(true)`, `None`.
- `bot::connect_device_with_params` membuat `siap` dari `!params.tahan_logout_sebelum_siap`, meneruskan field cache/callback, dan wrapper `on_ready` melakukan `siap.store(true, Ordering::Release)` sebelum memanggil `on_ready` asli.
- `params_jadibot` cache test: assert `Some(256)` saat env kosong.
- Implement `cleanup_session_inner(scope, logout)`; `cleanup_session` publik memanggil `true`, `cleanup_session_setelah_logout` memanggil `false`. `tutup_sesi` melewati `client.logout()` saat `logout == false`.
- Tambah test `cleanup_setelah_logout_menghapus_entry_tanpa_logout_ulang` dari Task 3 ke file ini.

- [ ] **Step 4: Run tests**

Run: `cargo test -p oktz-wa --lib purge_sebelum_siap cleanup_setelah_logout -- --nocapture`
Expected: PASS.

Run: `cargo check -p oktz-wa`
Expected: sukses; semua literal `ConnectionParams` sudah diisi.

- [ ] **Step 5: Commit**

```bash
git add lib/oktz-wa/bot.rs lib/oktz-wa/pairing_run.rs lib/oktz-wa/jadibot.rs
git commit -m "feat(jadibot): batasi cache Signal dan gate logout sebelum siap"
```

---

### Task 3: Auto-restore jadibot setelah boot

**Files:**
- Modify: `lib/oktz-wa/jadibot.rs`
- Modify: `lib/oktz-wa/bot.rs`
- Test: `lib/oktz-wa/jadibot.rs`

**Interfaces:**
- Consumes: `params_jadibot`, `connect_device_with_params`, `simpan_entri`, `hapus_entri`.
- Produces: `fn reserve_restore(&self, owner: &str, number: &str) -> Option<u64>`
- Produces: `pub async fn pulihkan_semua(self: &Arc<Self>)`
- Produces: `async fn pulihkan_satu(&self, owner: &str, number: &str) -> anyhow::Result<()>`
- Produces: `fn creds_ada(owner: &str, number: &str) -> bool`

- [ ] **Step 1: Write failing tests**

```rust
#[test]
fn reserve_restore_tidak_menghitung_entry_yang_dipulihkan() {
    let m = manager_dengan_limit(1);
    m.simpan_entri("6281", "6282", &scope_jadibot("6281", "6282"));
    let g = m.reserve_restore("6281", "6282").expect("restore boleh");
    m.lepas_reservation("6281", "6282", g);
}

#[test]
fn entri_dengan_creds_hilang_ditandai_yatim() {
    let (owner, number) = nomor_unik();
    let dir = path_jadibot(&owner, &number);
    std::fs::create_dir_all(&dir).unwrap();
    assert!(!creds_ada(&owner, &number));
    std::fs::remove_dir_all(&dir).ok();
}

#[tokio::test]
async fn restore_gagal_tidak_menghapus_creds_atau_entry() {
    let m = manager_dengan_limit(8);
    let (owner, number) = nomor_unik();
    let dir = path_jadibot(&owner, &number);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("creds.json"), b"bukan json").unwrap();
    m.simpan_entri(&owner, &number, &scope_jadibot(&owner, &number));
    assert!(m.pulihkan_satu(&owner, &number).await.is_err());
    assert!(dir.join("creds.json").exists(), "creds gagal restore tetap ada");
    assert!(
        !m.ctx.settings_entry()["jadibotSessions"]
            .as_array()
            .unwrap()
            .is_empty(),
        "entry tidak dihapus saat restore gagal"
    );
    std::fs::remove_dir_all(&dir).ok();
}
```

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test -p oktz-wa --lib "jadibot::tests::reserve_restore" -- --nocapture`
Expected: FAIL karena method belum ada.

- [ ] **Step 3: Implement**

- `reserve_restore`: bersihkan reservasi kedaluwarsa, tolak jika scope aktif/pairing/reservasi ada, naikkan `generation`, isi `reservasi` + `kunci_nomor`, tanpa cek limit.
- `creds_ada(owner, number) -> bool` membaca `path_jadibot(..).join("creds.json")`.
- `pulihkan_semua`:
  - salin daftar `jadibotSessions` (owner, number, scope) dari `ctx.settings_entry()`;
  - untuk setiap entry: lewati jika scope aktif/pairing/reservasi; jika creds hilang → hapus folder + `hapus_entri`;
  - reserve restore, `pulihkan_satu`, lalu `simpan_entri` bila sukses.
- `pulihkan_satu`: `params_jadibot`, `prepare_store`, `connect_device_with_params` dengan oneshot ready, timeout 60 dtk; sisipkan `Sesi` baru; error → `lepas_reservation` dan return Err tanpa hapus apa pun.
- `pasang_jadibot_manager` (bot.rs) setelah `pasang_manager`:
  ```rust
  let pemulih = Arc::clone(&manager);
  tokio::spawn(async move {
      tokio::time::sleep(std::time::Duration::from_secs(5)).await;
      pemulih.pulihkan_semua().await;
  });
  ```

- [ ] **Step 4: Run tests**

Run: `cargo test -p oktz-wa --lib "jadibot::tests" -- --nocapture`
Expected: PASS; test lama yang memakai `Sesi` sudah disesuaikan.

- [ ] **Step 5: Commit**

```bash
git add lib/oktz-wa/jadibot.rs lib/oktz-wa/bot.rs
git commit -m "feat(jadibot): pulihkan session persisten setelah restart"
```

---

### Task 4: Modul `session_cleanup`

**Files:**
- Create: `lib/oktz-wa/session_cleanup.rs`
- Modify: `lib/oktz-wa/lib.rs`
- Test: `lib/oktz-wa/session_cleanup.rs`

**Interfaces:**
- Produces: `pub struct CleanupReport { msg_secrets, sent_messages, pending_inbound, prekey_rusak, identity_rusak, sesi_kosong, sesi_yatim, child_basi, registry_basi, base_basi: u64 }`
- Produces: `pub async fn bersihkan(db_path: &str, now_secs: i64) -> oktz_core::error::Result<CleanupReport>`
- Produces: `impl CleanupReport { pub fn total(&self) -> u64 }`

- [ ] **Step 1: Write failing tests**

```rust
#[tokio::test]
async fn prekey_rusak_dihapus_yang_valid_utuh() {
    let db = db_uji();
    buat_tabel(&db);
    let valid = prekey_valid_bytes();
    exec(&db, "INSERT INTO prekeys (id, key, uploaded, device_id) VALUES
        (1, x'78', 0, 1), (2, x'00', 1, 1)");
    // timpa id 2 dengan record valid
    tulis_prekey(&db, 2, &valid);
    let r = bersihkan(&db, 1_700_000_000).await.unwrap();
    assert_eq!(r.prekey_rusak, 1);
    assert!(baca_prekey_ada(&db, 2), "prekey valid tidak boleh dihapus");
}

#[tokio::test]
async fn sesi_yatim_hanya_dihapus_dengan_registry_segar() {
    let db = db_uji();
    buat_tabel(&db);
    exec(&db, "INSERT INTO sessions (address, record, device_id)
        VALUES ('6281:5@s.whatsapp.net.0', x'01', 1)");
    exec(&db, "INSERT INTO device_registry
        (user_id, devices_json, timestamp, device_id, updated_at)
        VALUES ('6281', '[{\"device_id\":0}]', 100, 1, 86500)");
    let r = bersihkan(&db, 100 + 86_400).await.unwrap();
    assert_eq!(r.sesi_yatim, 1);

    let db2 = db_uji();
    buat_tabel(&db2);
    exec(&db2, "INSERT INTO sessions (address, record, device_id)
        VALUES ('6282:5@s.whatsapp.net.0', x'01', 1)");
    exec(&db2, "INSERT INTO device_registry
        (user_id, devices_json, timestamp, device_id, updated_at)
        VALUES ('6282', '[{\"device_id\":5}]', 100, 1, 86500)");
    let r = bersihkan(&db2, 100 + 86_400).await.unwrap();
    assert_eq!(r.sesi_yatim, 0, "device masih ada");
}

#[tokio::test]
async fn registry_basi_tidak_menghapus_sesi() {
    let db = db_uji();
    buat_tabel(&db);
    exec(&db, "INSERT INTO sessions (address, record, device_id)
        VALUES ('6283:5@s.whatsapp.net.0', x'01', 1)");
    exec(&db, "INSERT INTO device_registry
        (user_id, devices_json, timestamp, device_id, updated_at)
        VALUES ('6283', '[{\"device_id\":0}]', 100, 1, 100)");
    let r = bersihkan(&db, 100 + 30 * 86_400).await.unwrap();
    assert_eq!(r.sesi_yatim, 0);
}

#[tokio::test]
async fn child_basi_dan_registry_basi_dihapus() {
    let db = db_uji();
    buat_tabel(&db);
    exec(&db, "INSERT INTO sender_key_devices
        (group_jid, device_jid, has_key, device_id, updated_at)
        VALUES ('g@g.us', '6281:5@s.whatsapp.net', 1, 1, 100)");
    exec(&db, "INSERT INTO device_registry
        (user_id, devices_json, timestamp, device_id, updated_at)
        VALUES ('6284', '[]', 100, 1, 100)");
    let r = bersihkan(&db, 100 + 31 * 86_400).await.unwrap();
    assert_eq!(r.child_basi, 1);
    assert_eq!(r.registry_basi, 1);
}
```

Helper test yang wajib dibuat: `db_uji()`, `buat_tabel()`, `exec()`, `prekey_valid_bytes()`, `tulis_prekey()`, `baca_prekey_ada()`.
`prekey_valid_bytes` membangun `PrivateKey::deserialize(&[7;32]).unwrap()`, `public = private.public_key().unwrap()`, `KeyPair::new(public, private)`, lalu `PreKeyRecord::new(1.into(), &kp).serialize().unwrap()`.

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test -p oktz-wa --lib session_cleanup -- --nocapture`
Expected: FAIL karena modul belum ada.

- [ ] **Step 3: Implement**

- `bersihkan` memanggil `oktz_store::session_db::prune_expired`; `None` → report default.
- Bagian lanjutan dijalankan `tokio::task::spawn_blocking` dengan `diesel::sqlite::SqliteConnection::establish`, `PRAGMA busy_timeout=5000`.
- `prekeys`: load `(id, key)`, decode `PreKeyRecord::deserialize`; gagal → `DELETE ... WHERE id=?`.
- `identities`: `DELETE FROM identities WHERE length(key) <> 32`.
- `sessions`: `DELETE FROM sessions WHERE length(record)=0` (hitung `sesi_kosong`).
- Orphan: load `sessions(address)` dan `device_registry(user_id, devices_json, updated_at)`; registry valid hanya jika `updated_at >= now - 7*86400` dan `devices_json` array non-kosong. Normalisasi address: buang suffix `.0`, ambil bagian sebelum `@`, ambil device setelah `:` pada bagian user. Hanya device `> 0`. Jika user ada di registry segar dan device tidak ada di daftar → hapus row `sessions` + `identities` dengan address sama (`sesi_yatim`).
- `sender_key_devices.updated_at < now - 30*86400` → hapus.
- `device_registry.updated_at < now - 30*86400` → hapus.
- `base_keys.created_at < now - 7*86400` → hapus.
- Tambah `pub mod session_cleanup;` di `lib/oktz-wa/lib.rs`.

- [ ] **Step 4: Run tests**

Run: `cargo test -p oktz-wa --lib session_cleanup -- --nocapture`
Expected: PASS semua.

- [ ] **Step 5: Commit**

```bash
git add lib/oktz-wa/session_cleanup.rs lib/oktz-wa/lib.rs
git commit -m "feat(session): bersihkan prekey rusak, sesi yatim, dan child basi"
```

---

### Task 5: Prune runtime tiap 10 menit

**Files:**
- Modify: `lib/oktz-wa/bot.rs`
- Test: `lib/oktz-wa/bot.rs`

**Interfaces:**
- Consumes: `session_cleanup::bersihkan`.
- Produces: `pub fn spawn_prune_task(store: SqliteStore, db_path: Option<PathBuf>) -> tokio::task::JoinHandle<()>`

- [ ] **Step 1: Write failing test**

```rust
#[test]
fn format_log_prune_hanya_berisi_kategori_non_nol() {
    let r = crate::session_cleanup::CleanupReport {
        msg_secrets: 2,
        sesi_yatim: 1,
        ..Default::default()
    };
    let s = format_log_prune("db.sqlite", &r);
    assert!(s.contains("msg_secrets=2"));
    assert!(s.contains("sesi_yatim=1"));
    assert!(!s.contains("prekey_rusak=0"));
}
```

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test -p oktz-wa --lib format_log_prune -- --nocapture`
Expected: FAIL karena helper belum ada.

- [ ] **Step 3: Implement**

- `spawn_prune_task` menerima `db_path`; interval 600 detik.
- Setiap tick: `delete_expired_tc_tokens` (seperti sekarang) dan bila `db_path` ada:
  `crate::session_cleanup::bersihkan(path, now_secs).await`; jika `total() > 0` log `tracing::info!(...)` lewat `format_log_prune`.
- `connect_device_with_params` memanggil `spawn_prune_task(store.clone(), Some(params.store_path.clone()))`.
- `format_log_prune` hanya menambahkan field yang > 0.

- [ ] **Step 4: Run tests**

Run: `cargo test -p oktz-wa --lib format_log_prune -- --nocapture`
Expected: PASS.

Run: `cargo check -p oktz-wa`
Expected: sukses.

- [ ] **Step 5: Commit**

```bash
git add lib/oktz-wa/bot.rs
git commit -m "feat(session): prune session otomatis tiap 10 menit"
```

---

### Task 6: `.clearsessiondb` pakai modul yang sama + UI

**Files:**
- Modify: `plugin/src/owner/clearsessiondb.rs`
- Test: `plugin/src/owner/clearsessiondb.rs`

**Interfaces:**
- Consumes: `oktz_wa::session_cleanup::{bersihkan, CleanupReport}`.
- Produces: `const ROOT_JADIBOT: &str = "storage/jadibot";`
- Produces: `fn bersih_jadibot(root: &str, now: i64) -> (usize, usize, CleanupReport)` → `(db_diproses, folder_yatim, total_report)`
- Produces: `fn buang_folder_yatim(jalur: &Path, now: i64) -> bool`

- [ ] **Step 1: Write failing tests**

```rust
#[test]
fn folder_tanpa_creds_dan_db_dihapus_hanya_jika_lama() {
    let root = scratch("yatim");
    let baru = root.join("a/1");
    let lama = root.join("a/2");
    std::fs::create_dir_all(&baru).unwrap();
    std::fs::create_dir_all(&lama).unwrap();
    assert!(!buang_folder_yatim(&baru, crate::common::now_ms() / 1000));
    let umur = std::fs::metadata(&lama).unwrap().modified().unwrap() - std::time::Duration::from_secs(7200);
    filetime_set(&lama, umur);
    assert!(buang_folder_yatim(&lama, crate::common::now_ms() / 1000));
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn creds_only_dan_pairing_inflight_tidak_dihapus() {
    let root = scratch("aman");
    let creds = root.join("b/3");
    let pairing = root.join("b/4");
    std::fs::create_dir_all(&creds).unwrap();
    std::fs::create_dir_all(&pairing).unwrap();
    std::fs::write(creds.join("creds.json"), b"x").unwrap();
    std::fs::write(pairing.join("session.db"), b"x").unwrap();
    assert!(!buang_folder_yatim(&creds, 0));
    assert!(!buang_folder_yatim(&pairing, 0));
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn balasan_memuat_kategori_baru() {
    let _g = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let d = scratch("ui");
    std::fs::write(d.join("oktz-run.db"), b"").unwrap();
    unsafe { std::env::set_var("OKTZ_DB_DIR", &d) };
    let r = clearsessiondb(ctx_of());
    unsafe { std::env::remove_var("OKTZ_DB_DIR") };
    let t = r.text_body().unwrap();
    assert!(t.contains("prekey rusak"), "{t}");
    assert!(t.contains("sesi yatim"), "{t}");
    assert!(t.contains("child basi"), "{t}");
    std::fs::remove_dir_all(&d).ok();
}
```

`filetime_set` helper:

```rust
fn filetime_set(p: &std::path::Path, t: std::time::SystemTime) {
    std::fs::File::open(p).unwrap().set_modified(t).unwrap();
}
```

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test -p oktz-plugins --lib clearsessiondb -- --nocapture`
Expected: FAIL karena helper baru belum ada.

- [ ] **Step 3: Implement**

- Ganti `prune_lokal` menjadi `bersih_db(db_path) -> Result<CleanupReport,String>` yang menjalankan `oktz_wa::session_cleanup::bersihkan` di runtime thread seperti pola lama.
- `bersih_lokal` mengembalikan `CleanupReport`.
- `bersih_jadibot` scan 2 level `storage/jadibot/<owner>/<number>`:
  - `buang_folder_yatim` bila tidak ada `creds.json` dan `session.db` dan mtime > 1 jam;
  - selain itu, jika `session.db` ada → panggil `bersih_db`, jumlahkan report.
- `clearsessiondb` memanggil `bersih_jadibot(ROOT_JADIBOT, now)` dan menambahkan baris:
  `┃ 🗃️ prekey rusak: *N*`, `sesi yatim`, `child basi`, `registry basi`, `DB jadibot: *N*`.
- Help text menyebut prekey rusak/sesi yatim dibersihkan; prekey valid tidak disentuh.

- [ ] **Step 4: Run tests**

Run: `cargo test -p oktz-plugins --lib clearsessiondb -- --nocapture`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add plugin/src/owner/clearsessiondb.rs
git commit -m "feat(clearsessiondb): bersihkan DB jadibot, prekey rusak, dan child basi"
```

---

### Task 7: Verifikasi, audit, rilis

**Files:**
- Semua file task 1-6.

- [ ] **Step 1: Format**

Run: `cargo fmt --all`
Expected: tidak ada diff format.

- [ ] **Step 2: Lint + check**

Run: `cargo clippy --release --all-targets`
Expected: tanpa warning baru.

Run: `cargo check --workspace`
Expected: sukses.

- [ ] **Step 3: Test terfokus + unit terkait**

Run: `cargo test -p oktz-wa --lib jadibot::tests session_cleanup purge_sebelum_siap`
Expected: PASS.

Run: `cargo test -p oktz-plugins --lib clearsessiondb`
Expected: PASS.

- [ ] **Step 4: Audit manual**

- Pastikan tidak ada `unwrap()` baru di jalur produksi.
- Pastikan tidak ada prekey valid dihapus massal.
- Pastikan path lama tidak menghapus `storage/jadibot` saat migrasi.
- Pastikan callback logout tidak memicu `cleanup_session` saat 401 pra-siap.
- Jalankan `git diff --check`.

- [ ] **Step 5: Commit final dan push**

```bash
git add docs/superpowers/specs/2026-12-06-jadibot-persist-cleanup-design.md \
        docs/superpowers/plans/2026-12-06-jadibot-persist-cleanup.md \
        lib plugin
git commit -m "fix(jadibot): session persisten, auto-hidup, dan cleanup aman"
git push origin HEAD
```

- [ ] **Step 6: Tag rilis**

```bash
git tag v2026.12.06
git push origin v2026.12.06
```

Verifikasi workflow release sukses dan asset `oktz-linux-x64-static` terbaru ada.
