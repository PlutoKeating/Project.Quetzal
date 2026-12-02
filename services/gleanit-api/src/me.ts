// GET /api/me：只返回 sha256(sub) 派生 ID 与账号状态；绝不返回原始 sub。
import type { Context } from "hono";
import type { AppEnv } from "./app";
import { isDeleted, subHash } from "./causally";
import { ensureAccount } from "./db";

export async function me(c: Context<AppEnv>): Promise<Response> {
  const db = c.env.DB;
  if (!db) return c.json({ detail: "database unavailable" }, 503);
  const sub = c.get("auth").sub;
  try {
    const account = await ensureAccount(db, sub);
    // 并发删除在鉴权之后提交：不再创建账号行，按删除处理。
    if (!account) return (await isDeleted(db, sub))
      ? c.json({ detail: "account deleted" }, 410)
      : c.json({ detail: "account state unavailable" }, 503);
    return c.json({ account_id: await subHash(sub), status: account.status });
  } catch (err) {
    console.error("account index unavailable", err);
    return c.json({ detail: "account state unavailable" }, 503);
  }
}
