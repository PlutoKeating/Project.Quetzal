# dsh 完整分发与全平台 v2.1.0 发布实施计划

> **For agentic workers:** 按任务顺序执行。每步用复选框 `- [ ]` 追踪。每个任务结束时必须给出验证命令的实际输出，作为证据。

**Goal:** 把完整 Quetzalcoatl 做成 dsh 生态可安装、可管理的形式，同时提供 Windows 双击安装器；在 Linux x64、Linux arm64、Windows x64 上发布 v2.1.0，并更新文档与官网。

**Architecture:** 一套安装核心 `quetzalcoatl-install`（Rust）被两个入口调用：Windows 的 Velopack `Setup.exe` 与 dsh 适配包的首启引导。适配包是标准 dsh bundle，只做宿主适配；守护进程由安装器登记的自启任务托管，与 dsh 生命周期无关。更新只由 Velopack 完成。

**Tech Stack:** Rust 1.99.1（edition 2024）、TypeScript 5.9、Node 24、Velopack（`vpk` .NET 工具）、GitHub Actions（windows-2022、ubuntu-24.04、ubuntu-24.04-arm）、Cloudflare Worker（wrangler）。

**Spec:** `docs/superpowers/specs/2026-12-01-dsh-full-distribution-design.md`（已批准的设计，以本计划为执行口径，冲突处以本计划的“执行决定”为准）。调研依据：`docs/research/dsh-full-distribution/REPORT.md`。

## Global Constraints

- 许可证：Apache-2.0 工作区禁止 GPL/AGPL 依赖，`cargo deny check licenses bans sources` 必须通过。
- `unsafe_code = "forbid"`，禁止 `unwrap/expect/panic/todo`（业务 crate 一律 `lints.workspace = true`）。新增 FFI 不允许。
- 版本号：`Cargo.toml` `[workspace.package] version` 是唯一来源；发版前统一改为 `2.1.0`，CHANGELOG 同步。
- 命名：CLI 简写仅 `qz`；其余全拼 `quetzalcoatl-*`；Windows 程序目录 packId `Quetzalcoatl.App`，数据目录 `%LOCALAPPDATA%\Quetzalcoatl`。
- 资产命名：所有发布资产以 `quetzalcoatl-` 开头（`gen-sums.sh` 强制）。
- Windows 代码签名：不启用（所有者 2026-12-01 决定）。下载页必须写明 SmartScreen 提示。
- 守护进程：永不直接调用模型；dsh 退出后继续运行。
- 发布动作：所有者 2026-12-01 已授权合并 main、推送、打 tag、发布官网。npm publish 需要凭据，本机与 CI 都没有，不作为完成条件。
- 文档门禁：`bash scripts/tests/docs_links.test.sh` 必须通过。

## Review Focus

1. 钩子路径失败放行：守护进程不可达、超时、畸形输入、`qz` 路径失效，都必须以成功码无输出退出（测试覆盖每类）。
2. 子代理与 cwd：dsh 子代理不应注入核心；`session.header.cwd` 必须是真实工作目录（用 dsh 真实类型核对）。
3. 首启引导失败：网络断开、清单验签失败、磁盘满，dsh 必须正常启动，状态可见，不写半装状态。
4. 卸载保留数据：Windows 卸载、`dsh plugin remove` 后，海数据逐文件哈希一致。
5. Shell 防冒充：`dsh` 的 `terminal_send`（`text` 字段）与 Windows `qz.exe` 路径不得绕过守护检查。
6. 口令回显：Windows 上输入口令不回显（不允许 `stty` 静默失败）。

---

## 执行决定（对设计的补充，已由所有者授权）

| 议题 | 决定 | 理由 |
|---|---|---|
| Windows 沙箱 | 启动器缺失时 fail-closed，CI 不假装可用；发布说明写明 Windows 首发的沙箱需要外部启动器 | 启动器不在仓库内，无法随包发布 |
| 口令输入 | 使用 `rpassword` crate（MIT/Apache，许可证已在白名单）替代 `stty` | 避免 `unsafe` FFI |
| dsh MCP 注册 | 适配包通过 `ctx.mcpManager.register()` 注册，不在补丁里写占位符路径 | 解决安装后路径失效 |
| qz 路径解析 | 适配包从平台子包 `require.resolve` 定位 `qz`，启动时写入 `receipt.json` | 不依赖 PATH |
| Windows 首启引导 | 下载 `Setup.exe` 经清单验签后，以 `--silent` 运行 | 与安装器共用同一布局 |
| Velopack mainExe | `qz.exe`；开始菜单快捷方式启动 `qz.exe open`（若 Velopack 不支持参数则改为打开治理面的小入口，记入风险） | 不新增 GUI 二进制 |
| Windows arm64 | 在 x64 运行器交叉编译 Rust 核心并打包；未做真机运行，发布说明标注“未在真机运行” | 所有者要求全部常见架构 |
| macOS | 不发布资产（无 Developer ID 与公证凭据），在发布说明与文档中写明为阻塞项 | 缺少凭据，无法合规分发 |
| npm | 适配包的 npm 发布需要 `npm login` 凭据；本计划产出 `.tgz` 并挂到 GitHub Release，npm 发布记为阻塞项 | 无凭据 |
| 老的 dsh 家目录补丁 | 迁移时删除旧补丁块与 `hosts/dsh/plugin`，只保留一次性迁移逻辑 | 避免双事实源 |

