# Jadibot Kode 5 Menit + Notif Gagal + Tombol Batal — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Kode pairing `.jadibot` kedaluwarsa tepat 5 menit dengan notif gagal, pairing yang gagal connect di-logout dan dibersihkan, dan balasan `.jadibot` punya tombol batal.

**Architecture:** Manager menyimpan pengirim notif (`chat` + `Arc<dyn Notifier>`) di state pairing. Task pairing yang sudah ada menangani deadline, notif, dan pembersihan; tidak ada task baru per sesi. `.bataljadibot` memakai `cleanup_session` yang sudah ada.

**Tech Stack:** Rust, `oktz-wa`, `oktz-plugin-api`, `oktz-plugins`, tokio, Turso (libsql).

**Spec:** `docs/superpowers/specs/2026-12-05-jadibot-kode-kedaluwarsa-design.md`

## Global Constraints

- Panel 1 GB RAM / 1 core; tanpa dependency baru; tanpa task baru per sesi.
- `KODE_TTL` tepat 300 detik; `RESERVATION_TTL` 330 detik.
- Notif hanya ke chat tempat `.jadibot` diketik.
- Scope `main` tidak boleh tersentuh.
- `cargo fmt`, `cargo clippy --release --all-targets`, `cargo check`, `cargo test --workspace`.
- Identitas commit `OktzO <oktznih@outlook.com>` (author & committer), hooks `.githooks`.
- Build lokal: `CARGO_TARGET_DIR=/data/home/oktz-rs/target CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_INCREMENTAL=0`.

## Review Focus

1. Kode kedaluwarsa lalu user memasukkan kode telat: event `Paired` setelah pairing dihapus tidak boleh membuat sesi/entri baru. Test di Task 2 (`paired_setelah_kedaluwarsa_diabaikan`).
2. Batal saat pairing berjalan: tidak ada notif gagal, kunci nomor bebas, folder hilang. Test di Task 2 (`cleanup_pairing_tanpa_notif`).
3. Notif gagal kirim (socket mati): cleanup tetap selesai. Test di Task 3 (`gagal_koneksi_tetap_bersih_saat_notif_gagal`).
4. `.bataljadibot` untuk nomor tanpa pairing: `Ok(false)`, pesan jelas, tidak panik. Test di Task 4 (`batal_tanpa_pairing_memberi_pesan_jelas`).
5. Kode tidak bocor di balasan ke peminta saat `.jadibot <nomor>`: test di Task 4 (`target_reply_tanpa_kode_dan_ada_tombol`).

---

### Task 1: Kontrak `JadibotControl` (chat + socket + cancel)

**Files:**
- Modify: `lib/oktz-plugin-api/jadibot.rs`
- Modify: `lib/oktz-wa/jadibot.rs` (`JadibotManager`, `JadibotApi`)
- Modify: `plugin/src/main/jadibot.rs` (call site)
- Modify: `plugin/src/test_jadibot.rs` (stub)
- Test: `lib/oktz-plugin-api/jadibot.rs`, `lib/oktz-wa/jadibot.rs` (mod tests), `plugin/src/main/jadibot.rs` (mod tests)

**Interfaces:**
- Consumes: `Ctx.chat: String`, `Ctx.sock: Arc<dyn Sock>`; `JadibotManager::cleanup_session(&self, scope: &str) -> anyhow::Result<bool>`.
- Produces:
  - `fn jadibot_start(&self, owner: &str, number: &str, code: &str, chat: &str, sock: Arc<dyn crate::sock::Sock>) -> Result<String, String>`
  - `fn jadibot_cancel(&self, owner: &str, number: &str) -> Result<bool, String>`
  - `pub async fn JadibotManager::cancel(&self, owner: &str, number: &str) -> anyhow::Result<bool>`

- [ ] **Step 1: Write the failing tests**

In `lib/oktz-plugin-api/jadibot.rs` extend `jadibot_mati_selalu_error` (tambah `use crate::sock::SockMati;` di mod tests):

