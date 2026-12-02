-- additive：规范化设备公钥的撤销账本，独立于可删除的 devices 登记行。
-- 指纹使用 Rust `hex_encode(DeviceIdentity::ed25519_public_key())` 的小写 64 hex；
-- 不引入新的哈希算法，避免与 Rust/Hub 对端产生协议分歧。
-- 同一 (sub_hash, key_fingerprint) 只保留首次撤销时间；重放幂等。
CREATE TABLE IF NOT EXISTS revoked_device_keys (
  sub_hash TEXT NOT NULL,
  key_fingerprint TEXT NOT NULL,
  revoked_at INTEGER NOT NULL,
  PRIMARY KEY (sub_hash, key_fingerprint)
);

-- 旧数据补清：已经删除的账号不应留下设备元数据或撤销指纹。
DELETE FROM devices WHERE sub_hash IN (SELECT sub_hash FROM deleted_subs);
DELETE FROM revoked_device_keys WHERE sub_hash IN (SELECT sub_hash FROM deleted_subs);

-- 旧数据规范化：合法的 64 位 hex 公钥统一成小写；非该格式的历史行保持原样。
UPDATE devices SET public_key = lower(public_key)
WHERE length(public_key) = 64 AND public_key NOT GLOB '*[^0-9a-fA-F]*';

-- 旧数据补录：历史 revoked 设备在账本里留一条规范化指纹。
-- 旧行即使不是合法 64 hex，也先用 lower(public_key) 留痕；新登记只接受 64 hex。
INSERT OR IGNORE INTO revoked_device_keys (sub_hash, key_fingerprint, revoked_at)
SELECT sub_hash, lower(public_key), revoked_at
FROM devices
WHERE revoked_at IS NOT NULL;
