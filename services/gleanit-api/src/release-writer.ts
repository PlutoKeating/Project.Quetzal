// A tag has one permanent batch receipt. Its admission generation is a fence:
// after a rotation/withdrawal, an old receipt can acknowledge an active slot,
// but it can never create one. Only channels.json makes bytes public.
import type { Env } from "./config";
import { readCappedBody } from "./http";
import { manifest, readIndex, signedInventory, tag, type Slot } from "./releases";

const root = "writer/v1/";
const createOnly = () => new Headers({ "If-None-Match": "*" });
const encoder = new TextEncoder();
const digest = async (bytes: ArrayBuffer) =>
  Array.from(new Uint8Array(await crypto.subtle.digest("SHA-256", bytes)), x => x.toString(16).padStart(2, "0")).join("");
const textBytes = (s: string) => Uint8Array.from(encoder.encode(s)).buffer;
type File = { name: string; key: string; size: number; sha256: string };
type Plan = { schemaVersion: 1; product: "gleanit"; version: string; sourceCommit: string; runId: string;
  artifactId: string; manifestSha256: string; files: File[] };
type Receipt = { base: number; displaced: string|null; plan: Plan };
type Bindings = Pick<Env, "RELEASES" | "RELEASE_PUBLISH_TOKEN" | "RELEASE_WITHDRAW_TOKEN" | "RELEASE_GC_TOKEN">;
class Refusal extends Error {
  constructor(readonly status: number, detail: string) { super(detail); }
}
function need(v: unknown, code: number, why: string): asserts v { if (!v) throw new Refusal(code, why); }
const ok = (data: unknown, status = 200) => Response.json(data, {status, headers: {"cache-control": "no-store"}});
const validTag = (s: string) => s.length <= 128 && tag.test(s);
const hash = (s: unknown) => typeof s === "string" && /^[0-9a-f]{64}$/.test(s);
const numId = (s: unknown) => typeof s === "string" && /^[1-9][0-9]{0,24}$/.test(s);
const roles = ["linux-desktop-x64.tar.gz", "web.tar.gz", "dsh-bundle.tgz", ...["x64", "arm64"].flatMap(a =>
  [`linux-${a}.tar.gz`, `hub-linux-${a}`, `windows-${a}.zip`, `windows-${a}-Setup.exe`, `windows-${a}-full.nupkg`])];
