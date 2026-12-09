# NSFW tanpa API key — design

## Intent

Port plugin NSFW dari `oktz-md/` dan `Rubby-MD/` ke crate Rust `oktz-plugins`
tanpa ketergantungan `APIKEY_KYZZ`. kyzz punya kuota harian tetap (Starter 100
request/hari), rule34.xxx butuh dua credential dan ToS-nya melarang paywall,
JSON lokal `oktz-md/src/data/nsfw/` berisiko basi. Sumber yang dipilih:
NekoBot + waifu.best untuk gambar, yt-dlp + ffmpeg statis untuk video.

Konten yang melibatkan anak/anak-anakan (loli/shota) tidak masuk scope.

## Goals

- Plugin gambar NSFW tanpa key: `ass`, `hentai`, `pussy`, `tentacles`,
  `thighs`, `neko`, `gifs`, `blowjob`, `milf`, `ero`.
- Plugin video tanpa key: `pornhub`, `xnxx`, `eporner`, `r34vid`.
- Tidak ada API key baru; override biner opsional lewat env seperti ffmpeg.
- Perilaku mengikuti plugin NSFW yang sudah ada: `is_premium = true`,
  cooldown 5, energi 2, caption singkat, reaksi ✅/❌, error template.

## Non-goals

- Tidak membuat `nsfwloli`, tidak ada endpoint/tag loli atau shota.
- Tidak memakai kyzz, rule34 API, atau JSON lokal.
- Tidak mengubah plugin di luar `plugin/src/nsfw/`, `launcher.js`, dan
  workflow Release.
- Tidak membuat tombol interactive; `Reply::Interactive` belum punya tombol.

## Anti-goals

- Bot mati atau berat karena subprocess video. Handler tetap gagal sendiri
  lewat `catch_unwind`, tetapi jangan sampai menguras RAM/disk panel.
- File video sisa di disk setelah kirim.
- Mengganti biner statis Rust dengan biner dinamis.

## Constraints

- Panel: Linux x86_64, 4 vCPU / 8192 MiB; binary Rust statis.
- Handler plugin sudah dijalankan di `tokio::task::spawn_blocking` (64 thread)
  dengan `catch_unwind` (`lib/oktz-router/lib.rs`), jadi `std::process::Command`
  yang blocking boleh dipakai.
- Pipeline membatasi media 100 MiB (`BATAS_UNDUHAN_MEDIA`); yt-dlp harus
  memakai format kecil dan `--max-filesize 25M`.
- Tidak menambah dependency Rust baru. `std::process`, `serde_json`, dan
  parsing string manual cukup. Crate `plugin` **tidak** punya `regex`, jadi
  jangan pakai `regex`; pola URL dan blok flashvars diambil dengan `find` +
  `split`/`strip_prefix`.
- `yt-dlp_linux` 2026.11.23 berukuran 41 MB, dinamis terhadap glibc
  (`/lib64/ld-linux-x86-64.so.2`, GNU/Linux 3.2.0). Bukan statis. Image panel
  Pterodactyl (`nodejs_*`) berbasis Debian glibc, jadi aman; tetap jalankan
  `yt-dlp --version` setelah pasang dan catat kegagalan di log.
- yt-dlp berlisensi Unlicense; extractor pihak ketiga punya lisensi masing-
  masing. Jangan klaim berkas lisensi yang tidak ikut di aset rilis; catat
  tautan `THIRD_PARTY_LICENSES.txt` di `native/README.md`.

## Approaches

1. **Nol key (dipilih)** — NekoBot/waifu.best untuk 10 plugin gambar, yt-dlp
   untuk 3 plugin video, resolver `flashvars` untuk `r34vid`. Tidak ada kuota
   harian, tapi butuh aset biner 41 MB dan perawatan extractor.
2. **kyzz** — cakupan penuh dan video, tapi 100 request/hari dan key unik.
3. **rule34 API** — cakupan tag luas, tapi dua credential dan ToS no-paywall.

Approach 1 mengalahkan 2 dan 3 untuk tujuan utama: tidak bergantung apikey.
Kekurangannya diterima: cakupan gambar lebih sempit dan extractor bisa rusak.

## Design

### 1. Plugin gambar — `plugin/src/nsfw/online.rs`

Satu helper + tabel, bukan satu file per plugin. Tiap entri tabel berisi nama
command, provider, endpoint, dan jenis media. `macro_rules!` memancarkan
fungsi ber-atribut `#[plugin(...)]` seperti pola `paptt.rs`.