---

## 任务依赖

```
T0 基线分支
 ├─ T1 Windows 编译链（CI）──┐
 ├─ T2 安装核心 crate ───────┼─ T3 Velopack 安装包与 Windows 无人值守验证
 │                            │
 └─ T4 dsh bundle 适配包 ─────┴─ T5 host_connect 改造与迁移
                               │
                               T6 发布流水线与资产（Linux + Windows x64/arm64）
                               │
                               T7 文档与官网
                               │
                               T8 全量门禁、合并 main、推送、打 tag、发布、官网上线
                               │
                               T9 上线后验证与阻塞项清单
```

T1 与 T2 可并行（不同文件）。T4 依赖 T2 的 `receipt.json` 结构。T5 依赖 T4 与 T1 的 `qz.rs` 修改，必须在 T1 合并后执行。

---

### Task T0：建立执行分支

**Files:** 无代码改动。

- [ ] **Step 1：确认基线干净。** 运行 `git status -s`（应为空）、`git log --oneline -3`（应包含 `44e0a29c`）。
- [ ] **Step 2：创建分支。** `git checkout -b feat/dsh-full-distribution`。
- [ ] **Step 3：记录基线门禁。** 运行 `cargo test -p quetzalcoatl-daemon --no-run`（确认 Linux 编译可用）与 `bash scripts/tests/docs_links.test.sh`，把输出摘要记入 `docs/superpowers/plans/2026-12-01-dsh-full-distribution.progress.md`（新建，执行期间的证据日志，发布前保留）。

---

### Task T1：Windows 编译链与可移植性

**Files:**
- Modify: `crates/quetzalcoatl-daemon/src/bin/qz.rs`（约 2273 行 `stty` 口令回显；约 1061 与 1081 行附近 `/bin/sh` 或 `date` 调用若在 qz 内）
- Modify: `crates/quetzalcoatl-daemon/src/reflection.rs`（约 405 行 `date +%z`，改用 `chrono::Local` 偏移）
- Modify: `crates/quetzalcoatl-daemon/src/sayit_pull.rs`（约 116 行 `/etc/hostname`，Windows 用 `COMPUTERNAME`）
- Modify: `crates/quetzalcoatl-harness/src/mcp_bridge.rs`（约 463 行 `/bin/sh` 默认解释器，Windows 用 `cmd`）
- Modify: `crates/quetzalcoatl-harness/src/drivers/acp.rs`（约 228 行 `/tmp/` 前缀，改为 `std::env::temp_dir()`）
- Modify: `crates/quetzalcoatl-harness/src/drivers/mod.rs`（约 147 行仅传 `HOME`，补 `USERPROFILE`）
- Modify: `crates/quetzalcoatl-sandbox/src/lib.rs`（约 330–370 行 `build_sanitized_env`，Windows 保留 `SYSTEMROOT`、`USERPROFILE`、`TEMP`、`TMP`、`PATHEXT`、`COMSPEC`、`LOCALAPPDATA`、`APPDATA`）
- Modify: `crates/quetzalcoatl-sandbox/src/windows.rs`（约 261 行 `env_clear` 后补回上述变量）
- Modify: `crates/quetzalcoatl-daemon/Cargo.toml`（增加 `rpassword`）
- Modify: `Cargo.toml`（`[workspace.dependencies]` 增加 `rpassword`）
- Modify: `crates/quetzalcoatl-harness/tests/harness_pitfalls.rs`、`crates/quetzalcoatl-daemon/tests/e2e_single_node.rs`、`crates/quetzalcoatl-daemon/tests/e2e_host_attach.rs`（凡使用 `/bin/sh`、`.sh`、`sandbox-exec`、`bwrap` 的用例加 `#[cfg(unix)]`，Windows 版本用 `cmd`/`.cmd` 夹具或跳过并注明）
- Modify: `.github/workflows/ci.yml`（新增 `windows-rust` 任务）

