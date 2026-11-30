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
export {};
