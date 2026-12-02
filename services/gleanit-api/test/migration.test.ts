// additive 迁移回归：
// - 0001 建立撤销账本、补录历史 revoked 设备、清理已删除账号、规范化合法 hex。
// - 0002 修正旧 0001 的任意撤销时间：同账号同规范化公钥取最早时间，并让所有活跃别名失效；
//   只改 revoked_at，不删除其他设备元数据；另一账号同钥不受影响。
import { describe, expect, it } from "vitest";
import { subHash } from "../src/causally";
import { registerDevice, type MetaDb } from "../src/db";
import {
  applyMigration,
  count,
  migrationNames,
  openD1WithMigrations,
  openMigratedD1,
} from "./helpers/sqlite-d1";
import { keyFor } from "./helpers/keys";

const MIGRATIONS = ["0000_meta.sql", "0001_revoked_device_keys.sql", "0002_revoked_key_aliases.sql", "0003_registry_anchors.sql"];

function insertDevice(
  sqlite: ReturnType<typeof openD1WithMigrations>["sqlite"],
  sub: string,
  id: string,
  key: string,
  revokedAt: number | null,
): void {
  sqlite
    .prepare(
      `INSERT INTO devices (sub_hash, device_id, platform, public_key, display_name, created_at, last_seen, revoked_at)
       VALUES (?, ?, 'linux', ?, ?, 1, 1, ?)`,
    )
    .run(sub, id, key, `Device ${id}`, revokedAt);
}

function ledgerAt(sqlite: ReturnType<typeof openD1WithMigrations>["sqlite"], sub: string, key: string): number | null {
  const row = sqlite
    .prepare("SELECT revoked_at FROM revoked_device_keys WHERE sub_hash = ? AND key_fingerprint = ?")
    .get(sub, key) as { revoked_at: number } | undefined;
  return row?.revoked_at ?? null;
}

function revokedAtOf(sqlite: ReturnType<typeof openD1WithMigrations>["sqlite"], id: string): number | null {
  const row = sqlite.prepare("SELECT revoked_at FROM devices WHERE device_id = ?").get(id) as
    | { revoked_at: number | null }
    | undefined;
  return row?.revoked_at ?? null;
}

function activeCount(sqlite: ReturnType<typeof openD1WithMigrations>["sqlite"], sub: string): number {
  const row = sqlite
    .prepare("SELECT count(*) AS n FROM devices WHERE sub_hash = ? AND revoked_at IS NULL")
    .get(sub) as { n: number };
  return Number(row.n);
}

