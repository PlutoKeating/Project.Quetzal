# dsh 完整分发设计（草案）

状态：**草案，待所有者批准。** 批准前不写产品代码，不发布任何 npm 包、Release 或插件索引条目。
日期：2026-12-01
调研材料：`/tmp/opencode/dsh-full-distribution/`（仓库外，不入库）。其中报告 `reports/DeepSeek Harness 完整插件分发.md` 是本草案的主要依据。

## 1. 要解决的问题

**谁用**：三类人。
- dsh 生态用户：已装 DeepSeek Harness 桌面版或 CLI，希望在 dsh 的插件页面或 `dsh plugin` 里看到并管理 Quetzalcoatl。
- Windows 小白：不用命令行，不一定知道 dsh，要的是双击安装。
- Linux 与高级用户：沿用现有 `install.sh`，可选再接 dsh。

**可观察的结果**：
- 装完后，守护进程在 dsh 关闭后继续运行，配对、同步、中继、合盖续跑不中断。
- dsh 里会话开始带入核心，提交带入相关往事，回合结束登记相处记录，工具可以查往事。
- `dsh plugin list` 能看到 Quetzalcoatl 的适配包，`dsh plugin remove` 只移除适配，不删除海。
- 卸载程序不删除用户的海。

**为什么**：`docs/ORIGIN_GOAL.md` 描述的用户要的是完整的、长期陪伴的他，不接受阉割版。多设备与合盖续跑依赖常驻守护进程，只能由系统级安装器保证。

## 2. 已确认的决策（所有者 2026-12-01）

| 议题 | 所有者选择 | 本草案的处理 |
|---|---|---|
| 完整边界 | 双向允许：用户可先用 `dsh plugin` 安装签名载荷，首次启动再拉取完整安装；也可直接用官方脚本或完整安装器安装，且安装结果必须能在 `dsh plugin` 中管理 | 见第 5 节「单安装核心与双入口」 |
| 守护进程生命周期 | 必须在 dsh 关闭后继续运行 | 由安装器登记计划任务（Windows）或 systemd user unit（Linux），与 dsh 无关 |
| Windows 首发入口 | 两条路径同等首发 | 双入口共用同一安装核心，磁盘结果一致 |
| 发布渠道 | npm 公共 registry、GitHub Release 签名资产、社区插件索引、官网下载页 | 四个渠道全部列入发布计划，发布动作需要维护者逐次显式授权 |
| Windows 签名 | 暂不签名，只提供 SHA-256 | **与报告验收标准冲突，见第 3 节** |
| 更新归属 | 安装器唯一负责，避免版本漂移 | 见第 5 节「更新」 |
| 首发平台 | Windows x64、Linux x64、Linux arm64 | 不含 macOS，不含 Windows arm64 |
| 实施顺序 | 先 Windows 核心交付链，再 bundle | **与报告建议的顺序不同，见第 3 节** |

## 3. 未解决的冲突（需要所有者再确认）

1. **无签名与 SmartScreen**。报告的验收标准第 2 条要求 Authenticode 签名并带时间戳。不签名时，从浏览器下载的 `Setup.exe` 会带 Mark-of-the-Web，SmartScreen 很可能拦截，小白会被挡在第一步。经 npm 解压的文件通常不带该标记（需真机验证），因此 dsh 入口受影响较小。这一点的代价需要所有者明确接受，或改为签名后再做 Windows 首发。
2. **实施顺序**。报告认为应先在真实 dsh 上跑通现有薄插件，再建 Windows 构建门禁，最后做安装器。你的选择是先做 Windows 核心链。两者并不冲突：dsh 真机验证只需一台 Windows 机器与一个已登录的 dsh 桌面版，可以与 Windows 核心工作并行。本草案采用并行，需要确认。
3. **「签名载荷」的切分**。「dsh 标准方式安装的签名载荷」与「首启拉取的完整安装」，哪些字节属于哪一边，未定。本草案给出默认切分（第 5 节），需要确认。

## 4. 目标、非目标、反目标

**目标**
- 同一版本号、同一签名清单下的全部组件：`qz`、`quetzalcoatld`、`quetzalcoatl-sandbox-exec`、Web 治理面、Windows 治理外壳。
- 两个入口（安装器、dsh 插件）共用一套安装核心，产生相同的磁盘状态。
- dsh 中可见、可管理；守护进程独立运行。
- 程序目录与数据目录分开，卸载程序不碰数据。

**非目标**
- 不做自己的对话客户端（000 号铁律）。dsh 插件只做宿主适配。
- 本轮不做 macOS 安装包，不做 MSIX 与 Microsoft Store。
- 不做第二个自动更新源。

**反目标**（不能发生的事）
- 不让 `postinstall` 或 `prepare` 承担安装，也不要求用户批准构建脚本。
- 不让 dsh 的卸载或禁用删除海。
- 不因为 dsh 未安装或插件失败而阻塞 dsh 启动；失败必须以可见状态呈现，不静默。
- 不把 Node 里的代码当成 OS 服务管理器使用。