| Command | Provider | Permintaan |
|---|---|---|
| `ass` | NekoBot | `GET https://nekobot.xyz/api/image?type=ass` |
| `hentai` | NekoBot | `type=hentai` |
| `pussy` | NekoBot | `type=pussy` |
| `tentacles` | NekoBot | `type=tentacle` |
| `thighs` | NekoBot | `type=thigh` |
| `neko` | NekoBot | `type=hneko` |
| `gifs` | NekoBot | `type=pgif` |
| `ero` | waifu.best | `/images?IsNsfw=True&IncludedTags=ero` |
| `milf` | waifu.best | `/images?IsNsfw=True&IncludedTags=milf` |
| `blowjob` | waifu.best | `/images?IsNsfw=True&IncludedTags=oral` |

Respons (diverifikasi 2026-11-30):

- NekoBot: `{ success, message, color, version }`; `message` = URL media,
  mis. `https://cdn.nekobot.xyz/f/d/8/f0e6....jpg`. `success` bukan `true`
  atau `message` bukan `http…` → error.
- waifu.best: `{ items: [{ url, isNsfw, isAnimated, extension, byteSize,
  tags: [{ name, slug }] }], pageNumber, totalPages, totalCount,
  defaultPageSize, maxPageSize }`. Default `PageSize` = 1; minta
  `PageSize=50` lalu pilih indeks acak supaya tidak butuh dua request.
  `url` = CDN langsung, mis. `https://cdn.waifu.best/926.jpeg`.
  Filter `isNsfw == true` dan `items` tidak kosong.

Keduanya memakai `MediaSource::url` — tidak ada byte gambar di RAM Rust.
GIF: URL NekoBot berakhir `.gif` atau `isAnimated = true` → `Reply::video_gif`;
selain itu `Reply::image`. Caption tetap `"huuuu cabulllll"` dari JS.

Indeks acak dengan `rand` yang **sudah** jadi dependency `oktz-plugins`
(`rand::rng().random_range(0..len)`), bukan `SystemTime`; tidak ada dependency
baru dan tidak perlu request kedua.

Gate: **semua** plugin (gambar dan video) memakai `is_premium = true` di
atribut `#[plugin(...)]`, bukan cek manual di handler. Router sudah menegakkan
`permission::check` → `DenyReason::PremiumOnly` dan membalas pesan premium
(`config.rs:496`); cek manual hanya menggandakan logika dan mematikan bypass
owner/partner/`access` yang dipakai router. Premium dipilih untuk menekan
spam NSFW di grup; owner tetap bisa memakai untuk uji.

Cooldown/energi: gambar `cooldown = 5, energi = 2` (sama dengan `paptt`);
video `cooldown = 15, energi = 3`; `.pornhub` mode query `cooldown = 10,
energi = 1` kalau override terpisah tidak tersedia, biarkan satu nilai.

Kegagalan HTTP/JSON → `common::error_template(&ctx)` + reaksi ❌.

`plugin/src/nsfw/mod.rs` menambah `pub mod online;` dan mempertahankan
`pub mod paptt;` (tetap nonaktif karena endpoint 404).

### 2. Plugin video — `plugin/src/nsfw/ytdlp.rs`, `plugin/src/nsfw/rule34.rs`

Tiga command unduh (`pornhub`, `xnxx`, `eporner`) memakai runner bersama
`unduh(url)` di `ytdlp.rs`. `r34vid` memakai resolver sendiri di `rule34.rs`
dan **tidak** mengunduh file.

Resolusi biner: `OTKZ_YTDLP_PATH` → `bin/yt-dlp` → `PATH`. Tidak ada biner =
balasan error yang jelas; bot tetap hidup.

#### 2a. `unduh(url)` — pornhub/xnxx/eporner

1. Metadata: `yt-dlp -j --ignore-config --no-playlist --no-warnings
   --socket-timeout 20 --retries 1 <url>` (timeout 45 dtk).
2. Validasi: tolak bila `title`/`description`/`tags`/`categories`/`uploader`
   mengandung kata terlarang; tolak bila `duration > 1200`.
3. Unduh: `-f best[height<=360][ext=mp4]/best[height<=360]/worst`,
   `--max-filesize 25M`, `--socket-timeout 20`, `--retries 1`,
   `--ignore-config --no-playlist --no-part --no-mtime --no-cache-dir`,
   `-o <tmp>/oktz-<pid>-<nanos>.mp4`. Nama unik supaya dua request bersamaan
   tidak saling timpa; ekstensi tetap supaya pipeline dapat mimetype.
   Kalau hasil > batas, yt-dlp keluar non-zero → balas error, file parsial
   dihapus.