describe("设备撤销 additive 迁移", () => {
  it("0001：旧 revoked 设备补录为小写指纹；已删除账号的设备与指纹清空；活跃设备不动", () => {
    expect(migrationNames()).toEqual(MIGRATIONS);

    const { sqlite } = openD1WithMigrations(["0000_meta.sql"]);
    const active = "sub-active";
    const revoked = "sub-revoked";
    const deleted = "sub-deleted";

    for (const sub of [active, revoked, deleted]) {
      sqlite.prepare("INSERT INTO accounts (sub_hash, status, created_at) VALUES (?, 'active', 1)").run(sub);
    }
    sqlite.prepare("INSERT INTO deleted_subs (sub_hash, deleted_at) VALUES (?, 1)").run(deleted);

    insertDevice(sqlite, active, "dev-active", keyFor("active").toUpperCase(), null);
    insertDevice(sqlite, revoked, "dev-revoked", keyFor("revoked").toUpperCase(), 123);
    insertDevice(sqlite, deleted, "dev-deleted", keyFor("deleted"), null);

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
    expect(
      (sqlite.prepare("SELECT public_key FROM devices WHERE device_id = 'dev-active'").get() as { public_key: string })
        .public_key,
    ).toBe(keyFor("active"));
    expect(
      (sqlite.prepare("SELECT public_key FROM devices WHERE device_id = 'dev-revoked'").get() as { public_key: string })
        .public_key,
    ).toBe(keyFor("revoked"));

    const ledger = sqlite
      .prepare("SELECT sub_hash, key_fingerprint, revoked_at FROM revoked_device_keys ORDER BY sub_hash")
      .all() as { sub_hash: string; key_fingerprint: string; revoked_at: number }[];
    expect(ledger).toEqual([{ sub_hash: revoked, key_fingerprint: keyFor("revoked"), revoked_at: 123 }]);
    expect(ledgerAt(sqlite, active, keyFor("active"))).toBeNull();

    // 幂等：重复应用不新增/不报错。
    applyMigration(sqlite, "0001_revoked_device_keys.sql");
    expect(count(sqlite, "revoked_device_keys")).toBe(1);
    sqlite.close();
  });

  it("0002：旧 0001 的任意时间纠正为最早；活跃同钥别名失效且释放 16 台名额；另一账号同钥不受影响", async () => {
    // 模拟“已跑旧 0001”的本地状态：从 0000 数据开始，跑 0001，再把账本改成较晚的 200。
    const { sqlite, d1 } = openD1WithMigrations(["0000_meta.sql"]);
    const account = "sub-aliases";
    const other = "sub-other";
    const accountHash = await subHash(account);
    const otherHash = await subHash(other);
    const aliasedKey = keyFor("aliased");

    // 16 台活跃：15 台不同公钥 + 1 台使用 aliasedKey 的别名。
    for (let i = 0; i < 15; i++) insertDevice(sqlite, accountHash, `dev-${i}`, keyFor(`near-${i}`), null);
    insertDevice(sqlite, accountHash, "dev-alias", aliasedKey, null);
    // 同账号同钥的两条撤销记录：100（更早）与 200（更晚）。
    insertDevice(sqlite, accountHash, "dev-revoked-100", aliasedKey, 100);
    insertDevice(sqlite, accountHash, "dev-revoked-200", aliasedKey, 200);
    // 另一账号使用同一把公钥，但没有撤销记录，必须保持活跃。
    insertDevice(sqlite, otherHash, "dev-other", aliasedKey, null);

    applyMigration(sqlite, "0001_revoked_device_keys.sql");
    // 旧 0001 可能先插入 200；显式制造这种错误状态。
    sqlite
      .prepare("UPDATE revoked_device_keys SET revoked_at = 200 WHERE sub_hash = ? AND key_fingerprint = ?")
      .run(accountHash, aliasedKey);
    expect(ledgerAt(sqlite, accountHash, aliasedKey)).toBe(200);
    expect(revokedAtOf(sqlite, "dev-alias")).toBeNull();
    expect(activeCount(sqlite, accountHash)).toBe(16);

    applyMigration(sqlite, "0002_revoked_key_aliases.sql");

    // 账本取最早撤销时间 100；活跃别名被标记为 100，不再占活跃名额。
    expect(ledgerAt(sqlite, accountHash, aliasedKey)).toBe(100);
    expect(revokedAtOf(sqlite, "dev-alias")).toBe(100);
    expect(revokedAtOf(sqlite, "dev-revoked-100")).toBe(100);
    expect(revokedAtOf(sqlite, "dev-revoked-200")).toBe(200);
    expect(activeCount(sqlite, accountHash)).toBe(15);

    // 不删除其他设备元数据：15 台普通设备 + 别名 + 2 条撤销行 + 另一账号 1 行 = 19 行都还在。
    expect(count(sqlite, "devices")).toBe(19);
    const alias = sqlite
      .prepare("SELECT public_key, display_name, platform FROM devices WHERE device_id = 'dev-alias'")
      .get() as { public_key: string; display_name: string; platform: string };
    expect(alias).toEqual({ public_key: aliasedKey, display_name: "Device dev-alias", platform: "linux" });

    // 另一账号同钥不受影响：没有账本，设备仍活跃。
    expect(ledgerAt(sqlite, otherHash, aliasedKey)).toBeNull();
    expect(revokedAtOf(sqlite, "dev-other")).toBeNull();
    expect(activeCount(sqlite, otherHash)).toBe(1);

    // 释放出的名额可登记新设备；若别名仍占名额，这里会是 limit。
    const added = await registerDevice(d1 as unknown as MetaDb, account, {
      deviceId: "dev-new",
      platform: "linux",
      publicKey: keyFor("new"),
      displayName: "New",
    });
    expect(added.status).toBe("ok");
    expect(activeCount(sqlite, accountHash)).toBe(16);

    // 再次应用 0002 幂等。
    applyMigration(sqlite, "0002_revoked_key_aliases.sql");
    expect(ledgerAt(sqlite, accountHash, aliasedKey)).toBe(100);
    expect(activeCount(sqlite, accountHash)).toBe(16);
    sqlite.close();
  });

  it("空库按顺序执行全套迁移", () => {
    const { sqlite } = openMigratedD1();
    expect(migrationNames()).toEqual(MIGRATIONS);
    const table = sqlite
      .prepare("SELECT name FROM sqlite_master WHERE type = 'table' AND name = 'revoked_device_keys'")
      .get() as { name: string } | undefined;
    expect(table?.name).toBe("revoked_device_keys");
    expect(count(sqlite, "devices")).toBe(0);
    expect(count(sqlite, "revoked_device_keys")).toBe(0);
    sqlite.close();
  });
});
