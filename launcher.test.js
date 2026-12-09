// Test logika versi rilis launcher (node:test, tanpa dependensi).
// Import launcher.js aman: efek samping (unduh binary, spawn bot) hanya
// jalan kalau file itu jadi entry point.
import { test } from "node:test";
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import * as launcher from "./launcher.js";
import {
  existsSync,
  mkdtempSync,
  readdirSync,
  readFileSync,
  rmSync,
  statSync,
  writeFileSync,
} from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { createHash } from "node:crypto";
import { gzipSync } from "node:zlib";
import {
  ambilAset,
  ambilVersiTerbaru,
  pasangFfmpeg,
  pasangYtDlp,
  patutTimpaDb,
  tagDariUrl,
  tulisAtomik,
  urlAset,
  versiCocok,
} from "./launcher.js";

const AKAR = path.dirname(fileURLToPath(import.meta.url));

/** fetch palsu: rekam URL dan balas sesuai `respons` (objek atau fungsi). */
function fetchPalsu(respons) {
  const panggil = [];
  const fn = async (url) => {
    panggil.push(url);
    const r = typeof respons === "function" ? respons(url, panggil.length) : respons;
    return {
      ok: r.ok ?? true,
      status: r.status ?? 200,
      url: r.url ?? url,
      arrayBuffer: async () => r.data ?? new Uint8Array([1, 2, 3]).buffer,
    };
  };
  fn.panggil = panggil;
  return fn;
}

test("tagDariUrl ambil tag dari redirect releases/latest", () => {
  assert.equal(
    tagDariUrl("https://github.com/Jovantrikusuma/KohakuBotz/releases/tag/v0.1.8"),
    "v0.1.8"
  );
});

test("tagDariUrl ambil tag dari URL download aset", () => {
  assert.equal(
    tagDariUrl("https://github.com/Jovantrikusuma/KohakuBotz/releases/download/v0.1.8/oktz-linux-x64"),
    "v0.1.8"
  );
});

test("tagDariUrl null kalau URL tanpa tag", () => {
  assert.equal(tagDariUrl("https://github.com/Jovantrikusuma/KohakuBotz/releases/latest"), null);
  assert.equal(tagDariUrl(""), null);
});

test("urlAset pakai URL per-tag", () => {
  assert.equal(
    urlAset("v0.1.8", "oktz-linux-x64"),
    "https://github.com/Jovantrikusuma/KohakuBotz/releases/download/v0.1.8/oktz-linux-x64"
  );
});

test("urlAset tanpa tag pakai URL rilis terbaru", () => {
  assert.equal(
    urlAset(null, "oktz-linux-x64"),
    "https://github.com/Jovantrikusuma/KohakuBotz/releases/latest/download/oktz-linux-x64"
  );
});

test("ambilVersiTerbaru baca tag dari redirect", async () => {
  const f = fetchPalsu({ url: "https://github.com/Jovantrikusuma/KohakuBotz/releases/tag/v0.1.8" });
  assert.equal(await ambilVersiTerbaru(f), "v0.1.8");
  assert.equal(f.panggil[0], "https://github.com/Jovantrikusuma/KohakuBotz/releases/latest");
});

test("ambilVersiTerbaru null kalau jaringan gagal", async () => {
  const f = async () => {
    throw new Error("offline");
  };
  assert.equal(await ambilVersiTerbaru(f), null);
});

test("ambilVersiTerbaru null kalau repo belum punya rilis", async () => {
  const f = fetchPalsu({ ok: false, status: 404 });
  assert.equal(await ambilVersiTerbaru(f), null);
});

test("ambilAset unduh aset per-tag dan laporkan tag", async () => {
  const f = fetchPalsu({ data: new Uint8Array([7, 8, 9]).buffer });
  const r = await ambilAset("oktz-linux-x64-static", "v0.1.8", f);
  assert.equal(r.ok, true);
  assert.equal(r.tag, "v0.1.8");
  assert.deepEqual([...r.data], [7, 8, 9]);
  assert.equal(
    f.panggil[0],
    "https://github.com/Jovantrikusuma/KohakuBotz/releases/download/v0.1.8/oktz-linux-x64-static"
  );
});

