import { ed25519 } from "@noble/curves/ed25519";
import { blake3 } from "@noble/hashes/blake3";
import { sha256 } from "@noble/hashes/sha2";
import { bytesToHex, hexToBytes, utf8ToBytes } from "@noble/hashes/utils";

export const zero = "0".repeat(64);
export const uuid = (s: unknown): s is string =>
  typeof s === "string" && s.length === 36 && /^[0-9a-f]{8}-(?:[0-9a-f]{4}-){3}[0-9a-f]{12}$/.test(s);
export const hex = (s: unknown, bytes: number): s is string =>
  typeof s === "string" && s.length === bytes * 2 && !/[^0-9a-f]/.test(s);
export const uint = (n: unknown): n is number => typeof n === "number" && Number.isSafeInteger(n) && n >= 0;
export function fields(v: unknown, ...keys: string[]): v is Record<string, unknown> {
  return (
    typeof v === "object" &&
    v !== null &&
    !Array.isArray(v) &&
    Object.keys(v).length === keys.length &&
    keys.every((k) => Object.hasOwn(v, k))
  );
}
const bytes = (v: unknown, len: number): v is number[] =>
  Array.isArray(v) && v.length === len && v.every((n) => uint(n) && n <= 255);

export function checkSignature(sig: string, msg: Uint8Array, key: string): boolean {
  return hex(sig, 64) && hex(key, 32) && ed25519.verify(sig, msg, key, { zip215: false });
}

/** Decode the existing Rust serde shape. No extra fields survive this boundary. */
export function verifyEntry(raw: unknown, sub: string, agent: string, root: string) {
  if (!fields(raw, "height", "parent", "signature", "change")) return null;
  const { height, parent, signature, change } = raw;
  if (
    !uint(height) ||
    height === 0 ||
    !hex(parent, 32) ||
    !hex(signature, 64) ||
    !fields(
      change,
      "agent_id",
      "device_id",
      "ed25519_pubkey",
      "epoch",
      "op",
      "xwing_pubkey_blake3",
      "root_signature",
    )
  )
    return null;
  const { agent_id, device_id, ed25519_pubkey, epoch, op, xwing_pubkey_blake3, root_signature } = change;
  if (
    !uuid(agent_id) ||
    agent_id !== agent ||
    !uuid(device_id) ||
    !uint(epoch) ||
    epoch < 1 ||
    (op !== "add_device" && op !== "revoke_device") ||
    !hex(xwing_pubkey_blake3, 32) ||
    !bytes(ed25519_pubkey, 32) ||
    !bytes(root_signature, 64)
  )
    return null;
  const key = bytesToHex(Uint8Array.from(ed25519_pubkey));
  try {
    if (ed25519.Point.fromHex(key, false).isSmallOrder()) return null;
  } catch {
    return null;
  }
  const sig = bytesToHex(Uint8Array.from(root_signature));
  const canonical = JSON.stringify({
    agent_id,
    device_id,
    ed25519_pubkey: key,
    epoch,
    op,
    xwing_pubkey_blake3,
  });
  const digest = blake3(utf8ToBytes(canonical), { context: "quetzalcoatl/v2/root-membership-v1" });
  if (
    !checkSignature(sig, digest, root) ||
    !checkSignature(
      signature,
      utf8ToBytes(["gleanit/roster/v1", sub, agent, height, parent, sig].join(":")),
      root,
    )
  )
    return null;
  return {
    height,
    parent,
    epoch,
    op,
    device_id,
    key,
    xwing_pubkey_blake3,
    tip: bytesToHex(sha256(hexToBytes(signature))),
  };
}
