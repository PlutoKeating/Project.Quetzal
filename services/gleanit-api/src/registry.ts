import type { Context } from "hono";
import type { AppEnv } from "./app";
import { subHash } from "./causally";
import { MAX_ACTIVE_DEVICES } from "./db";
import { discovery, expireDiscovery } from "./discovery";
import { readCappedBody } from "./http";
import type { Env } from "./config";
import { checkSignature, fields, hex, uint, uuid, verifyEntry, zero } from "./roster";

const json = (body: unknown, status = 200) =>
  Response.json(body, { status, headers: { "Cache-Control": "no-store" } });
const error = (detail: string, status: number) => json({ detail }, status);
interface Head {
  height: number;
  tip: string;
  epoch: number;
  count: number;
  root: string;
}
interface Member {
  key: string;
  xwing: string;
  active: boolean;
}
interface Lease {
  device_id: string;
  witness_epoch: number;
  expires_at: number;
}
const index = (n: number) => n.toString().padStart(16, "0");

export async function registryRoute(c: Context<AppEnv>) {
  const agent = c.req.param("agent");
  if (!uuid(agent)) return error("invalid agent", 400);
  const ns = c.env.DEVICE_REGISTRY;
  if (!ns) return error("registry unavailable", 503);
  const owner = await subHash(c.get("auth").sub);
  const action = new URL(c.req.url).pathname.split("/").at(-1);
  const after = c.req.query("after") ?? "0";
  if (!/^\d{1,16}$/.test(after) || !uint(Number(after))) return error("invalid cursor", 400);
  // Construct an internal request; never forward caller-supplied headers or dispatch paths.
  const body = c.req.method === "POST" ? await readCappedBody(c.req.raw, 4096) : undefined;
  if (body === null) return error("request too large", 413);
  return ns
    .get(ns.idFromName(owner))
    .fetch(`https://registry/${owner}/${agent}/${action}?after=${after}`, { method: c.req.method, body });
}

/** One serialized metadata writer per account, separate immutable chain and fence per agent. */
export class DeviceRegistry {
  constructor(
    private readonly state: DurableObjectState,
    private readonly env: Env,
  ) {}

  fetch(req: Request): Promise<Response> {
    return this.state.blockConcurrencyWhile(async () => {
      try {
        return await this.handle(req);
      } catch {
        return error("registry unavailable", 503);
      }
    });
  }

  alarm(): Promise<void> {
    return this.state.blockConcurrencyWhile(() => expireDiscovery(this.state.storage));
  }

  private async handle(req: Request): Promise<Response> {
    const store = this.state.storage;
    const url = new URL(req.url);
    if (url.pathname === "/purge" && req.method === "DELETE") {
      await store.deleteAlarm();
      await store.deleteAll();
      return new Response(null, { status: 204 });
    }
    const [, owner, agent, action] = url.pathname.split("/");
    if (!hex(owner, 32) || !uuid(agent)) return error("invalid registry address", 400);
    // Must be INSIDE the same serialization gate as purge, including after eviction.
    if (!this.env.DB) return error("deletion state unavailable", 503);
    const pin = await this.env.DB.prepare(
      `SELECT root_key FROM registry_anchors WHERE sub_hash=? AND agent_id=?
      AND NOT EXISTS(SELECT 1 FROM deleted_subs WHERE sub_hash=?)`,
    )
      .bind(owner, agent, owner)
      .first<{ root_key: string }>();
    if (!pin) return error("independent anchor required", 403);
    const prefix = `${agent}:`;
    const headKey = prefix + "head";
    const head = (await store.get<Head>(headKey)) ?? {
      height: 0,
      tip: zero,
      epoch: 1,
      count: 0,
      root: pin.root_key,
    };
    if (head.root !== pin.root_key) return error("root mismatch", 409);
    if (req.method === "GET" && action === "roster") {
      const after = Number(url.searchParams.get("after") ?? 0);
      const log = prefix + "log:";
      const entries = await store.list({ prefix: log, startAfter: log + index(after), limit: 64 });
      const fence = await store.get<Lease>(prefix + "lease");
      return json({
        height: head.height,
        tip: head.tip,
        witness_epoch: fence?.witness_epoch ?? 0,
        entries: [...entries.values()],
        freshness: "global_latest_unknown",
      });
    }
    if (req.method !== "POST") return error("not found", 404);
    let body: unknown;
    try {
      body = await req.json();
    } catch {
      return error("invalid JSON", 400);
    }
    if (action === "discovery" || action === "rendezvous")
      return discovery(store, owner, agent, head.tip, action, body);
    if (action === "roster") {
      const e = verifyEntry(body, owner, agent, head.root);
      if (!e) return error("invalid signed entry", 400);
      if (e.height !== head.height + 1 || e.parent !== head.tip)
        return error("stale or forked checkpoint", 409);
      const memberKey = prefix + "member:" + e.device_id;
      const member = await store.get<Member>(memberKey);
      const add = e.op === "add_device";
      if (e.epoch !== head.epoch + (add ? 0 : 1)) return error("invalid epoch", 409);
      if (add && head.count >= MAX_ACTIVE_DEVICES) return error("device_limit_reached", 409);
      const keyIndex = prefix + "key:" + e.key;
      if (
        add
          ? member || (await store.get(keyIndex))
          : !member?.active ||
            member.key !== e.key ||
            member.xwing !== e.xwing_pubkey_blake3 ||
            head.count <= 1
      )
        return error("invalid member transition", 409);
      await store.put({
        [headKey]: {
          root: head.root,
          height: e.height,
          epoch: e.epoch,
          tip: e.tip,
          count: head.count + (add ? 1 : -1),
        },
        [prefix + "log:" + index(e.height)]: body,
        [memberKey]: { key: e.key, xwing: e.xwing_pubkey_blake3, active: add },
        [keyIndex]: true,
      });
      return json({ height: e.height, tip: e.tip, freshness: "global_latest_unknown" });
    }
    if (action !== "lease") return error("not found", 404);
    if (!fields(body, "device_id", "tip", "expected_witness", "expires_at", "signature"))
      return error("invalid proof", 400);
    const { device_id, tip, expected_witness, expires_at, signature } = body;
    if (
      !uuid(device_id) ||
      !hex(tip, 32) ||
      !uint(expected_witness) ||
      !uint(expires_at) ||
      !hex(signature, 64)
    )
      return error("invalid proof", 400);
    const member = await store.get<Member>(prefix + "member:" + device_id);
    const msg = ["gleanit/lease/v1", owner, agent, device_id, tip, expected_witness, expires_at].join(":");
    if (!member?.active || !checkSignature(signature, new TextEncoder().encode(msg), member.key))
      return error("active device proof required", 403);
    const leaseKey = prefix + "lease";
    const lease = await store.get<Lease>(leaseKey);
    const now = Date.now();
    if (
      head.tip !== tip ||
      expires_at <= now ||
      expires_at > now + 30_000 ||
      expected_witness !== (lease?.witness_epoch ?? 0) ||
      !uint(expected_witness + 1)
    )
      return error("stale proof", 409);
    if (lease && lease.expires_at > now && (lease.device_id !== device_id || expires_at < lease.expires_at))
      return error("lease held", 409);
    const next = { device_id, witness_epoch: expected_witness + 1, expires_at };
    await store.put(leaseKey, next);
    return json({ ...next, tip, witness_at: now, freshness: "witness_local_only" });
  }
}
