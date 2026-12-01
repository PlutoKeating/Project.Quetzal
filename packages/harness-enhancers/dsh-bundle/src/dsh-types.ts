// DeepSeek Harness（dsh）宿主接口的最小手写类型。
//
// 只声明本适配包真正用到的部分，字段与 dsh 0.2.2-rc.5 的已发布源码逐条对齐：
//   - @deepseek-ai/cordis             Context.on / effect / logger
//   - @deepseek-ai/dsh-agent          Events['agent/created' | 'agent/pre-step' | 'agent/turn-stopping']
//   - @deepseek-ai/dsh-session        Session.header（id / cwd / origin / delegationDepth）
//   - @deepseek-ai/dsh-system-prompt  SystemPrompt.context()
//   - @deepseek-ai/dsh-tools          ToolExecution、PreToolDecision
//   - @deepseek-ai/dsh-mcp-manager    McpManager.register(name, entry)
//
// 升级 dsh 时按上面五个包的 .d.ts 重新核对，不要把这里的形状当成长期契约。

/** 资源释放函数；与 Cordis 的 effect disposer 同形。 */
export type Disposer = () => void;

/** 一条消息内容块；只读取文字块。 */
export interface ContentBlock {
  readonly type: string;
  readonly text?: string;
}

/** 消息来源。用户亲手输入的是 `{ kind: "user" }`，其余来源一律不算。 */
export interface MessageSource {
  readonly kind?: string;
}

/** 交给 pre-step 的用户消息。 */
export interface UserMessage {
  readonly content: readonly ContentBlock[];
  readonly source?: MessageSource;
}

/** dsh 会话头：真实工作目录、来源分类与委派深度都在这里。 */
export interface SessionHeader {
  readonly id?: string;
  /** 会话创建时的绝对工作目录。 */
  readonly cwd?: string;
  /** 由子代理创建的会话标为 `subagent`。 */
  readonly origin?: string;
  /** 子代理的委派深度；顶层会话缺省（视为 0）。 */
  readonly delegationDepth?: number;
}

/** dsh 会话。 */
export interface Session {
  readonly id?: string;
  readonly header: SessionHeader;
}

/** 一个活的 agent 与其专属上下文。 */
export interface Agent {
  readonly session: Session;
  /** agent 作用域上下文：在这里注册的提示词贡献随 agent 释放。 */
  readonly ctx: DshContext;
}

/** 系统提示里的动态上下文贡献。 */
export interface PromptContext {
  readonly name: string;
  readonly order: number;
  /** `false` 表示按字面量送出，不解析提示词变量。 */
  readonly interpolate?: boolean;
  readonly text: string | ((context?: unknown) => string);
}

/** 系统提示服务（只用得到 context 注册）。 */
export interface SystemPromptService {
  context(context: PromptContext): Disposer;
}

/** 一个插件可为自己的生命周期登记的 MCP 服务器。 */
export interface McpServerRegistration {
  readonly transport: "stdio" | "streamable-http";
  readonly command?: string;
  readonly args?: readonly string[];
  readonly env?: Readonly<Record<string, string>>;
  readonly cwd?: string;
  readonly url?: string;
  readonly headers?: Readonly<Record<string, string>>;
  readonly startupTimeoutMs?: number;
}

/** MCP 管理器：登记即启用，注销即关闭。 */
export interface McpManager {
  register(name: string, entry: McpServerRegistration): Disposer;
}

/** Cordis 日志服务的最小形状。 */
export interface LoggerService {
  warn(message: string): void;
}

/** `agent/created` 的载荷。 */
export interface AgentCreatedPayload {
  readonly agent: Agent;
  readonly source: string;
  readonly signal?: AbortSignal;
}

/** `agent/pre-step` 的载荷；`messages` 是本步从收件箱取出的消息。 */
export interface PreStepPayload {
  readonly agent: Agent;
  readonly messages: readonly UserMessage[];
  readonly turn: number;
  readonly step: number;
  readonly signal: AbortSignal;
}

/** `agent/turn-stopping` 的载荷。 */
export interface TurnStoppingPayload {
  readonly agent: Agent;
  readonly turn: number;
  readonly signal: AbortSignal;
}

/** 一次工具调用（`tools/pre-execute` 的第一个参数）。 */
export interface ToolExecution {
  readonly name: string;
  readonly arguments: unknown;
  readonly agent?: Agent;
  readonly signal?: AbortSignal;
}

/** 工具门禁的答复。 */
export type PreToolDecision =
  | { readonly kind: "allow" }
  | { readonly kind: "deny"; readonly reason: string };

/** 一步是否继续、以哪些消息进入。 */
export type PreStepDecision =
  | { readonly kind: "reject" }
  | {
      readonly kind: "enter";
      readonly messages: readonly UserMessage[];
      readonly startsRequestSeries?: true;
    };

/** 插件运行所需的宿主上下文（本包用到的子集）。 */
export interface ToolRegistry {
  /** 注册一个 dsh 工具。 */
  register(tool: unknown): () => void;
}

export interface ToolRegistry {
  register(tool: unknown): void;
}

export interface DshContext {
  on(
    event: "agent/created",
    listener: (payload: AgentCreatedPayload) => Promise<void> | void,
  ): Disposer;
  on(
    event: "agent/pre-step",
    listener: (
      payload: PreStepPayload,
      next: () => Promise<PreStepDecision>,
    ) => Promise<PreStepDecision>,
  ): Disposer;
  on(
    event: "agent/turn-stopping",
    listener: (payload: TurnStoppingPayload) => Promise<void> | void,
  ): Disposer;
  on(
    event: "tools/pre-execute",
    listener: (
      exec: ToolExecution,
      next: () => Promise<PreToolDecision>,
    ) => Promise<PreToolDecision>,
  ): Disposer;
  readonly systemPrompt: SystemPromptService;
  /** dsh 自带的工具注册服务，0.2.1 与 0.2.2 都有。 */
  readonly tools: ToolRegistry;
  readonly logger: LoggerService;
}
