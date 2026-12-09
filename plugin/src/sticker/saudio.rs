//! Sound sticker / Audio sticker (sticker + audio), full Rust.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use oktz_plugin_api::{
    Ctx, EXIF_EMOJIS, HttpCall, IncomingKind, MediaSource, QuotedKind, Reply, StickerOpsi,
    gambar_ke_stiker_webp, plugin, tempel_metadata_stiker, video_ke_stiker_webp_durasi,
};

use crate::sticker::sticker::metadata;

const MAKS_ANIMASI: usize = 1_000_000;
const DURASI_ANIMASI: u32 = 25;
const SESI_DETIK: u64 = 99;
const USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36";

struct SesiAudio {
    webp: Vec<u8>,
    animasi: bool,
    berakhir: Instant,
}

fn sesi_map() -> &'static Mutex<HashMap<String, SesiAudio>> {
    static MAP: OnceLock<Mutex<HashMap<String, SesiAudio>>> = OnceLock::new();
    MAP.get_or_init(|| Mutex::new(HashMap::new()))
}

fn kunci_sesi(ctx: &Ctx) -> String {
    format!("{}:{}", ctx.chat, ctx.sender)
}

fn ambil_sesi(kunci: &str) -> Option<SesiAudio> {
    let mut map = sesi_map().lock().ok()?;
    let sesi = map.remove(kunci)?;
    if Instant::now() > sesi.berakhir {
        None
    } else {
        Some(sesi)
    }
}

fn simpan_sesi(kunci: String, webp: Vec<u8>, animasi: bool) {
    if let Ok(mut map) = sesi_map().lock() {
        let now = Instant::now();
        map.retain(|_, v| v.berakhir > now);
        map.insert(
            kunci,
            SesiAudio {
                webp,
                animasi,
                berakhir: now + Duration::from_secs(SESI_DETIK),
            },
        );
    }
}

fn hapus_sesi(kunci: &str) -> bool {
    sesi_map()
        .lock()
        .ok()
        .and_then(|mut m| m.remove(kunci))
        .is_some()
}

fn sisa_sesi_detik(kunci: &str) -> Option<u64> {
    let mut map = sesi_map().lock().ok()?;
    let now = Instant::now();
    if let Some(s) = map.get(kunci) {
        if s.berakhir > now {
            return Some((s.berakhir - now).as_secs().max(1));
        }
        map.remove(kunci);
    }
    None
}

fn parse_pack_author(teks: &str) -> (Option<String>, Option<String>) {
    let bersih = teks.trim();
    if bersih.is_empty() || url_audio(bersih).is_some() {
        return (None, None);
    }
    if let Some((p, a)) = bersih.split_once('|') {
        let p = p.trim();
        let a = a.trim();
        (
            (!p.is_empty()).then(|| p.to_string()),
            (!a.is_empty()).then(|| a.to_string()),
        )
    } else {
        (Some(bersih.to_string()), None)
    }
}

fn kartu_bantuan(prefix: &str, cmd: &str) -> String {
    format!(
        "╭─〔 🌿 *ᴀᴜᴅɪᴏ sᴛɪᴄᴋᴇʀ* 〕\n\
         │ ∘ Reply *audio / VN* → pakai gambar default bot\n\
         │ ∘ Kirim/reply *foto / stiker* → sesi {SESI_DETIK} detik, lalu reply audio dengan `{prefix}{cmd}`\n\
         │ ∘ Kirim/reply *video* → suara video langsung jadi suara stiker\n\
         │ ∘ Foto + reply audio sekaligus → langsung jadi\n\
         │ ∘ Kirim/reply media + `{prefix}{cmd} <URL audio>` → pakai audio dari URL\n\
         │ ∘ Custom pack : `{prefix}{cmd} Pack|Author`\n\
         │ ∘ Batalkan sesi : `{prefix}{cmd} batal`\n\
         ╰───────────────✧"
    )
}

/// Foto/video/stiker yang dikirim BERSAMA caption sama-sama jadi target,
/// seperti `const target = m.quoted || m` di versi awal.
fn kind_dari_media(kind: IncomingKind) -> QuotedKind {
    match kind {
        IncomingKind::Image => QuotedKind::Image,
        IncomingKind::Video => QuotedKind::Video,
        IncomingKind::Sticker => QuotedKind::Sticker,
        IncomingKind::Audio => QuotedKind::Audio,
        IncomingKind::Document => QuotedKind::Document,
    }
}

