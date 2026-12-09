# Desain: akses premium/partner ber-expiry dengan auto-remove

## Intent

Rust port commands `.addprem`/`.addpartner` belum solid: durasi hanya tampil di teks, key store tidak sinkron dengan gate dan command cek, dan tidak ada mekanisme habis. Tujuan: satu sumber kebenaran status premium/partner, akses berhenti tepat saat expired, dan entri expired terhapus otomatis tanpa restart atau command manual.

## Goals

- `.addprem <target> [durasi]` menyimpan `expired`; `.addpartner` juga.
- Gate router berhenti memberi akses setelah `expired`.
- Entri expired dihapus dari store otomatis saat bot aktif.
- `.cekprem`, `.cekpartner`, `.listprem`, `.listpartner`, `.cekowner` konsisten dengan gate.
- `.cekowner` mengenali owner dari `OWNER_NUMBERS`/`owner.json`/`ownerNumbers`, bukan hanya `settings.owner`.
- Data lama (string, `premium`, `partner`, `partnerList`, `premium.json`, `partner.json`) tetap terbaca.

## Non-goals

- Mengimplementasikan `.addowner` (tetap stub; owner dari `OWNER_NUMBERS`/`owner.json`).
- Memperbaiki bug `akses.rs` yang menyalin snapshot user ke target.
- Menambah command baru; `.addprem`/`.addpartner` sudah ada.
- Mengubah meta `is_premium` pada `.cekprem`/`.cekpartner`/`.cekowner`.

## Constraints

- Ikut pola plugin Rust yang ada; `Mutation::SetSetting` menulis ke `settings[KEY]`.
- Tanpa dependency baru; hemat RAM/CPU (panel Pterodactyl).
- `load_identity()` dipanggil saat boot; `refresh_identity_premium()` dipanggil setelah mutasi.
- `Permission::check()` sudah menangani urutan owner → partner → premium; tidak diubah.

## Pendekatan

1. **Reparasi minimal** — satukan key, filter expired saat baca, prune hanya saat command dipanggil. Expired bisa menunggu lama di store.
2. **Sweep pipeline (dipilih)** — seperti (1) `+` sweep periodik ringan di `Pipeline::process()` yang menghapus entri expired dan menyegarkan identity. Auto-remove benar-benar berjalan tanpa command.
3. **Modul akses terpusat + file terpisah** — helper bersama lintas crate dan state pindah ke `premium.json`/`partner.json`. Lebih rapi, tapi menyentuh loader, pipeline, dan banyak plugin; overkill.

Pilihan: **(2)**. Alasan: kebutuhan user adalah "habis auto remove", bukan sekadar tampilan. Biayanya kecil: iterasi dua array kecil maksimal sekali per menit, tulis hanya saat ada perubahan.

## Design

### State kanonik

```
settings.premiumUsers: [
  { "id": "628...", "expired": <ms>, "addedAt": <ms> },
  "628..." // legacy, permanen
]
settings.partnerUsers: [{ "id": "628...", "expired": <ms>, "addedAt": <ms> }]
```

- `expired` null/tidak ada = permanen (kompatibel data lama).
- Reader menerima string atau objek (`id`/`jid`/`number`) dan menormalkan nomor: buang `@...` dan sufiks device, `08…` → `62…`.
- Key kanonik menang: kalau `premiumUsers`/`partnerUsers` ada (walau array kosong), fallback legacy diabaikan. Penulisan pertama memindahkan entri legacy aktif ke kanonik supaya tidak hilang.
- Penulis baru hanya memakai `premiumUsers`/`partnerUsers`. Key lama (`premium`, `partner`, `partnerList`) dan file `premium.json`/`partner.json` dibaca sebagai fallback, tidak ditulis lagi.

### Parser durasi

- `.addprem`: tetap pakai parser `h/hari`, `j/jam`, `m/menit`, `d/detik`, default 30 hari; `saturating_mul` untuk menghindari overflow.
- `.addpartner`: tetap `[hari]` ≤ 4 digit, default 30 hari.
- `expired = now_ms() + durasi`. Perpanjangan hanya menjumlahkan dari `expired` lama jika masih aktif; kalau sudah expired, mulai dari `now`.

