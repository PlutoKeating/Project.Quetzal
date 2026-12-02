// 0001 additive 迁移：新增撤销公钥账本，并把旧 schema 的 revoked 设备补录进去；
// 已删除账号的旧设备元数据在迁移时一并清掉（账号删除清指纹）。
import { describe, expect, it } from "vitest";
import {
  applyMigration,
  count,
  migrationNames,
  openD1WithMigrations,
} from "./helpers/sqlite-d1";
import { keyFor } from "./helpers/keys";

describe("revoked_device_keys additive 迁移", () => {
  it("旧 revoked 设备补录为小写指纹；已删除账号的设备与指纹清空；活跃设备不动", () => {
    expect(migrationNames()).toEqual(["0000_meta.sql", "0001_revoked_device_keys.sql"]);

    const { sqlite } = openD1WithMigrations(["0000_meta.sql"]);
    const active = "sub-active";
    const revoked = "sub-revoked";
    const deleted = "sub-deleted";

    for (const sub of [active, revoked, deleted]) {
      sqlite.prepare("INSERT INTO accounts (sub_hash, status, created_at) VALUES (?, 'active', 1)").run(sub);
    }
    sqlite.prepare("INSERT INTO deleted_subs (sub_hash, deleted_at) VALUES (?, 1)").run(deleted);

    const insertDevice = (sub: string, id: string, key: string, revokedAt: number | null) => {
      sqlite
        .prepare(
          `INSERT INTO devices (sub_hash, device_id, platform, public_key, display_name, created_at, last_seen, revoked_at)
           VALUES (?, ?, 'linux', ?, ?, 1, 1, ?)`,
        )
        .run(sub, id, key, `Device ${id}`, revokedAt);
    };
    insertDevice(active, "dev-active", keyFor("active").toUpperCase(), null);
    insertDevice(revoked, "dev-revoked", keyFor("revoked").toUpperCase(), 123);
    insertDevice(deleted, "dev-deleted", keyFor("deleted"), null);

    applyMigration(sqlite, "0001_revoked_device_keys.sql");

    expect(count(sqlite, "devices")).toBe(2);
    expect(
      Number(
        (sqlite.prepare("SELECT count(*) AS n FROM devices WHERE sub_hash = ?").get(deleted) as { n: number }).n,
      ),
    ).toBe(0);
    expect(
      Number(
        (sqlite.prepare("SELECT count(*) AS n FROM revoked_device_keys WHERE sub_hash = ?").get(deleted) as { n: number })
          .n,
      ),
    ).toBe(0);

    // 活跃设备行也被规范化成小写；不会被误删。
    const activeRow = sqlite
      .prepare("SELECT public_key FROM devices WHERE device_id = 'dev-active'")
      .get() as { public_key: string };
    expect(activeRow.public_key).toBe(keyFor("active"));
    const revokedRow = sqlite
      .prepare("SELECT public_key FROM devices WHERE device_id = 'dev-revoked'")
      .get() as { public_key: string };
    expect(revokedRow.public_key).toBe(keyFor("revoked"));

    const ledger = sqlite
      .prepare("SELECT sub_hash, key_fingerprint, revoked_at FROM revoked_device_keys ORDER BY sub_hash")
      .all() as { sub_hash: string; key_fingerprint: string; revoked_at: number }[];
    expect(ledger).toEqual([
      { sub_hash: revoked, key_fingerprint: keyFor("revoked"), revoked_at: 123 },
    ]);
    expect(
      Number(
        (sqlite.prepare("SELECT count(*) AS n FROM revoked_device_keys WHERE sub_hash = ?").get(active) as { n: number })
          .n,
      ),
    ).toBe(0);

    // 幂等：重复应用不新增/不报错。
    applyMigration(sqlite, "0001_revoked_device_keys.sql");
    expect(count(sqlite, "revoked_device_keys")).toBe(1);
    sqlite.close();
  });
});
