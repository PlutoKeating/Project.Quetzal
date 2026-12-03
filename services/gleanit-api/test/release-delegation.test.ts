import { createHash, generateKeyPairSync, sign } from "node:crypto";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { execFile, execFileSync } from "node:child_process";
import { promisify } from "node:util";
import { join } from "node:path";
import { tmpdir } from "node:os";
import { build } from "esbuild";
import { Miniflare, convertV4MiniflareOptions } from "miniflare";
import { afterAll, beforeAll, beforeEach, expect, it } from "vitest";
import { makeApp } from "../src/app";

const origin = "https://gleanit.plutokeating.beer";
const api = "/api/distribution/v1";
const keys = generateKeyPairSync("ed25519");
const key = keys.publicKey.export({ format: "jwk" }).x!;
const sha = (body: string) => createHash("sha256").update(body).digest("hex");
const archive = (tag: string, arch: string) => `quetzalcoatl-${tag.slice(1)}-linux-${arch}.tar.gz`;
const stable = "v2.1.5",
  preview = "v2.1.6";
let mf: Miniflare, bucket: R2Bucket;
let outbound = 0;
const get = (path: string, init = {}) => mf.dispatchFetch(origin + path, init);
const put = (path: string, body: string) => bucket.put(path, body, { sha256: sha(body) });
async function release(tag: string, archs: string[]) {
  const prefix = `files/${tag}/`;
  let sums = "";
  for (const arch of archs) {
    const name = archive(tag, arch),
      body = `${tag} ${arch}`;
    await put(prefix + name, body);
    sums += `${sha(body)}  ${name}\n`;
  }
  sums += `commit ${"a".repeat(40)} ${tag}\n`;
  await put(prefix + "SHA256SUMS", sums);
  await put(prefix + "SHA256SUMS.sig", sign(null, Buffer.from(sums), keys.privateKey).toString("base64"));
  return { version: tag, sequence: tag === stable ? 1 : 2, manifestSha256: sha(sums) };
}
const index = async (s: unknown, p: unknown) =>
  bucket.put(
    "channels.json",
    JSON.stringify({ schemaVersion: 1, product: "gleanit", generation: 2, stable: s, preview: p }),
  );
beforeAll(async () => {
  const bundle = await build({
    entryPoints: ["src/index.ts"],
    bundle: true,
    format: "esm",
    platform: "neutral",
    conditions: ["workerd", "worker", "browser"],
    mainFields: ["module", "main"],
    write: false,
  });
  const productionKey = /RELEASE_PUBKEY="([^"]+)"/.exec(
    readFileSync("../../scripts/install.sh", "utf8"),
  )![1]!;
  mf = new Miniflare(
    convertV4MiniflareOptions({
      modules: true,
      script: bundle.outputFiles[0]!.text.replace(productionKey, key),
      compatibilityDate: "2026-11-01",
      bindings: { APP_ENV: "development" },
      r2Buckets: ["RELEASES"],
      outboundService: async () => {
        outbound++;
        return new Response(null, { status: 503 });
      },
    }),
  );
  bucket = (await mf.getR2Bucket("RELEASES")) as unknown as R2Bucket;
});
beforeEach(async () => {
  await index(await release(stable, ["x64"]), await release(preview, ["x64", "arm64"]));
});
afterAll(async () => {
  await mf?.dispose();
  expect(outbound).toBe(0);
});

