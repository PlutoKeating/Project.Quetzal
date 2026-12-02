# Linux 治理面（`surfaces/linux`）

`quetzalcoatl-desktop` 是 GleanIt 在 Linux 上的原生治理面：GTK4 + 动态链接 `libadwaita-1`。
它只做治理，不做聊天：没有对话输入框，也没有自建 agent 循环。

## 1. 九页

| 页 | 回答 |
| --- | --- |
| 总览 | 他在不在、在哪些宿主里、有没有事等你 |
| 他 | 核心价值、性情、最近变化与独处时 |
| 我 | 他记下的偏好与事实 |
| 我们 | 共同承诺与迎合刻度 |
| 往事 | 搜索、看来历、改、不主动提、抹除 |
| 底线 | 写短句并输口令签署 |
| 宿主 | Claude Code / Codex / OpenCode / DeepSeek Harness 四项接入检查 |
| 设备 | 本机与其它设备、同步状态、吊销 |
| 记录 | 按时间看每次写入 |

页、动作与状态与 Web 治理面同构；视觉 token 来自 `packages/design-system`。

标题栏的「晨光主题」改变本进程所有窗口（含 GTK 托盘菜单与对话框），选择保存在桌面外观配置中。独立 StatusNotifier 项的菜单由系统面板绘制。

## 2. 数据路径

- 只经本机认证 IPC 调用守护进程的 `sea_*` 方法，绝不直接打开 `spine.sqlite`。
- 守护进程在线时是薄客户端；离线时保留上次内容并停用写动作。
- 窗口尺寸、最大化状态与上次停留页写在 `$XDG_CONFIG_HOME/quetzalcoatl-desktop/desktop.json`；
  位置交给 Wayland/合成器，客户端不指定绝对坐标。

## 3. 安装、构建与运行

官方 Linux 安装器（install）会把桌面端放到 `~/.local/bin`，并写入 `.desktop` 桌面入口。
系统依赖：GTK 4.14+、动态链接 `libadwaita-1`（LGPL-2.1）。

```bash
cargo build -p quetzalcoatl-desktop --release
cargo install --path surfaces/linux --locked   # 可选：安装到 ~/.cargo/bin
./target/release/quetzalcoatl-desktop
```

九页快捷键：`Ctrl+1` 到 `Ctrl+9` 切换页面，`Ctrl+R` 重读。

无头自检：

```bash
xvfb-run -a ./target/release/quetzalcoatl-desktop --self-test --home /tmp/qz-linux-smoke
```

## 4. 无障碍

- 原生控件带 `GtkAccessible` 标签；颜色之外总有文字。
- 抹除与吊销需要再次确认，并写明不可恢复。
- 320px 窄窗与 200% 字号不裁切；键盘可达。
- 屏幕阅读器实机走查（Orca/AT-SPI）仍待执行，见 `docs/ACCESSIBILITY_CHECKLIST.md`。

## 5. 测试

```bash
xvfb-run -a cargo test -p quetzalcoatl-desktop
```

覆盖 ELF 动态链接合规（`libadwaita-1` 必须动态链接以满足 LGPL-2.1）与无头 UI 契约。
