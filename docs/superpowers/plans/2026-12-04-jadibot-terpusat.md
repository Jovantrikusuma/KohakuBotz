# Jadibot Terpusat Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Mengganti enam plugin jadibot stub dengan koneksi WhatsApp tambahan di dalam satu proses, memakai satu registry plugin dan satu `settings.json`, dengan sesi yang terpisah dan cleanup penuh saat premium habis.

**Architecture:** `oktz-wa` mendapat `JadibotManager` yang menyimpan `BotHandle`/`Arc<Client>` per nomor plus reservation dan kunci nomor tujuan. Asumsi single-connection di `oktz-wa` (env creds/settings, `LAST_STORE`, `bot_id`, scope `"main"`) dijadikan `ConnectionParams` per koneksi; jalur bot utama tetap memakai env sebagai wrapper. Pairing dijadikan API in-process; plugin memanggil manager lewat kontrak `JadibotControl` sinkron di `oktz-plugin-api`.

**Tech Stack:** Rust, Tokio (current-thread pada 1 core), whatsapp-rust/wacore, libsql/Turso, jemalloc, `oktz_plugin_api` macro.

**Spec:** `docs/superpowers/specs/2026-12-04-jadibot-terpusat-design.md`

## Global Constraints

- Panel target: **1 GB RAM / 1 core / 20 GB storage**.
- Maksimal **2 nomor per user**; limit global default **8** (env `JADIBOT_MAX_TOTAL`); `JADIBOT_MAX_PER_USER` default **2**.
- **Pengecualian:** user dengan 1 sesi boleh menambah nomor ke-2 walau global penuh; batas efektif = 2 × limit global. User dengan 0 sesi ditolak saat global penuh.
- Owner `.setjadibotlimit <n>` menang atas env; guard RSS `JADIBOT_MEM_GUARD_MB` default **700** (`0` = mati).
- Cooldown **600 detik** per pengirim (owner/partner tetap dikecualikan gate yang ada).
- Scope Turso jadibot: `main:jadibot:<owner>:<number>`; scope `main` tidak boleh tersentuh.
- Entri `jadibotSessions` ditulis hanya saat `PairSuccess`; reservation 300 detik sebelum itu.
- Satu jalur hapus penuh dipakai bersama: `logout()` → stop → hapus lokal → `delete_session_state(scope)` → hapus entri.
- Tanpa dependency baru; `cargo fmt`, `cargo clippy --release --all-targets`, `cargo check`.
- Identitas commit `OktzO <oktznih@outlook.com>` (author & committer); hooks `.githooks`.

## Review Focus

- Pairing ditolak WA (`CodeAlreadyOutstanding`, `rate-overlimit`/429) → user harus menerima pesan jelas, bukan error mentah. Test: Task 8 `kode_429_diterjemahkan`.
- Premium habis saat booking masih berjalan → reservation dilepas dan tidak ada entri setengah jadi. Test: Task 6 `expired_saat_reservation_dilepas`.
- `logout()` gagal/ offline → lokal + Turso tetap terhapus, cleanup tidak gagal. Test: Task 5 `logout_gagal_tetap_hapus`.
- Restart dengan entri tersimpan → tetap hitung slot, status `offline`, tidak mengarang online. Test: Task 7 `entri_tanpa_runtime_offline`.
- Scope `main` bot utama tidak pernah terhapus, termasuk saat `.clearsession`. Test: Task 5 `scope_main_utuh`.

---

### Task 1: `ConnectionParams` — lepas asumsi single-connection

**Files:**
- Modify: `lib/oktz-wa/bot.rs` (`connect_device`, `snapshot_session_to_turso`)
- Modify: `lib/oktz-wa/pairing_run.rs` (`PurgePlan` call site)
- Test: `lib/oktz-wa/bot.rs` modul test yang sudah ada

**Interfaces:**
- Produces: `oktz_wa::ConnectionParams { creds_path: PathBuf, settings_path: PathBuf, store_path: PathBuf, bot_id: String, session_scope: String }`, `impl ConnectionParams { pub fn from_env() -> anyhow::Result<Self> }`, `pub async fn connect_device_with_params<F, Fut>(params: &ConnectionParams, store: SqliteStore, on_ready: F) -> anyhow::Result<BotHandle>` (bound `F` sama seperti `connect_device`), `pub async fn snapshot_session_to_turso_with(store: &TursoStore, conn: &libsql::Connection, db_path: &Path, creds_path: &Path, scope: &str) -> anyhow::Result<bool>`.
- Consumes: `wiring_from_with_config` (`bot.rs:326`), `PurgePlan::new` (`pairing_run.rs:316`), `oktz_store::turso::{put_session_state, gzip_b64}`.

