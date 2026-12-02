// CausallyID 账号删除：secevent+jwt（account-purged、ES256、aud/typ 都校验）。
// 通过后同一个 D1 事务清掉该 sub 的全部设备元数据、写最小墓碑、把回执推进到 complete；
// 提交成功才可能 202。校验失败 400 零写入；缺表/写入失败 503，绝不假成功。
import { readFileSync } from "node:fs";
import { fileURLToPath, URL } from "node:url";
import { afterAll, beforeAll, beforeEach, describe, expect, it } from "vitest";
import { makeApp } from "../src/app";
import type { Env } from "../src/config";
import {
  count,
  FailingBatchD1,
  openEmptyD1,
  openMigratedD1,
  type SqliteD1,
} from "./helpers/sqlite-d1";
import { startFakeIssuer, type FakeIssuer } from "./helpers/causally";
import { keyFor } from "./helpers/keys";

const ORIGIN = "https://gleanit.plutokeating.beer";
const CLIENT_IDS = ["gleanit-runtime", "gleanit-web"];
const sha256 = async (value: string): Promise<string> => {
  const digest = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(value));
  return [...new Uint8Array(digest)].map((b) => b.toString(16).padStart(2, "0")).join("");
};

describe("POST /api/auth/events", () => {
  let fake: FakeIssuer;
  let db: SqliteD1;
  let sqlite: ReturnType<typeof openMigratedD1>["sqlite"];

  const envFor = (database: unknown = db): Env =>
    ({
      DB: database,
      DEVICE_METADATA_ENABLED: "1",
      DEVICE_REGISTRY: { idFromName: (name: string) => name, get: () => ({fetch: () => new Response(null,{status:204})}) },
      CAUSALLY_ISSUER: fake.issuer,
      CAUSALLY_CLIENT_IDS: CLIENT_IDS.join(","),
      ALLOWED_HOSTS: "gleanit.plutokeating.beer,quetzal.plutokeating.beer",
      CORS_ORIGINS: "https://gleanit.plutokeating.beer,https://quetzal.plutokeating.beer",
      APP_ENV: "production",
    }) as unknown as Env;

  const post = (env: Env, body: string) =>
    makeApp(env).request(
      `${ORIGIN}/api/auth/events`,
      {
        method: "POST",
        headers: { "Content-Type": "application/secevent+jwt" },
        body,
      },
      env,
    );

  const seedAccount = (hash: string, status = "active") => {
    sqlite
      .prepare("INSERT INTO accounts (sub_hash, status, created_at) VALUES (?, ?, 1)")
      .run(hash, status);
  };

  const seedDevice = (hash: string, id: string, revokedAt: number | null = null) => {
    sqlite
      .prepare(
        `INSERT INTO devices (sub_hash, device_id, platform, public_key, display_name, created_at, last_seen, revoked_at)
         VALUES (?, ?, 'linux', ?, ?, 1, 1, ?)`,
      )
      .run(hash, id, keyFor(id), `Device ${id}`, revokedAt);
  };

  const seedRevokedKey = (hash: string, id: string, revokedAt = 1) => {
    sqlite
      .prepare("INSERT INTO revoked_device_keys (sub_hash, key_fingerprint, revoked_at) VALUES (?, ?, ?)")
      .run(hash, keyFor(id), revokedAt);
  };

  const devicesFor = (hash: string): number =>
    Number(
      (sqlite.prepare("SELECT count(*) AS n FROM devices WHERE sub_hash = ?").get(hash) as { n: number }).n,
    );

  beforeAll(async () => {
    fake = await startFakeIssuer();
  });
  afterAll(() => fake.close());

  beforeEach(() => {
    ({ sqlite, d1: db } = openMigratedD1());
  });

  it("typ 不是 secevent+jwt：400，零写入且设备不动", async () => {
    const hash = await sha256("user-typ");
    seedDevice(hash, "dev-typ");
    const res = await post(envFor(), await fake.signEvent({ typ: "JWT", sub: "user-typ" }));
    expect(res.status).toBe(400);
    expect(count(sqlite, "deleted_subs")).toBe(0);
    expect(count(sqlite, "deletion_receipts")).toBe(0);
    expect(devicesFor(hash)).toBe(1);
  });

  it("受众不是登记过的客户端：400，零写入", async () => {
    const res = await post(envFor(), await fake.signEvent({ aud: "gleanit-other" }));
    expect(res.status).toBe(400);
    expect(count(sqlite, "deleted_subs")).toBe(0);
    expect(count(sqlite, "deletion_receipts")).toBe(0);
  });

  it("旧 PlutoKeating issuer：400，零写入", async () => {
    const res = await post(envFor(), await fake.signEvent({ iss: "https://id.plutokeating.beer" }));
    expect(res.status).toBe(400);
    expect(count(sqlite, "deleted_subs")).toBe(0);
  });

  it("签名不是登记的 ES256 公钥：400，零写入", async () => {
    const res = await post(envFor(), await fake.signEvent({ key: fake.otherEventKey }));
    expect(res.status).toBe(400);
    expect(count(sqlite, "deleted_subs")).toBe(0);
  });

  it("普通访问令牌不能当删除事件：400，零写入", async () => {
    const res = await post(envFor(), await fake.signAccess("user-1"));
    expect(res.status).toBe(400);
    expect(count(sqlite, "deleted_subs")).toBe(0);
  });

  it("有效事件：202 前同事务清设备、写墓碑、回执 complete；其他账号不动", async () => {
    const victim = await sha256("user-1");
    const other = await sha256("user-2");
    seedAccount(victim);
    seedAccount(other);
    seedDevice(victim, "dev-a");
    seedDevice(victim, "dev-b", 5);
    seedDevice(other, "dev-c");
    seedRevokedKey(victim, "dev-b", 5);

    const res = await post(
      envFor(),
      await fake.signEvent({ sub: "user-1", jti: "event-user-1", aud: "gleanit-web" }),
    );
    expect(res.status).toBe(202);
    expect(await res.json()).toEqual({ state: "complete" });

    // 设备公钥/显示名随设备行一起清掉；撤销指纹也清掉；墓碑只存 sha256。
    expect(devicesFor(victim)).toBe(0);
    expect(devicesFor(other)).toBe(1);
    expect(
      Number(
        (sqlite.prepare("SELECT count(*) AS n FROM revoked_device_keys WHERE sub_hash = ?").get(victim) as { n: number }).n,
      ),
    ).toBe(0);
    const tombstone = sqlite.prepare("SELECT sub_hash, deleted_at FROM deleted_subs").get() as {
      sub_hash: string;
      deleted_at: number;
    };
    expect(tombstone.sub_hash).toBe(victim);
    expect(tombstone.sub_hash).not.toBe("user-1");
    expect(tombstone.deleted_at).toEqual(expect.any(Number));

    const receipt = sqlite
      .prepare("SELECT sub_hash, kind, state, version FROM deletion_receipts")
      .get() as { sub_hash: string; kind: string; state: string; version: number };
    expect(receipt).toMatchObject({ sub_hash: victim, kind: "account_purged", state: "complete", version: 1 });

    const statuses = sqlite
      .prepare("SELECT sub_hash, status FROM accounts ORDER BY sub_hash")
      .all() as { sub_hash: string; status: string }[];
    expect(statuses).toEqual(
      expect.arrayContaining([
        { sub_hash: victim, status: "deleted" },
        { sub_hash: other, status: "active" },
      ]),
    );
  });

  it("同一事件重放：202，不刷新首次时间；重放会再次清掉墓碑后新增的设备元数据", async () => {
    const hash = await sha256("user-2");
    seedDevice(hash, "dev-before");
    const event = await fake.signEvent({ sub: "user-2", jti: "event-replay" });
    expect((await post(envFor(), event)).status).toBe(202);
    const firstTombstone = sqlite.prepare("SELECT deleted_at FROM deleted_subs").get() as { deleted_at: number };
    const firstReceipt = sqlite.prepare("SELECT deleted_at, state FROM deletion_receipts").get() as {
      deleted_at: number;
      state: string;
    };

    // 模拟并发登记在第一次删除后写入；重放必须在同一事务里再清一次。
    seedDevice(hash, "dev-raced");
    expect(devicesFor(hash)).toBe(1);

    expect((await post(envFor(), event)).status).toBe(202);
    expect((await post(envFor(), event)).status).toBe(202);
    expect(count(sqlite, "deleted_subs")).toBe(1);
    expect(count(sqlite, "deletion_receipts")).toBe(1);
    expect(devicesFor(hash)).toBe(0);
    const laterTombstone = sqlite.prepare("SELECT deleted_at FROM deleted_subs").get() as { deleted_at: number };
    const laterReceipt = sqlite.prepare("SELECT deleted_at, state FROM deletion_receipts").get() as {
      deleted_at: number;
      state: string;
    };
    expect(laterTombstone.deleted_at).toBe(firstTombstone.deleted_at);
    expect(laterReceipt.deleted_at).toBe(firstReceipt.deleted_at);
    expect(laterReceipt.state).toBe("complete");
  });

  it("缺 DB：503 deletion_not_ready，绝不 202", async () => {
    const res = await post(envFor(null), await fake.signEvent({ sub: "user-3" }));
    expect(res.status).toBe(503);
    expect(await res.json()).toEqual({ detail: "deletion_not_ready" });
  });

  it('DO unavailable: D1 already fenced, pending receipt; retry completes', async () => {
    const event = await fake.signEvent({sub:'registry-retry'});
    expect((await post({...envFor(), DEVICE_REGISTRY:undefined},event)).status).toBe(503);
    expect(count(sqlite,'deleted_subs')).toBe(1);
    expect(sqlite.prepare('SELECT state FROM deletion_receipts').get()?.state).toBe('pending');
    expect((await post(envFor(),event)).status).toBe(202);
    expect(sqlite.prepare('SELECT state FROM deletion_receipts').get()?.state).toBe('complete');
  });

  it("缺表：503，不假成功", async () => {
    const empty = openEmptyD1();
    const res = await post(envFor(empty.d1), await fake.signEvent({ sub: "user-no-schema" }));
    expect(res.status).toBe(503);
    expect(await res.json()).toEqual({ detail: "deletion_not_ready" });
  });

  it("D1 批量写入失败：503，墓碑/回执/设备都保持原样", async () => {
    const hash = await sha256("user-4");
    seedDevice(hash, "dev-keep");
    const failing = new FailingBatchD1(sqlite);
    failing.failNext = true;
    const res = await post(envFor(failing), await fake.signEvent({ sub: "user-4" }));
    expect(res.status).toBe(503);
    expect(await res.json()).toEqual({ detail: "deletion_not_ready" });
    expect(count(sqlite, "deleted_subs")).toBe(0);
    expect(count(sqlite, "deletion_receipts")).toBe(0);
    expect(devicesFor(hash)).toBe(1);
  });

  it("事件体超过 64 KiB：413，解析前拒绝", async () => {
    const res = await post(envFor(), "x".repeat(64 * 1024 + 1));
    expect(res.status).toBe(413);
    expect(count(sqlite, "deleted_subs")).toBe(0);
  });

  it("删除后的 sub：/api/me 与设备 API 都 410", async () => {
    expect((await post(envFor(), await fake.signEvent({ sub: "user-5" }))).status).toBe(202);
    const token = await fake.signAccess("user-5");
    for (const [path, init] of [
      ["/api/me", {}],
      ["/api/devices", {}],
      ["/api/devices", { method: "POST", body: JSON.stringify({ device_id: "dev-5", platform: "linux", public_key: "pk" }) }],
    ] as [string, RequestInit][]) {
      const res = await makeApp(envFor()).request(
        `${ORIGIN}${path}`,
        {
          ...init,
          headers: {
            Authorization: `Bearer ${token}`,
            ...(init.body ? { "Content-Type": "application/json" } : {}),
          },
        },
        envFor(),
      );
      expect(res.status, path).toBe(410);
      expect(await res.json()).toEqual({ detail: "account deleted" });
    }
  });

  it("设备阶段配置包含 D1 与 DO，并关闭 workers.dev 与 preview_urls", () => {
    const config = readFileSync(fileURLToPath(new URL("../wrangler.devices.example.jsonc", import.meta.url)), "utf8");
    expect(config).toMatch(/"DEVICE_METADATA_ENABLED":\s*"1"/);
    expect(config).toMatch(/"new_sqlite_classes":\s*\["DeviceRegistry"\]/);
    expect(config).toMatch(/"name":\s*"gleanit-api"/);
    expect(config).toMatch(/"main":\s*"src\/index\.ts"/);
    expect(config).toMatch(/"nodejs_compat"/);
    expect(config).toMatch(/"binding":\s*"DB"/);
    expect(config).toMatch(/"database_name":\s*"gleanit"/);
    expect(config).toMatch(/"database_id":\s*"681b6ae5-7874-4091-a39b-141efc817202"/);
    expect(config).toMatch(/"CAUSALLY_ISSUER":\s*"https:\/\/id\.causally\.xyz"/);
    expect(config).toMatch(/"CAUSALLY_CLIENT_IDS":\s*"gleanit-runtime,gleanit-web"/);
    expect(config).toMatch(/gleanit\.plutokeating\.beer,quetzal\.plutokeating\.beer/);
    expect(config).toMatch(/"workers_dev":\s*false/);
    expect(config).toMatch(/"preview_urls":\s*false/);
  });
});
