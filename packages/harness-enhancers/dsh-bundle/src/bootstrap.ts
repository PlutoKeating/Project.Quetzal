// dsh 优先入口的后台引导。
//
// 用户只执行 `dsh plugin add` 时，本机还没有完整运行时。这里在后台下载与适配包同版本的
// 发布清单，用内置 Ed25519 公钥验签、逐文件核对 SHA-256，解包后调用 `qz install` 写入
// 含 qz_bin 的回执并登记自启。dsh 不等待下载；任何失败只写状态文件，不阻塞宿主。

import { createHash, createPublicKey, verify as cryptoVerify } from "node:crypto";
import { spawn } from "node:child_process";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
import { join, relative } from "node:path";
import { Readable } from "node:stream";
import { pipeline } from "node:stream/promises";
import { createWriteStream } from "node:fs";

export const RELEASE_REPO = "PlutoKeating/Project.Quetzal";
/** 与 scripts/install.sh 的 RELEASE_PUBKEY 相同（base64url，raw 32 字节）。 */
export const RELEASE_PUBKEY = "QbWLzC1yhOWroLTHtHiAAvVWq1UtWDiQP--D9wHaLU8";
const MAX_BYTES = 512 * 1024 * 1024;

export interface RuntimePaths {
  readonly home: string;
  readonly installRoot: string;
  readonly receipt: string;
  readonly state: string;
}

export function runtimePaths(env: NodeJS.ProcessEnv = process.env): RuntimePaths {
  const home = env["QUETZALCOATL_HOME"] ?? (process.platform === "win32"
    ? join(env["LOCALAPPDATA"] ?? join(homedir(), "AppData", "Local"), "Quetzalcoatl")
    : join(homedir(), ".quetzalcoatl"));
  const installRoot = join(home, "install", "runtime", "current");
  return {
    home,
    installRoot,
    receipt: join(home, "install", "receipt.json"),
    state: join(home, "install", "bootstrap.json"),
  };
}

function base64urlDecode(value: string): Buffer {
  return Buffer.from(value.replace(/-/g, "+").replace(/_/g, "/") + "=".repeat((4 - (value.length % 4)) % 4), "base64");
}

/** 把 raw Ed25519 公钥包装成 SPKI DER。 */
export function publicKeyFromRaw(raw: Buffer): ReturnType<typeof createPublicKey> {
  if (raw.length !== 32) throw new Error("Ed25519 public key must be 32 bytes");
  const der = Buffer.concat([Buffer.from("302a300506032b6570032100", "hex"), raw]);
  return createPublicKey({ key: der, format: "der", type: "spki" });
}

export function verifyManifest(sums: Buffer, signature: Buffer, pubkeyBase64Url: string, expectedTag: string): boolean {
  const key = publicKeyFromRaw(base64urlDecode(pubkeyBase64Url));
  if (!cryptoVerify(null, sums, key, signature)) return false;
  const text = sums.toString("utf8");
  return new RegExp(`^commit [0-9a-f]{40} ${expectedTag.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")}$`, "m").test(text);
}

/** Node 的平台名到发布资产里的平台名：资产叫 `windows-x64.zip`，不是 `win32-x64.zip`。 */
export function assetPlatform(platform: NodeJS.Platform): string | null {
  switch (platform) {
    case "linux":
      return "linux";
    case "win32":
      return "windows";
    case "darwin":
      // macOS 目前没有发布资产；返回 null 让引导明确失败，而不是去下载一个不存在的包。
      return null;
    default:
      return null;
  }
}

export function sha256(data: Buffer): string {
  return createHash("sha256").update(data).digest("hex");
}

export function manifestDigest(sums: string, name: string): string | null {
  for (const line of sums.split("\n")) {
    const match = /^([0-9a-f]{64})  (.+)$/.exec(line.trimEnd());
    if (match && match[2] === name) return match[1] ?? null;
  }
  return null;
}

interface BootstrapOptions {
  readonly version: string;
  readonly env?: NodeJS.ProcessEnv;
  readonly fetchImpl?: typeof fetch;
  readonly platform?: NodeJS.Platform;
  readonly arch?: string;
  readonly extract?: (archive: string, dir: string, platform: NodeJS.Platform) => Promise<void>;
  readonly runInstall?: (qz: string, args: string[]) => Promise<void>;
  /** 测试与镜像可用另一把公钥；生产默认内置发布公钥。 */
  readonly pubkey?: string;
}

function writeState(paths: RuntimePaths, value: Record<string, unknown>): void {
  mkdirSync(join(paths.home, "install"), { recursive: true });
  writeFileSync(paths.state, `${JSON.stringify({ ...value, at: new Date().toISOString() }, null, 2)}\n`);
}

/** 清单是小文件，给短时限；资产是几十 MB，给长时限。超时后只失败，不挂住宿主。 */
const MANIFEST_TIMEOUT_MS = 60_000;
const ASSET_TIMEOUT_MS = 15 * 60_000;

async function download(url: string, dest: string, fetchImpl: typeof fetch, timeoutMs: number): Promise<Buffer> {
  const res = await fetchImpl(url, { redirect: "follow", signal: AbortSignal.timeout(timeoutMs) });
  if (!res.ok || res.body === null) throw new Error(`HTTP ${res.status} for ${url}`);
  let total = 0;
  const stream = Readable.fromWeb(res.body as Parameters<typeof Readable.fromWeb>[0]);
  const out = createWriteStream(dest);
  stream.on("data", (chunk: Buffer) => {
    total += chunk.length;
    if (total > MAX_BYTES) stream.destroy(new Error("asset too large"));
  });
  await pipeline(stream, out);
  return readFileSync(dest);
}

