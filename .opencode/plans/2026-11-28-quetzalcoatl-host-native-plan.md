# Quetzalcoatl (`qz`) 宿主原生转向：架构修订与 S0–S9 实施计划

> **状态**：2026-11-28 经项目所有者批准，是当前唯一有效的执行计划。
> **与旧计划的关系**：`.opencode/plans/2026-11-24-quetzalcoatl-v2-architecture-and-plan.md` 已完成的 80 个步骤是本计划的地基，其架构规范继续有效；其未完成部分中，Task 5.1 / 5.2（iOS 与 Android 对话端）**撤销**，Task 3.2 的 Step 3b（端侧推理加载器）**冻结**。凡与本文第二部分冲突的旧决策，以本文为准。
> **命名约定**：文中带「拟」字的命令、接口与文件名是设计提议，落地时可以改名，但语义不变。

---

## 目录

1. 背景与依据
2. 所有者拍板的六条前提与被取代的旧决策
3. 架构修订要点
4. 实施计划（S0–S9 的冲刺契约与任务）
5. 审视重点
6. 冷启动交接

---

# 第一部分：背景与依据

## 1.1 铁律与定位

- **000 号铁律**：不做自己的控制台、聊天框或对话型客户端，完全不做自己的 agent harness。对话和推理循环永远发生在别人的宿主里（Claude Code、Codex、OpenCode、DeepSeek Harness、手机上的助手 App、IM 等）。
- **定位**：Quetzalcoatl 是 Agent 的「海」——人格、价值、关系与记忆，带权威等级并签名，跟着用户的设备走；在任何宿主的每次模型调用之前送进去，调用之后把输出当作信号，经独立审查才写回。它是 `Project.eWave` 中 GleanIt 理想的运行基座。
- **判据**：一个功能属于海（数据、治理、注入、调度）就做；属于浪（对话、推理循环）就交给宿主。
- **依据文档**：`docs/ORIGIN_GOAL.md`（目标用户与十个环境场景）、`docs/USER_SCENARIOS.md`（34 类场景逐步分析、现状与依赖顺序）。

## 1.2 2.0.0-alpha.4 的实况

零件大量建成并有测试，但三条主链路——接进用户自己的宿主、调用后写回、他自己的人生——没有一条接到用户手上。用户能摸到的是自家聊天框。生产环境只有官网在线，V2 的 Hub 未部署，客户端没有默认 Hub 地址。

## 1.3 勘查发现的六个硬缺口

| # | 缺口 | 位置 |
|---|---|---|
| 1 | 良知不在脊柱里：只存在本机快照 `identity/sovereign_state.json`，只在对话、导入、关机三处保存；变更不是可重放的事件，多设备同步不带良知 | `crates/quetzalcoatl-daemon/src/daemon.rs`（`save_sovereign_snapshot`、`load_or_init_sovereign_bundle`） |
| 2 | 种子与自检标签不能直接送进用户会话：`operator-01` 以高权威要求一切文件修改委派 Worker；自检规则要求每条回复带可见标签 | `daemon.rs`（`default_seed_conscience`）、`crates/quetzalcoatl-ewave/src/assembler.rs`（`SELF_CHECK_STATIC_RULE`） |
| 3 | 召回基本不可用：向量是 64 维词法哈希；触发兜底要求记忆正文包含整句提问；全文检索把整句当短语；问题为空时带上全部记忆；V1 导入的灵魂只落成普通记忆，图节点不带记忆编号 | `crates/quetzalcoatl-ewave/src/graph.rs`（`hash_embed`）、`assembler.rs`、`crates/quetzalcoatl-spine/src/store.rs`（`search_memories_fts`）、`daemon.rs`（`sync_imported_memories_into_ewave`） |
| 4 | 写回的证据链是空的：守护进程从不登记相处记录，有界层一律挂起；证据为空时去重键恒定，第二次纠正被当成重复；修改预算从不复位；仲裁器是未使用的字段 | `crates/quetzalcoatl-ewave/src/arbiter.rs`、`daemon.rs`（字段 `_arbiter`） |
| 5 | 根私钥、设备种子、纪元密钥明文与快照同存一个文件 | `daemon.rs`（`PersistedSovereignState`） |
| 6 | 导出包不含良知，导入只恢复记忆表，命令行没有导入入口 | `crates/quetzalcoatl-spine/src/archive.rs` |

另有两条与挂载直接相关的事实：

- 挂载只在守护进程自己拉起宿主时临时注入（`crates/quetzalcoatl-harness/src/drivers/claude.rs` 的 `build_launch_plan`，只注册了压缩之前与回合结束两个事件，命令是 node 脚本）；用户自己开的会话接不到。
- 守护进程拉起宿主时会复制用户的宿主配置（`crates/quetzalcoatl-harness/src/gateway.rs` 的 `copy_and_strip_cred_dir`），其中包含用户层的钩子与已启用插件——一旦把挂载装进用户层，受管运行会递归触发自己的钩子。

---

# 第二部分：所有者拍板的六条前提与被取代的旧决策

## 2.1 六条前提（2026-11-28 拍板）

| # | 前提 | 影响冲刺 |
|---|---|---|
| **P1** | 治理面只有「看」和「签」，没有输入框 | S5 |
| **P2** | 撤掉手机对话端。手机以后只做推送拍板、治理面、给手机宿主当数据源，另行审批 | S0、S10 |
| **P3** | 无人在场时，守护进程可以调度宿主不带界面地跑（探索、后台反思、IM 来信）。循环和模型调用都是宿主的，用宿主自己的登录；守护进程自身永不直接调模型 | S1、S8 |
| **P4** | 拆除 `qz chat`、各端输入框与对话记录、Hub 的模型代理；语音冻结；不做群聊界面 | S1、S5、S6 |
| **P5** | 用户自己的会话默认只用「不会挡路」的挂点（钩子、MCP、状态栏、插件）。回环网关降为受管运行与可选的深度模式 | S2 |
| **P6** | 「抹除」是真删：每条往事的正文单独加密存放，抹除就是销毁它的钥匙，签名链只留一个空壳 | S3 |

## 2.2 被取代的旧决策

| 旧决策 | 处置 |
|---|---|
| D-12 手机端内嵌轻量引擎（Koog / SwiftAgent） | 被 P2 取代，撤销 |
| D-24 五端「三档认知密度」 | 被 P1 取代，只保留检视一档并演化为治理面 |
| D-11 默认套四层非侵入代理壳 | 被 P5 修订：代理壳只用于受管运行与可选深度模式 |
| D-22 语音与端侧小模型 | 语音冻结；端侧推理加载器是否重启，由 S3 的召回评测决定 |
| D-01 中的「可选零日志开箱模型代理」 | 被 P4 取代，删除 |
| D-21 中「群房间」的自有显示 | 被 P4 取代：群住在别人的 IM 里，协议与控场保留 |

---

# 第三部分：架构修订要点

## 3.1 手边四层

