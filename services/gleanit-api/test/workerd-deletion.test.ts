// 真实本地 workerd + D1：用 Miniflare 起 Worker，D1 执行真实迁移，
// 验证删除事件在一次事务里清设备元数据、写墓碑、完成回执，且其他账号未动。
// 这不是 node:sqlite 门面：D1 的 batch/first/run 都由 workerd 的 D1 实现执行。
import { readFileSync } from "node:fs";
import { fileURLToPath, URL } from "node:url";
import { build } from "esbuild";
import { Miniflare, convertV4MiniflareOptions } from "miniflare";
import { afterAll, beforeAll, describe, expect, it } from "vitest";
import { subHash } from "../src/causally";
import { registerDevice, type MetaDb } from "../src/db";
import { startFakeIssuer, type FakeIssuer } from "./helpers/causally";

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
      .bind(hash, id, `pub-${id}`, `Device ${id}`, revokedAt)
      .run();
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
    // D1 的 exec 不把纯注释块当空语句；逐条执行去掉注释后的迁移语句。
    const migration = readFileSync(fileURLToPath(new URL("../migrations/0000_meta.sql", import.meta.url)), "utf8")
      .replace(/--.*$/gm, "")
      .split(";")
      .map((statement) => statement.trim())
      .filter(Boolean);
    for (const statement of migration) await db.prepare(statement).run();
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
      publicKey: "pub-after",
      displayName: "After",
    });
    expect(blocked).toEqual({ status: "deleted" });
    expect(await countDevices(victim)).toBe(0);

    // 其他账号仍可正常登记。
    const allowed = await registerDevice(db as unknown as MetaDb, "user-other", {
      deviceId: "dev-o2",
      platform: "linux",
      publicKey: "pub-o2",
      displayName: "Other 2",
    });
    expect(allowed.status).toBe("ok");
    expect(await countDevices(other)).toBe(2);
  });
});