### Gate

- `load_identity()` membaca `settings.premiumUsers`/`settings.partnerUsers` di dalam objek `settings` (perbaikan bug: sekarang membaca key root), plus fallback lama dengan aturan precedence di atas, lalu membuang entri yang `expired <= now`.
- `refresh_identity_premium()` menerima entri string/objek dari hasil gabungan yang sama dengan boot, membuang yang expired, lalu menjaga inheritance owner ∪ partner ⊆ premium. Call site mutasi tetap mengirim array kanonik karena array itu sudah berisi hasil migrasi legacy.
- Direct premium yang expired dihapus, tetapi owner/partner aktif tetap berstatus premium lewat inheritance; `.cekprem`/`.cekowner` menampilkan sumbernya.
- `Permission::check()` tidak diubah.

### Auto-remove

- `Pipeline` menyimpan `last_sweep_ms`.
- Di awal `Pipeline::process()`, bila `now - last_sweep_ms >= 60_000`, jalankan sweep sekali.
- Sweep:
  1. Baca array kanonik dari store.
  2. Pisahkan aktif vs expired.
  3. Jika ada yang expired, `ctx.apply` dengan `SetSetting` untuk array yang sudah dipangkas + `SetUser { isPremium: false }`/`SetUser { isPartner: false }` untuk user yang dihapus.
  4. Panggil `refresh_identity_premium()` dengan array aktif.
- Sweep tanpa expired = nol write.
- Boot tidak menulis: `load_identity()` hanya memfilter, sehingga akses expired sudah mati sebelum sweep pertama.

### Command

- `.addprem`/`.addpartner`: menulis entri objek dengan `expired`/`addedAt`, teks balasan menampilkan tanggal habis.
- `.delprem`/`.delpartner`: menghapus dari key kanonik + mematikan flag user.
- `.listprem`/`.listpartner`: hanya menampilkan yang aktif; sisa hari dihitung dari `expired`.
- `.cekprem`/`.cekpartner`: membaca key kanonik + fallback; expired dianggap tidak punya status langsung, tapi inheritance owner/partner tetap ditampilkan.
- `.cekowner`: owner detection memakai `ctx.config().owner.number` (`OWNER_NUMBERS`), `ctx.db_owners` (`owner.json`), dan `ctx.setting("ownerNumbers")`; partner/premium tetap memakai aturan expiry di atas.

### Test

- Unit plugin: mutasi `.addprem` berisi `expired` ≈ `now + durasi`; `.addpartner` menulis `partnerUsers`; renew dari expired mulai dari `now`; list/cek mengabaikan expired.
- Unit pipeline: `load_identity()` menolak entri expired; `refresh_identity_premium()` menolak entri expired; sweep menghapus entri + mematikan flag; sweep bersih tidak menulis.
- Unit `.cekowner`: owner dari config/DB/setting dikenali; expired premium tidak menghilangkan role owner/partner.
- Verifikasi: `cargo fmt`, `cargo clippy --release --all-targets`, `cargo check`, test terfokus. Build release penuh diserahkan ke CI.

## Keputusan builder

- Format tanggal memakai helper `crate::common::date_long` yang sudah ada.
- Helper parsing expiry di pipeline ditulis lokal (beberapa baris) karena `oktz-wa` tidak boleh bergantung pada crate `plugin`.
- Interval sweep 60 detik; tidak ada opsi konfigurasi.
- Flag `isPremium`/`isPartner` ikut dimatikan agar helper ad-hoc (`profile`, `energi`, `koin`, `hourly`, `buyfitur`) tidak menyimpan status basi.

## Builder check

Selesai. Empat pertanyaan reviewer: precedence fallback, scope refresh, inheritance vs expired direct entry, dan sumber owner `.cekowner`. Semua sudah dijawab di dokumen ini.