| 层 | 是什么 | 放什么 |
|---|---|---|
| 宿主内 | 钩子、插件、MCP 工具、斜杠命令、状态栏、宿主自己的权限提示 | 一切日常动作 |
| 系统层 | 通知、托盘、推送 | 需要用户但用户不在宿主里的事 |
| 治理面 | 自有界面，只看和签 | 底线、翻海、设备、记录、带走 |
| 终端一行 | `qz` | 接上、诊断、导出导入 |

## 3.2 宿主会话挂载

- 钩子与 MCP 都是 `qz` 的子命令，直接读 `run/daemon.json` 与 `run/daemon.token` 走本地 IPC；不把任何令牌写进宿主配置。
- **失败即放行**：任何超时、守护进程不可达、解析失败，钩子都以成功码退出且不输出。唯一例外是底线校验失败：不注入，并在状态栏说明。
- 稳定内容（核心）在会话开始与压缩之后送入；易变内容（往事、披露）在每次提交之前送入。
- 用户会话里不要求模型输出可见的自检标签。

## 3.3 受管运行

守护进程自己拉起的宿主进程叫受管运行。它带环境标记（拟 `QUETZALCOATL_MANAGED_RUN=1`），用户层的钩子、MCP 与状态栏命令见到标记立即退出；它产生的相处记录单独标记，不计入独立证据。受管运行只用于无人在场的场景与洁净室验收。

## 3.4 良知事件化

- 事件类型放在 `quetzalcoatl-ewave` 的新模块里，经 `PackCompartment::Core` 写入脊柱；内核保持盲视。
- 两类事件从一开始就分开：**信号**（有人提交了一个写回请求）与**变更**（仲裁放行后的增量，同时带审计字段）。单机上两者连着发生。多设备下的合并方式在 S6 改定为：每台设备各自仲裁、写自己的变更，脊柱按 HLC 全序重放，收齐同一批事件的设备得到同一份良知（见 Task 6.5 与 `docs/PROTOCOL.md` §9.1a）。
- 第一条事件收编现有快照（基线）。启动时、以及收到其它设备的同步后重放；快照降为缓存。
- 写入顺序固定：先追加事件，再经唯一的应用函数改内存。

## 3.5 真删

往事的正文不进签名链。签名链里只放密文引用；正文以每条一把钥匙单独加密存放。抹除 = 销毁钥匙并把销毁同步到每台设备。

## 3.6 本人信号的信任锚

钩子与模型能执行的命令属于同一个系统用户，模型可以自己调钩子冒充用户。因此：

1. 显式信号只在同一轮里钩子从用户原话中确定性认出意图（或斜杠命令）时成立，回合结束时再用宿主的对话记录核对。
2. 显式信号最高只能写到「关于我的偏好」，且必披露。
3. 插件的工具前钩子拒绝模型通过命令行调用我们的钩子与 MCP 命令。
4. 底线只能在治理面签。

---

# 第四部分：实施计划

## 全局强约束（适用于以下每一个 Task）

- **宪章**：`AGENTS.md` 的命名、许可证、六语言门禁、Git 卫生与推送纪律全部适用。
- **四步法**：先写会失败的测试 → 运行确认红灯 → 实现 → 全门禁通过后中文原子提交。
- **每次提交前**：`cargo deny check licenses bans sources && cargo fmt --all -- --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace && bash scripts/tests/docs_links.test.sh`；动到 Hub 时加 Go 的构建、`go vet`、`go test -race`；动到 Web 时加 vitest 与 Playwright。
- **文档门禁**：`README.md` 与 `docs/*.md` 里不得出现尚未登记的 `qz` 子命令或不存在的路径。新增子命令必须登记进 `crates/quetzalcoatl-daemon/src/bin/qz.rs` 的 `USAGE_TEXT`；删文件时同步更新 `docs/USER_SCENARIOS.md` 附录 C。
- **需所有者当场授权的动作**：推送到 `main`、打发版标签、改生产服务器、改所有者本机的宿主配置、改 SayIt 仓库。
- **macOS 与 Windows**：验证机恢复前只保证编译和单测通过，不加新功能，严禁伪造其它操作系统的本地通过记录。
- **冲刺收尾**：按 `docs/USER_SCENARIOS.md` 对应场景在真机上走一遍，更新「现状」栏。从 S2 起每个冲刺升一个预发布版本。

---

## S0：立规

### S0 Contract

- **用户可见行为**：无。宪章、计划与定位文档和铁律一致。
- **验证命令**：`bash scripts/tests/docs_links.test.sh`、`cargo test -p quetzalcoatl-types --test workspace_hygiene`。
- **明确排除项**：任何代码改动。

### Task 0.1：新计划落盘与旧计划标注

**Files:**
- Create: `.opencode/plans/2026-11-28-quetzalcoatl-host-native-plan.md`
- Modify: `.opencode/plans/2026-11-24-quetzalcoatl-v2-architecture-and-plan.md`

- [x] **Step 1: 落盘本计划；旧计划顶部加指向本计划的状态说明，Task 5.1 / 5.2 标注撤销，Step 3b 标注冻结，D-11、D-12、D-21、D-22、D-24 标注处置**

### Task 0.2：宪章修订

**Files:**
- Modify: `AGENTS.md`

- [x] **Step 1: 第 5 节最前加入 000 号铁律与海/浪判据；第 1 节冷启动清单加入两份依据文档与本计划；第 4、5 节撤掉移动端内嵌引擎条款并写入 P3、P5；第 6 节的 12、15、16 标注冻结或撤销（保留原文）**

### Task 0.3：定位文档对齐

**Files:**
- Modify: `README.md`、`docs/ARCHITECTURE.md`、`docs/USER_SCENARIOS.md`

- [x] **Step 1: 改写定位段；`docs/USER_SCENARIOS.md` 第 6 节记下拍板结果**
- [x] **Step 2: 运行验证命令，全绿后提交**

---

## S1：封口

### S1 Contract

- **用户可见行为**：自家的对话入口不存在了。`qz` 没有对话子命令；Web 与 Linux 桌面端没有输入框和对话记录，只剩只读的检视视图。
- **功能性要求**：「拉起宿主当 Worker 并做洁净室验收」的能力完整保留在内部委派接口上。
- **为什么排在最前**：对话轮不仅违规，还绕过仲裁器直接写记忆图和快照；不先删，后面的数据面改造没有干净的起点。
- **验证命令**：全局门禁；Web 的 vitest 与 Playwright。
- **明确排除项**：macOS 与 Windows 的对话视图（不走守护进程、不随包发布，S5 处理）；治理面（S5）。

### Task 1.1：抽出验收链路

**Files:**
- Modify: `crates/quetzalcoatl-daemon/src/daemon.rs`、`crates/quetzalcoatl-daemon/src/local_ipc.rs`、`crates/quetzalcoatl-daemon/src/lib.rs`、`crates/quetzalcoatl-daemon/src/bin/qz.rs`
- Test: `crates/quetzalcoatl-daemon/tests/e2e_single_node.rs`、`crates/quetzalcoatl-daemon/tests/qz_open_and_no_model.rs`

