// 测试用设备公钥：与 Rust `hex_encode(DeviceIdentity::ed25519_public_key())` 相同的 64 位小写 hex。
import { createHash } from "node:crypto";

export const keyFor = (label: string): string => createHash("sha256").update(`gleanit-test-key:${label}`).digest("hex");
