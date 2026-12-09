# NSFW Tanpa API Key Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Tambah 14 command NSFW (10 gambar, 4 video) ke `oktz-plugins` tanpa API key: NekoBot + waifu.best untuk gambar, `yt-dlp` untuk unduhan, resolver `flashvars` untuk `r34vid`.

**Architecture:** Dua plugin entri bergrup di `online.rs` (NekoBot 7 command, waifu.best 3 command), satu plugin unduh di `ytdlp.rs` (pornhub/xnxx/eporner), satu plugin di `rule34.rs` (r34vid, kirim URL tanpa unduh). Filter kata terlarang bersama di `safety.rs`. Aset `yt-dlp-linux-x64` ditambah ke `release.yml` dan dipasang `launcher.js`.

**Tech Stack:** Rust (crate `oktz-plugins`), `oktz-plugin-api` (`Ctx`, `Reply`, `MediaSource`, `HttpGet`), `std::process::Command`, `serde_json`, `rand` (sudah ada). Node.js launcher + `node:test`.

**Spec:** `docs/superpowers/specs/2026-11-30-nsfw-tanpa-apikey-design.md`

## Global Constraints

- Semua plugin baru: `is_premium = true`, `category = "nsfw"`, `is_enabled = true`. Jangan cek `ctx.is_premium` manual — router (`permission::check` → `DenyReason::PremiumOnly`) yang menegakkan dan mengirim pesan premium.
- Tidak ada `loli`/`shota`/anak-anak: command, endpoint, tag, atau alias jenis itu dilarang. Filter kata best-effort di `safety.rs` dipakai pada metadata video.
- `context.rs`: caption gambar `"huuuu cabulllll"`; error pakai `crate::common::error_template(&ctx)` + reaksi ❌; sukses reaksi ✅.
- Cooldown/energi: gambar `cooldown = 5, energi = 2`; video `cooldown = 15, energi = 3`.
- Tanpa dependency Rust baru. Tidak ada crate `regex` di `oktz-plugins`; pakai `str::find`/`split`/`strip_prefix`.
- Unduhan video: maks `25M`, durasi < 1200 dtk, timeout 240 dtk, satu proses yt-dlp sekaligus (mutex global), file temp unik lalu dihapus.
- Argumen `Command` selalu array + `--` sebelum URL; tidak pernah lewat shell.
- `bin/yt-dlp` opsional. Kalau biner tidak ada, hanya plugin video yang gagal; gambar dan `r34vid` tetap jalan.
- Verifikasi lokal wajib: `cargo fmt`, `cargo clippy --release --all-targets`, `cargo check`, test unit. Build penuh/release hanya di GitHub Actions.
- Commit identity `OktzO <oktznih@outlook.com>`; hook `core.hooksPath .githooks` aktif.

## Review Focus

- Input kosong / argumen salah (`.pornhub` tanpa argumen, URL tanpa skema) → balas pesan usage, jangan unduh apa pun.
- Injeksi argumen/shell (`.xnxx https://evil;rm -rf`, URL `https://pornhub.com@evil.com/x`) → host di luar allowlist ditolak, tidak ada shell.
- Biner yt-dlp menggantung / OTKZ_YTDLP_PATH menunjuk skrip lambat → `kill` setelah timeout, berkas temp dihapus.
- Kegagalan di tengah (yt-dlp non-zero, JSON metadata rusak, body HTML tanpa `video_url`) → balas error, tidak ada file sisa di disk.
- Dua request video bersamaan → file temp berbeda nama, unduhan dijalankan satu per satu.
- Halaman `r34vid` menyisipkan URL luar di `video_url` → validasi prefix `https://rule34video.com/get_file/` menolaknya.

---

### Task 1: `safety.rs` — filter kata + validasi host

**Files:**
- Create: `plugin/src/nsfw/safety.rs`
- Modify: `plugin/src/nsfw/mod.rs`

**Interfaces:**
- Consumes: tidak ada.
- Produces:
  - `pub(crate) fn terlarang(teks: &str) -> Option<&'static str>`
  - `pub(crate) fn aman(teks: &str) -> bool`
  - `pub(crate) fn host_diizinkan(url: &str, daftar: &[&str]) -> bool`
  - `pub(crate) const KATA_TERLARANG: &[&str]`

- [ ] **Step 1: Tulis test gagal** di `plugin/src/nsfw/safety.rs`

```rust
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kata_terlarang_ketemu_sebagai_token_utuh() {
        assert_eq!(terlarang("Cute Loli Animation"), Some("loli"));
        assert_eq!(terlarang("step-sister underage pussy"), Some("underage"));
        assert!(!aman("lolicon girl"), "lolicon harus kebaca");
    }

    #[test]
    fn substring_biasa_tidak_kena() {
        assert!(aman("minority report parody"));
        assert!(aman("chocolate milk"));
        assert!(aman("Shota is not a name here"));
    }

    #[test]
    fn host_diizinkan_tolak_userinfo_dan_subdomain_luar() {
        assert!(host_diizinkan("https://www.pornhub.com/view_video.php?viewkey=x", &["pornhub.com"]));
        assert!(host_diizinkan("https://eporner.com/video-abc/", &["eporner.com"]));
        assert!(!host_diizinkan("https://pornhub.com@evil.com/x", &["pornhub.com"]));
        assert!(!host_diizinkan("https://pornhub.com.evil.com/x", &["pornhub.com"]));
        assert!(!host_diizinkan("https://evil.com/x", &["pornhub.com"]));
        assert!(!host_diizinkan("ftp://pornhub.com/x", &["pornhub.com"]));
        assert!(!host_diizinkan("bukan url", &["pornhub.com"]));
    }
}
```

