// 设备公钥格式与 Rust 对端一致：`DeviceIdentity::ed25519_public_key()` 32 字节，
// Hub 用 `device_ed25519_pubkey_hex` 传递，即 64 位 hex。这里只做规范化，不做签名验证，
// 也不把公钥登记当成设备信任。
import { describe, expect, it } from "vitest";
import { normalizeDevicePublicKey } from "../src/device-key";
import { keyFor } from "./helpers/keys";

describe("normalizeDevicePublicKey", () => {
  it("接受 64 位 hex 并统一成小写", () => {
    const key = keyFor("upper");
    expect(normalizeDevicePublicKey(key.toUpperCase())).toEqual({
      publicKey: key,
      fingerprint: key,
    });
    expect(normalizeDevicePublicKey(`  ${key}  `)).toEqual({ publicKey: key, fingerprint: key });
  });

  it("拒绝非实际格式：前缀、长度错误、非 hex", () => {
    const key = keyFor("x");
    for (const value of [
      `ed25519:${key}`,
      `0x${key}`,
      key.slice(2),
      `${key}00`,
      "z".repeat(64),
      "",
      null,
      123,
    ]) {
      expect(normalizeDevicePublicKey(value), String(value)).toBeNull();
    }
  });
});
