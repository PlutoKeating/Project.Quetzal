import test from "node:test";
import assert from "node:assert/strict";
import { generateKeyPairSync, sign, createHash } from "node:crypto";
import { mkdtempSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { tmpdir } from "node:os";
import { bootstrap, manifestDigest, verifyManifest } from "../lib/bootstrap.js";

function keypair() {
  const { publicKey, privateKey } = generateKeyPairSync("ed25519");
  const der = publicKey.export({ format: "der", type: "spki" });
  const raw = der.subarray(der.length - 32);
  const b64url = raw.toString("base64").replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
  return { privateKey, b64url };
}

function sumsFor(version: string, asset: string, bytes: Buffer): string {
  return `${createHash("sha256").update(bytes).digest("hex")}  ${asset}\ncommit ${"a".repeat(40)} v${version}\n`;
}

test("验签通过，篡改与错误 tag 被拒", () => {
  const { privateKey, b64url } = keypair();
  const sums = Buffer.from(sumsFor("2.1.2", "quetzalcoatl-2.1.2-linux-x64.tar.gz", Buffer.from("x")));
  const sig = sign(null, sums, privateKey);
  assert.equal(verifyManifest(sums, sig, b64url, "v2.1.2"), true);
  assert.equal(verifyManifest(sums, sig, b64url, "v2.1.3"), false);
  assert.equal(verifyManifest(Buffer.from(`${sums.toString()} `), sig, b64url, "v2.1.2"), false);
});

test("清单按文件名取摘要", () => {
  const sums = sumsFor("2.1.2", "quetzalcoatl-2.1.2-win32-x64.zip", Buffer.from("z"));
  assert.equal(manifestDigest(sums, "quetzalcoatl-2.1.2-win32-x64.zip"), createHash("sha256").update("z").digest("hex"));
  assert.equal(manifestDigest(sums, "missing"), null);
});

test("完整引导：验签、解包、调用 qz install 并写含 qz_bin 的状态", async () => {
  const root = mkdtempSync(join(tmpdir(), "qz-bootstrap-"));
  const home = join(root, "home");
  const version = "2.1.2";
  const asset = `quetzalcoatl-${version}-linux-x64.tar.gz`;
  const archive = Buffer.from("archive");
  const sums = sumsFor(version, asset, archive);
  const { privateKey, b64url } = keypair();
  const sig = sign(null, Buffer.from(sums), privateKey).toString("base64");
  const calls: string[][] = [];
  const fetchImpl = (async (input: string | URL) => {
    const url = String(input);
    const body = url.endsWith("SHA256SUMS") ? sums : url.endsWith("SHA256SUMS.sig") ? sig : archive;
    return new Response(body, { status: 200 });
  }) as typeof fetch;
  const result = await bootstrap({
    version,
    env: { QUETZALCOATL_HOME: home },
    platform: "linux",
    arch: "x64",
    pubkey: b64url,
    fetchImpl,
    extract: async (_archive, dir) => {
      mkdirSync(join(dir, "bin"), { recursive: true });
      writeFileSync(join(dir, "bin", "qz"), "");
      writeFileSync(join(dir, "bin", "quetzalcoatld"), "");
      writeFileSync(join(dir, "bin", "quetzalcoatl-tray"), "");
    },
    runInstall: async (qz, args) => {
      calls.push([qz, ...args]);
    },
  });
  assert.equal(result, "ready");
  assert.equal(calls.length, 1);
  assert.ok(calls[0]?.includes("dsh-bootstrap"));
  assert.ok(calls[0]?.includes("--tray"));
  const state = JSON.parse(readFileSync(join(home, "install", "bootstrap.json"), "utf8"));
  assert.equal(state.status, "ready");
  assert.match(state.qz_bin, /bin[\\/]qz$/);
});

test("下载失败只写状态，不抛出", async () => {
  const home = mkdtempSync(join(tmpdir(), "qz-bootstrap-fail-"));
  const result = await bootstrap({
    version: "2.1.2",
    env: { QUETZALCOATL_HOME: home },
    platform: "linux",
    arch: "x64",
    fetchImpl: (async () => {
      throw new Error("offline");
    }) as typeof fetch,
  });
  assert.equal(result, "failed");
  const state = JSON.parse(readFileSync(join(home, "install", "bootstrap.json"), "utf8"));
  assert.equal(state.status, "failed");
  assert.match(state.error, /offline/);
});

test("Windows 请求 windows-x64.zip，Linux arm64 请求 linux-arm64.tar.gz", async () => {
  for (const [platform, arch, expected] of [
    ["win32", "x64", "quetzalcoatl-2.1.3-windows-x64.zip"],
    ["linux", "arm64", "quetzalcoatl-2.1.3-linux-arm64.tar.gz"],
  ] as const) {
    const home = mkdtempSync(join(tmpdir(), "qz-asset-"));
    const { privateKey, b64url } = keypair();
    const body = Buffer.from("payload");
    const sums = `${createHash("sha256").update(body).digest("hex")}  ${expected}\ncommit ${"b".repeat(40)} v2.1.3\n`;
    const sig = sign(null, Buffer.from(sums), privateKey).toString("base64");
    const requested: string[] = [];
    const fetchImpl = (async (input: string | URL) => {
      const url = String(input);
      requested.push(url);
      if (url.endsWith("SHA256SUMS")) return new Response(sums, { status: 200 });
      if (url.endsWith("SHA256SUMS.sig")) return new Response(sig, { status: 200 });
      return new Response(body, { status: 200 });
    }) as typeof fetch;
    await bootstrap({ version: "2.1.3", env: { QUETZALCOATL_HOME: home }, platform, arch, pubkey: b64url, fetchImpl });
    const asset = requested.find((url) => url.endsWith(".zip") || url.endsWith(".tar.gz"));
    assert.equal(asset, `https://github.com/PlutoKeating/Project.GleanIt/releases/download/v2.1.3/${expected}`);
  }
});

test("没有发布资产的平台直接失败并写明原因", async () => {
  const home = mkdtempSync(join(tmpdir(), "qz-darwin-"));
  const result = await bootstrap({
    version: "2.1.3",
    env: { QUETZALCOATL_HOME: home },
    platform: "darwin",
    arch: "arm64",
    fetchImpl: (async () => {
      throw new Error("must not be called");
    }) as typeof fetch,
  });
  assert.equal(result, "failed");
  const state = JSON.parse(readFileSync(join(home, "install", "bootstrap.json"), "utf8"));
  assert.match(state.error, /没有发布的完整运行时/);
});