function planOf(p: Plan, version: string): Plan {
  need(p && p.product === "gleanit" && p.schemaVersion === 1 && p.version === version && hash(p.manifestSha256)
    && typeof p.sourceCommit === "string" && /^[a-f0-9]{40}$/.test(p.sourceCommit) && numId(p.runId) && numId(p.artifactId)
    && Array.isArray(p.files) && p.files.length === 15, 422, "invalid release plan");
  const names = new Set([...roles.map(r => `quetzalcoatl-${version.slice(1)}-${r}`), "SHA256SUMS", "SHA256SUMS.sig"]);
  const files = p.files.map(f => {
    need(f && names.delete(f.name) && f.key === `files/${version}/${f.name}` && Number.isSafeInteger(f.size)
      && f.size > 0 && hash(f.sha256), 422, "invalid release file");
    return { name: f.name, key: f.key, size: f.size, sha256: f.sha256 };
  }).sort((a,b) => a.name < b.name ? -1 : 1);
  return { schemaVersion: 1, product: "gleanit", version, sourceCommit: p.sourceCommit, runId: p.runId,
    artifactId: p.artifactId, manifestSha256: p.manifestSha256, files };
}
async function snapshot(b: R2Bucket) {
  const obj = await b.get("channels.json");
  need(obj, 503, "writer index not initialized");
  const index = await readIndex(obj) as Awaited<ReturnType<typeof readIndex>> & { lastSequence: number };
  need(Number.isSafeInteger(index.lastSequence) && index.lastSequence >= Math.max(index.stable?.sequence ?? 0,
    index.preview?.sequence ?? 0), 503, "writer index needs sequence watermark");
  return {index, etag: obj.etag};
}
async function cut(b: R2Bucket, s: Awaited<ReturnType<typeof snapshot>>, stable: Slot|null, preview: Slot|null, lastSequence: number) {
  const generation = s.index.generation + 1;
  need(Number.isSafeInteger(generation) && Number.isSafeInteger(lastSequence), 503, "counter exhausted");
  const index = {schemaVersion: 1, product: "gleanit", generation, stable, preview, lastSequence};
  need(await b.put("channels.json", JSON.stringify(index), {onlyIf: {etagMatches: s.etag}}), 409, "index changed");
  return ok(index);
}
async function store(b: R2Bucket, file: File, body: ReadableStream | ArrayBuffer) {
  const obj = await b.head(file.key) ?? await b.put(file.key, body, {onlyIf: createOnly(), sha256: file.sha256,
    customMetadata: { owner: "gleanit-release-writer-v1" }}) ?? await b.head(file.key);
  need(obj && obj.size === file.size && obj.checksums.toJSON().sha256 === file.sha256, 409, "immutable object conflict");
}
const receiptKey = (v: string) => `${root}receipts/${v}`;
const blockedKey = (v: string) => `${root}withdrawn/${v}`;
async function receipt(b: R2Bucket, v: string) {
  const obj = await b.get(receiptKey(v));
  need(obj && obj.size <= 32768, 409, "missing release receipt");
  const r = await obj.json<Receipt>();
  need(Number.isSafeInteger(r.base) && r.base > 0, 503, "invalid receipt");
  need(r.displaced === null || (typeof r.displaced === "string" && validTag(r.displaced)), 503, "invalid displaced version");
  return {base: r.base, displaced: r.displaced, plan: planOf(r.plan, v)};
}
async function begin(req: Request, b: R2Bucket, version: string, base: number, displaced: string|null) {
  const raw = await readCappedBody(req, 32768);
  need(raw, 400, "plan required (max 32 KiB)");
  const plan = planOf(JSON.parse(raw), version);
  const sums = req.headers.get("X-Release-Sums"), sig = req.headers.get("X-Release-Signature");
  need(sums && sums.length <= 21848 && sig && sig.length <= 128, 422, "signed inventory required");
  let bytes: ArrayBuffer;
  try { bytes = Uint8Array.from(atob(sums), c => c.charCodeAt(0)).buffer; }
  catch { throw new Refusal(422, "invalid manifest encoding"); }
  const signed = await signedInventory(version, bytes, sig).catch(() => { throw new Refusal(422, "signature or signed inventory invalid"); });
  const sumsFile = plan.files.find(f => f.name === "SHA256SUMS")!, sigFile = plan.files.find(f => f.name === "SHA256SUMS.sig")!;
  const signature = textBytes(sig);
  need(signed.commit === plan.sourceCommit && signed.entries.length === 13 && signed.entries.every(e =>
    plan.files.some(f => f.name === e.name && f.sha256 === e.sha256)) && sumsFile.size === bytes.byteLength &&
    sumsFile.sha256 === plan.manifestSha256 && await digest(bytes) === sumsFile.sha256 &&
    sigFile.size === signature.byteLength && await digest(signature) === sigFile.sha256, 422, "batch does not match signed bytes");
  await b.put(receiptKey(version), JSON.stringify({base, displaced, plan}), {onlyIf: createOnly()});
  const saved = await receipt(b, version);
  need(JSON.stringify(saved.plan) === JSON.stringify(plan), 409, "tag already bound to another batch");
  return {saved, metadata: async () => { await store(b, sumsFile, bytes); await store(b, sigFile, signature); }};
}

// A generation-expired immutable receipt cannot be published again. The only
// transition for a live tag is preview -> stable -> absent, never the reverse.
async function collect(b: R2Bucket, version: string) {
  const r = await receipt(b, version);
  const latest = (await snapshot(b)).index;
  need(![latest.stable, latest.preview].some(slot => slot?.version === version) && r.base < latest.generation,
    409, "retirement not committed");
  const expired = [];
  for (const f of r.plan.files) {
    const obj = await b.head(f.key);
    if (!obj) continue;
    need(obj.customMetadata?.owner === "gleanit-release-writer-v1" && obj.size === f.size &&
      obj.checksums.toJSON().sha256 === f.sha256, 409, "cannot confirm ownership of all expired objects");
    expired.push(f.key);
  }
  if (expired.length) await b.delete(expired);
  return ok({deleted: expired.length});
}

