# Perbaikan `.swm`: Sticker Rusak dan Sound Sticker

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** `.swm`/`.wm` menghasilkan sticker yang valid dan mempertahankan audio saat mengedit sound sticker.

**Architecture:** Perbaiki penulisan EXIF agar mempertahankan payload `VP8X` asli (seperti `writeExif` JS), lalu tambahkan jalur unduh audio kutipan di `MediaFetch` dan pakai di handler `.swm`.

**Tech Stack:** Rust, `oktz-plugin-api`, `oktz-wa`, protobuf `waproto`, `image`.

**Spec:** `docs/superpowers/specs/` tidak ada; desain disetujui di percakapan 2026-12-06.

## Global Constraints

- Jangan menambah dependency baru.
- Perubahan kecil dan fokus; jangan refactor di luar kebutuhan.
- Jalankan `cargo fmt` dan `cargo clippy --release --all-targets` sebelum commit.
- Identitas commit `OktzO <oktznih@outlook.com>`.
- Jangan commit secret.

## Review Focus

- Sticker dengan `VP8X` asli tetapi RIFF size 0/stale tidak boleh kehilangan `VP8X`.
- Sticker animasi (`VP8X` flag `0x02` atau chunk `ANIM`) tetap animasi setelah ditempel EXIF.
- `.swm` pada sound sticker harus mengirim `StickerMessage.audioMessage`.
- `.swm` pada sticker tanpa audio tetap berfungsi dan tidak error.
- `.swm` pada kutipan biasa (bukan sticker) tetap menolak dengan pesan lama.

---

### Task 1: Pertahankan `VP8X` asli di `tempel_metadata_stiker`

**Files:**
- Modify: `lib/oktz-plugin-api/sticker.rs:455-572`
- Test: `lib/oktz-plugin-api/sticker.rs`

**Interfaces:**
- Produces: `pub fn tempel_metadata_stiker(webp: &[u8], packname: &str, author: &str, emojis: &[&str]) -> Result<Vec<u8>, String>` tetap sama.
- Produces: `fn webp_dimensions(data: &[u8]) -> (u32, u32)` tetap privat.

- [ ] **Step 1: Tulis test gagal**

Test `vp8x_asli_dipertahankan_walau_riff_size_nol`:
- Bangun body `VP8X` payload `[0x10,0,0,0, 0x63,0,0, 0x63,0,0]` + `VP8L` minimal.
- Set RIFF size di input ke `0`.
- Panggil `tempel_metadata_stiker`.
- Assert payload `VP8X` output byte 0 = `0x18`, byte 4..7 = `0x63,0,0`, byte 7..10 = `0x63,0,0`.

- [ ] **Step 2: Jalankan test, pastikan gagal**

Run: `cargo test -p oktz-plugin-api vp8x_asli_dipertahankan -- --nocapture`
Expected: FAIL (`VP8X` hilang atau dimensi berubah).

- [ ] **Step 3: Implementasi**

Di `tempel_metadata_stiker`:
- Ambil `VP8X` yang ada dari `chunks`.
- Kalau ada, clone payload-nya dan OR byte pertama dengan `0x08`.
- Kalau tidak ada, bangun payload 10 byte dari `webp_dimensions(clean)`; jika lebar/tinggi `0`, pakai `512x512`.
- Di `find_chunk`, scan sampai `data.len()` (jangan bergantung RIFF size).

- [ ] **Step 4: Jalankan test**

Run: `cargo test -p oktz-plugin-api vp8x -- --nocapture`
Expected: PASS, termasuk test lama `animated_sticker_keeps_animation_bit` dan `alpha_sticker_without_vp8x_sets_rfc_flag_bits`.

- [ ] **Step 5: Commit**

```bash
git add lib/oktz-plugin-api/sticker.rs
git commit -m "fix(sticker): pertahankan VP8X asli saat tempel EXIF"
```

### Task 2: MediaFetch bisa unduh audio sticker kutipan

**Files:**
- Modify: `lib/oktz-plugin-api/registry.rs:2167-2193`
- Modify: `lib/oktz-wa/media_fetch.rs:194-319`
- Test: `lib/oktz-wa/media_fetch.rs`

**Interfaces:**
- Produces: `fn MediaFetch::download_quoted_audio(&self) -> Result<Vec<u8>, MediaError>` dengan default `Err`.
- Produces: `Ctx::download_quoted_audio(&self) -> Result<Vec<u8>, MediaError>`.
- Consumes: field `StickerMessage.audio` tipe `wa::message::sticker_message::Audio`.

