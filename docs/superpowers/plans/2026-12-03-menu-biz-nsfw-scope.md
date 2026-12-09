# Menu banner & scoped NSFW Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Hilangkan banner layanan aman Meta dari kartu menu tanpa membuang tombol, dan batasi pemakaian NSFW: private premium, grup hanya saat `.nsfw on` (non-premium), dengan aktifasi owner atau admin+premium.

**Architecture:** Patch `whatsapp-rust` 0.8 secara lokal supaya `<biz>` kembali ke bentuk minimal 0.7. Gate NSFW dipusatkan di `oktz-router::permission::check` lewat `GroupState.nsfw` yang diparse dari `groups[chat]`; command `.nsfw on/off` di plugin menulis flag per-grup lewat `Mutation::SetGroup`.

**Tech Stack:** Rust 2024, Tokio, Cargo workspace, plugin registry `linkme`, komentar bahasa Indonesia, binary statis untuk Pterodactyl.

**Spec:** `docs/superpowers/specs/2026-12-03-menu-biz-nsfw-scope-design.md`

## Global Constraints

- `rust-version = "1.95"` di workspace; jangan turunkan.
- `whatsapp-rust` tetap 0.8; izin patch hanya di `vendor/whatsapp-rust`.
- Dilarang menambah dependency baru; `libsql-ffi` tetap menyediakan simbol sqlite3 (jangan aktifkan `bundled-sqlite`).
- Identitas commit wajib `OktzO <oktznih@outlook.com>` (author + committer).
- Komentar hanya untuk alasan non-obvious; ikuti gaya bahasa Indonesia yang ada.
- Verifikasi lokal: `cargo check`, `cargo fmt --all --check`, `cargo clippy --workspace --all-targets`, `cargo test --workspace`. Build release/test penuh di CI, jangan di panel produksi.
- Setiap push ke `main`/`master` + tag `v*` harus diikuti Release berisi `oktz-linux-x64-static`, `oktz-linux-x64`, ffmpeg, yt-dlp.

## Review Focus

- Kartu menu tanpa banner tetap dirender dengan tombol → test `tests/menu_card.rs` + test `<biz>` minimal di Task 1.
- Grup belum punya record `groups[chat]` dan non-premium memanggil NSFW → test Task 2 (`group None` → `NsfwDisabled`).
- Grup flag `on` dan non-premium memanggil NSFW → test Task 2 (diizinkan).
- Premium di grup flag `off` masih boleh → test Task 2 (diizinkan).
- Owner tanpa premium menyalakan `.nsfw on`, admin tanpa premium ditolak → test Task 3.

---

### Task 1: Patch whatsapp-rust untuk `<biz>` minimal

**Files:**
- Create: `vendor/whatsapp-rust/` (salinan source crate 0.8.0 dari crates.io)
- Modify: `vendor/whatsapp-rust/src/send/mod.rs` (`build_nested_biz`, `infer_biz_node`)
- Modify: `Cargo.toml` (`[patch.crates-io]`)
- Test: `vendor/whatsapp-rust/src/send/mod.rs` modul `biz_node_tests`, `tests/menu_card.rs`

**Interfaces:**
- Consumes: `whatsapp-rust 0.8.0` dari crates.io.
- Produces: `whatsapp_rust` tetap API yang sama; `<biz>` hasil inferensi tanpa atribut `actual_actors`/`host_storage`/`privacy_mode_ts` dan tanpa anak `quality_control`.

- [ ] **Step 1: Tulis test gagal untuk `<biz>` minimal**

Tambah di `vendor/whatsapp-rust/src/send/mod.rs` modul `biz_node_tests` (sekitar baris 8116):

```rust
#[test]
fn nested_biz_tanpa_attrs_dan_quality_control() {
    let node = build_nested_biz("123", "mixed");
    assert!(node.attrs().is_empty(), "attrs bisnis memicu banner Meta");
    let children = match node.content.as_ref() {
        Some(wacore_binary::NodeContent::Nodes(n)) => n,
        other => panic!("anak biz tak terduga: {other:?}"),
    };
    assert_eq!(children.len(), 1, "hanya interactive");
    assert!(
        children.iter().all(|c| c.tag != "quality_control"),
        "quality_control memicu banner Meta"
    );
}
```

- [ ] **Step 2: Verifikasi test gagal**

Run: `cargo test -p whatsapp-rust --lib nested_biz_tanpa_attrs_dan_quality_control`
Expected: FAIL — `node.attrs()` berisi `actual_actors`.

- [ ] **Step 3: Vendor crate & patch**

