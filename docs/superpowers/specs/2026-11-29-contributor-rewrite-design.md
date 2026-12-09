# Desain: Samakan identitas kontributor oktz-rs

## Masalah
Riwayat repo punya tiga identitas: `OktzO <oktznih@outlook.com>` (303 commit),
`Oktz <oktznih@outlook.com>` (41 commit), `Oktz <oktz@users.noreply.github.com>`
(2 commit), dan `oktz-bot <bot@oktz.local>` (3 commit). Username GitHub yang benar
adalah `OktzO`. Owner mau halaman Contributors hanya menampilkan identitasnya.

## Tujuan
- Seluruh commit (author dan committer) memakai `OktzO <oktznih@outlook.com>`.
- `main`, `audit-fixes`, dan 144 tag ikut tersamar, termasuk 41 tag annotated.
- Isi file, pesan commit, dan timestamp tidak berubah.

## Non-tujuan
- Tidak mengubah kode plugin, dependency, launcher, atau workflow CI.
- Tidak membangun/menjalankan bot dan tidak menyentuh secret atau sesi WhatsApp.
- Tidak membuat nomor rilis baru; aset Release tetap melekat pada nama tag yang sama.

## Pendekatan yang dipertimbangkan
- **A (dipilih owner): rewrite penuh.** Ubah identitas di semua commit lalu
  force-push branch dan tag. Contributors bersih, tapi hash commit berubah dan
  clone lama harus di-reset.
- **B: tanpa rewrite.** Set git config untuk commit berikutnya plus `.mailmap`
  agar tampilan lokal rapi. Aman, tapi Contributors GitHub tidak berubah.
- **C: perbaikan sisi GitHub.** Tambah email alternatif ke akun / hubungi GitHub
  Support. Tidak bisa dilakukan dari repo ini.

## Cara
1. Backup dulu: `git bundle create /data/tmp/opencode/oktz-rs-backup.bundle --all`
   dan simpan daftar ref + hash lama untuk verifikasi.
2. Kerja di clone sementara `/data/tmp/opencode/oktz-rs-rewrite` supaya workspace
   utama tidak rusak sebelum verifikasi selesai.
3. Commit dokumen desain ini di workspace utama dengan identitas yang benar.
4. Jalankan `git filter-branch --env-filter` pada `-- --all` dengan
   `--tag-name-filter cat`, menimpa `GIT_AUTHOR_NAME`, `GIT_AUTHOR_EMAIL`,
   `GIT_COMMITTER_NAME`, `GIT_COMMITTER_EMAIL`. Tanggal tidak disentuh.
5. Verifikasi: jumlah commit dan tag sama, `git shortlog -sne --all` hanya
   menampilkan `OktzO <oktznih@outlook.com>`, serta diff pohon terhadap tip lama
   hanya berisi file desain ini.
6. Force-push `main` dan `audit-fixes`, lalu paksa push ulang seluruh tag.
7. Di workspace utama: `git fetch --force --tags origin` lalu
   `git reset --hard origin/main` (working tree sudah bersih).
8. Cek status workflow dan Release `v0.2.134` masih memiliki aset
   `oktz-linux-x64` / `oktz-linux-x64-static`.

## Risiko dan batas
- Branch protection bisa menolak force-push; jika terjadi, berhenti dan lapor,
  jangan memaksa lewat bypass.
- Graf Contributors GitHub bisa membutuhkan waktu untuk segar setelah push.
- Orang yang sudah clone harus `git fetch --force --tags origin` + reset.
- Tanpa `git-filter-repo` terpasang, `git filter-branch` dipakai; repo hanya 58 MiB
  sehingga aman untuk ukuran dan RAM mesin ini.