test("ambilAset laporkan gagal tanpa exception saat 404", async () => {
  const f = fetchPalsu({ ok: false, status: 404 });
  const r = await ambilAset("oktz-linux-x64-static", "v0.1.8", f);
  assert.equal(r.ok, false);
  assert.equal(r.data, null);
});

test("ambilAset fallback ke aset glibc kalau aset statis hilang", async () => {
  const f = fetchPalsu((url) =>
    url.includes("-static")
      ? { ok: false, status: 404 }
      : { data: new Uint8Array([1]).buffer }
  );
  const r = await ambilAset("oktz-linux-x64-static", "v0.1.8", f);
  assert.equal(r.ok, true);
  assert.equal(r.nama, "oktz-linux-x64");
  assert.equal(
    f.panggil[1],
    "https://github.com/Jovantrikusuma/KohakuBotz/releases/download/v0.1.8/oktz-linux-x64"
  );
});

test("versiCocok bandingkan penanda versi", () => {
  assert.equal(versiCocok("v0.1.8\n", "v0.1.8"), true);
  assert.equal(versiCocok("v0.1.7", "v0.1.8"), false);
});

test("VERSI_BIN fallback berbentuk tag semver (bukan penanda versi basi)", async () => {
  const modul = await import("./launcher.js");
  assert.match(modul.VERSI_BIN, /^v\d+\.\d+\.\d+$/);
});

test("import launcher tanpa entry point tidak menjalankan bot", () => {
  const launcher = pathToFileURL(path.join(AKAR, "launcher.js")).href;
  const kode =
    `await import(${JSON.stringify(launcher)}); ` +
    `console.log(JSON.stringify({sigint: process.listenerCount("SIGINT"), ` +
    `sigterm: process.listenerCount("SIGTERM")}))`;
  const hasil = spawnSync(process.execPath, ["--input-type=module", "-e", kode], {
    cwd: AKAR,
    encoding: "utf8",
    timeout: 5_000,
  });
  assert.equal(hasil.status, 0, hasil.stderr);
  assert.deepEqual(JSON.parse(hasil.stdout), { sigint: 0, sigterm: 0 });
  assert.doesNotMatch(hasil.stderr, /\[launcher\]/);
});

