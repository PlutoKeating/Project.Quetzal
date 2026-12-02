-- 0002：修正旧 0001 的撤销时间与活跃别名。
--
-- 旧 0001 把同一 (sub_hash, 规范化公钥) 的账本时间写成任意一条 revoked 设备行的时间，
-- 且不会处理同账号同钥的活跃别名。这里：
--   1. 合并账本与所有 revoked 设备行，取最早撤销时间；
--   2. 把同账号同规范化公钥的活跃别名标为已撤销（只改 revoked_at，不删除任何设备元数据）。
-- 所有条件都带 sub_hash：另一账号即使使用同一把公钥也不会被影响。
-- 重复执行幂等。
INSERT INTO revoked_device_keys (sub_hash, key_fingerprint, revoked_at)
SELECT sub_hash, lower(public_key), MIN(revoked_at)
FROM devices
WHERE revoked_at IS NOT NULL
GROUP BY sub_hash, lower(public_key)
ON CONFLICT(sub_hash, key_fingerprint) DO UPDATE SET
  revoked_at = MIN(revoked_device_keys.revoked_at, excluded.revoked_at);

UPDATE devices
SET revoked_at = (
  SELECT r.revoked_at
  FROM revoked_device_keys r
  WHERE r.sub_hash = devices.sub_hash
    AND r.key_fingerprint = lower(devices.public_key)
)
WHERE devices.revoked_at IS NULL
  AND EXISTS (
    SELECT 1
    FROM revoked_device_keys r
    WHERE r.sub_hash = devices.sub_hash
      AND r.key_fingerprint = lower(devices.public_key)
  );
