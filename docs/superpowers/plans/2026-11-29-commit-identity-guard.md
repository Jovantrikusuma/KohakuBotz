# Commit Identity Guard Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Mencegah commit dengan identitas selain `OktzO <oktznih@outlook.com>`, baik sebelum commit maupun setelah push.

**Architecture:** Job `identity` di `ci.yml` memeriksa seluruh commit yang reachable dari `HEAD` memakai format `%an|%ae|%cn|%ce`. Hook `.githooks/pre-commit` memeriksa identitas author dan committer yang efektif sebelum commit dibuat. `/data/home/AGENTS.md` memberi instruksi aktivasi hook dan aturan identitas untuk agent berikutnya.

**Tech Stack:** git 2.47.3, bash, GitHub Actions (`ubuntu-22.04`).

**Spec:** `docs/superpowers/specs/2026-11-29-commit-identity-guard-design.md`

## Global Constraints

- Identitas tunggal: `OktzO|oktznih@outlook.com|OktzO|oktznih@outlook.com` untuk pasangan author dan committer.
- Nama dan email keduanya wajib dicek; email saja tidak cukup karena kasus lama memakai email yang sama.
- Tidak mengubah riwayat commit, tag, rilis, kode plugin, launcher, atau workflow lain.
- Tidak menambah dependency; tidak menyimpan secret.
- Hook aktif di workspace ini lewat `core.hooksPath = .githooks`.
- `/data/home/AGENTS.md` berada di luar repo, jadi perubahannya tidak ikut di-commit.

## Review Focus

- Nama salah, email benar (`Oktz <oktznih@outlook.com>`) → task 1 dan 2 membandingkan `%an`/`%cn`, bukan hanya email.
- Email salah, nama benar → task 1 dan 2 membandingkan `%ae`/`%ce`.
- `git -c user.name=... commit` yang hanya mengubah committer → task 1 memeriksa `%cn|%ce`; task 2 memeriksa `GIT_COMMITTER_IDENT`.
- Hook tidak aktif setelah clone/workspace baru → task 2 memverifikasi `core.hooksPath` dan task 3 menuliskan perintah aktivasi di AGENTS.md.
- Force-push yang memasang kembali riwayat lama → task 1 memeriksa seluruh commit reachable dari `HEAD`.

---

### Task 1: Job identity di CI

**Files:**
- Modify: `.github/workflows/ci.yml`
- Create: `docs/superpowers/specs/2026-11-29-commit-identity-guard-design.md` (sudah ditulis, belum ter-commit)
- Create: `docs/superpowers/plans/2026-11-29-commit-identity-guard.md` (file ini)

**Interfaces:**
- Produces: ekspresi pengecek `git log --format='%an|%ae|%cn|%ce' HEAD | sort -u | grep -v -F -x "$expected"` yang dipakai ulang pada langkah verifikasi.

- [ ] **Step 1: Buktikan kondisi awal memperbolehkan identitas salah (RED)**

```bash
rm -rf /data/tmp/opencode/identity-red
git clone -q /data/home/oktz-rs /data/tmp/opencode/identity-red
git -C /data/tmp/opencode/identity-red -c user.name=Oktz \
  -c user.email=oktznih@outlook.com commit --allow-empty -m 'probe identitas salah'
git -C /data/tmp/opencode/identity-red log -1 --format='%an|%ae|%cn|%ce'
```

Expected: commit berhasil dibuat dan baris terakhir `Oktz|oktznih@outlook.com|Oktz|oktznih@outlook.com`.

- [ ] **Step 2: Jalankan ekspresi pengecek terhadap clone yang salah (RED)**

```bash
expected='OktzO|oktznih@outlook.com|OktzO|oktznih@outlook.com'
git -C /data/tmp/opencode/identity-red log --format='%an|%ae|%cn|%ce' HEAD \
  | sort -u | grep -v -F -x "$expected" || true
```

Expected: baris `Oktz|oktznih@outlook.com|Oktz|oktznih@outlook.com` muncul.

- [ ] **Step 3: Jalankan ekspresi yang sama terhadap repo bersih (GREEN)**

```bash
cd /data/home/oktz-rs
expected='OktzO|oktznih@outlook.com|OktzO|oktznih@outlook.com'
git log --format='%an|%ae|%cn|%ce' HEAD | sort -u | grep -v -F -x "$expected" || true
```

Expected: tidak ada output.

- [ ] **Step 4: Tambah job `identity` ke `.github/workflows/ci.yml`**

Tambahkan job berikut sebelum job `build-test`:

```yaml
  identity:
    runs-on: ubuntu-22.04
    steps:
      - uses: actions/checkout@v4
        with:
          fetch-depth: 0
          ref: ${{ github.event.pull_request.head.sha || github.sha }}
      - name: Periksa identitas commit
        run: |
          expected='OktzO|oktznih@outlook.com|OktzO|oktznih@outlook.com'
          bad=$(git log --format='%an|%ae|%cn|%ce' HEAD | sort -u | grep -v -F -x "$expected" || true)
          if [ -n "$bad" ]; then
            echo "Identitas commit tidak diizinkan: $bad"
            exit 1
          fi
```

Baris `ref` memastikan PR memeriksa commit head, bukan merge commit virtual GitHub yang committer-nya bukan pemilik repo.

