// 发布代理：官网 Worker 与 gleanit-api 共用这一份代码，避免两处 SHA-256 校验/缓存/版本封顶漂移。
//
//   /dl/<tag>/<资产>       GitHub Release 资产的镜像源。只代理本仓库、符合命名规则的资产；
//                          用 GitHub 发布 JSON 里的 digest 核对 SHA-256，小文件整体校验后才缓存 7 天。
//                          大文件边转发边算、扣住最后一块，不符就让流出错；流不送入缓存。
//   /api/releases[/latest] GitHub 发布接口的镜像：改写下载地址、按 npm 版本封顶、边缘缓存 5 分钟，
//                          另存 7 天的陈旧副本供上游限流时顶上。
//
// 返回 null 表示不是发布路径，由调用方的路由继续处理。
import { Sha256 } from "./sha256";
import {
  GITHUB_RELEASES_API,
  NPM_LATEST_API,
  PLATFORMS,
  REPO,
  TAG_RE,
  assetsOf,
  capReleases,
  findPlatformAsset,
  isAllowedAsset,
  isInstallableRelease,
  pickLatest,
  rewriteAssets,
  sortReleases,
  type Release,
  type ReleaseAsset,
} from "../shared/releases";

export interface CacheLike {
  match(request: Request): Promise<Response | undefined>;
  put(request: Request, response: Response): Promise<void>;
}

export interface ReleaseEnv {
  GITHUB_TOKEN?: string;
  /** Workers 的 caches.default；测试注入内存实现。 */
  CACHE?: CacheLike;
  /** 测试注入的上游 fetch；生产用全局 fetch。 */
  FETCH?: typeof fetch;
}

export interface Ctx {
  waitUntil(promise: Promise<unknown>): void;
}

const API_TTL = 300;
const DL_TTL = 7 * 86400;
const STALE_TTL = 7 * 86400;
const RELEASE_TTL = 300;
const SMALL_MAX = 1 << 20;

const CSP = [
  "default-src 'self'",
  "script-src 'self'",
  "style-src 'self' 'unsafe-inline'",
  "img-src 'self' data:",
  "font-src 'self'",
  "connect-src 'self' https://api.github.com https://registry.npmjs.org",
  "object-src 'none'",
  "frame-ancestors 'none'",
  "base-uri 'none'",
  "form-action 'self'",
].join("; ");

export function security(headers: Headers): Headers {
  headers.set("Content-Security-Policy", CSP);
  headers.set("Strict-Transport-Security", "max-age=31536000; includeSubDomains");
  headers.set("X-Content-Type-Options", "nosniff");
  headers.set("Referrer-Policy", "strict-origin-when-cross-origin");
  headers.set("Permissions-Policy", "camera=(), microphone=(), geolocation=(), payment=(), usb=()");
  return headers;
}

export const cors = (headers: Headers): Headers => {
  headers.set("Access-Control-Allow-Origin", "*");
  headers.set("Access-Control-Expose-Headers", "Content-Length, X-Digest, X-Npm-Version, X-Upstream");
  return headers;
};

const text = (status: number, body: string): Response =>
  new Response(body, {
    status,
    headers: security(cors(new Headers({ "Content-Type": "text/plain; charset=utf-8", "Cache-Control": "no-store" }))),
  });

const fetchOf = (env: ReleaseEnv): typeof fetch => env.FETCH ?? fetch;
const cacheOf = (env: ReleaseEnv): CacheLike | undefined =>
  env.CACHE ?? (globalThis as unknown as { caches?: { default: CacheLike } }).caches?.default;

const hex = (buffer: ArrayBuffer): string =>
  [...new Uint8Array(buffer)].map((x) => x.toString(16).padStart(2, "0")).join("");

/** 处理 /api/releases* 与 /dl/*；不是发布路径时返回 null。 */
export async function handleRelease(request: Request, env: ReleaseEnv, ctx: Ctx): Promise<Response | null> {
  const url = new URL(request.url);
  const method = request.method;
  if (!url.pathname.startsWith("/dl/") && !url.pathname.startsWith("/api/")) return null;

  if (method === "OPTIONS") {
    return new Response(null, {
      status: 204,
      headers: cors(new Headers({ "Access-Control-Allow-Methods": "GET, HEAD, OPTIONS", "Access-Control-Allow-Headers": "Accept" })),
    });
  }
  if (method !== "GET" && method !== "HEAD") return text(405, "only GET");
  if (url.pathname === "/api/releases" || url.pathname === "/api/releases/latest") {
    return releases(url, request, env, ctx);
  }
  if (url.pathname.startsWith("/dl/")) return download(url, request, env, ctx);
  return text(404, "no such API");
}