fn url_audio(teks: &str) -> Option<&str> {
    teks.split_whitespace().find_map(|k| {
        let mulai = k.find("https://").or_else(|| k.find("http://"))?;
        let url = k[mulai..].trim_matches(|c: char| {
            matches!(c, '`' | '"' | '\'' | '<' | '>' | '(' | ')' | '[' | ']')
        });
        (!url.is_empty()).then_some(url)
    })
}

/// `checkIsAnimatedWebp`: flag animasi VP8X atau chunk `ANIM`.
pub(crate) fn webp_beranimasi(data: &[u8]) -> bool {
    if data.len() < 30 {
        return false;
    }
    if &data[0..4] == b"RIFF" && &data[8..12] == b"WEBP" {
        if &data[12..16] == b"VP8X" && data.len() > 20 && data[20] & 0x02 != 0 {
            return true;
        }
        if data.windows(4).any(|w| w == b"ANIM") {
            return true;
        }
    }
    false
}

/// Tangga `(kanvas, quality, fps, detik)` kompres sound sticker. Rung pertama
/// WAJIB 512 (kanvas penuh, sama seperti `.s`) supaya sticker tidak mengecil
/// tanpa perlu; rung berikutnya hanya dipakai kalau byte masih di atas
/// [`MAKS_ANIMASI`]. Enam rung awal menurunkan kanvas/kualitas dengan durasi
/// penuh; sisanya menurunkan durasi sampai pasti muat, seperti bot JS
/// (`duration -= 1` sampai WebP ≤ 1 MB). Tanpa ekor ini WebP 25 detik bisa
/// tetap 1,2 MB dan WA menolak download stiker animasi.
const TANGGA_WEBP: [(u32, u32, u32, u32); 12] = [
    (512, 60, 12, DURASI_ANIMASI),
    (512, 45, 12, DURASI_ANIMASI),
    (448, 45, 10, DURASI_ANIMASI),
    (384, 45, 10, DURASI_ANIMASI),
    (320, 40, 10, DURASI_ANIMASI),
    (256, 35, 8, DURASI_ANIMASI),
    (256, 35, 8, 18),
    (256, 30, 8, 12),
    (256, 30, 8, 8),
    (256, 25, 6, 5),
    (256, 25, 6, 3),
    (256, 20, 6, 1),
];

// ffmpeg 7 meng-encode WebP animasi tetapi tidak bisa mendekodenya
// ("image data not found"), jadi WebP animasi yang sudah jadi tidak boleh
// dikirim ulang ke ffmpeg. Video dikompres ulang dari sumber aslinya.
fn perlu_kompres_video(kind: &QuotedKind, animasi: bool) -> bool {
    animasi && matches!(kind, QuotedKind::Video)
}

fn filter_kompres(kanvas: u32, fps: u32) -> String {
    format!(
        "fps={fps},scale={kanvas}:{kanvas}:force_original_aspect_ratio=decrease,\
         pad={kanvas}:{kanvas}:(ow-iw)/2:(oh-ih)/2:color=0x00000000,setsar=1"
    )
}

/// Turunkan ukuran WebP animasi sampai di bawah [`MAKS_ANIMASI`] dengan encode
/// ulang dari video asli. Rung pertama yang muat dipakai.
fn kompres_video(data: &[u8]) -> Result<Vec<u8>, String> {
    let mut galat = String::from("tidak ada rung yang dicoba");
    for (size, quality, fps, detik) in TANGGA_WEBP {
        let vf = filter_kompres(size, fps);
        match oktz_plugin_api::video_ke_stiker_webp_filter(data, &vf, quality, detik) {
            Ok(bytes) if !bytes.is_empty() && bytes.len() <= MAKS_ANIMASI => return Ok(bytes),
            Ok(bytes) if bytes.is_empty() => galat = "hasil kompres kosong".to_string(),
            Ok(bytes) => galat = format!("masih {} KB", bytes.len() / 1024),
            Err(e) => galat = e,
        }
    }
    Err(format!("kompres video gagal: {galat}"))
}

