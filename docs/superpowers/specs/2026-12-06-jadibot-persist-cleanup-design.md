# Desain: Jadibot persisten, auto-hidup, dan pembersihan session aman

Tanggal: 2026-12-06

## Intent

Jadibot harus bertahan seperti bot utama: session di SQLite (bukan dimuat seluruh
ke RAM), subbot otomatis hidup lagi setelah proses/panel restart, dan tidak
meninggalkan session/prekey/child yang membengkak. `.clearsessiondb` memakai
jalur bersih yang sama dengan pembersihan otomatis saat bot berjalan.

## Goals

- Session jadibot disimpan di `storage/jadibot/<owner>/<nomor>/`:
  `creds.json`, `session.db`, `session.db.ident`.
- Migrasi sekali dari `database/wa/jadibot/...` tanpa pairing ulang.
- Setelah restart, setiap entri `jadibotSessions` yang punya creds valid
  dihidupkan ulang otomatis; status gagal tidak menghapus session.
- Entry yang gagal restore tetap tersimpan dan tetap dihitung slot; owner
  membebaskannya lewat `.stopjadibot`, bukan penghapusan otomatis.
- Cache Signal per koneksi dibatasi supaya session tidak dipegang semua di RAM;
  blob tetap di SQLite.
- `.clearsessiondb` membersihkan DB bot utama **dan** semua DB jadibot.
- Task runtime membersihkan baris kedaluwarsa/rusak tiap 10 menit dan menulis
  ringkasan ke console hanya jika ada yang dihapus.
- Logout jadibot yang dipercaya langsung melepas entri runtime + `jadibotSessions`
  supaya tidak ada handle/socket zombie.

## Non-goals

- Proses terpisah per jadibot.
- Menghapus massal prekey yang belum terbukti dikonsumsi.
- Menghapus semua session peer tanpa bukti perangkat sudah tidak ada.
- Turso mirror per jadibot (SQLite lokal sudah persisten; Turso tetap untuk
  bot utama).

## Constraints

- Tanpa dependency baru. Diesel + `wacore-libsignal` sudah ada di `oktz-wa`.
- Jangan sentuh `prekeys`, `signed_prekeys`, `sessions`, `identities`,
  `sender_keys` kecuali memenuhi aturan aman di bawah.
- Panel target 1 GB / 1 core: pembersihan harus murah, berjalan di
  `spawn_blocking`, dan tidak memblokir worker tokio current-thread.
- Ikuti gaya UI `.clearsessiondb` yang ada.

## Riset keamanan

- Prekey sekali pakai dihapus setelah dipakai. Library sudah menghapus prekey
  setelah session hasil dekripsi durabel (flush atomik).
- Prekey yang sudah diupload tetapi belum dipakai **tidak boleh** dihapus lokal:
  server masih bisa mengirimkannya di bundle sesi baru.
- Prekey yang gagal upload pun tidak pasti aman: IQ bisa gagal setelah server
  menerima; menghapusnya membuat `pkmsg` mendatang gagal didekripsi.
- Baileys memakai grace 5 menit untuk retransmisi prekey. Implementasi kita
  sudah menunda hapus sampai session durabel; tidak perlu ledger baru.
- Session perangkat asing aman dihapus hanya jika `device_registry` untuk user
  itu masih segar (<= 7 hari) dan tidak memuat device tersebut.
- `sender_key_devices` / `device_registry` / `base_keys` adalah cache/penanda;
  baris basi aman dihapus karena akan dibangun ulang saat dibutuhkan.

## Approaches

1. **Patch in-place (dipilih).** Path baru + migrasi, auto-restore, cache
   per-koneksi, satu modul `session_cleanup` dipakai plugin dan task runtime,
   hook logout untuk melepas entry. Tanpa dependency baru.
2. **Turso mirror per jadibot.** Lebih tahan kehilangan disk, tapi menambah I/O,
   RAM, dan kompleksitas purge; session lokal SQLite sudah memenuhi kebutuhan.
3. **Child process per jadibot.** Duplikasi registry/plugin/settings dan RAM;
   ditolak.

## Design

### Path dan migrasi

- `path_jadibot(owner, number)` menjadi
  `storage/jadibot/<owner>/<number>`.
