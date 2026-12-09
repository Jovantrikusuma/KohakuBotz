//! Link script bot (kartu tombol `cta_url`).

use oktz_plugin_api::registry::CardContext;
use oktz_plugin_api::{Ctx, Reply, plugin};

/// Body kartu.
pub(crate) fn body(nama_pengirim: &str, bot: &oktz_plugin_api::config::BotInfo) -> String {
    format!(
        "🌾 Halo kak *{nama_pengirim}*\n\n\
         > 🤖 *Name*: {}\n\
         > ⚙️ *Version*: {}\n\
         > 👨‍💻 *Developer*: {}",
        bot.name, bot.version, bot.developer
    )
}

#[plugin(
    name = "sc",
    alias = ["script"],
    category = "main",
    description = "Link script bot wa terbaru",
    usage = ".sc",
    example = ".sc",
    cooldown = 10,
    energi = 0,
    is_enabled = true,
    is_group = false,
    is_private = false,
    is_owner = false,
    is_premium = false,
    is_admin = false,
    is_bot_admin = false
)]
pub fn sc(ctx: Ctx) -> Reply {
    let bot = &ctx.config().bot;
    Reply::interactive(body(&ctx.push_name, bot))
        .with_footer(bot.name.clone())
        // `quoted: m`, jadi kartu mengutip pesan pemicu.
        .with_context(CardContext::new().quote_trigger())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bot() -> oktz_plugin_api::config::BotInfo {
        oktz_plugin_api::config::BotInfo {
            name: "Oktz Bot".into(),
            version: "3.3.1".into(),
            developer: "Zann".into(),
            website: "https://oktzz.xyz".into(),
        }
    }

    #[test]
    fn body_mengikuti_baris_javascript() {
        assert_eq!(
            body("Zann", &bot()),
            "🌾 Halo kak *Zann*\n\n\
             > 🤖 *Name*: Oktz Bot\n\
             > ⚙️ *Version*: 3.3.1\n\
             > 👨‍💻 *Developer*: Zann"
        );
    }

    #[test]
    fn kartu_membawa_footer_dan_tombol_cta_url() {
        let ctx = Ctx {
            push_name: "Zann".into(),
            config: std::sync::Arc::new(oktz_plugin_api::config::Runtime {
                bot: bot(),
                ..Default::default()
            }),
            ..Ctx::default()
        };

        let r = sc(ctx);
        let Reply::Interactive { kartu } = r.without_mutations() else {
            panic!("harus kartu interaktif");
        };
        let isi = &kartu.body;
        let footer = &kartu.footer;
        assert!(isi.starts_with("🌾 Halo kak *Zann*"));
        assert_eq!(footer.as_deref(), Some("Oktz Bot"));
        assert!(kartu.buttons.is_empty());
    }

    #[test]
    fn meta_sama_dengan_js() {
        let p = oktz_plugin_api::find("sc").unwrap();
        assert_eq!(p.meta.name, "sc");
        assert_eq!(p.meta.alias, ["script"]);
        assert_eq!(p.meta.category, "main");
        assert_eq!(p.meta.description, "Link script bot wa terbaru");
        assert_eq!(p.meta.usage, ".sc");
        assert_eq!(p.meta.example, ".sc");
        assert_eq!(p.meta.cooldown, 10);
        assert_eq!(p.meta.energi, 0);
        assert!(!p.meta.is_owner && !p.meta.is_premium && !p.meta.is_group);
    }
}
