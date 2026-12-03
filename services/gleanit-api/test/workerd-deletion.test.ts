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
import vector from '../../../spec/vectors/roster_v1.json';
import { ed25519 } from '@noble/curves/ed25519';
import { sha256 } from '@noble/hashes/sha2';
import { blake3 } from '@noble/hashes/blake3';
import { bytesToHex, hexToBytes, utf8ToBytes } from '@noble/hashes/utils';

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

  const seedDeviceWithKey = async (
    hash: string,
    id: string,
    key: string,
    revokedAt: number | null = null,
  ): Promise<void> => {
    await db
      .prepare(
        `INSERT INTO devices (sub_hash, device_id, platform, public_key, display_name, created_at, last_seen, revoked_at)
         VALUES (?, ?, 'linux', ?, ?, 1, 1, ?)`,
      )
      .bind(hash, id, key, `Device ${id}`, revokedAt)
      .run();
  };

  const seedDevice = (hash: string, id: string, revokedAt: number | null = null): Promise<void> =>
    seedDeviceWithKey(hash, id, keyFor(id), revokedAt);

  const activeDevices = async (hash: string): Promise<number> => {
    const row = await db
      .prepare("SELECT count(*) AS n FROM devices WHERE sub_hash = ? AND revoked_at IS NULL")
      .bind(hash)
      .first<{ n: number }>();
    return Number(row?.n ?? 0);
  };

  const runMigration = async (name: string): Promise<void> => {
    const statements = readFileSync(fileURLToPath(new URL(`../migrations/${name}`, import.meta.url)), "utf8")
      .replace(/--.*$/gm, "")
      .split(";")
      .map((statement) => statement.trim())
      .filter(Boolean);
    for (const statement of statements) await db.prepare(statement).run();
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
        durableObjects: { DEVICE_REGISTRY: {className:'DeviceRegistry',useSQLite:true} },
        // Miniflare 的 dispatchFetch 以 loopback Host 进入 Worker；这里只验证 workerd+D1，
        // Host allowlist 由 host-cors.test.ts 覆盖，所以显式用 development。
        bindings: {
          DEVICE_METADATA_ENABLED: "1",
          RELEASE_PUBLISH_TOKEN: "p".repeat(43),
          RELEASE_WITHDRAW_TOKEN: "w".repeat(43),
          RELEASE_GC_TOKEN: "g".repeat(43),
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
    for (const name of migrations) await runMigration(name);
  }, 60_000);

  afterAll(async () => {
    await mf?.dispose();
    await fake?.close();
  });

  it("anchored log, fenced device leases, cap, and physical purge", async () => {
    const token = await fake.signAccess("fixture-user");
    const call = (action: string, body?: unknown, bearer = token) =>
      mf.dispatchFetch(`${ORIGIN}/api/agents/${vector.agent_id}/${action}`, {
        method: body === undefined ? "GET" : "POST",
        headers: { Authorization: `Bearer ${bearer}` },
        body: body === undefined ? undefined : JSON.stringify(body),
      });
    const pin = () =>
      db
        .prepare("INSERT INTO registry_anchors VALUES(?,?,?)")
        .bind(vector.sub_hash, vector.agent_id, vector.root)
        .run();
    const [genesis, add, revoke] = vector.entries;
    if (!genesis || !add || !revoke) throw new Error("missing public vector");
    expect((await call("roster", { ...genesis, root: vector.root })).status).toBe(403);
    await pin();
    for (const credential of ["p", "w", "g"].map(c => c.repeat(43))) {
      expect((await call("roster", genesis, credential)).status).toBe(401);
      expect((await call("lease", {}, credential)).status).toBe(401);
    }
    expect((await call("roster", genesis, await fake.signAccess("other-user"))).status).toBe(403);
    expect((await call("roster", genesis)).status).toBe(200);
    expect((await call("roster", genesis)).status).toBe(409);
    const seed = (label: string) => sha256(utf8ToBytes("gleanit public test vector only: " + label));
    const forkMessage = [
      "gleanit/roster/v1",
      vector.sub_hash,
      vector.agent_id,
      1,
      genesis.parent,
      bytesToHex(Uint8Array.from(add.change.root_signature)),
    ].join(":");
    const fork = {
      ...genesis,
      change: add.change,
      signature: bytesToHex(ed25519.sign(utf8ToBytes(forkMessage), seed("root"))),
    };
    expect((await call("roster", fork)).status).toBe(409);
    expect((await call("roster", { ...add, payload: "canary" })).status).toBe(400);
    expect((await call("roster", add)).status).toBe(200);
    const tip = revoke.parent;
    const ids = [genesis.change.device_id, add.change.device_id];
    const sign = (n: number, values: unknown[]) => bytesToHex(ed25519.sign(
      utf8ToBytes(JSON.stringify(values)), seed("device" + (n + 1))));
    const beat = (n: number, issued_at = Date.now(), port = 7842) => {
      const device_id = ids[n]!;
      const nonce = crypto.randomUUID();
      const candidates = [`192.0.2.10:${port}`, `[2001:db8::1]:${port}`];
      const nat = "unknown",
        relay = true;
      return {
        device_id,
        tip,
        issued_at,
        nonce,
        candidates,
        nat,
        relay,
        signature: sign(n, [
          "gleanit/presence/v1",
          vector.sub_hash,
          vector.agent_id,
          device_id,
          tip,
          issued_at,
          nonce,
          candidates,
          nat,
          relay,
        ]),
      };
    };
    const a = beat(0),
      b = beat(1);
    const meet = (n: number, now = Date.now()) => {
      const device_id = ids[n]!,
        peer = ids[1 - n]!,
        nonce = n === 0 ? a.nonce : b.nonce;
      const slot = Math.floor(now / 10000);
      return {
        device_id,
        peer,
        tip,
        slot,
        nonce,
        signature: sign(n, [
          "gleanit/meet/v1",
          vector.sub_hash,
          vector.agent_id,
          device_id,
          peer,
          tip,
          slot,
          nonce,
        ]),
      };
    };
    expect((await call("discovery", { ...a, payload: "discovery-secret-canary" })).status).toBe(400);
    expect((await call("discovery", { ...a, candidates: Array(9).fill("192.0.2.1:123") })).status).toBe(
      400,
    );
    expect((await call("discovery", { ...a, padding: "x".repeat(4096) })).status).toBe(413);
    expect(
      (await call("discovery", a, await fake.signAccess("fixture-user", ["gleanit.devices.read"])))
        .status,
    ).toBe(403);
    expect(
      (await call("discovery", { ...a, candidates: ["https://invalid.example/body"] })).status,
    ).toBe(400);
    for (const socket of [
      "0.0.0.0:1",
      "127.0.0.1:1",
      "239.1.1.1:1",
      "[::1]:1",
      "[::ffff:7f00:1]:1",
      "[ff02::1]:1",
    ])
      expect((await call("discovery", { ...a, candidates: [socket] })).status).toBe(400);
    expect((await call("discovery", { ...a, relay: false })).status).toBe(403);
    for (const [owner, agent] of [["ff".repeat(32),vector.agent_id],[vector.sub_hash,crypto.randomUUID()]]) {
      const signature = sign(0,["gleanit/presence/v1",owner,agent,a.device_id,tip,
        a.issued_at,a.nonce,a.candidates,a.nat,a.relay]);
      expect((await call("discovery", {...a, signature})).status).toBe(403);
    }
    expect((await call("discovery", beat(0, Date.now() - 61000))).status).toBe(409);
    expect((await call("discovery", a, await fake.signAccess("other-user"))).status).toBe(403);
    for (const p of [a, a, b]) expect((await call("discovery", p)).status).toBe(200);
    expect((await call("discovery", beat(0, a.issued_at))).status).toBe(409);
    expect((await call("rendezvous", meet(1, Date.now() - 20000))).status).toBe(409);
    // Keep both real HTTP calls inside the same UTC slot, including slow CI.
    if (Date.now() % 10000 > 8000) await new Promise((r) => setTimeout(r, 10005 - (Date.now() % 10000)));
    const query = meet(0),
      other = meet(1);
    const response = await call("rendezvous", query);
    expect(response.status).toBe(200);
    const round = await response.json();
    expect(JSON.stringify(round)).not.toContain("discovery-secret-canary");
    expect(round).toMatchObject({
      slot: query.slot,
      punch_at: (query.slot + 1) * 10000,
      members: [a, b].sort((x, y) => x.device_id.localeCompare(y.device_id)),
    });
    expect(await (await call("rendezvous", other)).json()).toEqual(round);
    expect(await (await call("rendezvous", query)).json()).toEqual(round);
    expect((await call("discovery", beat(0, Date.now(), 7843))).status).toBe(200);
    expect((await call("rendezvous", other)).status).toBe(409);
    expect((await call("discovery", a)).status).toBe(409);
    const claim = (d: number, tip: string, expected_witness: number, expires_at = Date.now() + 25000) => {
      const device_id = d === 1 ? genesis.change.device_id : add.change.device_id;
      const msg = utf8ToBytes(
        [
          "gleanit/lease/v1",
          vector.sub_hash,
          vector.agent_id,
          device_id,
          tip,
          expected_witness,
          expires_at,
        ].join(":"),
      );
      return {
        device_id,
        tip,
        expected_witness,
        expires_at,
        signature: bytesToHex(ed25519.sign(msg, seed("device" + d))),
      };
    };
    const first = claim(1, revoke.parent, 0, Date.now() + 5000);
    expect((await call("lease", { ...first, signature: "00".repeat(64) })).status).toBe(403);
    const twins = await Promise.all([call("lease", first), call("lease", first)]);
    expect(twins.map((r) => r.status).sort()).toEqual([200, 409]);
    const receipt = await twins.find((r) => r.ok)?.json() as {witness_at: number; expires_at: number};
    expect(receipt.expires_at).toBe(first.expires_at);
    expect(receipt.witness_at).toBeLessThan(receipt.expires_at);
    expect(receipt.expires_at - receipt.witness_at).toBeLessThanOrEqual(30000);
    expect((await call("lease", claim(2, revoke.parent, 1))).status).toBe(409);
    expect((await call("lease", claim(1, revoke.parent, 1, first.expires_at - 1000))).status).toBe(409);
    expect((await call("lease", claim(1, revoke.parent, 1, Date.now() - 1))).status).toBe(409);
    const renewalEnd = first.expires_at + 2000;
    expect((await call("lease", claim(1, revoke.parent, 1, renewalEnd))).status).toBe(200);
    expect((await call("roster", revoke)).status).toBe(200);
    expect((await call("discovery", a)).status).toBe(403);
    expect((await call("rendezvous", other)).status).toBe(403);
    expect((await call("lease", claim(1, vector.tip, 2))).status).toBe(403);
    expect((await call("roster")).status).toBe(200);
    const log = await (await call("roster")).json();
    expect(log).toMatchObject({
      height: 3,
      tip: vector.tip,
      entries: vector.entries,
      freshness: "global_latest_unknown",
      witness_epoch: 2,
    });

    let parent = vector.tip;
    for (let n = 1; n <= 16; n++) {
      const device_id = `11111111-0000-4000-8001-${String(n).padStart(12, "0")}`;
      const ed = ed25519.getPublicKey(seed("extra" + n));
      const canonical = {
        agent_id: vector.agent_id,
        device_id,
        ed25519_pubkey: bytesToHex(ed),
        epoch: 2,
        op: "add_device",
        xwing_pubkey_blake3: genesis.change.xwing_pubkey_blake3,
      };
      const sig = ed25519.sign(
        blake3(utf8ToBytes(JSON.stringify(canonical)), { context: "quetzalcoatl/v2/root-membership-v1" }),
        seed("root"),
      );
      const height = n + 3;
      const signature = bytesToHex(
        ed25519.sign(
          utf8ToBytes(
            ["gleanit/roster/v1", vector.sub_hash, vector.agent_id, height, parent, bytesToHex(sig)].join(
              ":",
            ),
          ),
          seed("root"),
        ),
      );
      const appended = await call("roster", {
        height,
        parent,
        signature,
        change: { ...canonical, ed25519_pubkey: [...ed], root_signature: [...sig] },
      });
      expect(appended.status).toBe(n === 16 ? 409 : 200);
      if (n === 16) expect(await appended.json()).toEqual({ detail: "device_limit_reached" });
      if (appended.ok) parent = bytesToHex(sha256(hexToBytes(signature)));
    }
    await new Promise((resolve) => setTimeout(resolve, Math.max(0, renewalEnd - Date.now() + 10)));
    expect((await call("lease", claim(2, parent, 2))).status).toBe(200);
    const removed = await mf.dispatchFetch(`${ORIGIN}/api/auth/events`, {
      method: "POST",
      body: await fake.signEvent({ sub: "fixture-user" }),
    });
    expect(await removed.json()).toEqual({ state: "complete" });
    expect((await call("roster")).status).toBe(410);
    // Test-only forensic probe: restore the public pin in this disposable DB and
    // inspect the same DO. A no-op purge hidden behind a D1 tombstone now fails.
    await db.prepare("DELETE FROM deleted_subs WHERE sub_hash=?").bind(vector.sub_hash).run();
    await pin();
    expect(await (await call("roster")).json()).toMatchObject({ height: 0, entries: [], witness_epoch: 0 });
    expect((await call("roster", genesis)).status).toBe(200);
    expect((await call("roster", add)).status).toBe(200);
    expect((await call("rendezvous", meet(1))).status).toBe(409);
    // Same issued_at but a new nonce would conflict if presence survived purge.
    expect((await call("discovery", beat(1, b.issued_at))).status).toBe(200);
  }, 60_000);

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

  it("批次失败时两账号指纹都保留；重试只清目标账号", async () => {
    const targetSub = "user-batch-target";
    const bystanderSub = "user-batch-bystander";
    const target = await subHash(targetSub);
    const bystander = await subHash(bystanderSub);
    await seedDevice(target, "dev-batch-target");
    await seedDevice(bystander, "dev-batch-bystander");
    await db
      .prepare("INSERT INTO revoked_device_keys (sub_hash, key_fingerprint, revoked_at) VALUES (?, ?, 100)")
      .bind(target, keyFor("batch-target"))
      .run();
    await db
      .prepare("INSERT INTO revoked_device_keys (sub_hash, key_fingerprint, revoked_at) VALUES (?, ?, 200)")
      .bind(bystander, keyFor("batch-bystander"))
      .run();

    const event = await fake.signEvent({ sub: targetSub, jti: "workerd-batch-target" });
    await db
      .prepare(
        "CREATE TRIGGER fail_receipt_two BEFORE INSERT ON deletion_receipts BEGIN SELECT RAISE(ABORT, 'forced receipt failure'); END",
      )
      .run();
    const failed = await mf.dispatchFetch(`${ORIGIN}/api/auth/events`, {
      method: "POST",
      headers: { "Content-Type": "application/secevent+jwt", Host: "gleanit.plutokeating.beer" },
      body: event,
    });
    expect(failed.status).toBe(503);
    // 回滚：目标与旁观账号的指纹、设备都还在。
    expect(await revokedKeysFor(target)).toEqual([keyFor("batch-target")]);
    expect(await revokedKeysFor(bystander)).toEqual([keyFor("batch-bystander")]);
    expect(await countDevices(target)).toBe(1);
    expect(await countDevices(bystander)).toBe(1);

    await db.prepare("DROP TRIGGER fail_receipt_two").run();
    const retried = await mf.dispatchFetch(`${ORIGIN}/api/auth/events`, {
      method: "POST",
      headers: { "Content-Type": "application/secevent+jwt", Host: "gleanit.plutokeating.beer" },
      body: event,
    });
    expect(retried.status).toBe(202);
    // 只清目标账号：旁观账号的设备与指纹保持。
    expect(await revokedKeysFor(target)).toEqual([]);
    expect(await revokedKeysFor(bystander)).toEqual([keyFor("batch-bystander")]);
    expect(await countDevices(target)).toBe(0);
    expect(await countDevices(bystander)).toBe(1);
  });

  it("0002 在真实 D1 修正旧 0001 状态：最早撤销、活跃别名失效、另一账号同钥不受影响", async () => {
    const accountSub = "user-alias-account";
    const otherSub = "user-alias-other";
    const account = await subHash(accountSub);
    const other = await subHash(otherSub);
    const aliased = keyFor("alias-key");
    // 16 台活跃：15 台不同公钥 + 1 台使用 aliased 的活跃别名。
    for (let i = 0; i < 15; i++) await seedDevice(account, `alias-near-${i}`);
    await seedDeviceWithKey(account, "alias-active", aliased, null);
    await seedDeviceWithKey(account, "alias-revoked-100", aliased, 100);
    await seedDeviceWithKey(account, "alias-revoked-200", aliased, 200);
    await seedDeviceWithKey(other, "alias-other", aliased, null);
    // 模拟旧 0001 选了较晚的 200。
    await db
      .prepare("INSERT INTO revoked_device_keys (sub_hash, key_fingerprint, revoked_at) VALUES (?, ?, 200)")
      .bind(account, aliased)
      .run();

    await runMigration("0002_revoked_key_aliases.sql");

    const ledger = await db
      .prepare("SELECT revoked_at FROM revoked_device_keys WHERE sub_hash = ? AND key_fingerprint = ?")
      .bind(account, aliased)
      .first<{ revoked_at: number }>();
    expect(ledger?.revoked_at).toBe(100);
    const alias = await db
      .prepare("SELECT revoked_at FROM devices WHERE sub_hash = ? AND device_id = ?")
      .bind(account, "alias-active")
      .first<{ revoked_at: number | null }>();
    expect(alias?.revoked_at).toBe(100);
    expect(await activeDevices(account)).toBe(15);
    expect(await revokedKeysFor(other)).toEqual([]);
    const otherDevice = await db
      .prepare("SELECT revoked_at FROM devices WHERE sub_hash = ? AND device_id = ?")
      .bind(other, "alias-other")
      .first<{ revoked_at: number | null }>();
    expect(otherDevice?.revoked_at).toBeNull();
    expect(await countDevices(account)).toBe(18);
    expect(await countDevices(other)).toBe(1);

    // 释放的名额可登记新设备。
    const added = await registerDevice(db as unknown as MetaDb, accountSub, {
      deviceId: "alias-new",
      platform: "linux",
      publicKey: keyFor("alias-new"),
      displayName: "Alias New",
    });
    expect(added.status).toBe("ok");
    expect(await activeDevices(account)).toBe(16);
  });
});