- `path_jadibot_lama` tetap menunjuk `database/wa/jadibot/<owner>/<number>`.
- Saat path sesi dibutuhkan (`params_jadibot`), jika folder baru belum ada dan
  folder lama ada, pindahkan dengan `rename`. Jika rename lintas device gagal,
  salin lalu hapus sumber hanya setelah salinan lengkap.
- Jika folder baru sudah ada, folder lama dibiarkan (tidak pernah menimpa sesi
  aktif). Pembersihan folder lama kosong dilakukan saat startup.
- Semua test path diperbarui.

### Auto-restore

- `JadibotManager` mendapat `pulihkan_semua(self: &Arc<Self>)`.
- Dipanggil sekali dari `pasang_jadibot_manager` setelah jeda pendek agar bot
  utama selesai connect. Berjalan sebagai task latar.
- Untuk setiap entri `jadibotSessions`:
  - lewati jika sudah aktif, sedang pairing, atau nomor sedang direservasi;
  - creds hilang/rusak -> hapus folder + entri (sesi tidak mungkin hidup);
  - creds valid -> buka store (`prepare_store`), connect, tunggu ready dengan
    batas waktu, lalu masukkan ke `state.aktif`.
  - gagal connect karena jaringan/WhatsApp -> lepas reservation, **jangan**
    hapus creds/session/entri; log warning. Percobaan berikutnya terjadi saat
    restart berikutnya. 401 sebelum `Connected` juga tidak memicu purge.
- Generation restore memakai jalur reservation khusus yang mengabaikan entri
  yang sedang dipulihkan saat menghitung limit.
- Restore menghidupkan **semua** entri persisten yang punya creds, termasuk
  bila owner sudah menurunkan limit baru; limit hanya menghalangi pairing baru.
- Entri duplikat/owner tidak valid dibuang.
- Saat startup, direktori di bawah `storage/jadibot` yang tidak punya
  `creds.json` dihapus; entri tanpa folder/creds dihapus dari settings.

### Batas RAM

- `ConnectionParams` mendapat `signal_cache_max_entries: Option<usize>`.
- Bot utama memakai default SDK (2000). Jadibot memakai
  `JADIBOT_SIGNAL_CACHE_MAX`, default **256**, diteruskan ke
  `CacheConfig::signal_cache_max_entries`.
- Tidak ada preload seluruh tabel `sessions`; cache tetap LRU dan memuat baris
  saat dipakai.

### Hook logout / zombie

- **Tidak** memakai subscription mentah `Event::LoggedOut`: itu akan menghapus
  sesi saat 401 palsu yang masih dalam grace.
- `ConnectionParams` mendapat:
  - `tahan_logout_sebelum_siap: bool` (main `false`, jadibot `true`);
  - `on_trusted_logout: Option<Arc<dyn Fn() + Send + Sync>>` (main `None`).
- `FalseLogoutGuard` tetap satu-satunya pemutus 401 vs logout asli. Purge
  handler di-gate:
  - sebelum `Connected`: jadibot hanya mencatat warning, tidak purge, tidak
    memanggil callback;
  - sesudah `Connected`: purge seperti biasa lalu panggil `on_trusted_logout`.
- Callback jadibot menjadwalkan `cleanup_session_setelah_logout(scope)` di
  runtime yang sama: tanpa `logout()` ulang, shutdown handle, hapus folder,
  hapus scope Turso, hapus entri `jadibotSessions`.
- Cleanup idempoten, jadi tombol stop yang berjalan bersamaan tidak deadlock
  atau menghapus dua kali.

### `session_cleanup` (dipakai plugin + task runtime)

Modul baru `lib/oktz-wa/session_cleanup.rs`, fungsi async
`bersihkan(db_path, now_secs) -> CleanupReport`.

Urutan:
1. Panggil `oktz_store::session_db::prune_expired` untuk:
   `msg_secrets` kedaluwarsa, `sent_messages` > 7 hari,
   `pending_inbound_messages` > 7 hari.