```rust
assert!(api.jadibot_start("6281", "6282", "OKTZZLAH", "6281@s.whatsapp.net", Arc::new(SockMati)).is_err());
assert!(api.jadibot_cancel("6281", "6282").is_err());
```

In `lib/oktz-wa/jadibot.rs` mod tests:

```rust
#[tokio::test]
async fn cancel_tanpa_sesi_mengembalikan_false() {
    let m = manager_dengan_limit(8);
    assert!(!m.cancel("6281", "6282").await.unwrap());
}
```

- [ ] **Step 2: Run tests to verify they fail**

Run:
`cargo test -p oktz-plugin-api jadibot_mati_selalu_error` dan `cargo test -p oktz-wa --lib cancel_tanpa_sesi`
Expected: compile error `no method named jadibot_cancel` / `cancel`.

- [ ] **Step 3: Implement the signature changes**

`lib/oktz-plugin-api/jadibot.rs`: tambah `use std::sync::Arc;`, ubah trait seperti Interfaces, `JadibotMati` mengembalikan Err untuk `jadibot_start` (dengan parameter baru) dan `jadibot_cancel`.

`lib/oktz-wa/jadibot.rs`:

```rust
impl JadibotManager {
    pub async fn cancel(&self, owner: &str, number: &str) -> anyhow::Result<bool> {
        self.cleanup_session(&scope_jadibot(owner, number)).await
    }
}
```

`JadibotApi::jadibot_start` menerima `_chat`, `_sock` (dipakai di Task 2), delegasi manager tetap. `jadibot_cancel` memakai `crate::bridge::blokir(self.manager.cancel(owner, number))`.

`plugin/src/main/jadibot.rs` mengirim `&ctx.chat, Arc::clone(&ctx.sock)`.

`plugin/src/test_jadibot.rs`: `StubJadibot::jadibot_start` menerima `_chat`, `_sock`; tambah `dibatalkan: Mutex<Vec<(String, String)>>`, `hasil_cancel: Mutex<Result<bool, String>>` default `Ok(true)`, dan implementasi `jadibot_cancel`.

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test -p oktz-plugin-api jadibot` dan `cargo test -p oktz-wa --lib cancel_tanpa_sesi`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add lib/oktz-plugin-api/jadibot.rs lib/oktz-wa/jadibot.rs plugin/src/main/jadibot.rs plugin/src/test_jadibot.rs
git commit -m "feat(api): jadibot_start chat/sock dan jadibot_cancel"
```

---

### Task 2: Deadline 300 detik + notif kedaluwarsa/gagal

**Files:**
- Modify: `lib/oktz-wa/jadibot.rs`
- Test: `lib/oktz-wa/jadibot.rs` (mod tests)

**Interfaces:**
- Consumes: `jadibot_start(..., chat, sock)` dari Task 1.
- Produces:
  - `pub const KODE_TTL: Duration = Duration::from_secs(300);`
  - `pub const RESERVATION_TTL: Duration = Duration::from_secs(330);`
  - `pub trait Notifier: Send + Sync + std::fmt::Debug { fn kirim(&self, chat: &str, teks: &str) -> Result<(), String>; }`
  - `pub struct Notif { pub chat: String, pub pengirim: Arc<dyn Notifier> }`
  - `pub fn JadibotManager::start(&self, owner: &str, number: &str, code: &str, notif: Notif) -> Result<String, Penolakan>`

- [ ] **Step 1: Write the failing tests**

Helper di mod tests:

```rust
#[derive(Debug, Default)]
struct NotifUji(Mutex<Vec<(String, String)>>);

impl Notifier for NotifUji {
    fn kirim(&self, chat: &str, teks: &str) -> Result<(), String> {
        self.0.lock().unwrap().push((chat.into(), teks.into()));
        Ok(())
    }
}

fn notif_uji() -> (Notif, Arc<NotifUji>) {
    let u = Arc::new(NotifUji::default());
    (Notif { chat: "6281@s.whatsapp.net".into(), pengirim: u.clone() }, u)
}
```

Tests:

```rust
#[test]
fn kode_berlaku_lima_menit() {
    assert_eq!(KODE_TTL, Duration::from_secs(300));
    assert!(RESERVATION_TTL > KODE_TTL);
}

#[tokio::test]
async fn kedaluwarsa_mengirim_notif_dan_bersih() {
    let m = Arc::new(manager_dengan_limit(8));
    let (owner, number) = nomor_unik();
    let scope = scope_jadibot(&owner, &number);
    let dir = path_jadibot(&owner, &number);
    std::fs::create_dir_all(&dir).unwrap();
    let (notif, uji) = notif_uji();
    {
        let mut st = m.state.lock().unwrap();
        st.reservasi.insert(format!("{owner}:{number}"), (Instant::now(), 5));
        st.kunci_nomor.insert(number.clone(), (Instant::now(), 5));
        st.pairing.insert(format!("{owner}:{number}"), Pairing {
            generation: 5,
            cancelled: Arc::new(AtomicBool::new(false)),
            handle: tokio::spawn(std::future::pending::<()>()),
            notif: notif.clone(),
        });
    }
    let (tx, rx) = std::sync::mpsc::channel();
    let inti = Inti { ctx: m.ctx.clone(), state: m.state.clone(), tulis: m.tulis.clone() };
    tokio::time::timeout(
        Duration::from_secs(2),
        proses_pairing(inti, owner.clone(), number.clone(), rx, None,
            Duration::from_millis(20), 5, Arc::new(AtomicBool::new(false)), notif),
    ).await.expect("pairing harus selesai");
    drop(tx);
    assert!(uji.0.lock().unwrap()[0].1.contains("kedaluwarsa"));
    assert!(!dir.exists());
}

#[tokio::test]
async fn cleanup_pairing_tanpa_notif() {
    let m = manager_dengan_limit(8);
    let (notif, uji) = notif_uji();
    let handle = tokio::spawn(std::future::pending::<()>());
    {
        let mut st = m.state.lock().unwrap();
        st.reservasi.insert("6281:6282".into(), (Instant::now(), 7));
        st.kunci_nomor.insert("6282".into(), (Instant::now(), 7));
        st.pairing.insert("6281:6282".into(), Pairing {
            generation: 7,
            cancelled: Arc::new(AtomicBool::new(false)),
            handle,
            notif,
        });
    }
    assert!(m.cleanup_session("main:jadibot:6281:6282").await.unwrap());
    assert!(uji.0.lock().unwrap().is_empty());
}

#[tokio::test]
async fn paired_setelah_kedaluwarsa_diabaikan() {
    let m = manager_dengan_limit(8);
    let inti = Inti { ctx: m.ctx.clone(), state: m.state.clone(), tulis: m.tulis.clone() };
    let (notif, _uji) = notif_uji();
    let (tx, rx) = std::sync::mpsc::channel();
    tx.send(crate::pairing_run::PairEvent::Paired {
        jid: "6282@s.whatsapp.net".into(), lid: "x".into(),
    }).unwrap();
    let _ = selesaikan_pairing(&inti, "6281", "6282", None, 9).await;
    assert!(m.state.lock().unwrap().aktif.is_empty());
    drop(notif);
}
```

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test -p oktz-wa --lib kode_berlaku_lima_menit kedaluwarsa_mengirim_notif cleanup_pairing_tanpa_notif`
Expected: compile error (Notifier/Notif/parameter baru belum ada).

- [ ] **Step 3: Implement constants, notifier, notif di pairing**

- `KODE_TTL = 300s`; `RESERVATION_TTL = 330s`.
- `proses_pairing` menerima `notif: Option<Notif>`; `Pairing` menyimpan `notif: Notif` (bukan Option; `start` selalu punya).
- Deadline `batas` dari `start` selalu `KODE_TTL`; `timeout_secs` diabaikan (`_timeout_secs`).
- `gagal_pairing` jadi async, menerima `alasan: &str` + `notif: &Notif`; kirim notif hanya kalau pairing tidak dibatalkan.
- Helper:

```rust
async fn kirim_notif(notif: &Notif, teks: String) {
    let pengirim = Arc::clone(&notif.pengirim);
    let chat = notif.chat.clone();
    let hasil = tokio::task::spawn_blocking(move || pengirim.kirim(&chat, &teks)).await;
    if let Ok(Err(e)) | Err(e) = hasil {
        tracing::warn!(error = %e, "gagal kirim notif jadibot");
    }
}
```

- `SockNotifier(Arc<dyn oktz_plugin_api::Sock>)` implements `Notifier` via `kirim_ke`. `JadibotApi::jadibot_start` membangun `Notif { chat: chat.into(), pengirim: Arc::new(SockNotifier(sock)) }`.
- `cleanup_session` mengisi `Pairing.notif` tidak berubah; tidak ada notif di jalur cleanup manual.
- Test lama yang membangun `Pairing` literal ditambah `notif: notif_uji().0`.

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test -p oktz-wa --lib jadibot`
Expected: PASS (termasuk `kode_berlaku_lima_menit`, `kedaluwarsa_mengirim_notif_dan_bersih`, `cleanup_pairing_tanpa_notif`, `paired_setelah_kedaluwarsa_diabaikan`).

