// Quetzalcoatl 的 dsh 适配层。这里不写对话，也不碰模型：
// 每个挂点把 dsh 的事件改写成 `qz hook --host dsh` 认得的样子，工具经 `qz mcp` 注册。
// 任何失败都放行；受管运行与子代理里什么都不做。

import { spawn } from "node:child_process";
import type { ChildProcess } from "node:child_process";
import { hostOnlyReason, commandText } from "./guard.js";
import { locateQz } from "./qz-locate.js";
import type { Agent, Context, Json, PreStep, ToolExecution, UserMessage } from "./dsh-types.js";

export const name = "quetzalcoatl";
export const inject = ["systemPrompt", "mcpManager"];

const HOST = "dsh";
const HOOK_TIMEOUT_MS = 4_000;

type SpawnLike = (command: string, args: string[], options: object) => ChildProcess;

export interface HookOptions {
  readonly qzBin: string;
  readonly timeoutMs?: number;
  readonly spawnImpl?: SpawnLike;
}

/** 把一个事件交给 `qz hook`，拿回它的答复；超时、出错、没有答复都当作没有。 */
export function makeHook(options: HookOptions): (event: Json) => Promise<Json | null> {
  const timeoutMs = options.timeoutMs ?? HOOK_TIMEOUT_MS;
  const spawnImpl: SpawnLike = options.spawnImpl ?? spawn;
  return (event) => new Promise((resolve) => {
    let settled = false;
    const finish = (value: Json | null): void => {
      if (!settled) {
        settled = true;
        resolve(value);
      }
    };
    try {
      const child = spawnImpl(options.qzBin, ["hook", "--host", HOST], { stdio: ["pipe", "pipe", "ignore"] });
      const timer = setTimeout(() => {
        child.kill();
        finish(null);
      }, timeoutMs);
      // 子进程提前退出时写 stdin 会抛 EPIPE；不吞掉它会把 dsh 的回合打成异常。
      child.stdin?.on("error", () => finish(null));
      let out = "";
      child.stdout?.setEncoding("utf8");
      child.stdout?.on("data", (chunk: string) => {
        out += chunk;
      });
      child.on("error", () => {
        clearTimeout(timer);
        finish(null);
      });
      child.on("close", () => {
        clearTimeout(timer);
        const text = out.trim();
        if (text === "") return finish(null);
        try {
          const parsed: unknown = JSON.parse(text);
          finish(typeof parsed === "object" && parsed !== null ? (parsed as Json) : null);
        } catch {
          finish(null);
        }
      });
      child.stdin?.end(JSON.stringify(event));
    } catch {
      finish(null);
    }
  });
}

export function additionalContext(reply: Json | null): string {
  const specific = reply?.["hookSpecificOutput"];
  if (typeof specific !== "object" || specific === null) return "";
  const context = (specific as Json)["additionalContext"];
  return typeof context === "string" ? context : "";
}

export function denialReason(reply: Json | null): string | null {
  const specific = reply?.["hookSpecificOutput"];
  if (typeof specific !== "object" || specific === null) return null;
  const decision = (specific as Json)["permissionDecision"];
  const reason = (specific as Json)["permissionDecisionReason"];
  return decision === "deny" ? (typeof reason === "string" ? reason : "已拒绝") : null;
}

export function ownToolName(tool: string): string | null {
  const prefix = "mcp__quetzalcoatl__";
  return tool.startsWith(prefix) && tool.length > prefix.length ? tool : null;
}

export function typedText(messages: readonly UserMessage[]): string {
  return messages
    .filter((message) => message.source?.kind === "user")
    .flatMap((message) => message.content)
    .filter((block) => block.type === "text" && typeof block.text === "string")
    .map((block) => block.text ?? "")
    .join("\n")
    .trim();
}

export function isSubagent(agent: Agent): boolean {
  return agent.session?.header?.origin === "subagent" || (agent.delegationDepth ?? 0) > 0;
}

function sessionOf(agent: Agent | undefined): { id: string; cwd: string } | null {
  const id = agent?.session?.header?.id;
  if (typeof id !== "string" || id === "") return null;
  return { id, cwd: agent?.session?.header?.cwd ?? process.cwd() };
}

export function apply(ctx: Context): void {
  if ((process.env["QUETZALCOATL_MANAGED_RUN"] ?? "") !== "") return;
  const qzBin = locateQz();
  if (qzBin === null) {
    // 没有安装运行时就什么都不挂；dsh 照常工作，治理面/安装器会显示“未安装运行时”。
    return;
  }
  const hook = makeHook({ qzBin });
  let core = "";
  let recall = "";
  const started = new Set<string>();

  // 用 context() 而不是 section()：section 在 pre-step 之前求值，会话第一轮会拿到空字符串。
  ctx.systemPrompt.context({ name: "quetzalcoatl-core", order: 9_000, interpolate: false, text: () => core });
  ctx.systemPrompt.context({ name: "quetzalcoatl-recall", order: 9_001, interpolate: false, text: () => recall });

  try {
    ctx.mcpManager.register({ serverName: "quetzalcoatl", transport: "stdio", command: qzBin, args: ["mcp", "--host", HOST] });
  } catch {
    /* 工具通道登记失败不影响钩子；状态由 qz doctor 报告 */
  }

  ctx.on("agent/pre-step", async (payload: PreStep, next) => {
    const session = sessionOf(payload.agent);
    const text = typedText(payload.messages);
    if (session === null || isSubagent(payload.agent) || text === "") return next();
    if (!started.has(session.id)) {
      started.add(session.id);
      core = additionalContext(await hook({ hook_event_name: "SessionStart", session_id: session.id, cwd: session.cwd, source: "startup" }));
    }
    recall = additionalContext(await hook({ hook_event_name: "UserPromptSubmit", session_id: session.id, cwd: session.cwd, prompt: text }));
    return next();
  });

  ctx.on("tools/pre-execute", async (exec: ToolExecution, next) => {
    const session = sessionOf(exec.agent);
    if (session === null) return next();
    const own = ownToolName(exec.name);
    const text = commandText(exec.arguments);
    if (own === null && text === null) return next();
    // 宿主专用入口在本地就能拒绝，不必等守护进程；这也覆盖 dsh 停机的情况。
    if (text !== null) {
      const reason = hostOnlyReason(text);
      if (reason !== null) return { kind: "deny", reason };
    }
    const reply = await hook({
      hook_event_name: "PreToolUse",
      session_id: session.id,
      tool_name: own ?? exec.name,
      tool_input: exec.arguments ?? {},
    });
    const denied = denialReason(reply);
    return denied === null ? next() : { kind: "deny", reason: denied };
  });

  ctx.on("agent/turn-stopping", async (payload) => {
    const session = sessionOf(payload.agent);
    if (session !== null && started.has(session.id)) {
      await hook({ hook_event_name: "Stop", session_id: session.id });
    }
  });
}