async function dispatch(req: Request, env: Bindings) {
  const m = /^\/api\/distribution\/v1\/writer\/(begin|file|commit|clean|withdraw|gc)\/([^/]+)(?:\/([^/]+))?$/.exec(new URL(req.url).pathname);
  need(m && m[2] && validTag(m[2]) && Boolean(m[3]) === (m[1] === "file"), 404, "unknown writer path");
  const [,op,v,name] = m, version = v!;
  need(req.method === (op === "file" ? "PUT" : "POST"), 405, "wrong method");
  const tokens = [env.RELEASE_PUBLISH_TOKEN, env.RELEASE_WITHDRAW_TOKEN, env.RELEASE_GC_TOKEN];
  const token = tokens[op === "withdraw" ? 1 : op === "gc" ? 2 : 0];
  need(token && /^[A-Za-z0-9_-]{43}$/.test(token) && tokens.filter(t => t === token).length === 1, 503, "writer capability not configured");
  const actual = req.headers.get("Authorization") ?? "", expected = `Bearer ${token}`;
  need(actual.length === expected.length && /^[\x20-\x7e]+$/.test(actual) &&
    crypto.subtle.timingSafeEqual(encoder.encode(actual), encoder.encode(expected)), 401, "invalid writer capability");
  const b = env.RELEASES;
  need(b, 503, "release storage unavailable");
  const s = await snapshot(b), { stable, preview, generation, lastSequence } = s.index;
  const active = [stable, preview].find(slot => slot?.version === version);
  if (op === "withdraw") {
    // Set fence first. A publisher that already read the old fence must race
    // our ETag CAS; retry 409 until both fence AND channel removal are durable.
    const mark = await b.put(blockedKey(version), String(generation), {onlyIf: createOnly()});
    if (!mark && !active) {
      const fence = await b.get(blockedKey(version));
      need(fence && fence.size < 32, 503, "inconsistent withdrawal fence");
      const base = Number(await fence.text());
      need(Number.isSafeInteger(base) && base > 0 && base <= generation, 409, "withdrawal raced index");
      if (base < generation) return ok(s.index);
    }
    return cut(b, s, stable?.version === version ? null : stable, preview?.version === version ? null : preview, lastSequence);
  }
  if (op === "gc") return collect(b, version);
  const blocked = await b.head(blockedKey(version));
  need(!blocked, 409, "tag permanently withdrawn");
  const admission = op === "begin" ? await begin(req, b, version, generation, preview ? stable?.version ?? null : null) : null;
  const r = admission?.saved ?? await receipt(b, version);
  need(active ? active.manifestSha256 === r.plan.manifestSha256 : r.base === generation, 409, "stale batch");
  if (op === "clean") {
    need(active, 409, "batch is not committed");
    return r.displaced ? collect(b, r.displaced) : ok({deleted: 0});
  }
  if (admission) {
    if (active) await manifest(b, active);
    else await admission.metadata();
    return ok({active: !!active, generation});
  }
  if (op === "file") {
    need(!active, 409, "batch already committed");
    const file = r.plan.files.find(f => f.name === name && f.name.startsWith("quetzalcoatl-"));
    need(file && req.body && req.headers.get("Content-Length") === String(file.size), 422, "unknown file or wrong length");
    await store(b, file, req.body);
    return ok({stored: file.name});
  }
  const slot = active ?? {version, sequence: lastSequence + 1, manifestSha256: r.plan.manifestSha256};
  const files = await manifest(b, slot);
  need(files.length === r.plan.files.length && files.every(f => r.plan.files.some(e =>
    e.name === f.name && e.sha256 === f.sha256 && e.size === f.size)), 409, "stored batch differs from receipt");
  if (active) return ok({active: true, generation});
  const nextStable = preview ?? stable;
  if (nextStable) {
    need(!await b.head(blockedKey(nextStable.version)), 409, "pending withdrawal");
    await manifest(b, nextStable);
  }
  return cut(b, s, nextStable, slot, slot.sequence);
}
export async function releaseWriter(req: Request, env: Bindings) {
  try { return await dispatch(req, env); }
  catch (e) {
    if (e instanceof Refusal) return ok({detail: e.message}, e.status);
    return ok({detail: e instanceof SyntaxError ? "invalid JSON" : "release storage or inventory inconsistent"}, e instanceof SyntaxError ? 400 : 503);
  }
}
