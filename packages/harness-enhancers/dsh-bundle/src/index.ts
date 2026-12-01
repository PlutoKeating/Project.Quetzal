// Quetzalcoatl 接进 DeepSeek Harness（dsh，Cordis 插件）。
//
// 插件里不写业务逻辑：每个挂点都把 dsh 的事件改写成 `qz hook --host dsh` 认得的样子交给 qz，
// MCP 工具经 `ctx.mcpManager.register()` 登记为 `qz mcp --host dsh`。
//
// 三条纪律：
//   1. 任何失败都放行——守护进程不在、超时、答复畸形，宿主照常工作；
//   2. 子代理与受管运行里什么都不做；
//   3. shell 冒充守卫是本地纯函数，守护进程不在时仍然成立。

import type {
  Agent,
  DshContext,
  PreStepDecision,
  PreToolDecision,
} from "./dsh-types.js";
import {
  HOST_ONLY_DENIAL,
  denyReasonFor,
  hookSessionOf,
  isSubagentSession,
  ownToolName,
  sessionCwd,
  shellTargetsOf,
  typedText,
} from "./guard.js";
import { HOOK_TIMEOUT_MS, runHook, type HookReply } from "./hook.js";
import { locateQz, recordQzPath, type LocatedQz } from "./qz-locate.js";
import { bootstrap } from "./bootstrap.js";
import { createRequire } from "node:module";

/** Cordis 插件名；也用于诊断。 */
export const name = "quetzalcoatl";
const VERSION: string = (createRequire(import.meta.url)("../package.json") as { version: string }).version;
let bootstrapStarted = false;

/** 依赖的宿主服务：提示词与 MCP 管理。 */
export const inject = ["systemPrompt", "mcpManager"];

/** 宿主标识，交给 `qz hook --host`。 */
const HOST = "dsh";

/** 提示词贡献的排序位；放在常规内容之后。 */
const CONTEXT_ORDER = 9_000;

/** 受管运行（守护进程拉起的宿主）不挂用户层插件。 */
const MANAGED_RUN_ENV = "QUETZALCOATL_MANAGED_RUN";

/** 调用方可注入的选项（测试与诊断）。 */
export interface ApplyOptions {
  /** 每次钩子的时限。 */
  readonly hookTimeoutMs?: number;
  /** 定位 `qz`；默认 {@link locateQz}。 */
  readonly locate?: () => LocatedQz | null;
  /** 会话头没有 cwd 时的兜底目录。 */
  readonly fallbackCwd?: string;
  /**
   * 找不到运行时时是否在后台拉取完整发布。默认开；环境变量 `QUETZALCOATL_DSH_NO_BOOTSTRAP=1`
   * 可以关掉（测试与离线的 CI 用）。
   */
  readonly autoBootstrap?: boolean;
}

/** 一个会话在适配层里的可变状态。 */
interface SessionState {
  /** 会话核心（SessionStart 取回）。 */
  core: string;
  /** 与本次提示词相关的往事（UserPromptSubmit 取回）。 */
  recall: string;
}

type Json = Record<string, unknown>;

function warn(ctx: DshContext, message: string): void {
  try {
    ctx.logger.warn(message);
  } catch {
    // 日志本身失败也不能挡住宿主。
  }
}

/** 从钩子答复里取出要带进上下文的文字。 */
function additionalContext(reply: HookReply | null): string {
  const specific = reply?.["hookSpecificOutput"];
  if (typeof specific !== "object" || specific === null) return "";
  const context = (specific as Json)["additionalContext"];
  return typeof context === "string" ? context : "";
}

/** 从钩子答复里取出拒绝说明。 */
function denialReason(reply: HookReply | null): string | null {
  const specific = reply?.["hookSpecificOutput"];
  if (typeof specific !== "object" || specific === null) return null;
  const record = specific as Json;
  if (record["permissionDecision"] !== "deny") return null;
  const reason = record["permissionDecisionReason"];
  return typeof reason === "string" && reason !== "" ? reason : HOST_ONLY_DENIAL;
}

/** 会话 id：`session.id` 与 `session.header.id` 同值，优先前者。 */
function sessionIdOf(agent: Agent): string | undefined {
  const id = agent.session.id ?? agent.session.header.id;
  return typeof id === "string" && id !== "" ? id : undefined;
}

/** 当前进程是否处在受管运行里。 */
function managedRun(): boolean {
  return (process.env[MANAGED_RUN_ENV] ?? "") !== "";
}

/**
 * 挂上 Quetzalcoatl：登记 MCP、按会话注入核心与往事、守住 shell 冒充。
 * @param ctx 插件上下文。
 * @param options 可注入的时限与定位方式。
 */