Salin isi crate `whatsapp-rust-0.8.0` ke `vendor/whatsapp-rust/` (unduh dari `https://crates.io/api/v1/crates/whatsapp-rust/0.8.0/download` bila belum ada di `/data/tmp/opencode`). Tambah di `[patch.crates-io]` root:

```toml
whatsapp-rust = { path = "vendor/whatsapp-rust" }
```

Ubah `build_nested_biz` menjadi:

```rust
fn build_nested_biz(_privacy_mode_ts: &str, flow_name: &str) -> Node {
    NodeBuilder::new("biz")
        .children([NodeBuilder::new("interactive")
            .attr("type", "native_flow")
            .attr("v", "1")
            .children([NodeBuilder::new("native_flow")
                .attr("v", "9")
                .attr("name", flow_name)
                .build()])
            .build()])
        .build()
}
```

Biarkan `infer_biz_node` dan validasi duplikat apa adanya. Tambah komentar satu baris di `build_nested_biz` bahwa attrs/quality_control sengaja dihilangkan karena memicu banner Meta.

- [ ] **Step 4: Verifikasi test lolos & menu tetap kartu**

Run: `cargo test -p whatsapp-rust --lib nested_biz_tanpa_attrs_dan_quality_control && cargo test -p oktz --test menu_card`
Expected: PASS; `tests/menu_card.rs` tetap melihat `interactiveMessage`, 3 tombol, `extra_nodes` kosong.

- [ ] **Step 5: Commit**

```bash
git add vendor/whatsapp-rust Cargo.toml vendor/whatsapp-rust/src/send/mod.rs
git commit -m "fix(wa): biz node minimal tanpa banner layanan aman Meta"
```

---

### Task 2: Gate NSFW per-grup di router

**Files:**
- Modify: `lib/oktz-router/permission.rs` (`GroupState`, `DenyReason`, `check`)
- Modify: `lib/oktz-core/config.rs` (`Messages.nsfw_disabled` + default)
- Modify: `lib/oktz-wa/pipeline.rs` (`group_state_from`)
- Test: `lib/oktz-router/permission.rs`, `lib/oktz-wa/pipeline.rs`

**Interfaces:**
- Consumes: `Caller.is_group/is_premium/is_owner/is_partner/is_admin`, `UserState.access`, `PluginMeta.category/name`.
- Produces: `GroupState.nsfw: Option<bool>`, `DenyReason::NsfwDisabled`, `Messages::nsfw_disabled`, `group_state_from` membaca `groups[chat].nsfw`.

- [ ] **Step 1: Tulis test gagal di `permission.rs`**

Tambah helper `nsfw_meta()` (`name="ass"`, `category="nsfw"`, `is_premium=true`) dan test:

```rust
#[test]
fn nsfw_grup_tanpa_flag_menolak_non_premium() {
    let m = nsfw_meta();
    assert_eq!(
        check(&caller(), &UserState::default(), &input(&m, None)),
        Err(DenyReason::NsfwDisabled)
    );
}

#[test]
fn nsfw_grup_flag_off_menolak_non_premium() {
    let m = nsfw_meta();
    let g = GroupState { nsfw: Some(false), ..Default::default() };
    assert_eq!(check(&caller(), &UserState::default(), &input(&m, Some(g))), Err(DenyReason::NsfwDisabled));
}

#[test]
fn nsfw_grup_flag_on_mengizinkan_non_premium() {
    let m = nsfw_meta();
    let g = GroupState { nsfw: Some(true), ..Default::default() };
    assert_eq!(check(&caller(), &UserState::default(), &input(&m, Some(g))), Ok(()));
}

#[test]
fn nsfw_grup_flag_off_masih_mengizinkan_premium() {
    let m = nsfw_meta();
    let mut c = caller();
    c.is_premium = true;
    assert_eq!(check(&c, &UserState::default(), &input(&m, None)), Ok(()));
}

#[test]
fn nsfw_private_non_premium_ditolak() {
    let m = nsfw_meta();
    let mut c = caller();
    c.is_group = false;
    assert_eq!(check(&c, &UserState::default(), &input(&m, None)), Err(DenyReason::PremiumOnly));
}

#[test]
fn switch_command_sendiri_tidak_kena_flag_off() {
    let mut m = nsfw_meta();
    m.name = "nsfw".into();
    let g = GroupState { nsfw: Some(false), ..Default::default() };
    assert_eq!(check(&caller(), &UserState::default(), &input(&m, Some(g))), Ok(()));
}
```