- [ ] **Step 1: Tulis test gagal** di `bot.rs`:

```rust
#[test]
fn snapshot_memakai_scope_dari_param() {
    // libsql :memory: + ensure_tables + db sqlite temp + creds.json + <db>.ident
    // sidik creds == isi marker
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    rt.block_on(async {
        assert!(snapshot_session_to_turso_with(&store, &conn, &db, &creds, "main:jadibot:6281:6282").await.unwrap());
        let row = get_session_state(&conn, "main:jadibot:6281:6282").await.unwrap().unwrap();
        assert!(!row.db.is_empty());
        assert!(get_session_state(&conn, "main").await.unwrap().is_none());
    });
}
```

- [ ] **Step 2: Jalankan test, pastikan FAIL** (`snapshot_session_to_turso_with` belum ada).
  Run: `cargo test -p oktz-wa snapshot_memakai_scope_dari_param`

- [ ] **Step 3: Implementasi.** Pindahkan isi `snapshot_session_to_turso` ke `snapshot_session_to_turso_with`; wrapper lama memanggilnya dengan `resolve_creds_path(None, Env::get(CREDS_ENV))` dan `"main"`. Tambah `ConnectionParams::from_env()` (memanggil `Config::load()` — wajib dipanggil sebelum task/thread dibuat). Pindahkan isi `connect_device` ke `connect_device_with_params`, ganti: `load_guard_creds(Some(creds_path))`, `settings_path` dari `params.settings_path`, `bot_id_from(&params.creds_path)`, `PurgePlan::new(Some(store_path), Some(creds_path))`, dan `snapshot_session_to_turso_with(..., &params.session_scope)` di wiring. `connect_device` tetap membangun params dari env lalu delegate.

- [ ] **Step 4: Jalankan test, pastikan PASS** + regresi `cargo test -p oktz-wa bot::tests`.

- [ ] **Step 5: Commit** `refactor(wa): parameterize koneksi per jadibot`.

---

### Task 2: `Ctx.bot_number` dan `Sock.kirim_ke`

**Files:**
- Modify: `lib/oktz-plugin-api/registry.rs` (`Ctx`, `PluginCtxSource` tidak di sini — ada di `pipeline.rs`)
- Modify: `lib/oktz-plugin-api/sock.rs` (`trait Sock`, `SockMati`)
- Modify: `lib/oktz-wa/pipeline.rs` (`PluginCtxSource`, `fill`, `Pipeline::new`)
- Modify: `lib/oktz-wa/sock_client.rs` (`SockKlien`)
- Test: `lib/oktz-wa/pipeline.rs`, `lib/oktz-plugin-api/sock.rs`

**Interfaces:**
- Produces: `Ctx::bot_number: String`; `Sock::kirim_ke(&self, jid: &str, teks: &str) -> Result<(), SockError>` dengan implementasi **default** yang mengembalikan error (supaya `SockMati` dan implementor lain tidak pecah); `SockKlien` mengirim `Message::text(teks)` ke JID itu lewat `client.send(SendRequest::new(...))`.
- Consumes: `Pipeline::bot_id` (`pipeline.rs:4257`), `PluginCtxSource::fill` (`pipeline.rs:4046`).

- [ ] **Step 1: Test gagal** di `pipeline.rs`:

```rust
#[test]
fn fill_meneruskan_bot_number_ke_ctx() {
    let mut src = plugin_src_with("{}");
    src.bot_number = "628900@s.whatsapp.net".into();
    let mut c = Ctx::default();
    src.fill(&mut c);
    assert_eq!(c.bot_number, "628900@s.whatsapp.net");
}
```
  dan di `sock.rs`:
```rust
#[test]
fn sock_mati_kirim_ke_selalu_error() {
    assert!(SockMati.kirim_ke("6281@s.whatsapp.net", "halo").is_err());
}
```

- [ ] **Step 2: Jalankan, pastikan FAIL** (field/method belum ada).