- [ ] **Step 2: Jalankan, pastikan gagal**

Run: `cargo test -p oktz-plugins --lib safety`
Expected: gagal compile (`terlarang`/`host_diizinkan` belum ada).

- [ ] **Step 3: Implementasi**

`KATA_TERLARANG`: `["loli", "lolicon", "lolita", "shota", "shotacon", "child", "children", "kid", "kids", "pedo", "pedophile", "underage", "preteen", "toddler", "minor", "minors"]`.
`terlarang`: pecah `teks` di setiap karakter non-alfanumerik, bandingkan case-insensitive; kembalikan kata daftar yang cocok. `aman` = `terlarang(teks).is_none()`.
`host_diizinkan`: ambil skema (`http://`/`https://` saja) → buang skema, potong di `/`, `?`, `#` pertama, buang userinfo (ambil setelah `@` terakhir), buang `:port`, lowercase; cocok jika host sama dengan salah satu daftar atau berakhiran `.<daftar>`.

`plugin/src/nsfw/mod.rs`: tambah `pub(crate) mod safety;` di samping `pub mod paptt;`.

- [ ] **Step 4: Jalankan, pastikan lulus**

Run: `cargo test -p oktz-plugins --lib safety`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add plugin/src/nsfw/safety.rs plugin/src/nsfw/mod.rs
git commit -m "feat(nsfw): filter kata terlarang dan validasi host url"
```

---

### Task 2: `online.rs` — 10 command gambar

**Files:**
- Create: `plugin/src/nsfw/online.rs`
- Modify: `plugin/src/nsfw/mod.rs`
- Test: test di dalam `online.rs`

**Interfaces:**
- Consumes: `crate::common::error_template(&ctx)`.
- Produces:
  - `pub(crate) fn ambil_neko(http: &dyn HttpGet, tipe: &str) -> Result<(String, bool), String>` → `(url, apakah_gif)`
  - `pub(crate) fn ambil_waifu(http: &dyn HttpGet, tag: &str) -> Result<(String, bool), String>`
  - dua handler ber-`#[plugin]`: `nsfwnekobot` (`commands = ["ass","hentai","pussy","tentacles","thighs","neko","gifs"]`), `nsfwbest` (`commands = ["ero","milf","blowjob"]`).

- [ ] **Step 1: Tulis test gagal**

Di `online.rs`, salin bentuk `Stub` dari `plugin/src/nsfw/paptt.rs` (implement `HttpGet`; `get` mencatat URL dan membalas `HttpResponse { status, body: HttpBody::Bytes { data, mimetype: None }, headers: vec![] }`). Konstruktor yang dipakai test: `Stub::new(status: i32, isi: &str) -> Stub` (`seen: Mutex<Vec<String>>`).

```rust
fn ctx(http: Arc<dyn HttpGet>, command: &str) -> Ctx {
    Ctx { prefix: ".".into(), command: command.into(), sender: "628111@s.whatsapp.net".into(),
          chat: "628111@s.whatsapp.net".into(), http, ..Default::default() }
}

fn media_url(r: &Reply) -> String {
    let mut cur = r.without_mutations();
    while let Reply::Reaction { reply, .. } = cur { cur = reply; }
    match cur.media_source().unwrap() {
        MediaSource::Url { url, .. } => url.clone(),
        other => panic!("harus Url, dapat {other:?}"),
    }
}

#[test]
fn neko_command_memilih_tipe_yang_benar() {
    for (command, tipe) in [("ass", "ass"), ("tentacles", "tentacle"), ("thighs", "thigh"),
                            ("neko", "hneko"), ("gifs", "pgif"), ("hentai", "hentai"),
                            ("pussy", "pussy")] {
        let http = Arc::new(Stub::new(200, r#"{"success":true,"message":"https://cdn.nekobot.xyz/a.jpg"}"#));
        let r = (oktz_plugin_api::find(command).unwrap().handler)(ctx(http.clone(), command));
        assert_eq!(media_url(&r), "https://cdn.nekobot.xyz/a.jpg");
        assert_eq!(http.seen.lock().unwrap()[0],
                   format!("https://nekobot.xyz/api/image?type={tipe}"));
    }
}

#[test]
fn gif_dikenali_dari_ekstensi() {
    let http = Arc::new(Stub::new(200, r#"{"success":true,"message":"https://cdn.nekobot.xyz/a.gif"}"#));
    let r = (oktz_plugin_api::find("pussy").unwrap().handler)(ctx(http, "pussy"));
    assert!(matches!(r.without_mutations().tanpa_reaksi(), Reply::Video { gif_playback: true, .. }));
}

#[test]
fn neko_gagal_balas_error_template() {
    let http = Arc::new(Stub::new(500, "{}"));
    let r = (oktz_plugin_api::find("ass").unwrap().handler)(ctx(http, "ass"));
    assert!(!r.without_mutations().text_body().unwrap_or_default().is_empty());
}

#[test]
fn waifu_pilih_anggota_acak_dari_items() {
    let body = r#"{"items":[
        {"url":"https://cdn.waifu.best/1.jpeg","isNsfw":true,"isAnimated":false},
        {"url":"https://cdn.waifu.best/2.gif","isNsfw":true,"isAnimated":true},
        {"url":"https://cdn.waifu.best/3.jpeg","isNsfw":false,"isAnimated":false}]}"#;
    let mut terlihat = std::collections::BTreeSet::new();
    for _ in 0..40 {
        let http = Arc::new(Stub::new(200, body));
        let r = (oktz_plugin_api::find("ero").unwrap().handler)(ctx(http, "ero"));
        terlihat.insert(media_url(&r));
    }
    assert!(terlihat.iter().all(|u| u != "https://cdn.waifu.best/3.jpeg"), "item non-NSFW harus dibuang");
    assert!(terlihat.len() >= 2, "harus lebih dari satu item setelah 40 kali");
}

#[test]
fn waifu_animated_dikirim_sebagai_gif() {
    let body = r#"{"items":[{"url":"https://cdn.waifu.best/2.png","isNsfw":true,"isAnimated":true}]}"#;
    let http = Arc::new(Stub::new(200, body));
    let r = (oktz_plugin_api::find("blowjob").unwrap().handler)(ctx(http, "blowjob"));
    assert!(matches!(r.without_mutations().tanpa_reaksi(), Reply::Video { gif_playback: true, .. }));
}

#[test]
fn semua_command_gambar_premium_dan_aktif() {
    for c in ["ass","hentai","pussy","tentacles","thighs","neko","gifs","ero","milf","blowjob"] {
        let p = oktz_plugin_api::find(c).unwrap();
        assert!(p.meta.is_premium, "{c} harus premium");
        assert!(p.meta.is_enabled, "{c} harus aktif");
    }
}
```