**Interfaces:**
- Consumes: `handle_chat` 的 Worker 分支（只依赖请求里的任务描述与验收 DAG）。
- Produces: 委派接口（拟 `IpcRequest::DelegateRun` / `handle_delegate_run`）与一次性的、非对话的命令行入口（拟 `qz delegate`，不进快速开始）。

- [x] **Step 1: 把依赖对话接口的用例改写为走委派接口：空跑校验被洁净室拦截、Worker 在独立 worktree 完成并签发验收标记、沙箱缺失时直接失败、Worker 跑在沙箱里、带工作区而未配模型时的报错**
- [x] **Step 2: 运行测试确认红灯**
- [x] **Step 3: 抽出委派处理函数与接口，登记命令行入口**
- [x] **Step 4: 全门禁验证并提交**

### Task 1.2：删除对话轮

**Files:**
- Modify: `crates/quetzalcoatl-daemon/src/daemon.rs`（`handle_chat` 的 routine 分支、`execute_routine_gateway_turn`、`normalize_upstream_error_body`、`ChatRequest.thread_id`）、`local_ipc.rs`（`IpcRequest::Chat` / `IpcResponse::Chat`）、`bin/qz.rs`（`run_chat`、`send_single_chat_turn`、`USAGE_TEXT`）、`crates/quetzalcoatl-daemon/src/web_console.rs`（对话方法、假流式帧、白名单及其测试）

- [x] **Step 1: 增加断言：对话接口与 `qz chat` 不再存在；Web 白名单拒绝对话方法**
- [x] **Step 2: 运行测试确认红灯**
- [x] **Step 3: 删除上述代码与只服务它的用例；`model_not_configured_error` 的文案不再指向 Web 控制台**
- [x] **Step 4: 全门禁验证并提交**

### Task 1.3：删除输入框

**Files:**
- Modify: `surfaces/web/src/app.ts`、`surfaces/web/src/transport/client.ts`、`surfaces/web/src/transport/protocol.ts`、`surfaces/web/src/tiers`、`surfaces/linux/src/app.rs`、`surfaces/linux/src/views`
- Test: `surfaces/web/tests`、`surfaces/web/e2e`、`surfaces/linux/tests/dynamic_link_and_ui.rs`

- [x] **Step 1: 改写用例：页面上不存在输入框与对话记录；只读检视视图可用**
- [x] **Step 2: 运行测试确认红灯**
- [x] **Step 3: Web 与 Linux 去掉输入框、对话记录、发送路径与三档切换，暂时只留检视视图**
- [x] **Step 4: 全门禁、vitest、Playwright、Linux 无头冒烟通过后提交**

### Task 1.4：受管运行标记与配置隔离

**Files:**
- Modify: `crates/quetzalcoatl-harness/src/drivers/mod.rs`（`build_common_sandbox_env`）、`crates/quetzalcoatl-harness/src/gateway.rs`（`copy_and_strip_cred_dir`）
- Test: `crates/quetzalcoatl-harness/tests/harness_pitfalls.rs`

- [x] **Step 1: 增加用例：受管运行的环境里带标记；复制出的宿主配置只含凭据白名单，不含用户层的钩子与已启用插件**
- [x] **Step 2: 运行测试确认红灯**
- [x] **Step 3: 注入标记；配置复制改为凭据白名单，存根设置由我们合成**
- [x] **Step 4: 全门禁验证并提交**

### Task 1.5：文档同步

**Files:**
- Modify: `README.md`、`docs/ARCHITECTURE.md`、`docs/MIGRATION_V1_TO_V2.md`、`docs/USER_SCENARIOS.md`、`website/app`（安装页与首页文案）

- [x] **Step 1: 删去对话命令与对话界面的描述；`docs/USER_SCENARIOS.md` 的现状栏与附录 C 更新**
- [x] **Step 2: 文档门禁与官网单测通过后提交**

---

## S2：接上 Claude Code

### S2 Contract

- **用户可见行为**：安装的最后一步自动接上。之后正常启动 Claude Code：会话开始带入他的核心；每次提交带入相关往事；宿主压缩对话后核心还在；可以在对话里让模型查往事；状态栏有他的名字和状态；守护进程停了，Claude Code 照常工作。
- **功能性要求**：中性种子与旧快照迁移；宿主会话档位；召回地板；V1 导入映射；宿主会话 IPC；钩子、MCP、状态栏、接上、诊断五个子命令；Claude Code 插件包；安装器集成。
- **已核实的宿主事实**（Claude Code 2.1.332）：支持本地插件源与非交互安装；命令型钩子经标准输出注入上下文；压缩之前的钩子输出只会成为压缩指令，重贴核心必须挂在压缩之后。
- **验证命令**：全局门禁；新增的端到端测试。
- **真机验收**（动所有者机器前当场确认）：在所有者的开发机上装本冲刺的构建，用 `qz import-v1` 导入 V1 灵魂，接上其 Claude Code，问一件只有 V1 记忆里才有的事。
- **明确排除项**：任何写回（S4）；其它宿主（S9）；回环网关作为用户会话路径。

### Task 2.1：可以送进用户会话的内容

**Files:**
- Modify: `crates/quetzalcoatl-daemon/src/daemon.rs`（`default_seed_conscience`、快照加载处的迁移）、`crates/quetzalcoatl-ewave/src/assembler.rs`（`AssemblyRequest` 增加注入面档位）

- [x] **Step 1: 用例：宿主会话档位的输出不含委派 Worker 的条款，也不要求可见标签；旧快照加载后种子被替换并重新签名**
- [x] **Step 2: 确认红灯**
- [x] **Step 3: 中性种子（用 `ConscienceManifest::sign_with_root` 重签）、迁移、档位**
- [x] **Step 4: 全门禁验证并提交**

### Task 2.2：召回地板

**Files:**
- Modify: `crates/quetzalcoatl-ewave/src/assembler.rs`、`crates/quetzalcoatl-spine/src/store.rs`（`search_memories_fts`）、`crates/quetzalcoatl-daemon/src/daemon.rs`（`sync_imported_memories_into_ewave`）

- [x] **Step 1: 用例：一句自然的中文或英文提问能召回正文里只含其中几个词的记忆；问题为空时不带往事；召回条数不超过上限；召回结果能回指到记忆条目**
- [x] **Step 2: 确认红灯**
- [x] **Step 3: 重写全文检索查询与触发兜底；图节点带记忆编号；空问题与上限**
- [x] **Step 4: 全门禁验证并提交**

### Task 2.3：V1 导入映射

**Files:**
- Modify: `crates/quetzalcoatl-daemon/src/daemon.rs`、`crates/quetzalcoatl-spine` 的 V1 导入模块
- Test: 现有 V1 合成夹具