## 5. 设计

### 5.1 产物与签名

同一次 release 产生四类资产，版本号相同：

1. 安装器：`Setup.exe`（Windows，per-user）、`install.sh`（Linux，已有）。
2. 完整运行时：`quetzalcoatl-<v>-windows-x64.zip`、`…-linux-x64.tar.gz`、`…-linux-arm64.tar.gz`（已有 Linux 两个）。
3. dsh 适配包：npm 包 `dsh.bundle` 与对应的 `.tgz`，同时挂到 GitHub Release。
4. 签名清单：`SHA256SUMS` 与 `SHA256SUMS.sig`，使用现有 Ed25519 信任根（`scripts/install.sh` 内置公钥）。

验证链：先用 Ed25519 验签 `SHA256SUMS`，再逐文件核对 SHA-256。npm 的 integrity 字段只作为额外校验，不作为信任根。

**签名范围的澄清**：本草案中「签名」指 Ed25519 清单签名，与现有 Linux 链一致。Authenticode（Windows 代码签名）是否启用，见第 3 节第 1 条。

### 5.2 单安装核心与双入口

新增一个安装核心（Rust crate，暂定名 `quetzalcoatl-install`），负责：验签清单、校验文件、建立版本目录、切换 `current`、登记守护进程自启、写入安装回执 `receipt.json`、按需调用 dsh 适配。

两个入口都调用它：

- **入口 A：安装器优先**。`Setup.exe` 或 `install.sh` 解压完整运行时，调用安装核心，最后执行 `qz connect`。若本机装有 dsh，就用 `dsh plugin --profile <p> add <本地 .tgz>` 装入适配包，使其出现在 `dsh plugin list` 中。dsh 未安装时只提示官方下载页，不代下。
- **入口 B：dsh 优先**。用户执行 `dsh plugin --profile <p> add <适配包>`。适配包的平台子包中携带签名的引导载荷（`qz` 与安装核心，与完整版同源）。dsh 首次启动时，适配层在后台调用安装核心，由核心拉取其余组件（`quetzalcoatld`、沙箱包装器、Web 治理面、Windows 外壳），验签、落盘、登记自启。启动过程不等待下载完成；未完成时治理面与 hook 显示「未安装运行时」，不阻塞 dsh。

**默认切分（待确认）**：npm 包携带 `qz` 与安装核心；首启拉取守护进程与其余组件。完整包也可以整体放进 npm 平台子包，体积与安装耗时需要真机测量。

### 5.3 磁盘布局（Windows，默认）

