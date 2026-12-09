//! Perintah ringkas `.ganti <target>` untuk mengganti aset audio, video, atau gambar bot.

use oktz_plugin_api::{Ctx, IncomingKind, Reply, plugin};

use super::ganti_gambar::{Aset, Jenis, jalankan};

fn bantuan(pref: &str) -> String {
    format!(
        "╭─〔 🌿 *ɢᴀɴᴛɪ ᴀsᴇᴛ ʙᴏᴛ* 〕\n\
         │ ∘ Audio Menu : `{pref}ganti mp3` _(reply/kirim audio)_\n\
         │ ∘ Video Menu : `{pref}ganti mp4` _(reply/kirim video)_\n\
         │ ∘ Foto Utama : `{pref}ganti foto` / `foto2` / `foto3`\n\
         │ ∘ Banner     : `{pref}ganti daftar` / `rpg` / `games` / `rules`\n\
         │                `store` / `winner` / `promote` / `demote` / `levelup`\n\
         ╰───────────────✧"
    )
}

fn adalah_audio_atau_dokumen_audio(ctx: &Ctx) -> bool {
    if crate::owner::aset::adalah_audio(ctx) {
        return true;
    }
    ctx.media.as_ref().is_some_and(|m| {
        m.kind == IncomingKind::Document
            && m.mimetype
                .as_deref()
                .is_some_and(|mt| mt.starts_with("audio/"))
    })
}

fn ganti_audio(ctx: &Ctx) -> Reply {
    if !adalah_audio_atau_dokumen_audio(ctx) {
        return Reply::text(
            "🎵 *ɢᴀɴᴛɪ ᴍᴘ3*\n\n> Kirim/reply audio atau VN dengan perintah `.ganti mp3`\n> File: assets/audio/mp3.mp3",
        );
    }
    let Some(buffer) = crate::owner::aset::unduh_media(ctx) else {
        return Reply::text("❌ Gagal mendownload audio.").with_reaction("❌");
    };
    if buffer.is_empty() {
        return Reply::text("❌ File audio kosong.").with_reaction("❌");
    }
    match crate::owner::aset::tulis_aset(ctx, "mp3", "mp3.mp3", &buffer) {
        Ok(lokasi) => Reply::text(format!(
            "╭─〔 ✅ *ᴀᴜᴅɪᴏ ᴍᴇɴᴜ ᴅɪɢᴀɴᴛɪ* 〕\n\
             │ ∘ File : `{lokasi}`\n\
             │ ∘ Ukuran : `{} KB`\n\
             ╰───────────────✧",
            buffer.len() / 1024
        ))
        .with_reaction("✅"),
        Err(e) => Reply::text(format!("❌ Gagal menyimpan audio: {e}")).with_reaction("❌"),
    }
}

fn aset_gambar(key: &'static str, nama_file: &'static str, judul: &'static str) -> Aset {
    Aset {
        emoji_judul: "🖼️",
        judul,
        file_tampil: nama_file,
        key,
        nama_file,
        label_sukses: "Gambar",
        label_error: "gambar",
        jenis: Jenis::Gambar,
    }
}

#[plugin(
    name = "ganti",
    alias = [],
    category = "owner",
    description = "Ganti aset bot dengan cepat (.ganti mp3, .ganti foto, dll.)",
    usage = ".ganti <mp3|mp4|foto|foto2|foto3|daftar|rpg|games|rules|store|winner|promote|demote|levelup>",
    example = ".ganti mp3",
    cooldown = 3,
    energi = 0,
    is_owner = true,
    is_premium = false,
    is_group = false,
    is_private = false,
    is_admin = false,
    is_bot_admin = false
)]
pub fn ganti(ctx: Ctx) -> Reply {
    let pref = if ctx.prefix.is_empty() {
        "."
    } else {
        ctx.prefix.as_str()
    };
    let target = ctx
        .args
        .first()
        .map(|s| s.trim().to_ascii_lowercase())
        .unwrap_or_default();

    match target.as_str() {
        "" => Reply::text(bantuan(pref)),
        "mp3" | "audio" => ganti_audio(&ctx),
        "mp4" | "video" => jalankan(
            &ctx,
            &Aset {
                emoji_judul: "🎬",
                judul: "ɢᴀɴᴛɪ ᴍᴘ4",
                file_tampil: "assets/video/mp4.mp4",
                key: "mp4",
                nama_file: "mp4.mp4",
                label_sukses: "Video",
                label_error: "video",
                jenis: Jenis::Video,
            },
        ),
        "foto" => jalankan(&ctx, &aset_gambar("foto", "foto.jpeg", "ɢᴀɴᴛɪ ꜰᴏᴛᴏ")),
        "foto2" => jalankan(&ctx, &aset_gambar("foto2", "foto2.jpeg", "ɢᴀɴᴛɪ ꜰᴏᴛᴏ2")),
        "foto3" => jalankan(&ctx, &aset_gambar("foto3", "foto3.jpeg", "ɢᴀɴᴛɪ ꜰᴏᴛᴏ3")),
        "daftar" => jalankan(&ctx, &aset_gambar("daftar", "daftar.jpeg", "ɢᴀɴᴛɪ ᴅᴀꜰᴛᴀʀ")),
        "rpg" => jalankan(&ctx, &aset_gambar("rpg", "rpg.jpeg", "ɢᴀɴᴛɪ ʀᴘɢ")),
        "games" => jalankan(&ctx, &aset_gambar("games", "games.jpeg", "ɢᴀɴᴛɪ ɢᴀᴍᴇs")),
        "rules" => jalankan(&ctx, &aset_gambar("rules", "rules.jpeg", "ɢᴀɴᴛɪ ʀᴜʟᴇs")),
        "store" => jalankan(&ctx, &aset_gambar("store", "store.jpeg", "ɢᴀɴᴛɪ sᴛᴏʀᴇ")),
        "winner" => jalankan(&ctx, &aset_gambar("winner", "winner.jpeg", "ɢᴀɴᴛɪ ᴡɪɴɴᴇʀ")),
        "promote" => jalankan(&ctx, &aset_gambar("promote", "promote.jpeg", "ɢᴀɴᴛɪ ᴘʀᴏᴍᴏᴛᴇ")),
        "demote" => jalankan(&ctx, &aset_gambar("demote", "demote.jpeg", "ɢᴀɴᴛɪ ᴅᴇᴍᴏᴛᴇ")),
        "levelup" => jalankan(&ctx, &aset_gambar("levelup", "levelup.jpeg", "ɢᴀɴᴛɪ ʟᴇᴠᴇʟᴜᴘ")),
        _ => Reply::text(format!(
            "❌ Target `{target}` tidak dikenal.\n\n{}",
            bantuan(pref)
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tanpa_argumen_menampilkan_bantuan() {
        let r = ganti(Ctx {
            prefix: ".".into(),
            is_owner: true,
            ..Ctx::default()
        });
        assert!(r.text_body().unwrap().contains(".ganti mp3"));
    }
}