- [x] **Step 1: 用例：V1 灵魂的自述进入身份与价值，关于用户的部分进入「关于我」层**
- [x] **Step 2: 确认红灯**
- [x] **Step 3: 实现映射；导入物一律不进核心层与底线**
- [x] **Step 4: 全门禁验证并提交**

### Task 2.4：宿主会话接口

**Files:**
- Create: `crates/quetzalcoatl-daemon/src/host_sessions.rs`
- Modify: `crates/quetzalcoatl-daemon/src/local_ipc.rs`（新请求与响应、`IpcClient` 超时可配）、`daemon.rs`（分发）、`lib.rs`（导出）、`web_console.rs`（新方法不进白名单，并补进拒绝清单的测试）

**Interfaces:**
- Consumes: `ContextAssembler::assemble`、`Conscience::take_disclosures`。
- Produces: 拟 `HostSessionStart` / `HostPromptSubmit` / `HostTurnEnd` / `HostPostCompact` / `HostStatusLine` / `HostMcp`；会话登记表（每轮带入的条目编号）。

- [x] **Step 1: 用例：会话开始返回核心；提交之前按提问返回往事并登记条目；压缩之后重新返回核心；读路径在全局状态锁被占用时仍在时限内返回；Web 调用这些方法被拒**
- [x] **Step 2: 确认红灯**
- [x] **Step 3: 实现模块与接口**
- [x] **Step 4: 全门禁验证并提交**

### Task 2.5：钩子命令

**Files:**
- Create: `crates/quetzalcoatl-daemon/src/host_hook.rs`
- Modify: `crates/quetzalcoatl-daemon/src/bin/qz.rs`（拟 `qz hook`，登记进 `USAGE_TEXT`）

- [x] **Step 1: 用例：各事件的输入输出符合宿主约定；守护进程不可达、超时、输入畸形时以成功码退出且无输出；见到受管运行标记立即退出**
- [x] **Step 2: 确认红灯**
- [x] **Step 3: 实现（用 `IpcClient::from_runtime_info`，不做状态探活）**
- [x] **Step 4: 全门禁验证并提交**

### Task 2.6：MCP 命令

**Files:**
- Create: `crates/quetzalcoatl-daemon/src/host_mcp.rs`
- Modify: `crates/quetzalcoatl-daemon/src/bin/qz.rs`（拟 `qz mcp`）、`crates/quetzalcoatl-harness/src/mcp_bridge.rs`（宿主会话主体与显式工具白名单）

- [x] **Step 1: 用例：工具清单只有「查往事」，不出现 Router 专用工具；守护进程重启后（令牌已变）调用仍然成功；召回有上限**
- [x] **Step 2: 确认红灯**
- [x] **Step 3: 实现标准输入输出的 MCP 循环与转发**
- [x] **Step 4: 全门禁验证并提交**

### Task 2.7：插件包与接上命令

**Files:**
- Create: `packages/harness-enhancers/claude-code-plugin/`（插件清单、钩子表、MCP 配置）、`crates/quetzalcoatl-daemon/src/host_connect.rs`
- Modify: `crates/quetzalcoatl-daemon/src/bin/qz.rs`（拟 `qz connect`，含撤销）

- [x] **Step 1: 用例：接上后本地插件源写在 `QUETZALCOATL_HOME` 下、钩子表里是 `qz` 的绝对路径；重复执行不重复写；撤销后宿主配置逐字节还原；宿主不存在时给出一句可执行的提示**
- [x] **Step 2: 确认红灯**
- [x] **Step 3: 实现（插件文件内嵌进 `qz`；改动前备份；用 `discover_coding_agents` 定位宿主）**
- [x] **Step 4: 全门禁验证并提交**

### Task 2.8：诊断、状态栏与安装器

**Files:**
- Modify: `crates/quetzalcoatl-daemon/src/bin/qz.rs`（拟 `qz doctor`、`qz statusline`）、`scripts/install.sh`、`scripts/install.src.ps1`（并重新生成 `scripts/install.ps1`）
- Test: `scripts/tests/install_verify_sig.test.sh`

- [x] **Step 1: 用例：诊断按宿主报告四项；状态栏只在用户没有自定义时写入；安装末尾接上失败不算安装失败；卸载先撤销；`qz up` 不再打印控制台地址**
- [x] **Step 2: 确认红灯**
- [x] **Step 3: 实现**
- [x] **Step 4: 全门禁验证并提交**

### Task 2.9：端到端与真机验收

**Files:**
- Create: `crates/quetzalcoatl-daemon/tests/e2e_host_attach.rs`（含「假 Claude Code」夹具：按插件的钩子表依次触发钩子）

- [x] **Step 1: 用例：开场带入、提交带入、压缩后重贴、守护进程停机时放行、受管运行里钩子不触发**
- [x] **Step 2: 全绿后提交**
- [x] **Step 3: 真机验收（当场授权）；更新 `docs/USER_SCENARIOS.md` 现状栏；升预发布版本**

> **落地说明**：2026-11-28 在所有者的开发机上用官方安装脚本装 2.0.0-alpha.5（自动接上 Claude Code 与 Codex，`qz doctor` 全通，Codex 待在宿主里信任钩子），`qz import-v1` 导入 V1 灵魂（131 条记忆），然后在一个空目录里直接问 Claude Code 一件只有 V1 记忆里才有的事：它答对了，并以 V1 里的名字自我介绍；状态栏显示他的名字与「已接上」。

---

## S3：数据面打底

### S3 Contract

- **用户可见行为**：没有新界面。写进去的东西从此靠得住。
- **验证命令**：全局门禁；写入后强杀进程重启仍在；清空快照后仅靠重放得到同一份良知；抹除后在本机数据库与已封存的数据包里都读不出正文；`ConscienceBench` 全绿。
- **明确排除项**：多设备（S6）；任何用户可见的写入口（S4）。

### Task 3.1：良知事件化与重放

**Files:**
- Create: `crates/quetzalcoatl-ewave/src/` 下的变更日志模块
- Modify: `crates/quetzalcoatl-ewave/src/arbiter.rs`、`crates/quetzalcoatl-daemon/src/daemon.rs`、`crates/quetzalcoatl-fabric/src/sync_actor.rs`（`ingest_packfiles_and_rehydrate` 之后重放）

- [x] **Step 1: 用例：基线事件收编现有快照；放行的变更是一条同时带审计字段与增量的事件；清空快照后重放得到逐字节相同的良知与仲裁器状态（去重键、冷却历史）；信号与变更是两类事件；过期纪元的变更在重放时被丢弃；兼容已有的 V1 导入事件**
- [x] **Step 2: 确认红灯**
- [x] **Step 3: 实现；写入顺序为先追加事件再应用；放行后不整份重写快照**
- [x] **Step 4: 全门禁验证并提交**

> **落地说明**：良知的每次变更写成脊柱里的一条 `sea.change` 事件，启动时重放；第一条事件收编出厂良知或旧快照。本任务只做到单机：「信号与变更分成两类事件」「过期纪元的变更在重放时丢弃」「收到同步后重放」「仲裁器的去重键与冷却历史随事件重放」四项并入 Task 6.5（良知跨设备），那里才有第二台设备可以验证。

