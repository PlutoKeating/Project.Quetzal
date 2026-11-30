// 把一次事件交给本机的 `qz hook`，拿回它的 JSON 答复。
//
// 纪律：这里绝不挡宿主的路。找不到 qz、qz 立刻退出、输入写不进去（EPIPE）、
// 超时、输出不是 JSON —— 一律当作「没有答复」（null），绝不抛出。

import { spawn } from "node:child_process";

/** `qz hook --host dsh` 的默认上限；宿主给钩子的时间更长，这里先一步放弃。 */
export const HOOK_TIMEOUT_MS = 4_000;

/** 读回的答复上限，防止异常输出撑爆适配层。 */
const MAX_OUTPUT_BYTES = 1_000_000;

/** 解析后的事件答复。 */
export type HookReply = Record<string, unknown>;

/** 一次调用的可注入形状（测试用假 qz，生产用真实 qz 路径）。 */
export interface HookOptions {
  /** 可执行文件路径；测试里可以换成 `process.execPath`。 */
  readonly command: string;
  /** 参数，默认 `["hook", "--host", "dsh"]`。 */
  readonly args?: readonly string[];
  /** 等待答复的时限，默认 {@link HOOK_TIMEOUT_MS}。 */
  readonly timeoutMs?: number;
}

function parseReply(text: string): HookReply | null {
  const trimmed = text.trim();
  if (trimmed === "") return null;
  let parsed: unknown;
  try {
    parsed = JSON.parse(trimmed);
  } catch {
    return null;
  }
  if (typeof parsed !== "object" || parsed === null || Array.isArray(parsed)) return null;
  return parsed as HookReply;
}

/**
 * 运行一次钩子调用。
 * @param event 交给 qz 的宿主事件。
 * @param options 可执行文件、参数与时限。
 * @returns 解析后的答复；任何失败都是 null。
 */
export function runHook(event: unknown, options: HookOptions): Promise<HookReply | null> {
  return new Promise((resolve) => {
    let settled = false;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const finish = (value: HookReply | null): void => {
      if (settled) return;
      settled = true;
      if (timer !== undefined) clearTimeout(timer);
      resolve(value);
    };

    let payload: string;
    try {
      payload = JSON.stringify(event);
    } catch {
      finish(null);
      return;
    }

    try {
      const child = spawn(options.command, [...(options.args ?? ["hook", "--host", "dsh"])], {
        stdio: ["pipe", "pipe", "ignore"],
        windowsHide: true,
      });
      timer = setTimeout(() => {
        child.kill();
        finish(null);
      }, options.timeoutMs ?? HOOK_TIMEOUT_MS);

      let out = "";
      child.stdout?.setEncoding("utf8");
      child.stdout?.on("data", (chunk: string) => {
        if (out.length < MAX_OUTPUT_BYTES) out += chunk;
      });
      child.on("error", () => {
        finish(null);
      });
      child.on("close", () => {
        finish(parseReply(out));
      });
      // 子进程可能还没读完输入就退出了；没有这个处理器，EPIPE 会变成未捕获异常。
      // 只吞掉错误，不在这里下结论：答复仍由 close 或超时决定。
      child.stdin?.on("error", () => {});
      child.stdin?.end(payload);
    } catch {
      finish(null);
    }
  });
}
