// gleanit-api 的路由与两道边界：Host allowlist（请求能到哪个产品）与 CORS（哪些网页能读响应）。
// 账号删除回调只校验 secevent+jwt；其余 /api 路由先验 CausallyID 访问令牌，再查 deleted_subs。
import { Hono, type Context, type MiddlewareHandler } from "hono";
import { cors } from "hono/cors";
import { HTTPException } from "hono/http-exception";
import type { JWTPayload } from "jose";
import { authEvent } from "./auth-events";
import {
  grantedScopes,
  isDeleted,
  verifyAccessToken,
} from "./causally";
import { csv, DEFAULTS, type Env } from "./config";
import { createDevice, getDevices, removeDevice, revoke } from "./devices";
import { me } from "./me";
import { releaseResponse } from "./releases";
import { releaseWriter } from "./release-writer";
import { registryRoute } from "./registry";

export type AppEnv = {
  Bindings: Env;
  Variables: { auth: { sub: string; payload: JWTPayload } };
};

const LOCAL_HOSTS = new Set(["localhost", "127.0.0.1"]);
const HOST_PORT = /^([a-z0-9](?:[a-z0-9.-]*[a-z0-9])?)(?::(\d{1,5}))?$/;

function allowedHosts(raw: string | undefined): Set<string> {
  return new Set(csv(raw ?? DEFAULTS.ALLOWED_HOSTS).map((host) => host.toLowerCase()));
}

/**
 * 精确解析 host[:port]，不走 URL 归一化。
 * `evil:80@gleanit.plutokeating.beer` 含 userinfo，直接判为非法，不能借 URL 解析变成允许的 Host。
 */
function hostnameOf(raw: string): string {
  const value = raw.trim().toLowerCase();
  const match = HOST_PORT.exec(value);
  if (!match) return "";
  const [, host, port] = match;
  if (!host || host.includes("..") || host.length > 253) return "";
  if (port !== undefined) {
    const n = Number(port);
    if (!Number.isInteger(n) || n < 1 || n > 65535) return "";
  }
  return host;
}

function hostAllowed(host: string, appEnv: string | undefined, allowed: Set<string>): boolean {
  if (allowed.has(host)) return true;
  // 只有显式 development 才允许 loopback；缺失、空串、staging 等一律按生产处理。
  return appEnv === "development" && LOCAL_HOSTS.has(host);
}

/** 校验 CausallyID 访问令牌，并在 deleted_subs 有墓碑时 410。 */
export const requireAuth: MiddlewareHandler<AppEnv> = async (c, next) => {
  const header = c.req.header("Authorization");
  if (!header?.startsWith("Bearer ")) return c.json({ detail: "unauthorized" }, 401);

  const issuer = c.env.CAUSALLY_ISSUER;
  const clientIds = csv(c.env.CAUSALLY_CLIENT_IDS);
  if (!issuer || clientIds.length === 0) return c.json({ detail: "server misconfigured" }, 500);

  let payload: JWTPayload;
  try {
    payload = await verifyAccessToken(header.slice(7), { issuer, clientIds });
  } catch {
    return c.json({ detail: "unauthorized" }, 401);
  }

  const sub = String(payload.sub);
  // 绑定存在但表未建/查询失败同样 fail closed，避免把已删除账号放行。
  if (!c.env.DB) return c.json({ detail: "deletion state unavailable" }, 503);
  try {
    if (await isDeleted(c.env.DB, sub)) return c.json({ detail: "account deleted" }, 410);
  } catch (err) {
    console.error("deleted_subs check failed", err);
    return c.json({ detail: "deletion state unavailable" }, 503);
  }

  c.set("auth", { sub, payload });
  await next();
};

/** 已认证但缺少所需 scope：403。令牌缺失/无效由 requireAuth 处理为 401。 */
export function requireScope(scope: string): MiddlewareHandler<AppEnv> {
  return async (c, next) => {
    const auth = c.get("auth");
    if (!auth) return c.json({ detail: "unauthorized" }, 401);
    if (!grantedScopes(auth.payload).has(scope)) return c.json({ detail: "forbidden" }, 403);
    await next();
  };
}

export function makeApp(env: Env): Hono<AppEnv> {
  const app = new Hono<AppEnv>();
  const allowed = allowedHosts(env.ALLOWED_HOSTS);

  // 生产只认 ALLOWED_HOSTS；localhost / 127.0.0.1 只在非生产放行，供 wrangler dev 与单测使用。
  app.use("*", async (c, next) => {
    const host = hostnameOf(c.req.header("host") ?? new URL(c.req.url).host);
    if (!hostAllowed(host, c.env?.APP_ENV ?? env.APP_ENV, allowed)) {
      return c.json({ detail: "host not allowed" }, 403);
    }
    await next();
  });

  app.use("*", cors({ origin: csv(env.CORS_ORIGINS ?? DEFAULTS.CORS_ORIGINS) }));

  app.get("/health", (c) =>
    c.json({ status: "ok", name: "gleanit-api", version: c.env.APP_VERSION ?? DEFAULTS.APP_VERSION }),
  );

  // A release-only deployment does not register any account or device handlers.
  if (env.DEVICE_METADATA_ENABLED === "1") {
    app.post("/api/auth/events", authEvent);
    app.get("/api/me", requireAuth, me);
    app.get("/api/agents/:agent/roster", requireAuth, requireScope("gleanit.devices.read"), registryRoute);
    app.post("/api/agents/:agent/roster", requireAuth, requireScope("gleanit.devices.write"), registryRoute);
    app.post("/api/agents/:agent/lease", requireAuth, requireScope("gleanit.devices.write"), registryRoute);
    app.post("/api/agents/:agent/discovery", requireAuth, requireScope("gleanit.devices.write"), registryRoute);
    app.post("/api/agents/:agent/rendezvous", requireAuth, requireScope("gleanit.devices.write"), registryRoute);
    app.get("/api/devices", requireAuth, requireScope("gleanit.devices.read"), getDevices);
    app.post("/api/devices", requireAuth, requireScope("gleanit.devices.write"), createDevice);
    app.delete("/api/devices/:id", requireAuth, requireScope("gleanit.devices.write"), removeDevice);
    app.post("/api/devices/:id/revoke", requireAuth, requireScope("gleanit.devices.write"), revoke);
  }

  const release = (c: Context<AppEnv>) => releaseResponse(c.req.raw, c.env.RELEASES);
  app.all("/api/distribution/v1/writer/*", (c) => {
    const { RELEASES, RELEASE_PUBLISH_TOKEN, RELEASE_WITHDRAW_TOKEN, RELEASE_GC_TOKEN } = c.env;
    return releaseWriter(c.req.raw, { RELEASES, RELEASE_PUBLISH_TOKEN, RELEASE_WITHDRAW_TOKEN, RELEASE_GC_TOKEN });
  });
  app.all("/api/distribution/v1/*", release);
  app.all("/api/releases", release);
  app.all("/api/releases/latest", release);
  app.all("/dl/*", release);

  app.onError((err, c) => {
    if (err instanceof HTTPException) return err.getResponse();
    console.error(err);
    return c.json({ detail: err instanceof SyntaxError ? "invalid request body" : "internal error" }, err instanceof SyntaxError ? 400 : 500);
  });
  app.notFound((c) => c.json({ detail: "not found" }, 404));

  return app;
}