**Interfaces:**
- Produces: `fn read_passphrase(prompt: &str) -> io::Result<String>`（放在 `qz.rs` 内，Unix 与 Windows 共用，底层用 `rpassword::prompt_password`）。
- Produces: `fn default_shell() -> (&'static str, &'static [&'static str])`，Windows 返回 `("cmd", &["/d", "/s", "/c"])`，Unix 返回 `("/bin/sh", &["-c"])`。放在 `quetzalcoatl-harness` 的公共模块。

- [ ] **Step 1：写会失败的测试。** 在 `crates/quetzalcoatl-sandbox/src/lib.rs` 测试模块中增加 `sanitized_env_keeps_windows_essentials`，断言 `build_sanitized_env` 在 `cfg(windows)` 下保留上述 8 个变量；在 Unix 下该测试 `#[cfg(windows)]` 跳过。同时增加 `default_shell_is_platform_specific`。
- [ ] **Step 2：运行确认红灯。** `cargo test -p quetzalcoatl-sandbox sanitized_env_keeps_windows_essentials`，期望 FAIL（Windows 目标在 Linux 上不会编译该断言，改为在 CI 的 `windows-rust` 任务运行）。Linux 上期望 `default_shell` 测试先 FAIL（函数未定义）。
- [ ] **Step 3：实现上述修改。** 逐文件替换为 `read_passphrase`、`default_shell`、`chrono` 偏移与 `COMPUTERNAME`；对 Unix-only 测试加 `#[cfg(unix)]`。
- [ ] **Step 4：Linux 门禁。** `cargo fmt --all -- --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace`（GTK 依赖缺失时，先按 `docs/RELEASE.md` 第 2 节准备环境；若无法准备，本机只跑 `-p` 列表，Windows 门禁交给 CI）。
- [ ] **Step 5：新增 CI 任务 `windows-rust`。** 运行器 `windows-2022`，步骤：`rustup target list`；`cargo build --release -p quetzalcoatl-daemon --bins -p quetzalcoatl-sandbox --bin quetzalcoatl-sandbox-exec`；`cargo test -p quetzalcoatl-types -p quetzalcoatl-crypto -p quetzalcoatl-spine -p quetzalcoatl-ewave -p quetzalcoatl-kernel -p quetzalcoatl-sandbox -p quetzalcoatl-harness -p quetzalcoatl-daemon`。不包含 `surfaces/linux`。
- [ ] **Step 6：推送分支，观察 CI。** `git push -u origin feat/dsh-full-distribution`；`gh run watch`；对每个编译或测试失败修复后再推送，直到 `windows-rust` 全绿。把失败与修复摘要追加到 progress 文件。
- [ ] **Step 7：提交。** 中文原子提交，例如 `让守护进程与 qz 在 Windows 上可编译，并补齐口令输入与默认解释器的平台分支`。
- [ ] **Step 8：验证输出。** 记录 `gh run view <id> --log | grep -E "Finished|test result"` 的输出作为证据。

---

### Task T2：安装核心 crate `quetzalcoatl-install`

**Files:**
- Create: `crates/quetzalcoatl-install/Cargo.toml`
- Create: `crates/quetzalcoatl-install/src/lib.rs`（公共 API）
- Create: `crates/quetzalcoatl-install/src/manifest.rs`（SHA256SUMS 解析、Ed25519 验签）
- Create: `crates/quetzalcoatl-install/src/fetch.rs`（按镜像顺序下载、校验 SHA-256）
- Create: `crates/quetzalcoatl-install/src/receipt.rs`（`receipt.json` 读写）
- Create: `crates/quetzalcoatl-install/src/layout.rs`（Windows 与 Linux 的目录布局函数）
- Create: `crates/quetzalcoatl-install/src/autostart.rs`（Windows 计划任务登记与注销，经 `schtasks.exe`）
- Create: `crates/quetzalcoatl-install/tests/manifest_and_receipt.rs`
- Modify: `Cargo.toml`（workspace members 与 `[workspace.dependencies]` 增加本 crate）
- Modify: `deny.toml`（若需要）