- [ ] **Step 1: Tulis test gagal**

Test `kutipan_sound_sticker_menyimpan_audio`:
- Bangun `wa::Message` dengan `audio_sticker_message` wrapper berisi `sticker_message`.
- Isi `sticker_message.audio` dengan `AudioMessage { mimetype: Some("audio/ogg; codecs=opus"), media_key: Some(vec![1]), direct_path: Some("/v/audio"), file_sha256: Some(vec![2]), .. }`.
- Assert `quoted_audio_of(&pesan)` menghasilkan `MediaData` kind `Audio` dan `direct_path()` = `/v/audio`.

- [ ] **Step 2: Jalankan test, pastikan gagal**

Run: `cargo test -p oktz-wa kutipan_sound_sticker -- --nocapture`
Expected: FAIL (`quoted_audio_of` belum ada).

- [ ] **Step 3: Implementasi**

- Tambah `fn quoted_audio_of(m: &wa::Message) -> Option<MediaData>` di `media_fetch.rs`; ambil `ContextInfo.quoted_message`, unwrap `get_base_message()`, baca `sticker_message.audio`.
- Tambah field `quoted_audio: Option<MediaData>` ke `WaMediaFetch`; isi di `ctx_media` dari `quoted_audio_of`.
- Extract helper unduh yang sama (`validasi_kunci` + `bridge::blokir`).
- Implement `MediaFetch::download_quoted_audio` di `WaMediaFetch`.
- Tambah default method di trait `MediaFetch` dan method `Ctx::download_quoted_audio`.

- [ ] **Step 4: Jalankan test**

Run: `cargo test -p oktz-wa media_fetch -- --nocapture`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add lib/oktz-plugin-api/registry.rs lib/oktz-wa/media_fetch.rs
git commit -m "feat(media): unduh audio sticker dari kutipan"
```

### Task 3: `.swm` pertahankan audio dan animasi

**Files:**
- Modify: `plugin/src/sticker/swm.rs`
- Modify: `plugin/src/sticker/saudio.rs` (jadikan `webp_beranimasi` `pub(crate)`)
- Test: `plugin/src/sticker/swm.rs`

**Interfaces:**
- Consumes: `Ctx::download_quoted_audio`, `StickerOpsi::with_audio`, `StickerOpsi::with_animated`, `saudio::webp_beranimasi`.
- Produces: perilaku handler `.swm` tetap `Reply`.

- [ ] **Step 1: Tulis test gagal**

Di `plugin/src/sticker/swm.rs`:
- Ubah `run` agar menerima `Arc<dyn MediaFetch>`.
- Tambah `UnduhAudio` yang mengembalikan sticker + audio.
- Test `sound_sticker_mempertahankan_audio`: reply sticker, panggil `.swm Foto-AI`, assert `Reply::Sticker.opsi.audio` berisi byte audio dan `mimetype` = `audio/ogg; codecs=opus`.
- Test `sticker_animasi_tetap_animasi`: pakai WebP dengan `VP8X` flag `0x02` + `ANIM`/`ANMF`, assert `opsi.animated` true.

- [ ] **Step 2: Jalankan test, pastikan gagal**

Run: `cargo test -p oktz-plugins swm -- --nocapture`
Expected: FAIL (audio `None`, animated `false`).

- [ ] **Step 3: Implementasi**

- `saudio.rs`: `pub(crate) fn webp_beranimasi`.
- `swm.rs`: `siapkan` mengembalikan `(Vec<u8>, bool)`; tempel EXIF lalu deteksi animasi.
- Handler: baca `ctx.download_quoted_audio()`; kalau `Ok` dan tidak kosong, `opsi = opsi.with_audio(MediaSource::bytes(audio).with_mimetype("audio/ogg; codecs=opus"))`.
- Set `.with_animated(animasi)`.

- [ ] **Step 4: Jalankan test**

Run: `cargo test -p oktz-plugins swm -- --nocapture`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add plugin/src/sticker/swm.rs plugin/src/sticker/saudio.rs
git commit -m "fix(swm): sticker valid dan audio sound sticker ikut dipertahankan"
```

## Verifikasi Akhir

- [ ] `cargo fmt --all`
- [ ] `cargo test -p oktz-plugin-api sticker`
- [ ] `cargo test -p oktz-wa media_fetch`
- [ ] `cargo test -p oktz-plugins swm`
- [ ] `cargo clippy --release --all-targets`
- [ ] Push dan pastikan CI + release aset terbaru.
