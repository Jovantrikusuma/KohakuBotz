# Contributor Rewrite Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Samakan seluruh author/committer commit dan tagger tag menjadi `OktzO <oktznih@outlook.com>` tanpa mengubah isi repo.

**Architecture:** Backup semua ref ke bundle, commit desain di workspace utama, lalu rewrite di clone mirror sementara memakai `git filter-branch --env-filter` untuk commit dan penulisan ulang 4 tag annotated. Setelah verifikasi identitas dan isi, force-push branch dan tag ke GitHub, lalu sinkronkan workspace utama.

**Tech Stack:** git 2.47.3 (`filter-branch`, `filter` tidak terpasang), bash, GitHub CLI (`gh`, login sebagai OktzO).

**Spec:** `docs/superpowers/specs/2026-11-29-contributor-rewrite-design.md`

## Global Constraints

- Identitas tunggal: nama `OktzO`, email `oktznih@outlook.com` — berlaku untuk author, committer, dan tagger.
- Jangan mengubah pesan commit, tanggal, atau isi file; satu-satunya penambahan pohon adalah file desain.
- Jangan mengubah kode plugin, dependency, launcher, atau workflow CI; jangan build atau jalankan bot.
- Jangan menulis secret, token, atau data sesi ke log, commit, atau file.
- Jangan mem-bypass branch protection; jika force-push ditolak, berhenti dan laporkan.
- Nama tag stabil untuk launcher tetap dipertahankan: `v*` (terbaru `v0.2.134`).
- Jangan membuat rilis baru; aset `oktz-linux-x64` dan `oktz-linux-x64-static` tetap pada tag yang sama.

## Review Focus

- Tag annotated yang tagger-nya masih `Oktz` (4 tag) → task 3 verifikasi `for-each-ref` tagger.
- Ref cadangan `refs/original/*` yang masih berisi identitas lama → task 3 hapus ref lalu verifikasi `shortlog --all`.
- Autentikasi push atau branch protection menolak force-push → task 4 preflight `git ls-remote`, berhenti bila gagal.
- Tag lokal tidak ikut berpindah karena `git fetch` biasa tidak menimpa tag → task 5 `fetch --force --tags` + hitung tag.
- Aset Release lepas atau nama tag berubah setelah push paksa → task 6 `gh release view v0.2.134` + cek aset.

---

### Task 1: Backup dan baseline

**Files:**
- Create: `/data/tmp/opencode/oktz-rs-backup.bundle`
- Create: `/data/tmp/opencode/rewrite-baseline.txt`

- [ ] **Step 1: Rekam baseline**

```bash
cd /data/home/oktz-rs
{
  echo "commits: $(git rev-list --count --all)"
  echo "tags: $(git tag -l | wc -l)"
  echo "annotated: $(git for-each-ref --format='%(objecttype)' refs/tags | grep -c '^tag$')"
  echo "head-tree: $(git rev-parse HEAD^{tree})"
  git for-each-ref --format='%(refname) %(objectname)' refs/heads refs/tags
  git shortlog -sne --all
} > /data/tmp/opencode/rewrite-baseline.txt
cat /data/tmp/opencode/rewrite-baseline.txt
```

Expected: `commits: 349`, `tags: 144`, `annotated: 41`.

- [ ] **Step 2: Bundle seluruh ref**

```bash
git bundle create /data/tmp/opencode/oktz-rs-backup.bundle --all
git bundle verify /data/tmp/opencode/oktz-rs-backup.bundle
```

Expected: bundle valid, semua ref tercakup.

### Task 2: Commit dokumen desain

**Files:**
- Modify: `docs/superpowers/specs/2026-11-29-contributor-rewrite-design.md` (sudah ditulis, belum ter-commit)

- [ ] **Step 1: Commit dengan identitas benar**

```bash
cd /data/home/oktz-rs
git add docs/superpowers/specs/2026-11-29-contributor-rewrite-design.md
git -c user.name=OktzO -c user.email=oktznih@outlook.com \
  commit -m "docs: catat desain rewrite identitas kontributor"
```

- [ ] **Step 2: Verifikasi workspace bersih**

```bash
git status --porcelain=v1
git log -1 --format='%an <%ae> | %cn <%ce> | %s'
```

Expected: tidak ada output dari `status`; baris log menunjukkan `OktzO <oktznih@outlook.com>` dua kali.

### Task 3: Rewrite di clone mirror sementara

**Files:**
- Create: `/data/tmp/opencode/oktz-rs-rewrite/` (bare mirror)

- [ ] **Step 1: Buat mirror**

```bash
git clone --mirror /data/home/oktz-rs /data/tmp/opencode/oktz-rs-rewrite
cd /data/tmp/opencode/oktz-rs-rewrite
git rev-list --count --all
```

Expected: `350`.

- [ ] **Step 2: Rewrite author dan committer**

```bash
git filter-branch -f --env-filter '
  export GIT_AUTHOR_NAME="OktzO"
  export GIT_AUTHOR_EMAIL="oktznih@outlook.com"
  export GIT_COMMITTER_NAME="OktzO"
  export GIT_COMMITTER_EMAIL="oktznih@outlook.com"
' --tag-name-filter cat -- --all
```