- [ ] **Step 3: Implementasi.** Tambah field ke `Ctx` (default `String::new()`), field `bot_number` ke `PluginCtxSource`, isi dari `bot_id` di `Pipeline::new`, dan `ctx.bot_number = self.bot_number.clone()` di `fill`. Tambah method default `kirim_ke` di `Sock`; override di `SockKlien` memakai jembatan bridge yang sama dengan method kirim lain di file itu.

- [ ] **Step 4: Jalankan, pastikan PASS** + `cargo check -p oktz-plugin-api`.

- [ ] **Step 5: Commit** `feat(api): bot_number dan kirim_ke untuk jadibot`.

---

### Task 3: Pairing in-process

**Files:**
- Modify: `lib/oktz-wa/pairing_run.rs`
- Test: `lib/oktz-wa/pairing_run.rs`

**Interfaces:**
- Produces: `pub enum PairEvent { Code { code: String, timeout_secs: u64 }, Paired { jid: String, lid: String }, Failed(String) }`; `pub(crate) fn event_ke_pair_event(event: &Event, phone: &str) -> Option<PairEvent>`; `pub async fn pair_code_session(params: &ConnectionParams, phone: &str, code: &str) -> anyhow::Result<(std::sync::mpsc::Receiver<PairEvent>, BotHandle)>`; `pub async fn ekspor_creds_ke(params: &ConnectionParams, store: &SqliteStore)`.
- Consumes: `ConnectionParams` (Task 1), `Bot::builder().on_event_for(...)` (`pairing_run.rs:877`), `client.wait_for_socket_ready`, `client.pair_with_code` dengan `custom_code: Some(code.to_string())` (`pairing_run.rs:945`).

- [ ] **Step 1: Test gagal** (pure mapping, tanpa jaringan):

```rust
#[test]
fn event_pairing_code_jadi_pair_event() {
    let e = Event::PairingCode(/* dibangun dengan code "OKTZZLAH", timeout 300s */);
    assert_eq!(event_ke_pair_event(&e, "6281"), Some(PairEvent::Code {
        code: "OKTZZLAH".into(), timeout_secs: 300,
    }));
}
#[test]
fn event_pair_error_jadi_pair_event_failed() { /* ... */ }
```

- [ ] **Step 2: Jalankan, pastikan FAIL.**

- [ ] **Step 3: Implementasi.** Ekstrak mapping event dari closure `pair_code_flow` ke `event_ke_pair_event`. `pair_code_session` membuat `fresh_store(&params.store_path)`, memasang event handler yang mengirim `PairEvent` ke channel, `bot.spawn()`, `wait_for_socket_ready`, lalu `client.pair_with_code` dengan `custom_code` dari argumen (bukan env). `pair_code_flow` tetap ada untuk CLI: memanggil session dengan kode `OKTZ_PAIRING_CODE` atau `OKTZZLAH`, menunggu receiver, ekspor creds ke `params.creds_path` saat `Paired`, abort handle, dan mencetak JSON yang sama seperti sekarang (termasuk pesan 429). `ekspor_creds_ke` menggantikan `ekspor_creds_setelah_paired` yang membaca env.

- [ ] **Step 4: PASS** + `cargo test -p oktz-wa pairing_run::tests`.

- [ ] **Step 5: Commit** `feat(wa): pairing jadibot tanpa stdout`.

---

### Task 4: `JadibotManager` — limit, reservation, kunci nomor

**Files:**
- Create: `lib/oktz-wa/jadibot.rs`
- Modify: `lib/oktz-wa/lib.rs` (`pub mod jadibot`)
- Test: `lib/oktz-wa/jadibot.rs`

**Interfaces:**
- Produces:
```rust
pub enum Penolakan { LimitGlobal, LimitPerUser, NomorBentrok, BukanPremium }
pub struct InfoJadibot { pub owner: String, pub number: String, pub scope: String, pub online: bool, pub uptime_secs: u64 }
pub struct JadibotManager { /* private */ }
impl JadibotManager {
    pub fn baru(ctx: Arc<crate::pipeline::StoreContext>, turso: Option<oktz_store::turso::TursoStore>) -> Self;
    pub fn set_limit_total(&self, n: usize);
    pub fn limit_total(&self) -> usize;
    pub fn reserve(&self, owner: &str, number: &str) -> Result<(), Penolakan>;
    pub fn lepas_reservation(&self, owner: &str, number: &str);
    pub fn info(&self, owner: Option<&str>) -> Vec<InfoJadibot>;
}
pub fn pasang_manager(m: Arc<JadibotManager>);
pub fn manager() -> Option<&'static Arc<JadibotManager>>;
```
- Consumes: `oktz_store::turso::TursoStore`, `crate::pipeline::StoreContext`, env `JADIBOT_MAX_TOTAL` / `JADIBOT_MAX_PER_USER`, `settings.jadibotLimits.total`.

