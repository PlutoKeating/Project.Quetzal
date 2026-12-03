import { execFile, execFileSync } from "node:child_process";
import { generateKeyPairSync, randomBytes } from "node:crypto";
import { copyFileSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { promisify } from "node:util";
import { build } from "esbuild";
import { Miniflare, convertV4MiniflareOptions } from "miniflare";
import { expect, it } from "vitest";

const exec = promisify(execFile);
const scripts = resolve("../../scripts");
const genesis = {schemaVersion: 1, product: "gleanit", generation: 1, lastSequence: 0, stable: null, preview: null};

it("drives the producer, writer transport and public reader through real workerd/R2", async () => {
  const dir = mkdtempSync(join(tmpdir(), "gleanit-writer-"));
  const keys = generateKeyPairSync("ed25519");
  const testKey = keys.publicKey.export({format: "jwk"}).x!;
  const [pub, withdraw, gc] = Array.from({length: 3}, () => randomBytes(32).toString("base64url")) as [string,string,string];
  let mf: Miniflare|undefined;
  try {
    // Only the temporary producer checkout and ephemeral workerd bundle trust the test key.
    copyFileSync(join(scripts, "release_producer.py"), join(dir, "release_producer.py"));
    writeFileSync(join(dir,"install.sh"), `RELEASE_PUBKEY="${testKey}"\n`);
    const productionKey = /^RELEASE_PUBKEY="([^"]+)"$/m.exec(readFileSync(join(scripts,"install.sh"),"utf8"))![1]!;
    const bundle = await build({entryPoints: ["src/index.ts"], bundle: true, write: false, format: "esm",
      conditions: ["worker","workerd","browser"], platform: "neutral", mainFields: ["module","main"]});
    mf = new Miniflare(convertV4MiniflareOptions({modules: true, script: bundle.outputFiles[0]!.text.replace(productionKey, testKey),
      compatibilityDate: "2026-11-01", r2Buckets: ["RELEASES"], bindings: {APP_ENV:"development",
        RELEASE_PUBLISH_TOKEN: pub, RELEASE_WITHDRAW_TOKEN: withdraw, RELEASE_GC_TOKEN: gc},
      outboundService: () => {throw Error("unexpected outbound request");}}));
    const origin = (await mf.ready).origin.replace("localhost", "127.0.0.1");
    const bucket = await mf.getR2Bucket("RELEASES");
    const http = (p: string, init: RequestInit = {}) => fetch(origin+p, init);
    for (const [method, route] of [["GET", "/api/me"], ["POST", "/api/devices"],
      ["POST", "/api/agents/00000000-0000-4000-8000-000000000001/lease"], ["POST", "/api/auth/events"]] as const) {
      expect((await http(route, {method, headers:{Authorization:`Bearer ${pub}`}})).status).toBe(404);
    }
    const path = (op:string,v:string) => `/api/distribution/v1/writer/${op}/${v}`;
    const post = (op:string,v:string,t:string) => http(path(op,v), {method:"POST",headers:{Authorization:`Bearer ${t}`}});
    function fixture(v:string) {
      const dist = join(dir,v), plan = dist+".json";
      mkdirSync(dist);
      // Generate the actual producer inventory rather than baking a second plan fixture.
      execFileSync("python3", ["-B","-c", `import sys,pathlib;sys.path.insert(0,sys.argv[1]);from release_producer import ROLES
for r in ROLES: (pathlib.Path(sys.argv[2])/('quetzalcoatl-'+sys.argv[3][1:]+'-'+r)).write_bytes(r.encode())`,dir,dist,v]);
      execFileSync("bash",[join(scripts,"gen-sums.sh"),dist,"--tag",v,"--commit","a".repeat(40)],
        {env:{...process.env,RELEASE_SIGNING_KEY:keys.privateKey.export({format:"pem",type:"pkcs8"}).toString()}});
      writeFileSync(plan,execFileSync("python3",["-B",join(dir,"release_producer.py"),"r2-plan",dist,"--tag",v,
        "--commit","a".repeat(40),"--run-id","123","--artifact-id","456"]));
      const raw = readFileSync(plan,"utf8");
      const headers = {Authorization:`Bearer ${pub}`, "X-Release-Sums":readFileSync(join(dist,"SHA256SUMS")).toString("base64"),
        "X-Release-Signature":readFileSync(join(dist,"SHA256SUMS.sig"),"ascii")};
      return {begin: (body=raw, h=headers) => http(path("begin",v), {method:"POST",body,headers:h}),raw,headers,dist,
        run: () => exec("python3",["-B",join(scripts,"release_writer.py"),"publish",plan,dist],
          {env:{...process.env,GLEANIT_WRITER_ORIGIN:origin,GLEANIT_PUBLISH_TOKEN:pub}})};
    }
    const a="v2.1.5", b="v2.1.6", c="v1.0.0-rc.1";
    const A=fixture(a), B=fixture(b), C=fixture(c);
    expect((await A.begin()).status).toBe(503); // never implicitly reset missing history
    await bucket.put("channels.json", JSON.stringify(genesis));
    expect((await post("withdraw",a,pub)).status).toBe(401);
    expect((await post("begin",a,withdraw)).status).toBe(401);
    expect((await post("gc",a,pub)).status).toBe(401);
    expect((await post("begin",a,"")).status).toBe(401);
    expect((await A.begin(A.raw, {...A.headers,"X-Release-Signature":B.headers["X-Release-Signature"]})).status).toBe(422);
    expect((await A.begin(A.raw.replace("a".repeat(40),"f".repeat(40)))).status).toBe(422);
    expect((await A.begin()).status).toBe(200);
    const other = JSON.parse(A.raw);
    other.artifactId = "457";
    expect((await A.begin(JSON.stringify(other))).status).toBe(409);
    expect((await post("commit",a,pub)).ok).toBe(false);
    expect((await http(`/dl/${a}/SHA256SUMS`)).status).toBe(404);
    const name = `quetzalcoatl-${a.slice(1)}-web.tar.gz`, fileKey = `files/${a}/${name}`;
    const file = readFileSync(join(A.dist,name));
    const upload = (body: Uint8Array<ArrayBuffer>) => http(path("file",a)+"/"+name,
      {method:"PUT",headers:{Authorization:`Bearer ${pub}`},body});
    expect((await upload(new Uint8Array(file.length))).ok).toBe(false); // wrong bytes, right length
    expect(await bucket.head(fileKey)).toBeNull();
    await bucket.put(fileKey, file); // same bytes but NO native SHA-256; immutable collision
    expect((await upload(Uint8Array.from(file))).status).toBe(409);
    await bucket.delete(fileKey);
    const idx = async () => (await bucket.get("channels.json"))!.json();
    await A.run();
    expect(await idx()).toMatchObject({generation:2,lastSequence:1,stable:null,
      preview:{version:a,sequence:1}}); // an ordinary tag first occupies preview
    await B.run(); await B.run();
    expect(await idx()).toMatchObject({generation:3,lastSequence:2,stable:{version:a,sequence:1},preview:{version:b,sequence:2}});
    expect((await post("gc",a,gc)).status).toBe(409);
    const canary = `files/${a}/not-a-release-asset`;
    await bucket.put(canary,"not-owned");
    await C.run();
    expect(await idx()).toMatchObject({generation:4,lastSequence:3,stable:{version:b},preview:{version:c}});
    expect((await bucket.list({prefix:`files/${a}/`})).objects.map(o=>o.key)).toEqual([canary]);
    expect((await A.begin()).status).toBe(409);
    expect((await post("withdraw",c,withdraw)).status).toBe(200);
    expect((await C.begin()).status).toBe(409);
    expect((await post("commit",c,pub)).status).toBe(409);
    expect((await http(`/dl/${c}/SHA256SUMS`,{headers:{Range:"bytes=0-2"}})).status).toBe(404);
    const cFile = `files/${c}/SHA256SUMS.sig`, original = await bucket.get(cFile);
    const bytes = await original!.arrayBuffer(), sha256 = original!.checksums.toJSON().sha256!;
    await bucket.put(cFile,bytes,{sha256}); // matches SHA/size but not writer ownership
    expect((await post("gc",c,gc)).status).toBe(409);
    expect((await bucket.list({prefix:`files/${c}/`})).objects).toHaveLength(15);
    await bucket.put(cFile,bytes,{sha256,customMetadata:{owner:"gleanit-release-writer-v1"}});
    expect((await post("gc",c,gc)).status).toBe(200);
    expect((await bucket.list({prefix:`files/${c}/`})).objects).toHaveLength(0);
    expect(await (await http(`/dl/${b}/SHA256SUMS`)).text()).toEqual(readFileSync(join(B.dist,"SHA256SUMS"),"utf8"));
    const X=fixture("v3.0.0"), Y=fixture("v4.0.0");
    await Promise.all([X.begin(),Y.begin()]);
    const race = await Promise.allSettled([X.run(),Y.run()]);
    expect(race.filter(r=>r.status === "fulfilled")).toHaveLength(1);
    const current = await idx() as {preview:{version:string};generation:number;lastSequence:number};
    expect(current).toMatchObject({generation:6,lastSequence:4});
    const late = current.preview.version === "v3.0.0" ? Y : X;
    expect((await late.begin()).status).toBe(409);
    expect((await post("commit", current.preview.version === "v3.0.0" ? "v4.0.0" : "v3.0.0", pub)).status).toBe(409);
    expect(await idx()).toEqual(current); // the losing generation cannot rotate or resurrect later
  } finally { await mf?.dispose(); rmSync(dir,{recursive:true,force:true}); }
},120_000);
