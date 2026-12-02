// CausallyID 账号删除推送（RISC）：body 是 secevent+jwt（typ、ES256、aud、issuer、subject 都校验）。
// 校验失败回 400 且零写入；只有 deleted_subs + deletion_receipts 同一 D1 batch 提交后才可能回 202。
// DB 未绑定或写入失败回 503，让平台继续重试；回执本身就是 capability，不需要访问令牌。
import type { Context } from "hono";
import type { AppEnv } from "./app";
import { csv } from "./config";
import { verifyDeletionEvent } from "./causally";
import { recordDeletion } from "./db";
import { readCappedBody } from "./http";

export const MAX_EVENT_BYTES = 64 * 1024;

export async function authEvent(c: Context<AppEnv>): Promise<Response> {
  const env = c.env;
  const issuer = env.CAUSALLY_ISSUER;
  const clientIds = csv(env.CAUSALLY_CLIENT_IDS);
  if (!issuer || clientIds.length === 0 || !env.DB) {
    return c.json({ detail: "deletion_not_ready" }, 503);
  }

  const declared = Number(c.req.header("content-length"));
  if (Number.isFinite(declared) && declared > MAX_EVENT_BYTES) {
    return c.json({ detail: "event too large" }, 413);
  }
  const raw = await readCappedBody(c.req.raw, MAX_EVENT_BYTES);
  if (raw === null) return c.json({ detail: "event too large" }, 413);

  let verified: { sub: string; jti: string };
  try {
    verified = await verifyDeletionEvent(raw.trim(), { issuer, clientIds });
  } catch {
    return c.json({ detail: "invalid event" }, 400);
  }

  try {
    // 墓碑与回执同一批提交；任何清理都必须发生在这之后。
    const job = await recordDeletion(env.DB, verified.sub, env.DEVICE_REGISTRY);
    return c.json({ state: job.state }, 202);
  } catch (err) {
    console.error("account deletion record failed", err);
    return c.json({ detail: "deletion_not_ready" }, 503);
  }
}