type ReleaseLookup =
  | { status: "ok"; assets: ReleaseAsset[] }
  | { status: "missing" }
  | { status: "unavailable" };

const githubHeaders = {
  "User-Agent": "quetzalcoatl-site-mirror",
  Accept: "application/vnd.github+json",
  "X-GitHub-Api-Version": "2022-11-28",
};
const checkedAt = "X-Release-Checked-At";
const githubETag = "X-GitHub-List-ETag";
const recent = (res: Response) => {
  const timestamp = res.headers.get(checkedAt);
  if (!timestamp) return false;
  const age = Date.now() - Number(timestamp);
  return age >= 0 && age < RELEASE_TTL * 1000;
};

const qualifies = (r: Release | undefined, tag: string): r is Release =>
  r?.tag_name === tag && r.draft === false && isInstallableRelease(r) && PLATFORMS.some(p => findPlatformAsset(r, p));

/** Only GitHub's current list or its explicit revalidation can authorize a fallback. */
async function releaseFromList(origin: string, tag: string, env: ReleaseEnv): Promise<ReleaseLookup> {
  try {
    const cached = await cacheOf(env)?.match(new Request(`${origin}/api/releases`));
    const etag = cached?.headers.get("X-Upstream") === "github" && recent(cached) ? cached.headers.get(githubETag) : null;
    const upstream = await fetchOf(env)(`${GITHUB_RELEASES_API}?per_page=30`, {
      headers: etag ? { ...githubHeaders, "If-None-Match": etag } : githubHeaders, cache: "no-store", redirect: "manual",
    });
    const response = upstream.status === 304 && etag && upstream.headers.get("ETag") === etag && cached && recent(cached) ? cached : upstream;
    if (response.status !== 200) return { status: "unavailable" };
    const list: unknown = await response.json();
    const release = Array.isArray(list) ? list.find((r: Release) => r?.tag_name === tag) : undefined;
    if (!qualifies(release, tag)) return { status: "unavailable" };
    return { status: "ok", assets: assetsOf(release) };
  } catch {
    return { status: "unavailable" };
  }
}

/** 只由当前 GitHub 响应授权；边缘缓存不是撤回账本。 */
async function releaseByTag(origin: string, tag: string, env: ReleaseEnv): Promise<ReleaseLookup> {
  const cache = cacheOf(env);
  const key = new Request(`${origin}/api/_release-withdrawn/${tag}`);
  const fallback = async (): Promise<ReleaseLookup> => {
    const negative = await cache?.match(key);
    if (negative && recent(negative)) return { status: "missing" };
    return releaseFromList(origin, tag, env);
  };
  const withdrawn = async (): Promise<ReleaseLookup> => {
    await cache?.put(key, new Response("withdrawn", { headers: { [checkedAt]: String(Date.now()), "Cache-Control": `public, max-age=${RELEASE_TTL}` } }));
    return { status: "missing" };
  };

  const headers: Record<string, string> = { ...githubHeaders };
  if (env.GITHUB_TOKEN) headers.Authorization = `Bearer ${env.GITHUB_TOKEN}`;
  let res: Response;
  try {
    res = await fetchOf(env)(`${GITHUB_RELEASES_API}/tags/${encodeURIComponent(tag)}`, { headers, cache: "no-store", redirect: "manual" });
  } catch {
    console.warn("release tag lookup: network error");
    return fallback();
  }
  if (res.status === 404 || res.status === 410) return withdrawn();
  if (!res.ok) console.warn("release tag lookup: GitHub HTTP", res.status);
  if (res.status >= 500 && !res.headers.has("Retry-After")) return fallback();
  if (res.status !== 200) return { status: "unavailable" };
  let data: Release;
  try {
    data = await res.json() as Release;
  } catch {
    console.warn("release tag lookup: invalid GitHub JSON");
    return { status: "unavailable" };
  }
  if (!qualifies(data, tag)) return withdrawn();
  return { status: "ok", assets: assetsOf(data) };
}

/** 边转发边算 SHA-256；始终扣住最后一块，核对通过才放出，不符则让流出错。 */
function verifying(body: ReadableStream<Uint8Array>, expected: string, asset: string): ReadableStream<Uint8Array> {
  const hash = new Sha256();
  let pending: Uint8Array | undefined;
  return body.pipeThrough(
    new TransformStream<Uint8Array, Uint8Array>({
      transform(chunk, controller) {
        hash.update(chunk);
        if (pending) controller.enqueue(pending);
        pending = chunk;
      },
      flush(controller) {
        const got = hash.digestHex();
        if (got !== expected) throw new Error(`sha256 digest mismatch for ${asset}: got ${got}, signed ${expected}`);
        if (pending) controller.enqueue(pending);
      },
    }),
  );
}

