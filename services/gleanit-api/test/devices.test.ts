// 设备登记：只存 sub_hash、设备 ID、平台、公钥与显示名；按 sub 隔离；活跃设备上限 16；
// 请求体按字节流限长；任何未知字段（payload/content/body/…）一律 400，设备表没有正文列。
// 撤销保留公钥/显示名且不能靠重登记复活；墓碑存在时登记在数据库层被拒绝。
import { afterAll, beforeAll, beforeEach, describe, expect, it } from "vitest";
import { makeApp } from "../src/app";
import type { Env } from "../src/config";
import { subHash } from "../src/causally";
import { ensureAccount, registerDevice, type MetaDb } from "../src/db";
import { MAX_DEVICE_BODY_BYTES } from "../src/devices";
import { count, openEmptyD1, openMigratedD1, type SqliteD1 } from "./helpers/sqlite-d1";
import { startFakeIssuer, type FakeIssuer } from "./helpers/causally";
import { keyFor } from "./helpers/keys";

const ORIGIN = "https://gleanit.plutokeating.beer";
const CLIENT_IDS = ["gleanit-runtime", "gleanit-web"];

type CallInit = { method?: string; body?: unknown; rawBody?: string };

describe("设备登记与 /api/me", () => {
  let fake: FakeIssuer;
  let db: SqliteD1;
  let sqlite: ReturnType<typeof openMigratedD1>["sqlite"];

  const env = (): Env =>
    ({
      DB: db,
      DEVICE_METADATA_ENABLED: "1",
      CAUSALLY_ISSUER: fake.issuer,
      CAUSALLY_CLIENT_IDS: CLIENT_IDS.join(","),
      ALLOWED_HOSTS: "gleanit.plutokeating.beer,quetzal.plutokeating.beer",
      CORS_ORIGINS: "https://gleanit.plutokeating.beer,https://quetzal.plutokeating.beer",
      APP_ENV: "production",
    }) as unknown as Env;

  const callWith = async (
    environment: Env,
    token: string | null,
    path: string,
    init: CallInit = {},
  ): Promise<Response> =>
    makeApp(environment).request(
      `${ORIGIN}${path}`,
      {
        method: init.method ?? "GET",
        headers: {
          ...(token ? { Authorization: `Bearer ${token}` } : {}),
          ...(init.body === undefined && init.rawBody === undefined ? {} : { "Content-Type": "application/json" }),
        },
        ...(init.rawBody !== undefined
          ? { body: init.rawBody }
          : init.body === undefined
            ? {}
            : { body: JSON.stringify(init.body) }),
      },
      environment,
    );

  const call = (token: string | null, path: string, init: CallInit = {}) => callWith(env(), token, path, init);
  const register = (token: string, body: Record<string, unknown>) => call(token, "/api/devices", { method: "POST", body });

  const device = (id: string, over: Record<string, unknown> = {}) => ({
    device_id: id,
    platform: "linux",
    public_key: keyFor(id),
    display_name: `Device ${id}`,
    ...over,
  });

  const rowsMatching = (id: string) =>
    sqlite.prepare("SELECT device_id, public_key, display_name, revoked_at FROM devices WHERE device_id = ?").all(id) as {
      device_id: string;
      public_key: string;
      display_name: string | null;
      revoked_at: number | null;
    }[];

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
      public_key: keyFor("dev-1"),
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

  it("撤销后的设备保留公钥/显示名，重登记不能复活", async () => {
    const token = await fake.signAccess("user-revoked");
    expect((await register(token, device("dev-r"))).status).toBe(200);
    expect((await call(token, "/api/devices/dev-r/revoke", { method: "POST" })).status).toBe(200);

    // 同一把钥匙重登记：即使 device_id 不变，也从撤销账本拒绝。
    const again = await register(token, device("dev-r", { platform: "windows" }));
    expect(again.status).toBe(409);
    expect(await again.json()).toEqual({ detail: "device_key_revoked" });

    const rows = rowsMatching("dev-r");
    expect(rows).toHaveLength(1);
    expect(rows[0]).toMatchObject({
      public_key: keyFor("dev-r"),
      display_name: "Device dev-r",
    });
    expect(rows[0]?.revoked_at).toEqual(expect.any(Number));
    expect((await call(token, "/api/devices")).status).toBe(200);
    expect(count(sqlite, "revoked_device_keys")).toBe(1);
    const ledger = sqlite
      .prepare("SELECT key_fingerprint FROM revoked_device_keys")
      .get() as { key_fingerprint: string };
    expect(ledger.key_fingerprint).toBe(keyFor("dev-r"));
  });

  it("同 ID 普通更新不能换钥；同钥只能更新描述", async () => {
    const token = await fake.signAccess("user-key-lock");
    expect((await register(token, device("dev-lock"))).status).toBe(200);

    const swapped = await register(token, device("dev-lock", { public_key: keyFor("dev-lock-2") }));
    expect(swapped.status).toBe(409);
    expect(await swapped.json()).toEqual({ detail: "device_key_mismatch" });
    const unchanged = rowsMatching("dev-lock");
    expect(unchanged[0]?.public_key).toBe(keyFor("dev-lock"));
    expect(unchanged[0]?.display_name).toBe("Device dev-lock");

    const described = await register(
      token,
      device("dev-lock", { platform: "macos", display_name: "Renamed", public_key: keyFor("dev-lock") }),
    );
    expect(described.status).toBe(200);
    expect(await described.json()).toMatchObject({
      device_id: "dev-lock",
      platform: "macos",
      display_name: "Renamed",
      public_key: keyFor("dev-lock"),
    });
  });

  it("撤销账本独立于可删除登记行：删掉设备行后改 ID 仍不能用同一把钥匙", async () => {
    const token = await fake.signAccess("user-ledger");
    expect((await register(token, device("dev-ledger"))).status).toBe(200);
    expect((await call(token, "/api/devices/dev-ledger/revoke", { method: "POST" })).status).toBe(200);
    expect((await call(token, "/api/devices/dev-ledger", { method: "DELETE" })).status).toBe(204);
    expect(count(sqlite, "devices")).toBe(0);
    expect(count(sqlite, "revoked_device_keys")).toBe(1);

    const newId = await register(token, {
      device_id: "dev-ledger-relabeled",
      platform: "linux",
      public_key: keyFor("dev-ledger"),
      display_name: "Relabeled",
    });
    expect(newId.status).toBe(409);
    expect(await newId.json()).toEqual({ detail: "device_key_revoked" });
    expect(count(sqlite, "devices")).toBe(0);
  });

  it("公钥规范化：大小写等价；非 64 位 hex 一律 400", async () => {
    const token = await fake.signAccess("user-normalize");
    const upper = keyFor("dev-upper").toUpperCase();
    const first = await register(token, device("dev-upper", { public_key: upper }));
    expect(first.status).toBe(200);
    expect(await first.json()).toMatchObject({ public_key: keyFor("dev-upper") });
    expect((await call(token, "/api/devices/dev-upper/revoke", { method: "POST" })).status).toBe(200);

    // 撤销后改 ID、换大小写都不能重登同一把钥匙。
    const relabeled = await register(token, {
      device_id: "dev-upper-2",
      platform: "linux",
      public_key: upper,
      display_name: "Upper 2",
    });
    expect(relabeled.status).toBe(409);
    expect(await relabeled.json()).toEqual({ detail: "device_key_revoked" });

    for (const publicKey of [`ed25519:${keyFor("x")}`, keyFor("x").slice(2), `${keyFor("x")}00`, "z".repeat(64)]) {
      const res = await register(token, { ...device("dev-invalid"), public_key: publicKey });
      expect(res.status, publicKey).toBe(400);
    }
  });

  it("同一把活跃公钥不能挂到另一个 device_id", async () => {
    const token = await fake.signAccess("user-duplicate-key");
    expect((await register(token, device("dev-primary"))).status).toBe(200);
    const duplicate = await register(token, {
      device_id: "dev-secondary",
      platform: "linux",
      public_key: keyFor("dev-primary"),
      display_name: "Secondary",
    });
    expect(duplicate.status).toBe(409);
    expect(await duplicate.json()).toEqual({ detail: "device_key_in_use" });
    expect(count(sqlite, "devices")).toBe(1);
  });

  it("墓碑存在时 registerDevice 直接拒绝，不重建设备元数据（并发登记护栏）", async () => {
    const hash = await subHash("user-tomb");
    sqlite.prepare("INSERT INTO deleted_subs (sub_hash, deleted_at) VALUES (?, 1)").run(hash);

    const result = await registerDevice(db as unknown as MetaDb, "user-tomb", {
      deviceId: "dev-tomb",
      platform: "linux",
      publicKey: keyFor("tomb"),
      displayName: "Tombstoned",
    });
    expect(result).toEqual({ status: "deleted" });
    expect(count(sqlite, "devices")).toBe(0);
  });

  it("墓碑存在时 ensureAccount 不返回账号（并发删除后不复活）", async () => {
    const hash = await subHash("user-race");
    sqlite.prepare("INSERT INTO accounts (sub_hash, status, created_at) VALUES (?, 'active', 1)").run(hash);
    sqlite.prepare("INSERT INTO deleted_subs (sub_hash, deleted_at) VALUES (?, 1)").run(hash);
    expect(await ensureAccount(db as unknown as MetaDb, "user-race")).toBeNull();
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

  it("请求体超过 MAX_DEVICE_BODY_BYTES：413，零落盘", async () => {
    const token = await fake.signAccess("user-big");
    const rawBody = JSON.stringify({ ...device("dev-big"), padding: "x".repeat(MAX_DEVICE_BODY_BYTES + 1) });
    const res = await call(token, "/api/devices", { method: "POST", rawBody });
    expect(res.status).toBe(413);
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

  it("访问令牌 aud：有效放行，错误 aud/client_id 401", async () => {
    const valid = await fake.signAccess("user-aud", undefined, undefined, "gleanit-web");
    expect((await call(valid, "/api/devices")).status).toBe(200);

    const wrongAud = await fake.signAccess("user-aud", undefined, undefined, "gleanit-other");
    expect((await call(wrongAud, "/api/devices")).status).toBe(401);

    const wrongClient = await fake.signAccess("user-aud", undefined, "evil-client", "gleanit-web");
    expect((await call(wrongClient, "/api/devices")).status).toBe(401);
  });

  it("缺表：设备 API 503，不假成功", async () => {
    const empty = openEmptyD1();
    const token = await fake.signAccess("user-noschema");
    const res = await callWith({ ...env(), DB: empty.d1 } as unknown as Env, token, "/api/devices");
    expect(res.status).toBe(503);
    expect(await res.json()).toEqual({ detail: "deletion state unavailable" });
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

    // 重复访问幂等：不因唯一键冲突 500，也不新增账号行。
    const again = await call(token, "/api/me");
    expect(again.status).toBe(200);
    expect(await again.json()).toEqual(body);
    expect(count(sqlite, "accounts")).toBe(1);
  });
});