export async function extractArchive(archive: string, dir: string, platform: NodeJS.Platform): Promise<void> {
  mkdirSync(dir, { recursive: true });
  const args = platform === "win32" ? ["-xf", archive, "-C", dir] : ["-xzf", archive, "-C", dir];
  await new Promise<void>((resolve, reject) => {
    const child = spawn(platform === "win32" ? "tar.exe" : "tar", args, { stdio: "ignore" });
    child.on("error", reject);
    child.on("close", (code) => (code === 0 ? resolve() : reject(new Error(`tar exited ${code}`))));
  });
}

function findRuntime(dir: string, name: string): string | null {
  for (const candidate of [join(dir, "bin", name), join(dir, name)]) {
    if (existsSync(candidate)) return candidate;
  }
  return null;
}

async function runInstall(qz: string, args: string[]): Promise<void> {
  await new Promise<void>((resolve, reject) => {
    const child = spawn(qz, args, { stdio: "ignore" });
    child.on("error", reject);
    child.on("close", (code) => (code === 0 ? resolve() : reject(new Error(`qz install exited ${code}`))));
  });
}

/** 后台引导；永不抛出。状态写到 install/bootstrap.json，dsh 下一轮继续可用。 */
export async function bootstrap(options: BootstrapOptions): Promise<"ready" | "failed"> {
  const env = options.env ?? process.env;
  const paths = runtimePaths(env);
  const fetchImpl = options.fetchImpl ?? fetch;
  const platform = options.platform ?? process.platform;
  const arch = options.arch ?? process.arch;
  const extract = options.extract ?? extractArchive;
  const install = options.runInstall ?? runInstall;
  const tag = `v${options.version}`;
  // 先于任何网络请求判断平台：没有发布资产的平台不应该去下载清单。
  const releasePlatform = assetPlatform(platform);
  if (releasePlatform === null) {
    writeState(paths, { status: "failed", version: options.version, error: `本平台 ${platform} 没有发布的完整运行时` });
    return "failed";
  }
  try {
    if (existsSync(paths.receipt)) {
      const raw: unknown = JSON.parse(readFileSync(paths.receipt, "utf8"));
      const qz = typeof raw === "object" && raw !== null ? (raw as Record<string, unknown>)["qz_bin"] : null;
      if (typeof qz === "string" && existsSync(qz)) {
        writeState(paths, { status: "ready", version: options.version, qz_bin: qz });
        return "ready";
      }
    }
    writeState(paths, { status: "downloading", version: options.version });
    const base = `https://github.com/${RELEASE_REPO}/releases/download/${tag}`;
    const sumsPath = join(paths.home, "install", "SHA256SUMS");
    const sigPath = join(paths.home, "install", "SHA256SUMS.sig");
    const sums = (await download(`${base}/SHA256SUMS`, sumsPath, fetchImpl, MANIFEST_TIMEOUT_MS)).toString("utf8");
    const sig = await download(`${base}/SHA256SUMS.sig`, sigPath, fetchImpl, MANIFEST_TIMEOUT_MS);
    if (!verifyManifest(Buffer.from(sums), Buffer.from(sig.toString("utf8").trim(), "base64"), options.pubkey ?? RELEASE_PUBKEY, tag)) {
      throw new Error("SHA256SUMS 签名或 tag 不符");
    }
    const asset = `quetzalcoatl-${options.version}-${releasePlatform}-${arch}.${platform === "win32" ? "zip" : "tar.gz"}`;
    const expected = manifestDigest(sums, asset);
    if (expected === null) throw new Error(`清单里没有 ${asset}`);
    const archive = join(paths.home, "install", asset);
    const bytes = await download(`${base}/${asset}`, archive, fetchImpl, ASSET_TIMEOUT_MS);
    if (sha256(bytes) !== expected) throw new Error(`${asset} 的 SHA-256 与清单不符`);
    await extract(archive, paths.installRoot, platform);
    const qzName = platform === "win32" ? "qz.exe" : "qz";
    const daemonName = platform === "win32" ? "quetzalcoatld.exe" : "quetzalcoatld";
    const qz = findRuntime(paths.installRoot, qzName);
    const daemon = findRuntime(paths.installRoot, daemonName);
    if (qz === null || daemon === null) throw new Error("解包后找不到 qz 或 quetzalcoatld");
    const trayName = platform === "win32" ? "quetzalcoatl-tray.exe" : "quetzalcoatl-tray";
    const tray = findRuntime(paths.installRoot, trayName);
    const installArgs = [
      "install", "--runtime-root", paths.installRoot, "--version", options.version,
      "--entry", "dsh-bootstrap", "--register", "--daemon", daemon,
    ];
    if (tray !== null) installArgs.push("--tray", tray);
    await install(qz, installArgs);
    writeState(paths, { status: "ready", version: options.version, qz_bin: qz, runtime: relative(paths.home, paths.installRoot) });
    return "ready";
  } catch (error) {
    writeState(paths, { status: "failed", version: options.version, error: error instanceof Error ? error.message : String(error) });
    return "failed";
  }
}