`caller()` bawaan harus diset `is_group = true` untuk test grup; bila perlu, buat `group_caller()` terpisah.

- [ ] **Step 2: Verifikasi test gagal**

Run: `cargo test -p oktz-router --lib nsfw_`
Expected: FAIL — `GroupState`/`DenyReason::NsfwDisabled` belum ada.

- [ ] **Step 3: Implementasi gate**

Di `permission.rs`: tambah `nsfw: Option<bool>` ke `GroupState`; tambah varian `NsfwDisabled` ke `DenyReason` dan cabang `Self::NsfwDisabled => m.nsfw_disabled.clone()` di `message_with`. Di `check`, setelah menghitung `access` dan `is_premium_feature`, hitung:

```rust
let is_nsfw = m.category == "nsfw" && m.name != "nsfw";
let nsfw_on = input.group.is_some_and(|g| g.nsfw == Some(true));
```

Ubah deny premium menjadi bersyarat `&& !(is_nsfw && caller.is_group && nsfw_on)`. Tambah, sebelum `Ok(())`:

```rust
if is_nsfw
    && caller.is_group
    && !nsfw_on
    && !caller.is_premium
    && !caller.is_owner
    && !caller.is_partner
    && !access
{
    return Err(DenyReason::NsfwDisabled);
}
```

Di `config.rs`: tambah `pub nsfw_disabled: String` ke `Messages` dan default satu kalimat yang menyuruh aktifkan `.nsfw on` di grup.

Di `pipeline.rs::group_state_from`: tambah `nsfw: g.get("nsfw").and_then(Value::as_bool)`.

- [ ] **Step 4: Test parser grup**

Tambah test di `lib/oktz-wa/pipeline.rs`:

```rust
#[test]
fn group_state_from_membaca_nsfw() {
    let groups = serde_json::json!({"g": {"nsfw": true}});
    let s = super::group_state_from(Some(&groups), "g").unwrap();
    assert_eq!(s.nsfw, Some(true));
}
```

Run: `cargo test -p oktz-router --lib && cargo test -p oktz-wa --lib group_state_from_membaca_nsfw`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add lib/oktz-router/permission.rs lib/oktz-core/config.rs lib/oktz-wa/pipeline.rs
git commit -m "feat(nsfw): gate per-grup untuk kategori nsfw"
```

---

### Task 3: Command `.nsfw on/off`

**Files:**
- Create: `plugin/src/nsfw/switch.rs`
- Modify: `plugin/src/nsfw/mod.rs`
- Test: `plugin/src/nsfw/switch.rs`

**Interfaces:**
- Consumes: `Ctx.is_owner`, `Ctx.roster.is_admin(&ctx.sender)`, `crate::cek::cekowner::is_premium_gate(&ctx, &ctx.sender)`, `Mutation::SetGroup`, `ctx.group_field("nsfw")`.
- Produces: plugin bernama `nsfw`, command `.nsfw`, tulis `{"nsfw": true|false}` ke `groups[ctx.chat]`.

- [ ] **Step 1: Tulis test gagal**

Buat `switch.rs` dengan modul test. Helper:

```rust
fn run(is_owner: bool, is_admin: bool, premium: bool, text: &str) -> Reply {
    let ctx = Ctx {
        command: "nsfw".into(),
        sender: "628111@s.whatsapp.net".into(),
        chat: "120363@g.us".into(),
        is_group: true,
        is_owner,
        text: text.into(),
        args: text.split_whitespace().map(str::to_string).collect(),
        roster: GroupRoster {
            participants: vec![Participant {
                jid: "628111@s.whatsapp.net".into(),
                is_admin,
                is_owner: false,
                data: serde_json::Value::Null,
            }],
            ..Default::default()
        },
        settings: serde_json::json!({
            "premiumUsers": if premium { ["628111@s.whatsapp.net"] } else { [] }
        }),
        ..Default::default()
    };
    (oktz_plugin_api::find("nsfw").unwrap().handler)(ctx)
}
```

`written(r)` mengikuti helper `antiremove.rs`: pastikan tepat satu `Mutation::SetGroup` dengan `jid == "120363@g.us"`, lalu kembalikan `data`.

```rust
#[test]
fn owner_tanpa_premium_boleh_menyalakan() {
    let data = written(&run(true, false, false, "on"));
    assert_eq!(data["nsfw"], true);
}

#[test]
fn admin_tanpa_premium_ditolak() {
    let r = run(false, true, false, "on");
    assert!(r.mutations().is_empty());
    assert!(r.without_mutations().text_body().unwrap().contains("Premium"));
}