/// Pass-1 dan pass-2 encode Opus.
///
/// WA menolak sound sticker dari encode Opus mono single-pass
/// "Tidak bisa memutar suara sticker". Resep yang terbukti (whatsapp-sound-sticker):
/// encode stereo 64k dulu, baru turunkan ke mono 32k.
fn argumen_opus_pass1() -> Vec<&'static str> {
    vec![
        "-hide_banner",
        "-loglevel",
        "error",
        "-i",
        "pipe:0",
        "-vn",
        "-c:a",
        "libopus",
        "-b:a",
        "64k",
        "-f",
        "ogg",
        "pipe:1",
    ]
}

fn argumen_opus_pass2() -> Vec<&'static str> {
    vec![
        "-hide_banner",
        "-loglevel",
        "error",
        "-i",
        "pipe:0",
        "-c:a",
        "libopus",
        "-b:a",
        "32k",
        "-ac",
        "1",
        "-f",
        "ogg",
        "pipe:1",
    ]
}

fn ke_opus(data: &[u8]) -> Result<Vec<u8>, String> {
    let stereo = oktz_plugin_api::ffmpeg::jalankan_dengan_masukan(&argumen_opus_pass1(), data)
        .map_err(|e| format!("gagal konversi audio ke Opus: {e}"))?;
    oktz_plugin_api::ffmpeg::jalankan_dengan_masukan(&argumen_opus_pass2(), &stereo)
        .map_err(|e| format!("gagal konversi audio ke Opus: {e}"))
}

fn unduh_audio(ctx: &Ctx, url: &str) -> Option<Vec<u8>> {
    let res = ctx
        .http
        .call(&HttpCall::get(url).header("User-Agent", USER_AGENT))
        .ok()?;
    if !(200..300).contains(&res.status) {
        return None;
    }
    let data = res.body.bytes();
    (!data.is_empty()).then(|| data.to_vec())
}

fn siapkan_stiker(
    ctx: &Ctx,
    data: &[u8],
    kind: &QuotedKind,
    pack_override: Option<String>,
    author_override: Option<String>,
) -> Result<(Vec<u8>, bool), String> {
    let (webp, animasi) = match kind {
        QuotedKind::Video => (
            video_ke_stiker_webp_durasi(data, &[], DURASI_ANIMASI).or_else(|video| {
                gambar_ke_stiker_webp(data, &[])
                    .map_err(|gambar| format!("video: {video}; gambar: {gambar}"))
            })?,
            true,
        ),
        QuotedKind::Image => (
            gambar_ke_stiker_webp(data, &[]).or_else(|gambar| {
                video_ke_stiker_webp_durasi(data, &[], DURASI_ANIMASI)
                    .map_err(|video| format!("gambar: {gambar}; video: {video}"))
            })?,
            false,
        ),
        QuotedKind::Sticker => (data.to_vec(), false),
        _ => return Err("bukan stiker/foto/video".to_string()),
    };
    let (packname, author) = metadata(ctx, pack_override, author_override);
    let webp = tempel_metadata_stiker(&webp, &packname, &author, &EXIF_EMOJIS).unwrap_or(webp);
    let animasi = animasi || webp_beranimasi(&webp);
    if webp.len() > MAKS_ANIMASI && perlu_kompres_video(kind, animasi) {
        let kecil = kompres_video(data)?;
        let kecil =
            tempel_metadata_stiker(&kecil, &packname, &author, &EXIF_EMOJIS).unwrap_or(kecil);
        if kecil.len() > MAKS_ANIMASI {
            return Err(format!(
                "animasi masih terlalu besar ({} KB) setelah dikompres",
                kecil.len() / 1024
            ));
        }
        return Ok((kecil, animasi));
    }
    Ok((webp, animasi))
}

fn kirim_stiker_suara(webp: Vec<u8>, animasi: bool, audio: Vec<u8>, dari_url: bool) -> Reply {
    let opus = match ke_opus(&audio) {
        Ok(opus) => opus,
        Err(e) if !dari_url => return gagal(&e),
        Err(_) => audio,
    };
    let opus = MediaSource::bytes(opus).with_mimetype("audio/ogg; codecs=opus");
    let opsi = StickerOpsi::gambar()
        .with_audio(opus)
        .with_animated(animasi);
    Reply::sticker_opsi(MediaSource::bytes(webp).with_mimetype("image/webp"), opsi)
        .with_reaction("✅")
}

fn gagal(pesan: &str) -> Reply {
    Reply::text(format!("❌ *ɢᴀɢᴀʟ*\n\n> {pesan}")).with_reaction("❌")
}