- [ ] **Step 5: Commit**

```bash
git add lib/oktz-wa/jadibot.rs
git commit -m "feat(jadibot): kode 5 menit dan notif gagal"
```

---

### Task 3: Gagal connect awal → logout + hapus + notif

**Files:**
- Modify: `lib/oktz-wa/jadibot.rs`
- Test: `lib/oktz-wa/jadibot.rs` (mod tests)

**Interfaces:**
- Consumes: `Notif`, `kirim_notif`, `Inti` dari Task 2; `crate::bot::OpsPenutup`.
- Produces:
  - `pub const KONEKSI_TTL: Duration = Duration::from_secs(60);`
  - `Inti` mendapat field `turso: Option<TursoStore>`.
  - `async fn Inti::gagal_koneksi(&self, owner: &str, number: &str, generation: u64, client: Option<Arc<Client>>, handle: Option<BotHandle>, ops: Option<crate::bot::OpsPenutup>, notif: &Notif)`.

- [ ] **Step 1: Write the failing test**

```rust
#[tokio::test]
async fn gagal_koneksi_bersih_dan_notif() {
    let (m, conn) = manager_dengan_turso().await;
    let turso = m.turso.clone().unwrap();
    let (owner, number) = nomor_unik();
    let scope = scope_jadibot(&owner, &number);
    let dir = path_jadibot(&owner, &number);
    std::fs::create_dir_all(&dir).unwrap();
    turso.put_session_state(&conn, &scope, "c", "d", "s").await.unwrap();
    m.ctx.apply(&[oktz_plugin_api::Mutation::SetSetting {
        key: "jadibotSessions".into(),
        value: json!([{"owner": owner, "number": number, "scope": scope}]),
    }], 1).unwrap();

    let inti = Inti { ctx: m.ctx.clone(), state: m.state.clone(), tulis: m.tulis.clone(), turso: m.turso.clone() };
    let (notif, uji) = notif_uji();
    inti.gagal_koneksi(&owner, &number, 3, None, None, None, &notif).await;

    assert!(uji.0.lock().unwrap()[0].1.contains("koneksi awal gagal"));
    assert!(!dir.exists());
    assert!(turso.get_session_state(&conn, &scope).await.unwrap().is_none());
    assert_eq!(m.ctx.settings_entry()["jadibotSessions"], json!([]));
}

#[tokio::test]
async fn gagal_koneksi_tetap_bersih_saat_notif_gagal() {
    #[derive(Debug)] struct NotifGagal;
    impl Notifier for NotifGagal {
        fn kirim(&self, _chat: &str, _teks: &str) -> Result<(), String> { Err("mati".into()) }
    }
    let m = manager_dengan_limit(8);
    let (owner, number) = nomor_unik();
    let dir = path_jadibot(&owner, &number);
    std::fs::create_dir_all(&dir).unwrap();
    let inti = Inti { ctx: m.ctx.clone(), state: m.state.clone(), tulis: m.tulis.clone(), turso: None };
    let notif = Notif { chat: "6281@s.whatsapp.net".into(), pengirim: Arc::new(NotifGagal) };
    inti.gagal_koneksi(&owner, &number, 3, None, None, None, &notif).await;
    assert!(!dir.exists());
}
```

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test -p oktz-wa --lib gagal_koneksi`
Expected: compile error (`gagal_koneksi` belum ada).

- [ ] **Step 3: Implement on_ready wait + cleanup**

- `KONEKSI_TTL = 60s`.
- `start` membuat `Inti { ..., turso: self.turso.clone() }`.
- `selesaikan_pairing` menerima `notif: &Notif`; buat `tokio::sync::oneshot`; berikan ke `on_ready`:

```rust
let (siap_tx, siap_rx) = tokio::sync::oneshot::channel();
let (handle, ops) = crate::bot::connect_device_with_params(&params, store, move |_c| async move {
    let _ = siap_tx.send(());
}).await.context("buka koneksi jadibot")?;
if tokio::time::timeout(KONEKSI_TTL, siap_rx).await.is_err() {
    inti.gagal_koneksi(owner, number, generation, Some(handle.client()), Some(handle), Some(ops), notif).await;
    return Ok(());
}
```

- `Inti::gagal_koneksi`: `client.logout()` dengan timeout 10 dtk (kalau `client` ada); `ops.hentikan()`; `handle.abort()`; `remove_dir_all`; hapus scope Turso (kalau ada); `lepas_generation`; `hapus_entri`; `kirim_notif` teks "sempat terhubung tetapi koneksi awal gagal".
- Semua error setelah `PairSuccess` (path store/creds non-UTF8, `prepare_store`, `connect_device_with_params`, timeout `on_ready`) ditangkap di `selesaikan_pairing`, diteruskan ke `gagal_koneksi` (field yang belum ada diisi `None`), lalu `selesaikan_pairing` mengembalikan `Ok(())` supaya `proses_pairing` tidak mengirim notif kedua.
- `start` dan test lama yang membangun `Inti { .. }` literal ditambah `turso: None` / `turso: m.turso.clone()`.

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test -p oktz-wa --lib jadibot`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add lib/oktz-wa/jadibot.rs
git commit -m "feat(jadibot): logout dan bersihkan saat connect awal gagal"
```

---

### Task 4: Command `.bataljadibot` + tombol Batalkan

**Files:**
- Create: `plugin/src/main/bataljadibot.rs`
- Modify: `plugin/src/main/jadibot.rs`
- Modify: `plugin/src/main/mod.rs`
- Modify: `plugin/src/test_jadibot.rs`
- Test: `plugin/src/main/bataljadibot.rs` (mod tests), `plugin/src/main/jadibot.rs` (mod tests)

**Interfaces:**
- Consumes: `JadibotControl::jadibot_cancel`, `JadibotControl::jadibot_start(owner, number, code, chat, sock)`.
- Produces: command `bataljadibot` (category `main`, cooldown 5, bukan owner/premium), tombol quick-reply id `.bataljadibot <nomor>`.

- [ ] **Step 1: Write the failing tests**

`plugin/src/main/bataljadibot.rs`:

```rust
#[test]
fn membatalkan_pairing_nomor_target() {
    let api = Arc::new(StubJadibot::default());
    let r = bataljadibot(ctx(&["6282"], Arc::clone(&api)));
    assert_eq!(*api.dibatalkan.lock().unwrap(), [("628111".into(), "6282".into())]);
    assert!(teks(&r).contains("dibatalkan"));
}