test("pasangFfmpeg unduh aset rilis, gunzip, tulis biner +x", async () => {
  const dir = mkdtempSync(path.join(os.tmpdir(), "oktz-ff-"));
  try {
    const isi = Buffer.from("biner uji");
    const hex = createHash("sha256").update(isi).digest("hex");
    const f = fetchPalsu((url) =>
      url.endsWith(".sha256")
        ? { data: Buffer.from(`${hex}  ffmpeg-linux-x64-static\n`) }
        : { data: gzipSync(isi) }
    );
    await pasangFfmpeg("v9.9.9", f, dir);
    assert.equal(readFileSync(path.join(dir, "ffmpeg"), "utf8"), "biner uji");
    assert.notEqual(statSync(path.join(dir, "ffmpeg")).mode & 0o111, 0, "harus +x");
    assert.equal(
      f.panggil[0],
      "https://github.com/Jovantrikusuma/KohakuBotz/releases/download/v9.9.9/ffmpeg-linux-x64-static.gz"
    );
    assert.match(f.panggil[1], /ffmpeg-linux-x64-static\.sha256$/);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("pasangFfmpeg skip bila biner sudah ada", async () => {
  const dir = mkdtempSync(path.join(os.tmpdir(), "oktz-ff-"));
  try {
    // Biner wajar = besar; berkas kecil dianggap sisa unduhan terpotong.
    writeFileSync(path.join(dir, "ffmpeg"), Buffer.alloc(2 << 20));
    const f = fetchPalsu({});
    await pasangFfmpeg(null, f, dir);
    assert.equal(f.panggil.length, 0, "tidak boleh ada unduhan");
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("pasangFfmpeg pasang ulang biner terpotong dan buang yang rusak", async () => {
  const dir = mkdtempSync(path.join(os.tmpdir(), "oktz-ff-"));
  try {
    // Sisa unduhan yang terpotong.
    writeFileSync(path.join(dir, "ffmpeg"), "a");
    const isi = Buffer.alloc(2 << 20, 7);
    const hex = createHash("sha256").update(isi).digest("hex");
    const f = fetchPalsu((url) =>
      url.endsWith(".sha256")
        ? { data: Buffer.from(`${hex}  ffmpeg-linux-x64-static\n`) }
        : { data: gzipSync(isi) }
    );
    await pasangFfmpeg("v9.9.9", f, dir);
    assert.equal(readFileSync(path.join(dir, "ffmpeg")).length, isi.length, "harus dipasang ulang");

    // Gagal unduh + berkas rusak → berkas dibuang supaya bot jatuh ke PATH.
    const dir2 = mkdtempSync(path.join(os.tmpdir(), "oktz-ff-"));
    try {
      writeFileSync(path.join(dir2, "ffmpeg"), "a");
      await pasangFfmpeg("v9.9.9", async () => {
        throw new Error("offline");
      }, dir2);
      assert.equal(existsSync(path.join(dir2, "ffmpeg")), false, "berkas rusak harus dibuang");
    } finally {
      rmSync(dir2, { recursive: true, force: true });
    }
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("pasangFfmpeg membuang ffprobe lama walaupun ffmpeg sudah terpasang", async () => {
  const dir = mkdtempSync(path.join(os.tmpdir(), "oktz-ff-"));
  try {
    writeFileSync(path.join(dir, "ffmpeg"), Buffer.alloc(2 << 20, 7));
    writeFileSync(path.join(dir, "ffprobe"), Buffer.alloc(80 << 20, 9));
    const f = fetchPalsu({});
    await pasangFfmpeg(null, f, dir);
    assert.equal(f.panggil.length, 0, "ffmpeg valid tidak perlu diunduh ulang");
    assert.equal(existsSync(path.join(dir, "ffprobe")), false, "ffprobe stale harus dibuang");
    assert.equal(existsSync(path.join(dir, "ffmpeg")), true, "ffmpeg aktif tidak tersentuh");
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("pasangFfmpeg lanjut tanpa crash walau unduh gagal", async () => {
  const dir = mkdtempSync(path.join(os.tmpdir(), "oktz-ff-"));
  try {
    const f = async () => {
      throw new Error("offline");
    };
    await pasangFfmpeg("v9.9.9", f, dir);
    assert.equal(existsSync(path.join(dir, "ffmpeg")), false);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("restore gagal di creds tidak menghapus db lokal yang dilewati", () => {
  const dir = mkdtempSync(path.join(os.tmpdir(), "oktz-restore-skip-"));
  try {
    const creds = path.join(dir, "creds.json");
    const dbPath = path.join(dir, "oktz-run.db");
    const marker = `${dbPath}.ident`;
    writeFileSync(creds, "creds-lama");
    writeFileSync(dbPath, "db-lokal");
    writeFileSync(marker, "ident-lama");
    const tulis = (tujuan, isi, opsi) => {
      if (tujuan === creds) throw new Error("disk penuh");
      tulisAtomik(tujuan, isi, opsi);
    };
    assert.throws(
      () =>
        launcher.tulisArtefakPulihkan({
          credsPath: creds,
          credsRaw: "creds-baru",
          dbPath,
          dbBytes: Buffer.from("db-baru"),
          markerPath: marker,
          ident: "ident-baru",
          timpaDb: false,
          tulis,
        }),
      /disk penuh/
    );
    assert.equal(readFileSync(dbPath, "utf8"), "db-lokal");
    assert.equal(readFileSync(marker, "utf8"), "ident-lama");
    assert.equal(readFileSync(creds, "utf8"), "creds-lama");
    assert.deepEqual(readdirSync(dir).sort(), [
      "creds.json",
      "oktz-run.db",
      "oktz-run.db.ident",
    ]);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("restore gagal di tengah memulihkan artefak yang sudah ditimpa", () => {
  const dir = mkdtempSync(path.join(os.tmpdir(), "oktz-restore-rollback-"));
  try {
    const creds = path.join(dir, "creds.json");
    const dbPath = path.join(dir, "oktz-run.db");
    const marker = `${dbPath}.ident`;
    writeFileSync(creds, "creds-lama");
    writeFileSync(dbPath, "db-lokal");
    writeFileSync(marker, "ident-lama");
    const tulis = (tujuan, isi, opsi) => {
      if (tujuan === creds) throw new Error("disk penuh");
      tulisAtomik(tujuan, isi, opsi);
    };
    assert.throws(
      () =>
        launcher.tulisArtefakPulihkan({
          credsPath: creds,
          credsRaw: "creds-baru",
          dbPath,
          dbBytes: Buffer.from("db-baru"),
          markerPath: marker,
          ident: "ident-baru",
          timpaDb: true,
          tulis,
        }),
      /disk penuh/
    );
    assert.equal(readFileSync(dbPath, "utf8"), "db-lokal");
    assert.equal(readFileSync(marker, "utf8"), "ident-lama");
    assert.equal(readFileSync(creds, "utf8"), "creds-lama");
    assert.deepEqual(readdirSync(dir).sort(), [
      "creds.json",
      "oktz-run.db",
      "oktz-run.db.ident",
    ]);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("restore berhasil menimpa hanya artefak yang ditentukan", () => {
  const dir = mkdtempSync(path.join(os.tmpdir(), "oktz-restore-ok-"));
  try {
    const creds = path.join(dir, "creds.json");
    const dbPath = path.join(dir, "oktz-run.db");
    const marker = `${dbPath}.ident`;
    writeFileSync(dbPath, "db-lokal");
    launcher.tulisArtefakPulihkan({
      credsPath: creds,
      credsRaw: "creds-baru",
      dbPath,
      dbBytes: Buffer.from("db-baru"),
      markerPath: marker,
      ident: "ident-baru",
      timpaDb: false,
    });
    assert.equal(readFileSync(creds, "utf8"), "creds-baru");
    assert.equal(readFileSync(dbPath, "utf8"), "db-lokal");
    assert.equal(existsSync(marker), false);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("patutTimpaDb menolak snapshot remote yang lebih tua dari db lokal", () => {
  assert.equal(patutTimpaDb("1000", null), true, "tanpa db lokal → restore");
  assert.equal(patutTimpaDb("1000", 1000), true, "waktu sama → restore");
  assert.equal(patutTimpaDb("2000", 1000), true, "remote lebih baru → restore");
  assert.equal(patutTimpaDb("500", 1000), false, "lokal lebih baru → jangan timpa");
  assert.equal(patutTimpaDb("bukan-angka", 1000), true, "updated_at rusak → fallback aman");
  assert.equal(patutTimpaDb(null, 1000), true, "updated_at null → fallback aman");
  assert.equal(patutTimpaDb(undefined, 1000), true, "updated_at undefined → fallback aman");
});

test("tulisAtomik mengganti berkas tanpa menyisakan berkas sementara", () => {
  const dir = mkdtempSync(path.join(os.tmpdir(), "oktz-atomik-"));
  try {
    const target = path.join(dir, "creds.json");
    writeFileSync(target, "lama");
    tulisAtomik(target, "baru", { mode: 0o600 });
    assert.equal(readFileSync(target, "utf8"), "baru");
    assert.deepEqual(
      readdirSync(dir).filter((n) => n !== "creds.json"),
      [],
      "temp harus hilang setelah rename"
    );
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("pasangYtDlp unduh aset mentah, verifikasi sha256, tulis +x", async () => {
  const dir = mkdtempSync(path.join(os.tmpdir(), "oktz-ytdlp-"));
  try {
    const isi = Buffer.from("#!/bin/sh\necho 2026.11.23\n");
    const hex = createHash("sha256").update(isi).digest("hex");
    const f = fetchPalsu((url) =>
      url.endsWith(".sha256") ? { data: Buffer.from(`${hex}  yt-dlp-linux-x64\n`) } : { data: isi }
    );
    await pasangYtDlp("v9.9.9", f, dir);
    assert.equal(readFileSync(path.join(dir, "yt-dlp"), "utf8"), isi.toString());
    assert.notEqual(statSync(path.join(dir, "yt-dlp")).mode & 0o111, 0, "harus +x");
    assert.equal(
      f.panggil[0],
      "https://github.com/Jovantrikusuma/KohakuBotz/releases/download/v9.9.9/yt-dlp-linux-x64"
    );
    assert.match(f.panggil[1], /yt-dlp-linux-x64\.sha256$/);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("pasangYtDlp tolak checksum yang tidak cocok", async () => {
  const dir = mkdtempSync(path.join(os.tmpdir(), "oktz-ytdlp-"));
  try {
    const isi = Buffer.from("#!/bin/sh\necho palsu\n");
    const hex = createHash("sha256").update("byte-lain").digest("hex");
    const f = fetchPalsu((url) =>
      url.endsWith(".sha256") ? { data: Buffer.from(`${hex}  yt-dlp-linux-x64\n`) } : { data: isi }
    );
    await pasangYtDlp("v9.9.9", f, dir);
    assert.equal(existsSync(path.join(dir, "yt-dlp")), false, "checksum salah tidak boleh dipasang");
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("pasangYtDlp lewati biner yang sudah ada dan lebih dari 1 MB", async () => {
  const dir = mkdtempSync(path.join(os.tmpdir(), "oktz-ytdlp-"));
  try {
    const isi = Buffer.concat([
      Buffer.from("#!/bin/sh\necho 2026.11.23\n"),
      Buffer.alloc(1 << 20, "#"),
    ]);
    writeFileSync(path.join(dir, "yt-dlp"), isi, { mode: 0o755 });
    const f = fetchPalsu({ data: Buffer.from("x") });
    await pasangYtDlp("v9.9.9", f, dir);
    assert.equal(f.panggil.length, 0);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("pasangYtDlp pasang ulang biner yang tidak bisa dijalankan", async () => {
  const dir = mkdtempSync(path.join(os.tmpdir(), "oktz-ytdlp-"));
  try {
    writeFileSync(path.join(dir, "yt-dlp"), Buffer.alloc(2 << 20), { mode: 0o644 });
    const isi = Buffer.from("#!/bin/sh\necho 2026.11.23\n");
    const hex = createHash("sha256").update(isi).digest("hex");
    const f = fetchPalsu((url) =>
      url.endsWith(".sha256") ? { data: Buffer.from(`${hex}  yt-dlp-linux-x64\n`) } : { data: isi }
    );
    await pasangYtDlp("v9.9.9", f, dir);
    assert.equal(readFileSync(path.join(dir, "yt-dlp"), "utf8"), isi.toString());
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("jedaMundurMs menahan restart loop tanpa menunda exit normal", () => {
  const { jedaMundurMs } = launcher;
  assert.equal(jedaMundurMs(0, null), 0, "exit bersih tidak ditunda");
  assert.equal(jedaMundurMs(1, "SIGTERM"), 0, "signal dari panel tidak ditunda");
  assert.equal(jedaMundurMs(1, null), 10000, "default 10 detik");
  assert.equal(
    jedaMundurMs(1, null, { OKTZ_RESTART_DELAY_MS: "2500" }),
    2500
  );
  assert.equal(jedaMundurMs(1, null, { OKTZ_RESTART_DELAY_MS: "abc" }), 0);
});

test("bacaSupabase baca URL, key, flag aktif, dan interval minimal", () => {
  const { bacaSupabase } = launcher;
  assert.equal(bacaSupabase({}).aktif, false);
  const s = bacaSupabase({
    SUPABASE_URL: "https://abc.supabase.co/",
    SUPABASE_KEY: "secret-key",
    SUPABASE_ENABLED: "true",
    SUPABASE_SYNC_INTERVAL: "15000",
  });
  assert.equal(s.aktif, true);
  assert.equal(s.url, "https://abc.supabase.co");
  assert.equal(s.key, "secret-key");
  assert.equal(s.syncInterval, 15000);
  const off = bacaSupabase({
    SUPABASE_URL: "https://abc.supabase.co",
    SUPABASE_KEY: "secret-key",
    SUPABASE_ENABLED: "false",
  });
  assert.equal(off.aktif, false);
});

test("simpanStoresSupabase dan pulihkanStoresSupabase sinkronkan JSON round-trip", async () => {
  const { simpanStoresSupabase, pulihkanStoresSupabase } = launcher;
  const dir1 = mkdtempSync(path.join(os.tmpdir(), "oktz-sb-store1-"));
  const dir2 = mkdtempSync(path.join(os.tmpdir(), "oktz-sb-store2-"));
  try {
    writeFileSync(path.join(dir1, "users.json"), JSON.stringify({ u1: { name: "Pannn201" } }));
    const remote = new Map();
    const fetchMock = async (url, opts) => {
      if (opts.method === "POST") {
        const row = JSON.parse(opts.body);
        remote.set(row.name, row);
        return { ok: true, status: 201, text: async () => "" };
      }
      return {
        ok: true,
        status: 200,
        json: async () => Array.from(remote.values()),
      };
    };
    const sb = { url: "https://abc.supabase.co", key: "k", aktif: true, syncInterval: 30000 };
    const cache = new Map();
    const n1 = await simpanStoresSupabase(sb, dir1, cache, { fetchImpl: fetchMock });
    assert.equal(n1, 1);
    const n2 = await simpanStoresSupabase(sb, dir1, cache, { fetchImpl: fetchMock });
    assert.equal(n2, 0, "file tidak berubah tidak dikirim ulang");

    const restored = await pulihkanStoresSupabase(sb, dir2, { fetchImpl: fetchMock });
    assert.equal(restored, 1);
    const isi = JSON.parse(readFileSync(path.join(dir2, "users.json"), "utf8"));
    assert.deepEqual(isi, { u1: { name: "Pannn201" } });
  } finally {
    rmSync(dir1, { recursive: true, force: true });
    rmSync(dir2, { recursive: true, force: true });
  }
});

test("simpanSesiSupabase dan pulihkanSesiSupabase round-trip creds + db + ident", async () => {
  const { simpanSesiSupabase, pulihkanSesiSupabase, pathMarker } = launcher;
  const dir1 = mkdtempSync(path.join(os.tmpdir(), "oktz-sb-sesi1-"));
  const dir2 = mkdtempSync(path.join(os.tmpdir(), "oktz-sb-sesi2-"));
  try {
    const creds1 = path.join(dir1, "creds.json");
    const db1 = path.join(dir1, "oktz-run.db");
    writeFileSync(creds1, JSON.stringify({ registered: true, me: { id: "6281" } }));
    writeFileSync(db1, Buffer.from("sqlite-snapshot-bytes"));
    writeFileSync(pathMarker(db1), "ident-123");

    let savedRow = null;
    const fetchMock = async (_url, opts) => {
      if (opts.method === "POST") {
        savedRow = JSON.parse(opts.body);
        return { ok: true, status: 201, text: async () => "" };
      }
      return { ok: true, status: 200, json: async () => (savedRow ? [savedRow] : []) };
    };
    const sb = { url: "https://abc.supabase.co", key: "k", aktif: true, syncInterval: 30000 };
    const cache = new Map();
    const ok1 = await simpanSesiSupabase(creds1, sb, cache, { fetchImpl: fetchMock, dbPath: db1 });
    assert.equal(ok1, true);
    const ok2 = await simpanSesiSupabase(creds1, sb, cache, { fetchImpl: fetchMock, dbPath: db1 });
    assert.equal(ok2, false, "sesi tidak berubah tidak dikirim ulang");

    const creds2 = path.join(dir2, "creds.json");
    const db2 = path.join(dir2, "oktz-run.db");
    await pulihkanSesiSupabase(creds2, sb, { fetchImpl: fetchMock, dbPath: db2 });
    assert.equal(JSON.parse(readFileSync(creds2, "utf8")).registered, true);
    assert.equal(readFileSync(db2, "utf8"), "sqlite-snapshot-bytes");
    assert.equal(readFileSync(pathMarker(db2), "utf8"), "ident-123");
  } finally {
    rmSync(dir1, { recursive: true, force: true });
    rmSync(dir2, { recursive: true, force: true });
  }
});
