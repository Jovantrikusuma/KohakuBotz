# Desain: Jadibot terpusat (premium, 2 nomor, sesi terpisah)

## Intent

Saat ini fitur jadibot di port Rust tidak berfungsi sama sekali: enam plugin
jadibot adalah stub (`plugin/src/main/jadibot.rs` cuma komentar dan tidak
terdaftar di `main/mod.rs`; `stopjadibot` balas error; `listjadibot`,
`listjadibotaktif`, `stopalljadibot`, `stopdandeletejadibot` balas teks
ketersediaan). Tidak ada jadibot-manager dan tidak ada koneksi WhatsApp kedua.
Tujuan: membangun ulang jadibot sebagai koneksi tambahan **di dalam satu
proses** yang memakai satu registry plugin dan satu database, dengan hanya sesi
yang dipisah.

## Goals

- `.jadibot` meminta kode pairing untuk nomor pengirim, kode dibalas di chat itu.
- `.jadibot <nomer>` meminta kode pairing untuk nomor tujuan (nomor ke-2 milik
  user premium), kode dikirim dari bot utama ke nomor itu.
- Hanya premium ke atas (owner & partner termasuk lewat inheritance gate yang
  sudah ada) yang bisa memakai kedua bentuk command.
- Cooldown 600 detik per pengirim untuk kedua bentuk command.
- Maksimal 2 nomor per user dan 8 koneksi jadibot aktif global secara default;
  keduanya bisa diatur lewat env, limit global juga bisa diubah live oleh owner.
  **Pengecualian:** user yang sudah punya 1 sesi tetap boleh menambah nomor ke-2
  walau limit global sudah penuh; limit global hanya menghalang user yang belum
  punya sesi sama sekali. Jadi batas efektif = 2 × limit global.
- `.infojadibot`: status online/offline, uptime, dan daftar sesi milik pengirim;
  owner melihat ringkasan global + limit yang berlaku.
- `.stopjadibot`, `.stopalljadibot`, `.stopdandeletejadibot`, dan cleanup saat
  premium habis memakai **satu jalur hapus penuh** yang sama: unlink perangkat →
  stop koneksi → hapus kredensial/db lokal → hapus scope Turso → hapus entri.
  Tidak menyisakan sesi mati yang memicu error kecil di console.
- Satu registry plugin, satu `settings.json`/leaderboard, satu runtime tokio,
  satu task flush Turso untuk semua koneksi.

## Non-goals

- Proses/binary terpisah per jadibot, loader plugin baru, atau database baru.
- Pairing QR untuk jadibot.
- Mengubah logika leaderboard atau perilaku bot utama selain yang diperlukan
  untuk parametrisasi koneksi.
- Menyimpan secret/token ke log, commit, atau Release.

## Constraints

- Ikut pola plugin Rust yang ada; tanpa dependency baru.
- **Panel target: 1 GB RAM / 1 core / 20 GB storage** (lebih ketat dari catatan
  umum `AGENTS.md` 4 vCPU/8192 MiB). Runtime tokio jadi *current-thread* karena
  1 core; semua task berbagi satu worker, jadi command CPU-bound (canvas/ffmpeg)
  harus tetap dibatasi semaphore global yang sudah ada.
- Binary statis, jemalloc, hemat RAM/CPU.
- `cargo fmt`, `cargo clippy --release --all-targets`, `cargo check` sebelum
  commit; build/release penuh di CI GitHub Actions.
- Identitas commit `OktzO <oktznih@outlook.com>` untuk author & committer.
- Gate permission saat ini membebaskan owner/partner dari cooldown; keputusan:
  **tetap ikut aturan yang ada** (tidak menambah cooldown khusus untuk mereka).

## Approaches

