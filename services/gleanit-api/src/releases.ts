// The private index authorizes slots. Signed SHA256SUMS authorizes every filename
// and digest. R2 verifies SHA-256 on PUT and returns it even for partial reads.
const ORIGIN = "https://gleanit.plutokeating.beer";
const PUBLIC_KEY = "QbWLzC1yhOWroLTHtHiAAvVWq1UtWDiQP--D9wHaLU8";
const CHANNELS = ["stable", "preview"] as const;
type Channel = (typeof CHANNELS)[number];
export type Slot = { version: string; sequence: number; manifestSha256: string };
const id = "(?:0|[1-9]\\d*|[0-9A-Za-z-]*[A-Za-z-][0-9A-Za-z-]*)";
export const tag = new RegExp(`^v(?:0|[1-9]\\d*)(?:\\.(?:0|[1-9]\\d*)){2}(?:-${id}(?:\\.${id})*)?$`);
const hex = /^[a-f0-9]{64}$/;
// Packaging workflow's file roles. Match the entire suffix after the exact
// version so a signed prerelease filename cannot masquerade as a GA file.
const role =
  /^(?:linux-(?:x64|arm64)|linux-desktop-x64|web|macos-(?:x64|arm64))\.tar\.gz$|^windows-(?:x64|arm64)(?:\.zip|-Setup\.exe|-full\.nupkg)$|^hub-linux-(?:x64|arm64)$|^dsh-bundle\.tgz$/;
const headers = { "cache-control": "private, no-store", "x-content-type-options": "nosniff" };
const status = (code: number) => new Response(null, { status: code, headers });
function check(value: unknown): asserts value {
  if (!value) throw Error("inconsistent release");
}
const positive = (n: unknown) => typeof n === "number" && Number.isSafeInteger(n) && n > 0;

export async function readIndex(obj: R2ObjectBody | null) {
  check(obj && obj.size < 8192);
  const index = await obj.json<
    { schemaVersion: number; product: string; generation: number } & Record<Channel, Slot | null>
  >();
  check(index.schemaVersion === 1 && index.product === "gleanit" && positive(index.generation));
  for (const channel of CHANNELS) {
    const s = index[channel];
    check(
      s === null ||
        (s &&
          typeof s.version === "string" &&
          tag.test(s.version) &&
          positive(s.sequence) &&
          hex.test(s.manifestSha256)),
    );
  }
  const { stable, preview } = index;
  check(!stable || !preview || (stable.sequence < preview.sequence && stable.version !== preview.version));
  return index;
}

type FileEntry = { name: string; size: number; sha256: string };
function checked<T extends R2Object>(obj: T | null, digest: string): T {
  check(obj && obj.size > 0 && obj.checksums.toJSON().sha256 === digest);
  return obj;
}
const prefix = (s: Slot) => `files/${s.version}/`;
const publicUrl = (s: Slot, name: string) => `${ORIGIN}/dl/${s.version}/${name}`;
export async function signedInventory(version: string, bytes: ArrayBuffer, signatureText: string) {
  const key = await crypto.subtle.importKey(
    "jwk",
    { kty: "OKP", crv: "Ed25519", x: PUBLIC_KEY },
    "Ed25519",
    false,
    ["verify"],
  );
  const signature = Uint8Array.from(atob(signatureText), (c) => c.charCodeAt(0));
  check(await crypto.subtle.verify("Ed25519", key, signature, bytes));
  const lines = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true }).decode(bytes).split("\n");
  check(lines.pop() === "");
  const commit = /^commit ([0-9a-f]{40}) (\S+)$/.exec(lines.pop() ?? "");
  check(commit && commit[2] === version && lines.length > 0 && lines.length <= 32);
  const names = new Set<string>();
  const entries = lines.map((line) => {
    const m = /^([a-f0-9]{64})  ([A-Za-z0-9.-]+)$/.exec(line);
    const stem = `quetzalcoatl-${version.slice(1)}-`;
    check(
      m && m[1] && m[2] && m[2].startsWith(stem) && role.test(m[2].slice(stem.length)) && !names.has(m[2]),
    );
    names.add(m[2]);
    return { name: m[2], sha256: m[1] };
  });
  for (const arch of ["x64", "arm64"]) {
    const windows = `quetzalcoatl-${version.slice(1)}-windows-${arch}`;
    check(names.has(`${windows}-Setup.exe`) === names.has(`${windows}-full.nupkg`));
  }
  return { commit: commit[1], entries };
}
export async function manifest(bucket: R2Bucket, slot: Slot) {
  const path = prefix(slot);
  const [raw, sig] = await Promise.all(["SHA256SUMS", "SHA256SUMS.sig"].map((n) => bucket.get(path + n)));
  check(raw && sig && raw.size <= 16384 && sig.size <= 128);
  checked(raw, slot.manifestSha256);
  const sigDigest = sig.checksums.toJSON().sha256;
  check(sigDigest);
  const { entries } = await signedInventory(slot.version, await raw.arrayBuffer(), await sig.text());
  const files: FileEntry[] = await Promise.all(
    entries.map(async (e) => ({ ...e, size: checked(await bucket.head(path + e.name), e.sha256).size })),
  );
  files.push(
    { name: "SHA256SUMS", size: raw.size, sha256: slot.manifestSha256 },
    { name: "SHA256SUMS.sig", size: sig.size, sha256: sigDigest },
  );
  return files;
}

