# Jadibot: kode pairing 5 menit, notif gagal, tombol batal

## Intent

Tiga tambahan pada `.jadibot`:

1. Kode pairing hanya berlaku 5 menit. Kalau dibiarkan, pairing dihentikan dan
   user mendapat notif gagal.
2. Kalau pairing sukses tetapi koneksi awal jadibot gagal, perangkat di-logout
   dan semua state sesi dihapus, lalu user dinotifikasi.
3. Balasan `.jadibot` punya tombol quick-reply "Batalkan" untuk membatalkan
   pairing yang masih menunggu.

## Goals

- Batas kode tepat 300 detik sejak kode terbit, tidak mengikuti timeout library
  yang bisa lebih pendek.
- Jalur gagal memakai satu pembersihan penuh yang sudah ada: logout → stop task →
  hapus folder lokal → hapus scope Turso → hapus entri `jadibotSessions`.
- Notif gagal/kedaluwarsa dikirim ke chat tempat `.jadibot` diketik.
- Tombol batal membatalkan hanya pairing nomor itu, tanpa menyentuh sesi lain.

## Non-goals

- Watchdog untuk sesi yang sudah online lalu putus di tengah jalan. Hanya
  kegagalan connect awal setelah pairing.
- Notif ke nomor target.
- Mengubah batas 2 nomor/user, limit global, guard RSS, atau cooldown 600.

## Constraints

- Panel 1 GB / 1 core. Tidak ada task baru per sesi selain task pairing yang
  memang sudah ada.
- Tanpa dependency baru.
- Scope `main` tidak boleh tersentuh.
- Notif memakai socket bot utama yang sudah dipegang `Ctx`, bukan client jadibot.

## Approach (dipilih)

**Manager menyimpan `Arc<dyn Sock>` + chat JID per pairing.**

- `JadibotControl::jadibot_start` menerima `chat: &str` dan
  `Arc<dyn Sock>` dari `Ctx`.
- `Pairing` menyimpan notifier `{ chat, sock }`.
- Pengiriman notif dari task background lewat
  `tokio::task::spawn_blocking` (aman di runtime current-thread 1 core) memakai
  `Sock::kirim_ke`.
- `JadibotControl::jadibot_cancel(owner, number)` baru; implementasinya memanggil
  `cleanup_session(scope_jadibot(owner, number))` yang sudah menangani abort
  pairing, hapus folder, Turso, dan entri.

Alternatif yang ditolak: outbox/event queue ke pipeline utama (plumbing baru,
lebih banyak permukaan bug) dan callback closure per start (sulit diuji,
signature trait tetap berubah).

## Perilaku

### Kedaluwarsa 5 menit

- `KODE_TTL = 300s`; deadline `proses_pairing` selalu `KODE_TTL`, bukan
  `timeout_secs` dari library.
- `RESERVATION_TTL` naik dari 300 ke 330 detik supaya reservasi/kunci nomor
  hidup 30 detik lebih lama dari kode; pembersihan selalu menang atas pruning.
- Saat deadline tercapai: abort pairing, lepas reservasi + kunci nomor, hapus
  folder, hapus scope Turso, lalu kirim notif:
  `❌ Kode pairing untuk nomor <n> kedaluwarsa setelah 5 menit. Sesi dibatalkan. Jalankan .jadibot lagi untuk kode baru.`

### Gagal connect setelah pairing sukses

- `selesaikan_pairing` memberi `on_ready` oneshot ke
  `connect_device_with_params`, lalu menunggu sinyal siap maksimal 60 detik.
- Siap → sesi disimpan seperti sekarang.
- Tidak siap / connect error → `client.logout()` best-effort dengan timeout
  10 detik, `ops.hentikan()`, abort handle, hapus folder, hapus scope Turso,
  lepas reservasi, lalu notif:
  `❌ Pairing nomor <n> sempat terhubung tetapi koneksi awal gagal. Perangkat sudah di-logout dan sesi dihapus.`
- Kalau `connect_device_with_params` mengembalikan error sebelum ada client,
  logout dilewati; pembersihan lain tetap jalan.

### Tombol batal

- Balasan `.jadibot` (baik pairing nomor sendiri maupun setelah kode dikirim ke
  nomor target) menjadi kartu interaktif dengan satu quick-reply:
  label `Batalkan`, id `.bataljadibot <nomor>`.
- Command baru `plugin/src/main/bataljadibot.rs`:
  - category `main`, cooldown 5, bukan owner, bukan premium (harus tetap bisa
    dipakai kalau premium baru habis).
  - `owner = id_dari_target(ctx.sender)`, `number = id_dari_target(args[0])`.
  - Tidak ada argument → pesan cara pakai.
  - Panggil `jadibot_cancel(owner, number)`; `Ok(true)` → "Pairing jadibot nomor
    <n> dibatalkan."; `Ok(false)` → "Tidak ada pairing jadibot yang menunggu
    untuk nomor <n>."
- Pembatalan manual tidak mengirim notif gagal; balasan command sudah cukup.

### Notif

- Hanya untuk jalur async: kedaluwarsa, `PairEvent::Failed`, dan gagal connect
  awal.
- Pairing yang dibatalkan user tidak mengirim notif.
- Kirim gagal hanya di-log, tidak menggagalkan cleanup.

## File yang disentuh

- `lib/oktz-plugin-api/jadibot.rs` — signature `jadibot_start`, method
  `jadibot_cancel`, update `JadibotMati`.
- `lib/oktz-wa/jadibot.rs` — `KODE_TTL`, `RESERVATION_TTL`, `Notif` di
  `Pairing`, `on_ready` + timeout, notif, `jadibot_cancel` di `JadibotApi`.
- `plugin/src/main/jadibot.rs` — kirim `ctx.chat` + `ctx.sock`, balasan
  interaktif dengan tombol batal.
- `plugin/src/main/bataljadibot.rs` (baru) + `plugin/src/main/mod.rs`.
- `plugin/src/test_jadibot.rs` — stub menyesuaikan signature, helper notif.
- Test baru di tiap file.

## Testing

- `KODE_TTL == 300s` dan deadline pairing memakai nilai itu (unit).
- Expiry: pairing dengan `batas` pendek + notifier stub → notif gagal terkirim,
  folder/reservasi bersih, tidak ada `jadibotSessions`.
- Cancel: reservasi/pairing dibuat, `jadibot_cancel` → `Ok(true)`, kunci nomor
  bebas lagi, artefak hilang, tidak ada notif.
- `.jadibot` reply memuat tombol `Batalkan` dengan id `.bataljadibot <nomor>`;
  `.bataljadibot 6282` memanggil cancel dengan owner/nomor benar.
- Jalur `on_ready` timeout diuji dengan helper yang bisa disuntik (tanpa
  jaringan); kalau `Client` tidak bisa dibuat offline, uji pembersihan tanpa
  client dan catat batasannya di laporan.
- Regresi: seluruh test `jadibot::tests`, test plugin jadibot, workspace.

## Risiko

- Kode WhatsApp sendiri bisa mati lebih cepat dari 5 menit; kita tetap menunggu
  5 menit lalu memberi notif gagal. Ini sesuai permintaan, bukan janji bahwa
  kode tetap valid 5 menit di sisi WhatsApp.
- `logout()` saat connect gagal bisa gagal karena socket belum siap; notif tetap
  dikirim dan state lokal tetap dihapus. Perangkat mungkin perlu dihapus manual
  di WhatsApp jika unlink gagal.
