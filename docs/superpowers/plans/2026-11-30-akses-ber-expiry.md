# Akses premium/partner ber-expiry Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [x]`) syntax for tracking.

**Goal:** Satukan status premium/partner, hentikan akses saat `expired`, dan hapus entri expired otomatis tanpa restart.

**Architecture:** `oktz-wa` menjadi satu-satunya parser status (`status_*`) dipakai loader, pipeline sweep, dan plugin. Plugin menulis key kanonik `settings.premiumUsers`/`partnerUsers`; pipeline menyapu expired tiap 60 detik dan menyegarkan `Identity`.

**Tech Stack:** Rust 2024, serde_json, linkme plugin registry, Existing `JsonStore`/`Mutation` pipeline. Tanpa dependency baru.

**Spec:** `docs/superpowers/specs/2026-11-30-akses-ber-expiry-design.md`

## Global Constraints

- Ikuti pola plugin Rust yang ada; jangan buat pola baru.
- Tanpa dependency baru.
- `cargo fmt`, `cargo clippy --release --all-targets`, `cargo check` sebelum commit.
- Build/test penuh di CI, bukan lokal; lokal pakai test terfokus.
- Identitas commit & committer WAJIB `OktzO <oktznih@outlook.com>`; aktifkan hook `git config core.hooksPath .githooks`.
- Setiap push diikuti GitHub Release berisi `oktz-linux-x64-static` + `oktz-linux-x64`.
- Jangan tulis komentar kode baru kecuali invariant/workaround non-obvious.
- Jangan bocorkan secret, token, atau sesi WhatsApp.

## Review Focus

- Key kanonik ada tapi kosong + legacy berisi → legacy TIDAK boleh hidup kembali. Test: Task 1 + Task 3.
- `expired == now` atau lebih lama → akses ditolak dan entri dihapus. Test: Task 1 + Task 2 + Task 4 + Task 5.
- `expired: null`, entri string lama → permanen, tidak dihapus. Test: Task 1 + Task 2.
- Owner/partner aktif dengan direct premium expired → tetap premium via inheritance, flag tidak dimatikan. Test: Task 2 + Task 6.
- Target `08…`, JID Device (`628…:3@...`), LID → dinormalkan sama dengan gate. Test: Task 1 + Task 4 + Task 6.

---

### Task 1: Parser status + `load_identity`

**Files:**
- Modify: `lib/oktz-wa/bot.rs` (helpers dekat `identity_from_owners`, `load_identity`, `mod tests`)

**Interfaces:**
- Consumes: `serde_json::Value`, `JsonStore`.
- Produces: `pub fn now_ms() -> i64`, `pub fn status_id(v: &Value) -> Option<String>`, `pub fn status_expired(v: &Value) -> Option<i64>`, `pub fn status_is_active(v: &Value, now_ms: i64) -> bool`, `pub fn status_active_ids(entries: &[Value], now_ms: i64) -> Vec<String>`, `pub fn status_entries(settings: &Value, canonical: &str, legacy: &[&str]) -> Vec<Value>`.

- [x] **Step 1: Tulis test gagal di `lib/oktz-wa/bot.rs`**

Tambah test di `mod tests` dengan nama dan assertion:
- `load_identity_memfilter_expired_dari_settings_bersarang`: tulis file JSON `{"settings":{"premiumUsers":["6281",{"id":"6282","expired":1}]}}`; `load_identity(path, [])` harus `is_premium("6281@s.whatsapp.net")` true dan `is_premium("6282@s.whatsapp.net")` false.
- `canonical_kosong_menekan_legacy`: `{"settings":{"premiumUsers":[],"premium":["6283"]}}` → `is_premium("6283")` false.
- `legacy_dipakai_bila_kanonik_absen`: `{"settings":{"partnerList":[{"id":"6284","expired":null}]}}` → `is_partner("6284")` true.
- `status_id_menormalkan_jid_device`: `status_id(&json!("628999:3@s.whatsapp.net")) == Some("628999".into())`; `status_id(&json!("0812@s.whatsapp.net")) == Some("62812".into())`.

Gunakan helper `tmpfile` yang sudah ada; `std::fs::write` + hapus file di akhir test. `expired: 1` = sudah lewat.

- [x] **Step 2: Jalankan test hingga gagal**

Run: `cargo test -p oktz-wa bot::tests::load_identity_memfilter_expired_dari_settings_bersarang`
Expected: gagal karena helper belum ada / key belum dibaca bersarang.

