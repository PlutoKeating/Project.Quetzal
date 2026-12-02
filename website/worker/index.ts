// 官网的 Worker：只接管三类路径，其余交给静态资源（wrangler.jsonc 的 run_worker_first）。
//
//   /install   构建时从 scripts/install.sh 烘焙进来的安装脚本，以 text/plain 直出。
//   /dl/*      发布资产的签名镜像，见 release.ts。
//   /api/*     发布接口镜像，见 release.ts；未知 API 由同一模块返回 404。
//
// 没有账号、令牌写在这里；GITHUB_TOKEN 是可选的 Worker Secret。
import { INSTALL_SH } from "./generated/installScripts";
import { cors, handleRelease, security, type CacheLike, type Ctx, type ReleaseEnv } from "./release";

export type { CacheLike, Ctx };

export interface Env extends ReleaseEnv {
  ASSETS: { fetch(request: Request): Promise<Response> };
  /** 测试可以覆盖烘焙的脚本，生产不设置。 */
  INSTALL_SH?: string;
}

export async function handle(request: Request, env: Env, ctx: Ctx): Promise<Response> {
  const url = new URL(request.url);
  const method = request.method;

  if (url.pathname === "/install") {
    if (method !== "GET" && method !== "HEAD") return text(405, "only GET");
    const body = env.INSTALL_SH ?? INSTALL_SH;
    const headers = security(cors(new Headers({
      "Content-Type": "text/plain; charset=utf-8",
      "Cache-Control": "public, max-age=300",
    })));
    return new Response(method === "HEAD" ? null : body, { status: 200, headers });
  }

  const released = await handleRelease(request, env, ctx);
  if (released) return released;

  const upstream = await env.ASSETS.fetch(request);
  return new Response(method === "HEAD" ? null : upstream.body, {
    status: upstream.status,
    headers: security(new Headers(upstream.headers)),
  });
}

const text = (status: number, body: string): Response =>
  new Response(body, {
    status,
    headers: security(cors(new Headers({ "Content-Type": "text/plain; charset=utf-8", "Cache-Control": "no-store" }))),
  });

export default {
  fetch(request: Request, env: Env, ctx: Ctx): Promise<Response> {
    return handle(request, env, ctx);
  },
};
