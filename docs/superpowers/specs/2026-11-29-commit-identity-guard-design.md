# Desain: Pengaman identitas commit

## Masalah
Agen sebelumnya melakukan commit dengan nama `Oktz` sementara emailnya sama
seperti akun GitHub `OktzO`. Guard yang hanya memeriksa email tidak akan
menangkap kesalahan yang sama, dan konfigurasi git lokal tidak ikut ter-clone.

## Tujuan
- Commit baru hanya boleh memakai `OktzO <oktznih@outlook.com>` sebagai author
  **dan** committer.
- Penolakan terjadi sebelum commit di mesin ini, dan juga ditegakkan di GitHub.
- Agen berikutnya mendapat instruksi eksplisit sebelum mulai bekerja.

## Non-tujuan
- Tidak mengubah riwayat yang sudah ada, tag, rilis, atau kode bot.
- Tidak menambah dependency atau mengubah perilaku plugin/launcher.

## Pendekatan
- **A: CI saja.** Job `identity` di `ci.yml` mengecek seluruh commit yang
  reachable dari `HEAD`. Ditegakkan di GitHub, tetapi agent baru tahu setelah
  push.
- **B: Lokal saja.** Hook `.githooks/pre-commit` plus catatan di
  `/data/home/AGENTS.md`. Mencegah lebih awal, tapi tidak berlaku di clone lain.
- **C (dipilih owner): keduanya.** CI sebagai pagar akhir, hook sebagai
  pencegah dini, AGENTS.md sebagai instruksi untuk agent berikutnya.

## Cara
1. `.github/workflows/ci.yml` — tambah job `identity` dengan `fetch-depth: 0`
   yang menjalankan:
   `git log --format='%an|%ae|%cn|%ce' HEAD | sort -u`, lalu gagal bila ada
   baris yang bukan `OktzO|oktznih@outlook.com|OktzO|oktznih@outlook.com`.
   Pemeriksaan seluruh reachable history sengaja dipilih supaya force-push
   memasang kembali riwayat lama juga tertolak.
2. `.githooks/pre-commit` (executable) — baca `git var GIT_AUTHOR_IDENT` dan
   `git var GIT_COMMITTER_IDENT`, bandingkan dengan pasangan nama/email yang
   sama; keluar dengan kode 1 bila berbeda.
3. Aktifkan di workspace ini: `git config core.hooksPath .githooks`.
4. `/data/home/AGENTS.md` — tambah aturan singkat: identitas wajib `OktzO`,
   jangan pakai `Oktz`, dan perintah aktivasi hook untuk workspace baru.

## Risiko
- Kontribusi dari bot/akun lain di masa depan akan ditolak; ini disengaja karena
  repo ini hanya punya satu pemilik.
- `core.hooksPath` tidak ikut ter-clone; agent di mesin lain harus menjalankan
  perintah aktivasi yang tercantum di AGENTS.md, dengan CI sebagai cadangan.
- Job `identity` menambah beberapa detik ke CI; tidak ada dependency baru.
