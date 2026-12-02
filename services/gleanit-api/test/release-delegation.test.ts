// 发布代理不重复实现：gleanit-api 把 /api/releases* 与 /dl/* 交给 website/worker/release.ts，
// 保留同样的 SHA-256 核对、缓存与版本封顶行为。
import { readFileSync } from "node:fs";
import { URL } from "node:url";
import { createHash } from "node:crypto";
import { describe, expect, it } from "vitest";
import { makeApp } from "../src/app";
import type { Env } from "../src/config";
import type { CacheLike } from "../src/releases";

const ORIGIN = "https://gleanit.plutokeating.beer";
const REPO = "PlutoKeating/Project.Quetzal";

const hex = (bytes: Uint8Array): string => createHash("sha256").update(bytes).digest("hex");

class MemoryCache implements CacheLike {
  entries = new Map<string, Response>();
  puts = 0;
  dlPuts = 0;
  async match(request: Request): Promise<Response | undefined> {
    const hit = this.entries.get(request.url);
    return hit ? hit.clone() : undefined;
  }
  async put(request: Request, response: Response): Promise<void> {
    const body = await response.arrayBuffer();
    this.puts += 1;
    if (request.url.includes("/dl/")) this.dlPuts += 1;
    this.entries.set(request.url, new Response(body, { status: response.status, headers: response.headers }));
  }
}

const textResponse = (body: string): Response =>
  new Response(body, { headers: { "Content-Type": "application/json" } });

const releaseFixture = (tag: string, assets: { name: string; bytes?: Uint8Array }[]) => ({
  tag_name: tag,
  name: `GleanIt ${tag}`,
  html_url: `https://github.com/${REPO}/releases/tag/${tag}`,
  published_at: "2026-11-01T00:00:00Z",
  draft: false,
  prerelease: false,
  assets: assets.map((a) => ({
    name: a.name,
    size: a.bytes?.byteLength ?? 0,
    digest: `sha256:${hex(a.bytes ?? new Uint8Array())}`,
    browser_download_url: `https://github.com/${REPO}/releases/download/${tag}/${a.name}`,
  })),
});

const signedAssets = (version: string) => [
  { name: `quetzalcoatl-${version}-linux-x64.tar.gz`, bytes: new TextEncoder().encode("bin") },
  { name: "SHA256SUMS", bytes: new TextEncoder().encode("sums") },
  { name: "SHA256SUMS.sig", bytes: new TextEncoder().encode("sig") },
];

const makeEnv = (route: (url: string) => Response | undefined): { env: Env; cache: MemoryCache } => {
  const cache = new MemoryCache();
  const env = {
    APP_ENV: "production",
    ALLOWED_HOSTS: "gleanit.plutokeating.beer,quetzal.plutokeating.beer",
    CORS_ORIGINS: "https://gleanit.plutokeating.beer,https://quetzal.plutokeating.beer",
    CACHE: cache,
    FETCH: async (input: RequestInfo | URL) => {
      const url = typeof input === "string" ? input : input instanceof URL ? input.toString() : input.url;
      const hit = route(url);
      if (!hit) throw new Error(`unexpected upstream request: ${url}`);
      return hit;
    },
  } as unknown as Env;
  return { env, cache };
};

const call = async (env: Env, path: string, method = "GET") => {
  const pending: Promise<unknown>[] = [];
  const res = await makeApp(env).fetch(
    new Request(`${ORIGIN}${path}`, { method }),
    env,
    {
      waitUntil: (promise: Promise<unknown>) => pending.push(promise.catch(() => undefined)),
      passThroughOnException() {},
    } as unknown as ExecutionContext,
  );
  await Promise.all(pending);
  return res;
};

const list = [releaseFixture("v1.2.0", signedAssets("1.2.0")), releaseFixture("v1.1.0", signedAssets("1.1.0"))];

const apiRoute = (npm = "1.2.0"): ((url: string) => Response | undefined) => (url) => {
  if (url.includes("api.github.com") && url.includes("/releases?")) return textResponse(JSON.stringify(list));
  if (url.includes("api.github.com") && url.includes("/releases/tags/")) {
    const tag = url.split("/tags/")[1];
    const found = list.find((r) => r.tag_name === tag);
    return found ? textResponse(JSON.stringify(found)) : new Response("not found", { status: 404 });
  }
  if (url.includes("registry.npmjs.org")) return textResponse(JSON.stringify({ version: npm }));
  if (url.includes("SHA256SUMS.sig")) return new Response(signedAssets("1.2.0")[2]?.bytes);
  if (url.includes("SHA256SUMS")) return new Response(signedAssets("1.2.0")[1]?.bytes);
  if (url.includes(".tar.gz")) return new Response(signedAssets("1.2.0")[0]?.bytes);
  return undefined;
};

describe("发布代理委派", () => {
  it("/api/releases/latest 走同一套签名过滤与 npm 封顶，下载地址改写为同源 /dl", async () => {
    const { env } = makeEnv(apiRoute("1.1.0"));
    const res = await call(env, "/api/releases/latest");
    expect(res.status).toBe(200);
    const body = (await res.json()) as {
      tag_name: string;
      assets: { name: string; browser_download_url: string }[];
    };
    expect(body.tag_name).toBe("v1.1.0");
    expect(body.assets.find((a) => a.name === "SHA256SUMS")?.browser_download_url).toBe(
      `${ORIGIN}/dl/v1.1.0/SHA256SUMS`,
    );
  });

  it("/dl/<tag>/<asset> 校验 SHA-256 后才发送并写缓存", async () => {
    const { env, cache } = makeEnv(apiRoute());
    const res = await call(env, "/dl/v1.2.0/SHA256SUMS");
    expect(res.status).toBe(200);
    expect(await res.text()).toBe("sums");
    expect(cache.dlPuts).toBe(1);
  });

  it("digest 不符时 502，且不缓存被篡改的字节", async () => {
    const signed = signedAssets("1.2.0");
    const { env, cache } = makeEnv((url) => {
      if (url.includes("/releases/tags/")) return textResponse(JSON.stringify(list[0]));
      if (url.includes("SHA256SUMS")) return new Response(new TextEncoder().encode("TAMPERED"));
      return undefined;
    });
    const res = await call(env, "/dl/v1.2.0/SHA256SUMS");
    expect(res.status).toBe(502);
    expect(await res.text()).not.toContain("TAMPERED");
    expect(cache.dlPuts).toBe(0);
    expect(signed[0]?.bytes).toBeDefined();
  });

  it("发布路径同样受 Host allowlist 约束", async () => {
    const { env } = makeEnv(apiRoute());
    const res = await makeApp({ ...env, ALLOWED_HOSTS: "gleanit.plutokeating.beer" } as Env).request(
      "https://evil.example/api/releases/latest",
    );
    expect(res.status).toBe(403);
  });

  it("website 的 Worker 与 gleanit-api 共用同一份 release 模块（不复制代码）", () => {
    const worker = readFileSync(new URL("../../../website/worker/index.ts", import.meta.url), "utf8");
    const api = readFileSync(new URL("../src/releases.ts", import.meta.url), "utf8");
    expect(worker).toContain('from "./release"');
    expect(api).toContain("website/worker/release");
  });
});