- [ ] **Step 5: Verifikasi isi job**

```bash
grep -c '^  identity:$' .github/workflows/ci.yml
grep -F "OktzO|oktznih@outlook.com|OktzO|oktznih@outlook.com" .github/workflows/ci.yml
git diff --check
```

Expected: `1`, baris expected muncul, tidak ada whitespace error.

- [ ] **Step 6: Commit**

```bash
git add .github/workflows/ci.yml \
  docs/superpowers/specs/2026-11-29-commit-identity-guard-design.md \
  docs/superpowers/plans/2026-11-29-commit-identity-guard.md
git commit -m "ci: tolak commit dengan identitas selain OktzO"
```

### Task 2: Hook pre-commit lokal

**Files:**
- Create: `.githooks/pre-commit`
- Modify: konfigurasi git lokal `core.hooksPath` (bukan file ter-commit)

**Interfaces:**
- Consumes: string expected dari Task 1, `OktzO|oktznih@outlook.com|OktzO|oktznih@outlook.com`.
- Produces: `.githooks/pre-commit` yang keluar 0 hanya bila `GIT_AUTHOR_IDENT` dan `GIT_COMMITTER_IDENT` sesuai expected.

- [ ] **Step 1: Konfirmasi hook belum ada (RED)**

```bash
test ! -e .githooks/pre-commit && echo 'belum ada hook'
```

Expected: `belum ada hook`.

- [ ] **Step 2: Tulis hook**

Buat `.githooks/pre-commit` dengan isi:

```bash
#!/usr/bin/env bash
set -euo pipefail

expected='OktzO|oktznih@outlook.com|OktzO|oktznih@outlook.com'
identity() {
  git var "$1" | sed -E 's/^(.*) <(.*)> [0-9]+ [+-][0-9]+$/\1|\2/'
}
actual="$(identity GIT_AUTHOR_IDENT)|$(identity GIT_COMMITTER_IDENT)"
if [ "$actual" != "$expected" ]; then
  echo "Identitas commit harus $expected, dapat $actual" >&2
  exit 1
fi
```

Lalu `chmod +x .githooks/pre-commit`.

- [ ] **Step 3: Aktifkan hook di workspace ini**

```bash
git config core.hooksPath .githooks
git config --get core.hooksPath
```

Expected: `.githooks`.

- [ ] **Step 4: Verifikasi hook menolak identitas salah (GREEN)**

```bash
cd /data/home/oktz-rs
if GIT_AUTHOR_NAME=Oktz GIT_AUTHOR_EMAIL=oktznih@outlook.com \
   GIT_COMMITTER_NAME=Oktz GIT_COMMITTER_EMAIL=oktznih@outlook.com \
   .githooks/pre-commit; then
  echo 'GAGAL: hook menerima identitas salah'
  exit 1
fi
GIT_AUTHOR_NAME=OktzO GIT_AUTHOR_EMAIL=oktznih@outlook.com \
GIT_COMMITTER_NAME=OktzO GIT_COMMITTER_EMAIL=oktznih@outlook.com \
  .githooks/pre-commit
```

Expected: tidak ada `GAGAL`, dan pemanggilan kedua keluar 0.

- [ ] **Step 5: Verifikasi commit nyata ditolak di clone uji**

```bash
git -C /data/tmp/opencode/identity-red config core.hooksPath /data/home/oktz-rs/.githooks
if git -C /data/tmp/opencode/identity-red -c user.name=Oktz \
   -c user.email=oktznih@outlook.com commit --allow-empty -m 'harus ditolak' 2>/dev/null; then
  echo 'GAGAL: commit identitas salah diterima'
  exit 1
fi
```

Expected: `GAGAL` tidak muncul; git menolak commit karena pre-commit hook.

- [ ] **Step 6: Commit hook**

```bash
git add .githooks/pre-commit
git commit -m "chore: tambah hook penolak identitas commit salah"
```

Expected: commit berhasil karena identitas workspace sudah benar.

### Task 3: Instruksi untuk agent berikutnya

**Files:**
- Modify: `/data/home/AGENTS.md` (di luar repo, tidak di-commit)

- [ ] **Step 1: Tambah aturan identitas**

Sisipkan bagian berikut tepat sebelum heading `## Build dan test`:

```markdown
## Identitas commit
Identitas git wajib `OktzO <oktznih@outlook.com>` untuk author DAN committer.
Jangan pernah memakai nama `Oktz`, walaupun emailnya sama. Aktifkan hook sekali
per workspace dengan `git config core.hooksPath .githooks`. Hook menolak identitas
salah sebelum commit; job `identity` di CI menolaknya setelah push.
```

- [ ] **Step 2: Verifikasi**

```bash
grep -n 'core.hooksPath' /data/home/AGENTS.md
grep -n 'OktzO <oktznih@outlook.com>' /data/home/AGENTS.md
```

Expected: kedua pola ditemukan.

- [ ] **Step 3: Lapor ke owner**

Sampaikan: job CI, hook, dan instruksi sudah aktif; hook tidak ikut ter-clone sehingga workspace baru perlu menjalankan perintah dari AGENTS.md; tidak ada perubahan kode bot, tag, atau rilis.
