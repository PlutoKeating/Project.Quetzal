import test from "node:test";
import assert from "node:assert/strict";
import { isSubagent, ownToolName } from "../lib/index.js";

test("子代理按 header.origin 与 delegationDepth 判定", () => {
  assert.equal(isSubagent({ session: { header: { origin: "subagent" } } }), true);
  assert.equal(isSubagent({ session: { header: {} }, delegationDepth: 2 }), true);
  assert.equal(isSubagent({ session: { header: { origin: "user" } } }), false);
});

test("只认自己的 MCP 工具名", () => {
  assert.equal(ownToolName("mcp__quetzalcoatl__recall"), "mcp__quetzalcoatl__recall");
  assert.equal(ownToolName("mcp__other__x"), null);
});
