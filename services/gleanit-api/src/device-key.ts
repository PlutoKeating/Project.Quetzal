// 规范化设备公钥：核对 Rust 后确认实际格式是 Ed25519 32 字节公钥的十六进制编码。
// 这里只接受 64 位 hex（大小写均可），统一成小写；不引入新的哈希算法。
// X-Wing 公钥与完整 DevicePublicRecord 不在本切片，见 README「尚未实现」。
const HEX64 = /^[0-9a-fA-F]{64}$/;

export interface NormalizedDeviceKey {
  /** Rust `hex_encode(ed25519_public_key)` 的规范形式（小写 64 hex）。 */
  publicKey: string;
  /** 撤销账本键；本切片与规范化公钥同值，避免未与 Rust 对端约定的新哈希。 */
  fingerprint: string;
}

export function normalizeDevicePublicKey(value: unknown): NormalizedDeviceKey | null {
  if (typeof value !== "string") return null;
  const trimmed = value.trim();
  if (!HEX64.test(trimmed)) return null;
  const publicKey = trimmed.toLowerCase();
  return { publicKey, fingerprint: publicKey };
}
