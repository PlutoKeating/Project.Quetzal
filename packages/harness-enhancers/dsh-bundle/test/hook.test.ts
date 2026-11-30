import test from "node:test";
import assert from "node:assert/strict";

import { runHook } from "../lib/hook.js";

const node = process.execPath;

test("qz 不在时返回 null", async () => {
  const reply = await runHook({ hook_event_name: "Stop" }, {
    command: "/nonexistent/definitely-not-qz",
    timeoutMs: 2_000,
  });
  assert.equal(reply, null);
});

test("2 MB 输入且子进程立即退出时不抛 EPIPE", async () => {
  const huge = "x".repeat(2 * 1024 * 1024);
  const reply = await runHook({ hook_event_name: "UserPromptSubmit", prompt: huge }, {
    command: node,
    args: ["-e", "process.exit(0)"],
    timeoutMs: 5_000,
  });
  assert.equal(reply, null);
});

test("超时返回 null 并结束子进程", async () => {
  const started = Date.now();
  const reply = await runHook({ hook_event_name: "Stop" }, {
    command: node,
    args: ["-e", "setTimeout(() => {}, 60000)"],
    timeoutMs: 150,
  });
  const elapsed = Date.now() - started;
  assert.equal(reply, null);
  assert.ok(elapsed < 5_000, `超时没有按时返回：${String(elapsed)}ms`);
});

test("有答复时原样解析", async () => {
  const script = [
    "let body = '';",
    "process.stdin.setEncoding('utf8');",
    "process.stdin.on('data', (chunk) => { body += chunk; });",
    "process.stdin.on('end', () => {",
    "  process.stdout.write(JSON.stringify({ echo: JSON.parse(body).hook_event_name }));",
    "});",
  ].join("\n");
  const reply = await runHook({ hook_event_name: "PreToolUse" }, {
    command: node,
    args: ["-e", script],
    timeoutMs: 5_000,
  });
  assert.deepEqual(reply, { echo: "PreToolUse" });
});

test("输出不是 JSON 时返回 null", async () => {
  const reply = await runHook({ hook_event_name: "Stop" }, {
    command: node,
    args: ["-e", "process.stdout.write('not json')"],
    timeoutMs: 5_000,
  });
  assert.equal(reply, null);
});
