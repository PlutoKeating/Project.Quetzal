// 设备登记 API：按 CausallyID sub 隔离，只存设备 ID、平台、公钥与显示名。
// 请求体按字节流限长；任何未知字段（payload/content/body/…）在写入前拒绝。
// 活跃设备上限 16（ADR-020）；撤销保留公钥/显示名，重登记不能复活；墓碑后不再写入。
import type { Context } from "hono";
import type { AppEnv } from "./app";
import {
  deleteDevice,
  listDevices,
  registerDevice,
  revokeDevice,
  type DeviceRow,
} from "./db";
import { readCappedBody } from "./http";

export const MAX_DEVICE_BODY_BYTES = 16 * 1024;
const ALLOWED_FIELDS = new Set(["device_id", "platform", "public_key", "display_name"]);

function publicDevice(row: DeviceRow) {
  return {
    device_id: row.device_id,
    platform: row.platform,
    public_key: row.public_key,
    display_name: row.display_name,
    created_at: row.created_at,
    last_seen: row.last_seen,
    revoked_at: row.revoked_at,
  };
}

function text(value: unknown, max: number): string | null {
  if (typeof value !== "string") return null;
  const trimmed = value.trim();
  if (trimmed.length === 0 || trimmed.length > max) return null;
  return trimmed;
}

function databaseError(c: Context<AppEnv>, err: unknown): Response {
  console.error("device metadata unavailable", err);
  return c.json({ detail: "database unavailable" }, 503);
}

export async function createDevice(c: Context<AppEnv>): Promise<Response> {
  const db = c.env.DB;
  if (!db) return c.json({ detail: "database unavailable" }, 503);

  const declared = Number(c.req.header("content-length"));
  if (Number.isFinite(declared) && declared > MAX_DEVICE_BODY_BYTES) {
    return c.json({ detail: "request too large" }, 413);
  }
  const raw = await readCappedBody(c.req.raw, MAX_DEVICE_BODY_BYTES);
  if (raw === null) return c.json({ detail: "request too large" }, 413);

  let body: unknown;
  try {
    body = JSON.parse(raw);
  } catch {
    return c.json({ detail: "invalid JSON" }, 400);
  }
  if (typeof body !== "object" || body === null || Array.isArray(body)) {
    return c.json({ detail: "invalid device" }, 400);
  }

  const record = body as Record<string, unknown>;
  if (Object.keys(record).some((key) => !ALLOWED_FIELDS.has(key))) {
    return c.json({ detail: "payload fields are not stored" }, 400);
  }

  const deviceId = text(record.device_id, 128);
  const platform = text(record.platform, 32);
  const publicKey = text(record.public_key, 4096);
  if (!deviceId || !platform || !publicKey) return c.json({ detail: "invalid device" }, 400);

  let displayName: string | null = null;
  if (record.display_name !== undefined && record.display_name !== null) {
    if (typeof record.display_name !== "string" || record.display_name.length > 128) {
      return c.json({ detail: "invalid display_name" }, 400);
    }
    displayName = record.display_name.trim() || null;
  }

  try {
    const result = await registerDevice(db, c.get("auth").sub, {
      deviceId,
      platform,
      publicKey,
      displayName,
    });
    if (result.status === "invalid_key") return c.json({ detail: "invalid public_key" }, 400);
    if (result.status === "deleted") return c.json({ detail: "account deleted" }, 410);
    if (result.status === "key_revoked") return c.json({ detail: "device_key_revoked" }, 409);
    if (result.status === "key_mismatch") return c.json({ detail: "device_key_mismatch" }, 409);
    if (result.status === "key_in_use") return c.json({ detail: "device_key_in_use" }, 409);
    if (result.status === "revoked") return c.json({ detail: "device_revoked" }, 409);
    if (result.status === "limit") return c.json({ detail: "device_limit_reached" }, 409);
    return c.json(publicDevice(result.device), 200);
  } catch (err) {
    return databaseError(c, err);
  }
}

export async function getDevices(c: Context<AppEnv>): Promise<Response> {
  const db = c.env.DB;
  if (!db) return c.json({ detail: "database unavailable" }, 503);
  try {
    const rows = await listDevices(db, c.get("auth").sub);
    return c.json({ devices: rows.map(publicDevice) });
  } catch (err) {
    return databaseError(c, err);
  }
}

export async function removeDevice(c: Context<AppEnv>): Promise<Response> {
  const db = c.env.DB;
  if (!db) return c.json({ detail: "database unavailable" }, 503);
  try {
    const removed = await deleteDevice(db, c.get("auth").sub, c.req.param("id") ?? "");
    if (!removed) return c.json({ detail: "not found" }, 404);
    return c.body(null, 204);
  } catch (err) {
    return databaseError(c, err);
  }
}

export async function revoke(c: Context<AppEnv>): Promise<Response> {
  const db = c.env.DB;
  if (!db) return c.json({ detail: "database unavailable" }, 503);
  try {
    const row = await revokeDevice(db, c.get("auth").sub, c.req.param("id") ?? "");
    if (!row) return c.json({ detail: "not found" }, 404);
    return c.json(publicDevice(row));
  } catch (err) {
    return databaseError(c, err);
  }
}