#[test]
fn batal_tanpa_pairing_memberi_pesan_jelas() {
    let api = Arc::new(StubJadibot::default());
    *api.hasil_cancel.lock().unwrap() = Ok(false);
    let r = bataljadibot(ctx(&["6282"], api));
    assert!(teks(&r).contains("Tidak ada pairing"));
}
```

`plugin/src/main/jadibot.rs`:

```rust
fn tombol_batal(r: &Reply) -> (String, String) {
    match r.without_mutations() {
        Reply::Interactive { kartu } => (
            kartu.buttons[0].params["display_text"].as_str().unwrap().into(),
            kartu.buttons[0].params["id"].as_str().unwrap().into(),
        ),
        _ => panic!("harus interactive"),
    }
}

#[test]
fn balasan_kode_punya_tombol_batal() {
    let api = Arc::new(StubJadibot::default());
    let r = jadibot(ctx(&[], api, Arc::new(StubSock::default())));
    assert_eq!(tombol_batal(&r), ("Batalkan".into(), ".bataljadibot 628111".into()));
}

#[test]
fn target_reply_tanpa_kode_dan_ada_tombol() {
    let api = Arc::new(StubJadibot::default());
    let r = jadibot(ctx(&["6282"], api, Arc::new(StubSock::default())));
    assert!(!teks(&r).contains("OKTZZLAH"));
    assert_eq!(tombol_batal(&r).1, ".bataljadibot 6282");
}
```

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test -p oktz-plugins bataljadibot`
Expected: file/module belum ada.