- [x] **Step 3: Implementasi helper + loader**

Di `bot.rs`, implementasikan helper di atas. `now_ms()` dari `SystemTime::now().duration_since(UNIX_EPOCH)`. `status_id`: potong sebelum `@` dan `:`, ambil digit, `08…` → `62…`. `status_expired`: hanya object, `null`/absen → `None`. `status_is_active`: `expired.is_none_or(|e| e > now)`. `status_entries`: kembalikan array kanonik bila `settings[canonical]` adalah array; jika tidak, gabungkan legacy key yang array. `status_active_ids`: filter aktif, petakan `status_id`, dedup.

Di `load_identity()`, ganti pembacaan `root.get("premiumUsers")`/`partnerUsers` dengan `status_entries(root.get("settings").unwrap_or(root), ...)`; untuk premium legacy `["premium"]`, partner legacy `["partner","partnerList"]`, tambahkan array dari `premium.json`/`partner.json` hanya bila kanonik absen. Masukkan hanya ID dari `status_active_ids(entries, now_ms())`. Pertahankan owner/partner ⊆ premium.

- [x] **Step 4: Jalankan test Task 1 hingga lulus**

Run: `cargo test -p oktz-wa bot::tests`
Expected: PASS, termasuk 4 test baru.

- [x] **Step 5: Commit**

```bash
git add docs/superpowers/specs/2026-11-30-akses-ber-expiry-design.md docs/superpowers/plans/2026-11-30-akses-ber-expiry.md lib/oktz-wa/bot.rs
git commit -m "fix(wa): satukan parser status premium/partner dan filter expired saat boot"
```

---

### Task 2: Sweep expired di pipeline

**Files:**
- Modify: `lib/oktz-wa/pipeline.rs` (struct `Pipeline`, `Pipeline::new`, `refresh_identity_premium`, dua call site refresh mutasi, `process`, `mod tests`)

**Interfaces:**
- Consumes: `crate::bot::{status_entries, status_active_ids, status_expired, status_id}` dari Task 1; `StoreContext::apply(&[Mutation], i64)`.
- Produces: `fn sweep_expired_status(&self, now_ms: i64)`, `fn refresh_identity_premium(&self, premium: Vec<Value>, partner: Vec<Value>)`.

- [x] **Step 1: Tulis test gagal di `mod tests` pipeline**

Tambah test:
- `sweep_menghapus_expired_dan_mematikan_flag`: store `{"settings":{"premiumUsers":[{"id":"6281","expired":1}],"partnerUsers":[{"id":"6282","expired":1}],"users":{"6281":{"isPremium":true},"6282":{"isPartner":true}}}}`; panggil `p.sweep_expired_status(2)`; assertion: kedua array jadi `[]`, users `isPremium`/`isPartner` false, identity tidak premium/partner.
- `sweep_tanpa_expired_tidak_menulis`: store hanya `{"settings":{"premiumUsers":["6281"]}}`; panggil `sweep_expired_status(2)`, `p.ctx().read()` tetap sama persis.
- `refresh_menolak_entri_expired`: `p.refresh_identity_premium(vec![serde_json::json!({"id":"6283","expired":1})], vec![])` → `!p.identity().is_premium("6283")`. Update test `refresh_identity_premium_tanpa_restart` agar memanggil `refresh_identity_premium(vec![serde_json::json!("62899")], vec![])`.
- `owner_aktif_tetap_premium_saat_premium_direct_expired`: identity owner `6284`, premium direct expired; setelah sweep, `is_premium("6284")` masih true dan `isPremium` user tidak dimatikan.

Pakai helper `pipeline_with(...)` yang sudah ada di `mod tests`.

- [x] **Step 2: Jalankan test hingga gagal**

Run: `cargo test -p oktz-wa pipeline::tests::sweep_menghapus_expired_dan_mematikan_flag`
Expected: gagal karena `sweep_expired_status` belum ada.

- [x] **Step 3: Implementasi sweep**

Tambah field `last_sweep_ms: std::sync::atomic::AtomicI64` pada `Pipeline` dan inisialisasi `AtomicI64::new(0)` di `Pipeline::new()`.