4. Baca file ke `MediaSource::bytes`, hapus file segera, kirim
   `Reply::video(..., caption)`.

`Command::args` tanpa shell. Timeout total 240 dtk dengan `try_wait` + `sleep`
+ `kill` (25 MB pada ~200 KB/s ≈ 2 menit). Konkurensi **satu** proses global
lewat mutex; menunggu mutex dihitung dalam timeout. Setelah `kill`, tunggu
`wait()` supaya zombie tidak menumpuk. Tidak ada dependency baru.

#### 2b. `r34vid` — resolver tanpa yt-dlp

Extractor `Rule34VideoIE` di yt-dlp 2026.11.23 **tidak berfungsi** untuk situs
saat ini: ia hanya mencari link `<a href="...download=true...">`, sedangkan
halaman sekarang hanya menyediakan `var flashvars = {...}`. Diuji 2026-11-30:
`ERROR: [Rule34Video] ... No video formats found!`. Upstream belum punya fix,
jadi jangan bergantung pada extractor.

Alur:
1. Validasi input dengan regex
   `^https?://(?:www\.)?rule34video\.com/videos?/(?P<id>\d+)`.
2. `ctx.http.get(url)` — UA bawaan `ureq_http` sudah Chrome 120
   (`Mozilla/5.0 (Windows NT 10.0; Win64; x64) ... Chrome/120.0.0.0 ...`).
   Halaman 403 kalau UA curl/ureq polos; dengan UA itu 200. Body ~228 KB,
   jauh di bawah `MAX_BODY` 25 MB.
3. Ambil blok `var flashvars = { ... };`, lalu field string
   `video_title`, `video_tags`, `video_categories`, `preview_url`,
   `video_url`. Nilai di-unescape `&amp;`/`&#039;`/`\/` seperlunya.
4. Filter kata terlarang pada title + tags + categories. Kalau lolos,
   validasi `video_url` harus `https://rule34video.com/get_file/`
   (cegah URL luar dari HTML).
5. `Reply::video(MediaSource::url(video_url), caption)` — **tanpa unduh**.
   Pipeline fetch URL itu (batas 100 MiB), mengikuti 302 ke CDN; diuji:
   `206`, `content-type: video/mp4`, `ftyp isom`, tidak peduli UA/referer.
   `acctoken` berumur pendek, jadi URL dikirim di handler yang sama, bukan
   disimpan.

Konsekuensi: `r34vid` tidak memakai disk/RAM bot dan selesai < 1 dtk. Kalau
token kedaluwarsa sebelum WA upload, user melihat error kirim; ulangi command.
`video_url` adalah varian 360p; jangan pakai `video_alt_url*`.

#### 2c. Command

| Command | Input v1 | Catatan |
|---|---|---|
| `.pornhub <url\|query>` | URL video; query → `https://www.pornhub.com/video/search?search=<q>` | Search ditangani `PornHubPagedVideoListIE`. Query di-percent-encode sendiri (byte di luar `A-Za-z0-9-._~` → `%XX`). `--flat-playlist -j`, maks 5 entri, balas teks `title` + `url` (filter kata juga); user kirim ulang URL pilihan. `age_verified=1` dipasang extractor. Diuji 2026-11-30: 2 entri keluar. |
| `.xnxx <url>` | URL video lengkap **dengan slug** | `XNXXIE`: `https?://(?:video\|www)\.xnxx3?\.com/video-<id>/<slug>`. Tanpa slug → 404 dari situs. Tidak ada search. Diuji: `video-1fy1yra8/surrogate_test_...` → metadata+format mp4. |
| `.eporner <url>` | URL video | `EpornerIE`: `eporner.com/(hd-porn\|embed\|video-)<id>/<slug>`. Tidak ada search. Diuji: `/video-C2EKbDfOohw/...` → format mp4. |
| `.r34vid <url>` | `rule34video.com/video/<id>/...` | Resolver 2b, bukan extractor. |

`ctx.text` di-`trim`; hanya token pertama dipakai. `ctx.args.first()` cukup,
token kedua dan seterusnya diabaikan.

Filter kata bersifat best-effort: metadata diisi situs, bukan pemeriksaan
gambar. Mengurangi risiko, bukan jaminan.

Pencarian PornHub bukan jaminan: `entries` kosong/`None` → balas "tidak ada
hasil, kirim URL langsung".