- [ ] **Step 2: Jalankan, pastikan gagal**

Run: `cargo test -p oktz-plugins --lib online`
Expected: gagal (modul/plugin belum ada).

- [ ] **Step 3: Implementasi**

- Tabel: `const NEKO: &[(&str, &str)] = &[("ass","ass"),("hentai","hentai"),("pussy","pussy"),("tentacles","tentacle"),("thighs","thigh"),("neko","hneko"),("gifs","pgif")];`
- Tabel: `const WAIFU: &[(&str, &str)] = &[("ero","ero"),("milf","milf"),("blowjob","oral")];`
- `ambil_neko`: `http.get(format!("https://nekobot.xyz/api/image?type={tipe}"))`; parse `res.json()`; `success == true` dan `message` mulai `http` → url; `gif = url.ends_with(".gif")` (case-insensitive); selain itu `Err`.
- `ambil_waifu`: `http.get(format!("https://api.waifu.best/images?IsNsfw=True&IncludedTags={tag}&PageSize=50"))`; dari `items`, buang yang `isNsfw != true`, ambil `url`; pilih indeks acak `rand::rng().random_range(0..n)`; `gif = isAnimated == true || url.ends_with(".gif")`; daftar kosong → `Err`.
- Dua handler: cari `ctx.command` di tabel, `Ok((url, gif))` → `Reply::video_gif(MediaSource::url(url), CAPTION)` kalau gif, else `Reply::image(...)`; `Err` → `Reply::text(error_template(&ctx)).with_reaction("❌")`; sukses `.with_reaction("✅")`.
- Atribut: `nsfwnekobot` `commands = ["ass","hentai","pussy","tentacles","thighs","neko","gifs"]`, `usage = ".ass|.hentai|.pussy|.tentacles|.thighs|.neko|.gifs"`, `description = "Gambar NSFW acak (NekoBot)"`, `cooldown = 5, energi = 2, is_premium = true, is_group = false, is_private = false`; `nsfwbest` `commands = ["ero","milf","blowjob"]`, analog.
- `mod.rs`: `pub mod online;`.

- [ ] **Step 4: Jalankan, pastikan lulus**

Run: `cargo test -p oktz-plugins --lib online`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add plugin/src/nsfw/online.rs plugin/src/nsfw/mod.rs
git commit -m "feat(nsfw): 10 command gambar dari nekobot dan waifu.best"
```

---

### Task 3: `rule34.rs` — resolver `r34vid`

**Files:**
- Create: `plugin/src/nsfw/rule34.rs`
- Modify: `plugin/src/nsfw/mod.rs`
- Test: test di dalam `rule34.rs`

**Interfaces:**
- Consumes: `crate::nsfw::safety::{aman, host_diizinkan}`, `crate::common::error_template`, `ctx.http`.
- Produces:
  - `pub(crate) struct Halaman { pub video_url: String, pub judul: String, pub tag: String }`
  - `pub(crate) fn parse_flashvars(html: &str) -> Option<Halaman>`
  - `pub(crate) fn url_halaman_valid(url: &str) -> bool`
  - `pub(crate) fn url_video_valid(url: &str) -> bool`
  - handler `#[plugin]` `r34vid`, `commands = ["r34vid"]`.

- [ ] **Step 1: Tulis test gagal**

