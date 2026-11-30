# dsh 能携带全量载荷，却接管不了守护进程

当前 Quetzalcoatl **没有**以独立插件形式进入 dsh 生态。`packages/harness-enhancers/dsh-plugin` 只有四个模板文件，没有 `package.json` 或发布清单，`qz connect` 把入口和补丁写进本机目录与 `$DSH_HOME/cordis.patch.yml`，发布物里也没有单独的 dsh 包（[仓库 dsh 插件 README](../../../packages/harness-enhancers/dsh-plugin/README.md)）。dsh 官方标准在技术上能承载完整载荷：`dsh.bundle` 声明的 npm 包可以携带文件，可以用平台子包分发原生程序，并经 `dsh plugin add` 安装（[官方 publish.md](https://github.com/deepseek-ai/deepseek-harness/blob/841f76d3c51966375ebed9b25512ebce4ac02079/docs/user/develop/basic/publish.md)）。但插件只活在 dsh 进程的生命周期里，登录自启、崩溃重启、Windows 卸载后的数据保留都超出它的职责，必须交给操作系统级安装器。因此推荐方案是：Windows 用签名的 per-user 安装器拥有全部二进制、守护进程与自启；dsh bundle 只做宿主适配与连接，与安装器同版发布。纯 dsh 安装只适合 Linux 高级用户作补充，并且要先在真机上确认 dsh 的包管理器能解析平台子包。本报告的结论只到源码、官方文档与二手资料为止，dsh 桌面版和 Windows 的运行行为都还没有真机记录。

## 当前接入是可工作的源码实现，但事实源是本机生成文件

**事实**：入口 `quetzalcoatl/index.ts` 导出 `name`、`inject` 与 `apply(ctx)`，通过绝对路径的 `qz hook` 把会话开始、提交、工具前、回合结束四类事件转给 daemon，超时 4 秒，失败返回空值并放行（[仓库 index.ts](../../../packages/harness-enhancers/dsh-plugin/quetzalcoatl/index.ts)）。MCP 由 `@deepseek-ai/dsh-mcp-client` 注册，命令同样是绝对路径的 `qz`（[cordis.patch.yml](../../../packages/harness-enhancers/dsh-plugin/cordis.patch.yml)）。自动测试使用假 dsh 与替身 Cordis 上下文，真实模型端到端尚未在账号上验收（[e2e 测试](../../../crates/quetzalcoatl-daemon/tests/e2e_host_attach.rs)，[CHANGELOG](../../../CHANGELOG.md)）。

**推断**：任何发布形式都要先解决"qz 路径从哪里来"。bundle 的静态文件无法写死机器相关的绝对路径，只能在安装或激活时生成小型 stub 配置，或由适配器运行时读取安装器写下的位置。这一机制在 dsh 上未验证。

## dsh 的标准形式能承载什么，不能承载什么

**事实**：官方区分两种 manifest。bundle 用 `dsh.bundle.patch` 指向 `cordis.patch.yml`，最小包由 `package.json`、`cordis.patch.yml`、`index.js` 组成；没有 `dsh.bundle` 的 npm 包不会激活任何配置层（[官方 publish.md](https://github.com/deepseek-ai/deepseek-harness/blob/841f76d3c51966375ebed9b25512ebce4ac02079/docs/user/develop/basic/publish.md)）。加载层序为 profile bundle、profile patch、`$DSH_HOME/cordis.patch.yml`、命令行 `--patch`，home patch 跨所有 profile 生效（同文）。这说明当前写 home patch 的做法在官方标准内是合法的。

**事实**：桌面版使用保留的 `desktop` profile，由 Electron 管理，安装与签名独立于普通插件（[官方 desktop README](https://github.com/deepseek-ai/deepseek-harness/blob/841f76d3c51966375ebed9b25512ebce4ac02079/apps/desktop/README.md)）。这意味着装到 `web` 或 `headless` profile 的 bundle 不会出现在桌面版里。二手教程还称管理桌面版插件前要完全退出应用（七牛云教程，二手资料，原始链接未在研究笔记中留存，需官方复核）。home patch 是否被桌面版读取，官方原文没有确认，**待真机验证**。

**事实**：标准提供进程内的 hooks、工具、MCP 注册与 system prompt 上下文，但公开 manifest 没有权限清单、没有签名准入，也没有 OS 服务语义。Plugin Manager 文档写明 Host 代码"executes in-process outside the workspace sandbox"（[plugin-manager README](https://github.com/deepseek-ai/deepseek-harness/blob/841f76d3c51966375ebed9b25512ebce4ac02079/packages/boot/plugin-manager/README.md)）。pnpm 10 之后，git 来源的构建脚本需要在 profile 的 `allowBuilds` 中显式允许，官方把它视为安装时代码执行授权（[官方 publish.md](https://github.com/deepseek-ai/deepseek-harness/blob/841f76d3c51966375ebed9b25512ebce4ac02079/docs/user/develop/basic/publish.md)）。所以包不应有 postinstall，也不应依赖 prepare。

**事实**：官方不提供默认插件索引，Plugin Manager 的默认 fallback registry 是 `registry.npmmirror.com`（[plugin-manager README](https://github.com/deepseek-ai/deepseek-harness/blob/841f76d3c51966375ebed9b25512ebce4ac02079/packages/boot/plugin-manager/README.md)）。对中国大陆用户，镜像路径是官方承认的。

## 三种架构及推荐方案

| 方案 | 形态 | 完整性 | 守护进程与自启 | 更新所有权 | 主要代价 |
|---|---|---|---|---|---|
| A：dsh 入口的首启获取 | bundle 只含适配器，激活时从签名 release 下载运行时到版本目录 | 依赖网络，断网失败 | 仍无自启，需另行注册 | 插件与运行时可能分离 | 首启失败，代理与镜像敏感 |
| B：全量 npm bundle | 主包加各平台 optionalDependencies，内含原生载荷 | 单入口最完整 | dsh 退出即停止，无自启，卸载不保证清理 | dsh 与 daemon 双源风险 | 平台矩阵、pnpm 行为未验证、体积 |
| C：OS 安装器为主，dsh bundle 为适配（推荐） | Windows Setup.exe 与 Linux install.sh 拥有全部二进制；bundle 无载荷或仅 manifest | 完整，由安装器保证 | 计划任务或 systemd user unit，由安装器登记 | 只有安装器更新，bundle 版本与之同版 | 需要两个产物同版发布，Windows 核心仍需建设 |

**推断**：B 最符合"dsh 一次安装"的直觉，但它把长期守护进程交给了一个随 dsh 进程起停的插件。配对、同步与 Outbox 对账都要求 daemon 在 dsh 退出后继续存活，B 做不到。A 把风险转移到网络上，适合作为 C 的备用获取方式，而不是主路径。

**推断**：推荐 C。Windows 小白的路径是：从官网下载并双击 Setup.exe，全程标准用户、无 UAC；安装后治理面检测 dsh，检测依据是真实的 `@deepseek-ai/dsh` 安装与版本，而不是 exe 名称。若未检测到，只展示官方下载页，不代为下载。若已检测到，用户点"连接"，界面提示关闭 dsh 后写入适配，重新打开 dsh 后以真实 hook 记录显示连接状态。这种做法同时覆盖"引导 dsh 安装"与"纯 GUI 安装器"两种诉求。Linux 上 install.sh 保持现状，dsh bundle 作为可选项；关键约束是 install.sh 的 connect 与 bundle 不能同时写同一段 patch，否则出现双事实源。

## Windows 完整安装器路线

**推断**：主路线为 Velopack per-user `Setup.exe`，默认装到 `%LOCALAPPDATA%`，不需管理员，并提供稳定的执行 stub，真实二进制位于会被整体替换的 `current` 目录（[Velopack Windows 文档](https://docs.velopack.io/packaging/operating-systems/windows)）。关键细节是 packId 必须与数据目录不同：Velopack 卸载会删除整个 `%LOCALAPPDATA%\{packId}`，若 packId 叫 `Quetzalcoatl`，海也会被删掉。建议程序用 `Quetzalcoatl.App`，数据保持 `%LOCALAPPDATA%\Quetzalcoatl`（[Velopack 卸载文档](https://docs.velopack.io/integrating/uninstalling)）。

守护进程用登录触发、InteractiveToken 的计划任务启动，而不是 Windows Service。Service 运行在 Session 0，不能直接与用户会话交互（[Interactive Services](https://learn.microsoft.com/en-us/windows/win32/services/interactive-services)）；LocalSystem 的 HKCU 与当前用户不对应（[LocalSystem](https://learn.microsoft.com/en-us/windows/win32/services/localsystem-account)）；交互令牌任务不需要保存密码（[TASK_LOGON_TYPE](https://learn.microsoft.com/en-us/windows/win32/api/taskschd/ne-taskschd-task_logon_type)）。MSIX 不作主路线，因为带服务的包要求 2004 及以上，且安装需要管理员（[MSIX services](https://learn.microsoft.com/en-us/windows/msix/packaging-tool/convert-an-installer-with-services)）。WinGet 只是同一签名安装器的发布入口（[WinGet install](https://learn.microsoft.com/en-us/windows/package-manager/winget/install)）。

**事实**：仓库的 Windows 证据很薄。`crates/quetzalcoatl-sandbox/src/windows.rs` 有 AppContainer 与 Restricted Token 的分级沙箱代码，但 CI 只构建 C# 外壳，允许 Appx 警告通过，没有 Windows Rust 构建、测试或发布任务（[ci.yml](../../../.github/workflows/ci.yml)）。`dsh_home_dir` 只读 `DSH_HOME` 或 `HOME/.dsh`，没有 Windows 分支（[host_connect_dsh.rs](../../../crates/quetzalcoatl-daemon/src/host_connect_dsh.rs)）。因此，"Windows 沙箱可用"与"dsh 在 Windows 上可接入"在现有证据下都是未验证的。

**事实**：签名要覆盖所有 PE、安装器、更新器，并加 RFC 3161 时间戳。Microsoft 2026 年的说明称 EV 自 2024 年起不再提供即时 SmartScreen 绕过（[distribution status](https://learn.microsoft.com/en-us/windows/apps/package-and-deploy/distribution-feature-status)），Velopack 签名文档中的旧表述与之冲突，应以 Microsoft 为准。任何 OV 或 EV 都不能保证首次安装零提示。

**推断**：更新必须协议化。顺序是停止新任务、SQLite checkpoint、停止派生的 hook 与 MCP 进程、显式 apply、新版本健康握手，失败时保持旧版可用。Velopack 更新会尝试结束 `current` 内的进程，仍失败时可能中止（[Velopack 更新行为](https://docs.velopack.io/packaging/operating-systems/windows)），因此不能让它硬杀 daemon。运行中文件与延迟加载 DLL 的历史问题见 [Squirrel.Windows #895](https://github.com/Squirrel/Squirrel.Windows/issues/895)。坏版本应先撤回 feed，再发更高版本修复，不靠覆盖程序文件假装数据回滚。

## 风险

| 风险 | 影响 | 证据状态 | 缓解 |
|---|---|---|---|
| dsh 不解析 optional 平台子包，或禁止原生程序 | 完整载荷无法经 dsh 安装 | 待真机验证 | 退回方案 C，或 A 加离线归档 |
| daemon 生命周期错配 | dsh 退出后配对、同步中断 | 官方无 OS 服务语义 | 计划任务或 unit 由安装器登记 |
| Windows 核心无 CI 门禁 | 无法保证 Windows 构建与行为 | 仓库事实 | 先建立 Windows Rust 构建与真机测试 |
| 插件与 daemon 双更新源 | 版本漂移，握手失败 | 设计推断 | 单一 release train，只由安装器更新 |
| 运行中文件锁 | 更新中断或半装状态 | Velopack 与 Squirrel 文档 | 协议化停机，版本目录原子切换 |
| SmartScreen 与安全软件 | 首次安装被拦截或告警 | Microsoft 当前说明 | 稳定签名身份，文案诚实，不承诺零提示 |
| Host 插件运行在沙箱外 | 供应链攻击面 | 官方 SAFETY 与 plugin-manager | 签名、精确版本、人工审阅 |
| 路径与 PATH 问题 | 找不到 qz，连接静默失败 | 二手社区资料，待验证 | 稳定绝对路径，修补 `dsh_home_dir` |
| 卸载误删用户海 | 数据丢失 | Velopack 卸载语义 | packId 与数据目录分离，purge 二次确认 |
| 桌面版 profile 与 home patch 行为 | 桌面版接入失败 | 未验证 | 真机测试，记录确切配置路径 |
| 包体积与下载失败 | 安装超时或中断 | 未测量 | 平台拆包，离线归档同源 |

## 验收标准

以下是未来实施的验收清单，全部需要真机证据。

1. 干净 Windows 10 1809 与 Windows 11 上，标准用户双击 `Setup.exe` 完成安装，无 UAC，无终端窗口。
2. 安装后 `qz.exe`、`quetzalcoatld.exe`、`quetzalcoatl-sandbox-exec.exe` 位于稳定路径，Authenticode 校验通过且带时间戳。
3. 登录后计划任务启动 daemon，注销重登不产生双开，应用内互斥生效。
4. 所有状态写入 `%LOCALAPPDATA%\Quetzalcoatl`，非 ASCII 用户名路径通过。
5. 真实 dsh（Windows 桌面版与 CLI）的会话开始、提交、工具前、回合结束各有至少一次真实调用记录。
6. daemon 停止时，dsh 会话不冻结，hook 在 4 秒上限内返回，MCP 返回明确错误，PreToolUse 的 shell 防冒充仍然拒绝。
7. daemon 与插件版本不匹配时，治理面显示 mismatch，不崩溃，不静默降级。
8. 桌面版 profile 中 bundle 行或 home patch 生效，桌面升级后连接状态保留。
9. 升级后海数据逐文件一致，dsh 配置中非 Quetzalcoatl 段逐字节不变，stable 入口路径不变。
10. 注入握手失败的新版本后，`current` 保持旧版可用。
11. 卸载删除程序、计划任务、快捷方式、协议关联与标记段，保留 `%LOCALAPPDATA%\Quetzalcoatl` 全部内容，哈希比对通过。
12. npm 包 `npm pack --dry-run` 文件清单符合白名单，无 install script，pnpm 10 下无需 `allowBuilds` 即可安装。
13. `--omit=optional` 安装时，插件明确报告载荷缺失，不假装完整。

## 需要拍板的决策

1. 是否接受"完整载荷由 OS 安装器拥有，dsh bundle 只做适配"的分工。
2. Windows 首发范围是否只含 x64，arm64 是否延后，以及是否接受 1809 为基线。
3. 代码签名身份由谁申请，采用 Azure Artifact Signing 还是 OV 证书，发布者名称如何定。
4. 是否发布 npm 包及其 scope，是否接受镜像 registry 作为正式渠道。这属于对外发布，需要维护者当下显式授权。
5. 安装器能否在用户同意后调用 `dsh plugin` 修改 desktop profile，还是只写 home patch。
6. 程序与数据的 packId 命名是否定为 `Quetzalcoatl.App` 与 `Quetzalcoatl`。
7. 守护进程默认采用登录自启的计划任务是否可接受，是否需要托盘入口。
8. dsh 未安装时，是否只给官方下载链接，还是由安装器代下并验签。
9. 是否接受"只由安装器更新、插件不自更新"的单一所有权。
10. 卸载默认保留海，"删除海"的产品文案与二次确认流程如何设计。
11. Linux 是否在 install.sh 之外另外开放 dsh-only 路径。
12. 是否先投入 Windows Rust 构建与真机门禁，它是所有 Windows 方案的前置工作。

## 结论：先验证宿主，再搬运载荷

这个问题的难点不在"能不能打包"，而在"谁拥有生命周期"。dsh 生态提供的是宿主内的适配层，不是系统服务，也不是安装器。现有 Linux 安装脚本已经把分工做对了：安装器装 daemon、写 unit，最后才调用 `qz connect`，接入失败不影响安装。Windows 应复制这一分工，而不是把它塞进 npm 包。

按照证据强度，下一步的顺序应该是：先在真实 dsh 上跑通现有薄插件，取得一次真实 hook 与 MCP 调用记录；再建立 Windows Rust 构建与测试门禁；只有这两步有结果之后，才值得做 Windows 安装器。如果 dsh 的包管理器能可靠解析平台子包，方案 B 可以降为 Linux 的补充入口，但它永远不能替代安装器对守护进程的所有权。