1. **Satu proses + manager sesi di `oktz-wa` (dipilih).** `JadibotManager`
   menyimpan `BotHandle`, `Arc<Client>`, path, scope, status, dan aktivitas
   terakhir per nomor. Perubahan yang diperlukan: parameterisasi
   `CREDS_ENV`/`SETTINGS_ENV`, `LAST_STORE`, `bot_id`, dan scope `"main"` yang
   sekarang process-wide; `pair_code_flow` jadi API in-process; `Ctx` diberi
   identitas akun dan kemampuan kirim ke JID tertentu. Memenuhi syarat "shared
   kecuali sesi".
2. **Child process per jadibot (ditolak).** Menghindari refaktor env global, tapi
   tiap process memuat registry plugin sendiri dan menulis `settings.json` yang
   sama secara konkuren → risiko korupsi dan leaderboard terpisah. Melanggar
   syarat beban dan satu database.
3. **Beberapa akun dalam satu socket WA (ditolak).** Mustahil: satu socket = satu
   identitas akun.

## Anggaran memori (perkiraan, panel 1 GB / 1 core)

Terukur: `target/debug/oktz plugins` (824 plugin, runtime tokio aktif) = 27 MB
VmRSS; binary release yang di-strip lebih kecil. Perkiraan:

| Komponen | Perkiraan |
| --- | --- |
| Node launcher + binary Rust + store + registry plugin | 60–100 MB |
| Per jadibot: cache SQLite ~1 MiB (write+read, `cache_size = -512` KiB), 7 task tokio, buffer WebSocket, cache ratchet | 3–6 MB |
| 8 jadibot (default) | ~85–150 MB steady |
| 16 jadibot (maks efektif default: pengecualian nomor ke-2) | ~110–200 MB steady |
| 20 jadibot (bila limit global dinaikkan) | ~120–220 MB steady |
| Spike media/canvas (body ≤25 MB + buffer RGBA) | +50–150 MB sementara, turun ~10 dtk via jemalloc |

`settings.json` dan registry plugin tidak berlipat. Puncak kasar dengan 20 bot
~250–370 MB — muat di 1 GB, tetapi **1 core** lebih dulu jadi batas: 20 × 7
task di runtime current-thread. Karena itu default 8 dan ada guard RSS. Angka
final diverifikasi lewat log `rss_kb`.

## Design

### Konfigurasi limit

- Env: `JADIBOT_MAX_TOTAL` (default **8**), `JADIBOT_MAX_PER_USER` (default
  **2**), `JADIBOT_MEM_GUARD_MB` (default **700**, `0` = mati).
- Owner command `.setjadibotlimit <n>` menulis `settings.jadibotLimits.total`.
  Prioritas: nilai command → env → default. Limit per-user tidak punya command;
  cukup env.
- Guard RSS: task manager tiap 60 detik membaca `rss::current_kb()`; kalau
  melebihi `JADIBOT_MEM_GUARD_MB`, jalankan jalur hapus penuh pada jadibot dengan
  `last_activity` paling lama, satu per tick, sampai di bawah ambang.

### State kanonik

`settings.json` — key `jadibotSessions`, array entri:

```json
{ "owner": "628...", "number": "628...", "scope": "main:jadibot:<owner>:<number>",
  "startedAt": 1730000000000 }
```

dan key `jadibotLimits`: `{ "total": 8 }` (hanya ditulis bila owner memakai
`.setjadibotlimit`).

Path turunan (tidak disimpan, deterministik):
`database/wa/jadibot/<owner>/<number>/creds.json`, `session.db`,
`session.db.ident`. Prefix `main:` sengaja dipakai supaya `.clearsession`
(`clear_session_backups`) tidak menghapus scope ini; penghapusan hanya lewat
jalur hapus penuh di bawah.

Status runtime (online/offline/starting/stopping, `Instant` mulai,
`last_activity`, `BotHandle`, `Arc<Client>`, reservation, penerima kode pairing)
**hanya di memori**, di `JadibotManager`.

### Manager dan parametrisasi koneksi

- Modul baru `lib/oktz-wa/jadibot.rs`: `JadibotManager` + `OnceLock` global.
  Method: `start(owner, number)`, `cleanup_session(scope)`, `info(owner)`,
  `cleanup_expired(&[id])`, `reserve()`, `total_aktif()`, `set_limit(n)`.