Tanggal tidak disentuh: `filter-branch` mengekspor `GIT_AUTHOR_DATE` dan `GIT_COMMITTER_DATE` asli untuk setiap commit.

- [ ] **Step 3: Tulis ulang tagger 4 tag annotated yang masih lama**

```bash
for t in $(git for-each-ref --format='%(refname:short)|%(objecttype)|%(taggername)' refs/tags \
           | awk -F'|' '$2 == "tag" && $3 != "OktzO" {print $1}'); do
  commit=$(git rev-parse "$t^{commit}")
  tanggal=$(git for-each-ref --format='%(taggerdate:iso-strict)' "refs/tags/$t")
  git cat-file tag "$t" | sed '1,/^$/d' \
    | GIT_COMMITTER_NAME=OktzO GIT_COMMITTER_EMAIL=oktznih@outlook.com \
      GIT_COMMITTER_DATE="$tanggal" git tag -f -a "$t" "$commit" -F -
done
```

Expected: 4 tag ditimpa; semua tagger sekarang `OktzO`.

- [ ] **Step 4: Hapus ref cadangan filter-branch**

```bash
git for-each-ref --format='%(refname)' refs/original | xargs -r -n1 git update-ref -d
git for-each-ref --format='%(refname)' refs/original
```

Expected: tidak ada output.

- [ ] **Step 5: Verifikasi isi dan identitas**

```bash
_test=$(git rev-list --count --all)
echo "commits: $_test"
git tag -l | wc -l
git for-each-ref --format='%(objecttype)' refs/tags | grep -c '^tag$'
git shortlog -sne --all
git for-each-ref --format='%(taggername)|%(taggeremail)' refs/tags | sort | uniq -c
git diff --stat "$(awk '/^head-tree:/{print $2}' /data/tmp/opencode/rewrite-baseline.txt)" main^{tree}
git log --format='%H %ad %s' --date=iso-strict -3
```

Expected: `350` commit, `144` tag, `41` annotated, `shortlog` hanya `350 OktzO <oktznih@outlook.com>`, satu baris tagger `41 OktzO|oktznih@outlook.com`, diff pohon hanya `docs/superpowers/specs/2026-11-29-contributor-rewrite-design.md`, tiga tanggal teratas sama dengan baseline.

### Task 4: Push paksa ke GitHub

**Files:** tidak ada file sumber yang diubah.

- [ ] **Step 1: Preflight autentikasi**

```bash
cd /data/tmp/opencode/oktz-rs-rewrite
git remote set-url origin https://github.com/OktzO/oktz-rs
git ls-remote origin HEAD
```

Expected: hash `HEAD` remote terbaca. Jika gagal, jalankan `gh auth setup-git` lalu ulangi; jika masih gagal, berhenti dan laporkan.

- [ ] **Step 2: Push branch dan tag**

```bash
git push --force origin main audit-fixes
git push --force origin 'refs/tags/*:refs/tags/*'
```

Expected: keduanya sukses. Jika branch protection menolak, jangan bypass — berhenti dan laporkan.

- [ ] **Step 3: Verifikasi remote**

```bash
git ls-remote origin refs/heads/main refs/heads/audit-fixes
git ls-remote --tags origin | grep -v '\^{}' | wc -l
```

Expected: hash remote sama dengan `git rev-parse main` dan `git rev-parse audit-fixes` di mirror; jumlah ref tag 144.

### Task 5: Sinkronisasi workspace utama

**Files:** seluruh working tree mengikuti `origin/main` (tidak ada perubahan isi kecuali file desain dari task 2).

- [ ] **Step 1: Fetch paksa dan reset**

```bash
cd /data/home/oktz-rs
git fetch --prune origin
git fetch --force --tags origin
git branch -f audit-fixes origin/audit-fixes
git reset --hard origin/main
```

Expected: `reset` sukses; tidak ada file lokal yang hilang karena `git status --porcelain` sudah kosong di task 2.

- [ ] **Step 2: Verifikasi workspace**

```bash
git status --short --branch
git rev-list --count --all
git tag -l | wc -l
git shortlog -sne --all
git log -1 --format='%h %s'
```

Expected: `## main...origin/main`, `350`, `144`, hanya `OktzO`, commit teratas `docs: catat desain rewrite identitas kontributor`.

### Task 6: Cek Release dan lapor

**Files:** tidak ada.

- [ ] **Step 1: Cek aset rilis terbaru**

```bash
gh release view v0.2.134 --json tagName,assets --jq '{tag: .tagName, assets: [.assets[].name]}'
gh run list --limit 3
```

Expected: aset `oktz-linux-x64`, `oktz-linux-x64-static`, `ffmpeg-linux-x64-static.gz`, dan `.sha256` masih ada; tidak ada workflow gagal akibat push paksa.

- [ ] **Step 2: Lapor ke owner**

Sampaikan: identitas sudah tunggal, hash commit berubah, tag tetap 144, aset Release masih ada, clone lama perlu `git fetch --force --tags origin` + reset, dan graf Contributors GitHub bisa baru segar setelah beberapa saat.
