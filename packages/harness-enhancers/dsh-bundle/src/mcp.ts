// 直接注册 dsh 工具，再用一次性 stdio JSON-RPC 调用 `qz mcp`。
// 不使用 mcpManager（0.2.2 才有），也不使用 dsh-mcp-client（其 peer 声明不接受 0.2.1）。

import { spawn } from "node:child_process";
import { defineTool } from "@deepseek-ai/dsh-tools";

export interface ToolsContext {
  readonly tools: { register(tool: unknown): void };
}

export function callMcpTool(qz: string, tool: string, args: Record<string, unknown>, timeoutMs = 10_000): Promise<string> {
  return new Promise((resolve) => {
    const child = spawn(qz, ["mcp", "--host", "dsh"], { stdio: ["pipe", "pipe", "ignore"] });
    let buffer = "";
    let done = false;
    const finish = (text: string): void => {
      if (done) return;
      done = true;
      clearTimeout(timer);
      child.kill();
      resolve(text);
    };
    const timer = setTimeout(() => finish("工具调用超时"), timeoutMs);
    child.on("error", () => finish("无法启动 qz mcp"));
    child.stdin.on("error", () => finish("qz mcp 已退出"));
    child.stdout.setEncoding("utf8");
    child.stdout.on("data", (chunk: string) => {
      buffer += chunk;
      for (;;) {
        const newline = buffer.indexOf("\n");
        if (newline < 0) break;
        const line = buffer.slice(0, newline).trim();
        buffer = buffer.slice(newline + 1);
        if (line === "") continue;
        try {
          const value: unknown = JSON.parse(line);
          if (typeof value !== "object" || value === null) continue;
          const record = value as Record<string, unknown>;
          if (record["id"] !== 2) continue;
          const result = record["result"] as Record<string, unknown> | undefined;
          const content = result?.["content"];
          if (Array.isArray(content)) {
            const text = content
              .filter((part): part is Record<string, unknown> => typeof part === "object" && part !== null)
              .map((part) => part["text"])
              .filter((part): part is string => typeof part === "string")
              .join("\n");
            finish(text);
            return;
          }
          if (record["error"] !== undefined) {
            finish(JSON.stringify(record["error"]));
            return;
          }
        } catch {
          /* 忽略非 JSON 行 */
        }
      }
    });
    child.on("close", () => finish("qz mcp 没有返回结果"));
    const send = (value: Record<string, unknown>): void => { child.stdin.write(`${JSON.stringify(value)}\n`); };
    send({ jsonrpc: "2.0", id: 1, method: "initialize", params: { protocolVersion: "2025-06-18", capabilities: {}, clientInfo: { name: "quetzalcoatl-dsh", version: "1" } } });
    send({ jsonrpc: "2.0", method: "notifications/initialized" });
    send({ jsonrpc: "2.0", id: 2, method: "tools/call", params: { name: tool, arguments: args } });
  });
}

interface ToolSpec {
  readonly short: string;
  readonly description: string;
  readonly parameters: Record<string, { type: "string"; required?: true; description: string }>;
}

const SPECS: ToolSpec[] = [
  { short: "recall", description: "查往事与出处", parameters: { query: { type: "string", required: true, description: "要查的内容" } } },
  { short: "remember", description: "记住用户亲口说的一件事", parameters: { text: { type: "string", required: true, description: "要记住的内容" } } },
  { short: "correct", description: "纠正一条已有记忆", parameters: { text: { type: "string", required: true, description: "纠正内容" } } },
  { short: "mute", description: "让一条记忆不再主动提起", parameters: { text: { type: "string", required: true, description: "不再提的内容" } } },
  { short: "forget", description: "抹除一条记忆", parameters: { text: { type: "string", required: true, description: "要抹除的内容" } } },
  { short: "why", description: "解释这一轮带入了哪些记忆与出处", parameters: {} },
  { short: "learned", description: "列出记了什么", parameters: {} },
  { short: "delegate", description: "交办一件需要完成并验收的事", parameters: { task: { type: "string", required: true, description: "任务描述" } } },
  { short: "delegate_status", description: "查看交办任务的进展", parameters: {} },
];

export function registerTools(ctx: ToolsContext, qz: string): void {
  for (const spec of SPECS) {
    const name = `mcp__quetzalcoatl__${spec.short}`;
    ctx.tools.register(defineTool({
      name,
      description: spec.description,
      parameters: spec.parameters,
      output: {
        schema: { type: "string" },
        render: (_args: unknown, value: string) => [{ type: "text", text: value }],
      },
      execute: async (args: Record<string, unknown>) => callMcpTool(qz, spec.short, args),
    }));
  }
}