- `connect_device` / `prepare_store` menerima `ConnectionParams` berisi
  `creds_path`, `settings_path`, `store_path`, `bot_id`, `session_scope`; nilai
  env tetap dipakai bot utama supaya jalur lama tidak berubah.
- `LAST_STORE` tidak dipakai untuk jadibot — path store dikirim eksplisit.
- `Pipeline` menerima `Option<Arc<JadibotManager>>`; hanya koneksi utama yang
  mengisi. `Ctx` diberi `bot_number` dan kontrak `JadibotControl` (sync, lewat
  jembatan `bridge`) untuk memanggil manager.
- `Sock` diberi `kirim_ke(jid, teks)` untuk mengirim kode ke nomor tujuan;
  reply biasa tetap ke chat pengirim.

### Alur pairing dan reservation

- `pair_code_flow` dipecah: fungsi in-process baru menerima `ConnectionParams`
  dan mengembalikan receiver `PairEvent::{Code(String), Paired{..}, Failed(..)}`,
  tanpa stdout/env. Kode 8 karakter memakai `OKTZZLAH` (atau `OKTZ_PAIRING_CODE`);
  keunikan per permintaan tidak diperlukan karena kunci per nomor tujuan mencegah
  bentrok (`CodeAlreadyOutstanding`).
- Sebelum minta kode: cek limit memakai `aktif + reserved`. Reservation berlaku
  300 detik (sama dengan batas kode) dan menempati slot 2/owner serta limit
  global. Aturan penolakan:
  - user dengan 0 sesi: tolak kalau `aktif + reserved >= limit global`;
  - user dengan 1 sesi: boleh lanjut ke nomor ke-2 walau limit global penuh,
    asal masih di bawah 2/owner (pengecualian yang disepakati);
  - user dengan 2 sesi: tolak.
  Karena pengecualian ini, jumlah aktif maksimal = 2 × limit global. Guard RSS
  tetap jadi safety final; pada 1 core, limit default 8 (maksimal efektif 16)
  disarankan — menaikkan ke 20 berarti maksimal efektif 40 dan berat untuk CPU.
- Kunci per nomor tujuan: kalau ada kode masih aktif atau nomor sudah terhubung,
  tolak dengan pesan "kode masih aktif / nomor sudah terhubung untuk nomor ini",
  tidak meneruskan error WA `CodeAlreadyOutstanding` ke user.
- `.jadibot` tanpa argumen: owner = nomor pengirim, kode dibalas di chat itu.
- `.jadibot <nomer>`: nomor dinormalkan (angka saja, `08`→`62`), kode dikirim
  lewat `kirim_ke(nomer, teks)` dari koneksi yang menerima command.
- Entri `jadibotSessions` ditulis **hanya saat `PairSuccess`**. Gagal/timeout →
  reservation dan kunci nomor dilepas, artefak lokal dihapus.
- Setelah restart, entri tersimpan tetap hitung slot walau status `offline`;
  user bisa membebaskannya lewat `.stopjadibot`.

### Jalur hapus penuh (dipakai bersama)

Dipanggil oleh cleanup premium, `.stopjadibot`, `.stopalljadibot`,
`.stopdandeletejadibot`, dan guard RSS. Urutan per sesi:

1. `client.logout()` — best-effort; hasil `DeregistrationOutcome` dicatat tanpa
   secret. Kalau offline/IQ gagal, tetap lanjut ke langkah berikutnya.
2. `BotHandle` shutdown, lepas reservation/kunci nomor, hapus state runtime.
3. Hapus folder `database/wa/jadibot/<owner>/<number>/` (creds, `session.db`,
   `.ident`) supaya tidak ada sesi mati yang memicu error di console.
4. `delete_session_state(scope)` di Turso. Scope `main` bot utama tidak pernah
   disentuh.
5. `Mutation::SetSetting` menghapus entri dari `jadibotSessions`.

- `.stopjadibot`: hapus **semua** sesi milik pengirim (maksimal dua), memakai
  jalur ini.