```rust
const HTML: &str = r#"
<script>
var flashvars = {
    video_id: '3065157',
    video_title: 'Shot It-(mmd hmv)',
    video_tags: 'ahegao, animation, straight',
    video_categories: '3D, MMD',
    preview_url: 'https://rule34video.com/contents/preview.jpg',
    video_url: 'https://rule34video.com/get_file/58/aa/3065000/3065157/3065157_360.mp4/?v-acctoken=abc',
    video_url_text: '360p',
    video_alt_url: 'https://rule34video.com/get_file/58/bb/3065000/3065157/3065157_480p.mp4/?v-acctoken=def'
};
</script>
"#;

#[test]
fn parse_flashvars_ambil_field_yang_dipakai() {
    let h = parse_flashvars(HTML).expect("harus terparse");
    assert_eq!(h.video_url, "https://rule34video.com/get_file/58/aa/3065000/3065157/3065157_360.mp4/?v-acctoken=abc");
    assert_eq!(h.judul, "Shot It-(mmd hmv)");
    assert!(h.tag.contains("ahegao"));
}

#[test]
fn parse_flashvars_none_kalau_tidak_ada() {
    assert!(parse_flashvars("<html>tidak ada</html>").is_none());
    assert!(parse_flashvars("var flashvars = { video_title: 'x' };").is_none(), "tanpa video_url harus ditolak");
}

#[test]
fn url_halaman_dan_video_divalidasi() {
    assert!(url_halaman_valid("https://rule34video.com/video/3065157/shot-it/"));
    assert!(url_halaman_valid("http://www.rule34video.com/videos/3065157/x/"));
    assert!(!url_halaman_valid("https://rule34video.com/tags/123/"));
    assert!(!url_halaman_valid("https://evil.com/video/1/"));
    assert!(url_video_valid("https://rule34video.com/get_file/58/a/b/c.mp4/?v-acctoken=x"));
    assert!(!url_video_valid("https://evil.com/get_file/1/x.mp4"));
}

#[test]
fn tag_terlarang_ditolak_sebelum_kirim() {
    let html = HTML.replace("ahegao", "loli");
    let http = Arc::new(Stub::teks(200, html));
    let r = (oktz_plugin_api::find("r34vid").unwrap().handler)(ctx(http, "https://rule34video.com/video/3065157/x/"));
    assert!(r.without_mutations().media_source().is_none(), "tidak boleh kirim media");
    assert!(!r.without_mutations().text_body().unwrap_or_default().is_empty());
}

#[test]
fn sukses_kirim_media_url_tanpa_unduh() {
    let http = Arc::new(Stub::teks(200, HTML));
    let r = (oktz_plugin_api::find("r34vid").unwrap().handler)(ctx(http, "https://rule34video.com/video/3065157/shot-it/"));
    let mut cur = r.without_mutations();
    while let Reply::Reaction { reply, .. } = cur { cur = reply; }
    match cur.media_source().unwrap() {
        MediaSource::Url { url, .. } => assert!(url.starts_with("https://rule34video.com/get_file/")),
        other => panic!("harus Url, dapat {other:?}"),
    }
    assert!(http.seen.lock().unwrap()[0].starts_with("https://rule34video.com/video/3065157/"));
}
```

`Stub::teks(status, isi)` = stub yang membalas byte HTML (sama seperti `Stub` Task 2).

- [ ] **Step 2: Jalankan, pastikan gagal**

Run: `cargo test -p oktz-plugins --lib rule34`
Expected: gagal compile.

- [ ] **Step 3: Implementasi**

- `parse_flashvars`: `let mulai = html.find("var flashvars = {")? + len; let blok = &html[mulai..];` (opsional: potong di `kt_player(` bila ada agar tidak memindai sisa dokumen). `fn field(blok, kunci) -> Option<String>`: cari `kunci`, lalu `:` pertama setelahnya, lalu `'`, lalu `'` berikutnya; kembalikan isi (kalau tidak ada kutip tunggal, coba `"`). Wajib ada `video_url` (prefix `https://`), selain itu `None`. `judul`/`tag` boleh kosong. `tag` gabung `video_tags` + `video_categories` dengan koma.
- `url_halaman_valid`: skema `http`/`https`; host via `host_diizinkan(url, &["rule34video.com"])`; path dimulai `video/` atau `videos/`; segmen setelahnya semua digit.
- `url_video_valid`: `host_diizinkan(url, &["rule34video.com"])` dan path berawalan `/get_file/`.
- Handler: `ctx.args.first()`; tidak ada atau `url_halaman_valid` gagal → `Reply::text(usage)`; `ctx.http.get(url)` gagal → error template + ❌; `parse_flashvars` gagal → error template + ❌; `!aman(&format!("{} {}", judul, tag))` atau `!url_video_valid(&video_url)` → error template + ❌; selain itu `Reply::video(MediaSource::url(video_url), CAPTION).with_reaction("✅")`.
- Atribut: `name = "r34vid"`, `commands = ["r34vid"]`, `usage = ".r34vid <url rule34video>"`, `description = "Video dari rule34video.com"`, `cooldown = 15, energi = 3, is_premium = true, is_group = false, is_private = false`.
- `mod.rs`: `pub mod rule34;`.

- [ ] **Step 4: Jalankan, pastikan lulus**