2. Query diesel untuk pembersihan lanjutan:
   - `prekeys`: hapus hanya record yang gagal didekode
     (`PreKeyRecord::deserialize`); record valid tidak disentuh.
   - `identities`: hapus baris yang panjang key bukan 32 byte.
   - `sessions`: hapus blob kosong; hapus sesi perangkat (`device > 0`)
     yang tidak ada di `device_registry` **hanya jika** registry user itu
     segar <= 7 hari dan daftar device tidak kosong.
   - `sender_key_devices`: hapus child row `updated_at` > 30 hari.
   - `device_registry`: hapus baris `updated_at` > 30 hari.
   - `base_keys`: hapus `created_at` > 7 hari (idempoten dengan keepalive).
3. Kembalikan hitungan per kategori.

Yang **tidak** dihapus: prekey valid yang belum/telah diupload, signed prekey,
session tanpa registry segar, identity valid, sender key valid, app-state.

### Task runtime

- `spawn_prune_task(store, db_path)` sekarang:
  - tiap 10 menit prune `tc_tokens` (perilaku lama, interval lebih rapat);
  - jalankan `session_cleanup::bersihkan(db_path, now)` di `spawn_blocking`.
- Log `tracing::info!` hanya jika ada baris terhapus, contoh:
  `[sesi] prune db=... msg_secrets=12 sent=4 pending=1 prekey_rusak=2 sesi_yatim=1 child_basi=3`.
- Task di-abort oleh `OpsPenutup` yang sudah ada.

### `.clearsessiondb`

- Scan `OKTZ_DB_DIR`/`database/wa` untuk `oktz-run.db` (lama) dan
  `storage/jadibot/*/*/session.db` (baru).
- Untuk setiap DB panggil `session_cleanup::bersihkan`.
- Hapus karantina `*.broken-*` seperti sekarang.
- Hapus folder jadibot **hanya jika tidak punya `creds.json` DAN tidak punya
  `session.db`**, dan mtime folder > 1 jam. Folder creds-only tetap (DB bisa
  dibangun ulang); folder pairing yang sedang berjalan punya `session.db` dan
  tidak disentuh. Command tidak menghapus entri `jadibotSessions`; itu urusan
  manager.
- Turso cleanup tetap seperti sekarang (backup/legacy).
- Balasan mengikuti gaya UI lama, menambah baris:
  `prekey rusak`, `sesi yatim`, `child basi`, `registry basi`, `DB jadibot`.
- Command tetap owner-only, cooldown sama.

## File yang disentuh

- `lib/oktz-wa/jadibot.rs`
- `lib/oktz-wa/bot.rs`
- `lib/oktz-wa/pairing_run.rs`
- `lib/oktz-wa/lib.rs`
- `lib/oktz-wa/session_cleanup.rs` (baru)
- `plugin/src/owner/clearsessiondb.rs`
- `lib/oktz-store/session_db.rs` hanya jika perlu mengekspos hitungan
- test terkait di file di atas

## Test

- Path baru + migrasi folder lama (rename, target sudah ada, folder hilang).
- Entri restore dengan creds hilang dihapus; creds valid tidak dihapus saat
  connect gagal.
- 401 sebelum siap pada koneksi jadibot tidak memicu purge/callback; 401
  sesudah siap memicu purge + cleanup entry sekali.
- Folder creds-only tidak dihapus `.clearsessiondb`; folder tanpa creds+db
  yang masih baru tidak dihapus.
- `signal_cache_max_entries` jadibot = 256 dan main = None.
- `session_cleanup` di SQLite temp:
  - prekey rusak dihapus, prekey valid utuh;
  - session yatim dihapus hanya saat registry segar dan device tidak ada;
  - registry basi tidak menghapus session;
  - child `sender_key_devices` basi dihapus, yang baru utuh;
  - msg_secrets/sent/pending kedaluwarsa dihapus.
- `.clearsessiondb`: laporan memuat kategori baru; DB jadibot ikut diproses;
  help tidak menyentuh disk; session aktif tidak dihapus.
- `cargo fmt --all`, `cargo clippy --release --all-targets`,
  `cargo check`; test penuh di CI.

## Review Focus

- Restore gagal tidak boleh menghapus session yang masih sah.
- Migrasi path tidak boleh menimpa session baru.
- Prekey valid tidak boleh dihapus massal.
- Session tanpa registry segar tidak boleh dihapus.
- Task prune tidak boleh memblokir current-thread runtime.
- Logout palsu (401 transien) tidak boleh memicu cleanup.
