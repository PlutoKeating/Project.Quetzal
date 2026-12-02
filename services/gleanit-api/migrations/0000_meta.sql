-- GleanIt 云端元数据：账号索引、设备登记、删除墓碑与回执。
-- 只存 sub 的 sha256、设备公钥/ID、签名名册与租约元数据； conscience、长期记忆、聊天、
-- P2P payload 与加密 Packfile 不进入 D1。用户维度一律用 sub_hash，表里没有原始 sub 列。
CREATE TABLE IF NOT EXISTS accounts (
  sub_hash TEXT PRIMARY KEY,
  status TEXT NOT NULL,
  created_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS devices (
  sub_hash TEXT NOT NULL,
  device_id TEXT NOT NULL,
  platform TEXT NOT NULL,
  public_key TEXT NOT NULL,
  display_name TEXT,
  created_at INTEGER NOT NULL,
  last_seen INTEGER NOT NULL,
  revoked_at INTEGER,
  PRIMARY KEY (sub_hash, device_id)
);

-- 账号删除墓碑：认证请求为已删除 sub 返回 410 的唯一来源。
CREATE TABLE IF NOT EXISTS deleted_subs (
  sub_hash TEXT PRIMARY KEY,
  deleted_at INTEGER NOT NULL
);

-- 删除 capability 回执：sub_hash 是凭证；不保存账号名、设备内容或任何正文。
CREATE TABLE IF NOT EXISTS deletion_receipts (
  sub_hash TEXT PRIMARY KEY,
  deleted_at INTEGER NOT NULL,
  kind TEXT NOT NULL,
  state TEXT NOT NULL DEFAULT 'scheduled',
  version INTEGER NOT NULL
);