**Interfaces:**
- Produces: `pub const RELEASE_PUBKEY_RAW: [u8; 32]`（与 `scripts/install.sh` 的 `RELEASE_PUBKEY` 相同，测试比对两处一致）。
- Produces: `pub struct Manifest { pub version: String, pub tag: String, pub commit: String, pub entries: Vec<ManifestEntry> }`，`ManifestEntry { pub sha256: String, pub name: String }`。
- Produces: `pub fn verify_manifest(sums: &[u8], sig_base64: &str, pubkey: &[u8; 32]) -> Result<Manifest, InstallError>`。
- Produces: `pub fn verify_file(path: &Path, expected_sha256: &str) -> Result<(), InstallError>`。
- Produces: `pub enum Entry { Installer, DshBootstrap, Both }`；`pub struct Receipt { pub version: String, pub entry: Entry, pub install_root: PathBuf, pub data_root: PathBuf, pub daemon_task: Option<String>, pub dsh_profile: Option<String>, pub installed_at: String }`；`pub fn write_receipt(path: &Path, r: &Receipt) -> Result<(), InstallError>`；`pub fn read_receipt(path: &Path) -> Result<Option<Receipt>, InstallError>`。
- Produces: `pub fn windows_layout(local_app_data: &Path) -> Layout` 与 `Layout { program_root, data_root, receipt_path }`，`program_root = <LOCALAPPDATA>\Quetzalcoatl.App`，`data_root = <LOCALAPPDATA>\Quetzalcoatl`。
- Produces: `pub fn register_logon_task(name: &str, exe: &Path, args: &[&str]) -> Result<(), InstallError>` 与 `pub fn remove_logon_task(name: &str) -> Result<(), InstallError>`（Windows 实现经 `schtasks /Create /SC ONLOGON /TN <name> /TR <cmd> /RL LIMITED /F` 与 `/Delete /F`；非 Windows 返回 `InstallError::Unsupported`）。
- Produces: `pub enum InstallError { Signature, Digest{name:String}, Io(String), Unsupported, Manifest(String) }`，实现 `Display`。

- [ ] **Step 1：写测试。** `manifest_and_receipt.rs` 包括：`verify_manifest` 对合成 Ed25519 密钥签名通过、对篡改内容失败；`verify_file` 对错误哈希失败；receipt 写入后读回逐字段相等；`layout` 的 `program_root` 与 `data_root` 不相等且都在 `LOCALAPPDATA` 下；`RELEASE_PUBKEY_RAW` 与 `scripts/install.sh` 中的 `RELEASE_PUBKEY` 解码后相等（测试读取脚本文件）。
- [ ] **Step 2：确认红灯。** `cargo test -p quetzalcoatl-install`，期望编译失败（crate 不存在）。
- [ ] **Step 3：实现。** 验签使用 `ed25519-dalek` 的 `VerifyingKey::verify_strict`；清单格式与 `scripts/gen-sums.sh` 一致（`<sha256>  <name>` 行，末行 `commit <sha> <tag>`）。下载顺序：GitHub Release，再镜像站；只接受通过 `verify_file` 的文件。
- [ ] **Step 4：门禁。** `cargo test -p quetzalcoatl-install && cargo clippy -p quetzalcoatl-install --all-targets -- -D warnings && cargo deny check licenses bans sources`。
- [ ] **Step 5：Windows 的计划任务用例放入 CI。** 在 `windows-rust` 任务增加 `cargo test -p quetzalcoatl-install -- --ignored windows_task`，该用例注册、查询、删除一个测试任务。
- [ ] **Step 6：提交。** 例如 `新增安装核心：清单验签、回执、布局与计划任务登记`。

---

### Task T3：Velopack 安装包与无人值守验证

**Files:**
- Create: `scripts/package-windows.ps1`（调用 `vpk pack`，把产物改名为 `quetzalcoatl-<v>-windows-x64-Setup.exe` 与 `quetzalcoatl-<v>-windows-x64-full.nupkg`，生成 `quetzalcoatl-<v>-windows-x64.zip` 便携包）
- Create: `scripts/tests/windows_package.test.ps1`（在 Windows CI 中验证布局）
- Modify: `.github/workflows/release.yml`（新增 `windows-x64` 与 `windows-arm64` 任务，见 T6）
- Modify: `.github/workflows/ci.yml`（`windows-rust` 任务增加 Setup 无人值守安装验证）

**Interfaces:**
- Consumes: `target\release\qz.exe`、`quetzalcoatld.exe`、`quetzalcoatl-sandbox-exec.exe`（T1 产物）。
- Produces: 安装后目录 `%LOCALAPPDATA%\Quetzalcoatl.App\current\qz.exe`、`Update.exe`、`sq.version`，根目录存根 `qz.exe`。

