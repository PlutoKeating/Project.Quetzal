# DeepSeek Harness 官方插件格式、加载与生命周期（截至 2026-12-01）

研究基线为 DeepSeek 官方仓库 `deepseek-ai/deepseek-harness` 的 `841f76d3c51966375ebed9b25512ebce4ac02079`（`v0.2.3-alpha.3`，2026-11-28），并核对官方文档、对应源码、npm 文档及少量社区目录。下文以 **[官方事实] / [源码推断] / [社区做法] / [建议]** 区分证据性质；没有把 Claude Code、OpenCode 或其他 harness 的规范套用到 dsh。

## dsh 插件是 npm package、本地目录、JS/TS 文件，还是其它形式？精确结构与最小例子是什么？

### Takeaway

dsh 要区分两层概念：**逻辑插件**是导出 `apply` 的 Cordis JS/TS 模块（也支持对象和 class）；**可分发给用户安装的标准单元**是声明 `dsh.bundle.patch` 的 npm bundle 包，包内带一个或多个 Cordis patch 文件及其引用的代码。单个 TS 文件可通过 `--patch` 做本地开发加载，但它本身不是完整的可安装 bundle；profile 则是另一种 manifest，不能与 bundle 混为一谈。

### Cited Findings

- **[官方事实] 逻辑插件的函数形式**：导出可选 `name`、`inject` 和 `apply(ctx, config)`；`apply` 在依赖服务就绪后运行。还支持默认导出对象 `{ name, inject, apply }`，或继承 `Service` 的 class。最小开发插件只需要一个 TS 模块，再由 overlay 的 `insert` 行引用其绝对路径。— [Your first plugin：What is a plugin / Three plugin forms](https://github.com/deepseek-ai/deepseek-harness/blob/841f76d3c51966375ebed9b25512ebce4ac02079/docs/user/develop/basic/index.md#L15-L29)、[同文 Three plugin forms](https://github.com/deepseek-ai/deepseek-harness/blob/841f76d3c51966375ebed9b25512ebce4ac02079/docs/user/develop/basic/index.md#L105-L138)
- **[官方事实] 标准安装包是 bundle**：官方教程明确称 bundle 为“an npm package that ships a configuration layer”，profile 为 `$DSH_HOME/profiles/<name>` 下的可运行组合，二者“Nothing is both”。bundle 用 `dsh.bundle`，profile 用 `dsh.profile.bundles`。— [Package and install a plugin：Two concepts, two manifests](https://github.com/deepseek-ai/deepseek-harness/blob/841f76d3c51966375ebed9b25512ebce4ac02079/docs/user/develop/basic/publish.md#L9-L16)
- **[官方事实] 官方最小包结构**为 `package.json`、`cordis.patch.yml`、`index.js`；`dsh.bundle.patch` 可以是单个相对路径，也可以是有序路径数组。没有 `dsh.bundle` 的 npm 包仍可安装为普通依赖，但不会激活任何配置层，并会产生警告。— [Bundle manifest 与目录树](https://github.com/deepseek-ai/deepseek-harness/blob/841f76d3c51966375ebed9b25512ebce4ac02079/docs/user/develop/basic/publish.md#L18-L64)
- **[官方事实] 可直接套用的最小例子**（依照官方教程，额外加入官方建议的 `engines.dsh`）：

  ```json
  // package.json
  {
    "name": "dsh-hello-plugin",
    "version": "0.1.0",
    "type": "module",
    "main": "index.js",
    "files": ["index.js", "cordis.patch.yml"],
    "engines": { "dsh": ">=0.2.0 <0.3.0" },
    "dsh": { "bundle": { "patch": "./cordis.patch.yml" } }
  }
  ```

  ```yaml
  # cordis.patch.yml
  - insert:
      - id: hello
        name: dsh-hello-plugin
  ```

  ```js
  // index.js
  export const name = 'hello-plugin'
  export function apply() {
    console.log('[hello-plugin] plugin loaded!')
  }
  ```

  安装：`dsh plugin --profile demo add ./hello-plugin`；检查：`dsh --profile demo --dump-config`；移除：`dsh plugin --profile demo remove dsh-hello-plugin`。— [官方最小 manifest、patch 与入口](https://github.com/deepseek-ai/deepseek-harness/blob/841f76d3c51966375ebed9b25512ebce4ac02079/docs/user/develop/basic/publish.md#L26-L66)、[安装与 profile 结果](https://github.com/deepseek-ai/deepseek-harness/blob/841f76d3c51966375ebed9b25512ebce4ac02079/docs/user/develop/basic/publish.md#L77-L118)
- **[官方事实] 配置不是另一份专有 manifest**：插件导出同名 `Config` 类型和 Schemastery schema，patch 行的 `config:` 传值；加载时校验并填默认值。`inject` 是 Cordis 服务依赖，不要与 npm `dependencies` 混淆。— [Plugin configuration](https://github.com/deepseek-ai/deepseek-harness/blob/841f76d3c51966375ebed9b25512ebce4ac02079/docs/user/develop/basic/config.md#L7-L45)、[Services and dependencies](https://github.com/deepseek-ai/deepseek-harness/blob/841f76d3c51966375ebed9b25512ebce4ac02079/docs/user/develop/framework/service.md#L19-L32)
- **[官方事实] 浏览器端还有可选第二入口**：包声明 `dsh.client: { platform: "web" }`，并从 `exports["./client"]` 导出已构建的浏览器 bundle；Host 扫描活动 Loader 行，生成 `window.__DSH_BOOT__` 图并通过 `/plugins` 提供资源。它不是所有插件都必须有的入口。— [Client Modules：The scan](https://github.com/deepseek-ai/deepseek-harness/blob/841f76d3c51966375ebed9b25512ebce4ac02079/docs/subsystems/client-modules.md#L99-L107)、[Declaring a client plugin](https://github.com/deepseek-ai/deepseek-harness/blob/841f76d3c51966375ebed9b25512ebce4ac02079/packages/client/modules/README.md#L25-L35)
- **[官方事实] 公开 `dsh` manifest 的类型面很小**：`manifestVersion?: 1`、`bundle`、`profile`、`client`；bundle 字段为 `patch`、可选 `platforms`、`listedByDefault`。没有一个必填的独立 `dsh-plugin.json`。— [`DshManifest` / `DshBundleManifest` 源码](https://github.com/deepseek-ai/deepseek-harness/blob/841f76d3c51966375ebed9b25512ebce4ac02079/packages/util/package-manifest/src/types.ts#L31-L41)、[bundle/profile/client 字段](https://github.com/deepseek-ai/deepseek-harness/blob/841f76d3c51966375ebed9b25512ebce4ac02079/packages/util/package-manifest/src/types.ts#L70-L100)

### Inferences

- **[源码推断]** 对第三方分发，最稳妥的交付物是**预构建 npm tarball/package**，而不是让安装端直接执行 TS。单文件 TS 教程适合源码 checkout 中的开发；生产包应以 Node 可导入的 JS 入口及 `files` 白名单为准。
- **[建议]** 一个 bundle 可以包含多个插件行和多个子路径入口；把 npm 包当“配置层 + 代码闭包”，把每个 `apply` 模块当实际能力单元，能避免把 bundle、plugin row、profile 三个层级混写。

### Gaps

- 官方最小教程没有规定统一目录名 `src/`、`lib/` 或特定打包器；只规定 manifest、patch 和可解析的模块入口。TS 到 JS 的构建布局由作者选择。

## `cordis.patch.yml` 是否是官方标准安装方式，还是 Quetzalcoatl 利用的配置机制？

### Takeaway

`cordis.patch.yml` 是 **dsh 官方的一等标准机制**，不是 Quetzalcoatl 私有约定：bundle 用它声明贡献层，profile 和 Harness home 也用它做用户覆盖层。官方安装命令会自动把有 `dsh.bundle` 的包追加到 profile 的 bundle 列表，而不是要求用户手抄 YAML。

### Cited Findings

- **[官方事实]** 官方发布教程直接规定 bundle 根目录的 `cordis.patch.yml`，安装后 profile 同时具有 `package.json` 和自己的 `cordis.patch.yml`；用户层在所有 bundle 之后应用。— [官方 bundle/profile 教程](https://github.com/deepseek-ai/deepseek-harness/blob/841f76d3c51966375ebed9b25512ebce4ac02079/docs/user/develop/basic/publish.md#L18-L75)
- **[官方事实] 层顺序**为：profile 的 `dsh.profile.bundles` 顺序 → profile `cordis.patch.yml` → `$DSH_HOME/cordis.patch.yml` → 命令行每个 `--patch`。后者按行覆盖前者；对已有行设置 `config` 是**整值替换，不是深合并**。home patch 是机器级、跨全部 profile 的偏好，优先级高于单 profile patch。— [The loading order](https://github.com/deepseek-ai/deepseek-harness/blob/841f76d3c51966375ebed9b25512ebce4ac02079/docs/user/develop/basic/publish.md#L120-L136)
- **[官方事实]** patch 可以 `insert` 新行，或按 `id` 修改已有行；插入模块名可为绝对路径、file URL、包说明符，patch 相对的 `./`、`../` 会转换为 file URL。— [App boot：Profiles](https://github.com/deepseek-ai/deepseek-harness/blob/841f76d3c51966375ebed9b25512ebce4ac02079/packages/boot/app-boot/README.md#L62-L70)
- **[官方事实]** `dsh plugin --profile <name> ...` 是把参数转发给 profile 目录内 pnpm 的官方管理命令；开启 HMR 时会监听 manifest、profile/home patch 和 overlays 并重组，未启用 HMR 时通常需重启。— [`@deepseek-ai/dsh` CLI：Profiles](https://github.com/deepseek-ai/deepseek-harness/blob/841f76d3c51966375ebed9b25512ebce4ac02079/apps/cli/README.md#profiles)

### Inferences

- **[建议]** Quetzalcoatl 若生成 `cordis.patch.yml`，应把它称为“使用 dsh 官方覆盖层”，而不是自创插件格式；自动安装优先调用官方 `dsh plugin` / Plugin Manager，手工写 patch 只用于确需覆盖行的场景。
- **[建议]** 因整值替换语义，自动生成覆盖配置时必须保留目标行仍需的全部字段；不要假定只写一个键会与 bundle 默认深合并。

### Gaps

- 无。官方文档对这一点没有歧义。

## 官方是否定义打包产物、发布 registry、签名、权限声明、自动更新？

### Takeaway

官方定义了 npm 包/tarball 形态，并允许 npm registry、Git、目录和 tarball 安装；另有**实验性的自定义 JSON 插件索引格式**，但没有随 dsh 提供一个默认公共索引源。当前公开 manifest 未定义 dsh 专属签名或能力权限声明；更新是用户/管理面显式执行的事务，不是标准插件自动更新机制。

### Cited Findings

- **[官方事实] 发布不是必须上 npm**：可直接 `github:you/hello-plugin` 安装；若希望免安装端构建，官方建议发布含 `lib/` 的 npm 包，或以 `pnpm pack` 产出 `.tgz` 后安装。— [Installing from GitHub / built artifacts](https://github.com/deepseek-ai/deepseek-harness/blob/841f76d3c51966375ebed9b25512ebce4ac02079/docs/user/develop/basic/publish.md#L161-L186)
- **[官方事实] registry 行为**：Plugin Manager 用 `pnpm view` / `pnpm add`，支持配置 registry 和 fallback，默认 fallback 文档列为 `https://registry.npmmirror.com/`；这不是一个独立的 dsh 包格式。— [Plugin Manager registry configuration](https://github.com/deepseek-ai/deepseek-harness/blob/841f76d3c51966375ebed9b25512ebce4ac02079/packages/boot/plugin-manager/README.md#L66-L70)、[配置表](https://github.com/deepseek-ai/deepseek-harness/blob/841f76d3c51966375ebed9b25512ebce4ac02079/packages/boot/plugin-manager/README.md#L87-L105)
- **[官方事实] 自定义索引**是一个静态托管 JSON（`format: 1`），列 npm 或固定 commit 的 Git 来源、版本、兼容范围、标题和图标；官方明确写道“DSH ships no index source”，索引内容属于第三方，DSH 校验格式但不验证其声明。— [Plugin indexes：Summary / Turn on Discover](https://github.com/deepseek-ai/deepseek-harness/blob/841f76d3c51966375ebed9b25512ebce4ac02079/docs/user/guide/plugin-market.md#L5-L34)、[Index format](https://github.com/deepseek-ai/deepseek-harness/blob/841f76d3c51966375ebed9b25512ebce4ac02079/docs/user/guide/plugin-market.md#L104-L139)
- **[官方事实] 有显式更新事务**：`listVersions()` 查更新版本，`updateBundle()` 安装精确的新版本；Git 更新要求完整 40 位 commit，registry 更新保存精确版本。HMR 下先停旧插件再装新版，失败会尝试恢复旧版；无 HMR 时报告 `restart-required`。— [`listVersions` / update eligibility](https://github.com/deepseek-ai/deepseek-harness/blob/841f76d3c51966375ebed9b25512ebce4ac02079/packages/boot/plugin-manager/README.md#L56-L60)
- **[官方事实] 公开 manifest 没有权限列表**：公开字段只有格式版本、bundle/profile/client、兼容版本、平台、展示信息等，不含文件系统、网络、进程、凭据等 capability 权限声明。— [`DshManifest` 类型源码](https://github.com/deepseek-ai/deepseek-harness/blob/841f76d3c51966375ebed9b25512ebce4ac02079/packages/util/package-manifest/src/types.ts#L31-L41)、[`DshBundleManifest`](https://github.com/deepseek-ai/deepseek-harness/blob/841f76d3c51966375ebed9b25512ebce4ac02079/packages/util/package-manifest/src/types.ts#L70-L78)
- **[官方事实] Desktop 的签名更新不是插件签名机制**：官方 Desktop 把 Electron shell、匹配 dsh runtime 和 pnpm 作为一个签名更新单元；这属于独立 Desktop 发布管线。— [Desktop key technical decisions：Updates](https://github.com/deepseek-ai/deepseek-harness/blob/841f76d3c51966375ebed9b25512ebce4ac02079/apps/desktop/README.md#L124-L134)
- **[社区做法]** 社区 awesome 目录可以辅助发现，但其自身明确声明“收录不代表官方背书、安全审计或运行兼容”。不能把这些目录当成官方 registry 或签名信任根。— [lwmxiaobei/dsh-plugins README](https://github.com/lwmxiaobei/dsh-plugins#awesome-dsh-plugins)

### Inferences

- **[源码推断]** npm 自身的 tarball integrity、registry 签名/provenance 能力不等同于 dsh 定义了插件签名准入策略；当前 dsh 文档没有把这类验证列为 bundle 加载条件。
- **[建议]** 需要供应链保证时，应在 dsh 标准之外增加锁版本、固定 Git commit、审计和制品验签；不能仅凭 `dsh.bundle` 或社区索引卡片推断插件可信。

### Gaps

- 在上述官方发布教程、Plugin Manager、公开 manifest 类型和插件索引文档中，**未找到 dsh 专属插件签名、签名强制验证、权限声明 schema 或后台自动更新协议**。这不排除 npm/Git 平台自身的通用安全功能。

## 支持哪些 hooks、system prompt/dynamic context、MCP、状态栏、斜杠命令？

### Takeaway

扩展不是通过 manifest 中枚举固定 hook 名，而是 Cordis 服务注册与类型化事件。dsh 官方支持工具、模型/Agent/turn 拦截、prompt section 和动态 user-role context、MCP server 注册、人类斜杠命令，以及可选 Web client 模块；未找到一个跨 Web/Desktop/TUI 的通用“状态栏插件 API”。

### Cited Findings

- **[官方事实] 生命周期**：插件 Fiber 状态为 `PENDING → LOADING → ACTIVE`，失败为 `FAILED`，卸载为 `UNLOADING → DISPOSED`；`inject` 等待服务，服务消失会自动卸载依赖者，服务恢复后重载。`ctx.on`、工具/adapter 注册和 `ctx.effect` 都随插件卸载清理；显式资源清理由 `ctx.effect` 返回 disposer。— [Plugins and lifecycle](https://github.com/deepseek-ai/deepseek-harness/blob/841f76d3c51966375ebed9b25512ebce4ac02079/docs/user/develop/framework/index.md#L7-L63)
- **[官方事实] 主要 Agent/模型/工具扩展点**：架构列出 `agent/pre-step`、已弃用但可用的 `agent/request`、`llm/stream`、`tools/pre-execute`、`tools/execute`、`tools/post-execute` waterfall，以及 serial `agent/turn-stopping`；`agent/created`、`agent/disposed`、`agent/status`、`agent/assistant-stream` 等用于生命周期/流式观察，`session/event` 用于观察持久事实。waterfall listener 必须调用 `next()`，否则就是有意短路。— [Architecture：Events / Turn flow](https://github.com/deepseek-ai/deepseek-harness/blob/841f76d3c51966375ebed9b25512ebce4ac02079/docs/architecture.md#events)、[Event system](https://github.com/deepseek-ai/deepseek-harness/blob/841f76d3c51966375ebed9b25512ebce4ac02079/docs/user/develop/framework/events.md#L56-L106)、[Core agent hooks](https://github.com/deepseek-ai/deepseek-harness/blob/841f76d3c51966375ebed9b25512ebce4ac02079/docs/subsystems/core.md#L876-L916)
- **[官方事实] 工具**：`ctx.tools.register(defineTool({...}))` 注册名称、参数、输出 schema/render 和 `execute`；工具声明进入 prompt assembly。— [Build a tool](https://github.com/deepseek-ai/deepseek-harness/blob/841f76d3c51966375ebed9b25512ebce4ac02079/docs/user/develop/basic/tool.md#L7-L36)
- **[官方事实] system prompt**：`ctx.systemPrompt.section()` 注册有稳定名称和顺序的静态或动态文本，支持 scope、变量插值、替换/退休通知，以及 `complete: true` 的独占完整 prompt。`system-prompt/assemble` 是 presentation waterfall。— [System Prompt：Prompt sections](https://github.com/deepseek-ai/deepseek-harness/blob/841f76d3c51966375ebed9b25512ebce4ac02079/docs/subsystems/system-prompt.md#L44-L88)、[`ctx.systemPrompt` API](https://github.com/deepseek-ai/deepseek-harness/blob/841f76d3c51966375ebed9b25512ebce4ac02079/docs/subsystems/system-prompt.md#L132-L219)
- **[官方事实] dynamic context 与 system prompt 不同**：`ctx.systemPrompt.context()` 注册 `PromptContext`，其快照是**持久化 user-role context**，放在保留历史之后，仅在变化或 compaction 后重记；支持顺序、函数 provider、`required` 和 `interpolate`。另有 `variable()`、`suppressRuntimeContext()` 和 `agent.inject()`（下一次被接纳请求的上下文）。— [Dynamic prompt context](https://github.com/deepseek-ai/deepseek-harness/blob/841f76d3c51966375ebed9b25512ebce4ac02079/docs/subsystems/system-prompt.md#L90-L121)、[Agent.inject](https://github.com/deepseek-ai/deepseek-harness/blob/841f76d3c51966375ebed9b25512ebce4ac02079/docs/subsystems/core.md#L135-L143)
- **[官方事实] MCP 有三条标准组合路径**：在 manager 的 `config.servers` 中配置 stdio 或 streamable-http；用 `@deepseek-ai/dsh-mcp-manager/server` 独立行声明；或插件 `inject = ['mcpManager']` 后调用 `ctx.mcpManager.register()`。插件注册的 server 随插件生命周期卸载，并撤回工具；支持 `${credential:REF}`，不让 secret 直接落配置。— [MCP Manager：Summary / minimal config](https://github.com/deepseek-ai/deepseek-harness/blob/841f76d3c51966375ebed9b25512ebce4ac02079/packages/mcp/mcp-manager/README.md#L10-L50)、[server row](https://github.com/deepseek-ai/deepseek-harness/blob/841f76d3c51966375ebed9b25512ebce4ac02079/packages/mcp/mcp-manager/README.md#L78-L118)、[register from a plugin](https://github.com/deepseek-ai/deepseek-harness/blob/841f76d3c51966375ebed9b25512ebce4ac02079/packages/mcp/mcp-manager/README.md#L126-L146)
- **[官方事实] 斜杠命令**：`ctx.commands.register({ name, description, input?, handler })` 注册小写、无 `/` 前缀的命令；直接作用于目标 Agent，不自动创建模型消息，支持自由文本、附件、Agent scope，运行结果直接由 UI 渲染。UI-less 和 ACP automation 没有此交互面。— [`dsh-commands`：Registering a command](https://github.com/deepseek-ai/deepseek-harness/blob/841f76d3c51966375ebed9b25512ebce4ac02079/packages/interaction/commands/README.md#L25-L60)
- **[官方事实] Web UI 扩展**：`dsh.client` 是官方浏览器模块机制，可带懒加载 JS/CSS、资产和 volatile 配置同步；实验性的 script/style 隔离不是安全边界。— [Client Modules：What the browser loads / live composition](https://github.com/deepseek-ai/deepseek-harness/blob/841f76d3c51966375ebed9b25512ebce4ac02079/packages/client/modules/README.md#L41-L54)、[isolation limitation](https://github.com/deepseek-ai/deepseek-harness/blob/841f76d3c51966375ebed9b25512ebce4ac02079/packages/client/modules/README.md#L171-L187)

### Inferences

- **[建议]** prompt 稳定规则用 `section()`；每步可能变化且需保留于模型历史的事实用 `context()`；针对特定下一次 Agent 输入的补充用 `agent.inject()`。不要把动态信息都硬拼进 persona prefix。
- **[建议]** MCP 集成优先 `mcpManager.register()` 或 server row，避免插件直接改写其他插件/用户的配置；这是官方设计强调的效果所有权。
- **[源码推断]** “状态栏”若指 Web 页脚、Desktop 原生托盘或 TUI 状态行，必须分别使用对应 UI 的扩展点或自有 surface；不能把某一社区 TUI 的状态栏接口当作 dsh 通用标准。

### Gaps

- 对本基线 `docs/`、`packages/`、`apps/` 检索 `status bar` / `statusbar`，**未找到官方跨 surface 的通用状态栏注册服务或 manifest 字段**。Web `dsh.client` 能构建 UI 并不等价于存在统一 status-bar API；具体 UI slot 需另查对应 surface 文档。

## 插件是否能带二进制、声明依赖、执行安装脚本、启动长期后台服务、写用户配置？

### Takeaway

npm 形态允许携带附加文件、声明依赖并使用包管理器生命周期脚本，dsh 对 Git 构建脚本还有显式允许机制；但这些脚本和 Host 插件都以宿主用户权限运行在 agent workspace sandbox 之外。插件可在自身 Fiber 存活期间维护连接、定时器或子进程，却没有标准 OS 服务/开机自启语义；配置写入有 Settings/ConfigEditor 正路，但任意 Host 代码在技术上并不被插件权限清单约束。

### Cited Findings

- **[官方事实] 依赖**：npm `dependencies` / `optionalDependencies` 由 pnpm 安装。官方特别建议：必须与宿主共享实例的 dsh 包同时列入 `peerDependencies` 和 `devDependencies`；独立第三方依赖与无状态 dsh 工具放在 `dependencies`。— [Publish：linked package dependency rules](https://github.com/deepseek-ai/deepseek-harness/blob/841f76d3c51966375ebed9b25512ebce4ac02079/docs/user/develop/basic/publish.md#L103-L109)
- **[官方事实] 二进制/附加文件的 npm 基础能力**：npm `files` 决定 tarball 包含的文件模式，`bin` 可声明可执行入口，`os` / `cpu` 可表达 npm 平台约束；这不是 dsh 专属二进制加载器。— [npm package.json：files](https://docs.npmjs.com/cli/v11/configuring-npm/package-json#files)、[bin](https://docs.npmjs.com/cli/v11/configuring-npm/package-json#bin)、[os/cpu](https://docs.npmjs.com/cli/v11/configuring-npm/package-json#os)
- **[官方事实] dsh 平台声明**：`dsh.bundle.platforms` 可限制 Node Host 平台（如 `darwin`、`linux`、`win32`，另有 `wsl`）；省略表示所有平台。它只决定 bundle 是否被 Host 接受，不解决 CPU 架构、动态库或代码签名。— [App boot：bundle platforms](https://github.com/deepseek-ai/deepseek-harness/blob/841f76d3c51966375ebed9b25512ebce4ac02079/packages/boot/app-boot/README.md#L60-L60)
- **[官方事实] 安装脚本**：Git 安装拿源码而非构建产物，不会自动跑普通 `build`；作者应提供自包含 `prepare`，用户在 pnpm ≥10 下还需把精确包键加入 profile `pnpm-workspace.yaml` 的 `allowBuilds`。官方明确把该允许视为“在 agent sandbox 外、以安装时代码执行权限”运行，并建议固定 commit。— [Publish：build-script catch](https://github.com/deepseek-ai/deepseek-harness/blob/841f76d3c51966375ebed9b25512ebce4ac02079/docs/user/develop/basic/publish.md#L161-L186)
- **[官方事实] 脚本审批持久化与风险**：pnpm 11 下 Plugin Manager 可报告 `pendingBuilds`，Web 提供“Allow these scripts and retry”；允许项保存在该 profile，命令具有 host user 权限，版本豁免不会授权依赖脚本。— [Plugin Manager：build approval](https://github.com/deepseek-ai/deepseek-harness/blob/841f76d3c51966375ebed9b25512ebce4ac02079/packages/boot/plugin-manager/README.md#L74-L85)
- **[官方事实] 长期工作的生命周期边界**：官方示例支持 interval/network connection 等通过 `ctx.effect` 建立，并在卸载时清理；插件卸除、禁用、依赖服务消失和进程退出都不是独立 OS daemon 生命周期。— [Your first plugin：Automatic cleanup](https://github.com/deepseek-ai/deepseek-harness/blob/841f76d3c51966375ebed9b25512ebce4ac02079/docs/user/develop/basic/index.md#L66-L84)、[Dispose semantics](https://github.com/deepseek-ai/deepseek-harness/blob/841f76d3c51966375ebed9b25512ebce4ac02079/docs/user/develop/framework/index.md#L78-L107)
- **[官方事实] Host 权限**：Plugin Manager 文档明确写道 installed Host code “executes in-process outside the workspace sandbox”；SAFETY 还警告第三方插件可接触暴露给进程的网络、进程、凭据和文件。— [Plugin Manager：Use this package](https://github.com/deepseek-ai/deepseek-harness/blob/841f76d3c51966375ebed9b25512ebce4ac02079/packages/boot/plugin-manager/README.md#L28-L33)、[SAFETY](https://github.com/deepseek-ai/deepseek-harness/blob/841f76d3c51966375ebed9b25512ebce4ac02079/SAFETY.md#L5-L23)
- **[官方事实] 配置写入正路**：插件用 Schemastery `Config` 声明配置，`.volatile()` 字段可由 Settings 表单修改；Settings 校验完整 Config、防 stale revision，并通过活动 profile 的 Cordis patch 持久化。MCP 插件则被明确指导调用 `register()`，而不是写配置。— [Settings README](https://github.com/deepseek-ai/deepseek-harness/blob/841f76d3c51966375ebed9b25512ebce4ac02079/packages/settings/settings/README.md#L10-L39)、[MCP plugin registration rationale](https://github.com/deepseek-ai/deepseek-harness/blob/841f76d3c51966375ebed9b25512ebce4ac02079/packages/mcp/mcp-manager/README.md#L126-L146)

### Inferences

- **[源码推断] 可以随包带原生二进制**，因为 npm 包可包含任意发布文件且 Host 插件能使用 Node 文件/进程能力；但 dsh 标准只提供包与生命周期，不替作者解决二进制选择、下载校验、动态库依赖、quarantine/notarization、代码签名或 ABI 兼容。
- **[源码推断] 可以写用户配置，但这不等于安全受控**：Node Host 代码可执行任意用户级文件写入；受支持的配置产品路径是自身 Config + Settings/ConfigEditor，或特定服务提供的注册 API。直接改 profile/home patch 会绕过这些服务的事务、revision 和生命周期协调，除非就是在实现受信管理器。
- **[源码推断] 可启动子进程，但不保证成为可靠长期服务**：`ctx.effect` 能管理插件拥有的资源；没有标准契约保证 dsh 退出后守护、崩溃后由 OS 重启、登录自启、跨 dsh 升级存活或对孤儿进程回收。
- **[建议]** 若要免安装脚本，优先发布各平台预构建制品；若必须构建，固定 commit、最小化 `prepare`，并把脚本允许当作完整代码执行授权，而不是普通依赖安装。

### Gaps

- 未找到官方 dsh 级的二进制命名/目录规范、哈希/签名声明、自动下载协议、OS service manifest、登录自启 API 或插件卸载时通用“清理任意外部状态”的事务保证。

## 加载作用域、profile 行为、版本兼容与权限边界是什么？

### Takeaway

安装作用域是**指定 profile**，不是单个会话或项目；该 profile 的全部会话共享变化，home patch 跨 profile，命令行 overlay 仅本次调用。兼容检查由 `engines.dsh` 优先、否则由 `@deepseek-ai/dsh*` peer ranges 决定；权限边界非常宽：版本/平台检查不是安全沙箱，Host 插件在进程内、workspace sandbox 外执行。

### Cited Findings

- **[官方事实] profile 目录**包含 `package.json`（外部插件依赖 + 有序 `dsh.profile.bundles`）和用户 `cordis.patch.yml`；内置 `web`、`headless`、`sdk`、`sdk-minimal`、`acp` 是模板，Desktop 是 Electron 所有的保留 profile。— [CLI：Entry modes / Profiles](https://github.com/deepseek-ai/deepseek-harness/blob/841f76d3c51966375ebed9b25512ebce4ac02079/apps/cli/README.md#entry-modes)
- **[官方事实] 影响范围**：Plugin Manager 的变化影响使用该 profile 的每个 session，并跨 session 持久化；profile 内单个插件行可 enable/disable，bundle 选择改变有序列表，Agent preset 行在管理器中只读。— [Plugin Manager：Summary / Use](https://github.com/deepseek-ai/deepseek-harness/blob/841f76d3c51966375ebed9b25512ebce4ac02079/packages/boot/plugin-manager/README.md#L12-L14)、[bundle and row toggles](https://github.com/deepseek-ai/deepseek-harness/blob/841f76d3c51966375ebed9b25512ebce4ac02079/packages/boot/plugin-manager/README.md#L28-L44)
- **[官方事实] HMR**：Web/base 默认可配置热重组，headless/SDK/ACP 默认关闭；无 HMR 的变更通常报告 `restart-required`。代码或配置 HMR 是先卸载旧实例并清理注册，再加载新代码并执行 `apply`。— [Architecture：Profiles and bundles](https://github.com/deepseek-ai/deepseek-harness/blob/841f76d3c51966375ebed9b25512ebce4ac02079/docs/architecture.md#profiles-and-bundles)、[Lifecycle HMR](https://github.com/deepseek-ai/deepseek-harness/blob/841f76d3c51966375ebed9b25512ebce4ac02079/docs/user/develop/framework/index.md#L99-L107)
- **[官方事实] 版本规则**：有 `engines.dsh` 时只看它；否则所有 `@deepseek-ai/dsh` 和 `@deepseek-ai/dsh-*` peer range 必须满足当前 runtime。两者都无则不设约束；非法/空 range 不兼容。安装和 profile 启动均检查，豁免是 `compatibility.json` 中精确 `package@version` 对精确 runtime 的授权，不随插件或 DSH 升级继承。— [App boot：compatibility admission](https://github.com/deepseek-ai/deepseek-harness/blob/841f76d3c51966375ebed9b25512ebce4ac02079/packages/boot/app-boot/README.md#L52-L58)、[CLI version exemptions](https://github.com/deepseek-ai/deepseek-harness/blob/841f76d3c51966375ebed9b25512ebce4ac02079/packages/boot/plugin-manager/README.md#L76-L85)
- **[官方事实] 兼容不是安全**：app-boot 明说这些检查“are not a sandbox against malicious package code”；Host 插件进程内运行，浏览器实验隔离也明确不是安全边界。— [App boot compatibility](https://github.com/deepseek-ai/deepseek-harness/blob/841f76d3c51966375ebed9b25512ebce4ac02079/packages/boot/app-boot/README.md#L54-L56)、[Client isolation](https://github.com/deepseek-ai/deepseek-harness/blob/841f76d3c51966375ebed9b25512ebce4ac02079/packages/client/modules/README.md#L93-L100)
- **[官方事实] 管理操作审批不等于插件运行权限**：agent 调用 `plugin_manager` 需要 `danger-full-access` 或单次批准；依赖构建脚本另行批准。插件被加载后并没有由这两个审批生成的细粒度文件/网络/进程能力集合。— [Plugin Manager permission behavior](https://github.com/deepseek-ai/deepseek-harness/blob/841f76d3c51966375ebed9b25512ebce4ac02079/packages/boot/plugin-manager/README.md#L28-L33)

### Inferences

- **[建议]** 对多项目隔离，应为不同信任域使用不同 profile 或不同 `DSH_HOME`；不要误以为在某个 cwd 执行 `dsh plugin` 就只给该 cwd 安装。
- **[建议]** 第三方插件应按不可信本机代码审查；dsh 的 workspace-write/approval 主要约束 agent 工具路径，不是 Host 插件的沙箱。

### Gaps

- **官方文档内部存在一处冲突**：同基线的 `dsh-package-manifest` README “Known Limitations”仍写“installers and loaders do not enforce `engines.dsh`”，但更新的 CLI、app-boot、Plugin Manager 文档明确描述安装与启动强制检查及豁免流程，并有对应实现/测试。本笔记采用后者；报告引用时宜注明前者疑似陈旧。— [`package-manifest` 冲突段落](https://github.com/deepseek-ai/deepseek-harness/blob/841f76d3c51966375ebed9b25512ebce4ac02079/packages/util/package-manifest/README.md#L91-L97)、[App boot 相反且更具体的规定](https://github.com/deepseek-ai/deepseek-harness/blob/841f76d3c51966375ebed9b25512ebce4ac02079/packages/boot/app-boot/README.md#L52-L58)

## 完整原生应用能否仅靠标准 dsh 插件生命周期可靠安装和运行？哪些部分超出插件 API？

### Takeaway

**可以让 bundle 提供 dsh 内的完整应用 surface 或长期运行的进程内服务；不能把“完整原生应用”的 OS 安装、签名、自启、特权 helper、独立守护和系统级更新都当作标准 dsh 插件生命周期已解决的问题。** 任意 Node/安装脚本技术上能自行实现其中一些动作，但那是借用宿主权限自行建设安装器，超出标准插件 API，不能据此声称跨平台可靠或安全。

### Cited Findings

- **[官方事实] 插件内可以定义 runnable app surface**：bundle 可挂 `cmdlineArgs` provider，自行用 commander 解析 app 参数，其他行通过服务注入读取参数；这说明 Web/TUI 类 surface 可以完全由 bundle 组合，而无需修改 launcher。— [Publish：Give a surface bundle its own command line](https://github.com/deepseek-ai/deepseek-harness/blob/841f76d3c51966375ebed9b25512ebce4ac02079/docs/user/develop/basic/publish.md#L138-L159)
- **[官方事实] 但官方 Node 应用入口仍统一为 `dsh --profile`**：产品功能应放入 profile bundle，而不是发布绕过 `dsh` 的任意新 application bin；profile 才是受支持组合与启动边界。— [Architecture：Application launch](https://github.com/deepseek-ai/deepseek-harness/blob/841f76d3c51966375ebed9b25512ebce4ac02079/docs/architecture.md#application-launch)、[App boot：When to use it](https://github.com/deepseek-ai/deepseek-harness/blob/841f76d3c51966375ebed9b25512ebce4ac02079/packages/boot/app-boot/README.md#L32-L45)
- **[官方事实] 官方 Desktop 是独立 Electron 产品**：它拥有保留的 `desktop` profile、私有 Host、打包 Web assets、IPC/auth、原生窗口/托盘、安装与签名资源；其 dsh runtime、shell 和 pnpm 是一个签名发布/更新单元，并非通过一个普通第三方 bundle 获得这些能力。— [Desktop application overview](https://github.com/deepseek-ai/deepseek-harness/blob/841f76d3c51966375ebed9b25512ebce4ac02079/apps/desktop/README.md#L30-L50)、[Installation ownership](https://github.com/deepseek-ai/deepseek-harness/blob/841f76d3c51966375ebed9b25512ebce4ac02079/apps/desktop/README.md#L148-L176)
- **[官方事实] 原生平台细节由专门发布管线处理**：Desktop 文档包括 Windows PE 扫描/签名、macOS entitlement、目标架构运行时和安装器，而公开 bundle manifest 只有平台列表等字段，没有对应原生安装描述。— [Desktop native packaging examples](https://github.com/deepseek-ai/deepseek-harness/blob/841f76d3c51966375ebed9b25512ebce4ac02079/apps/desktop/README.md#L100-L132)、[公开 bundle manifest](https://github.com/deepseek-ai/deepseek-harness/blob/841f76d3c51966375ebed9b25512ebce4ac02079/packages/util/package-manifest/src/types.ts#L70-L78)

### Inferences

- **[源码推断] 标准插件足以覆盖**：Node 进程内服务、工具/命令/hooks、Web client UI、MCP 子进程、dsh profile 内的 app runner，以及由 `ctx.effect` 管理生命周期的外部连接或子进程。
- **[源码推断] 超出标准插件 API 的部分**：原生安装器与卸载器、代码签名/notarization、OS 自启动与 service manager 注册、privileged helper、全局 PATH/文件关联、系统窗口/托盘的可移植抽象、插件外部二进制的独立更新与回滚、dsh 不在运行时的可用性保证。
- **[建议]** 若目标是 Quetzalcoatl 完整原生应用，采用“两层交付”：独立签名安装器/原生 shell 负责 OS 生命周期与守护；dsh bundle 只负责 dsh 内的组合、UI、服务和集成交接。不要以 `postinstall` 能执行任意命令为理由，把 OS 安装器伪装成普通 dsh 插件。
- **[建议]** 若只要求“dsh 启动后可用”的集成，标准 bundle 足够；把外部进程严格绑定 `ctx.effect`，处理停止、升级、失败诊断与重复启动，并明确它不会在 dsh 停止后独立存活。

### Gaps

- 未找到官方承诺“任意完整原生应用可仅经标准 bundle 可靠安装运行”的文档，也未找到覆盖上述 OS 生命周期的通用插件 API。这里的否定是**缺少标准契约与官方 Desktop 采用独立管线的证据**，不是说恶意或高度定制 Node 代码在技术上绝对无法执行这些操作。
