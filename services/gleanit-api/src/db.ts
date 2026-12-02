// D1 元数据：账号索引、设备登记、删除墓碑与回执。
// 只放索引与元数据，不放设备 payload、记忆、聊天或任何正文；用户维度一律写 sub_hash。
import { isDeleted, subHash } from "./causally";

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
 * 写最小墓碑，并把 capability 回执推进到 complete。全部提交成功才返回；
 * 重复推送保持首次删除时间，且会再次清掉墓碑后新增的设备行。
 */
export async function recordDeletion(
  db: MetaDb,
  sub: string,
  now = Date.now(),
): Promise<{ subHash: string; state: "complete" }> {
  const hash = await hashed(sub);
  await db.batch([
    db.prepare("DELETE FROM devices WHERE sub_hash = ?").bind(hash),
    db.prepare("INSERT OR IGNORE INTO deleted_subs (sub_hash, deleted_at) VALUES (?, ?)").bind(hash, now),
    db
      .prepare(
        `INSERT INTO deletion_receipts (sub_hash, deleted_at, kind, state, version)
         VALUES (?, ?, 'account_purged', 'complete', 1)
         ON CONFLICT(sub_hash) DO UPDATE SET
           kind = 'account_purged',
           state = 'complete',
           version = MAX(deletion_receipts.version, excluded.version),
           deleted_at = MIN(deletion_receipts.deleted_at, excluded.deleted_at)`,
      )
      .bind(hash, now),
    db.prepare("UPDATE accounts SET status = 'deleted' WHERE sub_hash = ?").bind(hash),
  ]);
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
  | { status: "deleted" }
  | { status: "revoked" }
  | { status: "limit" };

/**
 * 设备登记（幂等）：同一 (sub_hash, device_id) 更新平台、公钥与显示名。
 * 单条 SQL 同时检查三件事，避免先查后写：
 *   1. 该 sub 没有删除墓碑（并发删除后不能重建元数据）；
 *   2. 该设备没有被撤销（撤销保留公钥/显示名，重登记不能复活）；
 *   3. 活跃设备上限 16（计数排除当前设备本身，满额时更新已有活跃设备仍放行）。
 */
export async function registerDevice(db: MetaDb, sub: string, device: DeviceInput): Promise<DeviceRegistration> {
  const hash = await hashed(sub);
  const now = device.now ?? Date.now();
  const result = await db
    .prepare(
      `INSERT INTO devices (sub_hash, device_id, platform, public_key, display_name, created_at, last_seen, revoked_at)
       SELECT ?, ?, ?, ?, ?, ?, ?, NULL
       WHERE NOT EXISTS (SELECT 1 FROM deleted_subs WHERE sub_hash = ?)
         AND (
           SELECT COUNT(*) FROM devices
           WHERE sub_hash = ? AND revoked_at IS NULL AND device_id <> ?
         ) < ?
         AND (
           SELECT revoked_at FROM devices WHERE sub_hash = ? AND device_id = ?
         ) IS NULL
       ON CONFLICT(sub_hash, device_id) DO UPDATE SET
         platform = excluded.platform,
         public_key = excluded.public_key,
         display_name = excluded.display_name,
         last_seen = excluded.last_seen,
         revoked_at = NULL`,
    )
    .bind(
      hash,
      device.deviceId,
      device.platform,
      device.publicKey,
      device.displayName ?? null,
      now,
      now,
      hash,
      hash,
      device.deviceId,
      MAX_ACTIVE_DEVICES,
      hash,
      device.deviceId,
    )
    .run();
  if (Number(result.meta.changes) === 0) {
    if (await isDeleted(db, sub)) return { status: "deleted" };
    const existing = await getDevice(db, sub, device.deviceId);
    if (existing?.revoked_at != null) return { status: "revoked" };
    return { status: "limit" };
  }
  const row = await getDevice(db, sub, device.deviceId);
  return row ? { status: "ok", device: row } : { status: "limit" };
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

/** 撤销设备（幂等）：保留首次撤销时间；行不存在返回 null。 */
export async function revokeDevice(db: MetaDb, sub: string, deviceId: string, now = Date.now()): Promise<DeviceRow | null> {
  const hash = await hashed(sub);
  const result = await db
    .prepare(
      `UPDATE devices SET revoked_at = COALESCE(revoked_at, ?), last_seen = ?
       WHERE sub_hash = ? AND device_id = ?`,
    )
    .bind(now, now, hash, deviceId)
    .run();
  if (Number(result.meta.changes) === 0) return null;
  return getDevice(db, sub, deviceId);
}