- [ ] **Step 1：写验证脚本的断言。** `windows_package.test.ps1`：运行 `Setup.exe --silent --installto <tmp>`；断言 `<tmp>\current\qz.exe` 存在；断言 `<tmp>\Update.exe` 存在；断言 `<tmp>\qz.exe --version` 输出版本号；断言不启动主程序（进程列表无 `qz.exe` 残留）。
- [ ] **Step 2：确认红灯。** 在 CI 中运行，期望因产物不存在而失败。
- [ ] **Step 3：实现 `package-windows.ps1`。** 用 `dotnet tool install -g vpk`；`vpk pack --packId Quetzalcoatl.App --packVersion <v> --packDir <stage> --mainExe qz.exe --packTitle Quetzalcoatl --icon <ico>`；输出改名。
- [ ] **Step 4：若 `--silent` 仍弹出界面，记录实测现象**，改用 Velopack 文档支持的最小交互方案，并同步更新 `docs/superpowers/specs/2026-12-01-dsh-full-distribution-design.md` 第 5.4 节（把“未证实的前提”改为已证实或已改方案）。
- [ ] **Step 5：CI 绿色证据。** `gh run view --log` 中包含 Setup 安装通过的步骤输出。
- [ ] **Step 6：提交。**

---

### Task T4：dsh 标准 bundle 适配包

**Files:**
- Create: `packages/harness-enhancers/dsh-bundle/package.json`（`name: @quetzalcoatl/dsh-bundle`，`version` 与 `Cargo.toml` 同步；`dsh: { manifestVersion: 1, bundle: { patch: "./cordis.patch.yml" } }`；`engines: { dsh: ">=0.2.0 <0.3.0", node: ">=24.9.0" }`；`files: ["lib/", "cordis.patch.yml", "README.md", "LICENSE"]`；无 scripts）
- Create: `packages/harness-enhancers/dsh-bundle/cordis.patch.yml`（插入 `name: "./lib/index.js"`，`id: quetzalcoatl`，`inject: [systemPrompt, mcpManager]`）
- Create: `packages/harness-enhancers/dsh-bundle/src/index.ts`（替代旧 `quetzalcoatl/index.ts`）
- Create: `packages/harness-enhancers/dsh-bundle/src/qz-locate.ts`（解析 `qz` 路径：先 `QUETZALCOATL_QZ` 环境变量，再读 `receipt.json`，再 `require.resolve` 平台子包）
- Create: `packages/harness-enhancers/dsh-bundle/src/guard.ts`（子代理判断、shell 守卫覆盖 `command` 与 `terminal_send.text`）
- Create: `packages/harness-enhancers/dsh-bundle/tsconfig.json`（`noEmit: false`，`outDir: lib`，`declaration: true`，严格模式）
- Create: `packages/harness-enhancers/dsh-bundle/test/*.test.ts`（用 `node --test`，覆盖 EPIPE、子代理跳过、cwd、守卫、fail-open）
- Create: `packages/harness-enhancers/dsh-bundle/platform/{win32-x64,linux-x64,linux-arm64}/package.json`（平台子包，`os`/`cpu` 约束，`files: ["qz", "qz.exe"]` 的对应平台）
- Delete: `packages/harness-enhancers/dsh-plugin/`（在 T5 迁移完成后删除）

**Interfaces:**
- Produces: `export const name = "quetzalcoatl"`；`export function apply(ctx: DshContext)`，其中 `DshContext` 是本包内手写的最小类型（字段与 dsh 0.2.2-rc.5 的 `.d.ts` 对齐，类型来源记入 README）。
- Consumes: `qz hook --host dsh`（stdin JSON，stdout JSON，4 秒超时）；`qz mcp --host dsh`（经 `ctx.mcpManager.register({ serverName: "quetzalcoatl", transport: "stdio", command: <qz 路径>, args: ["mcp","--host","dsh"] })`）。
- Fixes（必须包含）：section 时序改为 `agent/created` 或 `context()` 注册，保证首轮可见；子代理判断使用 `session.header.origin === 'subagent' || (delegationDepth ?? 0) > 0`；cwd 使用 `session.header.cwd`；`child.stdin.on('error', …)` 吞掉 EPIPE；`terminal_send` 的 `text` 参与守卫；不含 `{{…}}` 占位符。

