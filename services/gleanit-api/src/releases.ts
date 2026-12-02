// 发布代理复用官网 Worker 的实现（website/worker/release.ts），不在这里复制 SHA-256 校验或缓存逻辑。
// 只有 /api/releases* 与 /dl/* 会交给发布代理；其余 /api 路由属于 gleanit-api 自己。
import {
  handleRelease,
  type CacheLike,
  type Ctx,
  type ReleaseEnv,
} from "../../../website/worker/release";

export type { CacheLike, Ctx };

export interface ReleaseBindings extends ReleaseEnv {}

const isReleasePath = (pathname: string): boolean =>
  pathname === "/api/releases" || pathname === "/api/releases/latest" || pathname.startsWith("/dl/");

/** 不是发布路径时返回 null，由 gleanit-api 的路由继续处理。 */
export async function delegateRelease(
  request: Request,
  env: ReleaseBindings,
  ctx: Ctx,
): Promise<Response | null> {
  const pathname = new URL(request.url).pathname;
  if (!isReleasePath(pathname)) return null;
  return handleRelease(request, env, ctx);
}