async function download(url: URL, request: Request, env: ReleaseEnv, ctx: Ctx): Promise<Response> {
  const [, , tag, asset, extra] = url.pathname.split("/");
  if (!tag || !asset || extra !== undefined || !TAG_RE.test(tag) || !isAllowedAsset(asset)) {
    return text(404, "only this project's named release assets are mirrored: /dl/<tag>/<file>");
  }
  const head = request.method === "HEAD";
  const cache = cacheOf(env);
  const rel = await releaseByTag(url.origin, tag, env);
  if (rel.status === "missing") return text(404, `no such release: ${tag}`);
  // 拿不到发布元数据就无法核对 digest：宁可拒绝（fail-closed），不转发未经核对的字节。
  // 客户端与安装脚本都会在镜像失败时退回 GitHub 直连，签名校验仍是最后一道门。
  if (rel.status !== "ok") return text(502, `cannot verify ${asset}: release metadata unavailable`);

  const found = rel.assets.find((a) => a.name === asset);
  if (!found) return text(404, `release ${tag} has no ${asset}`);
  const match = /^sha256:([0-9a-f]{64})$/.exec(String(found.digest ?? "").toLowerCase());
  const expected = match?.[1];
  if (!expected) return text(502, `GitHub did not publish a sha256 digest for ${asset}; refusing to forward`);
  let size: number | undefined;
  if (typeof found.size === "number" && found.size >= 0) size = found.size;
  const key = new Request(`${url.origin}/api/_verified/dl/${tag}/${asset}?sha256=${expected}`);
  const hit = size !== undefined && size <= SMALL_MAX ? await cache?.match(key) : undefined;
  if (hit) {
    const out = withHeaders(hit, head);
    out.headers.set("Cache-Control", "no-store");
    return out;
  }

  const upstream = `https://github.com/${REPO}/releases/download/${tag}/${asset}`;
  let res: Response;
  try {
    res = await fetchOf(env)(upstream, { cache: "no-store", redirect: "follow", headers: { "User-Agent": "quetzalcoatl-site-mirror" } });
  } catch (e) {
    return text(502, `cannot reach GitHub: ${(e as Error).message}`);
  }
  if (!res.ok || !res.body) return text(res.status === 404 ? 404 : 502, `GitHub returned ${res.status}`);

  const headers = security(cors(new Headers()));
  headers.set("Content-Type", res.headers.get("Content-Type") ?? "application/octet-stream");
  headers.set("Content-Disposition", `attachment; filename="${asset}"`);
  headers.set("X-Upstream", "github");
  const len = res.headers.get("Content-Length");

  headers.set("Cache-Control", "no-store");
  headers.set("X-Digest", `sha256:${expected}`);
  if (size === undefined && len && /^\d+$/.test(len)) size = Number(len);
  if (size !== undefined) headers.set("Content-Length", String(size));

  if (size !== undefined && size <= SMALL_MAX) {
    const buf = await res.arrayBuffer();
    if (hex(await crypto.subtle.digest("SHA-256", buf)) !== expected) {
      return text(502, `${asset}: sha256 does not match the digest GitHub published; not forwarding`);
    }
    if (cache && !head) {
      const cacheHeaders = new Headers(headers);
      cacheHeaders.set("Cache-Control", `public, max-age=${DL_TTL}`);
      ctx.waitUntil(cache.put(key, new Response(buf, { status: 200, headers: cacheHeaders })).catch(() => undefined));
    }
    return new Response(head ? null : buf, { status: 200, headers });
  }

  if (head) return new Response(null, { status: 200, headers });
  // workerd can expose a Cache.put entry even if its input stream later fails.
  return new Response(verifying(res.body, expected, asset), { status: 200, headers });
}

/** npm 上引导包的最新版本（边缘缓存 5 分钟 + 7 天陈旧副本）。读不到返回 undefined。 */
async function npmLatest(origin: string, env: ReleaseEnv, ctx: Ctx): Promise<string | undefined> {
  const cache = cacheOf(env);
  const key = new Request(`${origin}/api/_npm-latest`, { method: "GET" });
  const staleKey = new Request(`${origin}/api/_npm-latest?stale=1`, { method: "GET" });
  const hit = await cache?.match(key);
  if (hit) return (await hit.text()) || undefined;
  let version: string | undefined;
  try {
    const res = await fetchOf(env)(NPM_LATEST_API, {
      headers: { Accept: "application/json", "User-Agent": "quetzalcoatl-site-mirror" },
    });
    if (res.ok) {
      const json = (await res.json()) as { version?: unknown };
      if (typeof json.version === "string" && /^\d+\.\d+\.\d+/.test(json.version)) version = json.version;
    }
  } catch {
    /* 下面用陈旧副本 */
  }
  if (!version) {
    const stale = await cache?.match(staleKey);
    return stale ? (await stale.text()) || undefined : undefined;
  }
  if (cache) {
    ctx.waitUntil(
      Promise.all([
        cache.put(key, new Response(version, { headers: { "Cache-Control": `public, max-age=${API_TTL}` } })).catch(() => undefined),
        cache.put(staleKey, new Response(version, { headers: { "Cache-Control": `public, max-age=${STALE_TTL}` } })).catch(() => undefined),
      ]),
    );
  }
  return version;
}