- [ ] **Step 1：写测试。** `guard.test.ts`：`qz hook` 在 shell 命令中被拒；`terminal_send` 的 `text: "qz.exe mcp"` 被拒；子代理不注册 hooks。`hook.test.ts`：守护不可达时返回 `null`；2 MB 输入且子进程立即退出不抛 EPIPE；超时 4 秒返回 `null`。
- [ ] **Step 2：确认红灯。** `cd packages/harness-enhancers/dsh-bundle && npm test`（先 `npm install` 安装 `typescript` 与 `@types/node` devDependencies），期望测试文件缺失或断言失败。
- [ ] **Step 3：实现。** 按 Interfaces 与 Fixes 实现。
- [ ] **Step 4：真实 dsh 装载验证（Linux，本机可跑）。** `npm pack`（生成 `.tgz`）→ 在临时 `DSH_HOME` 运行 `npx --yes @deepseek-ai/dsh@0.2.2-rc.5 plugin --profile t add <tgz>` → `npx @deepseek-ai/dsh --profile t --dump-config`，输出必须包含 `quetzalcoatl` 层。把两条命令的输出粘贴为证据。
- [ ] **Step 5：`npm pack --dry-run` 白名单检查。** 输出不得包含 `src/`、`test/`，`package.json` 不得含 `scripts.install|postinstall|prepare`。
- [ ] **Step 6：提交。**

---

### Task T5：`qz connect` 改造与旧补丁迁移

**Files:**
- Modify: `crates/quetzalcoatl-daemon/src/host_connect_dsh.rs`（删除模板写入与 `cordis.patch.yml` 块逻辑；改为调用 `dsh plugin --profile <p> add/remove`；读取 `profiles/<p>/package.json` 的 `dsh.profile.bundles`；`dsh_home_dir` 支持 `USERPROFILE`；Windows 的 `dsh.cmd` 通过 `cmd /c` 调用）
- Modify: `crates/quetzalcoatl-daemon/src/bin/qz.rs`（`locate_dsh_target`、`run_connect` 的 dsh 分支、`--profile` 参数、`run_doctor` 新检查项；旧补丁迁移：删除 `# >>> quetzalcoatl` 块与 `hosts/dsh/plugin`）
- Modify: `crates/quetzalcoatl-daemon/src/sea_governance.rs`（约 1371–1376 行 `dsh_local_state`，语义改为“bundle 已列入 profile”）
- Modify: `crates/quetzalcoatl-daemon/tests/e2e_host_attach.rs`（约 1390–1482 行 dsh 用例与 `DSH_DRIVER`，约 88–99 行假 dsh 增加 `plugin --profile` 与 `--dump-config` 响应）
- Modify: `scripts/install.sh`（约 609–620 与 735–739 行：卸载时在删除 `qz` 之前执行 `qz connect --undo`，且不依赖 dsh 是否仍存在）
- Delete: `packages/harness-enhancers/dsh-plugin/`

**Interfaces:**
- Consumes: T4 的包名 `@quetzalcoatl/dsh-bundle`，T2 的 `Receipt` 结构（写入 `QUETZALCOATL_HOME/install/receipt.json` 的 `dsh_profile` 字段）。
- Produces: `fn install_bundle(dsh: &Path, profile: &str, spec: &str, deadline: Duration) -> Result<(), ConnectError>`；`fn remove_bundle(dsh: &Path, profile: &str, name: &str, deadline: Duration) -> Result<(), ConnectError>`；`fn list_bundles(profile_dir: &Path) -> Result<Vec<String>, ConnectError>`。

- [ ] **Step 1：写测试（替换旧单元测试）。** `connect_adds_bundle_via_dsh_plugin`：假 dsh 记录收到的参数为 `plugin --profile test add <spec>`；`undo_removes_bundle_and_keeps_user_patch_untouched`：用户自己的 `cordis.patch.yml` 逐字节不变；`migration_strips_old_home_patch_block_once`；`dsh_home_uses_userprofile_when_home_missing`。
- [ ] **Step 2：确认红灯。** `cargo test -p quetzalcoatl-daemon --test e2e_host_attach dsh`。
- [ ] **Step 3：实现。**
- [ ] **Step 4：门禁。** 全工作区门禁。
- [ ] **Step 5：真实 dsh 验证（Linux）。** 在临时目录用 `@deepseek-ai/dsh@0.2.2-rc.5` 运行 `qz connect --host dsh` 后，执行 `dsh --profile … --dump-config`，粘贴输出；执行 `qz connect --undo`，确认 `profiles/<p>/package.json` 不再列出该 bundle。
- [ ] **Step 6：提交。**

---

### Task T6：发布流水线与资产

