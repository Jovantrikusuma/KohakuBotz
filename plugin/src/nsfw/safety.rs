//! Filter kata terlarang dan validasi host URL.
//!
//! Dipakai semua plugin NSFW: metadata video dicek sebelum dikirim, dan
//! URL dari pengirim hanya boleh mengarah ke domain yang diizinkan plugin
//! (kalau tidak, `yt-dlp`/resolver bisa dipakai menarik URL mana pun).

pub(crate) const KATA_TERLARANG: &[&str] = &[
    "loli",
    "lolicon",
    "lolita",
    "shota",
    "shotacon",
    "child",
    "children",
    "kid",
    "kids",
    "pedo",
    "pedophile",
    "underage",
    "preteen",
    "toddler",
    "minor",
    "minors",
];

pub(crate) fn terlarang(teks: &str) -> Option<&'static str> {
    teks.split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|t| !t.is_empty())
        .find_map(|t| {
            KATA_TERLARANG
                .iter()
                .copied()
                .find(|k| t.eq_ignore_ascii_case(k))
        })
}

pub(crate) fn aman(teks: &str) -> bool {
    terlarang(teks).is_none()
}

pub(crate) fn url_media_diizinkan(url: &str, daftar: &[&str]) -> bool {
    url.len() <= 2048 && url.starts_with("https://") && host_diizinkan(url, daftar)
}

pub(crate) fn host_diizinkan(url: &str, daftar: &[&str]) -> bool {
    let Some(sisa) = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
    else {
        return false;
    };
    let akhir = sisa.find(['/', '?', '#']).unwrap_or(sisa.len());
    let otoritas = &sisa[..akhir];
    let host = otoritas.rsplit('@').next().unwrap_or(otoritas);
    let host = host.split(':').next().unwrap_or(host).to_ascii_lowercase();
    daftar
        .iter()
        .any(|d| host == *d || host.ends_with(&format!(".{d}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kata_terlarang_ketemu_sebagai_token_utuh() {
        assert_eq!(terlarang("Cute Loli Animation"), Some("loli"));
        assert_eq!(terlarang("step-sister underage pussy"), Some("underage"));
        assert!(!aman("lolicon girl"));
    }

    #[test]
    fn substring_biasa_tidak_kena() {
        assert!(aman("minority report parody"));
        assert!(aman("chocolate milk"));
        assert!(!aman("Shota is not a name here"), "shota harus kebaca");
    }

    #[test]
    fn url_media_wajib_https_host_resmi_dan_pendek() {
        assert!(url_media_diizinkan(
            "https://cdn.nekobot.xyz/a.jpg",
            &["nekobot.xyz"]
        ));
        assert!(!url_media_diizinkan(
            "http://cdn.nekobot.xyz/a.jpg",
            &["nekobot.xyz"]
        ));
        assert!(!url_media_diizinkan(
            "https://evil.com/a.jpg",
            &["nekobot.xyz"]
        ));
        let panjang = format!("https://cdn.nekobot.xyz/{}", "a".repeat(3000));
        assert!(!url_media_diizinkan(&panjang, &["nekobot.xyz"]));
    }

    #[test]
    fn host_diizinkan_tolak_userinfo_dan_subdomain_luar() {
        let ph = &["pornhub.com"];
        assert!(host_diizinkan(
            "https://www.pornhub.com/view_video.php?viewkey=x",
            ph
        ));
        assert!(host_diizinkan(
            "https://eporner.com/video-abc/",
            &["eporner.com"]
        ));
        assert!(!host_diizinkan("https://pornhub.com@evil.com/x", ph));
        assert!(!host_diizinkan("https://pornhub.com.evil.com/x", ph));
        assert!(!host_diizinkan("https://evil.com/x", ph));
        assert!(!host_diizinkan("ftp://pornhub.com/x", ph));
        assert!(!host_diizinkan("bukan url", ph));
    }
}
