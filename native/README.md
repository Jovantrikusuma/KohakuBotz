# native

Tempat biner pendamping (ffmpeg, yt-dlp, dsb.) yang launcher pasang ke
`bin/` dari aset rilis — bukan bergantung pada PATH mesin.

## ffmpeg

Dipasang `launcher.js` (`pasangFfmpeg`) dari aset
`ffmpeg-linux-x64-static.gz`; dipakai plugin audio/sticker.
`oktz-plugin-api::ffmpeg` mencari lewat env `OTKZ_FFMPEG_PATH` → `bin/ffmpeg`
→ PATH.

## yt-dlp

Dipasang `launcher.js` (`pasangYtDlp`) dari aset `yt-dlp-linux-x64`
(biner PyInstaller mentah, tag `2026.11.23` dari rilis resmi yt-dlp).
Dipakai plugin NSFW video (`pornhub`/`xnxx`/`eporner`); butuh `ffmpeg`
yang sudah dipasang launcher. Override lewat env `OTKZ_YTDLP_PATH`.

Extractor situs berubah cepat: kalau situs berubah, naikkan tag yt-dlp di
`.github/workflows/release.yml` — tidak perlu rilis ulang bot. Lisensi
yt-dlp: Unlicense; lisensi pihak ketiga extractor lihat
<https://github.com/yt-dlp/yt-dlp/blob/master/THIRD_PARTY_LICENSES.txt>.