#[test]
fn admin_premium_boleh_menyalakan() {
    let data = written(&run(false, true, true, "on"));
    assert_eq!(data["nsfw"], true);
}

#[test]
fn argumen_salah_kasih_petunjuk() {
    let r = run(true, false, false, "mungkin");
    assert!(r.mutations().is_empty());
    assert!(r.without_mutations().text_body().unwrap().contains(".nsfw on/off"));
}
```

- [ ] **Step 2: Verifikasi test gagal**

Run: `cargo test -p oktz-plugins --lib nsfw::switch`
Expected: FAIL — modul belum ada.

- [ ] **Step 3: Implementasi plugin**

Metadata:

```rust
#[plugin(
    name = "nsfw",
    category = "nsfw",
    description = "Menyalakan/mematikan NSFW di grup ini",
    usage = ".nsfw <on/off>",
    example = ".nsfw on",
    cooldown = 3,
    energi = 0,
    is_group = true,
    is_private = false
)]
```

Handler `pub fn nsfw(ctx: Ctx) -> Reply`:

- tanpa argumen → tampilkan status `ctx.group_field("nsfw").and_then(Value::as_bool)` (default mati) + `.nsfw on/off`;
- izinkan kalau `ctx.is_owner || (ctx.roster.is_admin(&ctx.sender) && crate::cek::cekowner::is_premium_gate(&ctx, &ctx.sender))`;
- kalau tidak izinkan → `Reply::text` pesan singkat, tanpa mutation;
- `on`/`off` → `Reply::text(...).with_mutation(Mutation::SetGroup { jid: ctx.chat.clone(), data: json!({"nsfw": bool}) })`.

Daftarkan `pub mod switch;` di `plugin/src/nsfw/mod.rs`.

- [ ] **Step 4: Verifikasi test lolos**

Run: `cargo test -p oktz-plugins --lib nsfw::switch`
Expected: PASS keempat test.

- [ ] **Step 5: Commit**

```bash
git add plugin/src/nsfw/switch.rs plugin/src/nsfw/mod.rs
git commit -m "feat(nsfw): toggle .nsfw on/off per grup"
```

---

### Task 4: Daftar menu & verifikasi akhir

**Files:**
- Modify: `plugin/src/nsfw/switch.rs` (description/usage sudah di Task 3 — hanya verifikasi otomatis masuk daftar)
- Test: `plugin/src/main/menucat.rs`, `tests/menu_card.rs`

**Interfaces:**
- Consumes: `all_plugins()` dari plugin registry; `menucat` memfilter `meta.category == "nsfw"`.
- Produces: `.nsfw` tampil di `menucat nsfw`/`allmenu` tanpa edit daftar statis.

- [ ] **Step 1: Tulis test gagal**

Di `plugin/src/main/menucat.rs`, tambahkan `".nsfw"` ke array assertion pada test `kategori_nsfw_menampilkan_command_individual_grup`. Nama perintah diverifikasi lewat `crate::common::nama_perintah`, jadi gunakan bentuk yang sama seperti entri lain (tanpa prefix titik bila helper menambahkannya — ikuti pola entri `ᴀss`).

- [ ] **Step 2: Verifikasi test gagal**

Run: `cargo test -p oktz-plugins --lib kategori_nsfw_menampilkan_command_individual_grup`
Expected: FAIL — `.nsfw` belum tampil.

- [ ] **Step 3: Pastikan deskripsi menyebut aturan**

Ubah `description` plugin `.nsfw` menjadi singkat berbahasa Indonesia yang menyebut: private premium, grup butuh `.nsfw on`, yang menyalakan owner atau admin+premium. Tidak menambah entri statis ke `menu.rs`/`allmenu.rs` karena keduanya dibangun dari registry.

- [ ] **Step 4: Verifikasi test lolos**

Run: `cargo test -p oktz-plugins --lib kategori_nsfw_menampilkan_command_individual_grup && cargo test -p oktz --test menu_card`
Expected: PASS.

- [ ] **Step 5: Verifikasi penuh & commit**

Run: `cargo fmt --all --check && cargo clippy --workspace --all-targets && cargo test --workspace`
Expected: 0 error, semua test lulus kecuali 18 live-test `#[ignore]`.

```bash
git add plugin/src/main/menucat.rs plugin/src/nsfw/switch.rs
git commit -m "test(nsfw): .nsfw tampil di daftar kategori"
```

Setelah Task 4 lolos, lanjut alur rilis sesuai `AGENTS.md`: push `main`, tag `v0.3.1`, verifikasi CI + Release.