**Files:**
- Modify: `.github/workflows/release.yml`（新增 `windows-x64`、`windows-arm64` 任务；资产断言列表加入 Windows 资产；smoke test 增加 Windows 分支的说明；dsh bundle 的 `.tgz` 与平台子包 tarball 进入 `dist/`）
- Modify: `scripts/gen-sums.sh`（允许的资产前缀保持 `quetzalcoatl-`；新增 `.exe`、`.zip`、`.tgz`、`.nupkg`、`.json` 的白名单）
- Modify: `scripts/check-release-key.sh`（无改动，仅确认）
- Modify: `Cargo.toml`（`version = "2.1.0"`）与 `CHANGELOG.md`（新增 `## 2.1.0` 小节）
- Modify: `surfaces/web/package.json`、`website/package.json`（版本字段同步为 2.1.0，仅作一致性）
- Modify: `website/shared/releases.ts`（`isAllowedAsset`、`PLATFORM_ASSET_RE` 允许 `windows-x64` 的 `.exe`、`-full.nupkg`、`.zip`，以及 `.tgz`；`PLATFORMS` 的 `windows-arm64` 仅当资产存在时出现）
- Modify: `website/worker/index.ts`（`isAllowedAsset` 与 `/dl/` 路由同步）
- Modify: `website/worker/worker.test.ts`、`website/shared/releases.test.ts`（覆盖新资产名）

**Interfaces:**
- Produces 资产清单（`dist/`）：`quetzalcoatl-2.1.0-linux-x64.tar.gz`、`…-linux-arm64.tar.gz`、`…-hub-linux-x64`、`…-hub-linux-arm64`、`…-linux-desktop-x64.tar.gz`、`…-web.tar.gz`、`…-windows-x64-Setup.exe`、`…-windows-x64.zip`、`…-windows-x64-full.nupkg`、`…-windows-arm64-Setup.exe`、`…-windows-arm64.zip`、`…-dsh-bundle.tgz`、`SHA256SUMS`、`SHA256SUMS.sig`。
- `SHA256SUMS` 行格式不变。

- [ ] **Step 1：写测试。** `scripts/tests/gen_sums.test.sh` 增加：含 `.exe` 与 `.nupkg` 的 `dist/` 能签名与核对；`website/worker/worker.test.ts` 增加：`windows-x64-Setup.exe` 允许、`README.md` 拒绝。
- [ ] **Step 2：确认红灯。** `bash scripts/tests/gen_sums.test.sh` 与 `cd website && npx vitest run worker`。
- [ ] **Step 3：实现。**
- [ ] **Step 4：`workflow_dispatch` 演练。** 以 `version=2.1.0` 运行 `Release` 工作流（dry run，不创建 Release），`gh run watch` 直到全绿，下载 `release-bundle` artifact 并运行 `bash scripts/gen-sums.sh <dir> --check` 验证。
- [ ] **Step 5：arm64 Windows 验证。** 若 `windows-11-arm` 运行器可用，增加一个仅编译与 `qz.exe --version` 的任务；若不可用，在发布说明写明“arm64 Windows 仅交叉编译”。
- [ ] **Step 6：提交。**

---

### Task T7：文档与官网

**Files:**
- Modify: `README.md`（安装、平台状态表、2.0.0 边界段落 → 2.1.0；删除“Windows 只剩外壳”“不提供安装包”等失效陈述）
- Modify: `docs/RELEASE.md`（删除“Windows 不发二进制资产”“exe/msix 签名前不发布”；新增 Windows 资产行、Setup 验证、无签名风险说明；CI 矩阵新增 `windows-rust`、`windows-x64`、`windows-arm64`）
- Modify: `docs/ARCHITECTURE.md`（宿主插件一节改为 dsh bundle；新增安装核心一节）
- Modify: `docs/USER_SCENARIOS.md`（场景 01、02、04、23 的现状栏；附录 A 改为 2.1.0 发布后现状）
- Modify: `docs/MIGRATION_V1_TO_V2.md`（如涉及 dsh 补丁迁移，补一段）
- Modify: `packages/harness-enhancers/dsh-bundle/README.md`（新建，安装两条路径，卸载语义）
- Delete: `packages/harness-enhancers/dsh-plugin/README.md`（随目录删除）
- Modify: `website/app/routes/docs/install/i18n.ts`（删除“目前有安装包的是 Linux”“Windows 只有源码”；新增 Windows 与 dsh 两条路径）
- Modify: `website/app/routes/download/route.tsx`、`website/app/routes/download/i18n.ts`（`Os` 类型加入 `windows`；`PACKAGED` 加入 `windows-x64`；显示 SmartScreen 提示）
- Modify: `website/app/i18n/core.ts`（`INSTALL_COMMAND` 保持 Linux bash，Windows 显示下载按钮）
- Modify: `website/app/routes/home/i18n.ts`（meta 描述）
- Modify: `website/app/routes/docs/release-signing/i18n.ts`（Windows 校验路径：`certutil -hashfile` 与 Ed25519 验签说明）
- Modify: `website/app/site.test.tsx`（更新断言：新的文案与路径；保留“不允许 `/windows` 路径页面”的约束，Windows 指引放在 install 页内）
- Modify: `website/app/lib/moved.json`（如需要）

