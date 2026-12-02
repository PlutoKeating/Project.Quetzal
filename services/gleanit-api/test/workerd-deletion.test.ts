// 真实本地 workerd + D1：用 Miniflare 起 Worker，D1 执行真实迁移，
// 验证删除事件在一次事务里清设备元数据、写墓碑、完成回执，且其他账号未动。
// 这不是 node:sqlite 门面：D1 的 batch/first/run 都由 workerd 的 D1 实现执行。
import { readFileSync, readdirSync } from "node:fs";
import { fileURLToPath, URL } from "node:url";
import { build } from "esbuild";
import { Miniflare, convertV4MiniflareOptions } from "miniflare";
import { afterAll, beforeAll, describe, expect, it } from "vitest";
import { subHash } from "../src/causally";
import { deleteDevice, registerDevice, revokeDevice, type MetaDb } from "../src/db";
import { startFakeIssuer, type FakeIssuer } from "./helpers/causally";
import { keyFor } from "./helpers/keys";

const ORIGIN = "https://gleanit.plutokeating.beer";

describe("workerd + D1 账号删除", () => {
  let mf: Miniflare;
  let fake: FakeIssuer;
  let db: D1Database;

  const countDevices = async (hash: string): Promise<number> => {
    const row = await db
      .prepare("SELECT count(*) AS n FROM devices WHERE sub_hash = ?")
      .bind(hash)
      .first<{ n: number }>();
    return Number(row?.n ?? 0);
  };

  const seedDevice = async (hash: string, id: string, revokedAt: number | null = null): Promise<void> => {
    await db
      .prepare(
        `INSERT INTO devices (sub_hash, device_id, platform, public_key, display_name, created_at, last_seen, revoked_at)
         VALUES (?, ?, 'linux', ?, ?, 1, 1, ?)`,
      )
      .bind(hash, id, keyFor(id), `Device ${id}`, revokedAt)
      .run();
  };

  const revokedKeysFor = async (hash: string): Promise<string[]> => {
    const rows = await db
      .prepare("SELECT key_fingerprint FROM revoked_device_keys WHERE sub_hash = ? ORDER BY key_fingerprint")
      .bind(hash)
      .all<{ key_fingerprint: string }>();
    return rows.results.map((row) => row.key_fingerprint);
  };

  beforeAll(async () => {
    fake = await startFakeIssuer();
    const bundle = await build({
      entryPoints: [fileURLToPath(new URL("../src/index.ts", import.meta.url))],
      bundle: true,
      format: "esm",
      platform: "neutral",
      target: "es2023",
      conditions: ["workerd", "worker", "browser"],
      mainFields: ["module", "main"],
      write: false,
    });
    const script = bundle.outputFiles?.[0]?.text;
    if (!script) throw new Error("esbuild produced no Worker bundle");

    mf = new Miniflare(
      convertV4MiniflareOptions({
        modules: true,
        script,
        compatibilityDate: "2026-11-01",
        compatibilityFlags: ["nodejs_compat"],
        d1Databases: { DB: "gleanit-workerd-test" },
        // Miniflare 的 dispatchFetch 以 loopback Host 进入 Worker；这里只验证 workerd+D1，
        // Host allowlist 由 host-cors.test.ts 覆盖，所以显式用 development。
        bindings: {
          APP_ENV: "development",
          ALLOWED_HOSTS: "gleanit.plutokeating.beer,quetzal.plutokeating.beer",
          CORS_ORIGINS: "https://gleanit.plutokeating.beer,https://quetzal.plutokeating.beer",
          CAUSALLY_ISSUER: fake.issuer,
          CAUSALLY_CLIENT_IDS: "gleanit-runtime,gleanit-web",
        },
        // 发现文档/JWKS 由本地假 issuer 提供；workerd 的出站请求交给 Node fetch。
        outboundService: async (request) => {
          const headers = Object.fromEntries(request.headers.entries());
          return fetch(request.url, { method: request.method, headers });
        },
      }),
    );
    db = await mf.getD1Database("DB");
    // D1 的 exec 不把纯注释块当空语句；逐条执行去掉注释后的 additive 迁移。
    const migrations = readdirSync(fileURLToPath(new URL("../migrations/", import.meta.url)))
      .filter((name) => name.endsWith(".sql"))
      .sort();
    for (const name of migrations) {
      const sql = readFileSync(fileURLToPath(new URL(`../migrations/${name}`, import.meta.url)), "utf8")
        .replace(/--.*$/gm, "")
        .split(";")
        .map((statement) => statement.trim())
        .filter(Boolean);
      for (const statement of sql) await db.prepare(statement).run();
    }
  }, 60_000);

  afterAll(async () => {
    await mf?.dispose();
    await fake?.close();
  });

  it("删除只清受影响 sub 的设备；墓碑/回执完成；重复事件不刷新时间；其他账号保留", async () => {
    const victim = await subHash("user-victim");
    const other = await subHash("user-other");
    await seedDevice(victim, "dev-v1");
    await seedDevice(victim, "dev-v2", 5);
    await seedDevice(other, "dev-o1");
    await db
      .prepare("INSERT INTO revoked_device_keys (sub_hash, key_fingerprint, revoked_at) VALUES (?, ?, 5)")
      .bind(victim, keyFor("dev-v2"))
      .run();

    const event = await fake.signEvent({ sub: "user-victim", jti: "workerd-event-1" });
    const res = await mf.dispatchFetch(`${ORIGIN}/api/auth/events`, {
      method: "POST",
      headers: { "Content-Type": "application/secevent+jwt", Host: "gleanit.plutokeating.beer" },
      body: event,
    });
    expect(res.status).toBe(202);
    expect(await res.json()).toEqual({ state: "complete" });

    expect(await countDevices(victim)).toBe(0);
    expect(await countDevices(other)).toBe(1);
    expect(await revokedKeysFor(victim)).toEqual([]);
    const tombstone = await db
      .prepare("SELECT sub_hash, deleted_at FROM deleted_subs WHERE sub_hash = ?")
      .bind(victim)
      .first<{ sub_hash: string; deleted_at: number }>();
    expect(tombstone?.sub_hash).toBe(victim);
    const receipt = await db
      .prepare("SELECT state, deleted_at FROM deletion_receipts WHERE sub_hash = ?")
      .bind(victim)
      .first<{ state: string; deleted_at: number }>();
    expect(receipt?.state).toBe("complete");

    // 模拟并发登记在第一次删除后写入；重放必须在同一事务里再清一次，且不刷新首次时间。
    await seedDevice(victim, "dev-raced");
    const replay = await mf.dispatchFetch(`${ORIGIN}/api/auth/events`, {
      method: "POST",
      headers: { "Content-Type": "application/secevent+jwt", Host: "gleanit.plutokeating.beer" },
      body: event,
    });
    expect(replay.status).toBe(202);
    expect(await countDevices(victim)).toBe(0);
    const later = await db
      .prepare("SELECT deleted_at FROM deletion_receipts WHERE sub_hash = ?")
      .bind(victim)
      .first<{ deleted_at: number }>();
    expect(later?.deleted_at).toBe(receipt?.deleted_at);

    // 数据库层护栏：墓碑存在后直接 registerDevice 不能重建元数据。
    const blocked = await registerDevice(db as unknown as MetaDb, "user-victim", {
      deviceId: "dev-after-tombstone",
      platform: "linux",
      publicKey: keyFor("after"),
      displayName: "After",
    });
    expect(blocked).toEqual({ status: "deleted" });
    expect(await countDevices(victim)).toBe(0);

    // 其他账号仍可正常登记。
    const allowed = await registerDevice(db as unknown as MetaDb, "user-other", {
      deviceId: "dev-o2",
      platform: "linux",
      publicKey: keyFor("o2"),
      displayName: "Other 2",
    });
    expect(allowed.status).toBe("ok");
    expect(await countDevices(other)).toBe(2);
  });

  it("撤销账本独立于登记行：删掉设备后改 ID 不能重登；同 ID 不能换钥", async () => {
    const sub = "user-keys";
    const hash = await subHash(sub);
    const first = await registerDevice(db as unknown as MetaDb, sub, {
      deviceId: "dev-key-a",
      platform: "linux",
      publicKey: keyFor("key-a"),
      displayName: "Key A",
    });
    expect(first.status).toBe("ok");

    const swap = await registerDevice(db as unknown as MetaDb, sub, {
      deviceId: "dev-key-a",
      platform: "linux",
      publicKey: keyFor("key-b"),
      displayName: "Key B",
    });
    expect(swap).toEqual({ status: "key_mismatch" });

    const revoked = await revokeDevice(db as unknown as MetaDb, sub, "dev-key-a");
    expect(revoked?.revoked_at).toEqual(expect.any(Number));
    expect(await revokedKeysFor(hash)).toEqual([keyFor("key-a")]);

    expect(await deleteDevice(db as unknown as MetaDb, sub, "dev-key-a")).toBe(true);
    expect(await countDevices(hash)).toBe(0);
    expect(await revokedKeysFor(hash)).toEqual([keyFor("key-a")]);

    const relabeled = await registerDevice(db as unknown as MetaDb, sub, {
      deviceId: "dev-key-relabeled",
      platform: "linux",
      publicKey: keyFor("key-a"),
      displayName: "Relabeled",
    });
    expect(relabeled).toEqual({ status: "key_revoked" });

    const fresh = await registerDevice(db as unknown as MetaDb, sub, {
      deviceId: "dev-key-c",
      platform: "linux",
      publicKey: keyFor("key-c"),
      displayName: "Key C",
    });
    expect(fresh.status).toBe("ok");
    expect(await countDevices(hash)).toBe(1);
  });

  it("批次失败回滚：回执写入失败时设备/墓碑/回执全部不落盘，重试后成功", async () => {
    const sub = "user-fail";
    const hash = await subHash(sub);
    await seedDevice(hash, "dev-fail");
    const event = await fake.signEvent({ sub, jti: "workerd-fail-1" });

    await db
      .prepare(
        "CREATE TRIGGER fail_receipt BEFORE INSERT ON deletion_receipts BEGIN SELECT RAISE(ABORT, 'forced receipt failure'); END",
      )
      .run();
    const failed = await mf.dispatchFetch(`${ORIGIN}/api/auth/events`, {
      method: "POST",
      headers: { "Content-Type": "application/secevent+jwt", Host: "gleanit.plutokeating.beer" },
      body: event,
    });
    expect(failed.status).toBe(503);
    // 事务回滚：先执行的 DELETE devices 与墓碑插入都不能留下。
    expect(await countDevices(hash)).toBe(1);
    const tombstone = await db
      .prepare("SELECT count(*) AS n FROM deleted_subs WHERE sub_hash = ?")
      .bind(hash)
      .first<{ n: number }>();
    expect(Number(tombstone?.n ?? 0)).toBe(0);
    const receipt = await db
      .prepare("SELECT count(*) AS n FROM deletion_receipts WHERE sub_hash = ?")
      .bind(hash)
      .first<{ n: number }>();
    expect(Number(receipt?.n ?? 0)).toBe(0);

    await db.prepare("DROP TRIGGER fail_receipt").run();
    const retried = await mf.dispatchFetch(`${ORIGIN}/api/auth/events`, {
      method: "POST",
      headers: { "Content-Type": "application/secevent+jwt", Host: "gleanit.plutokeating.beer" },
      body: event,
    });
    expect(retried.status).toBe(202);
    expect(await countDevices(hash)).toBe(0);
  });
});