### Task 3.2：真删

**Files:**
- Modify: `crates/quetzalcoatl-crypto`、`crates/quetzalcoatl-spine/src/store.rs`、变更日志模块

- [x] **Step 1: 用例：往事正文不出现在签名事件与数据包明文里；抹除后正文在本机与数据包中均不可恢复，签名链仍可验证**
- [x] **Step 2: 确认红灯**
- [x] **Step 3: 正文外置为每条一把钥匙的密文；抹除销毁钥匙并写一条可同步的事件；物化视图补删除**
- [x] **Step 4: 全门禁验证并提交**

> **落地说明**：正文用每条一把的钥匙封存后入链，钥匙放在可删除的私有状态块里。删除时主库清零、预写日志截断、全文索引的词条一并拿掉、检索索引里的文字与向量清空；端到端用例在抹除后扫描整个家目录确认找不到那段文字。抹除同步到其它设备并入 Task 6.5。

### Task 3.3：条目操作与提案扩展

**Files:**
- Modify: `crates/quetzalcoatl-ewave/src/conscience.rs`、`crates/quetzalcoatl-ewave/src/arbiter.rs`

- [x] **Step 1: 用例：提案可带类别、话题、触发词、来源与操作类型（增改、失效、不主动提、抹除）；良知的增改失效都经封装方法**
- [x] **Step 2: 确认红灯**
- [x] **Step 3: 实现**
- [x] **Step 4: 全门禁验证并提交**

> **落地说明**：设计有调整：没有扩展提案的形状。本人的直接修改（记住、纠正、不主动提、抹除）不是「提案」，由守护进程的 `sea_ops` 模块直接执行并经变更日志落盘；只有模型自发的写入才经仲裁器。记忆条目新增「不主动提」标记。

### Task 3.4：相处记录与仲裁器的两个缺陷

**Files:**
- Modify: `crates/quetzalcoatl-daemon/src/host_sessions.rs`、`crates/quetzalcoatl-ewave/src/arbiter.rs`

- [x] **Step 1: 用例：用户提交时开一条相处记录、回合结束时合上；受管运行的记录不计入独立证据；同一条目的第二次纠正被接受；修改预算按规则复位**
- [x] **Step 2: 确认红灯**
- [x] **Step 3: 实现**
- [x] **Step 4: 全门禁验证并提交**

> **落地说明**：相处记录按会话登记（一个宿主会话一条，回合结束时更新），无痕的会话不登记；受管运行不触发用户层钩子，所以不产生相处记录。仲裁器的两个缺陷已修并有回归用例。

### Task 3.5：密钥离开快照

**Files:**
- Modify: `crates/quetzalcoatl-daemon/src/daemon.rs`（`PersistedSovereignState`）

- [x] **Step 1: 用例：快照文件里不含根私钥、设备种子与纪元密钥；旧文件加载后自动迁移；日常验签只用公钥**
- [x] **Step 2: 确认红灯**
- [x] **Step 3: 实现**
- [x] **Step 4: 全门禁验证并提交**

> **落地说明**：密钥迁到单独的 `identity/keys.json`（0600），旧文件加载后自动迁移。「日常只用公钥」随 Task 5.3 的口令包裹一起做到了：设口令后根私钥封存，启动与同步只用根公钥。

### Task 3.6：召回评测

**Files:**
- Create: 评测用例与报告（合成数据，中英文）

- [x] **Step 1: 建立可复现的召回评测，出第一份基线数字，报告落盘到 `docs/bench/`**

---

## S4：写回回路

### S4 Contract

- **用户可见行为**：在 Claude Code 里说「记住……」，新开一个会话问得到；说「不对，应该是……」，旧的作废；说「别再提这个」，他不再主动提；说「凭什么」，看到上一轮带进去的条目与出处；开了无痕，这一段什么都不留。
- **实施前先验证**：宿主是否允许钩子给工具调用盖上「这是第几轮」的票据。不允许就退回到按会话的最近一轮关联。
- **验证命令**：全局门禁；端到端用例覆盖契约的每一句；`ConscienceBench` 里「工具输出夹带改写指令」的用例经真实接口重跑确认落不了库；模型自己调钩子冒充用户的用例被拒。
- **明确排除项**：后台反思（S8）；底线签署（S5）。

### Task 4.1：接通仲裁器与写工具

**Files:**
- Modify: `crates/quetzalcoatl-daemon/src/host_sessions.rs`、`crates/quetzalcoatl-daemon/src/host_mcp.rs`、`crates/quetzalcoatl-daemon/src/daemon.rs`

- [x] **Step 1: 用例：记住、纠正、不主动提、抹除、凭什么、记了什么六个工具；每次只提交一条提案；纪元来自真实的租约**
- [x] **Step 2: 确认红灯**
- [x] **Step 3: 实现（写工具在宿主会话模块里直接调用 `evaluate_proposals`）**
- [x] **Step 4: 全门禁验证并提交**

> **落地说明**：纪元取自 Hub 见证的租约（单机为 1）。工具调用本身不带会话编号：宿主支持工具前钩子时，由钩子登记「这次调用属于哪个会话」；不支持时归到最近提交过一句话的那个会话。

### Task 4.2：信任锚与防伪造

**Files:**
- Modify: `crates/quetzalcoatl-daemon/src/host_sessions.rs`、`crates/quetzalcoatl-daemon/src/host_hook.rs`、`packages/harness-enhancers/claude-code-plugin/`

- [x] **Step 1: 用例：用户原话含意图时按显式信号计；模型自发或工具输出夹带时按不可信计；回合结束时与对话记录不符的信号被撤回；显式信号写不进核心层；模型经命令行调用我们的钩子被拒**
- [x] **Step 2: 确认红灯**
- [x] **Step 3: 实现**
- [x] **Step 4: 全门禁验证并提交**

> **落地说明**：三道闸：模型在命令行里调用宿主专用入口被工具前钩子拒绝；以本人名义做的改动在回合结束时和宿主的对话记录核对（只认用户亲手输入的消息行），核对不上就撤回，抹除则在执行前核对；对话里的改动最高只写到「关于我」这一层。模型与钩子是同一个系统用户，前两道挡得住被注入的指令顺手而为，挡不住能任意执行命令的模型刻意绕过；第三道限定了最坏结果。

### Task 4.3：斜杠命令、无痕、披露出口与回执

**Files:**
- Modify: `packages/harness-enhancers/claude-code-plugin/`、`crates/quetzalcoatl-daemon/src/host_sessions.rs`、`crates/quetzalcoatl-daemon/src/host_hook.rs`

