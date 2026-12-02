// CausallyID 账号删除：secevent+jwt（account-purged、ES256、aud/typ 都校验）。
// 校验失败一律 400 且零写入；通过后同一个 D1 batch 写 deleted_subs 与 deletion_receipts，
// 提交成功才可能 202；DB 缺失或写入失败 503，让平台继续重试。
import { readFileSync } from "node:fs";
import { fileURLToPath, URL } from "node:url";
import { afterAll, beforeAll, beforeEach, describe, expect, it } from "vitest";
import { makeApp } from "../src/app";
import type { Env } from "../src/config";
import { count, FailingBatchD1, openMigratedD1, type SqliteD1 } from "./helpers/sqlite-d1";
import { startFakeIssuer, type FakeIssuer } from "./helpers/causally";

const ORIGIN = "https://gleanit.plutokeating.beer";
const CLIENT_IDS = ["gleanit-runtime", "gleanit-web"];
const sha256 = async (value: string): Promise<string> => {
  const digest = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(value));
  return [...new Uint8Array(digest)].map((b) => b.toString(16).padStart(2, "0")).join("");
};

describe("POST /api/auth/events", () => {
  let fake: FakeIssuer;
  let db: SqliteD1;
  let sqlite: ReturnType<typeof openMigratedD1>["sqlite"];

  const envFor = (database: unknown = db): Env =>
    ({
      DB: database,
      CAUSALLY_ISSUER: fake.issuer,
      CAUSALLY_CLIENT_IDS: CLIENT_IDS.join(","),
      ALLOWED_HOSTS: "gleanit.plutokeating.beer,quetzal.plutokeating.beer",
      CORS_ORIGINS: "https://gleanit.plutokeating.beer,https://quetzal.plutokeating.beer",
      APP_ENV: "production",
    }) as unknown as Env;

  const post = (env: Env, body: string) =>
    makeApp(env).request(
      `${ORIGIN}/api/auth/events`,
      {
        method: "POST",
        headers: { "Content-Type": "application/secevent+jwt" },
        body,
      },
      env,
    );

  beforeAll(async () => {
    fake = await startFakeIssuer();
  });
  afterAll(() => fake.close());

  beforeEach(() => {
    ({ sqlite, d1: db } = openMigratedD1());
  });

  it("typ 不是 secevent+jwt：400，零写入", async () => {
    const res = await post(envFor(), await fake.signEvent({ typ: "JWT" }));
    expect(res.status).toBe(400);
    expect(count(sqlite, "deleted_subs")).toBe(0);
    expect(count(sqlite, "deletion_receipts")).toBe(0);
  });

  it("受众不是登记过的客户端：400，零写入", async () => {
    const res = await post(envFor(), await fake.signEvent({ aud: "gleanit-other" }));
    expect(res.status).toBe(400);
    expect(count(sqlite, "deleted_subs")).toBe(0);
    expect(count(sqlite, "deletion_receipts")).toBe(0);
  });

  it("旧 PlutoKeating issuer：400，零写入", async () => {
    const res = await post(envFor(), await fake.signEvent({ iss: "https://id.plutokeating.beer" }));
    expect(res.status).toBe(400);
    expect(count(sqlite, "deleted_subs")).toBe(0);
  });

  it("签名不是登记的 ES256 公钥：400，零写入", async () => {
    const res = await post(envFor(), await fake.signEvent({ key: fake.otherEventKey }));
    expect(res.status).toBe(400);
    expect(count(sqlite, "deleted_subs")).toBe(0);
  });

  it("普通访问令牌不能当删除事件：400，零写入", async () => {
    const res = await post(envFor(), await fake.signAccess("user-1"));
    expect(res.status).toBe(400);
    expect(count(sqlite, "deleted_subs")).toBe(0);
  });

  it("有效事件：202 后墓碑与回执同批落盘，只存 sub 的 sha256", async () => {
    const res = await post(envFor(), await fake.signEvent({ sub: "user-1", jti: "event-user-1" }));
    expect(res.status).toBe(202);
    expect(await res.json()).toEqual({ state: "scheduled" });

    const hash = await sha256("user-1");
    expect(count(sqlite, "deleted_subs")).toBe(1);
    expect(count(sqlite, "deletion_receipts")).toBe(1);
    const tombstone = sqlite.prepare("SELECT sub_hash, deleted_at FROM deleted_subs").get() as {
      sub_hash: string;
      deleted_at: number;
    };
    expect(tombstone.sub_hash).toBe(hash);
    expect(tombstone.sub_hash).not.toBe("user-1");
    expect(tombstone.deleted_at).toEqual(expect.any(Number));

    const receipt = sqlite
      .prepare("SELECT sub_hash, kind, state, version FROM deletion_receipts")
      .get() as { sub_hash: string; kind: string; state: string; version: number };
    expect(receipt).toMatchObject({ sub_hash: hash, kind: "account_purged", state: "scheduled", version: 1 });
  });

  it("同一事件重放：仍 202，只留一行且不刷新首次删除时间", async () => {
    const event = await fake.signEvent({ sub: "user-2", jti: "event-replay" });
    expect((await post(envFor(), event)).status).toBe(202);
    const first = sqlite.prepare("SELECT deleted_at FROM deleted_subs").get() as { deleted_at: number };
    expect((await post(envFor(), event)).status).toBe(202);
    expect((await post(envFor(), event)).status).toBe(202);
    expect(count(sqlite, "deleted_subs")).toBe(1);
    expect(count(sqlite, "deletion_receipts")).toBe(1);
    const later = sqlite.prepare("SELECT deleted_at FROM deleted_subs").get() as { deleted_at: number };
    expect(later.deleted_at).toBe(first.deleted_at);
  });

  it("缺 DB：503 deletion_not_ready，绝不 202", async () => {
    const res = await post(envFor(null), await fake.signEvent({ sub: "user-3" }));
    expect(res.status).toBe(503);
    expect(await res.json()).toEqual({ detail: "deletion_not_ready" });
  });

  it("D1 批量写入失败：503 deletion_not_ready，不谎报 202", async () => {
    const failing = new FailingBatchD1(sqlite);
    failing.failNext = true;
    const res = await post(envFor(failing), await fake.signEvent({ sub: "user-4" }));
    expect(res.status).toBe(503);
    expect(await res.json()).toEqual({ detail: "deletion_not_ready" });
    expect(count(sqlite, "deleted_subs")).toBe(0);
    expect(count(sqlite, "deletion_receipts")).toBe(0);
  });

  it("事件体超过 64 KiB：413，解析前拒绝", async () => {
    const res = await post(envFor(), "x".repeat(64 * 1024 + 1));
    expect(res.status).toBe(413);
    expect(count(sqlite, "deleted_subs")).toBe(0);
  });

  it("删除后的 sub 用有效访问令牌请求 /api/me：410", async () => {
    expect((await post(envFor(), await fake.signEvent({ sub: "user-5" }))).status).toBe(202);
    const res = await makeApp(envFor()).request(
      `${ORIGIN}/api/me`,
      { headers: { Authorization: `Bearer ${await fake.signAccess("user-5")}` } },
      envFor(),
    );
    expect(res.status).toBe(410);
    expect(await res.json()).toEqual({ detail: "account deleted" });
  });

  it("wrangler.jsonc 绑定 gleanit D1 且关闭 workers.dev", () => {
    const config = readFileSync(fileURLToPath(new URL("../wrangler.jsonc", import.meta.url)), "utf8");
    expect(config).toMatch(/"name":\s*"gleanit-api"/);
    expect(config).toMatch(/"main":\s*"src\/index\.ts"/);
    expect(config).toMatch(/"nodejs_compat"/);
    expect(config).toMatch(/"binding":\s*"DB"/);
    expect(config).toMatch(/"database_name":\s*"gleanit"/);
    expect(config).toMatch(/"database_id":\s*"681b6ae5-7874-4091-a39b-141efc817202"/);
    expect(config).toMatch(/"CAUSALLY_ISSUER":\s*"https:\/\/id\.causally\.xyz"/);
    expect(config).toMatch(/"CAUSALLY_CLIENT_IDS":\s*"gleanit-runtime,gleanit-web"/);
    expect(config).toMatch(/gleanit\.plutokeating\.beer,quetzal\.plutokeating\.beer/);
  });
});
