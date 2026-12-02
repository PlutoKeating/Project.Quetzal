// D1 元数据：账号索引、设备登记、删除墓碑与回执。
// 只放索引与元数据，不放设备 payload、记忆、聊天或任何正文；用户维度一律写 sub_hash。
import { isDeleted, subHash } from "./causally";
import { normalizeDevicePublicKey } from "./device-key";

export type MetaDb = Pick<D1Database, "prepare" | "batch">;

export class MetaError extends Error {
  constructor(message: string) {
    super(message);
    this.name = "MetaError";
  }
}

export interface AccountRow {
  sub_hash: string;
  status: string;
  created_at: number;
}

export interface DeviceRow {
  sub_hash: string;
  device_id: string;
  platform: string;
  public_key: string;
  display_name: string | null;
  created_at: number;
  last_seen: number;
  revoked_at: number | null;
}

export const MAX_ACTIVE_DEVICES = 16;

const hashed = async (sub: string): Promise<string> => {
  if (!sub) throw new MetaError("sub is required");
  return subHash(sub);
};

/**
 * 首访建账号（幂等）：同一 sub 重复调用不新建、不改 created_at。
 * 墓碑存在时不再创建新账号行；返回 null，调用方按删除处理。
 */
export async function ensureAccount(db: MetaDb, sub: string, now = Date.now()): Promise<AccountRow | null> {
  const hash = await hashed(sub);
  await db
    .prepare(
      `INSERT OR IGNORE INTO accounts (sub_hash, status, created_at)
       SELECT ?, 'active', ?
       WHERE NOT EXISTS (SELECT 1 FROM deleted_subs WHERE sub_hash = ?)`,
    )
    .bind(hash, now, hash)
    .run();
  // 账号行可能已存在；墓碑一旦存在，即使状态尚未更新也不再返回账号。
  return db
    .prepare(
      `SELECT sub_hash, status, created_at FROM accounts
       WHERE sub_hash = ? AND NOT EXISTS (SELECT 1 FROM deleted_subs WHERE sub_hash = ?)`,
    )
    .bind(hash, hash)
    .first<AccountRow>();
}

/**
 * 账号删除事件：同一个 D1 batch 清掉该 sub 的全部设备元数据（公钥/显示名/平台），
 * 写最小墓碑和 pending 回执，之后才准清 DO，最后单独提交 complete。
 * 重复推送保持首次删除时间，且会再次清掉墓碑后新增的设备行。
 */
export async function recordDeletion(
  db: MetaDb,
  sub: string,
  registry: DurableObjectNamespace | undefined,
  now = Date.now(),
): Promise<{ subHash: string; state: "complete" }> {
  const hash = await hashed(sub);
  await db.batch([
    db.prepare("DELETE FROM devices WHERE sub_hash = ?").bind(hash),
    db.prepare("DELETE FROM revoked_device_keys WHERE sub_hash = ?").bind(hash),
    db.prepare("DELETE FROM registry_anchors WHERE sub_hash = ?").bind(hash),
    db.prepare("INSERT OR IGNORE INTO deleted_subs (sub_hash, deleted_at) VALUES (?, ?)").bind(hash, now),
    db
      .prepare(
        `INSERT INTO deletion_receipts (sub_hash, deleted_at, kind, state, version)
         VALUES (?, ?, 'account_purged', 'pending', 1)
         ON CONFLICT(sub_hash) DO UPDATE SET
           kind = 'account_purged',
           state = 'pending',
           version = MAX(deletion_receipts.version, excluded.version),
           deleted_at = MIN(deletion_receipts.deleted_at, excluded.deleted_at)`,
      )
      .bind(hash, now),
    db.prepare("UPDATE accounts SET status = 'deleted' WHERE sub_hash = ?").bind(hash),
  ]);
  if (!registry) throw new MetaError('registry unavailable');
  const purged = await registry.get(registry.idFromName(hash)).fetch('https://registry/purge', { method: 'DELETE' });
  if (purged.status !== 204) throw new MetaError('registry purge incomplete');
  await db.prepare("UPDATE deletion_receipts SET state='complete' WHERE sub_hash=?").bind(hash).run();
  return { subHash: hash, state: "complete" };
}

export interface DeviceInput {
  deviceId: string;
  platform: string;
  publicKey: string;
  displayName?: string | null;
  now?: number;
}

export type DeviceRegistration =
  | { status: "ok"; device: DeviceRow }
  | { status: "invalid_key" }
  | { status: "deleted" }
  | { status: "key_revoked" }
  | { status: "key_mismatch" }
  | { status: "key_in_use" }
  | { status: "revoked" }
  | { status: "limit" };

/**
 * 设备登记（幂等）：同一 (sub_hash, device_id) 只允许更新平台/显示名/最后在线，不能换公钥。
 * 单条 SQL 同时检查，避免先查后写：
 *   1. 该 sub 没有删除墓碑（并发删除后不能重建元数据）；
 *   2. 规范化公钥不在撤销账本（撤销独立于可删除登记行，改 device_id 也不能重登）；
 *   3. 同一把活跃公钥不能挂到另一个 device_id；
 *   4. 活跃设备上限 16（计数排除当前设备本身，满额时更新已有活跃设备仍放行）；
 *   5. 同 device_id 的现有行必须仍是同一把公钥，且没有撤销。
 */
