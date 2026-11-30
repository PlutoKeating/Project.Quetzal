# dsh 安装与使用体验（协调者补充笔记，截至 2026-12-01）

说明：原定的 `dsh_install_ux` 调研子任务因额度上限中断、未产出完整笔记。本文件由协调者补做，只记录已在检索结果中实际看到的来源；未直接在 Windows 上跑通任何一条路径。

## 1. 宿主本身的两种形态（一手/官方）

- **桌面版**：官方页面 deepseek.com/en/harness 提供 "Download Desktop"；Windows 64 位安装包文件名为 `dsh-latest-windows-x64.exe`，下载域名 download.deepseek.com。来源：二手测评 gwarket.com（2026-11-25），需以官方页面为准。
- **npx 形态**：`npx @deepseek-ai/dsh web` 启动 Web UI（默认 127.0.0.1:3080），要求 Node.js（npm 包标注 24.9.0 及以上）。来源：github.com/deepseek-ai/deepseek-harness README（官方）。
- **从源码**：git clone、pnpm install、pnpm run build、pnpm dsh web。来源：官方 README。

## 2. 插件安装的三个入口（一手 + 二手）

1. **桌面版设置页**：Settings → Plugins，搜索包名后点 Install，部分插件需重启。来源：qiniu 教程（2026-10-27，二手），描述与 Plugins 页面一致。
2. **命令行**：`dsh plugin --profile <name> add <npm包 | github:owner/repo | 本地路径 | .tgz>`；安装后要重启 dsh。官方 `publish.md` 与 `plugin-market.md` 给出该命令的语义（转发给 profile 目录中的 pnpm，并按 `dsh.bundle` 把包追加到 `dsh.profile.bundles`）。
3. **本地/离线**：`dsh plugin --profile <name> add ./some-plugin` 或 `.tgz`，跳过 git 构建脚本审批。来源：官方文档与二手教程一致。

关键约束（官方与二手一致）：
- 桌面版与 Web 版使用不同 profile（桌面版为 `$DSH_HOME/profiles/desktop`，Web 为 `web`）；命令行管理桌面版插件前需要完全退出桌面应用，否则可能进程锁冲突（来源：qiniu 教程，二手，需官方复核）。
- `dsh plugin add` 不带 `--profile` 会报错且不安装（来源：dsh-plugins-store README，社区）。
- git 来源的插件若含 prepare 构建脚本，pnpm 10+ 需要在 profile 的 `pnpm-workspace.yaml` 的 `allowBuilds` 中显式允许（官方 publish.md），这是代码执行授权，不是普通确认。
- 桌面版 Windows 环境中，全局 `dsh` 命令要求 PATH 正确，路径非 ASCII 可能被截断（来源：dsh-plugin.org 教程，社区）。

## 3. 社区市场与发现机制（二手，需谨慎）

- 官方 `plugin-market.md` 声明：DSH 本身不提供索引源；索引为第三方托管的静态 JSON（format: 1），DSH 只校验格式，不验证内容。
- 社区有 dshmarket、dsh-plugin.org、dsh-market 等第三方市场或目录，均声明不代表官方背书。
- 社区约定：GitHub 仓库打 `dsh-plugin` topic 便于发现（官方 README 也建议）。

## 4. 对本项目的含义

- 小白路径可以是：安装官方桌面版 → Settings → Plugins 搜索本项目的 bundle 包名 → Install → 重启。该路径不需要命令行，但依赖桌面版的 Plugins 页面已存在且 bundle 包可从 npm 或 GitHub 获取。
- 若 bundle 包内 **不含** 需要构建的 TS 产物，并且 native 载荷通过 npm 平台子包（`os`/`cpu` 约束的 optionalDependencies）分发，则安装过程不需要 postinstall 脚本，也就不会触发 pnpm 的 allowBuilds 审批。这是设计上应优先满足的条件。
- 若 bundle 依赖 git 来源或 prepare 脚本，小白会遇到 allowBuilds 报错，需要避免。
- 未验证项：桌面版 Plugins 页面对 optionalDependencies 平台子包的解析行为；Windows 上 pnpm 对大体积 native 子包的下载与缓存行为；桌面版升级时 profile 是否保留。这些都需要真机验证。
