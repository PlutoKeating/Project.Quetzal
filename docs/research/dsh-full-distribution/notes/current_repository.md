# DeepSeek Harness 完整插件分发：当前仓库真实状态

## 1. 当前基座是否“以插件形式加入 dsh”，插件包的文件、入口、依赖与功能是什么？

### Takeaway

**已实现的是 dsh/Cordis 用户层插件接入，但不是独立可发布的 npm/dsh 插件包。** 当前 `qz` 将一份 TypeScript Cordis 插件和一段 `cordis.patch.yml` 模板内嵌进自身；`qz connect` 在本机生成带绝对路径的运行副本。dsh 负责对话与模型循环，Quetzalcoatl 插件只做事件适配，真正的组装、记忆和写回仍在 `qz`/`quetzalcoatld`。

### Cited Findings

- **目录实勘只有四个文件**：`README.md`、`tsconfig.json`、`quetzalcoatl/index.ts`、`cordis.patch.yml`；没有 `package.json`、npm lockfile、构建产物或独立发布清单。README 明确说它是 `qz connect` 写出的“插件与补丁模板”，内嵌进 `qz`，不经 pnpm 安装；类型检查则借用 `surfaces/web/node_modules` 的 Node 类型。[`packages/harness-enhancers/dsh-plugin/README.md:L1-L7,L24-L31`](../../../../../packages/harness-enhancers/dsh-plugin/README.md#L1-L31)；[`packages/harness-enhancers/dsh-plugin/tsconfig.json:L1-L15`](../../../../../packages/harness-enhancers/dsh-plugin/tsconfig.json#L1-L15)
- 真正的 Cordis 入口是 `quetzalcoatl/index.ts`：导出 `name = "quetzalcoatl"`、`inject = ["systemPrompt"]` 和 `apply(ctx)`。没有单独 manifest；补丁用插件 id `quetzalcoatl` 和入口绝对路径加载它。[`packages/harness-enhancers/dsh-plugin/quetzalcoatl/index.ts:L47-L64,L153-L160`](../../../../../packages/harness-enhancers/dsh-plugin/quetzalcoatl/index.ts#L47-L160)；[`packages/harness-enhancers/dsh-plugin/cordis.patch.yml:L1-L6`](../../../../../packages/harness-enhancers/dsh-plugin/cordis.patch.yml#L1-L6)
- 插件自身唯一的运行时代码依赖是 Node 内建 `node:child_process`；dsh 的 `Context`、事件 payload 等类型都在本文件内结构化声明，没有引用 dsh SDK。严格 TS 配置为 `strict`、`noUncheckedIndexedAccess`、`noImplicitAny`，入口是 NodeNext/ES2023、不 emit。[`packages/harness-enhancers/dsh-plugin/quetzalcoatl/index.ts:L7-L60`](../../../../../packages/harness-enhancers/dsh-plugin/quetzalcoatl/index.ts#L7-L60)；[`packages/harness-enhancers/dsh-plugin/tsconfig.json:L2-L14`](../../../../../packages/harness-enhancers/dsh-plugin/tsconfig.json#L2-L14)
- 会话第一次有效 `agent/pre-step` 发 `SessionStart`，把返回值放进 `systemPrompt.section(name="quetzalcoatl-core", order=9000)`；之后每个有效 pre-step 发 `UserPromptSubmit`，把召回放进 `systemPrompt.context(name="quetzalcoatl-recall", order=9000)`。仅处理 `source.kind === "user"` 的文本，空文本、无 session id、子代理（`parentAgent !== undefined`）直接放行。[`packages/harness-enhancers/dsh-plugin/quetzalcoatl/index.ts:L142-L177`](../../../../../packages/harness-enhancers/dsh-plugin/quetzalcoatl/index.ts#L142-L177)
- `tools/pre-execute` 对 Quetzalcoatl MCP 工具或有 `command` 参数的工具发 `PreToolUse`：前者登记工具所属会话，后者可拒绝模型从 shell 调 `qz hook`/`qz mcp`；`agent/turn-stopping` 对已启动会话发 `Stop`。[`packages/harness-enhancers/dsh-plugin/quetzalcoatl/index.ts:L128-L140,L180-L200`](../../../../../packages/harness-enhancers/dsh-plugin/quetzalcoatl/index.ts#L128-L200)；[`crates/quetzalcoatl-daemon/src/host_hook.rs:L60-L77,L89-L171`](../../../../../crates/quetzalcoatl-daemon/src/host_hook.rs#L60-L171)
- MCP 不是 TS 插件自己实现的 server：`cordis.patch.yml` 另登记 `@deepseek-ai/dsh-mcp-client`，其 stdio command 是绝对路径 `qz`，参数为 `mcp --host dsh`，serverName 为 `quetzalcoatl`。[`packages/harness-enhancers/dsh-plugin/cordis.patch.yml:L5-L11`](../../../../../packages/harness-enhancers/dsh-plugin/cordis.patch.yml#L5-L11)
- 补丁写在 `$DSH_HOME/cordis.patch.yml`（默认 `~/.dsh`）的用户层，对所有 profile 生效；已打开的 dsh 要重启。[`crates/quetzalcoatl-daemon/src/host_connect_dsh.rs:L1-L5,L54-L61`](../../../../../crates/quetzalcoatl-daemon/src/host_connect_dsh.rs#L1-L61)；[`crates/quetzalcoatl-daemon/src/bin/qz.rs:L1570-L1579`](../../../../../crates/quetzalcoatl-daemon/src/bin/qz.rs#L1570-L1579)
- **dsh 插件没有状态栏挂点、斜杠命令文件、压缩后/恢复会话钩子**。核心只在每个 session id 第一次 pre-step 获取一次；仓库通用 `qz statusline` 虽存在，但 dsh 补丁和入口没有登记它。[`packages/harness-enhancers/dsh-plugin/quetzalcoatl/index.ts:L153-L200`](../../../../../packages/harness-enhancers/dsh-plugin/quetzalcoatl/index.ts#L153-L200)；[`packages/harness-enhancers/dsh-plugin/cordis.patch.yml:L1-L12`](../../../../../packages/harness-enhancers/dsh-plugin/cordis.patch.yml#L1-L12)；[`crates/quetzalcoatl-daemon/src/bin/qz.rs:L1371-L1381`](../../../../../crates/quetzalcoatl-daemon/src/bin/qz.rs#L1371-L1381)
- dsh 回合结束拿不到 transcript 路径，因此守护进程的“伪造则撤回”检查在路径缺失时不会判定 forged；dsh README 将此明确记为“核对不了，不撤回”，写回权威仍限于关于用户层。[`packages/harness-enhancers/dsh-plugin/README.md:L20-L22`](../../../../../packages/harness-enhancers/dsh-plugin/README.md#L20-L22)；[`crates/quetzalcoatl-daemon/src/host_sessions.rs:L986-L1037`](../../../../../crates/quetzalcoatl-daemon/src/host_sessions.rs#L986-L1037)
- 验证现状不是“真实 dsh 已验收”：自动测试使用假 dsh 版本命令和替身 Cordis context，再由 Node 导入同一 TS 文件；README/CHANGELOG 明确把真实模型端到端留作账号验收。[`crates/quetzalcoatl-daemon/tests/e2e_host_attach.rs:L88-L98,L1389-L1414`](../../../../../crates/quetzalcoatl-daemon/tests/e2e_host_attach.rs#L88-L1414)；[`README.md:L158-L164`](../../../../../README.md#L158-L164)；[`CHANGELOG.md:L30-L35`](../../../../../CHANGELOG.md#L30-L35)

### Inferences

- 因而“以插件形式加入 dsh”在**运行接入形态**上成立，在**标准插件生态分发**上不成立：今天没有能脱离 `qz connect` 和 Rust 二进制独立安装的同功能包。
- TS 层刻意是薄适配器；把同样四个文件单独上传并不会带来核心注入之外的长期记忆存储、召回、写回、治理或同步能力。

### Gaps

- 本仓库没有真实 dsh 登录后的模型端到端结果，也没有真实 dsh 对 `cordis.patch.yml`、MCP client、生命周期和多 profile 的现场验收记录；现有证据只到源码、单测和替身驱动。

## 2. `qz connect` 对 dsh 具体做了什么，如何撤销和诊断？

### Takeaway

`qz connect` 自动探测所有支持的宿主；对 dsh 直接写生成文件，而不是调用 dsh 插件安装 CLI。它保证标记块幂等刷新、保留用户其他补丁文本，并可撤销；诊断主要是文件存在性/路径新鲜度和 daemon 可达性，不是完整的功能探针。

### Cited Findings

- `locate_dsh_target` 用 Coding Agent discovery 找 `CodingAgentKind::Dsh`，再 canonicalize 当前 `qz` 可执行文件路径，结合 `DSH_HOME` 或 `$HOME/.dsh` 构造 `DshTarget`。discovery 会核对 DeepSeek 版本特征，也接受 canonical 路径位于 `/node_modules/@deepseek-ai/dsh/` 的仅版本号输出，以避免 Debian `dsh` 撞名。[`crates/quetzalcoatl-daemon/src/bin/qz.rs:L1489-L1515`](../../../../../crates/quetzalcoatl-daemon/src/bin/qz.rs#L1489-L1515)；[`crates/quetzalcoatl-harness/src/discovery.rs:L125-L160,L329-L355`](../../../../../crates/quetzalcoatl-harness/src/discovery.rs#L125-L355)
- `connect_dsh` 将 `index.ts` 写到 `QUETZALCOATL_HOME/hosts/dsh/plugin/index.ts`，替换 `{{QZ_BIN_RAW}}`；将补丁的 `{{PLUGIN_URL}}` 和 `{{QZ_BIN_RAW}}` 替换成绝对路径，先移除旧标记块再追加新块。重复运行不会累积块，并会刷新为新模板/新 qz 路径。[`crates/quetzalcoatl-daemon/src/host_connect_dsh.rs:L20-L23,L34-L51,L63-L70,L104-L125`](../../../../../crates/quetzalcoatl-daemon/src/host_connect_dsh.rs#L20-L125)
- 接入记录是 `QUETZALCOATL_HOME/hosts/dsh/connect.json`，含 `qz_bin`、补丁路径和 `created_patch`；后者记住补丁文件是否由本次接入创建。插件和记录经 `write_private` 写入，Unix 上尝试设为 0600；补丁本体用普通 `fs::write`。[`crates/quetzalcoatl-daemon/src/host_connect_dsh.rs:L117-L140`](../../../../../crates/quetzalcoatl-daemon/src/host_connect_dsh.rs#L117-L140)；[`crates/quetzalcoatl-daemon/src/host_connect.rs:L187-L199`](../../../../../crates/quetzalcoatl-daemon/src/host_connect.rs#L187-L199)
- `without_block` 只删除 `# >>> quetzalcoatl` 到 `# <<< quetzalcoatl` 之间的行，保留块外文本。撤销时若原补丁由 Quetzalcoatl 创建且删除后为空，就连文件删除；否则写回剩余文本，再删整个 `hosts/dsh` 目录。[`crates/quetzalcoatl-daemon/src/host_connect_dsh.rs:L72-L102,L142-L167`](../../../../../crates/quetzalcoatl-daemon/src/host_connect_dsh.rs#L72-L167)
- `qz connect` 会依次尝试 dsh、OpenCode、Codex、Claude Code；dsh/OpenCode/Codex 的单宿主接入错误只打印，不使命令失败，找不到任何宿主才报错。`--undo` 对探测到的宿主逐个撤销。[`crates/quetzalcoatl-daemon/src/bin/qz.rs:L1518-L1567,L1570-L1628`](../../../../../crates/quetzalcoatl-daemon/src/bin/qz.rs#L1518-L1628)
- `qz doctor` 只有在 dsh 被探测到且生成插件存在时才显示 dsh 段。`doctor_dsh` 三行分别是 daemon 可连接、插件文本包含当前 qz 路径、补丁含标记块；它不执行一次 SessionStart/召回/Stop 功能探针。[`crates/quetzalcoatl-daemon/src/bin/qz.rs:L1671-L1679`](../../../../../crates/quetzalcoatl-daemon/src/bin/qz.rs#L1671-L1679)；[`crates/quetzalcoatl-daemon/src/host_connect_dsh.rs:L194-L228`](../../../../../crates/quetzalcoatl-daemon/src/host_connect_dsh.rs#L194-L228)
- 治理面宿主页的 dsh 本地状态同样以“插件文件 + 补丁块”定义 connected，并把 session_start、prompt_submit、stop 都直接置为 connected；因此这些标记是配置推断，不是实际 dsh 运行验证。[`crates/quetzalcoatl-daemon/src/host_connect_dsh.rs:L169-L191`](../../../../../crates/quetzalcoatl-daemon/src/host_connect_dsh.rs#L169-L191)；[`crates/quetzalcoatl-daemon/src/sea_governance.rs:L1372-L1376`](../../../../../crates/quetzalcoatl-daemon/src/sea_governance.rs#L1372-L1376)
- 单元测试覆盖：保留用户原文、连接两次只有一块、补丁含 MCP client/插件路径且无模板残留、插件含 qz 路径、撤销逐字恢复用户补丁、撤销删除插件、自建空补丁最终整文件删除。[`crates/quetzalcoatl-daemon/src/host_connect_dsh.rs:L231-L277`](../../../../../crates/quetzalcoatl-daemon/src/host_connect_dsh.rs#L231-L277)

### Inferences

- 当前接入状态强绑定“本机生成目录 + 用户补丁块 + 当前 qz 绝对路径”；标准插件分发若改变任一位置或安装责任，就不能只新增包元数据而保留这套状态判断不变。
- dsh 的 doctor 比 Claude Code 的四项功能体检浅，不能把现有绿色输出解释为真实注入、召回和写回全通。

### Gaps

- 没有覆盖 dsh 已从 PATH 删除后如何凭现存补丁/记录撤销的测试；当前 `run_connect --undo` 的遍历以 discovery 找到宿主为前提。[`crates/quetzalcoatl-daemon/src/bin/qz.rs:L1537-L1567`](../../../../../crates/quetzalcoatl-daemon/src/bin/qz.rs#L1537-L1567)
- 没有 dsh 专属的 daemon 停止后 Node 插件静默放行断言；相邻 OpenCode 测试有该断言，但 dsh 测试在停 daemon 后只跑 doctor 和 undo。[`crates/quetzalcoatl-daemon/tests/e2e_host_attach.rs:L1362-L1385,L1470-L1480`](../../../../../crates/quetzalcoatl-daemon/tests/e2e_host_attach.rs#L1362-L1480)

## 3. 插件是否调用绝对路径 `qz`，daemon 不可达怎样放行，哪些功能必须依赖 daemon？

### Takeaway

是，钩子和 MCP 都把 canonicalized `qz` 绝对路径写死。普通上下文链路双层 fail-open；安全用途的 shell 防冒充检查即使 daemon 停止仍会拒绝。MCP 握手可在 daemon 停止时完成，但工具调用返回明确错误。长期数据与治理能力基本都在 daemon/Rust 核心，TS 插件不是完整产品。

### Cited Findings

- `qzHook` 直接 `spawn(QZ_BIN, ["hook", "--host", "dsh"])`，4 秒超时 kill；spawn error、空输出、非 JSON、非对象、同步异常都变成 `null`，调用方随后 `next()` 或忽略结果。[`packages/harness-enhancers/dsh-plugin/quetzalcoatl/index.ts:L70-L111,L162-L200`](../../../../../packages/harness-enhancers/dsh-plugin/quetzalcoatl/index.ts#L70-L200)
- Rust `qz hook` 每次从 `QUETZALCOATL_HOME/run/daemon.json` 和 `run/daemon.token` 现读端口/令牌，不预先探活；内部 IPC 时限 1.5 秒。文件缺失、JSON 畸形、未知事件、连接/调用失败均返回空串，CLI 仍以成功码退出且不打 stderr。[`crates/quetzalcoatl-daemon/src/host_hook.rs:L1-L16,L203-L228`](../../../../../crates/quetzalcoatl-daemon/src/host_hook.rs#L1-L228)；[`crates/quetzalcoatl-daemon/src/local_ipc.rs:L1002-L1028`](../../../../../crates/quetzalcoatl-daemon/src/local_ipc.rs#L1002-L1028)；[`crates/quetzalcoatl-daemon/src/bin/qz.rs:L1359-L1368`](../../../../../crates/quetzalcoatl-daemon/src/bin/qz.rs#L1359-L1368)
- 例外是 PreToolUse 的 shell 防冒充：它在 IPC 之前运行，daemon 不在也返回 permission deny；相关单测明确覆盖这一行为。[`crates/quetzalcoatl-daemon/src/host_hook.rs:L144-L171,L207-L226,L429-L464`](../../../../../crates/quetzalcoatl-daemon/src/host_hook.rs#L144-L464)
- `qz mcp` 的 initialize/ping/tools/list 在进程内回答；实际 tools/call 才读取 runtime 文件并转交 daemon，失败时返回 `isError=true` 和“执行 qz up”的工具错误，而非让宿主进程崩溃。[`crates/quetzalcoatl-daemon/src/host_mcp.rs:L1-L4,L148-L179,L182-L245,L257-L308`](../../../../../crates/quetzalcoatl-daemon/src/host_mcp.rs#L1-L308)
- SessionStart 在 daemon 内运行 `ContextAssembler::assemble`，带核心/初见/披露/反思想起的话题，并登记 pinned ids、off-record 等会话状态；组装或验签失败返回空上下文。[`crates/quetzalcoatl-daemon/src/host_sessions.rs:L848-L912`](../../../../../crates/quetzalcoatl-daemon/src/host_sessions.rs#L848-L912)
- UserPromptSubmit 在 daemon 内识别本人意图、无痕切换和目录 `.quetzalcoatl-off-record`，执行召回组装、登记本轮记忆 ids；Stop 关闭回合、登记 episode、在有 transcript 时核对并可能撤回伪造写回。[`crates/quetzalcoatl-daemon/src/host_sessions.rs:L915-L1058,L1061-L1106`](../../../../../crates/quetzalcoatl-daemon/src/host_sessions.rs#L915-L1106)
- MCP 清单包含 `recall`、`remember`、`correct`、`mute`、`forget`、`why`、`learned`、`delegate`、`delegate_status`；daemon 工具路由执行召回和各类写回/查询，而不是 TS 插件本地保存。[`crates/quetzalcoatl-daemon/src/host_mcp.rs:L30-L139`](../../../../../crates/quetzalcoatl-daemon/src/host_mcp.rs#L30-L139)；[`crates/quetzalcoatl-daemon/src/host_sessions.rs:L1142-L1177`](../../../../../crates/quetzalcoatl-daemon/src/host_sessions.rs#L1142-L1177)
- 本地 IPC 是认证薄客户端：Unix 优先 0600 UDS，回退 127.0.0.1 TCP，HTTP 请求带 `x-qz-ipc-token`。这也说明插件生成的文件不需要嵌入长期 IPC token。[`crates/quetzalcoatl-daemon/src/local_ipc.rs:L971-L976,L1002-L1053,L1062-L1065`](../../../../../crates/quetzalcoatl-daemon/src/local_ipc.rs#L971-L1065)
- 整体发行范围还包括签名 HLC 脊柱、SQLite、E2EE Packfile、多设备 Hub 同步、导出恢复、后台反思、沙箱和洁净室委派；这些是 2.0.0 发布说明列出的完整系统能力，不在四个 dsh 模板文件内。[`CHANGELOG.md:L11-L20`](../../../../../CHANGELOG.md#L11-L20)

### Inferences

- daemon 不在时，dsh 对话本身能继续，但当轮没有核心、召回、回合登记和写回；用户主动调用 MCP 工具会看到错误。这是“降级”而不是“TS 插件独立提供离线记忆”。
- 完整包不能只发 TS：除非另行重实现整个数据面，否则至少仍需配套的 `qz` 与运行中的 `quetzalcoatld`；Web 治理、沙箱、Hub/桌面包则按交付范围分别配套。

### Gaps

- 没有在 daemon 不可达条件下验证真实 dsh UI 是否完全无阻塞的证据；4 秒 JS 上限与 1.5 秒 IPC 上限是源码保证，真实宿主表现仍未验收。

## 4. 完整安装、release 产物、CI 与 Windows 当前是否可交付？

### Takeaway

**Linux 交付链完整且有签名/安装门禁；Windows 不可作为当前正式安装交付。** 2.0.0 的实际发布范围是 Linux CLI x64/arm64、Linux 桌面 x64、Web、Linux Hub x64/arm64；dsh 插件随 `qz` 内嵌，不是单独资产。Windows 只有 x64 WinUI 最小治理外壳的源码/CI 构建，既没有 Windows qz/daemon 发布资产，也没有现行 PowerShell 安装器或真机验收。

### Cited Findings

- 官方 `scripts/install.sh` 只接受 Linux，x86_64 与 arm64；其他 OS 直接报“official one-line install is Linux only”。它先验签 `SHA256SUMS`，再核对签名清单中的 asset SHA256，拒绝未签名代码。[`scripts/install.sh:L1-L30,L148-L160,L443-L473`](../../../../../scripts/install.sh#L1-L473)
- Linux CLI 包实际 staged 内容为 `bin/qz`、`bin/quetzalcoatld`、`bin/quetzalcoatl-sandbox-exec` 和整棵 `bin/web` 静态治理面；workflow 强制检查 web/index.html 且至少三个 web 文件。[`.github/workflows/release.yml:L102-L132,L172-L201`](../../../../../.github/workflows/release.yml#L102-L201)
- 安装器复制整个 `bin`，写 systemd user unit、启动/重启 daemon、可选 Linux desktop entry，最后运行 `qz connect`；接入失败不使安装失败。卸载先 `qz connect --undo`，再删除 qz、daemon、sandbox wrapper、desktop binary、web、unit/state，`--purge` 才删 QUETZALCOATL_HOME。[`scripts/install.sh:L501-L520,L539-L582,L605-L618,L620-L690,L728-L756`](../../../../../scripts/install.sh#L501-L756)
- Release 共六类预期资产：两个 CLI tar.gz、两个 Hub 静态二进制、一个 Linux GTK4 桌面 tar.gz、一个 Web tar.gz，再加 SHA256SUMS 与签名。Hub 是独立运维部署产物，不由桌面 install.sh 安装；Linux 桌面也另有手工安装方式。[`.github/workflows/release.yml:L210-L254,L256-L356,L383-L402`](../../../../../.github/workflows/release.yml#L210-L402)；[`docs/RELEASE.md:L72-L95,L97-L106`](../../../../../docs/RELEASE.md#L72-L106)
- release 没有 dsh/npm 独立包或 npm publish；dsh 源文件通过 Rust `include_str!` 编进 qz，因此正常 Linux CLI 包会携带生成模板，但没有可单独下载的 TS 包。[`crates/quetzalcoatl-daemon/src/host_connect_dsh.rs:L20-L23`](../../../../../crates/quetzalcoatl-daemon/src/host_connect_dsh.rs#L20-L23)；[`docs/RELEASE.md:L88-L95`](../../../../../docs/RELEASE.md#L88-L95)
- 签名机制为 Ed25519：Secret 仅注入 sign job，先比对安装器内置公钥，再生成并自校验 SHA256SUMS/sig，上传前用生产公钥从本地 HTTP 假发布源实际安装并检查精确版本。[`.github/workflows/release.yml:L358-L365,L404-L484`](../../../../../.github/workflows/release.yml#L358-L484)
- 2.0.0 发布后的文档记录实际有六个签名 Release 产物，CI 六门禁和 release workflow 成功；这属于文档记录的发布证据，不是本次勘查重新运行 CI。[`docs/USER_SCENARIOS.md:L631-L644`](../../../../../docs/USER_SCENARIOS.md#L631-L644)
- Windows App 工程仅是 `net9.0-windows10.0.19041.0`、win-x64、 unpacked/self-contained WinUI 3 最小外壳；按钮只尝试 `Process.Start("qz", "open")`，找不到 qz 就提示用户在终端执行。[`surfaces/windows/src/Quetzalcoatl.App/Quetzalcoatl.App.csproj:L3-L26`](../../../../../surfaces/windows/src/Quetzalcoatl.App/Quetzalcoatl.App.csproj#L3-L26)；[`surfaces/windows/src/Quetzalcoatl.App/MainWindow.xaml.cs:L7-L45`](../../../../../surfaces/windows/src/Quetzalcoatl.App/MainWindow.xaml.cs#L7-L45)
- Windows CI 只 restore/build 这个 C# solution；在“没有真实编译错误、仅缺 Microsoft.Build.AppxPackage.dll”时还允许警告通过，明确可能 App.exe 未构建。没有 Windows Rust qz/quetzalcoatld build/test job，也没有 release Windows job。[`.github/workflows/ci.yml:L218-L269`](../../../../../.github/workflows/ci.yml#L218-L269)；[`.github/workflows/release.yml:L71-L360`](../../../../../.github/workflows/release.yml#L71-L360)
- 发版手册明确 Windows 不发 exe/msix，待代码签名证书；arm64 deferred，当前只验证 x64 源码。README 同样说 Windows/macOS 只有源码和最小外壳、无安装包。[`docs/RELEASE.md:L88-L93,L231-L256`](../../../../../docs/RELEASE.md#L88-L256)；[`README.md:L62-L69,L131-L164`](../../../../../README.md#L62-L164)
- 当前 scripts 目录没有 install.ps1/install.src.ps1；发布后文档明确官网 `/install.ps1` 已 404。旧计划中出现 PowerShell 安装器只是历史计划，不能当作当前实现。[`docs/USER_SCENARIOS.md:L631-L640`](../../../../../docs/USER_SCENARIOS.md#L631-L640)；[`docs/superpowers/plans/2026-11-30-quetzalcoatl-ga-cleanup-release.md:L111`](../../../../../docs/superpowers/plans/2026-11-30-quetzalcoatl-ga-cleanup-release.md#L111)
- dsh 自身路径代码也有未做 Windows 特化的证据：`dsh_home_dir` 只读 `DSH_HOME` 或 `HOME/.dsh`，而 QUETZALCOATL_HOME 通用默认值才有 Windows LOCALAPPDATA 分支；discovery 的 npm 路径特征是 POSIX 风格 `/node_modules/...`。这不是 Windows 已失败的实测，但说明不能直接推断该接入在 Windows 可用。[`crates/quetzalcoatl-daemon/src/host_connect_dsh.rs:L54-L61`](../../../../../crates/quetzalcoatl-daemon/src/host_connect_dsh.rs#L54-L61)；[`crates/quetzalcoatl-sandbox/src/lib.rs:L125-L137`](../../../../../crates/quetzalcoatl-sandbox/src/lib.rs#L125-L137)；[`crates/quetzalcoatl-harness/src/discovery.rs:L329-L336`](../../../../../crates/quetzalcoatl-harness/src/discovery.rs#L329-L336)

### Inferences

- 当前可以称“Linux 上可交付的 dsh 接入随完整 CLI 包发布”，不能称“dsh 标准插件已发布”或“Windows dsh/Quetzalcoatl 可安装交付”。
- Windows CI 绿色最多证明该次 runner 上最小 C# 外壳构建门禁满足，甚至存在已知 Appx/PRI 窄豁免；不证明 Rust 核心、dsh 插件、安装、同步或治理面真机可用。

### Gaps

- 没有 Windows 真机、Windows qz/daemon、Windows dsh、安装/卸载、自动启动或签名包的验证证据。
- 本次只做源码/文档勘查，没有重跑 CI/release，也没有独立下载已发布资产复核；实际发布成功结论来自仓库附录的记录。

## 5. 若改为 dsh 标准插件分发，必须触及哪些现有模块、测试与文档？

### Takeaway

改动面不只是 `packages/harness-enhancers/dsh-plugin`。至少必须重划“模板生成/绝对 qz 路径”和“安装状态/撤销/诊断”的契约，并同步 CLI、安装器、release/CI、治理面状态与两套 dsh 测试；daemon/IPC 数据面应复用而非误删，否则会变成只有壳没有完整功能。

### Cited Findings

- **插件包与编译引用必触及**：`packages/harness-enhancers/dsh-plugin/quetzalcoatl/index.ts` 当前编译期占位 `{{QZ_BIN_RAW}}`，补丁还有 `{{PLUGIN_URL}}`；`host_connect_dsh.rs` 用相对仓库路径 `include_str!` 编译它们。移动入口、引入标准 manifest/npm 包或改变 qz 解析方式都要同步这些位置。[`packages/harness-enhancers/dsh-plugin/quetzalcoatl/index.ts:L7-L11,L70-L82`](../../../../../packages/harness-enhancers/dsh-plugin/quetzalcoatl/index.ts#L7-L82)；[`packages/harness-enhancers/dsh-plugin/cordis.patch.yml:L1-L12`](../../../../../packages/harness-enhancers/dsh-plugin/cordis.patch.yml#L1-L12)；[`crates/quetzalcoatl-daemon/src/host_connect_dsh.rs:L20-L23,L104-L117`](../../../../../crates/quetzalcoatl-daemon/src/host_connect_dsh.rs#L20-L117)
- **安装生命周期必触及**：`DshTarget` 的 host/plugin/patch/record 路径、`connect_dsh`、`disconnect_dsh`、`connected`、`dsh_local_state`、`doctor_dsh` 全以本地生成插件和补丁块作为事实源。[`crates/quetzalcoatl-daemon/src/host_connect_dsh.rs:L25-L61,L72-L191,L194-L228`](../../../../../crates/quetzalcoatl-daemon/src/host_connect_dsh.rs#L25-L228)
- **CLI 必触及**：`qz.rs` 的 dsh discovery/target、批量 connect/undo 和 doctor 分支决定何时调用上述生命周期；若标准包由用户或 dsh 包管理器安装，需重新界定这些分支是安装、检查还是仅配置 companion qz。[`crates/quetzalcoatl-daemon/src/bin/qz.rs:L1489-L1515,L1537-L1580,L1671-L1679`](../../../../../crates/quetzalcoatl-daemon/src/bin/qz.rs#L1489-L1679)
- **安装器必触及**：install.sh 末尾自动 `qz connect`，卸载前自动 `connect --undo`，且 `QZ_SKIP_CONNECT` 可跳过；分发职责迁移后这些假设和提示语要与新安装路径一致。[`scripts/install.sh:L21-L27,L605-L618,L673-L689,L728-L742`](../../../../../scripts/install.sh#L21-L742)
- **治理面必触及**：宿主页仍调用 `dsh_local_state` 并据其布尔值展示核心、召回、信号和 compaction，标准包安装后的检测不能只保留旧生成路径。[`crates/quetzalcoatl-daemon/src/sea_governance.rs:L1340-L1377`](../../../../../crates/quetzalcoatl-daemon/src/sea_governance.rs#L1340-L1377)
- **可复用而不应因换分发重写**：`host_hook.rs` 的事件映射/fail-open/安全 guard、`host_mcp.rs` 的 stdio MCP、`host_sessions.rs` 的组装/写回/episode、`local_ipc.rs` 的 runtime 文件与令牌重读，都是分发层以下的现有运行能力。[`crates/quetzalcoatl-daemon/src/host_hook.rs:L41-L87,L203-L228`](../../../../../crates/quetzalcoatl-daemon/src/host_hook.rs#L41-L228)；[`crates/quetzalcoatl-daemon/src/host_mcp.rs:L148-L245`](../../../../../crates/quetzalcoatl-daemon/src/host_mcp.rs#L148-L245)；[`crates/quetzalcoatl-daemon/src/host_sessions.rs:L848-L1058,L1142-L1158`](../../../../../crates/quetzalcoatl-daemon/src/host_sessions.rs#L848-L1158)；[`crates/quetzalcoatl-daemon/src/local_ipc.rs:L1002-L1053`](../../../../../crates/quetzalcoatl-daemon/src/local_ipc.rs#L1002-L1053)
- **dsh 单测必改/扩展**：`host_connect_dsh.rs` 内测试把“生成插件、patch 幂等、undo 原文恢复”当契约；若不再生成/补丁，必须替换成新标准安装状态及升级/卸载契约，而不是直接删测试。[`crates/quetzalcoatl-daemon/src/host_connect_dsh.rs:L231-L277`](../../../../../crates/quetzalcoatl-daemon/src/host_connect_dsh.rs#L231-L277)
- **dsh 替身端到端必改/扩展**：`e2e_host_attach.rs` 的 `DSH_DRIVER` 可直接复用来验证真实入口的事件语义；现测试还断言生成路径、补丁块、无 token、核心非空、shell guard、doctor/undo。新包需更新安装断言，并最好补 daemon-down、managed run、子代理、MCP 真实 client 等尚未覆盖处。[`crates/quetzalcoatl-daemon/tests/e2e_host_attach.rs:L1389-L1481`](../../../../../crates/quetzalcoatl-daemon/tests/e2e_host_attach.rs#L1389-L1481)
- **通用回归测试可复用**：host_hook 单测覆盖无 daemon/坏输入静默和命令防冒充；host_mcp 单测覆盖无 daemon 握手/工具清单、工具错误、stdio 垃圾输入；discovery 测试防止 Debian dsh 误判。[`crates/quetzalcoatl-daemon/src/host_hook.rs:L299-L350,L429-L475`](../../../../../crates/quetzalcoatl-daemon/src/host_hook.rs#L299-L475)；[`crates/quetzalcoatl-daemon/src/host_mcp.rs:L248-L321`](../../../../../crates/quetzalcoatl-daemon/src/host_mcp.rs#L248-L321)；[`crates/quetzalcoatl-harness/tests/harness_pitfalls.rs:L269-L273`](../../../../../crates/quetzalcoatl-harness/tests/harness_pitfalls.rs#L269-L273)
- **CI 必触及**：当前只对 dsh 源运行 strict `tsc`，没有 package pack/install smoke、npm 发布或真实 dsh 进程验收。新标准包需要让 CI 的“Host plugins”步骤和 Rust e2e 对同一实际分发入口工作。[`.github/workflows/ci.yml:L44-L47,L142-L145`](../../../../../.github/workflows/ci.yml#L44-L145)
- **release 必触及**：sign job 固定断言六个资产，release 文档也固定资产表且声明不发布 npm。若新增插件 tarball/npm 包或把它纳入 CLI 包，都要同步 asset inventory、签名范围、CHANGELOG 抽取后的发布说明和 RELEASE.md。[`.github/workflows/release.yml:L383-L402,L442-L484,L493-L548`](../../../../../.github/workflows/release.yml#L383-L548)；[`docs/RELEASE.md:L72-L95`](../../../../../docs/RELEASE.md#L72-L95)
- **公开说明必触及**：dsh README 的“内嵌 qz/不手工拷贝/绝对路径/撤销”说明，根 README 的宿主与安装/GA 验收边界，USER_SCENARIOS 的接入现状都描述当前生成式接入。[`packages/harness-enhancers/dsh-plugin/README.md:L1-L31`](../../../../../packages/harness-enhancers/dsh-plugin/README.md#L1-L31)；[`README.md:L28-L38,L131-L170`](../../../../../README.md#L28-L170)；[`docs/USER_SCENARIOS.md:L142-L152,L631-L640`](../../../../../docs/USER_SCENARIOS.md#L142-L640)

### Inferences

- 最小正确拆分是“标准 dsh 包负责宿主事件适配，现有完整 Linux 包继续提供 qz/daemon/数据面”；两者版本兼容、安装顺序、qz 路径解析、升级撤销和诊断必须成为新契约。
- 若目标是 Windows 上的完整 dsh 交付，还必须新增 Windows Rust 核心构建/测试、可安装的 qz/daemon、服务生命周期和签名发布；仅把 TS 包改成标准分发不能越过这些缺口。

### Gaps

- 仓库没有现成的 dsh 标准包打包/发布流程，因此无法从当前代码确认其 registry 名、版本同步策略、标准安装命令或包签名格式；这些需要新分发设计另行确定。
- 没有 dsh 与 companion qz 的版本兼容协议或特性协商测试；当前通过“每次 connect 刷新为当前 qz 内嵌模板”天然同版。[`crates/quetzalcoatl-daemon/src/host_connect_dsh.rs:L104-L140,L201-L218`](../../../../../crates/quetzalcoatl-daemon/src/host_connect_dsh.rs#L104-L218)

## 6. 新分发设计可复用的函数、测试与发布签名机制有哪些？

### Takeaway

最值得复用的是薄事件协议、daemon 数据面、幂等块处理思路、Node 替身驱动和现有 Ed25519 清单签名链。需要替换的是分发安装事实源，而不是召回/写回算法或供应链信任根。

### Cited Findings

- **事件与适配函数**：`typedText`、`additionalContext`、`denialReason`、`ownToolName`、`commandOf` 和 `apply` 已把 dsh 生命周期收敛成四个 Quetzalcoatl 事件，可作为标准包入口的主要复用点。[`packages/harness-enhancers/dsh-plugin/quetzalcoatl/index.ts:L113-L151,L153-L200`](../../../../../packages/harness-enhancers/dsh-plugin/quetzalcoatl/index.ts#L113-L200)
- **qz 侧可复用接口**：`run_hook` 统一处理 SessionStart/UserPromptSubmit/PreToolUse/Stop；`serve_stdio` 和 `handle_message` 提供 MCP；`IpcClient::from_home_unprobed` 每次读取新端口/token 并支持短超时，避免插件持久化凭据。[`crates/quetzalcoatl-daemon/src/host_hook.rs:L203-L228`](../../../../../crates/quetzalcoatl-daemon/src/host_hook.rs#L203-L228)；[`crates/quetzalcoatl-daemon/src/host_mcp.rs:L182-L245`](../../../../../crates/quetzalcoatl-daemon/src/host_mcp.rs#L182-L245)；[`crates/quetzalcoatl-daemon/src/local_ipc.rs:L1002-L1053`](../../../../../crates/quetzalcoatl-daemon/src/local_ipc.rs#L1002-L1053)
- **私有写文件与诊断构件**：`write_private`、`storage_error`、`doctor_line` 是 host_connect_dsh 已复用的公共 helper；若新安装器仍需写本地配置/记录，可继续复用。[`crates/quetzalcoatl-daemon/src/host_connect.rs:L172-L199,L487-L500`](../../../../../crates/quetzalcoatl-daemon/src/host_connect.rs#L172-L500)
- **发布清单工具**：`scripts/gen-sums.sh` 自动签名所有 `quetzalcoatl-*` 文件，清单含逐文件 SHA256 和 `commit <40hex> <tag>`，私钥只写 0600 临时文件；`--check` 验签、核对 commit/tag、检查缺文件/多文件/哈希/签名。[`scripts/gen-sums.sh:L1-L18,L79-L105,L108-L167,L170-L195`](../../../../../scripts/gen-sums.sh#L1-L195)
- **信任根检查**：release 在签名前用 `check-release-key.sh` 保证 RELEASE_SIGNING_KEY 派生公钥等于 install.sh 内置公钥，随后真实安装验收。这可原样覆盖新增的 `quetzalcoatl-*` 插件资产，但 npm 原生发布是否另需 provenance/签名当前没有实现。[`.github/workflows/release.yml:L431-L484`](../../../../../.github/workflows/release.yml#L431-L484)；[`docs/RELEASE.md:L10-L29,L88-L95`](../../../../../docs/RELEASE.md#L10-L95)
- **安装器测试**：`install_verify_sig.test.sh` 用本地假发布源和一次性 Ed25519 key，覆盖好签名、篡改清单/资产/坏签名、精确版本、幂等升级、镜像回退、健康检查回滚、自动 connect、卸载先 undo、purge 防护及 Perl 验签回退。[`scripts/tests/install_verify_sig.test.sh:L1-L10,L70-L141,L190-L216,L235-L290,L395-L434`](../../../../../scripts/tests/install_verify_sig.test.sh#L1-L434)
- **清单测试**：`gen_sums.test.sh` 验证签名清单格式、commit 行、自校验、篡改拒绝、env 私钥路径以及从假发布源安装，可直接作为新增签名插件资产的模板。[`scripts/tests/gen_sums.test.sh:L1-L4,L46-L82,L84-L100`](../../../../../scripts/tests/gen_sums.test.sh#L1-L100)

### Inferences

- 如果新插件资产沿用 GitHub Release 和 `quetzalcoatl-*` 命名，现有 gen-sums/sign job 基本可直接把它纳入同一信任链；install.sh 是否能安装它仍需单独扩展，因为当前只解析 Linux CLI tar.gz 和固定布局。
- 如果改走 npm/dsh registry，现有 SHA256SUMS 机制只能作为附加发布证据，不能自动等价成 registry 的原生包签名；当前仓库没有这部分实现。

### Gaps

- 没有可复用的 Windows 安装/代码签名机制，也没有 npm publish、npm provenance、SBOM 或可复现构建机制；CHANGELOG 明确把 SBOM 和可复现构建列为 2.0.0 不包含项。[`CHANGELOG.md:L22-L28`](../../../../../CHANGELOG.md#L22-L28)