export async function registerDevice(db: MetaDb, sub: string, device: DeviceInput): Promise<DeviceRegistration> {
  const normalized = normalizeDevicePublicKey(device.publicKey);
  if (!normalized) return { status: "invalid_key" };
  const hash = await hashed(sub);
  const now = device.now ?? Date.now();
  const publicKey = normalized.publicKey;
  const fingerprint = normalized.fingerprint;
  const result = await db
    .prepare(
      `INSERT INTO devices (sub_hash, device_id, platform, public_key, display_name, created_at, last_seen, revoked_at)
       SELECT ?, ?, ?, ?, ?, ?, ?, NULL
       WHERE NOT EXISTS (SELECT 1 FROM deleted_subs WHERE sub_hash = ?)
         AND NOT EXISTS (
           SELECT 1 FROM revoked_device_keys WHERE sub_hash = ? AND key_fingerprint = ?
         )
         AND NOT EXISTS (
           SELECT 1 FROM devices WHERE sub_hash = ? AND public_key = ? AND device_id <> ?
         )
         AND (
           SELECT COUNT(*) FROM devices
           WHERE sub_hash = ? AND revoked_at IS NULL AND device_id <> ?
         ) < ?
         AND COALESCE(
           (SELECT public_key FROM devices WHERE sub_hash = ? AND device_id = ?),
           ?
         ) = ?
         AND (
           SELECT revoked_at FROM devices WHERE sub_hash = ? AND device_id = ?
         ) IS NULL
       ON CONFLICT(sub_hash, device_id) DO UPDATE SET
         platform = excluded.platform,
         display_name = excluded.display_name,
         last_seen = excluded.last_seen`,
    )
    .bind(
      hash,
      device.deviceId,
      device.platform,
      publicKey,
      device.displayName ?? null,
      now,
      now,
      hash,
      hash,
      fingerprint,
      hash,
      publicKey,
      device.deviceId,
      hash,
      device.deviceId,
      MAX_ACTIVE_DEVICES,
      hash,
      device.deviceId,
      publicKey,
      publicKey,
      hash,
      device.deviceId,
    )
    .run();
  if (Number(result.meta.changes) === 0) {
    if (await isDeleted(db, sub)) return { status: "deleted" };
    if (await isKeyRevoked(db, sub, fingerprint)) return { status: "key_revoked" };
    const existing = await getDevice(db, sub, device.deviceId);
    if (existing && existing.public_key !== publicKey) return { status: "key_mismatch" };
    if (existing?.revoked_at != null) return { status: "revoked" };
    const inUse = await db
      .prepare(
        "SELECT 1 AS x FROM devices WHERE sub_hash = ? AND public_key = ? AND device_id <> ?",
      )
      .bind(hash, publicKey, device.deviceId)
      .first();
    if (inUse) return { status: "key_in_use" };
    return { status: "limit" };
  }
  const row = await getDevice(db, sub, device.deviceId);
  return row ? { status: "ok", device: row } : { status: "limit" };
}

/** 撤销账本按 (sub_hash, 规范化指纹) 查；不依赖 devices 行是否还在。 */
export async function isKeyRevoked(db: MetaDb, sub: string, fingerprint: string): Promise<boolean> {
  const hash = await hashed(sub);
  const row = await db
    .prepare("SELECT 1 AS x FROM revoked_device_keys WHERE sub_hash = ? AND key_fingerprint = ?")
    .bind(hash, fingerprint)
    .first();
  return row !== null;
}

export async function getDevice(db: MetaDb, sub: string, deviceId: string): Promise<DeviceRow | null> {
  const hash = await hashed(sub);
  return db
    .prepare(
      `SELECT sub_hash, device_id, platform, public_key, display_name, created_at, last_seen, revoked_at
       FROM devices WHERE sub_hash = ? AND device_id = ?`,
    )
    .bind(hash, deviceId)
    .first<DeviceRow>();
}

/** 只列活跃设备；已撤销的设备不再出现在名册里。 */
export async function listDevices(db: MetaDb, sub: string): Promise<DeviceRow[]> {
  const hash = await hashed(sub);
  const rows = await db
    .prepare(
      `SELECT sub_hash, device_id, platform, public_key, display_name, created_at, last_seen, revoked_at
       FROM devices WHERE sub_hash = ? AND revoked_at IS NULL
       ORDER BY created_at, device_id`,
    )
    .bind(hash)
    .all<DeviceRow>();
  return rows.results;
}

/** 删除本账号的设备；其他 sub 的同名设备不受影响。返回是否确有该行。 */
export async function deleteDevice(db: MetaDb, sub: string, deviceId: string): Promise<boolean> {
  const hash = await hashed(sub);
  const result = await db
    .prepare("DELETE FROM devices WHERE sub_hash = ? AND device_id = ?")
    .bind(hash, deviceId)
    .run();
  return Number(result.meta.changes) > 0;
}

/**
 * 撤销设备（幂等）：同一个 batch 里标记设备行，并把规范化公钥写入独立撤销账本。
 * 账本保留首次撤销时间；之后删除设备行也不会清除撤销。
 */
export async function revokeDevice(db: MetaDb, sub: string, deviceId: string, now = Date.now()): Promise<DeviceRow | null> {
  const hash = await hashed(sub);
  const [updated] = await db.batch([
    db
      .prepare(
        `UPDATE devices SET revoked_at = COALESCE(revoked_at, ?), last_seen = ?
         WHERE sub_hash = ? AND device_id = ?`,
      )
      .bind(now, now, hash, deviceId),
    db
      .prepare(
        `INSERT OR IGNORE INTO revoked_device_keys (sub_hash, key_fingerprint, revoked_at)
         SELECT sub_hash, lower(public_key), ?
         FROM devices WHERE sub_hash = ? AND device_id = ?`,
      )
      .bind(now, hash, deviceId),
  ]);
  if (Number(updated?.meta.changes ?? 0) === 0) return null;
  return getDevice(db, sub, deviceId);
}