Implementasi `sweep_expired_status(&self, now_ms: i64)`:
- kembalikan lebih awal bila `now_ms - last_sweep_ms.swap(now_ms, AcqRel) < 60_000`.
- baca `ctx.settings_entry()`, kumpulkan `premiumUsers`/`partnerUsers` via `status_entries`.
- pisahkan aktif vs expired memakai `status_is_active`; kumpulkan ID expired via `status_id`.
- bila ada expired: `ctx.apply` dengan `SetSetting` untuk kedua array aktif + `SetUser { jid: format!("{id}@s.whatsapp.net"), data: json!({"isPremium": false}) }` untuk premium dan `{"isPartner": false}` untuk partner.
- panggil `refresh_identity_premium` dengan array aktif.
- jangan menulis bila tidak ada expired.

Ubah `refresh_identity_premium` menjadi `(&self, premium: Vec<Value>, partner: Vec<Value>)`, memetakan keduanya lewat `crate::bot::status_active_ids(&entries, crate::bot::now_ms())` sebelum membangun HashSet, lalu tetap menjaga owner ∪ partner ⊆ premium. Di dua call site refresh setelah mutasi (sekitar baris 5398 dan 5573), ganti closure `arr` menjadi kloning array `Value` mentah (`s.get(k).and_then(as_array).cloned().unwrap_or_default()`) dan kirimkan ke refresh; legacy ikut digabung via `status_entries(&s, k, legacy)`.

Di awal `process()`, setelah early return `NoBody` dan sebelum `caller_of(m)`, panggil `self.sweep_expired_status(now_ms)`.

- [x] **Step 4: Jalankan test Task 2 hingga lulus**

Run: `cargo test -p oktz-wa pipeline::tests`
Expected: PASS, termasuk test baru.

- [x] **Step 5: Commit**

```bash
git add lib/oktz-wa/pipeline.rs
git commit -m "feat(wa): auto-remove premium/partner expired via pipeline sweep"
```

---

### Task 3: Reader status sisi plugin

**Files:**
- Modify: `plugin/src/common.rs` (dekat `joined_strings`, `mod tests`)

**Interfaces:**
- Consumes: `oktz_wa::bot::{status_entries, status_active_ids, status_id, status_expired, status_is_active}`.
- Produces: `pub(crate) fn akses_entries(ctx: &Ctx, canonical: &str, legacy: &[&str]) -> Vec<Value>`, `pub(crate) fn akses_aktif(entries: &[Value], now: i64) -> Vec<Value>`, `pub(crate) fn akses_id(v: &Value) -> Option<String>`.

- [x] **Step 1: Tulis test gagal**

Tambah test di `mod tests` `common.rs`:
- `akses_entries_kanonik_menang`: `Ctx` dengan `settings = json!({"premiumUsers":[],"premium":["6281"]})`; `akses_entries(&ctx,"premiumUsers",&["premium"])` harus `[]`.
- `akses_entries_fallback_legacy`: settings hanya `{"premium":["6282"]}` → hasil satu entri string.

- [x] **Step 2: Jalankan test hingga gagal**

Run: `cargo test -p oktz-plugins common::tests::akses_entries_kanonik_menang`
Expected: gagal karena helper belum ada.

- [x] **Step 3: Implementasi wrapper**

Tambah tiga helper di `common.rs` yang memanggil helper `oktz_wa::bot` dengan `&ctx.settings`. `akses_aktif` memfilter `status_is_active`. `akses_id` meneruskan `status_id`.

- [x] **Step 4: Jalankan test Task 3 hingga lulus**

Run: `cargo test -p oktz-plugins common::tests::akses_entries`
Expected: PASS.

- [x] **Step 5: Commit**

```bash
git add plugin/src/common.rs
git commit -m "refactor(plugin): helper baca status premium/partner terpusat"
```

---

### Task 4: `.addprem` menyimpan expiry

**Files:**
- Modify: `plugin/src/owner/addprem.rs` (handler + `mod tests`)

**Interfaces:**
- Consumes: `crate::common::{akses_entries, akses_aktif, akses_id, now_ms}`; `oktz_wa::bot::status_expired`.
- Produces: entri kanonik `{"id","expired","addedAt"}` di `settings.premiumUsers`.

- [x] **Step 1: Tulis test gagal**

