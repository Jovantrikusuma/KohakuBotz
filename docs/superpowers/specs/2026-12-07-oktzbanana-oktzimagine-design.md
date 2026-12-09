# .oktzbanana dan .oktzimagine

## Tujuan

- `.oktzbanana`: edit gambar dengan prompt, model Qwen Image Edit 2511 NSFW
  lewat Gradio Space `aet256/Qwen-Image-Edit-Rapid-AIO-Loras-Experimental`.
- `.oktzimagine`: text-to-image NSFW gratis lewat Pollinations Classic.

## Non-tujuan

- Tidak ada proxy/IP rotation. Kuota HF dan limit 45 detik Pollinations
  dihitung server-side per IP; tidak diakali.
- Tidak menambah provider berbayar.

## Pendekatan

- `lib/oktz-scraper/openmedia.rs`: POST `/gradio_api/call/infer`, baca SSE
  `event: complete`, unduh URL hasil. Gambar dikirim sebagai base64 data URI,
  jadi tidak perlu unggah ke host lain. Fallback ke dua Space mirror dengan
  skema `/infer` yang sama.
- `lib/oktz-scraper/pollinations.rs`: GET
  `image.pollinations.ai/prompt/{prompt}` + `width`, `height`, `seed`.
- `plugin/src/ai/oktzbanana.rs` dan `plugin/src/ai/oktzimagine.rs`: pola sama
  `.nanobanana` (reaction ✅/❌, balas byte + MIME hasil sniff).
- Error kuota HF dan `402 FREE_LIMIT` Pollinations diteruskan sebagai pesan
  yang menyebut sisa waktu, bukan gagal generik.

## Batas yang diterima

- HF tanpa token: sekitar 2 menit GPU/hari per IP, praktis 3-4 edit.
- Pollinations gratis: 1 gambar/45 detik per IP, maks 768px, ada watermark.