#### 2d. Hasil uji 2026-11-30

- `yt-dlp_linux` 2026.11.23, glibc 2.41, jalan.
- PornHub search → 2 entri; video → format `240P_...mp4` dengan token
  `validto` ~2 jam dan `ip=`, jadi **harus** diunduh bot lalu dikirim sebagai
  byte. URL CDN tidak boleh diteruskan mentah ke WhatsApp.
- XNXX → butuh slug; format `mp4-cdn77.xnxx-cdn.com`.
- Eporner → format `vid-s*-...cdn.eporner.com/*.mp4`.
- Rule34Video → halaman 403 tanpa UA Chrome; `flashvars` berisi
  `video_url` 360p, `video_alt_url` 480p, `video_alt_url2` 720p,
  `video_alt_url3` 1080p. Kecepatan uji ~217 KB/s (38 MB ≈ 3 menit), jadi
  unduh lokal untuk r34vid ditolak; kirim URL lebih masuk akal.
- NekoBot, waifu.best, CDN keduanya: 200 dengan UA `ureq` polos.

### 3. Aset dan launcher

- `release.yml`: unduh `yt-dlp_linux` dari tag tetap `2026.11.23`, verifikasi
  SHA-256 dari `SHA2-256SUMS`, unggah sebagai `yt-dlp-linux-x64` +
  `yt-dlp-linux-x64.sha256` (mentah, tidak gzip — gzip hanya menghemat ~300 KB).
- `launcher.js`: `ASET_YTDLP` + `pasangYtDLP()` mengikuti pola `pasangFfmpeg`:
  `ambilAset`, `verifikasiChecksum`, `tulisAtomik` mode 0755, `binerTerpasang`
  untuk skip. Setelah pasang/skip, jalankan `bin/yt-dlp --version` sekali;
  gagal → log `yt-dlp tidak bisa jalan`, jangan hentikan boot. Gagal unduh
  juga hanya log: plugin gambar dan `r34vid` tetap hidup.
- ffmpeg sudah dipasang launcher; tidak ada perubahan. yt-dlp memakai
  `bin/ffmpeg` lewat `PATH`/`--ffmpeg-location` bila perlu.
- `native/README.md` diperbarui: yt-dlp butuh ffmpeg yang sudah ada.
- `.env.example`: tambah `OTKZ_YTDLP_PATH=` sebagai override opsional.

### 4. Test

- Unit test tanpa jaringan: stub `HttpGet` untuk dua bentuk JSON gambar,
  pemilihan URL, deteksi GIF, error template, dan metadata plugin.
- `rule34.rs`: fixture HTML kecil berisi blok `var flashvars = {...};` (bukan
  halaman asli). Uji ekstraksi `video_url`/`video_tags`, tolak URL luar
  domain, tolak tag terlarang, dan tolak halaman tanpa flashvars.
- Fungsi murni filter kata + percent-encode diuji terpisah; biner yt-dlp tidak
  dipanggil di test.
- `launcher.test.js`: pemasangan aset yt-dlp, checksum, mode 0755.
- Verifikasi lokal: `cargo fmt`, `cargo clippy --release --all-targets`,
  `cargo check`. Test penuh dan build di GitHub Actions.

### 5. Rilis

Commit, push, push tag `v*`, pastikan workflow sukses dan aset hadir di
Release: `oktz-linux-x64`, `oktz-linux-x64-static`, `yt-dlp-linux-x64` +
`yt-dlp-linux-x64.sha256` (di samping aset ffmpeg yang sudah ada).

## Risiko yang diterima

- Filter kata bisa salah tolak (false positive) dan pasti bisa lolos
  (false negative). Tidak ada moderator manusia; ini pengurang risiko.
- Extractor yt-dlp bisa rusak kapan saja. Perbaikan = naikkan tag versi di
  `release.yml`, bukan ubah Rust. `OTKZ_YTDLP_PATH` memungkinkan biner baru
  tanpa rilis ulang.
- Unduhan 25 MB bisa makan 2 menit; satu request video pada satu waktu.
- Konten NSFW di grup WhatsApp berisiko banned. Gate premium/owner tidak
  menghilangkan risiko platform; operator menanggungnya.

## Yang diserahkan ke builder

- Nama helper dan tata letak modul di dalam `plugin/src/nsfw/`.
- Detail argumen yt-dlp dan batas konkurensi, selama tanpa dependency baru
  dan di bawah 100 MiB pipeline.
- Format caption/daftar hasil search, selama tetap teks polos.