- 程序：`%LOCALAPPDATA%\Quetzalcoatl.App\`，下有 `versions\<v>\` 与稳定入口 `bin\qz.exe`、`bin\quetzalcoatld.exe`。切换版本时只改 `current` 指针。
- 数据：`%LOCALAPPDATA%\Quetzalcoatl\`（即 `QUETZALCOATL_HOME`），内含海、密钥、`install\receipt.json`。
- 自启：计划任务 `Quetzalcoatl Daemon`，登录触发，InteractiveToken，不保存密码，不是 Windows 服务。
- dsh：适配包作为 profile 的 bundle 出现；稳定的 `qz` 入口路径写入适配配置，升级后路径不变。

Linux 保持 `install.sh` 现有布局，适配包可选。

### 5.4 更新

**唯一更新源**：安装核心自身。dsh 适配包只读取 `receipt.json` 的版本号，版本不一致时提示用户，不下载、不升级。

更新顺序：停止新任务，SQLite checkpoint，停止派生的 hook 与 MCP 子进程，原子切换 `current`，新版本健康握手，失败则保持旧版可用。

**更新器选型未定**：报告推荐 Velopack。它的 Windows 布局与卸载语义成熟，但要求安装器拥有自己的布局。若 dsh 优先入口需要共享同一布局，就要证明 Velopack 可以被 dsh 首启静默调用，或改用自研的签名清单更新。见第 6 节问题 3。

### 5.5 卸载与数据

- 安装器卸载：删除程序、计划任务、快捷方式、协议关联与 dsh 适配链接，保留数据目录。`--purge` 需要二次确认。
- `dsh plugin remove`：只移除适配层，不停止守护进程，不删除海。
- 程序目录与数据目录分开，不使用同一个 packId，避免卸载器误删数据。

### 5.6 版本兼容

适配包的 `engines.dsh` 声明支持范围。本草案假设首发为 dsh 0.2.x 最新小版本，需要确认。版本不兼容时，适配层以可见状态拒绝激活，不崩溃。

## 6. 需要所有者确认的问题

1. Windows 无签名的代价：接受首发无 Authenticode，并在下载页说明 SmartScreen 提示；或把 Windows 安装器首发推迟到签名就绪，只让 dsh 入口先行。
2. 实施顺序：Windows 核心链先行，dsh 真机验证并行（需要一台 Windows 机器与已登录的 dsh 桌面版）。
3. 更新器选型：Velopack，还是自研的签名清单更新。
4. 「签名载荷」的切分：默认切分（npm 携带 `qz` 与安装核心，首启拉取其余）是否接受，或改为整包携带。
5. 首发 dsh 版本范围：是否只支持 dsh 0.2.x 最新小版本。

## 7. 验收标准（相对报告的修订）

以下全部需要真机证据，不接受单元测试替代。

1. 干净 Windows 10 1809 与 Windows 11 上，标准用户双击 `Setup.exe` 完成安装，无 UAC，无终端窗口。
2. **（条件项）** 若启用 Authenticode：所有 PE 与安装器签名通过，带时间戳。若不启用：下载页写明 SmartScreen 的预期提示，并记录真机上的实际提示。
3. 登录后计划任务启动守护进程，注销重登不产生双开。
4. 所有状态写入 `%LOCALAPPDATA%\Quetzalcoatl`，非 ASCII 用户名路径通过。
5. 真实 dsh（Windows 桌面版与 CLI）的会话开始、提交、工具前、回合结束各有至少一次真实调用记录。
6. 守护进程停止时，dsh 会话不冻结，hook 在 4 秒上限内返回，MCP 返回明确错误，shell 防冒充拒绝仍然生效。
7. 守护进程与适配包版本不匹配时，治理面显示不匹配，不崩溃，不静默降级。
8. dsh 优先入口：首次启动后台拉取完整运行时的过程中，dsh 正常启动；拉取失败时 dsh 正常，状态可见。
9. 双入口对比：两种入口安装后，`receipt.json` 与目录结构逐项一致（除入口字段外）。
10. `dsh plugin list` 可见适配包；`dsh plugin remove` 后海数据逐文件哈希一致。
11. 升级后海数据逐文件一致，dsh 配置中非 Quetzalcoatl 的部分逐字节不变，`bin\qz.exe` 路径不变。
12. 注入握手失败的新版本后，`current` 保持旧版可用。
13. 卸载删除程序、计划任务、快捷方式、协议关联与 dsh 链接，保留数据目录，哈希比对通过。
14. 适配包 `npm pack --dry-run` 文件清单符合白名单，无 install、postinstall、prepare 脚本，pnpm 10 下无需 `allowBuilds` 即可安装。
15. `--omit=optional` 安装时，适配层明确报告载荷缺失，不假装完整。
16. 所有发布动作（npm publish、tag、Release、插件索引提交）前，维护者显式授权一次。

## 8. 风险

| 风险 | 证据状态 | 缓解 |
|---|---|---|
| 无签名导致小白安装被拦 | Microsoft 当前说明，需真机确认 | 所有者确认（第 6 节问题 1） |
| dsh 不解析平台子包，或限制原生程序 | 待真机验证 | 退回安装器优先，dsh 入口只做引导 |
| dsh 首启后台拉取与 dsh 启动竞争 | 设计假设，待验证 | 拉取完全后台化，启动不等待 |
| Windows 核心无 CI 门禁 | 仓库事实（`.github/workflows/ci.yml`） | 实施第一步就补 Windows Rust 构建 |
| Windows 沙箱可用性 | 代码存在（`crates/quetzalcoatl-sandbox/src/windows.rs`），无真机记录 | 真机通过前不宣称沙箱可用 |
| 运行中文件锁导致半装状态 | Velopack 与 Squirrel 文档 | 协议化停机，版本目录原子切换 |
| 双更新源导致版本漂移 | 设计约束 | 只由安装核心更新，适配包只读版本 |
| 卸载误删海 | 报告结论 | 程序与数据目录分离，purge 二次确认 |
| Host 插件在 workspace 沙箱外运行 | dsh 官方 SAFETY 与 plugin-manager 文档 | 签名清单、精确版本、人工审阅 |
| 社区索引把未验证的包当成官方 | 官方文档明确不背书 | 社区索引只做收录，不作为信任根 |

## 9. 实施顺序（批准后进入 writing-plans）

1. **Windows 核心链**：Windows Rust 构建与测试进 CI；安装核心 crate（验签、布局、回执、计划任务登记）；Windows 真机安装、升级、卸载。
2. **dsh 真机验证（与 1 并行）**：在一台 Windows 机器上，用 dsh 桌面版跑通现有薄插件，取得真实 hook 与 MCP 调用记录，并记录 home patch 与 desktop profile 的实际行为。
3. **dsh 适配包**：`dsh.bundle` 包，平台子包，引导路径与后台拉取，`add`、`list`、`remove` 语义。
4. **发布**：四个渠道各自的发布动作，逐项显式授权。

## 10. 本草案中我做出的小决定（可修改）

- 程序目录用 `Quetzalcoatl.App`，数据目录用 `Quetzalcoatl`。
- 守护进程用登录触发的计划任务，不做 Windows 服务。
- dsh 适配包优先挂在 profile 上，而不是写 home patch；home patch 只在 profile 方案被真机否决时使用。
- 托盘入口暂不做。
