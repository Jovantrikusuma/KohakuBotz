//! Mengatur gaya tombol pada menu utama: bawaan (list dropdown) atau custom (quick reply).

use oktz_plugin_api::registry::InteractiveButton;
use oktz_plugin_api::{Ctx, Mutation, Reply, plugin};

pub(crate) const SETTING_KEY: &str = "menuButtonStyle";
pub(crate) const STYLE_BAWAAN: &str = "bawaan";
pub(crate) const STYLE_CUSTOM: &str = "custom";

/// Gaya tombol aktif dari setting; default `"bawaan"`.
pub(crate) fn style_aktif(ctx: &Ctx) -> &'static str {
    match ctx.setting(SETTING_KEY).and_then(|v| v.as_str()) {
        Some(STYLE_CUSTOM) => STYLE_CUSTOM,
        _ => STYLE_BAWAAN,
    }
}

fn parse_pilihan(raw: &str) -> Option<&'static str> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "1" | "bawaan" | "default" | "list" => Some(STYLE_BAWAAN),
        "2" | "custom" | "saya" | "quick" | "simple" => Some(STYLE_CUSTOM),
        _ => None,
    }
}

#[plugin(
    name = "setbutton",
    alias = ["settombol", "buttonstyle"],
    category = "owner",
    description = "Memilih gaya tombol menu: bawaan bot atau custom (quick reply)",
    usage = ".setbutton <bawaan|custom>",
    example = ".setbutton custom",
    cooldown = 3,
    energi = 0,
    is_owner = true,
    is_premium = false,
    is_group = false,
    is_private = false,
    is_admin = false,
    is_bot_admin = false
)]
pub fn setbutton(ctx: Ctx) -> Reply {
    let pref = if ctx.prefix.is_empty() {
        "."
    } else {
        ctx.prefix.as_str()
    };
    let arg = ctx.args.first().map(String::as_str).unwrap_or("").trim();

    if arg.is_empty() {
        let aktif = style_aktif(&ctx);
        let label_aktif = if aktif == STYLE_CUSTOM {
            "🍃 Custom (Quick Reply)"
        } else {
            "🌿 Bawaan Bot (List Kategori)"
        };
        let body = format!(
            "╭─〔 🪶 *ᴘᴇɴɢᴀᴛᴜʀᴀɴ ᴛᴏᴍʙᴏʟ ᴍᴇɴᴜ* 〕\n\
             │ ∘ Aktif : *{label_aktif}*\n\
             ╰───────────────✧\n\n\
             ╭─〔 ✧ *ᴘɪʟɪʜᴀɴ* ✧ 〕\n\
             │ ∘ `1` / `bawaan` — Tombol list kategori + Owner\n\
             │ ∘ `2` / `custom` — Tombol cepat (Semua Menu, Kategori, Owner)\n\
             ╰───────────────✧\n\n\
             ✦ Ketik `{pref}setbutton bawaan` atau `{pref}setbutton custom`, atau tekan tombol di bawah."
        );
        return Reply::interactive(body)
            .with_footer(ctx.config().bot.name.clone())
            .with_button_card(InteractiveButton::quick_reply(
                "🌿 Button Bawaan",
                format!("{pref}setbutton bawaan"),
            ))
            .with_button_card(InteractiveButton::quick_reply(
                "🍃 Button Custom",
                format!("{pref}setbutton custom"),
            ));
    }

    let Some(pilihan) = parse_pilihan(arg) else {
        return Reply::text(format!(
            "❌ Pilihan tidak valid.\n\nGunakan:\n∘ `{pref}setbutton bawaan`\n∘ `{pref}setbutton custom`"
        ));
    };

    let (ikon, nama, ket) = if pilihan == STYLE_CUSTOM {
        (
            "🍃",
            "Button Custom (Quick Reply)",
            "Menu akan menampilkan tombol cepat: Semua Menu, Kategori, dan Owner.",
        )
    } else {
        (
            "🌿",
            "Button Bawaan Bot",
            "Menu akan menampilkan tombol dropdown Daftar Menu + Hubungi Owner.",
        )
    };

    Reply::text(format!(
        "╭─〔 ✅ *ᴛᴏᴍʙᴏʟ ᴍᴇɴᴜ ᴅɪᴜʙᴀʜ* 〕\n\
         │ ∘ Gaya : {ikon} *{nama}*\n\
         │ ∘ Info : _{ket}_\n\
         ╰───────────────✧"
    ))
    .with_mutation(Mutation::SetSetting {
        key: SETTING_KEY.to_string(),
        value: serde_json::Value::String(pilihan.to_string()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_style_adalah_bawaan() {
        assert_eq!(style_aktif(&Ctx::default()), STYLE_BAWAAN);
    }

    #[test]
    fn parse_menerima_alias_bawaan_dan_custom() {
        assert_eq!(parse_pilihan("bawaan"), Some(STYLE_BAWAAN));
        assert_eq!(parse_pilihan("1"), Some(STYLE_BAWAAN));
        assert_eq!(parse_pilihan("custom"), Some(STYLE_CUSTOM));
        assert_eq!(parse_pilihan("saya"), Some(STYLE_CUSTOM));
        assert_eq!(parse_pilihan("2"), Some(STYLE_CUSTOM));
        assert_eq!(parse_pilihan("lain"), None);
    }

    #[test]
    fn setbutton_custom_menyimpan_setting() {
        let ctx = Ctx {
            prefix: ".".into(),
            args: vec!["custom".into()],
            is_owner: true,
            ..Ctx::default()
        };
        let r = setbutton(ctx);
        let muts = r.mutations();
        assert_eq!(muts.len(), 1);
        assert!(matches!(
            &muts[0],
            Mutation::SetSetting { key, value } if key == SETTING_KEY && value == "custom"
        ));
    }
}
