import test from "node:test";
import assert from "node:assert/strict";
import { EventEmitter } from "node:events";
import { makeHook } from "../lib/index.js";

function fakeChild({ closeEarly = false } = {}) {
  const child = new EventEmitter();
  child.stdout = new EventEmitter();
  child.stdout.setEncoding = () => {};
  child.stdin = new EventEmitter();
  child.stdin.end = () => {
    if (closeEarly) {
      child.stdin.emit("error", new Error("EPIPE"));
      child.emit("close");
    }
  };
  child.kill = () => {};
  return child;
}

test("子进程立即退出时 2MB 输入不抛 EPIPE", async () => {
  const hook = makeHook({ qzBin: "qz", timeoutMs: 50, spawnImpl: () => fakeChild({ closeEarly: true }) });
  const big = "x".repeat(2 * 1024 * 1024);
  assert.equal(await hook({ prompt: big }), null);
});

test("spawn 失败时返回 null", async () => {
  const hook = makeHook({ qzBin: "qz", timeoutMs: 50, spawnImpl: () => { throw new Error("ENOENT"); } });
  assert.equal(await hook({}), null);
});
