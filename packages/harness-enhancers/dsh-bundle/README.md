# Quetzalcoatl 的 dsh 适配包

`@quetzalcoatl/dsh-bundle` 把 DeepSeek Harness（`dsh`）接到本机的 Quetzalcoatl 守护进程上。
它是标准 dsh bundle：一个 `package.json` 里的 `dsh.bundle.patch` 指向 `cordis.patch.yml`，
补丁往宿主树里插入一个 Cordis 插件（`./lib/index.js`）。

适配包只做宿主适配。守护进程由安装器登记的自启任务托管，与 dsh 的启停无关；
适配包也不下载、不升级任何东西，更新只由安装器完成。

## 安装

两条路径产生同样的磁盘结果：

1. **安装器优先**（推荐）：运行 Quetzalcoatl 的安装器。若本机装有 dsh，安装器会把同版本的
   适配包 `.tgz` 装进指定 profile，于是 `dsh plugin list` 里就能看到它。
2. **dsh 优先**（已有完整运行时的人）：

   ```sh
   dsh plugin --profile <profile> add @quetzalcoatl/dsh-bundle
   ```

   或直接装发布页挂出的 `.tgz`：

   ```sh
   dsh plugin --profile <profile> add ./quetzalcoatl-2.1.0-dsh-bundle.tgz
   ```

`dsh plugin add` 会把本包列进该 profile 的 `dsh.profile.bundles` 并立即生效。

安装期**不跑任何脚本**：没有 `install` / `postinstall` / `prepare`，不需要批准构建脚本，
也不需要联网拉原生载荷。

## 它做什么

插件不写业务逻辑，每个挂点都把 dsh 的事件改写成 `qz hook --host dsh` 认得的样子：

| dsh 挂点 | 交给 qz 的事件 | 作用 |
| --- | --- | --- |
| `agent/created`（会话创建时，早于首轮请求组装） | `SessionStart` | 取回核心，作为本会话的动态上下文（`systemPrompt.context`） |
| `agent/pre-step`（每次提交） | `UserPromptSubmit` | 认出你亲口说的「记住、纠正、别再提、忘掉」，取回相关往事 |
| `tools/pre-execute` | `PreToolUse` | 给我们的工具登记所属会话；拦下模型在命令行里调用 `qz hook` / `qz mcp` / `qz statusline` |
| `agent/turn-stopping` | `Stop` | 回合结束登记相处记录；清掉只属于这一轮的往事 |

MCP 工具在插件启动时用 `ctx.mcpManager.register("quetzalcoatl", …)` 登记为
`qz mcp --host dsh`。补丁里不写命令路径，因此升级、换目录都不会失效。

`terminal_send` 的 `text` 与 shell 的 `command` 走同一份守卫：把 `qz hook` 打进持久终端
和写进 bash 命令一样会被拒。这条守卫是本地纯函数，守护进程不在时同样成立。

### 纪律

- **失败放行**：找不到 `qz`、守护进程不可达、4 秒超时、答复不是 JSON，都按「这次没有他」处理，
  宿主照常工作。
- **子代理与受管运行不挂**：`session.header.origin === "subagent"` 或 `delegationDepth > 0` 的会话
  不注入核心、不登记钩子；带 `QUETZALCOATL_MANAGED_RUN` 的进程整个插件空转。
- **cwd 用真的**：所有钩子事件带 `session.header.cwd`，不用 `process.cwd()` 代替。
- **只认用户亲手打的字**：只有来源是 `user` 的消息会进入 `UserPromptSubmit`。

## `qz` 从哪来

按顺序找，先到先得：

1. `QUETZALCOATL_QZ` 环境变量；
2. `<QUETZALCOATL_HOME>/install/receipt.json` 里记下的路径（`<QUETZALCOATL_HOME>` 默认
   `~/.quetzalcoatl`，Windows 为 `%LOCALAPPDATA%\Quetzalcoatl`）；
3. 平台子包 `@quetzalcoatl/dsh-bundle-<os>-<arch>` 携带的 `qz` / `qz.exe`（`require.resolve`）；
4. `PATH` 里的 `qz` / `qz.exe`（最后的兜底，不作为可靠依赖）。

找到后会把路径补写回已有的 `receipt.json`，让下一次不必再猜；回执不存在时不会新建，
避免留下半装状态。

平台子包 `platform/{win32-x64,linux-x64,linux-arm64}` 在仓库里只有清单和 README，
`qz` 载荷由发布流水线装进同一个版本号的包，与完整版同源。

## 卸载

`dsh plugin remove` 只摘掉适配层：不再注入核心、不再登记 MCP、不再转交钩子。
守护进程继续运行，海、密钥与回执逐字节不动。

删除 Quetzalcoatl 本体是另一个动作，由安装器的卸载流程负责；它会先摘掉适配层，
再删除程序与自启任务，同样保留数据目录。

## 宿主版本与类型来源

`engines.dsh` 覆盖整个 0.2.x：`>=0.2.0 <0.3.0`；`engines.node` 为 `>=24.9.0`。

本包不把 dsh 当依赖安装，`src/dsh-types.ts` 是手写的最小类型，字段逐条对齐
**dsh 0.2.2-rc.5** 的已发布源码：

| 用到的部分 | 来源 |
| --- | --- |
| `Context.on` / `logger` | `@deepseek-ai/cordis` |
| `agent/created`、`agent/pre-step`、`agent/turn-stopping` | `@deepseek-ai/dsh-agent` 的 `runtime-types.ts` |
| `Session.header`（`cwd` / `origin` / `delegationDepth`） | `@deepseek-ai/dsh-session` 的 `types.ts` |
| `systemPrompt.context()` | `@deepseek-ai/dsh-system-prompt` |
| `PreToolDecision`、`ToolExecution` | `@deepseek-ai/dsh-tools` 的 `contracts.ts` |
| `mcpManager.register(name, entry)` | `@deepseek-ai/dsh-mcp-manager` |
| `dsh.bundle.patch` | `@deepseek-ai/dsh-package-manifest` 与 `@deepseek-ai/dsh-app-boot` 的 `profile.ts` |

升级 dsh 时按上表重新核对；不要把这些形状当成长期契约。

## 已知限制

- **需要 profile 里有 MCP 管理器**：补丁按设计把 `mcpManager` 与 `systemPrompt` 一起列为注入依赖。
  只装 `@deepseek-ai/dsh-base` 的 profile（例如 `dsh plugin --profile t add` 初始化出的 `t`）
  没有 MCP 插件，适配层会停在 `pending (waiting for service: mcpManager)`，核心也不会注入。
  `web` / 桌面版 profile 自带 `@deepseek-ai/dsh-mcp-manager`，不受影响。
- **往事晚一步**：dsh 在 `agent/pre-step` 之前就完成了本步的系统提示组装，所以
  `UserPromptSubmit` 取回的往事要到本回合的下一步（或下一次组装）才进入模型上下文。
  核心不受影响：它在 `agent/created` 取回，并在首轮组装前就注册好了。
- 平台子包目前没有 `qz` 载荷；在发布流水线装上之前，入口 B 只能依赖第 2、4 条定位方式。
- npm 发布需要凭据；当前只产出 `.tgz` 挂到发布页，`npm publish` 记为阻塞项。

## 本地开发

```sh
npm install
npm run build      # tsc -> lib/
npm test           # node --test test/
npm pack --dry-run # 只应包含 lib/、cordis.patch.yml、package.json、README.md、LICENSE
```

许可证：Apache-2.0。
