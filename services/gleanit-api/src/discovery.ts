// Invoked only inside DeviceRegistry's account serialization and anchor/tombstone gate.
import { checkSignature, fields, hex, uint, uuid } from "./roster";

const SLOT = 10_000,
  TTL = 60_000;
const reply = (data: unknown, status = 200) =>
  Response.json(data, { status, headers: { "Cache-Control": "no-store" } });
const invalid = () => reply({ detail: "invalid discovery metadata" }, 400);
const stale = () => reply({ detail: "refresh discovery metadata" }, 409);
const denied = () => reply({ detail: "active device proof required" }, 403);
const message = (...parts: unknown[]) => new TextEncoder().encode(JSON.stringify(parts));

function socket(s: unknown): s is string {
  if (typeof s !== "string" || s.length > 64) return false;
  const m = /^(?:\[([0-9a-f:.]+)\]|([0-9.]+)):([1-9]\d{0,4})$/.exec(s);
  if (!m || m[0] !== s || Number(m[3]) > 65535) return false;
  if (m[1]) {
    const url = URL.parse(`https://[${m[1]}]`);
    return !!url && !/^\[(?:::1?\]|::ffff:|ff|fe[89ab])/.test(url.hostname);
  }
  const octets = m[2]!.split(".");
  const first = Number(octets[0]);
  return (
    octets.length === 4 &&
    first > 0 &&
    first !== 127 &&
    first < 224 &&
    octets.every((o) => String(Number(o)) === o && Number(o) <= 255)
  );
}

interface Timed {
  expires: number;
}
const ttlKey = (key: string, t: number) => `ttl:${String(t).padStart(16, "0")}:${key}`;

async function save<T extends Timed>(store: DurableObjectStorage, key: string, data: T, previous?: T) {
  await store.transaction(async (tx) => {
    if (previous) await tx.delete(ttlKey(key, previous.expires));
    await tx.put({ [key]: data, [ttlKey(key, data.expires)]: key });
    const alarm = await tx.getAlarm();
    if (alarm === null || alarm > data.expires) await tx.setAlarm(data.expires);
  });
}

// Bounded alarm work; reschedule the earliest remaining entry, including a due backlog.
export async function expireDiscovery(store: DurableObjectStorage) {
  await store.transaction(async (tx) => {
    const due = await tx.list<string>({ prefix: "ttl:", end: ttlKey("", Date.now() + 1), limit: 48 });
    if (due.size) await tx.delete([...due.keys(), ...due.values()]);
    const [next] = (await tx.list({ prefix: "ttl:", limit: 1 })).keys();
    if (next) await tx.setAlarm(Number(next.slice(4, 20)));
  });
}

interface Presence {
  device_id: string;
  tip: string;
  issued_at: number;
  nonce: string;
  candidates: string[];
  nat: string;
  relay: boolean;
  signature: string;
}
interface Advertisement extends Timed {
  proof: Presence;
}
interface Round extends Timed {
  slot: number;
  nonce: string;
  signatures: string[];
}

export async function discovery(
  store: DurableObjectStorage,
  owner: string,
  agent: string,
  head: string,
  action: "discovery" | "rendezvous",
  body: unknown,
) {
  const presence = action === "discovery";
  if (
    !fields(
      body,
      "device_id",
      "tip",
      "nonce",
      "signature",
      ...(presence ? ["issued_at", "candidates", "nat", "relay"] : ["peer", "slot"]),
    )
  )
    return invalid();
  const { device_id, tip, nonce, signature } = body;
  if (
    !uuid(device_id) ||
    !hex(tip, 32) ||
    !uuid(nonce) ||
    nonce[14] !== "4" ||
    !"89ab".includes(nonce[19]!) ||
    !hex(signature, 64)
  )
    return invalid();
  const member = (id: string) => store.get<{ active: boolean; key: string }>(`${agent}:member:${id}`);
  const key = (id: string) => `${agent}:presence:${id}`;
  const signer = await member(device_id);
  if (!signer?.active) return denied();
  const now = Date.now();
  if (presence) {
    const { issued_at, candidates, nat, relay } = body;
    if (
      !uint(issued_at) ||
      typeof relay !== "boolean" ||
      typeof nat !== "string" ||
      !["unknown", "open", "cone", "symmetric"].includes(nat) ||
      !Array.isArray(candidates) ||
      candidates.length > 8 ||
      !candidates.every(socket) ||
      new Set(candidates).size !== candidates.length
    )
      return invalid();
    if (
      !checkSignature(
        signature,
        message(
          "gleanit/presence/v1",
          owner,
          agent,
          device_id,
          tip,
          issued_at,
          nonce,
          candidates,
          nat,
          relay,
        ),
        signer.key,
      )
    )
      return denied();
    if (tip !== head || issued_at > now + 2000 || issued_at + TTL <= now) return stale();
    const previous = await store.get<Advertisement>(key(device_id));
    if (previous?.proof.signature !== signature) {
      if (previous && (previous.proof.issued_at >= issued_at || previous.proof.nonce === nonce))
        return stale();
      const proof: Presence = { device_id, tip, issued_at, nonce, candidates, nat, relay, signature };
      await save(
        store,
        key(device_id),
        { proof, expires: issued_at + TTL } satisfies Advertisement,
        previous,
      );
    }
    return reply({ nonce, expires_at: issued_at + TTL });
  }

  const { peer, slot } = body;
  if (!uuid(peer) || peer === device_id || !uint(slot)) return invalid();
  if (
    !checkSignature(
      signature,
      message("gleanit/meet/v1", owner, agent, device_id, peer, tip, slot, nonce),
      signer.key,
    ) ||
    !(await member(peer))?.active
  )
    return denied();
  if (tip !== head || slot !== Math.floor(now / SLOT)) return stale();
  const ids = [device_id, peer].sort();
  const members: Presence[] = [];
  const punch_at = (slot + 1) * SLOT;
  for (const id of ids) {
    const ad = await store.get<Advertisement>(key(id));
    if (
      !ad ||
      ad.expires <= punch_at ||
      ad.proof.tip !== head ||
      (id === device_id && ad.proof.nonce !== nonce)
    )
      return stale();
    members.push(ad.proof);
  }
  const pair = `${agent}:pair:${ids.join(":")}`;
  let round = await store.get<Round>(pair);
  const signatures = members.map((m) => m.signature);
  if (round?.slot === slot) {
    if (!round.signatures.every((s, i) => s === signatures[i])) return stale();
  } else {
    const next = { slot, expires: punch_at, nonce: crypto.randomUUID(), signatures };
    await save(store, pair, next, round);
    round = next;
  }
  return reply({ slot, punch_at, handshake_nonce: round.nonce, members });
}