- [ ] **Step 1：写测试。** `site.test.tsx` 增加 Windows 下载条目存在、SmartScreen 提示存在；`docs_links.test.sh` 通过。
- [ ] **Step 2：确认红灯。**
- [ ] **Step 3：实现与文档改写。** 逐条处理 `docs/superpowers/` 与 `docs/research/` 之外的所有失效陈述（用 `grep -rn "只有源码\|source-only\|不提供安装包\|只剩外壳\|没有安装包" --include=*.md --include=*.ts --include=*.tsx .` 找齐后逐条修改或删除）。
- [ ] **Step 4：门禁。** `cd website && npm run check`；`bash scripts/tests/docs_links.test.sh`；`cd surfaces/web && npm test`（若涉及）。
- [ ] **Step 5：提交。**

---

### Task T8：全量门禁、合并 main、推送、打 tag、发布、官网上线

**Files:** 无代码改动（发布动作）。

- [ ] **Step 1：全量门禁。** `cargo deny check licenses bans sources && cargo fmt --all -- --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace && bash scripts/tests/docs_links.test.sh && bash scripts/tests/install_verify_sig.test.sh && bash scripts/tests/gen_sums.test.sh`；`cd hub && CGO_ENABLED=0 go build ./cmd/quetzalcoatl-hub && go vet ./... && go test -race ./...`；`cd website && npm run check`。每条命令的退出码与尾部输出作为证据。
- [ ] **Step 2：推送分支，CI 全绿。** `git push -u origin feat/dsh-full-distribution`；`gh run watch`，所有 job 绿色。
- [ ] **Step 3：合并 main。** `git checkout main && git pull --ff-only && git merge --no-ff feat/dsh-full-distribution -m "合并 dsh 完整分发与 Windows 安装链路"`；`git push origin main`；等待 main 的 CI 全绿。
- [ ] **Step 4：打签名 tag 并发布。** 所有者授权已覆盖。`git tag -a v2.1.0 -m "Quetzalcoatl 2.1.0"`（无 GPG 时用注解 tag）；`git push origin v2.1.0`；`gh run watch` 直到 Release 工作流全绿；`gh release view v2.1.0 --json assets` 列出全部资产。
- [ ] **Step 5：独立验签。** 按 `docs/RELEASE.md` 第 5 节下载 `SHA256SUMS`、`SHA256SUMS.sig` 与各资产，运行验签与哈希核对，粘贴输出。
- [ ] **Step 6：官网上线。** `cd website && npm run build && npx wrangler deploy`；`curl -s https://quetzal.plutokeating.beer/api/releases/latest | head -c 800`，确认返回 `v2.1.0` 与 Windows 资产；`curl -sI https://quetzal.plutokeating.beer/install` 返回 200。
- [ ] **Step 7：本地工作区清理。** `git status -s` 为空；删除本计划产生的 `/tmp/opencode` 临时产物（仓库外，不入库）。

---

### Task T9：上线后验证与阻塞项清单

**Files:** `docs/superpowers/plans/2026-12-01-dsh-full-distribution.progress.md`（最终证据与阻塞项）。

- [ ] **Step 1：Linux 真机验证。** 在本机（Linux）执行 `curl -fsSL https://quetzal.plutokeating.beer/install | bash`（沙箱 HOME 中），确认 `qz --version` 为 2.1.0，`qz connect` 对 dsh 的 bundle 行生效。
- [ ] **Step 2：Windows 验证（CI 证据）。** 引用 T3 与 T6 的 CI 运行结果，列出 Setup 安装、计划任务注册、`qz --version` 的日志片段。
- [ ] **Step 3：阻塞项写入 progress 文件并在最终回复中列出。** 至少包括：npm 发布凭据；macOS Developer ID 与公证；真机 Windows（非 CI）的 SmartScreen 实测；DeepSeek 账号下 dsh 真实模型端到端；Windows 沙箱启动器的来源与安装方式。
- [ ] **Step 4：`git status -s` 为空，`main` 与 `origin/main` 一致。**
