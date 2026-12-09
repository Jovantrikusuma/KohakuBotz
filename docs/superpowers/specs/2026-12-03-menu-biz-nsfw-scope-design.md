# Desain: hilangkan banner Meta di kartu menu & scope NSFW per-grup

Tanggal: 2026-12-03

## Intent

Dua masalah yang saling lepas tapi rilis bareng:

1. `.menu` (dan kartu native-flow lain) menampilkan banner WhatsApp:
   “Bisnis ini menggunakan layanan aman dari perusahaan Meta untuk
   mengelola pesan ini”. User ingin tombol/header/footer tetap ada, yang
   dibuang hanya banner-nya.
2. Fitur NSFW saat ini premium-only di semua tempat dan tidak punya
   pengaturan per-grup. User ingin: di private tetap premium; di grup semua
   anggota bisa memakai **hanya di grup yang menyalakan fiturnya**; yang
   boleh menyalakan adalah admin grup + premium, dengan owner bot
   dikecualikan dari syarat admin **dan** dari syarat premium.

## Goals

- Kartu menu tetap dirender dengan tombol, tanpa banner layanan aman Meta.
- `.nsfw on/off` mengatur flag per-grup; grup lain tidak terpengaruh.
- Command NSFW di grup jalan untuk semua anggota saat flag `on`, dan ditolak
  untuk non-premium saat flag `off`/belum diset. User premium tetap bisa
  memakai NSFW di grup mana pun.
- Command NSFW di private tetap premium-only.
- Daftar/menu NSFW menyebut `.nsfw on/off` dan syarat aktivasinya.

## Non-goals

- Tidak mengubah perilaku kartu non-menu selain menghilangkan atribut `<biz>`
  yang memicu banner (efek samping yang diinginkan).
- Tidak menambah sistem premium baru; memakai `settings.premiumUsers` dan
  helper yang sudah ada.
- Tidak menyimpan state NSFW di file/DB baru — pakai `groups[chat]` yang
  sudah ada.
- Tidak mengubah routing plugin secara umum.

## Constraints

- whatsapp-rust 0.8 menyisipkan `<biz actual_actors="2" host_storage="2"
  privacy_mode_ts=...>` + `<quality_control source_type="third_party">`
  dari dalam `Client::send`. Fungsinya privat; `SendOptions` tidak punya
  opsi matikan; node `<biz>` dari caller ditolak sebagai duplikat.
- `Client::send_node` publik, tapi butuh stanza lengkap terenkripsi — tidak
  realistis untuk kartu.
- `permission::check` membypass owner/partner dari aturan premium, dan
  `Identity` menandai owner sebagai premium otomatis. Cek premium manual
  diperlukan kalau sebuah aturan harus ketat.
- User memutuskan: di grup yang belum aktif, premium (serta owner/partner
  sesuai gate existing) **tetap boleh** memakai NSFW. Flag `on` membuka
  akses untuk non-premium.
- User memutuskan: owner bebas tanpa premium untuk menyalakan `.nsfw`,
  partner mengikuti perlakuan premium sistem yang ada.
- `GroupState` saat ini hanya `game`/`rpg`, diparse dari `groups[chat]`.
- Semua command NSFW sudah ber-category `nsfw` di metadata plugin.

## Approaches

### 1. Banner Meta

- **A — Patch dependency (dipilih).** Vendor `whatsapp-rust` 0.8 ke
  `vendor/whatsapp-rust`, tambah `[patch.crates-io]`, ubah hanya
  `infer_biz_node`/`build_nested_biz` supaya menghasilkan `<biz>` minimal
  (`biz > interactive(native_flow v=1) > native_flow(v=9,name=mixed)`,
  tanpa atribut bisnis dan tanpa `quality_control`). Ini persis bentuk yang
  dipakai bot sebelum 0.8 lewat helper `biz_node()` lama, jadi risiko klien
  tidak merender kecil. Berlaku untuk semua kartu. Biaya: source crate
  ~15 MB di repo dan release binary perlu dibangun ulang.
- **B — Ubah `.menu` jadi teks.** Paling cepat, tapi tombol kategori hilang
  dan `.menucat`/`.allmenu` tetap berbanner. Ditolak: user minta hanya
  banner-nya yang hilang.
- **C — Kirim stanza manual via `send_node`.** Menolak duplikat `<biz>`, tapi
  harus merakit/enkripsi stanza sendiri. Ditolak: terlalu invasif.

### 2. NSFW

- **A — Gate pusat di `oktz-router` + parser `oktz-wa` (dipilih).** Tambah
  `nsfw: Option<bool>` ke `GroupState`, parse `groups[chat].nsfw`, tambah
  `DenyReason::NsfwDisabled` + pesan konfigurasi, dan aturan: untuk
  `category == "nsfw"`, lewati deny premium di grup yang flag-nya `on`;
  kalau flag bukan `true`, tolak hanya caller non-premium/non-owner/
  non-partner/tanpa access, kecuali plugin `.nsfw` itu sendiri. Menimpa
  semua command NSFW sekaligus, termasuk yang ditambahkan kemudian. Biaya:
  menyentuh 3 crate + test.