- [ ] **Step 1: Test gagal** — empat test:

```rust
#[test] fn user_pertama_ditolak_saat_global_penuh() { /* set_limit_total(1); reserve("6281","6282") Ok; reserve("6282","6283") Err(LimitGlobal) */ }
#[test] fn user_satu_sesi_boleh_nomor_kedua_saat_global_penuh() { /* reserve("6281","6282") Ok; reserve("6281","6283") Ok */ }
#[test] fn user_tiga_sesi_ditolak() { /* dua reserve Ok; ketiga Err(LimitPerUser) */ }
#[test] fn nomor_sama_ditolak() { /* reserve("6281","6282") Ok; reserve("6282","6282") Err(NomorBentrok) */ }
```

- [ ] **Step 2: Jalankan, pastikan FAIL.**

- [ ] **Step 3: Implementasi.** `HashMap` reservation keyed `owner:number`, `HashSet` target lock keyed `number`, `Mutex`. Di `reserve`: cek dulu `target_locks` → cek 2/owner → cek global hanya kalau owner belum punya sesi/reservasi (pengecualian nomor ke-2) → masukkan keduanya dengan `Instant` kedaluwarsa 300 detik. `info` membaca entri runtime (Task 5) dan mengembalikan `online = handle.is_some()`, uptime dari `Instant::elapsed()`. `pasang_manager`/`manager` pakai `OnceLock`.

- [ ] **Step 4: PASS** + `cargo test -p oktz-wa jadibot::tests`.

- [ ] **Step 5: Commit** `feat(jadibot): manager limit dan reservation`.

---

### Task 5: Jalur hapus penuh + start koneksi

**Files:**
- Modify: `lib/oktz-wa/jadibot.rs`
- Test: `lib/oktz-wa/jadibot.rs`

**Interfaces:**
- Produces: `impl JadibotManager { pub fn start(&self, owner: &str, number: &str, code: &str) -> Result<String, Penolakan>; pub async fn cleanup_session(&self, scope: &str) -> anyhow::Result<bool>; }` (`start` memanggil `reserve`, menunggu `PairEvent::Code`, dan mengembalikan kode itu) dan `pub fn scope_jadibot(owner: &str, number: &str) -> String`, `pub fn path_jadibot(owner: &str, number: &str) -> PathBuf`.
- Consumes: `pair_code_session` (Task 3), `connect_device_with_params` (Task 1), `TursoStore::delete_session_state`, `Mutation::SetSetting`, `StoreContext::apply`.

- [ ] **Step 1: Test gagal** — tiga test dengan Turso `:memory:` dan folder temp:

```rust
#[tokio::test] async fn scope_main_utuh() {
    // put_session_state("main"), put_session_state("main:jadibot:6281:6282")
    // cleanup_session("main:jadibot:6281:6282")
    assert!(get_session_state(&conn,"main").await.unwrap().is_some());
    assert!(get_session_state(&conn,"main:jadibot:6281:6282").await.unwrap().is_none());
    assert!(!Path::new(&path_jadibot("6281","6282")).exists());
}
#[tokio::test] async fn logout_gagal_tetap_hapus() { /* client logout di-stub error; tetap hapus lokal + scope + entri */ }
```

- [ ] **Step 2: Jalankan, pastikan FAIL.**

- [ ] **Step 3: Implementasi.** `start` memanggil `reserve`, `pair_code_session`, lalu spawn task yang: (a) meneruskan `PairEvent::Code` ke channel yang dibaca plugin, (b) saat `Paired` membangun `ConnectionParams` dari `path_jadibot`, `connect_device_with_params`, menyimpan entri ke `jadibotSessions` via `Mutation::SetSetting`, dan `online = true`, (c) saat `Failed` memanggil `lepas_reservation` + hapus artefak. `cleanup_session` urutannya persis: `client.logout()` best-effort → `handle.shutdown()`/abort → `remove_dir_all(path)` → `delete_session_state(scope)` → `SetSetting` hapus entri → lepas lock nomor. `scope_jadibot` = `format!("main:jadibot:{owner}:{number}")`; `path_jadibot` = `database/wa/jadibot/<owner>/<number>`.