Tambah/revisi test:
- `addprem_menulis_expired`: jalankan handler `.addprem 6281234567890 2j` dengan `now_ms()`; mutasi `SetSetting premiumUsers` harus array berisi objek dengan `id == "6281234567890"`, `expired ≈ now + 2*3600_000`, `addedAt > 0`.
- `addprem_migrasi_legacy_aktif`: settings `{"premium":["628222"]}`; `.addprem 628333 1h` → array kanonik berisi `628222` dan `628333`; tidak ada key `premium` yang ditulis.
- `listprem_hanya_aktif`: settings `{"premiumUsers":[{"id":"628444","expired":1}]}` → `DAFTAR_KOSONG`.
- `delprem_expired_mengatakan_bukan_premium`: entri expired → `.delprem 628444` mengembalikan teks `bukan premium`, tanpa mutasi.

- [x] **Step 2: Jalankan test hingga gagal**

Run: `cargo test -p oktz-plugins owner::addprem::tests`
Expected: gagal karena mutasi masih berisi string / tanpa `expired`.

- [x] **Step 3: Implementasi**

Hapus doc stale baris 3-11 dan `#[allow(dead_code)]` pada `Durasi::ms`. Ganti `baca_daftar` memakai `akses_entries(ctx, "premiumUsers", &["premium"])`, lalu `akses_aktif` untuk operasi. Di `tambah_premium`:
- `base = expired entri lama bila masih aktif, else now`.
- `expired = base + parse_durasi(&ctx.args).ms`.
- bangun entri objek; gabungkan entri aktif lama + entri baru (dedup by `akses_id`).
- tulis `premiumUsers` + `SetUser` flag `isPremium: true`.
- balasan tampilkan tanggal `crate::common::date_long(expired)`.

Di `hapus_premium` dan `daftar_premium`: pakai `akses_aktif` dan `akses_id`. `daftar_premium` menampilkan `expired` bila ada.

- [x] **Step 4: Jalankan test Task 4 hingga lulus**

Run: `cargo test -p oktz-plugins owner::addprem::tests`
Expected: PASS.

- [x] **Step 5: Commit**

```bash
git add plugin/src/owner/addprem.rs
git commit -m "feat(owner): simpan masa premium dan migrasi daftar lama"
```

---

### Task 5: `.addpartner` menulis key kanonik

**Files:**
- Modify: `plugin/src/owner/addpartner.rs` (handler + `mod tests`)

**Interfaces:**
- Consumes: `crate::common::{akses_entries, akses_aktif, akses_id, now_ms}`.
- Produces: entri kanonik di `settings.partnerUsers`.

- [x] **Step 1: Tulis test gagal**

Tambah/revisi test:
- `addpartner_menulis_partner_users`: `.addpartner 6281234567890 3` → mutasi key `partnerUsers`, entri `{"id","expired","addedAt"}` dengan `expired ≈ now + 3 hari`.
- `addpartner_migrasi_legacy`: settings `{"partnerList":[{"id":"628222","expired":null}]}`; add partner baru → kanonik berisi keduanya.
- `listpartner_hanya_aktif`: entri expired → `EMPTY`.
- `renew_dari_expired_mulai_dari_now`: entri lama expired, tambah 2 hari → `expired ≈ now + 2 hari` (bukan dari expired lama).

- [x] **Step 2: Jalankan test hingga gagal**

Run: `cargo test -p oktz-plugins owner::addpartner::tests`
Expected: gagal karena key masih `partnerList`.

- [x] **Step 3: Implementasi**

Ganti `partners()` memakai `akses_entries(ctx, "partnerUsers", &["partner","partnerList"])` + `akses_aktif`. Semua `SetSetting` pakai key `partnerUsers`. Perpanjangan memakai `expired` lama hanya bila masih aktif; kalau expired, base = `now`. Balasan tetap menampilkan tanggal habis.

- [x] **Step 4: Jalankan test Task 5 hingga lulus**

Run: `cargo test -p oktz-plugins owner::addpartner::tests`
Expected: PASS.

- [x] **Step 5: Commit**

```bash
git add plugin/src/owner/addpartner.rs
git commit -m "feat(owner): satukan daftar partner dan tegakkan expiry"
```

---

### Task 6: Reader cek konsisten dengan gate

**Files:**
- Modify: `plugin/src/cek/cekprem.rs`, `plugin/src/cek/cekpartner.rs`, `plugin/src/cek/cekowner.rs` (handler + test masing-masing)

**Interfaces:**
- Consumes: helper Task 3 + `oktz_wa::bot::status_expired`.
- Produces: di `cekowner.rs`, `pub(crate) fn is_owner_gate(ctx: &Ctx, number: &str) -> bool`, `pub(crate) fn is_partner_gate(ctx: &Ctx, number: &str) -> bool`, `pub(crate) fn is_premium_gate(ctx: &Ctx, number: &str) -> bool`. Owner dari `ctx.config().owner.number`, `ctx.db_owners`, `ctx.setting_list("ownerNumbers")`.