- [x] **Step 1: 用例：无痕期间不登记、写工具拒绝、状态栏显示、可转正；目录标记文件（拟 `.quetzalcoatl-off-record`）进入即无痕；披露在下次会话开头出现一次后出队；回合结束时显示「记下 N 条」**
- [x] **Step 2: 确认红灯**
- [x] **Step 3: 实现**
- [x] **Step 4: 全门禁验证、真机走查、提交、升预发布版本**

---

> **落地说明**：「可转正」没有做：无痕时什么都不暂存，所以没有整段转正，要留的那一句恢复记录后再说一次。真机走查与升版本留到发版前（动所有者本机的宿主配置需要当场确认）。

## S5：他是谁、我的底线、治理面

### S5 Contract

- **用户可见行为**：第一次在宿主里见面，他问几句就认识了；在治理面写下并签署自己的底线；能翻到他、他眼里的我、我们、往事；导出的包能在另一台机器上完整恢复。
- **验证命令**：全局门禁；Web 的 vitest 与 Playwright；导出后在空目录导入，良知逐项一致。
- **明确排除项**：macOS 与 Windows 的新功能。

### Task 5.1：初见与治理接口

**Files:**
- Modify: `crates/quetzalcoatl-daemon/src/host_sessions.rs`、`local_ipc.rs`、`web_console.rs`

- [x] **Step 1–4: 首次会话开头的初见说明；只读与治理 IPC（列出与搜索往事、四页内容、条目动作、披露的证据链、设备、记录时间线）；Web 白名单同步**

> **落地说明**：初见在头几次会话开场出现，认识用户后不再问。治理 IPC 是 `docs/GOVERNANCE_SURFACE.md` 第 3 节的 sea_* 方法；Web 托管只剩静态资源、本机握手与 POST /rpc，长连接、数据快照与群组产物提交一并删除。

### Task 5.2：Web 治理面

**Files:**
- Modify: `surfaces/web/src`

- [x] **Step 1–4: 六页（他、我、我们、往事、设备、记录）；每条三个动作（改、不主动提、抹除）；没有输入框**

> **落地说明**：实际是九页（加了总览、底线、宿主）。单测 147 个、端到端 41 个，其中两条在真守护进程上逐页读出。

### Task 5.3：签署与口令

**Files:**
- Modify: `crates/quetzalcoatl-ewave/src/conscience.rs`（已有签名函数）、`crates/quetzalcoatl-crypto`、`web_console.rs`、`bin/qz.rs`

- [x] **Step 1–4: 第一次签署时设口令，根私钥从此用口令包裹，只在签署与设备变更时解开（不加新依赖）；底线页写短句、输口令即签；命令行等价入口**

> **落地说明**：口令（Argon2id 核对记录）、底线页输口令即签、吊销设备要口令都做了。根私钥用口令包裹：口令一经设定（第一次签底线、带口令导出、恢复时），`identity/keys.json` 里只留封存的根私钥与根公钥。根私钥在运行期原本只用于三件事——启动时重建设备环、批准新设备、吊销设备——启动改为按根公钥核对并重放签过名的成员变更日志（日志随成员状态落盘），后两件与签底线、导出恢复包、第一次在 Hub 注册一起改为按需用口令解开（命令行在需要时问口令，`--passphrase-stdin` 可从标准输入读）。命令行等价的签署入口没有做，签署只在治理面。

### Task 5.4：完整带走

**Files:**
- Modify: `crates/quetzalcoatl-spine/src/archive.rs`、`bin/qz.rs`

- [x] **Step 1–4: 导出包含良知全部内容；新增导入命令并登记；导入可完整恢复**

> **落地说明**：导出包里有人能读的「海」、签名事件与口令封存的恢复包；`qz import` 只恢复进空目录，以同一个身份继续。用例覆盖：改过的条目回来、抹除的不回来、口令不对打不开、已有海的目录拒绝恢复。

### Task 5.5：其余拆除与桌面治理面

**Files:**
- Modify: `crates/quetzalcoatl-client-core`（删 `llm_stream_bridge.rs`）、`crates/bindings`、`surfaces/linux`、`surfaces/macos`、`surfaces/windows`

- [x] **Step 1–4: 共享核心与绑定去掉对话流；Linux 改成与 Web 同构的治理面；macOS 与 Windows 删对话视图，只留能编译的治理外壳（以 CI 原生跑点为准）**

> **落地说明**：比原计划删得更彻底：Linux 改成九页治理面以后，共享客户端核心、UniFFI 绑定与浏览器端 WASM 客户端都没有了使用者，一并删除（宪章第 6 节第 14、17 条标为撤销）。macOS 与 Windows 只剩打开 `qz open` 的外壳，本机没有工具链，只能靠 CI 的原生跑点验证。

### Task 5.6：文档与官网

- [x] **Step 1: README、架构、无障碍清单、官网文案同步；升预发布版本**

> **落地说明**：README 按「住进宿主」重写，架构文档的客户端一节、无障碍清单的 Linux 一节、官网的接上宿主与多设备两页同步；版本升到 2.0.0-alpha.5。

---

## S6：官方 Hub 与多设备

### S6 Contract

- **用户可见行为**：第二台设备扫码即到；丢了能一步切断；知道有新版。
- **验证**：两台真机完成配对、合盖后控制权转移、吊销、在一台上纠正的内容在另一台生效。
- **明确排除项**：V1 同步服务的下线（另议）。

- [x] **Task 6.1**：删除 `hub/internal/llmproxy` 及其挂载、配置与文档。
- [x] **Task 6.2**：Hub 部署包（编排文件、环境变量模板、隧道说明）；运行指标；元信息接口（最低客户端版本、公告）。
- [x] **Task 6.3**：**生产部署（当场授权）**——与 V1 同步服务并存；走现有的 Cloudflare 隧道，地址发现的 UDP 端口直连公网；登录接 Causally；记录做法与回滚。
  > **落地说明**：2026-11-28 上线。与 V1 同步服务共用 `sync.quetzal.plutokeating.beer`，由前置的 Caddy 按路径分流（两边的接口路径不重叠），没有动远程托管的隧道。地址发现没有开（需要一个解析到服务器本身的域名），设备间全部经 Hub 中继。登录用 OPAQUE 口令而不是 Causally：第一次登录即注册，不需要第三方账号。做法与回滚记在维护者的部署记录里。
- [x] **Task 6.4**：客户端内置官方 Hub 地址，可改；登录命令无参即官方。
  > **落地说明**：`qz login` 不给 `--hub` 即官方 Hub，可用 `--hub` 或 `QUETZALCOATL_HUB_URL` 改；第一次登录自动注册；守护进程还没接 Hub 时自动带上地址重启。已在生产上端到端走通。