- [ ] **Step 4: PASS** + `cargo test -p oktz-wa jadibot::tests`.

- [ ] **Step 5: Commit** `feat(jadibot): start dan cleanup penuh sesi`.

---

### Task 6: Hook expiry + guard memori

**Files:**
- Modify: `lib/oktz-wa/pipeline.rs` (`sweep_expired_status`, `PipelineWiring`)
- Modify: `lib/oktz-wa/jadibot.rs`
- Test: `lib/oktz-wa/pipeline.rs`, `lib/oktz-wa/jadibot.rs`

**Interfaces:**
- Produces: `Pipeline::with_jadibot_manager(self, Option<Arc<JadibotManager>>)`, `impl JadibotManager { pub async fn cleanup_expired(&self, ids: &[String]) -> anyhow::Result<usize>; pub async fn jaga_memori(&self) }`.
- Consumes: `inherited` di `sweep_expired_status` (`pipeline.rs:4549`), `rss::current_kb()`.

- [ ] **Step 1: Test gagal:**

```rust
#[tokio::test] async fn expired_saat_reservation_dilepas() {
    // reserve("6281","6282"), cleanup_expired(&["6281".into()])
    assert_eq!(manager.info(Some("6281")).len(), 0);
    manager.reserve("6281","6283").unwrap(); // slot dilepas
}
#[test] fn owner_partner_tidak_terkena_cleanup() {
    // id masuk `inherited` → tidak dikirim ke cleanup_expired
}
```

- [ ] **Step 2: Jalankan, pastikan FAIL.**

- [ ] **Step 3: Implementasi.** Di akhir `sweep_expired_status`, hitung `untuk_dihapus = premium_expired + partner_expired - inherited` dan panggil `manager.cleanup_expired(&untuk_dihapus)` (spawn task, bukan blocking). `PipelineWiring` menyimpan `Option<Arc<JadibotManager>>`, diisi hanya untuk koneksi utama lewat `Pipeline::with_jadibot_manager`. `jaga_memori` di-spawn sekali oleh manager: tiap 60 detik baca `rss::current_kb()`, kalau `> JADIBOT_MEM_GUARD_MB` (0 = mati), `cleanup_session` pada sesi dengan `last_activity` tertua, satu per tick.

- [ ] **Step 4: PASS** + regresi `cargo test -p oktz-wa sweep_expired`.

- [ ] **Step 5: Commit** `feat(jadibot): cleanup expiry dan guard RAM`.

---

### Task 7: Kontrak `JadibotControl` di plugin API

**Files:**
- Create: `lib/oktz-plugin-api/jadibot.rs`
- Modify: `lib/oktz-plugin-api/lib.rs`, `lib/oktz-plugin-api/registry.rs` (`Ctx::jadibot`), `lib/oktz-wa/pipeline.rs` (`PluginCtxSource::fill`)
- Test: `lib/oktz-plugin-api/jadibot.rs`, `lib/oktz-wa/pipeline.rs`

**Interfaces:**
- Produces: `pub struct InfoJadibot { pub owner: String, pub number: String, pub scope: String, pub online: bool, pub uptime_secs: u64 }` (field identik dengan `oktz_wa::jadibot::InfoJadibot` dari Task 4, dikonversi di implementor); `pub trait JadibotControl: Send + Sync + Debug { fn jadibot_start(&self, owner:&str, number:&str, code:&str) -> Result<String, String>; fn jadibot_info(&self, owner:Option<&str>) -> Vec<InfoJadibot>; fn jadibot_set_limit(&self, n:usize); fn jadibot_stop(&self, scope:&str) -> Result<(), String>; fn jadibot_scopes(&self, owner:&str) -> Vec<String>; }`; `pub struct JadibotMati`; `Ctx::jadibot() -> &dyn JadibotControl`.
- Consumes: `JadibotManager` (Task 4/5/6), pola `SockMati` (`sock.rs:174`).

- [ ] **Step 1: Test gagal:**