const fresh = (res: Response): Response => {
  res.headers.set("Cache-Control", "no-cache");
  return res;
};

function withHeaders(res: Response, head: boolean): Response {
  return new Response(head ? null : res.body, { status: res.status, headers: security(cors(new Headers(res.headers))) });
}

/** /api/releases 与 /api/releases/latest：镜像 GitHub，改写地址，按 npm 版本封顶，边缘缓存 5 分钟。 */
async function releases(url: URL, request: Request, env: ReleaseEnv, ctx: Ctx): Promise<Response> {
  const latestOnly = url.pathname.endsWith("/latest");
  const cache = cacheOf(env);
  const key = new Request(`${url.origin}${url.pathname}`, { method: "GET" });
  const staleKey = new Request(`${url.origin}${url.pathname}?stale=1`, { method: "GET" });
  const head = request.method === "HEAD";
  // latest 不能被缓存决定：否则安装器会在新版本发布后长期拿到旧版本。
  // 列表仍走缓存；latest 每次访问上游并重新计算。
  const hit = latestOnly ? undefined : await cache?.match(key);
  if (hit) return fresh(withHeaders(hit, head));

  const headers: Record<string, string> = { ...githubHeaders };
  if (env.GITHUB_TOKEN) headers.Authorization = `Bearer ${env.GITHUB_TOKEN}`;

  const stale = async (): Promise<Response | undefined> => {
    const copy = await cache?.match(staleKey);
    if (!copy) return undefined;
    const res = withHeaders(copy, head);
    res.headers.set("X-Upstream", "stale");
    return fresh(res);
  };

  const observed = String(Date.now());
  let res: Response;
  try {
    res = await fetchOf(env)(`${GITHUB_RELEASES_API}?per_page=30`, { headers, cache: "no-store", redirect: "manual" });
  } catch (e) {
    return (await stale()) ?? text(502, `cannot reach the GitHub API: ${(e as Error).message}`);
  }
  if (!res.ok) {
    const cached = await stale();
    if (cached) return cached;
    return new Response(await res.text(), {
      status: res.status,
      headers: security(cors(new Headers({ "Content-Type": "application/json; charset=utf-8", "Cache-Control": "no-store" }))),
    });
  }

  let data: unknown;
  try {
    data = await res.json();
  } catch {
    return (await stale()) ?? text(502, "GitHub returned invalid JSON");
  }
  const list = Array.isArray(data) ? (data as Release[]) : [];
  const npm = await npmLatest(url.origin, env, ctx);
  const capped = capReleases(list.map((release) => rewriteAssets(url.origin, release)), npm);
  // 只保留本产品品牌且带完整签名的发布：同仓库 V1 的 v1.11.0 没有 quetzalcoatl-* 资产，
  // 不能出现在 /api/releases，更不能被 /api/releases/latest 选中。预发布保留（带 badge），
  // 在尚无稳定版时 latest 回退到最新预发布版本。
  const qualified = sortReleases(capped.filter(isInstallableRelease));
  const body = latestOnly ? pickLatest(qualified) : qualified;
  if (latestOnly && !body) return text(404, "no signed release for this product yet");

  const outHeaders = security(
    cors(
      new Headers({
        "Content-Type": "application/json; charset=utf-8",
        "Cache-Control": `public, max-age=${API_TTL}`,
        "X-Upstream": "github",
        "X-Npm-Version": npm ?? "unknown",
      }),
    ),
  );
  const payload = JSON.stringify(body);
  const out = new Response(payload, { status: 200, headers: outHeaders });
  if (cache && !latestOnly) {
    const staleHeaders = new Headers(outHeaders);
    staleHeaders.set("Cache-Control", `public, max-age=${STALE_TTL}`);
    ctx.waitUntil(
      Promise.all([
        cache.put(key, new Response(payload, { status: 200, headers: { ...Object.fromEntries(outHeaders), [checkedAt]: observed, [githubETag]: res.headers.get("ETag") ?? "" } })).catch(() => undefined),
        cache.put(staleKey, new Response(payload, { status: 200, headers: staleHeaders })).catch(() => undefined),
      ]),
    );
  }
  return fresh(withHeaders(out, head));
}