- **B — Helper cek di tiap handler plugin.** Lebih lokal, tapi harus
  dipanggil manual di ~17 command dan mudah terlewat. Ditolak.
- **C — Flag global `settings.nsfw`.** Ditolak: tidak memenuhi syarat
  per-grup.

## Design

### Kartu / banner

1. Salin source `whatsapp-rust` 0.8.0 ke `vendor/whatsapp-rust`; daftarkan
   di `[patch.crates-io]` root. Dependency lain tetap dari crates.io.
2. Di `src/send/mod.rs` vendored, ubah `build_nested_biz` menjadi node
   minimal tanpa atribut dan tanpa `quality_control`; `infer_biz_node`
   tetap memanggilnya untuk kategori `Mixed`. Biarkan validasi duplikat
   apa adanya.
3. Tidak ada perubahan di `lib/oktz-wa/cards.rs` maupun `pipeline.rs` —
   `extra_nodes` tetap kosong, `biz_node()` tetap helper CLI/probe.
4. Test integrasi `tests/menu_card.rs` tetap mengharapkan kartu native-flow;
   tambah test yang memeriksa node `<biz>` hasil inferensi tidak punya
   atribut bisnis / anak `quality_control` (unit test di vendored crate
   atau test pipeline bila bisa diobservasi).

### NSFW

1. Command baru `.nsfw on|off` di `plugin/src/nsfw/mod.rs`, metadata:
   `name="nsfw"`, `category="nsfw"` (supaya otomatis masuk daftar kategori
   di `menu.rs`/`menucat.rs`/`allmenu.rs`), `is_group=true`,
   `is_private=false`, tanpa `is_premium`/`is_admin` di metadata.
   `permission::check` mengecualikan `m.name == "nsfw"` dari aturan
   `NsfwDisabled` supaya perintah itu bisa menyalakan flag dari grup yang
   belum aktif.
2. Handler:
   - terima hanya `on`/`off` (case-insensitive), selain itu kirim petunjuk;
   - izinkan kalau `ctx.is_owner` **atau**
     (`ctx.roster.is_admin(&ctx.sender)` && premium). Sumber premium =
     `settings.premiumUsers` + fallback `premium.json`/legacy + partner,
     bukan `ctx.is_premium` (owner auto-premium);
   - tulis `Mutation::SetGroup { jid: ctx.chat, data: {"nsfw": bool} }`
     dengan clone `ctx.group_data` seperti pola `antiremove`/`fisch`.
3. `lib/oktz-wa/pipeline.rs::group_state_from` juga membaca
   `g.get("nsfw").and_then(Value::as_bool)`.
4. `lib/oktz-router/permission.rs`:
   - `GroupState` dapat field `nsfw: Option<bool>`;
   - `DenyReason` dapat `NsfwDisabled` dan pesan default di
     `lib/oktz-core/config.rs`;
   - sebelum deny premium, kalau `category == "nsfw"`, `caller.is_group`,
     dan `input.group` bermakna `nsfw == Some(true)`, lewati deny premium;
   - untuk `category == "nsfw"` di grup, kembalikan `NsfwDisabled` hanya
     kalau caller bukan premium/owner/partner dan tidak punya access, serta
     flag `nsfw` bukan `Some(true)`; plugin bernama `nsfw` dikecualikan;
   - aturan ini berlaku juga saat `groups[chat]` tidak ada (flag belum
     diset), jadi tidak berada di dalam `if let Some(group)`.
5. Private tidak berubah: `group` None ⇒ premium deny tetap jalan untuk
   semua command NSFW, owner/partner masih mengikuti perilaku gate
   existing (auto-premium).
6. Menu: tambah `.nsfw on/off` ke daftar kategori NSFW di
   `plugin/src/main/menu.rs`, `menucat.rs`, `allmenu.rs`, dengan keterangan
   “private: premium / grup: aktifkan dulu (.nsfw on)”. Tidak mengubah
   bentuk kartu menu.

## Verification

- `cargo check --workspace --all-targets`, `cargo fmt --all --check`,
  `cargo clippy --workspace --all-targets`, `cargo test --workspace`.
- Test permission baru: non-premium di grup flag off / tanpa record ditolak;
  non-premium di grup flag on diizinkan; premium di grup mana pun diizinkan;
  non-premium di private ditolak; owner tanpa premium bisa toggle; admin
  tanpa premium tidak bisa toggle.
- Test parser `group_state_from` untuk `nsfw: true/false/tiada`.
- Test menu_card tetap hijau (kartu + tombol utuh).
- Burn-in manual di panel: `.menu` tanpa banner, tombol masih jalan;
  `.nsfw on` oleh admin+premium, command NSFW oleh user biasa di grup itu,
  command NSFW di grup lain ditolak, private tetap premium.

## What is left to the builder

- Menentukan teks pesan persis untuk `NsfwDisabled` dan pets `.nsfw` dari
  kosakata yang sudah ada di `config.rs`.
- Menyesuaikan unit test menu yang mengharapkan jumlah command kategori
  NSFW.
- Memilih apakah test inferensi `<biz>` ditempatkan di vendored crate atau
  di test `oktz-wa` (builder yang memutuskan yang paling murah).