function range(header: string, size: number) {
  const m = /^bytes=(\d*)-(\d*)$/.exec(header);
  if (!m || (!m[1] && !m[2])) return null;
  const offset = m[1] ? Number(m[1]) : Math.max(0, size - Number(m[2]));
  const end = m[1] && m[2] ? Math.min(Number(m[2]), size - 1) : size - 1;
  return offset <= end ? { offset, length: end - offset + 1 } : null;
}

async function download(req: Request, bucket: R2Bucket, s: Slot, file: FileEntry) {
  const etag = `"${file.sha256}"`;
  const h = new Headers({
    ...headers,
    etag,
    "accept-ranges": "bytes",
    "content-type": "application/octet-stream",
    "content-disposition": `attachment; filename="${file.name}"`,
  });
  const match = req.headers
    .get("if-match")
    ?.split(",")
    .map((t) => t.trim());
  if (match && !match.includes("*") && !match.includes(etag))
    return new Response(null, { status: 412, headers: h });
  if (
    req.headers
      .get("if-none-match")
      ?.split(",")
      .some((t) => [etag, "*"].includes(t.trim().replace(/^W\//, "")))
  )
    return new Response(null, { status: 304, headers: h });
  const r = req.headers.get("range");
  const partial = r !== null && (!req.headers.has("if-range") || req.headers.get("if-range") === etag);
  const part = partial ? range(r, file.size) : null;
  if (partial && !part) {
    h.set("content-range", `bytes */${file.size}`);
    return new Response(null, { status: 416, headers: h });
  }
  if (part) h.set("content-range", `bytes ${part.offset}-${part.offset + part.length - 1}/${file.size}`);
  h.set("content-length", String(part?.length ?? file.size));
  const body =
    req.method === "HEAD"
      ? null
      : checked(await bucket.get(prefix(s) + file.name, part ? { range: part } : {}), file.sha256).body;
  return new Response(body, { status: part ? 206 : 200, headers: h });
}

export async function releaseResponse(req: Request, bucket?: R2Bucket) {
  if (!["GET", "HEAD"].includes(req.method)) return status(405);
  const path = new URL(req.url).pathname;
  const head = /^\/api\/distribution\/v1\/channels\/(stable|preview)\/(linux-(?:x64|arm64))$/.exec(path);
  const exact = /^\/(?:dl|api\/distribution\/v1\/releases)\/([^/]+)\/([^/]+)$/.exec(path);
  const list = path === "/api/releases",
    latest = path === "/api/releases/latest";
  if (!head && !exact && !list && !latest) return status(404);
  if (!bucket) return status(503);
  try {
    const idx = await readIndex(await bucket.get("channels.json"));
    if (head) {
      const s = idx[head[1] as Channel];
      const found =
        s &&
        (await manifest(bucket, s)).some(
          (f) => f.name === `quetzalcoatl-${s.version.slice(1)}-${head[2]}.tar.gz`,
        );
      return new Response(`v1 ${head[1]} ${head[2]} ${found ? s.version : "none"}\n`, {
        headers: { ...headers, "content-type": "text/plain; charset=utf-8" },
      });
    }
    if (exact) {
      const s = CHANNELS.map((c) => idx[c]).find((s) => s?.version === exact[1]);
      if (!s) return status(404);
      const file = (await manifest(bucket, s)).find((f) => f.name === exact[2]);
      return file ? await download(req, bucket, s, file) : status(404);
    }
    const releases = [];
    for (const channel of CHANNELS) {
      const s = idx[channel];
      if (!s) continue;
      const files = await manifest(bucket, s);
      releases.push({
        product: idx.product,
        generation: idx.generation,
        sequence: s.sequence,
        tag_name: s.version,
        channel,
        assets: files.map((f) => ({
          name: f.name,
          size: f.size,
          digest: `sha256:${f.sha256}`,
          browser_download_url: publicUrl(s, f.name),
        })),
      });
      if (latest) break;
    }
    return latest && !releases.length
      ? status(404)
      : Response.json(latest ? releases[0] : releases, { headers });
  } catch {
    return status(503);
  } // Missing, unreadable or inconsistent objects must never become a platform omission.
}
