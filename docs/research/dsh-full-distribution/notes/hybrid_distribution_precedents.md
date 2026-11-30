# “瘦宿主插件 + 完整本机运行时/守护进程”的分发先例（截至 2026-12-01）

## 社区最常见的健壮模式是什么，为什么通常不把完整系统服务塞进宿主插件目录？

### Takeaway

最常见且最稳健的是**宿主内只放适配器，原生程序作为受版本控制的独立进程运行**；至于是把该进程随插件一起交付、首启下载，还是交给独立安装器，取决于是否要求离线、宿主包管理能力和运行时生命周期。长期驻留服务通常放在应用自己的版本化运行目录并由 OS 服务管理器托管，而不是把宿主扩展目录当作服务安装根目录。

### Cited Findings

- **模式 A：插件包内置完整 payload。** VS Code 从 1.61 起按平台选择扩展包；`vsce package/publish --target` 可发布 `win32-x64`、`win32-arm64`、`linux-x64`、`darwin-arm64` 等独立 VSIX，官方明确指出其用途是精确控制原生库/依赖。没有平台包的通用 VSIX 可作 fallback。微软样例 `microsoft/vscode-platform-specific-sample` 通过 `vscode-ripgrep` 携带平台相关 `ripgrep`，并用 CI 发布所有 target。—— [VS Code Publishing Extensions](https://code.visualstudio.com/api/working-with-extensions/publishing-extension#platform-specific-extensions); [microsoft/vscode-platform-specific-sample](https://github.com/microsoft/vscode-platform-specific-sample/)
- **该模式已经可用于完整语言服务器，不只是 node addon。** rust-analyzer 当前发布各平台 VSIX，VS Code 文档说明 server binary 位于扩展安装目录；扩展自动更新，必要时请求用户许可下载匹配 server。它还提供 `rust-analyzer-no-server.vsix` 加 `rust-analyzer.server.path` 的外部/自编译逃生口。—— [rust-analyzer VS Code manual](https://rust-analyzer.github.io/book/vs_code.html); [release assets](https://github.com/rust-lang/rust-analyzer/releases)
- **模式 B：瘦插件首启下载 runtime。** clangd 的 VS Code 扩展找不到 PATH 中的 clangd 时提示下载，支持 x86-64 Linux、Windows、macOS；用户也可自行用系统包管理器安装并通过 `clangd.path` 指向它。其 `src/install.ts` 把下载器接到 VS Code 的 globalStorage、进度/取消 UI、安装与更新命令，并在路径改变后重启 server。—— [clangd/vscode-clangd README](https://github.com/clangd/vscode-clangd); [`src/install.ts`](https://github.com/clangd/vscode-clangd/blob/master/src/install.ts)
- **首启下载在断网时确实会失败。** clangd 的实际错误示例是无法 DNS 解析 `api.github.com` 后提示手工安装，说明“宿主插件安装成功”不等于“完整系统可运行”。—— [clangd download failure report](https://stackoverflow.com/questions/70305927/failed-to-install-clangd-language-server-in-vs-code)
- **模式 C：独立桌面应用，宿主插件仅作前端。** 1Password 浏览器扩展检测桌面应用并建立安全连接，以共享 vault 与锁定状态；桌面端验证扩展 ID、native messaging host 文件，macOS/Windows 验证浏览器代码签名，Linux 验证浏览器身份/安装来源。—— [1Password browser security](https://support.1password.com/1password-browser-security/); [connection security](https://support.1password.com/1password-browser-connection-security)
- Native Messaging 不是无条件安全边界。1Password 对 2024 年披露的说明承认，本机恶意软件可借浏览器进程冒充绕过 NMH 检查，浏览器没有提供更安全的替代技术；因此它适合已受信任的本机应用集成，不应被误当成抗本机恶意软件的沙箱。—— [1Password DEF CON 2024 disclosure](https://support.1password.com/kb/202408b)
- **CLI 生态普遍让插件成为独立二进制，而不是宿主进程内脚本。** kubectl 只要求 `kubectl-foo` 可执行文件在 PATH；Krew 提供跨平台下载、安装、升级、卸载。Krew manifest 对每个 OS/arch 选择独立 `.zip`/`.tar.gz` URL，并强制记录 SHA-256。—— [Kubernetes kubectl plugins](https://kubernetes.io/docs/tasks/extend-kubectl/kubectl-plugins); [Krew plugin manifests](https://krew.sigs.k8s.io/docs/developer-guide/plugin-manifest)
- Krew 用 `~/.krew/store/<plugin>/<version>` 保存版本、receipt 记录安装元数据、稳定 bin 链接暴露当前版本；其文档明确标记架构页的部分细节为历史描述，当前行为应以 lifecycle/source 为准，因此可迁移的是“版本化 store + 稳定入口”，不是逐字照搬目录实现。—— [Krew architecture](https://github.com/kubernetes-sigs/krew/blob/master/docs/KREW_ARCHITECTURE.md)
- Docker CLI 插件同样是在用户或系统 `cli-plugins` 目录中的 `docker-*` 独立程序，而非 Docker daemon 内部模块；插件必须实现 `docker-cli-plugin-metadata`，元数据含 schema version、vendor、version。—— [Docker CLI discovery source](https://github.com/docker/cli/blob/master/cli-plugins/manager/manager.go); [metadata package](https://pkg.go.dev/github.com/docker/cli/cli-plugins/metadata)
- Docker engine 插件通过 `/run/docker/plugins` 下 Unix socket 或 spec/JSON 中地址被发现，socket 优先；运行中的插件可以位于容器内外，官方目前推荐容器外。—— [Docker plugin API/discovery/lifecycle](https://github.com/docker/cli/blob/master/docs/extend/plugin_api.md)
- Claude Code 插件可以携带 hook、skill、MCP server 等，并通过 `${CLAUDE_PLUGIN_ROOT}` 启动包内程序；MCP server 随会话自动连接/断开。它证明“插件包内原生 helper”可行，但其默认生命周期是**宿主会话子进程**，不是跨会话系统服务。—— [Claude Code plugin components](https://code.claude.com/docs/en/plugins/components); [plugin-provided MCP servers](https://code.claude.com/docs/en/mcp#plugin-provided-mcp-servers)
- OpenCode V2 的发布插件是 npm 包，可同时导出 server、TUI、GUI、typed RPC contract；这证明 JS 适配层与多入口组件可在一个包内交付，但官方文档并未因此承诺通用系统服务安装能力。—— [OpenCode V2 plugin build docs](https://opencode.ai/docs/build/plugins)
- Obsidian 官方明确把社区插件视为可执行第三方代码，并要求关闭 Restricted Mode；这类宿主插件机制本身不是权限隔离或服务管理框架。—— [Obsidian community plugins](https://help.obsidian.md/community-plugins)
- Krew 默认索引并不安全审计插件，官方警告第三方插件是以用户身份运行的任意程序。SHA-256 能确认下载内容匹配 manifest，但不能替代发布者信任、代码签名或索引治理。—— [Kubernetes kubectl plugin security warning](https://kubernetes.io/docs/tasks/extend-kubectl/kubectl-plugins)

### Inferences

- 对 Quetzalcoatl，**“运行时不放宿主目录”与“payload 随插件包交付”并不矛盾**：插件/npm 依赖负责把签名二进制带到本机；首次初始化再复制/安装到 `QUETZALCOATL_HOME/versions/<version>-<digest>`，稳定入口指向当前版本。这样保留离线能力，又避免宿主升级、删除、重载插件时同时改变 daemon 文件。
- 三种模式的取舍可归纳为：
  1. **随包 payload**：离线最强、版本最确定、首启最快；代价是平台矩阵和包体积。VS Code/rust-analyzer/esbuild 是直接先例。
  2. **首启下载**：适配器最小、平台资产按需获取；代价是断网、代理、自定义 registry、GitHub 可达性和下载供应链。clangd 与 esbuild 的手动下载 fallback 暴露了这些限制。
  3. **外部 GUI/OS installer**：最适合需要提权、系统服务、复杂卸载/修复和企业部署的长期组件；代价是第二安装流程，若另有自动更新通道就容易与插件版本漂移。1Password 是独立应用协作先例，不是插件自更新模板。
- 不把完整服务直接留在插件目录的核心理由是**生命周期错配**：Claude Code 的 plugin MCP 是会话级连接，VS Code/rust-analyzer 是扩展管理的 server，而 Quetzalcoatl 要跨宿主、跨会话单实例持有 SQLite/iroh。稳定服务应有自己的状态目录、版本目录、日志、锁、服务注册与卸载命令。
- 对全功能要求，首启联网下载不应成为唯一通道；至少应保留随包或本地签名 bundle 路径。clangd 的断网失败和 rust-analyzer 的外部 server path 都支持这个结论。

### Gaps

- 未找到可据此断言 DeepSeek Harness（dsh）官方支持 VSIX target、npm optionalDependencies、安装/卸载 hook 或 daemon 管理的资料；下文所有 VS Code、OpenCode、Claude Code、npm 做法均是**可迁移类比**，不是 dsh 官方能力声明。
- VS Code Marketplace 对超大 VSIX 的当前硬性大小限制未核实；不能仅凭 rust-analyzer 的成功发布推导任意大小 daemon bundle 都可上架。

## 插件与 daemon 的 IPC、版本握手、失败放行、安装/升级锁、杀进程更新有哪些成熟实践？

### Takeaway

成熟实践是本机 socket/命名管道或标准 JSON-RPC，加上显式协议版本与能力协商；server 崩溃采用有界重启而非无限循环。更新采用版本化目录、staging、校验、原子切换与独立 updater/服务管理器，Windows 上不要指望覆盖正在运行的 EXE。

### Cited Findings

- HashiCorp `go-plugin` 的握手是 stdout 一行：核心协议版本、应用协议版本、network、address、RPC 协议；支持 Unix socket/TCP、net/rpc/gRPC。`VersionedPlugins` 允许双方选择兼容版本，`NegotiatedVersion()` 暴露结果。—— [`docs/internals.md`](https://github.com/hashicorp/go-plugin/blob/main/docs/internals.md); [`client.go`](https://github.com/hashicorp/go-plugin/blob/main/client.go)
- `go-plugin` 的 magic cookie **只用于友好识别“插件被误直接运行”，源码明确说不是安全措施**；其可选 `SecureConfig` 才用于二进制校验，TLS provider 是另一类传输保护。—— [`server.go`](https://github.com/hashicorp/go-plugin/blob/main/server.go); [go-package docs](https://pkg.go.dev/github.com/hashicorp/go-plugin)
- `go-plugin` 已在 Terraform、Nomad、Vault 等产品使用，并支持 reattach，使 host 升级时正确 daemonize 的 plugin 可以继续运行。—— [go-plugin README](https://github.com/hashicorp/go-plugin); [go-package docs](https://pkg.go.dev/github.com/hashicorp/go-plugin)
- VS Code 的 `vscode-languageclient` 支持 stdio、child process、stream/message transport，并暴露 `restart()`。默认 error handler 允许有限次数重启；默认 `maxRestartCount` 为 4，若服务器在 3 分钟内达到崩溃阈值就停止重启并报告，而不是形成无限 crash loop。—— [`client/src/common/client.ts`](https://github.com/microsoft/vscode-languageserver-node/blob/main/client/src/common/client.ts); [`client/src/node/main.ts`](https://github.com/microsoft/vscode-languageserver-node/blob/main/client/src/node/main.ts)
- clangd 把下载进度、取消、安装/更新、复用已装版本、更新确认和重启串起来，且将 runtime 放 globalStorage，而不是要求用户把下载二进制写进扩展源码目录。—— [`clangd src/install.ts`](https://github.com/clangd/vscode-clangd/blob/master/src/install.ts)
- Krew 的 manifest 固定每个平台 archive 的 SHA-256，版本 store 与 staging 目录把“下载中”与“已安装”分开；其安装文档支持 `--manifest` 加本地 `--archive` 测试，证明同一安装逻辑可消费本地离线归档。—— [Krew manifest](https://krew.sigs.k8s.io/docs/developer-guide/plugin-manifest); [Krew local installation testing](https://krew.sigs.k8s.io/docs/developer-guide/testing-locally/); [Krew architecture](https://github.com/kubernetes-sigs/krew/blob/master/docs/KREW_ARCHITECTURE.md)
- Windows/Squirrel 的真实更新事故显示，正在运行的程序/延迟加载 DLL 与更新清理会产生问题；维护者说明只保留下一启动时的当前和前一版本，但连续多次更新且不重启可能删除正在运行的版本。—— [Squirrel.Windows #895](https://github.com/Squirrel/Squirrel.Windows/issues/895); [Squirrel.Windows #1441](https://github.com/Squirrel/Squirrel.Windows/issues/1441)
- Electron 的 Windows updater 在应用退出后应用已下载更新；`quitAndInstall()` 关闭窗口并退出，或等下次启动应用更新。首启 Squirrel 文件锁还会导致最初几秒更新检查失败，是“安装器与进程启动存在竞争”的官方实例。—— [Electron autoUpdater](https://www.electronjs.org/docs/latest/api/auto-updater/)
- electron-updater 在 Windows 默认以 Authenticode publisher name 验证下载的 installer；验证不能运行、超时或 signer 不匹配会拒绝更新。macOS 自动更新要求应用签名。—— [electron-builder auto update](https://www.electron.build/docs/features/auto-update/); [Windows code signing](https://www.electron.build/docs/features/code-signing/code-signing-win/)
- 1Password 的生产实践是连接前验证对端应用/扩展身份，但其 2024 披露也说明代码签名检查无法抵御已控制浏览器进程的本机恶意软件。—— [1Password connection security](https://support.1password.com/1password-browser-connection-security); [NMH disclosure](https://support.1password.com/kb/202408b)

### Inferences

- Quetzalcoatl 可在每次 IPC connect 时交换：`plugin_version`、`daemon_version`、`build_digest`、`protocol_major/minor`、`min_peer_protocol`、capabilities、instance ID、boot ID、PID、state schema version。协议 major 不兼容要拒绝 privileged 操作；minor/capability 差异可降级**治理能力 UI**，但不能偷偷减少用户要求的完整 runtime。
- **安全握手与兼容握手分开**：像 go-plugin 一样，cookie 只解决误启动；本机认证还需 socket 文件权限/peer credentials、每实例随机 capability token，且绝不能把 loopback TCP“本机”本身视为认证。1Password 的披露说明即使验证对端二进制也有本机威胁边界。
- 用户宿主会话路径应 fail-open：短超时连接、有限重连、daemon 不可用则所有 hook 放行并记录本地诊断；不要在每次工具调用里无限启动安装器。后台可带指数退避与 jitter，达到崩溃阈值后停止，借鉴 `vscode-languageclient` 的时间窗策略。
- 安装事务建议：单实例互斥锁（跨进程，持锁者崩溃可恢复）→ 唯一 staging 目录 → 完整解压并校验 hash/signature → 运行 `quetzalcoatld --version`/handshake 自检 → 同文件系统原子 rename → 原子切换 current → 重启/重新握手。失败保留旧 current 和日志；清理旧版本应等引用计数/进程退出，并保留至少一个已知可用版本。
- 插件与 daemon 同时运行时，不要由 daemon 自己覆盖自己。Windows 使用独立 update helper 或 OS service control：请求优雅停止，等待超时，再终止已确认身份的进程；启动新二进制并做健康握手后才提交 current。Unix 同样采用“新版目录 + 切换入口”，避免改变运行中文件的安装语义。
- “杀进程更新”必须限制到**通过可执行真实路径、instance/boot ID 和服务所有权确认的 Quetzalcoatl 进程**，不能按名称全局 `taskkill quetzalcoatld`。Squirrel 的问题说明仅关闭窗口并不等于所有进程退出。
- 卸载分两层：宿主删插件只代表断开适配器；显式 `qz uninstall` 才停止并注销 daemon、删除 runtime registration。用户脊柱、密钥与配置默认保留，另设明确的 purge。这样不会因宿主静默更新/删除插件而丢数据或误杀另一宿主仍在使用的 daemon。

### Gaps

- 本轮没有核实一个可直接嵌入 Rust/TS 项目、同时跨 Windows/macOS/Linux 并完整解决服务安装、互斥、原子切换和自更新的单一开源框架；这些职责在先例中通常由 Krew/Squirrel/OS installer 等分层完成。
- clangd 的 UI wrapper 本身没有展示完整的跨进程安装锁实现；不能把“使用 globalStorage”误写成“已有通用安全安装事务”。

## 能否让一个标准插件同时携带 Windows 原生完整二进制与 JS 适配层？npm 平台可选依赖、包大小和供应链限制是什么？

### Takeaway

在 **npm/OpenCode 式插件**中可以：主包放 JS/TS 适配器，精确同版本的 `@scope/runtime-win32-x64` 等 optionalDependencies 放完整原生二进制；但这不是 dsh 已确认能力，且必须处理 `--omit=optional`、包管理器 bug、跨平台复制 `node_modules` 和供应链/体积问题。

### Cited Findings

- npm 官方支持 `optionalDependencies`：依赖安装失败不会使整体安装失败，调用方必须处理依赖缺失；`npm install --omit=optional` 会完全跳过它们。—— [npm package.json: optionalDependencies](https://docs.npmjs.com/configuring-npm/package-json#optionaldependencies)
- npm 包可用 `os`、`cpu` 限定平台，Linux 还可用 `libc` 限定 glibc/musl；宿主值分别来自 `process.platform`、`process.arch`。—— [npm package.json: os/cpu/libc](https://docs.npmjs.com/configuring-npm/package-json#os)
- esbuild 是成熟直接先例：主 JS 包把所有 `@esbuild/<os>-<arch>` 原生可执行包列为 optionalDependencies，npm 默认只安装当前平台包；每个平台包与主包同版本。—— [esbuild install documentation](https://esbuild.github.io/getting-started/); [npm esbuild optional dependency list](https://registry.npmjs.org/esbuild)
- esbuild 的 install script 会检查二进制版本，因为包管理器 bug 有时造成错误版本；默认流程会优化 bin 指向真实 executable。—— [esbuild installation flow](https://esbuild.github.io/getting-started/)
- 使用 `--no-optional` 时，esbuild 安装脚本尝试另行从 npm registry 下载；官方明确说这比默认流程脆弱，代理和自定义 registry 配置可能让嵌套下载失败。`--ignore-scripts --no-optional` 同时出现时没有途径得到 binary，包就是坏的。—— [esbuild npm flags](https://esbuild.github.io/getting-started/)
- 不能在一个 OS 安装后把 `node_modules` 原样复制到另一个 OS；esbuild 官方建议在目标平台重新 `npm ci/install`，因为实际安装的是平台相关 executable。—— [esbuild simultaneous platforms](https://esbuild.github.io/getting-started/)
- OpenCode V2 发布的插件就是 npm 包，`package.json` 的 `exports` 可暴露 JS server/TUI/GUI/RPC，`files` 控制打包内容；配置支持精确版本、范围、scoped 包和本地目录。—— [OpenCode plugin publishing/loading](https://opencode.ai/docs/build/plugins); [OpenCode plugin configuration](https://opencode.ai/docs/cli/plugins)
- OpenCode V1 文档显示 npm 插件由 Bun 在启动时自动安装并缓存依赖；V2 文档改变了插件 API 与管理命令，因此若参考实现必须锁定具体 V2 行为，不能混用 V1 的函数导出和 V2 的 `Plugin.define`。—— [OpenCode V1 docs/source](https://github.com/anomalyco/opencode/blob/dev/packages/web/src/content/docs/plugins.mdx); [OpenCode V2 docs](https://opencode.ai/docs/build/plugins)
- VS Code 是另一种成熟分发答案：不把全部 OS 二进制塞一个通用包，而是同一扩展版本发布平台 VSIX；从 Windows 打包还会丢失 POSIX executable bit，官方建议注意构建 OS。—— [VS Code platform extensions and file attributes](https://code.visualstudio.com/api/working-with-extensions/publishing-extension#platform-specific-extensions)
- Krew 的每个平台 archive URL + SHA-256 是可复用的 pin 格式，但默认索引不审计安全；hash pin 与发布者身份验证是不同问题。—— [Krew manifest](https://krew.sigs.k8s.io/docs/developer-guide/plugin-manifest); [Kubernetes security warning](https://kubernetes.io/docs/tasks/extend-kubectl/kubectl-plugins)

### Inferences

- 推荐包图（**条件：dsh 真正运行 npm/Bun 依赖解析，而非只复制单个 JS 文件**）：

  ```text
  @quetzalcoatl/dsh-plugin@A.B.C
    ├─ JS adapter + manifests + bootstrap logic
    └─ optionalDependencies（全部精确 =A.B.C）
       ├─ @quetzalcoatl/runtime-win32-x64@A.B.C   -> quetzalcoatld.exe 等完整 payload
       ├─ @quetzalcoatl/runtime-win32-arm64@A.B.C
       ├─ @quetzalcoatl/runtime-linux-x64@A.B.C
       ├─ @quetzalcoatl/runtime-linux-arm64@A.B.C
       ├─ @quetzalcoatl/runtime-darwin-x64@A.B.C
       └─ @quetzalcoatl/runtime-darwin-arm64@A.B.C
  ```

  用户只安装一个“标准插件”，registry 只下载当前平台 runtime。不要让 runtime 包再独立自动更新；主插件版本是唯一天真版本（single release train）。
- 如果“同时携带”必须解释为**单个 tarball 内同时含 JS 与 Windows EXE**，通用 npm 的 `files`/OpenCode 包结构也能做到；但若再携带所有其他 OS/arch，会无谓放大每次下载。优先主包 + 平台包，而不是 universal fat tarball。
- 运行时启动前仍须验证解析到的包版本与 adapter 完全一致、平台/libc 匹配、文件 digest/签名正确。`optional` 的语义意味着“缺失也继续安装”，因此插件初始化必须显式报本地状态并 fail-open 宿主，而不是假装完整功能已安装。
- 不应依赖 postinstall 联网下载作为正常路径；esbuild 已证明代理/registry/flags 会形成低质量第二通道。理想流程无需 install script：解析平台包 → 验签 → 从包复制到 Quetzalcoatl 版本目录 → 健康检查。无 runtime 时给出手工本地 bundle/OS installer 入口。
- 供应链控制应覆盖所有 runtime 子包：同一 CI release、同一签名策略、锁文件/integrity、受保护 scope 与发布权限、可复现 digest 清单、Windows Authenticode 与 macOS 签名。仅“npm 包里有 hash”不能防发布账户或 registry 同时替换元数据和二进制，Krew 的未审计警告是同类边界。
- 包体积首先是发布矩阵和下载/扫描/安装时延问题，而不是功能阉割理由。可为每个 target 分压缩原生包，并发布离线 `.zip`/`.tar.gz` 同一 digest 资产；不要为减小包而裁剪 daemon 功能。

### Gaps

- 未找到 npm 官方文档中可可靠引用的“单包最大发布大小”统一数值；registry、CDN、私有镜像和宿主市场可能另有不同限制。应通过 `npm pack --dry-run`、真实 registry publish/install 与目标 dsh 市场验收实测，不能虚构上限。
- dsh 是否保留 npm `optionalDependencies`、是否使用 `--omit=optional`/`--ignore-scripts`、是否缓存跨平台 `node_modules`、是否限制包体积/原生可执行文件，均需另做 dsh 官方能力与洁净环境验证。

## 对 Quetzalcoatl 的全功能、无阉割要求，哪种模式最符合且不造成双更新源/版本漂移？

### Takeaway

首选**“单版本发布的完整平台 payload + 瘦适配器，首次运行安装到独立版本目录”**：默认随包离线可用，首启下载和外部 installer 都只作为同一 digest 资产的备用获取方式；daemon 不开第二自动更新源。若 dsh 不支持平台依赖，则退而采用“签名首启下载 + 可手工提供的离线 bundle”，仍由插件 manifest 精确锁版本。

### Cited Findings

- rust-analyzer 的平台 VSIX + 匹配 server 更新证明“插件和 runtime 同一 release train”可行；外部 server path/no-server VSIX 是特殊环境逃生口，而非第二默认更新源。—— [rust-analyzer VS Code manual](https://rust-analyzer.github.io/book/vs_code.html)
- esbuild 所有平台 optionalDependencies 与主包版本一致，并在安装时检查版本，直接对应“一个逻辑版本、多平台原生资产、不漂移”。—— [esbuild registry](https://registry.npmjs.org/esbuild); [esbuild install docs](https://esbuild.github.io/getting-started/)
- clangd 允许手工安装与扩展更新并存，便利但会形成版本协调责任；它通过显示旧/新版本、请求确认、更新 path 后重启来处理，而不是无提示切换。—— [clangd README](https://github.com/clangd/vscode-clangd); [`src/install.ts`](https://github.com/clangd/vscode-clangd/blob/master/src/install.ts)
- electron-updater 支持发布元数据、hash、代码签名、staged rollout；撤回坏的 staged release 仍需发布更高版本，因为已拿到坏版本的用户不会因同版本重发而修复。—— [electron-builder auto update/staged rollout](https://www.electron.build/docs/features/auto-update/)
- Krew 同时支持 index 驱动的升级和本地 archive 测试；二者可共享 manifest 的 version/hash，而不是创建两套不同包格式。—— [Krew quickstart](https://krew.sigs.k8s.io/docs/user-guide/quickstart); [local testing](https://krew.sigs.k8s.io/docs/developer-guide/testing-locally/)

### Inferences

- **推荐默认路径（若 dsh 支持 npm 依赖）**：主插件与所有平台 runtime 同时构建、同时签名、同时发布、精确同版本。安装插件即获得完整 runtime；激活时把 runtime 物化到 `~/.quetzalcoatl/versions/<version>-<digest>` 并启动/连接唯一 `quetzalcoatld`。宿主插件升级 → 安装新 side-by-side runtime → 健康握手 → 原子切换；没有独立 daemon “检查最新版”。
- **若 dsh 只接受轻量插件目录**：插件 manifest 内置 `runtime_version`、各 target URL、SHA-256、签名和 min protocol。首启下载至 staging，验签后安装。下载失败保留宿主功能并提供 `qz runtime install --archive <local>`；同一 CI 资产供离线下载和 GUI installer 使用，避免重新打一份“安装器专版”。
- **外部 GUI installer 只作可选外壳**：它应消费相同版本清单和 artifact，并报告自己安装的 build digest；默认不开启自己的 feed。企业确实要求独立补丁通道时，应反转所有权：由 daemon/OS installer 唯一更新，dsh 插件只按协议兼容范围连接并提示升级，而不是两个通道都自动更新。
- 一个发布单元可包含 adapter、daemon、GUI/CLI、schema migration，全部同版本；IPC 只用于兼容判断，不应被用来合理化长期漂移。遇到“旧 daemon + 新插件”时，非侵入 hook 继续放行，治理面明确显示 mismatch，并触发由唯一 owner 执行的事务更新。
- 离线支持包括首次安装和升级：保留已安装 runtime；提供包含当前平台完整 payload 的本地归档；更新检查失败绝不清空旧 current。只有成功握手的新版本才成为 current。
- 数据目录与二进制目录分离，卸载/回滚不删除脊柱；schema migration 需与二进制版本一同事务设计。保留前一版本并不等于数据库可自动回滚，因此 state schema compatibility 必须进入握手和升级门槛。
- 不建议把“首启下载 + daemon 自更新 + 插件市场更新”三者同时开启；这正是三个真相源。也不建议为了宿主市场体积只发布功能裁剪 daemon，因为平台 optional dependency/独立 archive 已有成熟先例。

### Gaps

- 最终默认模式仍依赖 dsh 的包解析和权限模型实测；若 dsh 不允许 optional native dependency 或执行原生程序，则技术上再合理也不能称为“标准 dsh 插件内完整 payload”。
- 未核实 dsh 是否有稳定卸载回调；设计不能依赖它清理 daemon，应提供独立 `qz doctor/uninstall` 与下次启动 reconciliation。

## 有没有适合直接复用的开源框架而不是自研安装器？

### Takeaway

有大量可复用的**分层组件和协议实现**，但没有本轮证据支持一个框架能原样解决 Quetzalcoatl 的 Rust/TS、三 OS、宿主 fail-open、长期 daemon 和单更新源全部需求。优先复用 npm/Krew 的包模式、JSON-RPC/LSP 客户端的有界生命周期、OS 原生服务/安装与签名更新；不要引入 Electron 或 Go 仅为使用其 updater/plugin 框架。

### Cited Findings

- **`vscode-languageserver-node` / `vscode-languageclient`**：可直接复用于 VS Code/Node 场景，已实现进程启动、传输、shutdown/restart、取消、错误处理和 crash-loop 限制；其通用 LSP 语义不应硬套成所有 Quetzalcoatl 管理 API。—— [repository/modules](https://github.com/microsoft/vscode-languageserver-node); [client implementation](https://github.com/microsoft/vscode-languageserver-node/blob/main/client/src/common/client.ts)
- **`hashicorp/go-plugin`**：成熟的进程 RPC、版本协商、checksum/secure config、TLS、reattach 和生命周期参考；但它是 Go 库，Quetzalcoatl 的 Rust daemon + TS 插件不能无成本直接嵌入，只适合 Go 组件或作为协议设计参考。—— [go-plugin README](https://github.com/hashicorp/go-plugin); [package docs](https://pkg.go.dev/github.com/hashicorp/go-plugin)
- **Krew**：开源实现了跨平台 manifest、hash 校验、版本 store、升级、卸载和本地 archive 安装，但只直接适用于 kubectl 插件；对 Quetzalcoatl 可复用其 manifest/事务思路，不能把 Krew 本身当通用安装器。—— [Krew distribution](https://krew.sigs.k8s.io/docs/developer-guide/distributing-with-krew/); [Krew architecture](https://github.com/kubernetes-sigs/krew/blob/master/docs/KREW_ARCHITECTURE.md)
- **`@vscode/vsce` + 微软 platform sample**：若目标是 VS Code/VSCodium，可直接复用平台 VSIX CI 模板；它不是 npm/dsh 通用发行器。—— [VS Code publishing docs](https://code.visualstudio.com/api/working-with-extensions/publishing-extension#platform-specific-extensions); [platform sample](https://github.com/microsoft/vscode-platform-specific-sample/)
- **esbuild 包布局与检查逻辑**：可直接借鉴 JS 主包、平台 optionalDependencies、binary resolve/version check；其手工 npm 下载 fallback 官方已承认较脆弱，不应原样作为 Quetzalcoatl 主安装器。—— [esbuild install docs](https://esbuild.github.io/getting-started/); [binary resolution source](https://github.com/evanw/esbuild/blob/main/lib/npm/node-platform.ts)
- **electron-updater/electron-builder**：已有签名验证、发布元数据、hash、staged rollout 和多 provider，但绑定 Electron 应用分发；Quetzalcoatl 明确不用 Electron，因此只适合借鉴更新元数据、签名与 rollout 规则，不应为复用它引入 Electron。—— [electron-builder auto-update](https://www.electron.build/docs/features/auto-update/); [security/hardening](https://www.electron.build/docs/features/security/)
- **Squirrel.Windows**：提供版本目录、后台应用、下次启动生效和 updater 流程，但历史 issue 展示运行进程、延迟加载和重复更新清理的坑；若 Windows GUI installer 已采用它可复用，不能视作“杀 daemon 更新”已自动解决。—— [Electron autoUpdater/Squirrel lifecycle](https://www.electronjs.org/docs/latest/api/auto-updater/); [Squirrel #895](https://github.com/Squirrel/Squirrel.Windows/issues/895)
- **Claude Code MCPB/MCP 配置**：若所需仅是打包 MCP server，可复用 `.mcpb`/`.dxt` 路径或 URL 与自动会话生命周期；它不是系统服务安装器。—— [Claude plugin manifest: MCP servers](https://code.claude.com/docs/en/plugins/manifest-reference#mcpservers)
- **Docker plugin socket discovery**：`.sock`、`.spec`、`.json` 和稳定目录是可借鉴的本地 endpoint discovery 模式，但 Quetzalcoatl 不应因此引入 Docker 依赖。—— [Docker plugin API](https://github.com/docker/cli/blob/master/docs/extend/plugin_api.md)

### Inferences

- 最现实的“少造轮子”组合不是找一个巨型安装框架，而是：
  1. **分发**：npm optionalDependencies（宿主支持时）或签名 platform archive；CI 一次生成统一 manifest。
  2. **IPC**：跨语言 JSON-RPC/gRPC；复用现成库处理 framing、cancellation、deadline，而非手写 socket 协议。`go-plugin` 的握手字段和 `vscode-languageclient` 的 restart policy 作设计基线。
  3. **驻留**：systemd/launchd/Windows Service 等 OS 原语负责启动、停止、崩溃恢复；Quetzalcoatl 只写很薄的 service registration adapter。
  4. **更新**：统一 release manifest + 版本目录 + 独立小 update helper；OS 代码签名和内容 digest 双校验。不要自研下载器之外的第二套 feed。
  5. **诊断/卸载**：`qz doctor` 报告 adapter/daemon/protocol/path/digest/lock/process；`qz runtime install --archive`、`qz runtime rollback`、`qz uninstall` 给无 GUI 与企业环境同一入口。
- 选择框架前按可迁移性筛选：能否 offline install、能否 side-by-side、是否原子激活、是否验证 signer 而不只是 hash、是否可取消/恢复、Windows 运行文件如何处理、卸载是否保留用户数据、能否禁用自动更新。任何一项不明确都不能宣称“完整解决”。
- Quetzalcoatl 真正需要自研的仅是**项目特有编排**：单实例脊柱所有权、fail-open hook、QUETZALCOATL_HOME、安全握手、state schema 门槛和唯一更新 owner；通用包下载、RPC framing、OS 服务控制与签名不应重写。

### Gaps

- 未在本轮深入验收 Rust 服务管理 crate、MSIX/WiX、Sparkle、TUF 等候选的当前维护状态和交叉平台覆盖，因此不能负责任地推荐其中一个作为“直接采用”的最终安装器。
- 框架许可证与 Quetzalcoatl Apache-2.0 工作区兼容性需逐项核查；尤其不能因技术可复用就把强 copyleft updater/installer 依赖引入 Apache 工作区。