it("returns the exact installer lines for ordinary release tags; only a signed omission yields none", async () => {
  for (const [channel, arch, tag] of [
    ["stable", "x64", stable],
    ["preview", "x64", preview],
    ["stable", "arm64", "none"],
    ["preview", "arm64", preview],
  ]) {
    expect(await (await get(`${api}/channels/${channel}/linux-${arch}`)).text()).toBe(
      `v1 ${channel} linux-${arch} ${tag}\n`,
    );
  }
  expect((await get("/api/releases/latest")).status).toBe(200);
  expect(await (await get("/api/releases/latest")).json()).toMatchObject({
    tag_name: stable,
    channel: "stable",
    product: "gleanit",
    generation: 2,
    sequence: 1,
  });
});
it("serves the complete manifest produced by gen-sums, including each Windows companion", async () => {
  const dir = mkdtempSync(join(tmpdir(), "gleanit-sums-"));
  try {
    const roles = [
      "linux-arm64.tar.gz",
      "linux-x64.tar.gz",
      "linux-desktop-x64.tar.gz",
      "hub-linux-x64",
      "hub-linux-arm64",
      "web.tar.gz",
      "dsh-bundle.tgz",
      ...["x64", "arm64"].flatMap((a) =>
        [".zip", "-Setup.exe", "-full.nupkg"].map((s) => `windows-${a}${s}`),
      ),
    ];
    for (const role of roles) writeFileSync(join(dir, `quetzalcoatl-2.1.6-${role}`), role);
    execFileSync("bash", ["../../scripts/gen-sums.sh", dir, "--tag", preview, "--commit", "f".repeat(40)], {
      env: {
        ...process.env,
        RELEASE_SIGNING_KEY: keys.privateKey.export({ format: "pem", type: "pkcs8" }).toString(),
      },
    });
    const names = [...roles.map((r) => `quetzalcoatl-2.1.6-${r}`), "SHA256SUMS", "SHA256SUMS.sig"];
    for (const name of names) await put(`files/${preview}/${name}`, readFileSync(join(dir, name), "utf8"));
    await index(null, {
      version: preview,
      sequence: 2,
      manifestSha256: sha(readFileSync(join(dir, "SHA256SUMS"), "utf8")),
    });
    const list = (await (await get("/api/releases")).json()) as { assets: { name: string }[] }[];
    expect(list[0]?.assets.map((f) => f.name).sort()).toEqual(names.sort());
    for (const name of names)
      expect(await (await get(`/dl/${preview}/${name}`)).text()).toBe(readFileSync(join(dir, name), "utf8"));
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});
it("pins every byte to its tag and rechecks withdrawal before HEAD, Range or conditional requests", async () => {
  const name = archive(preview, "arm64"),
    path = `${api}/releases/${preview}/${name}`;
  const res = await get(path);
  expect(res.headers.get("cache-control")).toContain("no-store");
  expect(await res.text()).toBe(`${preview} arm64`);
  expect((await get(`${api}/releases/${stable}/${name}`)).status).toBe(404);
  for (const file of ["SHA256SUMS", "SHA256SUMS.sig", name])
    expect(await (await get(`/dl/${preview}/${file}`)).text()).toBe(
      await (await bucket.get(`files/${preview}/${file}`))!.text(),
    );
  const partial = await get(path, { headers: { Range: "bytes=2-4" } });
  expect(partial.status).toBe(206);
  expect(await partial.text()).toBe(".1.");
  expect((await get(path, { headers: { "If-Match": '"obsolete"' } })).status).toBe(412);
  expect((await get(path, { headers: { "If-None-Match": res.headers.get("etag")! } })).status).toBe(304);
  expect((await get(path, { headers: { Range: "bytes=50-99" } })).status).toBe(416);
  await index(await release(stable, ["x64"]), null);
  for (const init of [
    {},
    { method: "HEAD" },
    { headers: { Range: "bytes=0-2" } },
    { headers: { "If-None-Match": "*" } },
  ])
    expect((await get(path, init)).status).toBe(404);
  expect((await get(`/dl/${preview}/${name}`)).status).toBe(404);
});
it.each(["missing", "corrupt", "signature"])(
  "refuses incomplete stable release (%s) without advertising absence or sending bytes",
  async (failure) => {
    const obj = `files/${stable}/${archive(stable, "x64")}`;
    if (failure === "missing") await bucket.delete(obj);
    else await put(failure === "signature" ? `files/${stable}/SHA256SUMS.sig` : obj, "CANARY");
    for (const path of [`${api}/channels/stable/linux-arm64`, "/api/releases", `/dl/${stable}/SHA256SUMS`]) {
      const res = await get(path);
      expect(res.status).toBe(503);
      expect(res.headers.get("cache-control")).toContain("no-store");
      expect(await res.text()).not.toMatch(/CANARY|none/);
    }
  },
);
it("does not authorize from an absent index or a disallowed Host", async () => {
  await bucket.delete("channels.json");
  expect((await get(`${api}/channels/stable/linux-x64`)).status).toBe(503);
  expect((await makeApp({}).request("https://evil.example/api/releases")).status).toBe(403);
});

it("never exposes a staged private object or repairs an invalid index from storage", async () => {
  const next = await release("v2.1.7", ["x64"]);
  expect((await get(`/dl/${next.version}/SHA256SUMS`)).status).toBe(404);
  const s = await release(stable, ["x64"]);
  await index({ ...s, sequence: 3 }, next);
  expect((await get(`${api}/channels/stable/linux-arm64`)).status).toBe(503);
  await bucket.put(
    "channels.json",
    JSON.stringify({ schemaVersion: 1, product: "gleanit", generation: 2, preview: next }),
  );
  expect((await get(`${api}/channels/stable/linux-arm64`)).status).toBe(503);
});

it("does not recommend a Windows Setup without its signed same-architecture update companion", async () => {
  const name = "quetzalcoatl-2.1.5-windows-arm64-Setup.exe",
    body = "windows fixture";
  const sums = `${sha(body)}  ${name}\ncommit ${"f".repeat(40)} ${stable}\n`;
  await put(`files/${stable}/${name}`, body);
  await put(`files/${stable}/SHA256SUMS`, sums);
  await put(
    `files/${stable}/SHA256SUMS.sig`,
    sign(null, Buffer.from(sums), keys.privateKey).toString("base64"),
  );
  await index({ version: stable, sequence: 1, manifestSha256: sha(sums) }, null);
  expect((await get("/api/releases")).status).toBe(503);
  expect((await get(`/dl/${stable}/${name}`)).status).toBe(503);
});

it("does not serve a signed file from a different version, even with a shared version prefix", async () => {
  const other = archive(stable + "-rc.1", "x64");
  const sums = `${sha("canary")}  ${other}\ncommit ${"a".repeat(40)} ${stable}\n`;
  await put(`files/${stable}/${other}`, "canary");
  await put(`files/${stable}/SHA256SUMS`, sums);
  await put(
    `files/${stable}/SHA256SUMS.sig`,
    sign(null, Buffer.from(sums), keys.privateKey).toString("base64"),
  );
  await index({ version: stable, sequence: 1, manifestSha256: sha(sums) }, null);
  expect((await get(`/dl/${stable}/${other}`)).status).toBe(503);
});

// Before merging the installer candidate, point GLEANIT_INSTALLER at its source.
// Only the embedded key in a disposable copy is replaced (as in the installer suite).
const installer = readFileSync(process.env.GLEANIT_INSTALLER ?? "../../scripts/install.sh", "utf8");
it.skipIf(
  !process.env.GLEANIT_INSTALLER &&
    sha(installer) === "cbd0db96692dc9e3037f421c9fe64c4356ed92eb660694e31ace296e27405182",
)(
  "installs from workerd with the real resolver, verifier and a safe qz archive",
  async () => {
    const root = mkdtempSync(join(tmpdir(), "gleanit-reader-"));
    try {
      const fixture = join(root, "install.sh");
      writeFileSync(fixture, installer.replace(/^(RELEASE_PUBKEY=")[^"]+"$/m, `$1${key}"`));
      const shim = join(root, "tools");
      mkdirSync(shim);
      const curl = execFileSync("which", ["curl"], { encoding: "utf8" }).trim();
      writeFileSync(
        join(shim, "curl"),
        `#!/usr/bin/env bash\nurl=\${!#}\nprintf '%s\\n' "$url" >>"$REQUESTS"\ncase "$url" in ${origin}${api}/*) ;; *) exit 22;; esac\nexec "$REAL_CURL" "\${@:1:$#-1}" "$LOCAL\${url#${origin}}"\n`,
        { mode: 0o755 },
      );
      for (const cmd of ["wget", "gh", "npx", "npm"])
        writeFileSync(join(shim, cmd), '#!/bin/sh\necho "$0" >>"$REQUESTS"\nexit 1\n', { mode: 0o755 });
      async function installable(version: string, arch: string) {
        const dir = join(root, version);
        mkdirSync(join(dir, "bin"), { recursive: true });
        writeFileSync(join(dir, "bin/qz"), `#!/bin/sh\necho 'qz ${version.slice(1)}'\n`, { mode: 0o755 });
        const bytes = execFileSync("tar", ["czf", "-", "-C", dir, "bin"]);
        const name = archive(version, arch),
          digest = createHash("sha256").update(bytes).digest("hex");
        const sums = `${digest}  ${name}\ncommit ${"a".repeat(40)} ${version}\n`;
        await bucket.put(`files/${version}/${name}`, new Uint8Array(bytes), { sha256: digest });
        await put(`files/${version}/SHA256SUMS`, sums);
        await put(
          `files/${version}/SHA256SUMS.sig`,
          sign(null, Buffer.from(sums), keys.privateKey).toString("base64"),
        );
        return { version, sequence: version === stable ? 1 : 2, manifestSha256: sha(sums) };
      }
      await index(await installable(stable, "x64"), await installable(preview, "arm64"));
      for (const [i, [arch, version, args, heads]] of (
        [
          ["x64", stable, [], ["stable"]],
          ["arm64", preview, [], ["stable", "preview"]],
          ["arm64", preview, ["--channel", "preview"], ["preview"]],
          ["x64", stable, ["--version", stable], []],
        ] as const
      ).entries()) {
        const home = join(root, `home${i}`),
          requests = join(home, "requests");
        mkdirSync(home);
        const options = {
          env: {
            PATH: `${shim}:${process.env.PATH}`,
            HOME: home,
            QZ_ARCH: arch,
            QZ_OS: "Linux",
            QZ_SKIP_SERVICE: "1",
            QZ_SKIP_CONNECT: "1",
            TMPDIR: process.env.TMPDIR ?? tmpdir(),
            REAL_CURL: curl,
            REQUESTS: requests,
            LOCAL: (await mf.ready).origin,
            no_proxy: "127.0.0.1,localhost",
          },
        };
        const result = await promisify(execFile)("bash", [fixture, "--no-desktop", ...args], options);
        expect(readFileSync(join(home, ".local/share/quetzalcoatl/installed-version"), "utf8").trim()).toBe(
          version.slice(1),
        );
        expect(result.stdout).toContain("signature and sha256 verified");
        if (heads.length === 2) expect(result.stderr).toContain(preview);
        const paths = [
          ...heads.map((c) => `channels/${c}/linux-${arch}`),
          ...["SHA256SUMS", "SHA256SUMS.sig", archive(version, arch)].map(
            (name) => `releases/${version}/${name}`,
          ),
        ];
        expect(readFileSync(requests, "utf8").trimEnd().split("\n")).toEqual(
          paths.map((path) => `${origin}${api}/${path}`),
        );
        if (i === 3) {
          await bucket.delete(`files/${stable}/${archive(stable, "x64")}`);
          const failedHome = join(root, "failed");
          mkdirSync(failedHome);
          writeFileSync(requests, "");
          await expect(
            promisify(execFile)("bash", [fixture], {
              env: { ...options.env, HOME: failedHome, QZ_ARCH: "arm64" },
            }),
          ).rejects.toThrow();
          expect(readFileSync(requests, "utf8")).toBe(`${origin}${api}/channels/stable/linux-arm64\n`);
          expect(existsSync(join(failedHome, ".local/bin/qz"))).toBe(false);
        }
      }
    } finally {
      rmSync(root, { recursive: true, force: true });
    }
  },
  30000,
);