Run: `cargo test -p oktz-plugins --lib rule34`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add plugin/src/nsfw/rule34.rs plugin/src/nsfw/mod.rs
git commit -m "feat(nsfw): r34vid lewat resolver flashvars tanpa yt-dlp"
```

---

### Task 4: `ytdlp.rs` — inti runner

**Files:**
- Create: `plugin/src/nsfw/ytdlp.rs`

**Interfaces:**
- Consumes: `crate::nsfw::safety::terlarang`.
- Produces (dipakai Task 5 di file yang sama):
  - `pub(crate) fn jalur_ytdlp() -> Option<PathBuf>`
  - `pub(crate) fn argumen_metadata(url: &str) -> Vec<String>`
  - `pub(crate) fn argumen_unduh(url: &str, tujuan: &Path) -> Vec<String>`
  - `pub(crate) fn argumen_cari(url: &str) -> Vec<String>`
  - `pub(crate) fn jalankan(biner: &Path, arg: &[String], batas: Duration) -> Result<String, String>` → stdout (stderr digabung ke pesan `Err`); temp internal berprefix `oktz-yt-run-`
  - `pub(crate) fn cek_metadata(json: &str) -> Result<(), String>`
  - `pub(crate) fn persen(teks: &str) -> String`
  - `pub(crate) fn url_cari_pornhub(q: &str) -> String`
  - `pub(crate) fn unduh(url: &str) -> Result<(Vec<u8>, String), String>` → `(bytes, judul)`

- [ ] **Step 1: Tulis test gagal**

```rust
#[cfg(test)]
mod tests {
    use super::*;

    // Mutasi env global; test env harus mengunci ini (pola
    // `lib/oktz-plugin-api/ffmpeg.rs`).
    static ENV_KUNCI: std::sync::Mutex<()> = std::sync::Mutex::new(());

    #[test]
    fn argumen_unduh_memuat_batas_dan_pemisah() {
        let a = argumen_unduh("https://www.xnxx.com/video-1/", Path::new("/tmp/oktz-x.mp4"));
        assert!(a.contains(&"25M".to_string()));
        assert!(a.contains(&"/tmp/oktz-x.mp4".to_string()));
        assert_eq!(a[a.len() - 2], "--", "URL harus setelah --");
        assert_eq!(a[a.len() - 1], "https://www.xnxx.com/video-1/");
    }

    #[test]
    fn argumen_metadata_memakai_dash_dash() {
        let a = argumen_metadata("https://www.eporner.com/video-abc/x/");
        assert_eq!(a[a.len() - 2], "--");
        assert!(a.contains(&"-j".to_string()));
    }

