// node:sqlite 的 D1 门面，只给单测用；生产走真实 D1。
// 直接执行 migrations/0000_meta.sql，而不是按语句打补丁，这样表结构、约束与索引都按真实 SQL 验证。
import { readFileSync } from "node:fs";
import { DatabaseSync } from "node:sqlite";
import { URL } from "node:url";

type SqlValue = string | number | bigint | null | Uint8Array;

class SqliteStatement {
  constructor(
    private readonly db: DatabaseSync,
    readonly sql: string,
    readonly params: unknown[] = [],
  ) {}

  bind(...params: unknown[]) {
    return new SqliteStatement(this.db, this.sql, params);
  }

  async first<T = Record<string, unknown>>(): Promise<T | null> {
    const row = this.db.prepare(this.sql).get(...(this.params as SqlValue[]));
    return (row as T | undefined) ?? null;
  }

  async all<T = Record<string, unknown>>() {
    return {
      results: this.db.prepare(this.sql).all(...(this.params as SqlValue[])) as T[],
      success: true,
      meta: {},
    };
  }

  async run() {
    const result = this.db.prepare(this.sql).run(...(this.params as SqlValue[]));
    return { success: true, meta: { changes: Number(result.changes), last_row_id: Number(result.lastInsertRowid) } };
  }

  execute() {
    if (/^\s*(select|with|pragma)\b/i.test(this.sql) || /\breturning\b/i.test(this.sql)) {
      const results = this.db.prepare(this.sql).all(...(this.params as SqlValue[])) as Record<string, unknown>[];
      return { results, success: true, meta: { changes: 0 } };
    }
    const result = this.db.prepare(this.sql).run(...(this.params as SqlValue[]));
    return {
      results: [] as Record<string, unknown>[],
      success: true,
      meta: { changes: Number(result.changes), last_row_id: Number(result.lastInsertRowid) },
    };
  }
}

export class SqliteD1 {
  constructor(readonly sqlite: DatabaseSync) {}

  prepare(sql: string) {
    return new SqliteStatement(this.sqlite, sql);
  }

  async batch(statements: SqliteStatement[]) {
    this.sqlite.exec("BEGIN");
    try {
      const results = statements.map((statement) => statement.execute());
      this.sqlite.exec("COMMIT");
      return results;
    } catch (error) {
      this.sqlite.exec("ROLLBACK");
      throw error;
    }
  }
}

const MIGRATION = "0000_meta.sql";

/** 打开内存库并应用唯一的迁移脚本。 */
export function openMigratedD1(): { sqlite: DatabaseSync; d1: SqliteD1 } {
  const sqlite = new DatabaseSync(":memory:");
  sqlite.exec(readFileSync(new URL(`../../migrations/${MIGRATION}`, import.meta.url), "utf8"));
  return { sqlite, d1: new SqliteD1(sqlite) };
}

/** 空库：模拟迁移未执行/表缺失，用来证明路由不把失败当成功。 */
export function openEmptyD1(): { sqlite: DatabaseSync; d1: SqliteD1 } {
  const sqlite = new DatabaseSync(":memory:");
  return { sqlite, d1: new SqliteD1(sqlite) };
}

/** 批量写入失败（模拟 D1 不可用或事务回滚）。 */
export class FailingBatchD1 extends SqliteD1 {
  failNext = false;

  override async batch(statements: SqliteStatement[]) {
    if (this.failNext) {
      this.failNext = false;
      throw new Error("d1 unavailable");
    }
    return super.batch(statements);
  }
}

export function count(sqlite: DatabaseSync, table: "accounts" | "devices" | "deleted_subs" | "deletion_receipts"): number {
  const row = sqlite.prepare(`SELECT count(*) AS n FROM ${table}`).get() as { n: number } | undefined;
  return Number(row?.n ?? 0);
}
