# 统一安装与原生托盘实施计划

> **For agentic workers:** 按任务顺序执行；每个任务先写失败测试，再实现，再跑门禁。复选框追踪。

**Goal:** 所有安装入口都登记并启动守护进程，Windows 与 Linux 都有原生托盘，官网不再出现平台或 dsh 用户的体验分叉。

**Architecture:** 新增 Rust 二进制 `quetzalcoatl-tray`。Linux 用 `ksni` 的 StatusNotifierItem，Windows 用 `native-windows-gui` 的 Win32 封装；公共模块只负责状态与菜单动作。安装核心负责自启，`qz install` 是统一登记入口。

**Tech Stack:** Rust 1.99.1、ksni、native-windows-gui、systemd user unit、Windows Task Scheduler、ImageMagick（仅生成图标）、TypeScript。

**Spec:** `docs/superpowers/specs/2026-12-01-unified-daemon-tray-design.md`

## Global Constraints

- 禁止 unsafe、unwrap/expect/panic/todo；Apache-2.0 工作区依赖许可证检查必须通过。
- 托盘不是脊柱持有者；只调用 `qz` 或现有 IPC。
- 无桌面会话时托盘跳过，不影响守护进程。
- 版本统一为 2.1.4，Cargo.lock 同步；发布与官网仍走 CI 与签名门禁。

## Review Focus

1. 无 DBus 或桌面会话：托盘不得崩溃循环（model 测试 + Linux 无头构建）。
2. 守护进程不在：托盘仍可启动并显示未运行（model 状态测试）。
3. 退出托盘：只退出托盘，不停止守护进程（动作映射测试）。
4. Windows 控制台：托盘操作不得弹出黑窗（`CREATE_NO_WINDOW`）。
5. 数据安全：卸载只移除自启与接入，保留数据（现有安装测试）。

### Task 1：安装核心统一自启

**Files:**
- Modify: `crates/quetzalcoatl-install/src/autostart.rs`
- Create: `crates/quetzalcoatl-install/src/systemd.rs`
- Modify: `crates/quetzalcoatl-daemon/src/bin/qz.rs`
- Test: `crates/quetzalcoatl-install/tests/manifest_and_receipt.rs`、`crates/quetzalcoatl-daemon/tests/qz_install_receipt.rs`

**Interfaces:**
- Produces: `pub fn install_linux_user_service(home_config: &Path, qz_home: &Path, daemon: &Path, tray: Option<&Path>) -> Result<(), InstallError>`；写入 `systemd/user/quetzalcoatld.service`，存在桌面会话时写 `quetzalcoatl-tray.service`，`systemctl --user daemon-reload` 与 `enable --now`。
- Produces: `pub fn remove_linux_user_service(home_config: &Path) -> Result<(), InstallError>`。
- `qz install` 在所有平台调用登记并启动；`--daemon` 必填，`--tray <path>` 可选。

- [ ] Step 1：写测试，断言 unit 文件含 `ExecStart=<daemon>`、`Restart=on-failure`、`WantedBy=default.target`，路径含空格时正确转义；无 DBus 时不调用 systemctl，unit 仍写入。
- [ ] Step 2：运行确认红灯。
- [ ] Step 3：实现，并让 `qz install` 在 Windows 与 Linux 都调用。
- [ ] Step 4：跑 `cargo test -p quetzalcoatl-install -p quetzalcoatl-daemon --test qz_install_receipt`。
- [ ] Step 5：提交。

### Task 2：原生托盘进程与图标

**Files:**
- Create: `crates/quetzalcoatl-tray/Cargo.toml`
- Create: `crates/quetzalcoatl-tray/src/main.rs`、`model.rs`、`linux.rs`、`windows.rs`
- Create: `crates/quetzalcoatl-tray/resources/quetzalcoatl-32.png`、`quetzalcoatl-64.png`、`quetzalcoatl.ico`
- Modify: `Cargo.toml`

**Interfaces:**
- `enum TrayAction { OpenGovernance, StartDaemon, StopDaemon, QuitTray }`
- `fn status_text(daemon_online: bool) -> String`
- `fn run_qz(qz: &Path, args: &[&str]) -> Result<(), String>`，Windows 使用 `CREATE_NO_WINDOW`。
- Linux 实现 `ksni::blocking::Tray`，菜单包含状态、打开治理面、启动、停止、退出；`activate` 打开治理面。
- Windows 实现原生托盘，左键打开治理面，右键菜单相同；`#![windows_subsystem = "windows"]`。
- 没有桌面会话时打印一行并正常退出；`QUETZALCOATL_TRAY_NO_UI=1` 用于 CI 自检。

- [ ] Step 1：先写状态文字、动作映射、无 UI 模式的测试。
- [ ] Step 2：生成图标（`magick surfaces/linux/resources/org.quetzalcoatl.Desktop.svg -resize 32x32 ...`，ICO 含 16/24/32/48/64/128）。
- [ ] Step 3：实现 Linux 与 Windows 原生托盘。
- [ ] Step 4：跑 `cargo test -p quetzalcoatl-tray`、`cargo clippy -p quetzalcoatl-tray --all-targets -- -D warnings`；CI 的 windows-rust 增加该 crate 的构建。
- [ ] Step 5：提交。

### Task 3：发布、官网与验收

**Files:**
- Modify: `.github/workflows/release.yml`、`.github/workflows/ci.yml`
- Modify: `scripts/install.sh`
- Modify: `website/app/routes/docs/install/i18n.ts`、`website/app/routes/docs/connect/i18n.ts`、`website/app/routes/home/i18n.ts`
- Modify: `README.md`、`docs/RELEASE.md`、`docs/ARCHITECTURE.md`、`docs/USER_SCENARIOS.md`
- Modify: `CHANGELOG.md`

**Interfaces:** 所有平台资产包含 `qz`、`quetzalcoatld`、`quetzalcoatl-sandbox-exec`、`quetzalcoatl-tray`；官网统一写“安装后守护进程已启动，托盘里有图标”。

- [ ] Step 1：把安装文档中“Linux 需要自己启动”“只装适配包”的分叉改为统一体验；macOS 未发布的事实单独保留。
- [ ] Step 2：发布流水线把托盘打进所有包，Windows 钩子登记托盘任务，Linux 安装脚本登记托盘服务。
- [ ] Step 3：官网 `npm run check`，本地与 CI 全门禁。
- [ ] Step 4：合并 main、推送、打 `v2.1.4`、发布、独立验签、Linux 安装验证、官网部署与线上核对。
- [ ] Step 5：工作区干净；记录仍需真机的 Windows/Linux 托盘点击验收。
