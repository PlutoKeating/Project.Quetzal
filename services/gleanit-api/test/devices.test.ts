// 设备登记：只存 sub_hash、设备 ID、平台、公钥与显示名；按 sub 隔离；活跃设备上限 16；
// 任何未知字段（payload/content/body/…）一律 400，设备表没有正文列。
import { afterAll, beforeAll, beforeEach, describe, expect, it } from "vitest";
import { makeApp } from "../src/app";
import type { Env } from "../src/config";
import { count, openMigratedD1, type SqliteD1 } from "./helpers/sqlite-d1";
import { startFakeIssuer, type FakeIssuer } from "./helpers/causally";

const ORIGIN = "https://gleanit.plutokeating.beer";
const CLIENT_IDS = ["gleanit-runtime", "gleanit-web"];

describe("设备登记与 /api/me", () => {
  let fake: FakeIssuer;
  let db: SqliteD1;
  let sqlite: ReturnType<typeof openMigratedD1>["sqlite"];

  const env = (): Env =>
    ({
      DB: db,
      CAUSALLY_ISSUER: fake.issuer,
      CAUSALLY_CLIENT_IDS: CLIENT_IDS.join(","),
      ALLOWED_HOSTS: "gleanit.plutokeating.beer,quetzal.plutokeating.beer",
      CORS_ORIGINS: "https://gleanit.plutokeating.beer,https://quetzal.plutokeating.beer",
      APP_ENV: "production",
    }) as unknown as Env;

  const call = async (
    token: string | null,
    path: string,
    init: { method?: string; body?: unknown } = {},
  ): Promise<Response> =>
    makeApp(env()).request(
      `${ORIGIN}${path}`,
      {
        method: init.method ?? "GET",
        headers: {
          ...(token ? { Authorization: `Bearer ${token}` } : {}),
          ...(init.body === undefined ? {} : { "Content-Type": "application/json" }),
        },
        ...(init.body === undefined ? {} : { body: JSON.stringify(init.body) }),
      },
      env(),
    );

  const register = (token: string, body: Record<string, unknown>) => call(token, "/api/devices", { method: "POST", body });

  const device = (id: string, over: Record<string, unknown> = {}) => ({
    device_id: id,
    platform: "linux",
    public_key: `ed25519:${id}`,
    display_name: `Device ${id}`,
    ...over,
  });

  beforeAll(async () => {
    fake = await startFakeIssuer();
  });
  afterAll(() => fake.close());

  beforeEach(() => {
    ({ sqlite, d1: db } = openMigratedD1());
  });

  it("登记幂等：同一设备重复提交只更新元数据，不新增行", async () => {
    const token = await fake.signAccess("user-a");
    const first = await register(token, device("dev-1"));
    expect(first.status).toBe(200);
    expect(await first.json()).toMatchObject({
      device_id: "dev-1",
      platform: "linux",
      public_key: "ed25519:dev-1",
      display_name: "Device dev-1",
      revoked_at: null,
    });

    const second = await register(token, device("dev-1", { platform: "macos", display_name: "Renamed" }));
    expect(second.status).toBe(200);
    expect(await second.json()).toMatchObject({ device_id: "dev-1", platform: "macos", display_name: "Renamed" });
    expect(count(sqlite, "devices")).toBe(1);
  });

  it("按 sub 隔离：看不到、删不掉、撤销不了别人的设备", async () => {
    const a = await fake.signAccess("user-a");
    const b = await fake.signAccess("user-b");
    expect((await register(a, device("dev-a"))).status).toBe(200);

    const listB = await call(b, "/api/devices");
    expect(listB.status).toBe(200);
    expect(await listB.json()).toEqual({ devices: [] });

    expect((await call(b, "/api/devices/dev-a", { method: "DELETE" })).status).toBe(404);
    expect((await call(b, "/api/devices/dev-a/revoke", { method: "POST" })).status).toBe(404);

    const listA = await call(a, "/api/devices");
    expect((await listA.json()) as { devices: unknown[] }).toMatchObject({ devices: [{ device_id: "dev-a" }] });
    expect(count(sqlite, "devices")).toBe(1);
  });

  it("活跃设备上限 16：第 17 个 409；满额时重登记已有设备仍放行", async () => {
    const token = await fake.signAccess("user-cap");
    for (let i = 0; i < 16; i++) {
      expect((await register(token, device(`dev-${i}`))).status).toBe(200);
    }
    const overflow = await register(token, device("dev-16"));
    expect(overflow.status).toBe(409);
    expect(await overflow.json()).toEqual({ detail: "device_limit_reached" });
    expect(count(sqlite, "devices")).toBe(16);

    // 满额时更新已有设备不算新增。
    expect((await register(token, device("dev-0", { platform: "windows" }))).status).toBe(200);
    expect(count(sqlite, "devices")).toBe(16);
  });

  it("撤销后空出名额；撤销是幂等的，GET 只列活跃设备", async () => {
    const token = await fake.signAccess("user-revoke");
    for (let i = 0; i < 16; i++) expect((await register(token, device(`dev-${i}`))).status).toBe(200);
    expect((await call(token, "/api/devices/dev-0/revoke", { method: "POST" })).status).toBe(200);
    expect((await call(token, "/api/devices/dev-0/revoke", { method: "POST" })).status).toBe(200);

    const list = await call(token, "/api/devices");
    const body = (await list.json()) as { devices: { device_id: string }[] };
    expect(body.devices).toHaveLength(15);
    expect(body.devices.some((d) => d.device_id === "dev-0")).toBe(false);

    expect((await register(token, device("dev-16"))).status).toBe(200);
    expect(count(sqlite, "devices")).toBe(17); // 16 活跃 + 1 已撤销
  });

  it("DELETE 删除本账号设备；已删除再删 404", async () => {
    const token = await fake.signAccess("user-delete");
    expect((await register(token, device("dev-x"))).status).toBe(200);
    expect((await call(token, "/api/devices/dev-x", { method: "DELETE" })).status).toBe(204);
    expect((await call(token, "/api/devices/dev-x", { method: "DELETE" })).status).toBe(404);
    expect(count(sqlite, "devices")).toBe(0);
  });

  it("带 payload/content/body 等未知字段：400，零落盘", async () => {
    const token = await fake.signAccess("user-payload");
    for (const extra of [
      { payload: "secret" },
      { content: "memory" },
      { body: "chat" },
      { message: "text" },
      { title: "note" },
    ]) {
      const res = await register(token, { ...device("dev-p"), ...extra });
      expect(res.status, JSON.stringify(extra)).toBe(400);
    }
    expect(count(sqlite, "devices")).toBe(0);
  });

  it("scope：无令牌 401；读 scope 不能写，写 scope 不能读（403）", async () => {
    const readOnly = await fake.signAccess("user-scope", ["gleanit.devices.read"]);
    const writeOnly = await fake.signAccess("user-scope", ["gleanit.devices.write"]);

    expect((await call(null, "/api/devices")).status).toBe(401);
    expect((await call("not-a-jwt", "/api/devices")).status).toBe(401);
    expect((await register(writeOnly, device("dev-1"))).status).toBe(200);
    expect((await call(readOnly, "/api/devices")).status).toBe(200);
    expect((await register(readOnly, device("dev-2"))).status).toBe(403);
    expect((await call(writeOnly, "/api/devices")).status).toBe(403);
    expect((await call(readOnly, "/api/devices/dev-1", { method: "DELETE" })).status).toBe(403);
  });

  it("/api/me 返回 sha256(sub) 派生 ID 与状态，不返回原始 sub", async () => {
    const token = await fake.signAccess("user-me");
    const res = await call(token, "/api/me");
    expect(res.status).toBe(200);
    const body = (await res.json()) as { account_id: string; status: string };
    const expected = await (async () => {
      const digest = await crypto.subtle.digest("SHA-256", new TextEncoder().encode("user-me"));
      return [...new Uint8Array(digest)].map((b) => b.toString(16).padStart(2, "0")).join("");
    })();
    expect(body).toEqual({ account_id: expected, status: "active" });
    expect(JSON.stringify(body)).not.toContain("user-me");
  });
});