#[plugin(
    name = "saudio",
    alias = ["soundsticker", "stikersuara", "sd", "audiosticker", "audiostiker", "stickeraudio", "stikeraudio", "stikaudio"],
    category = "sticker",
    description = "Membuat sticker dengan audio (audio/sound sticker)",
    usage = ".audiosticker [Pack|Author] atau .sd <url audio>",
    example = ".audiosticker KohakuBotz|ig: Pannn201",
    cooldown = 10,
    energi = 1,
    is_group = false,
    is_private = false
)]
pub fn saudio(ctx: Ctx) -> Reply {
    let pref = if ctx.prefix.is_empty() {
        "."
    } else {
        ctx.prefix.as_str()
    };
    let cmd = if ctx.command.is_empty() {
        "audiosticker"
    } else {
        ctx.command.as_str()
    };
    let kunci = kunci_sesi(&ctx);
    let q_teks = ctx.text.trim();

    if matches!(
        q_teks.to_ascii_lowercase().as_str(),
        "batal" | "cancel" | "stop"
    ) {
        if hapus_sesi(&kunci) {
            return Reply::text("🍃 Sesi Audio Sticker dibatalkan.");
        }
        return Reply::text("Tidak ada sesi Audio Sticker yang aktif.");
    }

    let own_kind = ctx.media.as_ref().map(|m| kind_dari_media(m.kind));
    let quoted_kind = ctx.quoted().map(|q| q.kind.clone());
    let own_visual = matches!(
        own_kind,
        Some(QuotedKind::Image | QuotedKind::Video | QuotedKind::Sticker)
    );
    let quoted_visual = matches!(
        quoted_kind,
        Some(QuotedKind::Image | QuotedKind::Video | QuotedKind::Sticker)
    );
    let own_audio = matches!(own_kind, Some(QuotedKind::Audio));
    let quoted_audio = matches!(quoted_kind, Some(QuotedKind::Audio));

    let (pack_ov, author_ov) = parse_pack_author(q_teks);

    // 1. Sesi aktif + kirim/reply audio → langsung gabungkan
    if (own_audio || quoted_audio) && !own_visual {
        if let Some(sesi) = ambil_sesi(&kunci) {
            let raw_audio = if own_audio {
                ctx.download_media()
            } else {
                ctx.download_quoted_media()
            };
            let Ok(audio) = raw_audio else {
                return gagal("Gagal mengunduh audio!");
            };
            if audio.is_empty() {
                return gagal("File audio kosong!");
            }
            return kirim_stiker_suara(sesi.webp, sesi.animasi, audio, false);
        }

        // Tidak ada sesi + reply/kirim audio → pakai gambar aset default bot (`foto`)
        let raw_audio = if own_audio {
            ctx.download_media()
        } else {
            ctx.download_quoted_media()
        };
        let Ok(audio) = raw_audio else {
            return gagal("Gagal mengunduh audio!");
        };
        if audio.is_empty() {
            return gagal("File audio kosong!");
        }
        let Some(aset) = ctx.config().assets.get("foto") else {
            return gagal("Kirim/reply foto atau stiker dulu untuk dijadikan gambar stiker.");
        };
        let Ok(img_bytes) = ctx.berkas().baca(aset) else {
            return gagal("Gambar default bot tidak ditemukan; kirim/reply foto dulu.");
        };
        let (webp, animasi) =
            match siapkan_stiker(&ctx, &img_bytes, &QuotedKind::Image, pack_ov, author_ov) {
                Ok(h) => h,
                Err(e) => return gagal(&format!("Gagal memproses stiker default: {e}")),
            };
        return kirim_stiker_suara(webp, animasi, audio, false);
    }

    // 2. Tidak ada media visual maupun audio
    if !own_visual && !quoted_visual {
        if let Some(sisa) = sisa_sesi_detik(&kunci) {
            return Reply::text(format!(
                "⏳ *sᴇsɪ ᴍᴀsɪʜ ᴀᴋᴛɪꜰ ({sisa} ᴅᴇᴛɪᴋ)*\n\n\
                 Reply audio / VN dengan `{pref}{cmd}` untuk menyelesaikannya,\n\
                 atau ketik `{pref}{cmd} batal` untuk membatalkan."
            ));
        }
        return Reply::text(kartu_bantuan(pref, cmd));
    }

    // 3. Ada media visual (foto / stiker / video)
    let (kind, teks_target, dari_kutipan) = if own_visual {
        let m = ctx.media.as_ref().unwrap();
        (kind_dari_media(m.kind), m.caption.clone(), false)
    } else {
        let q = ctx.quoted().unwrap();
        (q.kind.clone(), q.text.clone(), true)
    };

    let unduh = if dari_kutipan {
        ctx.download_quoted_media()
    } else {
        ctx.download_media()
    };
    let Ok(raw) = unduh else {
        return gagal("Gagal mengunduh stiker/media target!");
    };
    if raw.is_empty() {
        return gagal("Gagal mengunduh stiker/media target!");
    }

    let (webp, animasi) = match siapkan_stiker(&ctx, &raw, &kind, pack_ov.clone(), author_ov.clone())
    {
        Ok(hasil) => hasil,
        Err(e) => {
            tracing::warn!(error = %e, kind = ?kind, "saudio: gagal menyiapkan WebP stiker");
            return gagal(&format!("Gagal memproses format WebP stiker: {e}"));
        }
    };

    // 3a. Foto/stiker/video + reply audio sekaligus → langsung jadi
    if own_visual && quoted_audio {
        let Ok(audio) = ctx.download_quoted_media() else {
            return gagal("Gagal mengunduh audio yang di-reply!");
        };
        if audio.is_empty() {
            return gagal("File audio kosong!");
        }
        hapus_sesi(&kunci);
        return kirim_stiker_suara(webp, animasi, audio, false);
    }

    // 3b. Ada URL audio → unduh dari URL
    if let Some(url) = url_audio(&ctx.text).or_else(|| url_audio(&teks_target)) {
        let Some(audio) = unduh_audio(&ctx, url) else {
            return gagal("Gagal mengunduh file audio dari URL!");
        };
        hapus_sesi(&kunci);
        return kirim_stiker_suara(webp, animasi, audio, true);
    }

    // 3c. Video → ekstrak audio dari video; jika video tanpa suara, buka sesi 99 detik
    if matches!(kind, QuotedKind::Video) {
        if let Ok(opus) = ke_opus(&raw) {
            hapus_sesi(&kunci);
            let opus = MediaSource::bytes(opus).with_mimetype("audio/ogg; codecs=opus");
            let opsi = StickerOpsi::gambar()
                .with_audio(opus)
                .with_animated(animasi);
            return Reply::sticker_opsi(MediaSource::bytes(webp).with_mimetype("image/webp"), opsi)
                .with_reaction("✅");
        }
    }

    // 3d. Foto/stiker (atau video bisu) tanpa URL → mulai sesi 99 detik menunggu audio
    let (packname, author) = metadata(&ctx, pack_ov, author_ov);
    simpan_sesi(kunci, webp, animasi);
    Reply::text(format!(
        "╭─〔 🌿 *sᴇsɪ ᴀᴜᴅɪᴏ sᴛɪᴄᴋᴇʀ ᴀᴋᴛɪꜰ* 〕\n\
         │ ∘ Pack   : *{packname}*\n\
         │ ∘ Author : *{author}*\n\
         │ ∘ Tipe   : `{}`\n\
         │ ∘ Waktu  : `{SESI_DETIK} detik`\n\
         ╰───────────────✧\n\n\
         ✦ Reply *audio / VN* dengan `{pref}{cmd}` untuk menggabungkan.\n\
         ∘ Ketik `{pref}{cmd} batal` untuk membatalkan.",
        if animasi { "Animated" } else { "Static" }
    ))
    .with_reaction("⏳")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn url_diambil_dari_teks_apa_adanya() {
        assert_eq!(
            url_audio("https://cdn.example.com/sound.mp3"),
            Some("https://cdn.example.com/sound.mp3")
        );
        assert_eq!(
            url_audio("sd https://cdn.example.com/s.mp3 extra"),
            Some("https://cdn.example.com/s.mp3")
        );
        assert_eq!(
            url_audio("pakai `https://cdn.example.com/s.mp3` ya"),
            Some("https://cdn.example.com/s.mp3")
        );
        assert_eq!(
            url_audio("(https://cdn.example.com/s.mp3)"),
            Some("https://cdn.example.com/s.mp3")
        );
        assert_eq!(url_audio("bukan-url"), None);
    }

    #[test]
    fn media_pemicu_dipetakan_ke_kind_yang_benar() {
        assert_eq!(kind_dari_media(IncomingKind::Image), QuotedKind::Image);
        assert_eq!(kind_dari_media(IncomingKind::Video), QuotedKind::Video);
        assert_eq!(kind_dari_media(IncomingKind::Sticker), QuotedKind::Sticker);
    }

    #[test]
    fn animasi_terdeteksi_dari_flag_vp8x_dan_chunk_anim() {
        let mut vp8x = vec![0u8; 40];
        vp8x[0..4].copy_from_slice(b"RIFF");
        vp8x[8..12].copy_from_slice(b"WEBP");
        vp8x[12..16].copy_from_slice(b"VP8X");
        vp8x[20] = 0x02;
        assert!(webp_beranimasi(&vp8x));

        let mut anim = vec![0u8; 40];
        anim[0..4].copy_from_slice(b"RIFF");
        anim[8..12].copy_from_slice(b"WEBP");
        anim[20..24].copy_from_slice(b"ANIM");
        assert!(webp_beranimasi(&anim));

        assert!(!webp_beranimasi(&vp8x[..20]));
        vp8x[20] = 0;
        assert!(!webp_beranimasi(&vp8x));
    }

    /// WA menolak sound sticker dari Opus mono single-pass ("Tidak bisa memutar
    /// suara sticker"). Encode wajib dua pass: stereo 64k lalu mono 32k.
    #[test]
    fn opus_encode_dua_pass_stereo_lalu_mono() {
        let pass1 = argumen_opus_pass1();
        assert!(pass1.contains(&"-vn"), "pass-1 buang video track");
        assert!(pass1.contains(&"64k"), "pass-1 stereo 64k");
        assert!(!pass1.contains(&"-ac"), "pass-1 JANGAN paksa mono");

        let pass2 = argumen_opus_pass2();
        let idx = pass2
            .iter()
            .position(|a| *a == "-ac")
            .expect("pass-2 harus set -ac");
        assert_eq!(pass2[idx + 1], "1", "pass-2 mono");
        assert!(pass2.contains(&"32k"), "pass-2 32k");
    }

    /// Regresi: dulu kompres langsung ke kanvas 384 sehingga sticker `.sd`
    /// tampak lebih kecil dari `.s`. Rung pertama harus 512.
    #[test]
    fn kompres_mulai_dari_kanvas_512() {
        assert_eq!(TANGGA_WEBP[0].0, 512, "rung pertama wajib 512");
        for (size, quality, fps, _) in TANGGA_WEBP {
            assert!(size <= 512, "rung tidak boleh > 512: {size}");
            assert!(quality > 0 && fps > 0);
        }
    }

    #[test]
    fn kompres_punya_tangga_penyusut_durasi() {
        assert_eq!(
            TANGGA_WEBP[0].3, DURASI_ANIMASI,
            "rung pertama tetap 25 detik"
        );
        let mut sebelumnya = u32::MAX;
        for (_, _, _, detik) in TANGGA_WEBP {
            assert!(detik > 0);
            assert!(detik <= sebelumnya, "durasi tangga harus menurun");
            sebelumnya = detik;
        }
        let terakhir = TANGGA_WEBP.last().expect("tangga tidak kosong");
        assert!(
            terakhir.3 <= 2 && terakhir.0 <= 256,
            "rung terakhir harus cukup kecil untuk menjamin WebP < 1 MB"
        );
    }

    #[test]
    fn webp_animasi_dari_video_dikompres_ulang_dari_sumber_video() {
        assert!(perlu_kompres_video(&QuotedKind::Video, true));
    }

    #[test]
    fn webp_animasi_dari_stiker_tidak_dikompres_ulang_dengan_ffmpeg() {
        assert!(!perlu_kompres_video(&QuotedKind::Sticker, true));
        assert!(!perlu_kompres_video(&QuotedKind::Image, true));
    }

    #[test]
    fn video_statis_tidak_perlu_kompres_ulang() {
        assert!(!perlu_kompres_video(&QuotedKind::Video, false));
    }

    #[test]
    fn filter_kompres_memakai_kanvas_dan_fps_dari_tangga() {
        assert_eq!(
            filter_kompres(256, 8),
            "fps=8,scale=256:256:force_original_aspect_ratio=decrease,\
             pad=256:256:(ow-iw)/2:(oh-ih)/2:color=0x00000000,setsar=1"
        );
    }
}