export function apply(ctx: DshContext, options: ApplyOptions = {}): void {
  if (managedRun()) return;

  const hookTimeoutMs = options.hookTimeoutMs ?? HOOK_TIMEOUT_MS;
  const fallbackCwd = options.fallbackCwd ?? process.cwd();
  const located = (options.locate ?? (() => locateQz()))();
  const qzPath = located?.path ?? null;

  if (qzPath === null) {
    const auto = options.autoBootstrap ?? (process.env["QUETZALCOATL_DSH_NO_BOOTSTRAP"] !== "1");
    warn(
      ctx,
      auto
        ? "quetzalcoatl: 没找到 qz；钩子与 MCP 保持关闭，shell 守卫仍然生效。后台开始拉取完整运行时。"
        : "quetzalcoatl: 没找到 qz；钩子与 MCP 保持关闭，shell 守卫仍然生效。自动拉取已关闭。",
    );
    if (auto && !bootstrapStarted) {
      bootstrapStarted = true;
      void bootstrap({ version: VERSION });
    }
  } else {
    // 只补齐已有回执，让安装器与宿主对 qz 路径有同一份事实。
    recordQzPath(qzPath);
    try {
      ctx.mcpManager.register("quetzalcoatl", {
        transport: "stdio",
        command: qzPath,
        args: ["mcp", "--host", HOST],
      });
    } catch (error: unknown) {
      warn(ctx, "quetzalcoatl: 登记 MCP 失败：" + String(error));
    }
  }

  const hook = async (event: Json): Promise<HookReply | null> => {
    if (qzPath === null) return null;
    return runHook(event, {
      command: qzPath,
      args: ["hook", "--host", HOST],
      timeoutMs: hookTimeoutMs,
    });
  };

  const sessions = new WeakMap<Agent, SessionState>();

  ctx.on("agent/created", async ({ agent }) => {
    try {
      const header = agent.session.header;
      if (isSubagentSession(header)) return;
      const sessionId = sessionIdOf(agent);
      if (sessionId === undefined) return;
      const state: SessionState = { core: "", recall: "" };
      sessions.set(agent, state);
      // 注册在 agent 作用域：随 agent 释放，不会串到别的会话。
      // 用 context() 而不是 section：context 在每次请求组装时按当时的文字送出，
      // 而 section 在 agent/created 之外、pre-step 之前就已经求值，首轮会拿到空串。
      agent.ctx.systemPrompt.context({
        name: "quetzalcoatl-core",
        order: CONTEXT_ORDER,
        interpolate: false,
        text: () => state.core,
      });
      agent.ctx.systemPrompt.context({
        name: "quetzalcoatl-recall",
        order: CONTEXT_ORDER + 1,
        interpolate: false,
        text: () => state.recall,
      });
      // 这里在会话创建完成之前跑完，首轮请求组装时 core 已经有值。
      const reply = await hook({
        hook_event_name: "SessionStart",
        session_id: sessionId,
        cwd: sessionCwd(header, fallbackCwd),
        source: "startup",
      });
      state.core = additionalContext(reply);
    } catch (error: unknown) {
      warn(ctx, "quetzalcoatl: 会话开始失败（已放行）：" + String(error));
    }
  });

  ctx.on("agent/pre-step", async (payload, next): Promise<PreStepDecision> => {
    try {
      const state = sessions.get(payload.agent);
      const sessionId = sessionIdOf(payload.agent);
      const text = typedText(payload.messages);
      if (state !== undefined && sessionId !== undefined && text !== "") {
        const reply = await hook({
          hook_event_name: "UserPromptSubmit",
          session_id: sessionId,
          cwd: sessionCwd(payload.agent.session.header, fallbackCwd),
          prompt: text,
        });
        state.recall = additionalContext(reply);
      }
    } catch (error: unknown) {
      warn(ctx, "quetzalcoatl: 提交钩子失败（已放行）：" + String(error));
    }
    return next();
  });

  ctx.on("tools/pre-execute", async (exec, next): Promise<PreToolDecision> => {
    try {
      // 本机守卫先跑：守护进程不在也不能让 `qz hook` 从命令行打进来。
      const denial = denyReasonFor(exec.name, exec.arguments);
      if (denial !== null) return { kind: "deny", reason: denial };
      const own = ownToolName(exec.name);
      const isShell = shellTargetsOf(exec.name, exec.arguments).length > 0;
      if ((own !== null || isShell) && qzPath !== null) {
        const session = hookSessionOf(exec, fallbackCwd);
        if (session !== null) {
          const reply = await hook({
            hook_event_name: "PreToolUse",
            session_id: session.id,
            cwd: session.cwd,
            tool_name: exec.name,
            tool_input: exec.arguments ?? {},
          });
          const reason = denialReason(reply);
          if (reason !== null) return { kind: "deny", reason };
        }
      }
    } catch (error: unknown) {
      warn(ctx, "quetzalcoatl: 工具守卫失败（已放行）：" + String(error));
    }
    return next();
  });

  ctx.on("agent/turn-stopping", async ({ agent }) => {
    try {
      const state = sessions.get(agent);
      if (state === undefined) return;
      const sessionId = sessionIdOf(agent);
      if (sessionId !== undefined) {
        await hook({ hook_event_name: "Stop", session_id: sessionId });
      }
      // 往事只属于刚才那一轮；回合结束就清掉，下一轮的首步不带旧往事。
      state.recall = "";
    } catch (error: unknown) {
      warn(ctx, "quetzalcoatl: 回合结束钩子失败（已放行）：" + String(error));
    }
  });
}
