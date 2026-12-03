# Windows 10 1809+/Windows 11 上完整 Quetzalcoatl 的零命令行安装、后台运行、升级与卸载（研究截至 2026-12-01）

## 普通 Windows 用户无需终端的可行安装形态是什么？是否必须管理员？各分发路线如何适配完整产品？

### Takeaway

**主路线建议：签名后的 Velopack per-user `Setup.exe`，一次安装完整产品（WinUI 3 治理外壳、`qz.exe`、`quetzalcoatld.exe`、`quetzalcoatl-sandbox-exec.exe`、Web 治理面静态资源及 dsh 适配资产），安装到 `%LOCALAPPDATA%`；默认不需要管理员。** WinGet 只作为同一安装器的附加发布入口，不作为普通用户主界面；MSIX/MSIX Bundle 不作为 1809+ 全产品的主安装器。企业确有机器级部署要求时，再提供独立的 WiX/Burn MSI+EXE 路线，而不是让普通用户承受 UAC 和机器服务复杂度。

### Cited Findings

- Velopack 的 Windows `Setup.exe` 是一键安装器，默认写入 `%LOCALAPPDATA%\{packId}`，不需要提升权限；安装后能启动应用，并支持引导缺失的运行时。它在安装根目录提供稳定的执行 stub，真实二进制位于会被整体替换的 `current` 目录。— [Velopack Windows Overview](https://docs.velopack.io/packaging/operating-systems/windows)
- Velopack 也能生成 MSI：per-user 使用 HKCU/`%LOCALAPPDATA%`，per-machine 使用 HKLM/Program Files 且需要提升权限。因此“选择 Velopack”并不排除以后给企业一个 MSI，但 MSI 本身不是完整的后台自动更新方案。— [Velopack Installers](https://docs.velopack.io/packaging/installer)
- WiX `Package.Scope` 支持 per-user、per-machine 或让用户选择，默认是 per-machine；Burn 能把 MSI、EXE、MSP、MSU 和其他 bundle 串成带 UI 的依赖/安装链。这适合企业、运行时引导和复杂机器级安装，但自动检查、下载、 staged rollout 等仍要产品自己运营。— [WiX Package](https://wixtoolset.org/docs/schema/wxs/package); [WiX Burn bundles](https://wixtoolset.org/docs/tools/burn)
- 普通 MSIX 包按用户安装，包文件只读并受 OS 完整性保护；`.msixbundle` 在 Windows 10 1809 已受支持，但 bundle 解决的是多架构/多资源包组合，**不会消除服务、虚拟化和外部配置的约束**。— [MSIX runtime behavior](https://learn.microsoft.com/en-us/windows/msix/desktop/desktop-to-uwp-behind-the-scenes); [MSIX platform support](https://learn.microsoft.com/en-us/windows/msix/supported-platforms)
- 包含 Windows Service 的 MSIX 只在 Windows 10 2004+ 受支持，而且安装该包需要管理员；这与“1809+、默认免管理员”冲突。MSIX 也不支持驱动。— [MSIX packaged services](https://learn.microsoft.com/en-us/windows/msix/packaging-tool/convert-an-installer-with-services); [MSIX feature matrix](https://learn.microsoft.com/en-us/windows/msix/supported-platforms)
- Squirrel.Windows 的目标同样是无 UAC 的 per-user 安装和后台/delta 更新，但其官方仓库目前置顶“Contributors Needed”。对新项目应选活跃维护、支持 Rust/非 .NET 主程序和 MSI 导出的 Velopack，而不是新建 Squirrel 依赖。— [Squirrel.Windows repository](https://github.com/Squirrel/Squirrel.Windows); [Velopack Windows Overview](https://docs.velopack.io/packaging/operating-systems/windows)
- WinGet 支持 `burn`、`exe`、`msi`、`msix`、`wix` 等安装器类型，`--scope user|machine` 可选择安装范围，交互模式会显示安装器 UI、silent 模式会隐藏 UI。WinGet 清单要求下载 URL 和 SHA256。它是命令行/自动化分发层，不会凭空提供双击安装 UI，也不替代应用自己的后台更新器。— [WinGet install](https://learn.microsoft.com/en-us/windows/package-manager/winget/install); [WinGet settings](https://learn.microsoft.com/en-us/windows/package-manager/winget/settings); [WinGet manifests](https://learn.microsoft.com/en-us/windows/package-manager/package/manifest)
- Microsoft Store 的 MSI/EXE 路径可以提供 Store 安装体验，但这类提交仍须签名，且 Store 不负责后续更新；MSIX Store 路径才由 Store 重签并管理更新。— [Distribution path](https://learn.microsoft.com/en-us/windows/apps/package-and-deploy/choose-distribution-path)

### Inferences

- **默认安装范围应为当前用户，不为方便而要求管理员。** 安装器只写当前用户的安装目录、开始菜单快捷方式、HKCU 协议/文件关联、当前用户登录任务及当前用户 dsh 配置；不要安装 LocalSystem 服务、驱动或机器级 COM。依据是 Velopack/WiX 均支持 per-user，而机器服务恰好引入 MSIX/UAC 限制。— [Velopack](https://docs.velopack.io/packaging/operating-systems/windows); [WiX](https://wixtoolset.org/docs/schema/wxs/package)
- 安装器应是**完整套装而非 dsh 插件安装器**。建议布局：程序根 `%LOCALAPPDATA%\Quetzalcoatl.App`（Velopack `packId`），数据根保持独立 `%LOCALAPPDATA%\Quetzalcoatl`；WinUI 3 外壳是用户唯一需要看到的入口，CLI 是供 dsh/MCP/高级用户调用的组件。不要把 `current\...` 的易变路径写进任何外部配置。— [Velopack layout](https://docs.velopack.io/packaging/operating-systems/windows)
- WinUI 3/.NET 9 建议随包 self-contained，或由 Burn/Velopack 明确引导运行时，避免普通用户安装后再被命令行或运行时下载阻断。打包模型与 Windows App SDK 的 self-contained 选择是相互独立的。— [Packaging overview](https://learn.microsoft.com/en-us/windows/apps/package-and-deploy/packaging/)
- **路线排序**：
  1. Velopack `Setup.exe`：最贴合 per-user、完整多进程、自更新和稳定入口；
  2. WiX/Burn：企业机器级部署/严格 MSI 政策的备选，另做更新策略；
  3. MSIX：仅在另做“纯治理面/受控场景”包，或放弃 1809、接受服务与数据限制时考虑；
  4. WinGet：发布第 1 或第 2 种产物，不是第五套安装器；
  5. Squirrel：不建议新项目采用。— [Velopack](https://docs.velopack.io/packaging/operating-systems/windows); [WiX Burn](https://wixtoolset.org/docs/tools/burn); [WinGet](https://learn.microsoft.com/en-us/windows/apps/package-and-deploy/choose-distribution-path); [Squirrel](https://github.com/Squirrel/Squirrel.Windows)
- 文件关联/自定义协议在 unpackaged 路线可注册到当前用户的 `HKCU\Software\Classes`，并指向稳定的 `qz.exe` stub；不要指向 `current`。HKCU classes 仅作用于交互用户，HKLM classes 才是机器级。— [HKEY_CLASSES_ROOT](https://learn.microsoft.com/en-us/windows/win32/sysinfo/hkey-classes-root-key); [Velopack stable stub](https://docs.velopack.io/packaging/operating-systems/windows)

### Gaps

- **需真机验证**：干净 Windows 10 1809 LTSC、22H2、Windows 11 的 x64/arm64（若发布）上，标准用户双击安装、开始菜单/协议入口、 Defender 扫描、代理/断网、非 ASCII 用户路径，以及企业 AppLocker/WDAC 下 per-user EXE 是否被策略拦截。
- 没有找到可靠资料证明 DeepSeek Harness 本身存在可依赖的 WinGet package id 或官方静默安装接口；不要在安装器中臆造 dsh 的 WinGet 依赖。

## Rust 守护进程适合 Windows Service、用户登录计划任务还是托盘进程？对 per-user 数据、会话交互、睡眠唤醒和权限有何影响？

### Takeaway

**默认用“当前用户、InteractiveToken、登录触发的计划任务”启动无窗口 `quetzalcoatld.exe`；WinUI 3 治理外壳按需启动，可选一个轻量托盘进程，不让托盘进程承担守护进程可靠性。** 默认不装 Windows Service。这个选择同时保证正确的 `%LOCALAPPDATA%`、用户凭据/dsh 配置上下文和免管理员安装。

### Cited Findings

- `TASK_LOGON_INTERACTIVE_TOKEN` 要求用户已经登录，任务只存在于该交互会话；登录触发器会在匹配用户登录时运行。它不需要保存用户密码，也不应使用 S4U：S4U 是非交互桌面，且无网络或加密文件访问。— [TASK_LOGON_TYPE](https://learn.microsoft.com/en-us/windows/win32/api/taskschd/ne-taskschd-task_logon_type); [LogonTrigger](https://learn.microsoft.com/en-us/windows/win32/taskschd/logontrigger)
- 任务可由用户/组安全上下文运行；使用密码或 S4U 的任务还涉及“Logon as a batch job”权限，而交互令牌任务直接使用已登录用户上下文。Battery Saver 下，设置为“仅用户登录时运行”的交互任务属于仍可触发的类别。— [Task security contexts](https://learn.microsoft.com/en-us/windows/win32/taskschd/security-contexts-for-running-tasks); [LogonType](https://learn.microsoft.com/en-us/windows/win32/api/taskschd/nf-taskschd-iprincipal-put_logontype)
- Windows Service 自 Vista 起不能直接与用户交互，服务运行在 Session 0；官方建议服务与用户会话中的独立 GUI 通过受 ACL 保护的 IPC 通信。把 WinUI/托盘直接塞进 Rust 服务不是可行设计。— [Interactive Services](https://learn.microsoft.com/en-us/windows/win32/services/interactive-services)
- LocalSystem 不与任何登录用户关联，其 HKCU 是 default user 而非当前用户，且权限过大。用它访问个人“海”和 `~/.dsh` 会产生错误身份、profile 与 ACL 问题。— [LocalSystem Account](https://learn.microsoft.com/en-us/windows/win32/services/localsystem-account)
- Windows 的 per-user service 是用户登录时由 OS 从服务模板创建、注销时停止删除，并运行在用户上下文；这不是普通第三方安装器可以简单等价替代“免管理员私有服务”的通用承诺。— [Per-user services](https://learn.microsoft.com/en-us/windows/application-management/per-user-services-in-windows)
- MSIX 的 packaged desktop `StartupTask` 可启动指定 EXE，桌面应用可在 manifest 中默认 Enabled；但用户须至少启动一次应用或在设置里启用，且用户始终能通过“启动”设置/任务管理器禁用它。它是登录启动点，不是保证永不停止的服务。— [StartupTask](https://learn.microsoft.com/en-us/uwp/api/windows.applicationmodel.startuptask)

### Inferences

- 推荐任务参数：只在 `Quetzalcoatl` 安装用户登录时运行、最低权限、登录触发、失败自动重启、允许多实例=忽略/拒绝、执行时间不限制；应用内部再用 per-user named mutex 防双开。注销即停是 per-user 数据隔离的自然边界，不要为了“无人在场”悄悄转成 SYSTEM。— [Task security contexts](https://learn.microsoft.com/en-us/windows/win32/taskschd/security-contexts-for-running-tasks)
- 睡眠时不要把 Service、计划任务或托盘误写成“持续在线”。默认不勾选唤醒计时器；系统恢复后由守护进程重连网络、检查 HLC/Outbox/租约、补做错过的调度。若未来提供“唤醒电脑执行后台反思”，必须是用户可见的可选电源策略，并真机测试 Modern Standby。
- 托盘仅是状态/退出/打开治理面入口。若提供，可与计划任务分离；守护进程崩溃不应带走治理数据，关闭窗口也不应停止守护进程。Service 只有在未来明确增加“整台机器一个受管 Agent、登录前运行”的独立产品语义时才值得作为企业备选。— [Interactive Services](https://learn.microsoft.com/en-us/windows/win32/services/interactive-services)
- 仅绑定 `127.0.0.1`（优先 IP literal，而非依赖 `localhost` 解析），使用随机空闲端口、每用户高熵 capability token、严格 Origin/Host 校验和本机 IPC ACL。不要为 Web 治理面绑定 `0.0.0.0` 或默认创建公网/局域网入站规则。Microsoft 在另一项本机回环最佳实践中也建议用 `127.0.0.1` 避免错误防火墙/接口配置。— [Loopback URI guidance](https://learn.microsoft.com/en-us/entra/identity-platform/reply-url)

### Gaps

- **需真机验证**：标准用户创建上述计划任务在企业策略下是否始终免提升；快速用户切换、多用户同时登录、注销/重登、睡眠/Modern Standby、崩溃重启及 Battery Saver 的实际行为。
- **需真机验证**：默认 Windows Defender Firewall 与常见第三方安全软件是否对纯 127.0.0.1 listener 弹出入站提示。本次未找到足够明确的官方文档作普遍保证；不能向用户承诺“任何环境都绝无防火墙提示”。若确实需要 LAN 入站，另行做显式授权、最小 profile 规则和卸载清理。
- 还需验证 dsh 从它自己的 Node 进程启动 stable `qz.exe` 时，计划任务环境与 dsh 环境中的 `PATH`、`DSH_HOME`、代理变量是否一致；实现不应依赖安装器进程的环境快照。

## MSIX 对长期后台进程、LocalAppData、启动可执行文件、外部 dsh 配置有哪些限制？sparse package 或 external installer 是否适合？

### Takeaway

**完整 MSIX 不是本产品跨 1809+ 的推荐主路线：它的包完整性、按包 AppData/HKCU 虚拟化和服务要求与“长期多进程、外部宿主共享状态、卸载默认保留海”相冲突。** sparse package 只给现有安装器增加 package identity，不替换安装/更新，并且 2004+ 才可用；可在 2004+ 按需选用，但不能作为 1809 基线或解决数据模型问题。

### Cited Findings

- MSIX 包安装目录只读，禁止写包内文件；包默认位于受保护的 `WindowsApps`，按用户部署。长期运行应把可写状态放包外，而不是修改安装目录。— [Packaged desktop behavior](https://learn.microsoft.com/en-us/windows/msix/desktop/desktop-to-uwp-behind-the-scenes)
- 对虚拟化应用，1903+ 在 AppData 中**新建**的文件/目录会重定向到 per-user、per-package 私有位置；HKCU 写入也 copy-on-write 到私有 hive，升级保留、完全卸载时删除。若数据本意让 dsh 或其他进程共享，或卸载后必须默认保留，这个默认清理语义非常危险。— [Packaged desktop behavior](https://learn.microsoft.com/en-us/windows/msix/desktop/desktop-to-uwp-behind-the-scenes); [MSIX installer limitations](https://learn.microsoft.com/en-us/windows/msix/packaging-tool/know-your-installer)
- 包外非包路径的写入在用户有权限时可允许；因此 full-trust desktop 进程不是 UWP 式“绝对不能碰用户文件”。但这不等于 AppData/HKCU 虚拟化消失，也不等于跨包共享路径、卸载保留和 1809 行为已经一致。Quetzalcoatl 若直接写 `~/.dsh/cordis.patch.yml`，必须按实际 manifest/RuntimeBehavior 验证，而不是仅凭 `runFullTrust` 推断。— [Packaged desktop behavior](https://learn.microsoft.com/en-us/windows/msix/desktop/desktop-to-uwp-behind-the-scenes)
- MSIX packaged service 从 2004 才开始支持，安装需管理员，且不支持依赖包外的服务。若只使用 `StartupTask` 启动 full-trust EXE，则可避免服务安装要求，但仍是登录启动且受用户启动开关控制。— [MSIX services](https://learn.microsoft.com/en-us/windows/msix/packaging-tool/convert-an-installer-with-services); [StartupTask](https://learn.microsoft.com/en-us/uwp/api/windows.applicationmodel.startuptask)
- sparse/external-location 包保留原来的安装目录、安装器和更新机制，只注册一个小 identity package；它在 2004/19041 引入，1809 明确不支持。生产 identity 包也必须受信签名，安装器负责 `Add-AppxPackage -ExternalLocation` 注册及卸载时反注册。— [Packaging overview](https://learn.microsoft.com/en-us/windows/apps/package-and-deploy/packaging/); [Manual external location](https://learn.microsoft.com/en-us/windows/apps/desktop/modernize/grant-identity-to-nonpackaged-apps); [Feature matrix](https://learn.microsoft.com/en-us/windows/msix/supported-platforms)
- package identity 可解锁 manifest 文件类型/协议关联、通知、后台任务等扩展点；如果 unpackaged 版本未来确需这些 API，external location 比强行迁移整个守护产品更贴合。— [Packaging overview](https://learn.microsoft.com/en-us/windows/apps/package-and-deploy/packaging/)
- `.appinstaller` 可提供启动时/后台更新和修复，但自动更新/修复设置文档要求 2004+；`ms-appinstaller:?source=` 协议自 2023 年 12 月起默认禁用，普通消费者应直接下载 `.appinstaller` 文件后双击，而不能依赖网页一键协议。— [App Installer updates](https://learn.microsoft.com/en-us/windows/msix/app-installer/auto-update-and-repair--overview); [Distribution feature status](https://learn.microsoft.com/en-us/windows/apps/package-and-deploy/distribution-feature-status)

### Inferences

- 不建议“MSIX 管 WinUI，MSI/EXE 又管守护进程”的双所有者主安装：这会产生两个升级事务、两个卸载入口及数据归属不清。若采用 external location，应仍是**同一个 Velopack/WiX 安装器拥有所有二进制与更新**，sparse identity 只是可选附加层。— [Packaging overview](https://learn.microsoft.com/en-us/windows/apps/package-and-deploy/packaging/)
- 如果未来必须出 MSIX，应把 manifest 固定为可共享、不重定向的明确路径策略，并把“卸载保留海”作为验收项；不能用 PSF 或 `runFullTrust` 当作未经测试的万能豁免。由于 flexible virtualization、mutable package directories 等能力并非 1809 全有，最稳妥仍是 unpackaged 基线。— [Feature matrix](https://learn.microsoft.com/en-us/windows/msix/supported-platforms); [Packaged desktop behavior](https://learn.microsoft.com/en-us/windows/msix/desktop/desktop-to-uwp-behind-the-scenes)
- 对本产品，MSIX Bundle 唯一明显价值是 x64/arm64 资源选择、Store/MDM 和声明式扩展；它不改变服务、后台和外部 dsh 状态结论。— [Feature matrix](https://learn.microsoft.com/en-us/windows/msix/supported-platforms)

### Gaps

- **需真机验证的 MSIX 组合矩阵**：1809/2004/22H2/Win11 × full-trust/unvirtualized manifest × 计划任务/StartupTask × 浏览器/WinUI/dsh 三端访问回环治理面；检查实际创建路径究竟是真实 `%LOCALAPPDATA%\Quetzalcoatl`、真实 `%USERPROFILE%\.dsh`，还是 package-private 重定向。
- **需真机验证**：MSIX 更新正在运行的守护进程时是否等待、终止或拒绝，注销/睡眠/崩溃后 StartupTask 行为，以及卸载后私有 AppData/HKCU 是否如文档所述被清理。不得把“包外可写”直接当成“海必保留”。
- sparse 注册在 AppLocker、PowerShell 受限策略、漫游/删除 profile 下的表现未验证；这也是它只能可选、不能成为 1809 基线的原因。

## 如何安全更新正在运行的二进制并保留数据，如何回滚与卸载但默认保留用户的海？

### Takeaway

**把程序目录与数据目录彻底分离，先协议化停机/SQLite checkpoint，再替换版本目录并健康检查；回滚优先撤回坏 feed、发更高版本修复，数据库兼容时才允许显式降级。卸载删除程序、任务、关联和 Quetzalcoatl 自己写入的 dsh 片段，但默认保留 `%LOCALAPPDATA%\Quetzalcoatl`；删除“海”必须是另一个明确、二次确认的破坏操作。**

### Cited Findings

- Velopack 更新会替换整个 `current`；任何运行进程、打开的文件、CWD 或 Defender 锁定都可能阻止重命名。其 updater 会尝试杀掉 `current` 内进程，仍失败时可能提示杀其他锁定进程或中止并启动旧版本。因此不能在没有业务停机协议时直接对数据库守护进程“硬更新”。— [Velopack Windows update behavior](https://docs.velopack.io/packaging/operating-systems/windows)
- Velopack 卸载会删除整个 `%LOCALAPPDATA%\{packId}`（包括 app/current/packages/Update.exe），但安装目录外的数据会存活。**若 packId 也叫 `Quetzalcoatl`，它会连 `%LOCALAPPDATA%\Quetzalcoatl` 海一起删掉**；所以程序 packId 必须区别于数据目录，例如 `Quetzalcoatl.App`。— [Velopack uninstalling](https://docs.velopack.io/integrating/uninstalling)
- Velopack 的卸载 hook 会在删除前执行；Windows install/uninstall fast callback 超时为 30 秒，update callback 为 15 秒，超时进程会被杀。因此 hook 只做协调好的快速收尾，不做大备份或长时间网络操作。— [Velopack integrating overview](https://docs.velopack.io/integrating/overview); [Velopack uninstalling](https://docs.velopack.io/integrating/uninstalling)
- Velopack feed 支持 channel，官方建议显式 apply 而不是盲目依赖 auto-apply；自动 apply 只处理更高版本，多实例会造成失败或进程被终止。显式 downgrade/channel switch 需 `AllowVersionDowngrade`，不能假定普通更新会自动降级。— [Velopack integrating](https://docs.velopack.io/integrating/overview); [Switching channels](https://docs.velopack.io/integrating/switching-channels)
- MSIX 本身支持 differential update，并有强制从任意版本降级的部署选项；App Installer 自动更新/修复的丰富配置则是 2004+。这只解决程序包版本，不会自动证明 SQLite/E2EE schema 可向后兼容。— [MSIX feature matrix](https://learn.microsoft.com/en-us/windows/msix/supported-platforms); [App Installer updates](https://learn.microsoft.com/en-us/windows/msix/app-installer/auto-update-and-repair--overview)

### Inferences

- 推荐目录：程序 `%LOCALAPPDATA%\Quetzalcoatl.App\...`，稳定入口 `qz.exe` 和治理 stub 位于根；海 `%LOCALAPPDATA%\Quetzalcoatl\` 独立于 packId。dsh patch、MCP command、快捷方式和协议全部指向 stable stub，升级后无需重写外部配置。— [Velopack layout](https://docs.velopack.io/packaging/operating-systems/windows)
- 更新事务建议：下载并验证发布元数据/hash/签名 → 治理面显示版本与重启要求 → 获取维护锁、暂停新 Explore/反射/外发 → 等待或取消任务 → SQLite WAL checkpoint、关闭连接 → 停 dsh 派生的 `qz mcp/hook`、守护和外壳 → 调用 Velopack 显式 apply → 启动新版本做数据库迁移与健康检查 → 失败则保持旧程序可用并报警。通用 updater 的“自动杀进程”只能是最后防线，不能代替 checkpoint。— [Velopack update behavior](https://docs.velopack.io/packaging/operating-systems/windows)
- 数据库采用事务化、单调 schema 版本、迁移前本地加密备份和 `minReaderVersion`。坏版本首先下架/回滚 releases feed，再发更高版本 hotfix；只有旧二进制能读新 schema 时才提供显式降级，绝不靠覆盖程序文件假装数据也回滚。— [Velopack channels](https://docs.velopack.io/packaging/channels); [Velopack downgrades](https://docs.velopack.io/integrating/switching-channels)
- 卸载顺序：从当前用户上下文请求守护安全退出并完成任务/进程清理；撤销只带 Quetzalcoatl 首尾标记的 dsh patch 与生成插件；删除任务、快捷方式、HKCU 协议/文件关联、可能的防火墙规则；最后让 Velopack 删除 `Quetzalcoatl.App`。保留 sea、密钥、导出与备份，并重装后可发现原数据。— [Velopack uninstalling](https://docs.velopack.io/integrating/uninstalling)
- “同时删除我的海”应放到单独按钮/向导页，展示实际路径与大小，建议先导出，要求二次确认；不要在 30 秒 uninstall hook 内做大型备份/加密导出。— [Velopack callback limits](https://docs.velopack.io/integrating/overview)

### Gaps

- **需真机验证**：更新时 Defender/索引器短暂锁文件、dsh 正在执行 MCP、SQLite WAL 大小、崩溃后旧版恢复、更新中断电、代理/feed 被篡改、arm64/x64 错包。
- **需故障演练**：数据库迁移失败、hotfix、显式降级和重装发现旧海；仅凭包管理器“支持 downgrade”不足以宣布回滚安全。
- Velopack 更新包的端到端信任配置（HTTPS、hash、签名验证及 feed 被攻破后的防护）仍需按选定版本做安全审计，不能仅以“二进制已 Authenticode 签名”代替更新供应链验收。

## 如何签名、防 SmartScreen、通过 WinGet 发布，并与 dsh 插件入口组合？

### Takeaway

**用同一可信发布者身份给所有 PE、安装器、更新器和时间戳签名；优先 Azure Artifact Signing（符合地区/主体资格时），否则 OV，不能承诺签名后零 SmartScreen。WinGet 发布同一个 per-user 完整安装器；dsh 接入由 WinUI 中的“一键连接”调用现有连接逻辑，写稳定绝对路径和带标记的 patch，不要求用户打开终端。**

### Cited Findings

- 直接分发需要受信代码签名；未签名/自签名会触发更强 SmartScreen 警告。Azure Artifact Signing 是 Microsoft 推荐选项之一，但组织/个人资格有地区限制；不符合资格时使用 CA 的 OV 证书。— [First app publishing/signing](https://learn.microsoft.com/en-us/windows/apps/package-and-deploy/publish-first-app); [MSIX signing guide](https://learn.microsoft.com/en-us/windows/msix/package/sign-msix-package-guide)
- 截至 Microsoft 2026 年 8 月复核的说明，**EV 自 2024 年起不再提供即时 SmartScreen 绕过**；信誉由文件 hash 和签名证书/发布者累积，稳定签名身份可跨版本累积，但任何 OV/EV 都不能保证首次无提示。Velopack 签名文档仍有“EV/Artifact Signing instant reputation”的旧表述，与 Microsoft 最新说明冲突，应以 Microsoft 当前文档为准。— [Microsoft distribution status](https://learn.microsoft.com/en-us/windows/apps/package-and-deploy/distribution-feature-status); [ conflicting Velopack signing text](https://docs.velopack.io/packaging/signing)
- Velopack 要求在打包流程中由 `vpk` 参与签名，因为 Setup/Update 等二进制在不同构建阶段生成；`vpk` 可签应用二进制、Setup 和 MSI，并加时间戳。— [Velopack signing](https://docs.velopack.io/packaging/signing)
- MSIX/identity package 生产安装必须受信签名；Store MSIX 由 Store 重签，而 Store 的 MSI/EXE 提交仍要求 CA 链接受信的签名。— [MSIX signing guide](https://learn.microsoft.com/en-us/windows/msix/package/sign-msix-package-guide); [Distribution path](https://learn.microsoft.com/en-us/windows/apps/package-and-deploy/choose-distribution-path)
- WinGet 社区发布本质上是提交含版本、安装器类型、HTTPS URL、SHA256 等字段的 manifest PR；可指定 user scope，但 WinGet 只增加发现/安装/技术用户升级入口，不替换普通用户双击安装器或应用内自动更新。— [WinGet manifests](https://learn.microsoft.com/en-us/windows/package-manager/package/manifest); [Distribution path](https://learn.microsoft.com/en-us/windows/apps/package-and-deploy/choose-distribution-path)
- 当前 Quetzalcoatl 的 dsh 接入契约是：插件写到 `QUETZALCOATL_HOME/hosts/dsh/plugin/index.ts`，由 dsh 以绝对路径加载；在 `$DSH_HOME/cordis.patch.yml`（默认 `~/.dsh`）末尾添加带标记段，同时登记插件和 `@deepseek-ai/dsh-mcp-client` → `qz mcp --host dsh`，对所有 profile 生效，撤销只删除自己的段。dsh 官方社区的插件示例也采用 `package.json`/`cordis.patch.yml` 的 bundle/patch 形态。— [当前仓库 dsh 插件 README](file:///home/pluto/Project.GleanIt/packages/harness-enhancers/dsh-plugin/README.md); [DeepSeek Harness official community discussion](https://github.com/deepseek-ai/deepseek-harness/discussions/1045)

### Inferences

- 发布流水线应签 `qz.exe`、`quetzalcoatld.exe`、`quetzalcoatl-sandbox-exec.exe`、WinUI EXE/DLL、自包含原生依赖、`Setup.exe`、`Update.exe` 和可选 MSI，再加 RFC 3161 时间戳；长期保持同一 publisher 身份。不要把“买 EV”写成 SmartScreen 解决方案。— [Velopack signing](https://docs.velopack.io/packaging/signing); [Microsoft SmartScreen status](https://learn.microsoft.com/en-us/windows/apps/package-and-deploy/distribution-feature-status)
- WinGet 清单指向同一个已签 `Setup.exe`，声明正确架构、scope=user、交互/静默 switches 和 SHA256；发布更新时同时更新官网安装器、Velopack channel feed 与 WinGet manifest。企业 Burn/MSI 若以后存在，应使用不同明确的安装范围策略，避免同机双装。— [WinGet manifests](https://learn.microsoft.com/en-us/windows/package-manager/package/manifest)
- dsh 组合 UX：完整安装结束后的治理面显示“检测到 DeepSeek Harness / 连接 / 需要重启 dsh / 诊断”。“连接”按钮在后台调用与 `qz connect` 相同的库函数，不弹终端；发现阶段验证真实 `@deepseek-ai/dsh` 安装和版本，不能只按 exe 名称认宿主。已打开 dsh 时提示用户在 dsh 内重启，失败不得破坏 dsh 或阻断其原会话。— [当前仓库 dsh 接入实现](file:///home/pluto/Project.GleanIt/crates/quetzalcoatl-daemon/src/host_connect_dsh.rs); [宿主发现实现](file:///home/pluto/Project.GleanIt/crates/quetzalcoatl-harness/src/discovery.rs)
- dsh patch 中 MCP command 应指程序根的 stable `qz.exe` stub；插件路径若放在海目录，则升级不动它，卸载只移除生成的适配文件，其他海数据不动。绝对路径若指 `current\qz.exe`，每次更新都会失效，必须作为验收阻断项。— [Velopack stable stub](https://docs.velopack.io/packaging/operating-systems/windows); [当前仓库 dsh 插件 README](file:///home/pluto/Project.GleanIt/packages/harness-enhancers/dsh-plugin/README.md)
- 若机器上没有 dsh，仍可完成完整 Quetzalcoatl 安装，但 UI 必须诚实显示“未检测到宿主”，提供官方安装说明或另经用户明确同意的依赖安装；不能把“插件文件已复制”冒充“dsh 已接入”，更不能把完整套装缩减成只装 dsh 插件。

### Gaps

- **需真机端到端验收**：从干净标准用户双击安装开始，到 WinUI 检测已安装 dsh、一键连接、dsh 重启、hook/MCP 真调用、Velopack 更新后路径仍有效、卸载后 dsh 原配置逐字保留（除 Quetzalcoatl 标记段）且海仍在。
- **需真机/真实账号验收**：实际签名身份的首次 SmartScreen 文案、Defender 误报、WinGet community review 对 Velopack EXE switches/upgrade behavior 的接受情况；不能事先保证“零警告”或 WinGet 审核必过。
- dsh 外部文档较零散；`DSH_HOME`、home patch 对所有 profile 生效和重启语义应以当前锁定 dsh 版本的真实配置合成测试为准，而不能只信第三方博客。
