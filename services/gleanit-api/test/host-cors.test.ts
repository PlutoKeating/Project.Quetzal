// Host 与 CORS 是两道独立边界：Host 决定请求能到哪个产品，CORS 决定哪些网页能读响应。
// 生产只接受 ALLOWED_HOSTS；localhost/127.0.0.1 仅在 APP_ENV 显式为 development 时放行。
import { readFileSync } from "node:fs";
import { fileURLToPath, URL } from "node:url";
import { describe, expect, it } from "vitest";
import { makeApp } from "../src/app";
import type { Env } from "../src/config";

const production = {
  APP_ENV: "production",
  ALLOWED_HOSTS: "gleanit.plutokeating.beer,quetzal.plutokeating.beer",
  CORS_ORIGINS: "https://gleanit.plutokeating.beer,https://quetzal.plutokeating.beer",
} as unknown as Env;

const development = {
  ...production,
  APP_ENV: "development",
  CORS_ORIGINS: "http://localhost:5173",
} as unknown as Env;

const call = (env: Env, url: string, init: RequestInit = {}) => makeApp(env).request(url, init, env);

describe("Host allowlist", () => {
  it("生产接受 gleanit 与过渡期的 quetzal", async () => {
    expect((await call(production, "https://gleanit.plutokeating.beer/health")).status).toBe(200);
    expect((await call(production, "https://quetzal.plutokeating.beer/health")).status).toBe(200);
  });

  it("生产拒绝 localhost / 127.0.0.1 与其他 Host", async () => {
    for (const url of [
      "http://localhost:8787/health",
      "http://127.0.0.1:8787/health",
      "https://evil.example/health",
      "https://gleanit.plutokeating.beer.evil.example/health",
      "https://staging.gleanit.plutokeating.beer/health",
    ]) {
      const res = await call(production, url);
      expect(res.status, url).toBe(403);
      expect(await res.json()).toEqual({ detail: "host not allowed" });
    }
  });

  it("显式 development 放行 localhost，但仍拒绝其他域名", async () => {
    expect((await call(development, "http://localhost:8787/health")).status).toBe(200);
    expect((await call(development, "http://127.0.0.1:8787/health")).status).toBe(200);
    expect((await call(development, "https://evil.example/health")).status).toBe(403);
  });

  it("APP_ENV 缺失或不是 development 时拒绝 loopback，不能靠默认值放行", async () => {
    const unset = { ALLOWED_HOSTS: production.ALLOWED_HOSTS } as unknown as Env;
    for (const env of [unset, { ...production, APP_ENV: "staging" } as Env, { ...production, APP_ENV: "" } as Env]) {
      expect((await call(env, "http://localhost:8787/health")).status).toBe(403);
      expect((await call(env, "http://127.0.0.1:8787/health")).status).toBe(403);
      // 显式白名单域名仍然可用。
      expect((await call(env, "https://gleanit.plutokeating.beer/health")).status).toBe(200);
    }
  });

  it("Host 头优先于 URL；host[:port] 精确解析，userinfo 与非法端口拒绝", async () => {
    expect(
      (await call(production, "https://gleanit.plutokeating.beer/health", { headers: { Host: "evil.example" } })).status,
    ).toBe(403);
    expect(
      (await call(production, "https://gleanit.plutokeating.beer/health", {
        headers: { Host: "gleanit.plutokeating.beer:443" },
      })).status,
    ).toBe(200);
    expect(
      (await call(production, "https://gleanit.plutokeating.beer/health", {
        headers: { Host: "evil:80@gleanit.plutokeating.beer" },
      })).status,
    ).toBe(403);
    expect(
      (await call(production, "https://gleanit.plutokeating.beer/health", {
        headers: { Host: "gleanit.plutokeating.beer:99999" },
      })).status,
    ).toBe(403);
  });

  it("Host 检查覆盖 /api/auth/events 与未挂载路径", async () => {
    expect((await call(production, "https://evil.example/nope")).status).toBe(403);
    expect(
      (await call(production, "https://evil.example/api/auth/events", { method: "POST", body: "event" })).status,
    ).toBe(403);
  });
});

describe("CORS", () => {
  const preflight = (env: Env, origin: string) =>
    call(env, "https://gleanit.plutokeating.beer/api/me", {
      method: "OPTIONS",
      headers: {
        Origin: origin,
        "Access-Control-Request-Method": "GET",
        "Access-Control-Request-Headers": "authorization",
      },
    });

  it("放行配置的来源", async () => {
    expect((await preflight(production, "https://gleanit.plutokeating.beer")).headers.get("access-control-allow-origin")).toBe(
      "https://gleanit.plutokeating.beer",
    );
    expect((await preflight(production, "https://quetzal.plutokeating.beer")).headers.get("access-control-allow-origin")).toBe(
      "https://quetzal.plutokeating.beer",
    );
  });

  it("其他网页来源拿不到 CORS 放行头（即使 Host 合法）", async () => {
    const res = await preflight(production, "https://evil.example");
    expect(res.headers.get("access-control-allow-origin")).toBeNull();
  });

  it("开发环境只放行本地 Web 来源", async () => {
    expect((await preflight(development, "http://localhost:5173")).headers.get("access-control-allow-origin")).toBe(
      "http://localhost:5173",
    );
    expect((await preflight(development, "https://evil.example")).headers.get("access-control-allow-origin")).toBeNull();
  });
});

describe("wrangler 配置", () => {
  it("wrangler.jsonc 与 ADR-019 的 GleanIt 边界一致", () => {
    const config = readFileSync(fileURLToPath(new URL("../wrangler.jsonc", import.meta.url)), "utf8");
    expect(config).toMatch(/"compatibility_date":\s*"2026-11-01"/);
    expect(config).toMatch(/"observability":\s*\{\s*"enabled":\s*true\s*\}/);
    expect(config).toMatch(/"APP_ENV":\s*"production"/);
    expect(config).toMatch(/"ALLOWED_HOSTS":\s*"gleanit\.plutokeating\.beer,quetzal\.plutokeating\.beer"/);
    expect(config).toMatch(/"CORS_ORIGINS":\s*"https:\/\/gleanit\.plutokeating\.beer,https:\/\/quetzal\.plutokeating\.beer"/);
    expect(config).toMatch(/"workers_dev":\s*false/);
    expect(config).toMatch(/"preview_urls":\s*false/);
    expect(config).toMatch(/"DEVICE_METADATA_ENABLED":\s*"0"/);
    expect(config).not.toMatch(/"(?:d1_databases|durable_objects|migrations)"\s*:/);
  });
});
