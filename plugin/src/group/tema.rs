//! Ubah tema warna atau wallpaper chat grup (`ProtocolMessage` type 34 / `chat_theme`).

use oktz_plugin_api::{Ctx, IncomingKind, QuotedKind, Reply, TemaGrup, plugin};

const COLOR_PRESETS: &[(&str, &str)] = &[
    ("pink", "ff69b4"),
    ("biru", "1e90ff"),
    ("ungu", "9b59b6"),
    ("hitam", "121212"),
    ("hijau", "2ecc71"),
    ("merah", "e74c3c"),
    ("kuning", "f1c40f"),
    ("oren", "e67e22"),
    ("putih", "f5f6fa"),
];

fn parse_hex_color(input: &str) -> Option<(String, u32)> {
    let lower = input.trim().to_ascii_lowercase();
    let hex = COLOR_PRESETS
        .iter()
        .find(|(nama, _)| *nama == lower)
        .map(|(_, h)| *h)
        .or_else(|| {
            let trimmed = lower.strip_prefix('#').unwrap_or(&lower);
            if trimmed.len() == 6 && trimmed.bytes().all(|b| b.is_ascii_hexdigit()) {
                Some(trimmed)
            } else {
                None
            }
        })?;
    let rgb = u32::from_str_radix(hex, 16).ok()?;
    Some((hex.to_ascii_uppercase(), 0xff00_0000 | rgb))
}

fn is_reset(input: &str) -> bool {
    matches!(
        input.trim().to_ascii_lowercase().as_str(),
        "reset" | "hapus" | "clear" | "limpar"
    )
}

fn is_url(input: &str) -> bool {
    let s = input.trim();
    (s.starts_with("http://") || s.starts_with("https://")) && !s.contains(char::is_whitespace)
}

fn has_quoted_image(ctx: &Ctx) -> bool {
    ctx.quoted()
        .is_some_and(|q| matches!(q.kind, QuotedKind::Image | QuotedKind::Document))
}

fn has_self_image(ctx: &Ctx) -> bool {
    ctx.is_media_kind(IncomingKind::Image) || ctx.is_media_kind(IncomingKind::Document)
}

fn bantuan(pref: &str, cmd: &str) -> String {
    format!(
        "╭─〔 🌿 *ᴛᴇᴍᴀ & ᴡᴀʟʟᴘᴀᴘᴇʀ ɢʀᴜᴘ* 〕\n\
         │ ∘ Warna Hex   : `{pref}{cmd} #ff69b4`\n\
         │ ∘ Warna Cepat : `{pref}{cmd} pink`\n\
         │   _(pink, biru, ungu, hitam, hijau, merah, kuning, oren, putih)_\n\
         │ ∘ Wallpaper   : Reply/kirim foto atau link gambar + `{pref}{cmd}`\n\
         │ ∘ Reset       : `{pref}{cmd} reset`\n\
         ╰───────────────✧"
    )
}

#[plugin(
    name = "tema",
    alias = ["settema", "theme", "temagc"],
    category = "group",
    description = "Mengubah tema warna atau wallpaper chat grup",
    usage = ".tema <warna|hex|reset> atau reply foto",
    example = ".tema pink",
    cooldown = 5,
    energi = 0,
    is_group = true,
    is_private = false,
    is_admin = true,
    is_bot_admin = false
)]
pub fn tema(ctx: Ctx) -> Reply {
    if !ctx.chat.ends_with("@g.us") {
        return Reply::text("❌ Perintah ini hanya bisa digunakan di dalam grup.");
    }

    let pref = if ctx.prefix.is_empty() {
        "."
    } else {
        ctx.prefix.as_str()
    };
    let cmd = if ctx.command.is_empty() {
        "tema"
    } else {
        ctx.command.as_str()
    };
    let q = ctx.text.trim();
    let ada_quoted = has_quoted_image(&ctx);
    let ada_self = has_self_image(&ctx);

    if q.is_empty() && !ada_quoted && !ada_self {
        return Reply::text(bantuan(pref, cmd));
    }

    let (tema_req, mode_label) = if is_reset(q) {
        (TemaGrup::Reset, "Reset ke tema bawaan".to_string())
    } else if let Some((hex, argb)) = parse_hex_color(q) {
        (
            TemaGrup::WarnaSolid { argb, doodle: true },
            format!("Warna #{hex}"),
        )
    } else if ada_quoted || ada_self {
        let bytes = if ada_quoted {
            ctx.download_quoted_media()
        } else {
            ctx.download_media()
        };
        match bytes {
            Ok(data) if !data.is_empty() => (TemaGrup::Wallpaper(data), "Wallpaper Foto".into()),
            Ok(_) => return Reply::text("❌ Gagal: file gambar kosong.").with_reaction("❌"),
            Err(e) => {
                return Reply::text(format!("❌ Gagal mengunduh gambar:\n> _{}_", e.message))
                    .with_reaction("❌");
            }
        }
    } else if is_url(q) {
        match ctx.http.get(q) {
            Ok(res) => {
                let data = res.body.bytes().to_vec();
                if data.is_empty() {
                    return Reply::text("❌ Gagal: gambar dari URL kosong.").with_reaction("❌");
                }
                (TemaGrup::Wallpaper(data), "Wallpaper dari URL".into())
            }
            Err(e) => {
                return Reply::text(format!("❌ Gagal mengambil gambar dari URL:\n> _{e:?}_"))
                    .with_reaction("❌");
            }
        }
    } else {
        return Reply::text(format!(
            "❌ Format tidak dikenali.\n\n{}",
            bantuan(pref, cmd)
        ));
    };

    match ctx.sock().set_tema_grup(&ctx.chat, &tema_req) {
        Ok(()) => Reply::text(format!(
            "╭─〔 ✅ *ᴛᴇᴍᴀ ɢʀᴜᴘ ᴅɪᴜʙᴀʜ* 〕\n\
             │ ∘ Mode : *{mode_label}*\n\
             ╰───────────────✧"
        ))
        .with_reaction("✅"),
        Err(e) => Reply::text(format!(
            "❌ Gagal mengubah tema grup:\n> _{}_",
            e.pesan
        ))
        .with_reaction("❌"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_warna_preset_dan_hex() {
        assert_eq!(parse_hex_color("pink"), Some(("FF69B4".into(), 0xffff_69b4)));
        assert_eq!(
            parse_hex_color("#1e90ff"),
            Some(("1E90FF".into(), 0xff1e_90ff))
        );
        assert_eq!(
            parse_hex_color("2ecc71"),
            Some(("2ECC71".into(), 0xff2e_cc71))
        );
        assert_eq!(parse_hex_color("bukanwarna"), None);
    }

    #[test]
    fn deteksi_reset_dan_url() {
        assert!(is_reset("reset"));
        assert!(is_reset("HAPUS"));
        assert!(!is_reset("pink"));
        assert!(is_url("https://example.com/a.jpg"));
        assert!(!is_url("https://example.com/a.jpg extra"));
    }
}
