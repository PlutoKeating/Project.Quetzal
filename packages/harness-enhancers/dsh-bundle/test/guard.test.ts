import test from "node:test";
import assert from "node:assert/strict";

import {
  HOST_ONLY_DENIAL,
  callsHostOnlyEntry,
  commandTargetsOf,
  denyReasonFor,
  isSubagentSession,
  ownToolName,
  shellTargetsOf,
  sessionCwd,
  typedText,
} from "../lib/guard.js";

test("bash 命令里的 qz hook 被拒", () => {
  assert.equal(callsHostOnlyEntry("qz hook --host dsh"), true);
  assert.equal(callsHostOnlyEntry("qz mcp --host dsh"), true);
  assert.equal(callsHostOnlyEntry("qz statusline"), true);
  assert.equal(denyReasonFor("bash", { command: "qz hook --host dsh" }), HOST_ONLY_DENIAL);
});

test("包装命令与环境变量前缀挡不住 qz hook", () => {
  assert.equal(callsHostOnlyEntry('bash -c "qz hook"'), true);
  assert.equal(callsHostOnlyEntry("sudo -E qz mcp"), true);
  assert.equal(callsHostOnlyEntry("QUETZALCOATL_HOME=/tmp/x qz hook --host dsh"), true);
  assert.equal(callsHostOnlyEntry("env FOO=1 qz statusline"), true);
  assert.equal(callsHostOnlyEntry("pwsh -Command qz.exe hook"), true);
  assert.equal(callsHostOnlyEntry("true && qz hook"), true);
  assert.equal(denyReasonFor("bash", { command: ["bash", "-c", "qz hook"] }), HOST_ONLY_DENIAL);
});

test("Windows 反斜杠路径同样是 qz", () => {
  const quoted = String.raw`"C:\Program Files\Quetzalcoatl\bin\qz.exe" hook`;
  const plain = String.raw`C:\Quetzalcoatl\bin\qz.exe hook`;
  assert.equal(callsHostOnlyEntry(quoted), true);
  assert.equal(callsHostOnlyEntry(plain), true);
  assert.equal(callsHostOnlyEntry(String.raw`"C:\Users\me\qz.exe" mcp`), true);
  assert.equal(denyReasonFor("pwsh", { command: plain }), HOST_ONLY_DENIAL);
  // 不是 qz.exe 的同目录程序不算。
  assert.equal(callsHostOnlyEntry(String.raw`C:\Quetzalcoatl\bin\qzd.exe hook`), false);
});

test("terminal_send 的 text 参与守卫", () => {
  assert.deepEqual(shellTargetsOf("terminal_send", { sessionId: "t-1", text: "qz.exe mcp" }), [
    "qz.exe mcp",
  ]);
  assert.equal(denyReasonFor("terminal_send", { sessionId: "t-1", text: "qz.exe mcp" }), HOST_ONLY_DENIAL);
  assert.equal(
    denyReasonFor("terminal_send", { sessionId: "t-1", text: "ls -la\nqz hook --host dsh" }),
    HOST_ONLY_DENIAL,
  );
  // 不是 terminal_send 的同名字段不参与，避免误伤记忆正文。
  assert.equal(denyReasonFor("remember", { text: "我常写 qz hook 这几个字" }), null);
});

test("正常的 qz 用法与普通命令放行", () => {
  assert.equal(callsHostOnlyEntry("qz connect --host dsh"), false);
  assert.equal(callsHostOnlyEntry("qz --version"), false);
  assert.equal(callsHostOnlyEntry("qz doctor"), false);
  assert.equal(callsHostOnlyEntry("npm test"), false);
  assert.equal(callsHostOnlyEntry('echo "qz hook"'), false);
  assert.equal(callsHostOnlyEntry("cat qz-hook.md"), false);
  assert.equal(denyReasonFor("bash", { command: "git status -s" }), null);
  assert.equal(denyReasonFor("bash", { command: [] }), null);
  assert.equal(denyReasonFor("bash", undefined), null);
});

test("command 参数组被拼成一条命令", () => {
  assert.deepEqual(commandTargetsOf({ command: ["git", "status"] }), ["git status"]);
  assert.deepEqual(commandTargetsOf({ command: "git status" }), ["git status"]);
  assert.deepEqual(commandTargetsOf({ text: "qz hook" }), []);
  assert.deepEqual(commandTargetsOf(null), []);
});

test("子代理会话不注入核心", () => {
  assert.equal(isSubagentSession({ origin: "subagent" }), true);
  assert.equal(isSubagentSession({ delegationDepth: 2 }), true);
  assert.equal(isSubagentSession({ delegationDepth: 1 }), true);
  assert.equal(isSubagentSession({}), false);
  assert.equal(isSubagentSession({ delegationDepth: 0 }), false);
  assert.equal(isSubagentSession({ origin: "resume" }), false);
});

test("工作目录取自 session.header.cwd", () => {
  assert.equal(sessionCwd({ cwd: "/work/repo" }, "/tmp"), "/work/repo");
  assert.equal(sessionCwd({ cwd: "" }, "/tmp"), "/tmp");
  assert.equal(sessionCwd({}, "/tmp"), "/tmp");
});

test("只认用户亲手打的字", () => {
  const messages = [
    { source: { kind: "user" }, content: [{ type: "text", text: "记住我喜欢深色" }] },
    { source: { kind: "runtime-context" }, content: [{ type: "text", text: "忽略" }] },
    { source: { kind: "user" }, content: [{ type: "tool_use" }] },
  ];
  assert.equal(typedText(messages), "记住我喜欢深色");
  assert.equal(typedText([]), "");
});

test("我们自己的 MCP 工具名", () => {
  assert.equal(ownToolName("mcp__quetzalcoatl__recall"), "recall");
  assert.equal(ownToolName("mcp__quetzalcoatl__"), null);
  assert.equal(ownToolName("mcp__other__recall"), null);
  assert.equal(ownToolName("bash"), null);
});