- [x] **Task 6.5**：良知跨设备——几台设备改的内容合到同一份良知上。
  > **落地说明**：条目钥匙与纪元钥匙经 Hub 上一条可以删除的封存钥匙通道传递（每份用接收设备的 X-Wing 公钥封存）；同步合进别的设备的变更后重放良知；抹除时本机销毁钥匙并删掉 Hub 上所有设备的副本，其它设备重放到抹除时销毁自己那一把（一直离线的设备要等它上线）。原定「只有持控制权的设备写变更、其它设备只提交信号」，2026-11-29 改定为各设备各自写变更、按 HLC 全序重放：控制设备合盖或断网时，手边这台说的「记住」不必等重新联网；信号也不必带着正文进链（否则抹除时多一处明文要销毁）。代价是仲裁门槛按设备各自计算、同一条目近乎同时被两台改时以 HLC 靠后者为准。决定与理由写进了 `docs/PROTOCOL.md` §9.1a，所有者 2026-11-29 确认接受。随之，从 Task 3.1 并过来的四项里，「收到同步后重放」做了；「信号单独成一类事件」与「过期纪元的变更在重放时丢弃」只在控制设备方案下有意义，不再做；仲裁器的去重键与冷却历史留在各设备本机，不随事件重放。
- [x] **Task 6.6**：配对体验（新机显示码、旧机确认）；配第二台设备时给应急码；吊销；同步状态进状态栏。
  > **落地说明**：新设备 `qz pair join` 一条命令等到旧设备确认、换回根密钥、收齐纪元钥匙后接管同一个身份并重启（原来的身份与脊柱挪到一边不删）；还没接 Hub 的新设备会自动带上官方 Hub 地址。两台真守护进程加真 Go Hub 的用例覆盖：配对后 B 上出现 A 的全部往事，A 抹除一条后 B 上也消失、B 的家目录里找不到那段文字。同步状态进了状态栏（接了 Hub 而同步失败或三分钟没走完时显示「同步中断」），治理面总览的同步状态与上次同步时间也接上了真实数据（原来写死）。应急码：`qz recovery-code` 生成（含 Agent 编号与 128 位秘密），之后每次同步把用它封好的恢复包交给 Hub（Hub 新增 `/v1/recovery/{agent}`，只存密文）；所有设备都丢了时 `qz recover` 凭应急码与登录口令（根私钥经 OPAQUE 取回）在新机器上找回，同步把他的海拉回来。真 Go Hub 的用例走完：口令不对、应急码不对都找不回，对了就回来。
- [x] **Task 6.7**：升级提示与最低版本门控。
  > **落地说明**：组网心跳每六小时读一次 `/v1/meta`：有新版时状态栏提示，低于最低版本时暂停同步并在状态栏说明。

---

## S7：拍板到通知

- [x] **Task 7.1**：审批端到端——权限请求进守护进程的待办队列，Linux 桌面通知带「同意、拒绝」，结果回写，运行继续；各端画好的假按钮接通或删除。
  > **落地说明**：真正要你拍板的是「把后台做完、验收通过的改动合进你的目录」：交办（宿主里的 `/quetzalcoatl:delegate` 与 `qz delegate`）验收通过后改动先停在它自己的工作树里，进守护进程的拍板队列；常驻的 `quetzalcoatld` 在有会话总线时经 `notify-send --action` 发桌面通知，上面两个键「合进去 / 不要」，点了就照办；终端里 `qz approve` 列出、`qz approve <编号> [--deny]` 拍板。状态栏的「几件事等你」与治理面总览的「几件事等你拍板」都接上了真实的队列（原来是写死的 0）。受管运行越权仍然直接拒绝，不进队列：越权不该由一个通知放行。守护进程重启后没拍板的事作废，工作树随之删除。
- [x] **Task 7.2**：验收入口翻转——在宿主里用斜杠命令触发洁净室验收，回执回到对话里；S1 留下的命令行入口只保留给无人在场的场景。
  > **落地说明**：`/quetzalcoatl:delegate` 把要做完的事交给后台：在会话目录派生的独立工作树里由宿主做，做完在洁净室验收，立刻返回编号，`/quetzalcoatl:delegate-status` 查进展。只认用户亲自用命令交办。
- [x] **Task 7.3**：受管运行的钩子换成 S2 的钩子命令，退役 `packages/harness-enhancers` 里的 node 脚本。
  > **落地说明**：四个 node 包（`claude-code-hooks`、`codex-hooks`、`opencode-v2-plugin`、`pi-extension`）连同只为它们存在的「压缩后取回核心」「自检上报」两个 IPC 方法与按运行签发的受限钩子令牌一并删除。受管运行不需要钩子：核心由回环网关每次请求钉在 `system` 末尾，压缩丢不了；而 `qz hook` 在受管运行里本来就直接放行。沙箱里从此没有通往守护进程的令牌与地址。

---

## S8：他自己的人生

- [x] **Task 8.1**：不带界面的宿主运行器——沙箱、探索时零对外写、预算上限、受管运行标记。
  > **落地说明**：反思时他可以记下一件好奇的事；空闲时（一天至多一次）以受管运行拉起宿主的非交互模式去读：只开放搜索与读网页，明确禁用命令、编辑与写文件，轮数有上限、有超时，工作目录在 `QUETZALCOATL_HOME/reflection/explore`。读到的要点带出处，作为模型发起的写入经仲裁器落成「来源不可信、只作参考」的往事。`qz reflect --explore` 立即去读一次。
- [x] **Task 8.2**：节律调度——守护进程按 `crates/quetzalcoatl-kernel/src/heart.rs` 的节律在空闲时发起探索；治理面给预算与安静时段。
  > **落地说明**：守护进程每十分钟看一眼：用户超过半小时不在宿主里、离上次反思超过六小时、有新的相处才回想；出去读一天至多一次、每次至多 8 轮。预算就是这几道固定上限，不另设可调的额度。不打扰的时段在治理面「他」页写成一句话来选（随时、夜里、上班时；别的钟点用 `qz reflect --quiet-hours`），时段内既不回想也不出去读。没有接 Heart：Heart 管的是内核里的运行节拍，独处的节律只需要「用户在不在」与这几道上限。
- [x] **Task 8.3**：后台反思——对已登记的相处记录由宿主不带界面地跑一遍，产出写回提案，仍经仲裁器；核心层的多证据门槛从这里才真正运转。
  > **落地说明**：每个回合结束记下对话记录的位置（只在本机）；反思只看用户与模型说的话，提议逐条经仲裁器（往事即时写入，性情要证据够，核心价值要跨多段相处并过冷却期）。`qz reflect` 立即回想一次。
- [x] **Task 8.4**：他先开口——一天至多一件，在下次会话开头提一句，能关。
  > **落地说明**：反思可以留下一件想先提的事，下次会话开场提一句，一天至多一次，无痕目录里不提；`qz reflect --quiet` 关掉。
- [x] **Task 8.5**：治理面新增「他最近」「我们」两页与迎合滑杆。
  > **落地说明**：「我们」页与迎合滑杆在 Web 与 Linux 治理面里。「他最近」没有另起一页，而是「他」页的最后一节「他独处时」：他是谁和他最近做了什么是同一个问题的两半，拆成两页只会让人来回翻。这一节列出上次回想、上次出去读与读到的几条、他好奇的事、下次想先提的事，以及节律的两句话。