    #[test]
    fn cek_metadata_tolak_kata_terlarang_dan_durasi_panjang() {
        assert!(cek_metadata(r#"{"title":"normal","duration":100}"#).is_ok());
        assert!(cek_metadata(r#"{"title":"loli cute","duration":100}"#).is_err());
        assert!(cek_metadata(r#"{"title":"x","duration":5000}"#).is_err());
        assert!(cek_metadata(r#"{"title":"","duration":100}"#).is_err());
        assert!(cek_metadata("bukan json").is_err());
        assert!(cek_metadata(r#"{"title":"step sister","tags":["underage"]}"#).is_err());
    }

    #[test]
    fn persen_encode_query() {
        assert_eq!(persen("a b&c=d/é"), "a%20b%26c%3Dd%2F%C3%A9");
    }

    #[test]
    fn url_cari_pornhub() {
        assert_eq!(url_cari_pornhub("big ass & tits"),
                   "https://www.pornhub.com/video/search?search=big%20ass%20%26%20tits");
    }

    #[cfg(unix)]
    #[test]
    fn timeout_mematikan_proses_dan_menghapus_temp() {
        let mulai = std::time::Instant::now();
        let e = jalankan(Path::new("/bin/sh"), &["-c".into(), "sleep 30".into()],
                         std::time::Duration::from_millis(300));
        assert!(e.is_err());
        assert!(mulai.elapsed() < std::time::Duration::from_secs(5));
        let sisa = std::fs::read_dir(std::env::temp_dir()).unwrap()
            .filter_map(|d| d.ok())
            .filter(|d| d.file_name().to_string_lossy().starts_with("oktz-yt-run-"))
            .count();
        assert_eq!(sisa, 0, "berkas temp harus dihapus");
    }

    #[test]
    fn jalur_ytdlp_hormati_env() {
        let _kunci = ENV_KUNCI.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("oktz-yt-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let b = dir.join("yt-dlp");
        std::fs::write(&b, b"x").unwrap();
        unsafe { std::env::set_var("OTKZ_YTDLP_PATH", &b) };
        assert_eq!(jalur_ytdlp().as_deref(), Some(b.as_path()));
        unsafe { std::env::remove_var("OTKZ_YTDLP_PATH") };
        let _ = std::fs::remove_dir_all(dir);
    }
}
```

- [ ] **Step 2: Jalankan, pastikan gagal**

Run: `cargo test -p oktz-plugins --lib ytdlp`
Expected: gagal compile.

- [ ] **Step 3: Implementasi**

- `jalur_ytdlp`: env `OTKZ_YTDLP_PATH`/`YTDLP_PATH` (berkas ada) → `bin/yt-dlp` (relatif cwd, `is_file`) → PATH.
- `argumen_metadata`: `["-j","--ignore-config","--no-playlist","--no-warnings","--socket-timeout","20","--retries","1","--",url]`.
- `argumen_unduh`: `["-f","best[height<=360][ext=mp4]/best[height<=360]/worst","--max-filesize","25M","--no-part","--no-mtime","--no-cache-dir","--no-progress","--socket-timeout","20","--retries","1","--ignore-config","--no-playlist","--no-warnings","-o",tujuan,"--",url]`.
- `argumen_cari`: `["--flat-playlist","-j","--playlist-end","5","--ignore-config","--no-warnings","--socket-timeout","20","--retries","1","--",url]`.
- `jalankan`: stdout+stderr diarahkan ke dua berkas unik di `env::temp_dir()` (hindari deadlock pipe yang penuh), poll `try_wait` tiap 100 ms sampai `batas`; lewat batas → `kill()` lalu `wait()`, hapus berkas, `Err("timeout")`; sukses → baca stdout maks 8 MiB (potong), hapus kedua berkas; non-zero → `Err(stderr dipotong 4 KiB)`; selalu hapus berkas temp walau `Err`.
- `cek_metadata`: `serde_json::from_str::<Value>`; `title` non-kosong; `duration` (kalau ada) `<= 1200`; gabung `title`+`description`+`uploader`+`tags[]`+`categories[]` (join spasi) → `safety::terlarang` harus `None`.
- `persen`: byte di luar `A-Za-z0-9-._~` → `%XX` huruf besar; UTF-8 per byte.
- `url_cari_pornhub`: `format!("https://www.pornhub.com/video/search?search={}", persen(q))`.
- `unduh`: mutex global `static SEM: OnceLock<Mutex<()>>` (lock, `unwrap_or_else(|e| e.into_inner())`, tahan sampai selesai); resolusi biner; metadata dulu (`jalankan`, 45 dtk) → `cek_metadata`; tujuan `temp/oktz-nsfw-<pid>-<nanos>.mp4` (nanos dari `SystemTime`); `jalankan` (240 dtk); cek `status` sukses; `std::fs::metadata(tujuan)`: ada, `> 0`, `<= 25<<20`, else `Err`; baca bytes; hapus file di semua cabang; ambil judul dari metadata untuk caption opsional.
- Belum ada handler di task ini.

- [ ] **Step 4: Jalankan, pastikan lulus**

Run: `cargo test -p oktz-plugins --lib ytdlp`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add plugin/src/nsfw/ytdlp.rs
git commit -m "feat(nsfw): runner yt-dlp dengan timeout dan batas ukuran"
```

---

### Task 5: `ytdlp.rs` — command unduh + registrasi

**Files:**
- Modify: `plugin/src/nsfw/ytdlp.rs`
- Modify: `plugin/src/nsfw/mod.rs`

**Interfaces:**
- Consumes: interface Task 4 + `crate::nsfw::safety::host_diizinkan`.
- Produces: satu handler `#[plugin]` `nsfwdload` (`commands = ["pornhub","xnxx","eporner"]`) + helper `pub(crate) fn daftar_cari(json_flat: &str) -> Vec<(String, String)>` → `(judul, url)`.

- [ ] **Step 1: Tulis test gagal**

```rust
#[test]
fn daftar_cari_parse_json_per_baris() {
    let out = concat!(
        "{\"title\":\"A\",\"url\":\"https://www.pornhub.com/view_video.php?viewkey=1\"}\n",
        "{\"title\":\"B\",\"url\":\"https://www.pornhub.com/view_video.php?viewkey=2\"}\n",
        "bukan json\n");
    assert_eq!(daftar_cari(out), vec![
        ("A".to_string(), "https://www.pornhub.com/view_video.php?viewkey=1".to_string()),
        ("B".to_string(), "https://www.pornhub.com/view_video.php?viewkey=2".to_string()),
    ]);
}

#[test]
fn domain_ditolak_sebelum_jalankan() {
    for (c, u) in [("xnxx", "https://evil.com/video-1/x/"), ("eporner", "https://evil.com/video-a/x/"),
                   ("pornhub", "https://evil.com/view_video.php?viewkey=1")] {
        let http = Arc::new(Stub::teks(200, ""));
        let r = (oktz_plugin_api::find(c).unwrap().handler)(ctx_args(http, c, u));
        assert!(r.without_mutations().media_source().is_none());
        assert!(!r.without_mutations().text_body().unwrap_or_default().is_empty());
    }
}

#[test]
fn tanpa_argumen_balas_usage() {
    let http = Arc::new(Stub::teks(200, ""));
    let r = (oktz_plugin_api::find("pornhub").unwrap().handler)(ctx_args(http, "pornhub", ""));
    assert!(r.without_mutations().media_source().is_none());
    assert!(r.without_mutations().text_body().unwrap_or_default().contains("pornhub"));
}

#[test]
fn semua_command_video_premium_dan_aktif() {
    for c in ["pornhub", "xnxx", "eporner"] {
        let p = oktz_plugin_api::find(c).unwrap();
        assert!(p.meta.is_premium && p.meta.is_enabled, "{c}");
    }
}
```

`Stub::teks` = stub dari Task 3. Helper ctx (dipakai juga untuk `.pornhub <query>`):

```rust
fn ctx_args(http: Arc<dyn HttpGet>, command: &str, arg: &str) -> Ctx {
    let mut c = Ctx { prefix: ".".into(), command: command.into(),
                      sender: "628111@s.whatsapp.net".into(), chat: "628111@s.whatsapp.net".into(),
                      http, ..Default::default() };
    if !arg.is_empty() { c.args = vec![arg.into()]; c.text = arg.into(); }
    c
}
```

- [ ] **Step 2: Jalankan, pastikan gagal**

Run: `cargo test -p oktz-plugins --lib ytdlp`
Expected: gagal (handler/plugin belum ada).

- [ ] **Step 3: Implementasi**

- `daftar_cari`: tiap baris `serde_json::from_str::<Value>`; ambil `title` (string) dan `url` atau `webpage_url`; baris gagal dilewati.
- Handler `nsfwdload(ctx)`:
  - `ctx.args.first()`; kosong → `Reply::text` usage (`".pornhub <url|query> / .xnxx <url> / .eporner <url>"`).
  - `pornhub`: kalau arg berisi `pornhub.com` dan `host_diizinkan(arg, &["pornhub.com"])` → `unduh`; kalau bukan URL → `argumen_cari(url_cari_pornhub(arg))`, parse `daftar_cari`, balas teks bernomor (buang hasil yang `safety::terlarang` di judul), kosong → "tidak ada hasil, kirim URL langsung".
  - `xnxx`: wajib `host_diizinkan(arg, &["xnxx.com","xnxx3.com"])`, else usage/error.
  - `eporner`: wajib `host_diizinkan(arg, &["eporner.com"])`.
  - `unduh` sukses → caption `format!("🔞 *{judul}*")` (judul kosong → `"🔞"`); `Reply::video(MediaSource::bytes(bytes), caption).with_reaction("✅")`; gagal → `Reply::text(error_template(&ctx)).with_reaction("❌")`.
- Atribut: `name = "nsfwdload"`, `commands = ["pornhub","xnxx","eporner"]`, `usage = ".pornhub <url|query> | .xnxx <url> | .eporner <url>"`, `description = "Unduh video NSFW via yt-dlp"`, `cooldown = 15, energi = 3, is_premium = true, is_group = false, is_private = false`.
- `mod.rs`: `pub mod ytdlp;`.
- Tambah di `plugin/src/nsfw/mod.rs`:

```rust
#[cfg(test)]
mod tests {
    #[test]
    fn semua_plugin_nsfw_premium() {
        for p in oktz_plugin_api::all_plugins() {
            if p.meta.category != "nsfw" || p.meta.name == "paptt" {
                continue;
            }
            assert!(p.meta.is_premium, "{} harus premium", p.meta.name);
        }
    }
}
```

- [ ] **Step 4: Jalankan, pastikan lulus**

Run: `cargo test -p oktz-plugins --lib nsfw`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add plugin/src/nsfw/ytdlp.rs plugin/src/nsfw/mod.rs
git commit -m "feat(nsfw): command pornhub, xnxx, eporner"
```

---

### Task 6: Aset rilis + launcher + dokumentasi

**Files:**
- Modify: `.github/workflows/release.yml`
- Modify: `launcher.js`
- Modify: `launcher.test.js`
- Modify: `native/README.md`
- Modify: `.env.example`

**Interfaces:**
- Consumes: `ambilAset`, `verifikasiChecksum`, `tulisAtomik`, `binerTerpasang` (launcher.js).
- Produces: `export async function pasangYtDlp(tag = null, fetchImpl = fetch, dir = path.join(AKAR, "bin"))`.

- [ ] **Step 1: Tulis test gagal** di `launcher.test.js` (tambah `pasangYtDlp` ke import)

```js
test("pasangYtDlp unduh aset mentah, verifikasi sha256, tulis +x", async () => {
  const dir = mkdtempSync(path.join(os.tmpdir(), "oktz-ytdlp-"));
  try {
    const isi = Buffer.from("#!/bin/sh\necho 2026.11.23\n");
    const hex = createHash("sha256").update(isi).digest("hex");
    const f = fetchPalsu((url) =>
      url.endsWith(".sha256") ? { data: Buffer.from(`${hex}  yt-dlp-linux-x64\n`) } : { data: isi }
    );
    await pasangYtDlp("v9.9.9", f, dir);
    assert.equal(readFileSync(path.join(dir, "yt-dlp"), "utf8"), isi.toString());
    assert.notEqual(statSync(path.join(dir, "yt-dlp")).mode & 0o111, 0, "harus +x");
    assert.equal(
      f.panggil[0],
      "https://github.com/OktzO/oktz-rs/releases/download/v9.9.9/yt-dlp-linux-x64"
    );
    assert.match(f.panggil[1], /yt-dlp-linux-x64\.sha256$/);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("pasangYtDlp lewati biner yang sudah ada dan lebih dari 1 MB", async () => {
  const dir = mkdtempSync(path.join(os.tmpdir(), "oktz-ytdlp-"));
  try {
    writeFileSync(path.join(dir, "yt-dlp"), Buffer.alloc(2 << 20));
    const f = fetchPalsu({ data: Buffer.from("x") });
    await pasangYtDlp("v9.9.9", f, dir);
    assert.equal(f.panggil.length, 0);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});
```

Tambah `createHash` ke import `node:crypto` di test.

- [ ] **Step 2: Jalankan, pastikan gagal**

Run: `node --test launcher.test.js`
Expected: gagal (`pasangYtDlp` tidak diekspor).

- [ ] **Step 3: Implementasi launcher**

- `const ASET_YTDLP = [["yt-dlp-linux-x64", "yt-dlp"]];`
- `pasangYtDlp(tag, fetchImpl, dir)`: filter `binerTerpasang`; `ambilAset(aset, t, fetchImpl)`; `verifikasiChecksum(aset, t, data, fetchImpl)`; `tulisAtomik(path.join(dir, nama), data, { mode: 0o755 })`; log terpasang/checksum; catch → `console.error("[launcher] yt-dlp tidak terpasang: ...")` dan lanjut (jangan hentikan boot). Setelah pasang/skip, cek `execFileSync(path.join(dir, "yt-dlp"), ["--version"], { timeout: 15_000, stdio: "ignore" })` dalam try/catch khusus; gagal → log `[launcher] yt-dlp tidak bisa dijalankan`.
- Panggil `await pasangYtDlp();` tepat setelah `await pasangFfmpeg();` di blok `if (UTAMA)` paling bawah.

- [ ] **Step 4: Jalankan test launcher**

Run: `node --test launcher.test.js`
Expected: PASS (semua test lama + 2 baru).

- [ ] **Step 5: Tambah langkah rilis**

`release.yml`, setelah langkah ffmpeg dan sebelum `softprops/action-gh-release`:

```yaml
      - run: |
          TAHUN=2026.11.23
          curl -fsSL -o yt-dlp-linux-x64 "https://github.com/yt-dlp/yt-dlp/releases/download/${TAHUN}/yt-dlp_linux"
          curl -fsSL -o SHA2-256SUMS "https://github.com/yt-dlp/yt-dlp/releases/download/${TAHUN}/SHA2-256SUMS"
          grep -E "  yt-dlp_linux$" SHA2-256SUMS | sha256sum -c -
          chmod +x yt-dlp-linux-x64
          ./yt-dlp-linux-x64 --version
          sha256sum yt-dlp-linux-x64 > yt-dlp-linux-x64.sha256
          rm -f SHA2-256SUMS
```

Tambahkan ke `files:` milik `softprops/action-gh-release`:

```yaml
            yt-dlp-linux-x64
            yt-dlp-linux-x64.sha256
```

Kalau `grep` gagal karena format `SHA2-256SUMS` berubah, ganti verifikasi dengan menghitung ulang `sha256sum` dan mengandalkan checksum aset sendiri; catat di log langkah.

- [ ] **Step 6: Dokumentasi**

- `native/README.md`: bagian yt-dlp — aset `yt-dlp-linux-x64` (tag `2026.11.23`), dipasang launcher ke `bin/`, butuh `ffmpeg`, override `OTKZ_YTDLP_PATH`, lisensi Unlicense + tautan `THIRD_PARTY_LICENSES.txt` yt-dlp.
- `.env.example`: `OTKZ_YTDLP_PATH=` dengan komentar override opsional.

- [ ] **Step 7: Commit**

```bash
git add .github/workflows/release.yml launcher.js launcher.test.js native/README.md .env.example
git commit -m "chore: aset yt-dlp di rilis dan pemasangan lewat launcher"
```

---

### Task 7: Verifikasi penuh dan rilis

**Files:** tidak ada perubahan baru selain perbaikan yang muncul.

- [ ] **Step 1: Verifikasi Rust**

Run: `cargo fmt --all -- --check && cargo clippy --release --all-targets && cargo check --workspace`
Expected: tidak ada diff fmt, tanpa warning clippy, `cargo check` sukses.

- [ ] **Step 2: Test unit plugin nsfw + launcher**

Run: `cargo test -p oktz-plugins --lib nsfw && node --test launcher.test.js`
Expected: PASS semua.

- [ ] **Step 3: Push**

```bash
git config core.hooksPath .githooks
git push
```

Tunggu job CI `ci.yml` (test + build debug) sukses.

- [ ] **Step 4: Tag rilis**

Naikkan `VERSI_BIN` di `launcher.js` (mis. `v0.2.135`) + satu baris changelog di blok komentar versi, commit:

```bash
git add launcher.js
git commit -m "chore: bump versi launcher v0.2.135"
git tag v0.2.135
git push origin main v0.2.135
```

Rilis `v0.2.135` memuat semua aset, jadi launcher memakai aset dari tag ini (`t = tag || TAG_TERBARU || VERSI_BIN`).

- [ ] **Step 5: Verifikasi rilis**

Di halaman Release tag itu, pastikan aset ada: `oktz-linux-x64`, `oktz-linux-x64-static`, `ffmpeg-linux-x64-static.gz` + `.sha256`, `yt-dlp-linux-x64` + `.sha256`. Kalau workflow gagal, baca log, perbaiki, tag ulang.

- [ ] **Step 6: Lapor user** — command yang aktif, cara pakai `.pornhub <query|url>`, dan bahwa semua plugin premium.