- [ ] **Step 3: Implement command and button**

`plugin/src/main/bataljadibot.rs`:

```rust
#[plugin(name = "bataljadibot", category = "main", description = "...",
    usage = ".bataljadibot <nomor>", example = ".bataljadibot 628xxx",
    cooldown = 5, energi = 0, is_group = false, is_private = false,
    is_owner = false, is_premium = false, is_admin = false, is_bot_admin = false)]
pub fn bataljadibot(ctx: Ctx) -> Reply {
    let owner = crate::common::id_dari_target(&ctx.sender);
    let Some(target) = ctx.args.first() else {
        return Reply::text("❌ Contoh: `.bataljadibot 628xxx`");
    };
    let number = crate::common::id_dari_target(target);
    if number.is_empty() {
        return Reply::text("❌ Nomor tidak valid.");
    }
    match ctx.jadibot().jadibot_cancel(&owner, &number) {
        Ok(true) => Reply::text(format!("✅ Pairing jadibot nomor {number} dibatalkan.")),
        Ok(false) => Reply::text(format!("ℹ️ Tidak ada pairing jadibot yang menunggu untuk nomor {number}.")),
        Err(e) => Reply::text(format!("❌ Gagal membatalkan pairing: {e}")),
    }
}
```

`jadibot.rs`: balasan sukses menjadi `Reply::interactive(instruksi(&kode)).with_button_card(InteractiveButton::quick_reply("Batalkan", format!(".bataljadibot {number}")))` untuk jalur tanpa argumen dan jalur target (teks target tetap tanpa kode). Tambah `pub mod bataljadibot;` di `plugin/src/main/mod.rs`.

`StubJadibot`: `jadibot_cancel` mencatat ke `dibatalkan`, mengembalikan `hasil_cancel`.

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test -p oktz-plugins jadibot`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add plugin/src/main/bataljadibot.rs plugin/src/main/jadibot.rs plugin/src/main/mod.rs plugin/src/test_jadibot.rs
git commit -m "feat(jadibot): tombol batal dan command bataljadibot"
```

---

### Task 5: Dokumentasi + verifikasi akhir

**Files:**
- Modify: `README.md`
- Test: seluruh workspace (tanpa file test baru)

**Interfaces:**
- Consumes: semua task sebelumnya.
- Produces: dokumentasi perilaku 5 menit + tombol batal; bukti verifikasi.

- [ ] **Step 1: Update README**

Di bullet jadibot bagian "Batas yang diketahui", tambahkan satu kalimat: kode pairing berlaku 5 menit, gagal connect di-logout otomatis, dan balasan `.jadibot` punya tombol `Batalkan` / `.bataljadibot <nomor>`.

- [ ] **Step 2: Run verifikasi**

```bash
cargo fmt --all
cargo fmt --all -- --check
cargo clippy --release --all-targets
cargo check --workspace
cargo test --workspace
```

Expected: fmt bersih; clippy bersih selain warning lama `pipeline::exp_terkini` dan `oktz-store` collapsible_if; check sukses; test 0 failed.

- [ ] **Step 3: Commit**

```bash
git add README.md
git commit -m "docs: jadibot kode 5 menit dan tombol batal"
```