- [x] **Step 1: Tulis test gagal**

Di `cekprem.rs`: `cekprem_memakai_kanonik` (settings `premiumUsers` berisi `{"id":"6281","expired": now+...}` → bukan "bukan premium"), `cekprem_expired_tetap_premium_lewat_partner` (partner aktif, premium direct expired → role partner/premium muncul).

Di `cekpartner.rs`: `cekpartner_memakai_kanonik` (settings `partnerUsers` berisi entri aktif → detail partner muncul), `cekpartner_expired_ditolak` (expired → "bukan partner").

Di `cekowner.rs`: `cekowner_mengenali_owner_dari_config_db_dan_setting` (owner dari `ctx.config().owner.number`, `ctx.db_owners`, `ownerNumbers`), `cekowner_tidak_mengenali_settings_owner_lama` (hanya `settings.owner` → bukan owner).

- [x] **Step 2: Jalankan test hingga gagal**

Run: `cargo test -p oktz-plugins cek::`
Expected: gagal pada test baru.

- [x] **Step 3: Implementasi reader**

- `cekowner`: tambah tiga helper `*_gate` di atas; `is_owner_gate` memakai config/DB/`ownerNumbers`, `is_partner_gate` = owner aktif atau entri `partnerUsers` aktif, `is_premium_gate` = partner aktif atau entri `premiumUsers` aktif. `cekowner` memakai helper itu untuk role; baris "Owner DB" memakai `ctx.db_owners` saja.
- `cekprem`: ganti `ctx.setting_list("premium")` dengan `akses_entries(ctx,"premiumUsers",&["premium"])`; anggap entri hanya bila `status_is_active`; owner/partner detection memanggil `is_owner_gate`/`is_partner_gate`. Tampilkan "via Owner/Partner" bila tidak ada direct premium aktif.
- `cekpartner`: ganti `ctx.setting_list("partner")` dengan `akses_entries(ctx,"partnerUsers",&["partner","partnerList"])`; entri expired → "bukan partner".

- [x] **Step 4: Jalankan test Task 6 hingga lulus**

Run: `cargo test -p oktz-plugins cek::`
Expected: PASS.

- [x] **Step 5: Commit**

```bash
git add plugin/src/cek/cekprem.rs plugin/src/cek/cekpartner.rs plugin/src/cek/cekowner.rs
git commit -m "fix(cek): selaraskan status premium/partner/owner dengan gate"
```

---

### Task 7: Verifikasi dan rilis

**Files:**
- Modify: `docs/superpowers/plans/2026-11-30-akses-ber-expiry.md` (centang checklist)

**Interfaces:**
- Consumes: semua task sebelumnya.

- [x] **Step 1: Format + clippy + check**

Run:
```bash
cargo fmt --all
cargo clippy --release --all-targets
cargo check --workspace
```
Expected: tanpa error; warning clippy tidak mengubah perilaku.

- [x] **Step 2: Test terfokus**

Run:
```bash
cargo test -p oktz-wa bot::tests
cargo test -p oktz-wa pipeline::tests
cargo test -p oktz-plugins common::tests
cargo test -p oktz-plugins owner::addprem::tests
cargo test -p oktz-plugins owner::addpartner::tests
cargo test -p oktz-plugins cek::
```
Expected: PASS.

- [x] **Step 3: Pastikan identitas commit**

Run:
```bash
git config core.hooksPath .githooks
git log -1 --format='%an <%ae> | %cn <%ce>'
```
Expected: `OktzO <oktznih@outlook.com>` untuk author DAN committer.

- [x] **Step 4: Push, tag, rilis**

Run:
```bash
git push origin HEAD
git tag -a v0.2.138 -m "release: akses premium/partner ber-expiry"
git push origin v0.2.138
```
Expected: workflow `ci.yml` sukses di push, `release.yml` sukses di tag. Verifikasi asset `oktz-linux-x64-static`, `oktz-linux-x64`, `ffmpeg-linux-x64-static.gz`, `.sha256` ada di Release tag itu.

- [x] **Step 5: Tandai plan selesai**

Centang semua checkbox di dokumen ini dan laporkan status rilis ke user.
