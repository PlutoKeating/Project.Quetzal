import type { SessionHeader, ToolExecution, UserMessage } from "./dsh-types.js";
/** 拒绝时的说明。 */
export declare const HOST_ONLY_DENIAL = "\u8FD9\u4E9B\u662F\u5BBF\u4E3B\u81EA\u5DF1\u8C03\u7528\u7684\u5165\u53E3\uFF0C\u4E0D\u80FD\u5728\u547D\u4EE4\u884C\u91CC\u8C03\u7528\u3002\u8981\u8BB0\u4F4F\u3001\u7EA0\u6B63\u6216\u5FD8\u6389\u4EC0\u4E48\uFF0C\u8BF7\u7528\u5BF9\u5E94\u7684\u5DE5\u5177\uFF0C\u5E76\u7531\u7528\u6237\u4EB2\u53E3\u8BF4\u51FA\u6765\u3002";
/**
 * 子代理会话？子代理不注入核心、不登记钩子。
 * @param header dsh 会话头。
 * @returns 该会话是否由委派产生。
 */
export declare function isSubagentSession(header: SessionHeader): boolean;
/**
 * 会话的真实工作目录。
 * @param header dsh 会话头。
 * @param fallback 宿主没有记录 cwd 时的兜底值。
 * @returns 会话创建时的绝对工作目录。
 */
export declare function sessionCwd(header: SessionHeader, fallback: string): string;
/**
 * 取出一次调用里真正会进 shell 的命令：`command`（字符串或参数组）。
 * @param args 工具参数，形状随宿主工具而定。
 * @returns 待检查的命令片段，按出现顺序。
 */
export declare function commandTargetsOf(args: unknown): string[];
/** `terminal_send` 把文字直接写进持久终端，同样可以打出 `qz hook`。 */
export declare function isTerminalSend(toolName: string): boolean;
/**
 * 一次调用里可以被用来冒充的入口：shell 命令，以及 `terminal_send` 的 text。
 * @param toolName 宿主看到的工具名。
 * @param args 工具参数。
 * @returns 待检查的文字片段。
 */
export declare function shellTargetsOf(toolName: string, args: unknown): string[];
/**
 * 一条命令行（或终端输入）是否在调用只供宿主使用的 `qz` 子命令。
 * @param text 命令行或终端要送出的文字。
 * @returns 命中时返回 true。
 */
export declare function callsHostOnlyEntry(text: string): boolean;
/**
 * 这次工具调用是否必须被拒。
 * @param toolName 宿主看到的工具名。
 * @param args 工具参数。
 * @returns 需要拒绝时返回说明，否则 null。
 */
export declare function denyReasonFor(toolName: string, args: unknown): string | null;
/**
 * 宿主的哪个工具是我们自己的 MCP 工具。
 * @param toolName 宿主看到的工具名。
 * @returns 去掉前缀后的工具名，或 null。
 */
export declare function ownToolName(toolName: string): string | null;
/** 会话内属于某次钩子调用的事件来源。 */
export interface HookSession {
    readonly id: string;
    readonly cwd: string;
}
/**
 * 从一次工具调用里取出钩子要用的会话。
 * @param exec 工具调用。
 * @param fallbackCwd 会话头没有 cwd 时的兜底目录。
 * @returns 会话 id 与实际工作目录，或 null。
 */
export declare function hookSessionOf(exec: ToolExecution, fallbackCwd: string): HookSession | null;
/**
 * 只认用户亲手打的字：来源是 `user` 的消息里的文字块。
 * @param messages 本步取出的消息。
 * @returns 拼好的提示词文本，可能为空串。
 */
export declare function typedText(messages: readonly UserMessage[]): string;