```rust
#[test] fn jadibot_mati_selalu_error() {
    let api = JadibotMati;
    assert!(api.jadibot_start("6281","6282","OKTZZLAH").is_err());
    assert!(api.jadibot_stop("main:jadibot:6281:6282").is_err());
}
#[test] fn fill_meneruskan_jadibot_control() { /* Ctx::default().jadibot() adalah JadibotMati; setelah fill dari pipeline utama bukan lagi JadibotMati */ }
```

- [ ] **Step 2: Jalankan, pastikan FAIL.**

- [ ] **Step 3: Implementasi.** Definisikan trait + `JadibotMati` (default error). Tambah field `jadibot: Arc<dyn JadibotControl>` ke `Ctx` dan `PluginCtxSource`, `ctx.jadibot()` accessor, dan implementasi nyata di `oktz-wa` yang memanggil `manager()` lewat `bridge` (sinkron, sama seperti `SockKlien`). `jadibot_start` mengembalikan kode pairing yang diterima dari channel `PairEvent::Code`.

- [ ] **Step 4: PASS** + `cargo check -p oktz-plugin-api -p oktz-wa`.

- [ ] **Step 5: Commit** `feat(api): JadibotControl untuk plugin`.

---

### Task 8: Plugin `.jadibot`, `.infojadibot`, `.setjadibotlimit`, stop/delete

**Files:**
- Create: `plugin/src/main/jadibot.rs` (ganti isi), `plugin/src/main/infojadibot.rs`, `plugin/src/owner/setjadibotlimit.rs`
- Modify: `plugin/src/main/mod.rs`, `plugin/src/main/stopjadibot.rs`, `plugin/src/owner/{listjadibot,listjadibotaktif,stopalljadibot,stopdandeletejadibot}.rs`, `plugin/src/main/menu.rs`
- Test: tiap file plugin (pola `#[cfg(test)] mod tests` yang ada)

**Interfaces:**
- Consumes: `JadibotControl` dan `ctx.sock().kirim_ke(...)` (Task 7, Task 2).

- [ ] **Step 1: Test gagal** — satu test per plugin:

```rust
// jadibot.rs
assert!(p.meta.is_premium); assert_eq!(p.meta.cooldown, 600);
// .jadibot tanpa argumen → jadibot_start(sender, sender, kode) dan balas kode
// .jadibot 6282 → kirim_ke("6282", kode)
#[test] fn kode_429_diterjemahkan() { /* PairEvent::Failed("rate-overlimit") → teks mengandung "Tunggu" */ }
// infojadibot.rs: entri tanpa runtime tampil "offline", bukan online
// stopjadibot.rs: memanggil jadibot_stop untuk SEMUA scope milik sender
// setjadibotlimit.rs: is_owner=true, Mutation::SetSetting jadibotLimits.total
```

- [ ] **Step 2: Jalankan, pastikan FAIL.**

- [ ] **Step 3: Implementasi.** Daftarkan modul di `main/mod.rs` dan `owner/mod.rs`; hapus semua teks "Keterbatasan" dari stub jadibot; `.stopalljadibot` dan `.stopdandeletejadibot` memakai `jadibot_stop` dengan resolusi target `ekstrak_target` (`addprem.rs:25`); tambah command ke `common.rs` bila perlu; update `menu.rs`.

- [ ] **Step 4: PASS** + `cargo test -p oktz-plugins`.

- [ ] **Step 5: Commit** `feat(jadibot): command jadibot, info, limit, stop`.

---

### Task 9: Verifikasi akhir

**Files:**
- Modify: `README.md` (batas yang diketahui: jadibot kini aktif), `.env.example` (`JADIBOT_MAX_TOTAL`, `JADIBOT_MAX_PER_USER`, `JADIBOT_MEM_GUARD_MB`)
- Test: seluruh workspace

- [ ] **Step 1:** `cargo fmt --all`
- [ ] **Step 2:** `cargo clippy --release --all-targets` — harus bersih.
- [ ] **Step 3:** `cargo check --workspace`
- [ ] **Step 4:** `cargo test --workspace` (CI menjalankan ini juga).
- [ ] **Step 5:** Bandingkan `rss_kb` log `CONNECTED` sebelum/sesudah 8 dan 16 sesi; pastikan di bawah 700 MB.
- [ ] **Step 6:** Commit `docs: jadibot terpusat dan env limit`.
