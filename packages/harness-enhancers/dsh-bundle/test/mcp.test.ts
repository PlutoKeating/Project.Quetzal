import test from "node:test";
import assert from "node:assert/strict";
import { chmodSync, mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { callMcpTool } from "../lib/mcp.js";

test("一次性 stdio JSON-RPC 把工具结果读出来", async () => {
  const dir = mkdtempSync(join(tmpdir(), "qz-mcp-client-"));
  const qz = join(dir, "qz");
  writeFileSync(qz, `#!/bin/sh
while IFS= read -r line; do
  case "$line" in
    *'"id":2'*) printf '%s\n' '{"jsonrpc":"2.0","id":2,"result":{"content":[{"type":"text","text":"找到了 2 条"}]}}' ;;
  esac
done
`);
  chmodSync(qz, 0o755);
  assert.equal(await callMcpTool(qz, "recall", { query: "部署" }, 2000), "找到了 2 条");
});

test("不存在的 qz 返回可读错误", async () => {
  const text = await callMcpTool(join(tmpdir(), "definitely-no-qz"), "recall", {}, 500);
  assert.match(text, /无法启动/);
});
