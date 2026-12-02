// 云端只存账号、设备登记、删除墓碑与回执；任何表都不允许出现正文/记忆/聊天/附件列。
import { readFileSync } from "node:fs";
import { fileURLToPath, URL } from "node:url";
import { describe, expect, it } from "vitest";
import { openMigratedD1 } from "./helpers/sqlite-d1";

const TABLES = ["accounts", "devices", "deleted_subs", "deletion_receipts", "revoked_device_keys", "registry_anchors"] as const;

const EXPECTED: Record<(typeof TABLES)[number], string[]> = {
  registry_anchors: ['sub_hash','agent_id','root_key'],
  accounts: ["sub_hash", "status", "created_at"],
  devices: ["sub_hash", "device_id", "platform", "public_key", "display_name", "created_at", "last_seen", "revoked_at"],
  deleted_subs: ["sub_hash", "deleted_at"],
  deletion_receipts: ["sub_hash", "deleted_at", "kind", "state", "version"],
  revoked_device_keys: ["sub_hash", "key_fingerprint", "revoked_at"],
};

const FORBIDDEN = /payload|content|body|message|text|title|note|memory|conscience|chat|prompt|response|attachment|blob|history/i;

describe("D1 schema 不存用户 payload", () => {
  it("各表的列与任务约定完全一致", () => {
    const { sqlite } = openMigratedD1();
    for (const table of TABLES) {
      const columns = (
        sqlite.prepare(`PRAGMA table_info('${table}')`).all() as { name: string }[]
      ).map((row) => row.name);
      expect(columns, table).toEqual(EXPECTED[table]);
    }
    sqlite.close();
  });

  it("没有 payload/content/记忆/聊天/附件一类列", () => {
    const { sqlite } = openMigratedD1();
    for (const table of TABLES) {
      const columns = (sqlite.prepare(`PRAGMA table_info('${table}')`).all() as { name: string }[]).map((row) => row.name);
      for (const column of columns) expect(column, `${table}.${column}`).not.toMatch(FORBIDDEN);
    }
    sqlite.close();
  });

  it("迁移脚本本身不包含正文列", () => {
    const sql = readFileSync(fileURLToPath(new URL("../migrations/0000_meta.sql", import.meta.url)), "utf8");
    const createColumns = [...sql.matchAll(/^\s{2}([a-z_]+)\s+(?:TEXT|INTEGER|BLOB|REAL)/gim)].map((m) => m[1] ?? "");
    expect(createColumns.length).toBeGreaterThan(0);
    for (const column of createColumns) expect(column).not.toMatch(FORBIDDEN);
  });
});