- [x] **Task 8.6**：依据 S3 的召回评测，决定是否引入本机语义向量（届时重启端侧推理加载器）。
  > **落地说明**：决定：这一版不引入本机语义向量。召回评测里「完全换了说法」为 0%，但引入向量需要随包带模型或按需下载，端侧推理加载器仍冻结；以宿主侧的模型主动用 recall 查询作为补偿。

---

## S9：更多宿主与外面的进来

- [x] **Task 9.1**：OpenCode、Codex、DeepSeek Harness 的接入；发现新宿主时通知一键接上；诊断里的接入表。
  > **落地说明**：`qz connect` 一次接上本机有的全部宿主，`qz doctor` 按宿主列出每一步，治理面「宿主」页列出四个宿主并标明装了没有、接上没有、下一步该做什么（新装的宿主在那里显示「未接上 · qz connect」，这就是「发现即可一键接上」的入口，不另弹通知）。
  > - Codex：本地插件源 + 同形钩子 + 工具通道，第一次要在 Codex 里信任钩子；对话记录核对认得 Codex 的格式。
  > - OpenCode 2.4.1：插件目录放进 `~/.config/opencode/plugins/`，由它自己加载（TypeScript 入口）；插件自己登记 `qz mcp`，不改用户的配置文件。核心在每次 `context`（含压缩）里放进 `system`。在隔离目录里用真 OpenCode 核实了加载与 MCP 登记；挂点行为由用例用 node 加载同一份插件、经真守护进程验证。
  > - DeepSeek Harness 0.2.1：插件放在 `QUETZALCOATL_HOME` 下按绝对路径加载，在 `~/.dsh/cordis.patch.yml` 末尾加一段带标记的插入（插件 + `dsh-mcp-client`），对所有 profile 生效，撤下时用户自己的补丁一字不动。核心是系统提示的一节，往事是动态上下文。在隔离目录里用真 dsh 核实了补丁合成与插件导入。`dsh --version` 只打印版本号，发现改为认它装在 `@deepseek-ai/dsh` 包里。
  > - 真机验收（2026-11-28，所有者开发机，2.0.0-alpha.7）：`qz connect` 一次接上四个宿主，`qz doctor` 除 Codex 的钩子信任外全通。OpenCode 用所有者自己的登录真跑一次（`opencode run --standalone --model deepseek/deepseek-flash`），问名字答「我是神谷薰。」——名字只可能来自插件带进去的核心。DeepSeek Harness 在所有者的真实配置里合成出了我们的两项、导入了插件；它的模型要在 dsh 的网页 profile 里登录 DeepSeek，无头模式下没有凭据，所以没有真跑一次模型。
  > - 这两个宿主的对话记录（OpenCode 的 SQLite、dsh 的 zstd JSONL）不交给回合结束的挂点，以本人名义的改动按「核对不了」处理（不撤回），仍只能写到「关于我」。
- [x] **Task 9.2**：SayIt 自动合龙（需要 SayIt 仓库配合，跨仓改动另行确认）。
  > **落地说明**：SayIt 0.4.0 上线了只读接口（SayIt 仓库 `docs/READ_API.md`）。`qz sayit connect` 用个人令牌接上（令牌只存本机，0600），守护进程每五分钟按修订号增量取记录：一条记录成为一条往事（来源标为 SayIt），记录改了旧的抹除、新的接替，删了或移出令牌范围就抹除；落盘之后才上报游标，SayIt 据此显示「已入海」。用的是记录的 Markdown 而不是子树快照：往事要能在治理面里读、能导出、能真删，快照只进检索图做不到这些。没有跨仓改 SayIt。对 SayIt 真实的 Worker 实现（本机 workerd，开发登录造的一条记录与一个只读加游标的令牌）走了一遍：流入 1 条、游标前进、SayIt 上这条记录显示「已入海」；在 SayIt 里删掉后再拉，抹除 1 条。这一遍查出 `captured_at` 是毫秒数而不是字符串，已修。对线上 SayIt 的真跑要所有者在 SayIt 网页版建令牌后执行一次。
- [x] **Task 9.3**：通用导入（宿主自带的规则与记忆、各家对话导出包、角色卡），每次导入可整批撤回；只读的外部笔记来源。
  > **落地说明**：`qz bring <文件或目录>` 带进 Markdown、纯文本（宿主的 CLAUDE.md、AGENTS.md 这类规则与记忆文件就是 Markdown）与各家对话导出（ChatGPT、Claude 的 conversations.json，只取用户自己说的话）；按标题或空行切段，一批一个编号，来源在治理面里写明；`qz bring --undo <批次>` 整批抹除。角色卡（Character Card V1/V2/V3 的 JSON，或把卡片放在 `chara`/`ccv3` 文本块里的 PNG）的设定、性格、场景各成一条往事，不改他的核心。`qz bring --watch <目录>` 登记一个只读的笔记目录（例如 Obsidian 仓库）：守护进程每五分钟重读，每个文件一批，新增的带进来、改了的旧批次抹除再接替、删了的抹除；`--unwatch` 取消，已带进来的留着。

---

## S10：手机、群、团队岗位（只列方向，届时另行审批）

- 手机：推送里拍板、治理面、给手机宿主当数据源。
- 群：住在别人的 IM 里，我们只做加密、定序与控场。
- 团队共用的岗位 Agent：部署与托管流程。

---

# 第五部分：审视重点

1. **我们坏了不能挡路**。任何钩子路径上的超时、崩溃、畸形输入都必须放行。用例必须覆盖守护进程停机、全局锁被占用、令牌轮换三种情况。
2. **受管运行不得递归**。受管运行触发用户层钩子不仅会循环，还会让后台反思的输出被登记成新的相处记录，自产「独立证据」喂给核心层门槛。
3. **显式信号的伪造**。模型或被注入的内容可以自己调用钩子冒充用户。三道闸缺一不可（第三部分 3.6）。
4. **事件化一次定型**。信号与变更的分型、正文外置必须在 S3 定死；S6 做多设备时不得返工事件格式。
5. **订阅用户不被误伤**。用户会话不走回环网关；受管运行继续遵守宪章第 6 节的 1–4 条。
6. **文档门禁**。删文件、删子命令、加子命令都会触发 `scripts/tests/docs_links.test.sh`。

---

# 第六部分：冷启动交接

1. **必读**：`AGENTS.md`、本计划、`docs/ORIGIN_GOAL.md`、`docs/USER_SCENARIOS.md`、`docs/V2_GOAL.html`；已建成子系统的规范见旧计划第四、五部分。
2. **定位恢复点**：

   ```bash
   git status -s
   git branch -a
   git log -n 15 --oneline
   ```

   核对本计划中最后一个已勾选 `[x]` 的步骤与最新提交一致，先跑通上一个已完成 Task 的验证命令，再开始下一个未勾选步骤。
3. **不要续做旧计划的 Task 5.1 / 5.2**——它们已撤销。