- `.stopalljadibot` (owner): hapus semua sesi dengan jalur ini.
- `.stopdandeletejadibot` (owner): target dari mention/reply/argumen, jalur yang
  sama.
- Cleanup premium: `sweep_expired_status` di `pipeline.rs` (tiap 60 detik)
  mengirim hanya id yang expired **dan tidak termasuk set `inherited`**
  (owner/partner tetap berhak) ke `JadibotManager::cleanup_expired` pada koneksi
  utama.

### `.infojadibot`

- Baris per nomor: `online/offline`, uptime dari `Instant::elapsed()`, scope,
  nomor. Untuk owner: ringkasan semua entri + total aktif/limit yang berlaku.
- Sumber: status runtime manager; kalau entri ada di `settings` tapi tidak ada
  di manager (proses baru restart), tampilkan `offline` + "perlu pairing ulang"
  — jangan mengarang status online.

### File yang disentuh

- Baru: `lib/oktz-wa/jadibot.rs`, `plugin/src/main/jadibot.rs` (plugin nyata),
  `plugin/src/main/infojadibot.rs`, `plugin/src/owner/setjadibotlimit.rs`.
- Ubah: `plugin/src/main/mod.rs`, `lib/oktz-wa/bot.rs`,
  `lib/oktz-wa/pairing_run.rs`, `lib/oktz-wa/pipeline.rs`,
  `lib/oktz-plugin-api/registry.rs`, `lib/oktz-plugin-api/sock.rs`,
  `plugin/src/main/stopjadibot.rs`,
  `plugin/src/owner/{listjadibot,listjadibotaktif,stopalljadibot,stopdandeletejadibot}.rs`.
- Tidak diubah: `launcher.js` (tetap satu child), workflow rilis, skema tabel
  `session_state` (kolom `scope` sudah ada).

## Test

- Unit: reservation 2/owner + limit global; user dengan 1 sesi boleh nomor ke-2
  walau global penuh, user dengan 0 sesi ditolak; nilai command mengalahkan env;
  kunci nomor tujuan menolak request kedua; entri restart tetap hitung slot.
- Unit: cleanup dengan Turso `:memory:` → scope jadibot hilang, scope `main`
  utuh; urutan logout → hapus lokal → hapus scope; kegagalan logout tetap hapus;
  expiry tidak menyentuh owner/partner yang masih `inherited`.
- Unit: `.stopjadibot` menghapus semua sesi pengirim; `.infojadibot` untuk entri
  tanpa runtime = offline.
- Regresi: jalur bot utama (env creds, `LAST_STORE`, scope `"main"`) tidak
  berubah.
- Verifikasi: `cargo fmt`, `cargo clippy --release --all-targets`, `cargo check`,
  test terfokus; bandingkan `rss_kb` sebelum/sesudah 8 dan 20 sesi.

## Keputusan builder yang diambil

- Prefix scope `main:jadibot:` (kompatibel dengan pengecualian `.clearsession`).
- Path sesi deterministik dari owner+nomor, tidak disimpan di settings.
- Default limit global 8, per-user 2, keduanya via env; `.setjadibotlimit` menang
  atas env. User dengan 1 sesi dikecualikan dari limit global untuk nomor ke-2
  (maks efektif 2 × limit). Guard RSS 700 MB, 0 = mati.
- Cooldown 600 detik; owner/partner tetap bebas cooldown mengikuti gate yang ada.
- `logout()` best-effort; cleanup lokal + Turso tetap jalan walau IQ gagal.
- Entri ditulis saat `PairSuccess`, bukan saat kode diminta; reservation
  mencegah tembus limit.
- Semua command stop/delete memakai jalur hapus penuh yang sama dengan expiry.

## Yang tersisa untuk builder

Implementasi detail, penamaan tipe, penempatan `OnceLock`, dan penulisan test
mengikuti pola modul yang sudah ada. Tidak ada keputusan produk baru yang boleh
diambil tanpa kembali ke spec ini.
