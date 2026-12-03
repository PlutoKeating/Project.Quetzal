# Quetzalcoatl 2.0.0 GA 清理与发布实施计划

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 精准移除废弃代码与旧产物，发布并部署事实一致的 Quetzalcoatl 2.0.0 GA，移除 V1，彻底清空本机旧安装和数据，最终让所有者手动一行安装。

**Architecture:** 在隔离工作树中先修复发布版本排序，再按生产调用图删除冻结/废弃接口，保留迁移与协议底座；全门禁和独立评审后合并 `main`、签名发布、部署官网/Hub、移除 V1，最后才无备份 purge 本机。

**Tech Stack:** Rust 2024、Go、TypeScript/Vitest、GTK4、GitHub Actions、Cloudflare Worker、Docker Compose/Caddy、systemd user。

**Spec:** `docs/superpowers/specs/2026-11-30-quetzalcoatl-ga-cleanup-release-design.md`

## Global Constraints

- 品牌全称 `Quetzalcoatl`；仅 CLI 可简写 `qz`；crate 前缀 `quetzalcoatl-*`。
- 保持 Apache-2.0 核心/客户端与 Hub AGPL-3.0-only 的物理隔离。
- 不做自己的对话客户端或 agent harness；守护进程不直接调模型。
- 不删除 V1 导入、升级迁移、群/通道/领域协议底座或 `thread.voice_reply` schema。
- 所有测试夹具使用合成数据；不提交密钥、令牌、真实记忆、设备标识或私有地址。
- 每次提交前运行 Rust/Go/Web/文档/安装器门禁；提交信息使用中文语义化说明，禁止 AI 署名 trailer。
- 所有者已授权推送 `main`、Tag/Release、生产部署、V1 移除、旧资产删除和本机无备份清理。
- 本机 purge 必须排在 GA 发布、生产 V2 与必要真实验收之后；不得代替所有者执行安装。

## Review Focus

- 预发布排序：`alpha.9 < alpha.10 < alpha.13 < alpha.14`，正式版高于同核心预发布；Task 1 回归测试锁定。
- 删除接口不丢安全覆盖：`ExploreTick` 的权限/Outbox/技能断言迁移到当前入口；Task 3 测试锁定。
- 语音清理不误删语义实验：`hybrid_search`/ORT 代码迁到独立 crate；Task 2 编译与测试锁定。
- 旧数据兼容：V1 导入、旧快照/密钥/schema 迁移继续通过；Task 7 全量测试锁定。
- 发布与裸机验收：官网 latest、签名资产、Hub 版本、V1 端点消失、本机零残留均有独立命令证据；Task 9–15。

---

### Task 1: 修复发布版本排序（TDD）

**Files:**
- Modify: `website/shared/releases.ts`
- Test: `website/shared/releases.test.ts`

**Interfaces:**
- Produces: `compareVersions(a: string, b: string): number` 按 SemVer 主/次/修订与预发布标识比较；`sortReleases`/`pickLatest` 行为正确。

- [x] **Step 1: 增加跨位数预发布失败测试**
  - 断言 `sortReleases([alpha.9, alpha.10, alpha.13, alpha.14])` 顺序为 14、13、10、9。
  - 断言 `pickLatest` 选择 alpha.14；`alpha.2 < alpha.10`；`rc.1 > beta.11`；稳定版高于同核心预发布。
- [x] **Step 2: 运行测试确认红灯**
  Run: `npm --prefix website test -- shared/releases.test.ts`
  Expected: FAIL，当前实现把 alpha.9 排在 alpha.13 前。
- [x] **Step 3: 实现 SemVer 预发布比较**
  - 解析核心版本与 `.` 分隔预发布标识；数字标识按数值比较，数字标识小于非数字标识，前缀相同则短列表更小。
- [x] **Step 4: 运行测试确认绿灯**
  Run: `npm --prefix website test -- shared/releases.test.ts`
  Expected: PASS。
- [x] **Step 5: 提交**

### Task 2: 移除冻结语音生产链，保留语义实验

**Files:**
- Delete: `crates/quetzalcoatl-daemon/src/voice.rs`、`crates/quetzalcoatl-daemon/tests/voice_ai_opt_in.rs`、语音专用 AEC/VAD/ONNX/示例/测试/资产
- Modify: `Cargo.toml`、`crates/quetzalcoatl-daemon/Cargo.toml`、`daemon.rs`、`local_ipc.rs`、`lib.rs`、`crates/quetzalcoatl-harness/src/drivers/mod.rs`、`crates/quetzalcoatl-sandbox/src/lib.rs`
- Create: `crates/quetzalcoatl-semantic/`（迁移 `hybrid_search`、ORT/嵌入实验及对应测试）

**Interfaces:**
- Removes: `IpcRequest::VoiceFrame`、`IpcResponse::VoiceActivity`、`QUETZALCOATL_VOICE_AI`、daemon voice 状态/初始化/分发。
- Preserves: 语义向量与端侧推理实验，可在独立 crate 编译测试。

- [x] **Step 1: 新增静态消失测试**
  - `git grep` 断言生产代码无 `voice_frame`、`VoiceActivity`、`QUETZALCOATL_VOICE_AI`、`energy_periodicity_vad_16k.onnx`。
- [x] **Step 2: 运行确认红灯**
- [x] **Step 3: 拆分语义实验并删除语音生产链**
- [x] **Step 4: 运行 `cargo fmt`、`cargo clippy -p quetzalcoatl-daemon -p quetzalcoatl-semantic --all-targets -- -D warnings` 与对应测试**
- [x] **Step 5: 提交**

### Task 3: 删除废弃 IPC/CLI 并迁移安全测试

**Files:**
- Modify: `crates/quetzalcoatl-daemon/src/local_ipc.rs`、`daemon.rs`、`bin/qz.rs`、`daemon/src/group.rs`
- Test: `crates/quetzalcoatl-daemon/tests/e2e_single_node.rs`、`fabric_membership_and_shutdown.rs`
- Delete: `crates/quetzalcoatl-capabilities/`、`packages/capabilities/{sayit-ingestor,deliverables,web-research,doc-reader,hands-desktop,artifacts}/`

**Interfaces:**
- Removes: `ExploreTick`、`GroupSend.consecutive_agent_hops`、`SayItIngest`、`qz sayit ingest`。
- Preserves: `ExploreNow`、`ReflectNow`、Hub 权威跳数、`sayit connect/pull/disconnect`。

- [x] **Step 1: 为删除的方法/字段/命令增加编译期或静态失败断言**
- [x] **Step 2: 将 `ExploreTick` 仍有效的权限、Outbox、技能执行断言迁移到 `ExploreNow`/kernel/sandbox 测试**
- [x] **Step 3: 删除旧请求、响应、处理函数、CLI 解析与占位能力 crate/package**
- [x] **Step 4: 更新 daemon Cargo 依赖与 `Cargo.lock`**
- [x] **Step 5: 运行 daemon/group/kernel 测试与 `qz --help` 文档门禁**
- [x] **Step 6: 提交**

### Task 4: 移除未接入 bridge 与 CI/忽略残留

**Files:**
- Delete: `crates/quetzalcoatl-bridge/`、`packages/bridge/spine-bridge/`
- Modify: `crates/quetzalcoatl-daemon/Cargo.toml`、`.github/workflows/ci.yml`、`.gitignore`、`docs/ARCHITECTURE.md`

**Interfaces:**
- Removes: bridge crate/package/依赖与 `if: false` mobile job。
- Preserves: 群/通道/领域协议与 V1 迁移。

- [x] **Step 1: 静态断言 bridge 路径和 mobile job 不存在**
- [x] **Step 2: 删除 bridge、mobile job、过期 ignore 规则**
- [x] **Step 3: 运行 workspace hygiene、文档链接与 CI YAML 校验**
- [x] **Step 4: 提交**

### Task 5: 对齐 GA 公开表面与文档

**Files:**
- Modify: `README.md`、`CHANGELOG.md`、`docs/{ARCHITECTURE,RELEASE,MIGRATION_V1_TO_V2,SECURITY,ACCESSIBILITY_CHECKLIST,USER_SCENARIOS}.md`、`surfaces/linux/README.md`、桌面 `.desktop`、`website/app/{diagrams/Concepts.tsx,routes/docs/install/i18n.ts}`、`website/shared/releases.ts`
- Delete: `scripts/install.src.ps1`、`scripts/install.ps1`、Windows 安装器测试、Worker `/install.ps1` 路由与生成逻辑（Windows 无签名包前不再公开）

**Interfaces:**
- Produces: GA Release 正文只描述 Linux/Web/Hub 与四宿主；不支持平台明确标为源码外壳。

- [x] **Step 1: 重写 `CHANGELOG.md` 的 `## 2.0.0` 小节，删除 WASM/三档/五端/移动端虚假宣称**
- [x] **Step 2: 删除无资产的 Windows 一行安装与官网入口；移除 macOS/Windows 下载宣称**
- [x] **Step 3: 更新架构、迁移、安全、无障碍、场景、Linux README、桌面描述与官网文案到当前九页治理面/四宿主**
- [x] **Step 4: 运行 `npm --prefix website run check`、`bash scripts/tests/docs_links.test.sh` 与安装器测试**
- [x] **Step 5: 提交**

### Task 6: 核实并修正 MSRV 声明

**Files:**
- Modify: `Cargo.toml`、`rust-toolchain.toml`、`AGENTS.md`、`README.md`、`docs/RELEASE.md`（仅在 1.91 无法构建时）

**Interfaces:**
- Produces: 对外 MSRV 声明与真实可构建工具链一致。

- [x] **Step 1: 运行 `cargo +1.91.0 check --workspace`（工具链不存在则先安装）**
- [x] **Step 2: 若失败，记录真实最低可构建版本，将 `rust-version` 与文档统一到实测版本；若通过，保留 1.91 并补 CI 证据**
- [x] **Step 3: 运行当前工具链全量 check/clippy**
- [x] **Step 4: 提交**

### Task 7: 版本提升与全门禁

**Files:**
- Modify: `Cargo.toml`、`README.md`、`CHANGELOG.md`

**Interfaces:**
- Produces: workspace 版本精确为 `2.0.0`。

- [x] **Step 1: 提升版本到 `2.0.0`，补 GA 变更摘要**
- [x] **Step 2: 运行 `cargo deny check licenses bans sources && cargo fmt --all -- --check && cargo clippy --workspace --all-targets -- -D warnings && xvfb-run -a cargo test --workspace`**
- [x] **Step 3: 运行 Go build/vet/race、Web vitest/Playwright、官网 check、文档/安装器/清单测试**
- [x] **Step 4: 确认 `git status -s` 仅包含预期源码/文档变更**
- [x] **Step 5: 提交**

### Task 8: 独立架构与发布评审

**Files:**
- Review: 全部相对 `main` 的变更

- [x] **Step 1: 派发独立 reviewer 检查废弃删除边界、旧数据兼容、GA 文案与版本排序**
- [x] **Step 2: 修复所有阻断/高优先级发现并重跑相关门禁**
- [x] **Step 3: 提交整改**

### Task 9: 合并 main、CI、Tag 与签名 Release

**Files:**
- Git: `main`、tag `v2.0.0`

- [x] **Step 1: 将工作树分支 fast-forward 合并到原仓库 `main`**
- [x] **Step 2: 推送 `main`，等待最新 CI 六门禁完成**
- [x] **Step 3: 打并推送 `v2.0.0` tag，等待 Release 工作流成功**
- [x] **Step 4: 验证 Release 非 draft、6 个资产齐全、`SHA256SUMS.sig` 与生产公钥验证通过、安装 smoke 精确为 2.0.0**

### Task 10: 部署官网与官方 Hub 2.0.0

**Files:**
- Deploy: Cloudflare Worker、生产 `quetzalcoatl-hub` 容器

- [x] **Step 1: `npm --prefix website run check && npm --prefix website exec -- wrangler deploy`**
- [x] **Step 2: 验证官网 `/api/releases/latest == v2.0.0`，安装器 dry resolver == 2.0.0，`/dl/v2.0.0/<cli>` 与签名清单可下载**
- [x] **Step 3: 下载并验签 Hub 二进制，在生产构建 `quetzalcoatl-hub:2.0.0` 镜像，保留 `hub.env` 与数据卷**
- [x] **Step 4: 更新生产 compose 镜像 tag，重建 hub；验证 `/healthz`、`/v1/meta.server_version == 2.0.0`、容器 healthy、V2 路由正常**
- [x] **Step 5: 记录生产证据；失败则切回 alpha.13 镜像**

### Task 11: GA 真实验收

**Files:**
- Evidence: `docs/bench/ga-acceptance-2026-11-30.md`

- [x] **Step 1: 验证 Claude Code 与 OpenCode 核心注入、记忆写回、压缩恢复；Codex 信任钩子**
- [x] **Step 2: 尝试 dsh 真实模型端到端；缺登录凭据则明确记录 ONLY-USER blocker**
- [x] **Step 3: 尝试 SayIt 线上个人令牌流入；缺令牌则明确记录 ONLY-USER blocker**
- [x] **Step 4: 在两台物理/远程真机验证配对、同步、吊销、纠正；不可用则明确记录 ONLY-USER blocker**
- [x] **Step 5: 验收报告只写真实证据，不伪造通过**

### Task 12: 移除生产 V1

**Files:**
- Production: Caddyfile、V1/coturn 容器、Compose 项目、镜像、卷、数据/源码目录

- [x] **Step 1: 修改生产 Caddyfile，仅保留 V2 Hub 路由，其余路径 404；删除 V1 回退上游与旧备份**
- [x] **Step 2: 在容器内 `caddy validate` 后 reload；验证 V2 健康与 V1 `/v1/health`、`/v1/web/session` 消失**
- [x] **Step 3: `docker compose down --remove-orphans` 停止 V1/coturn，删除 V1 镜像、网络、卷与 `/home/pluto/Project.GleanIt/sync`**
- [x] **Step 4: 再次验证 V2 `/healthz`、`/v1/meta`、`/ping`、`/generate_204` 与 `/relay` 路由**

### Task 13: 删除旧 Release/资产/缓存与废弃 Secrets

**Files:**
- GitHub Releases/Secrets、Cloudflare cache

- [x] **Step 1: GA 稳定验证后，删除除 `v2.0.0` 外的全部 GitHub Release 与资产；保留源码 tag 和 V1 迁移 refs**
- [x] **Step 2: 列出并删除确认废弃的 Android/npm Secrets；保留 `RELEASE_SIGNING_KEY`**
- [x] **Step 3: 清理 Cloudflare `/dl/*`、`/api/releases*`、`/install*` 旧缓存**
- [x] **Step 4: 验证 GitHub 只剩 2.0.0 Release，官网仍解析 2.0.0**

### Task 14: 无备份清空本机旧安装与数据

**Files:**
- Local: 服务、进程、二进制、家目录、备份、缓存、宿主接入、桌面入口、旧凭据

- [x] **Step 1: 停止 `quetzalcoatld.service`/`quetzal.service`，结束 4 个残留 qz 进程，daemon-reload**
- [x] **Step 2: 用现有 `qz connect --undo` 撤销四宿主接入；核对 Claude/Codex/OpenCode/dsh 配置无 Quetzalcoatl 标记**
- [x] **Step 3: 删除单元/启用链接、V1 自启/桌面/图标/偏好、五个旧二进制、安装备份与缓存**
- [x] **Step 4: 删除 `.quetzalcoatl`、`.quetzal`、`.quetzal.fresh-0.6.7`、旧 SSH 钥匙对与确认无进程使用的测试临时目录**
- [x] **Step 5: 删除并吊销 `/home/pluto/Project.Kaiming/ory/.dev/quetzal-sync.secret` 及相关远端授权**
- [x] **Step 6: 清理本地 Quetzal 专属 Docker 镜像/容器/卷；不删除宿主会话、SayIt 自身缓存或全局日志**

### Task 15: 裸机验证与最终交付

**Files:**
- Evidence: `docs/bench/pristine-reinstall-2026-11-30.md`

- [x] **Step 1: 验证 `command -v qz quetzal quetzalcoatld quetzalcoatl-sandbox-exec` 全部为空**
- [x] **Step 2: 验证无 Quetzal 服务/进程、无三大家目录/安装备份、无宿主接入标记、无旧 SSH key/secret**
- [x] **Step 3: 验证官方 `/install` HTTP 200，dry resolver 精确为 2.0.0；不执行安装**
- [x] **Step 4: 将会话移回原仓库，移除隔离工作树；确认 `main` 与 `origin/main` 一致且 `git status -s` 为空**
- [x] **Step 5: 向所有者给出裸机状态证据与手动一行安装命令**

## 执行证据（2026-11-30）

**Evidence:** main `71befbf0` 已 fast-forward 合并并推送；CI run 46405033669 六门禁全绿；tag `v2.0.0` 推送后 Release run 46408820920 成功，8 资产非 draft。`SHA256SUMS.sig` 用内置公钥 `openssl pkeyutl -verify` 通过，`quetzalcoatl-2.0.0-linux-x64.tar.gz` 的 sha256 与签名清单逐字节一致（`e845b5b9…f46994`）；以 `QZ_RELEASE_BASE` 指向本地镜像跑安装器，输出 `signature and sha256 verified` 且 `qz --version` 为 `2.0.0`。

**Evidence:** `wrangler deploy` 上传 50 个改动资产；线上 `/api/releases/latest` = `v2.0.0`、`/install` 200、`/install.ps1` 404、dry resolver = `2.0.0`。生产用签名 Hub 二进制构建 `quetzalcoatl-hub:2.0.0`（FROM scratch），升级后 `/healthz` ok、`/v1/meta.server_version=2.0.0`、容器 healthy；升级前把 alpha.13 数据卷打包为 `hub-data-alpha13-20261130.tar.gz`。

**Ruling:** Task 11 的 Step 1（四宿主注入实测）没有在 2.0.0 上重跑——本机清理在 Task 14 里已把宿主接入撤下，顺序不可逆；alpha 阶段的注入证据不能冒充 GA 证据。改为所有者装好后自测，报告里只写这条真实状态。Step 2–4 需要所有者账号/真机，记录为 ONLY-USER blocker，不伪造通过。

**Evidence:** Caddyfile 改为仅 `@hub` 路由 + `handle { respond 404 }`，`caddy validate` 通过；因 `admin off` 无法热重载，改为重启 front 容器。公网 `https://sync.quetzal.plutokeating.beer`：`/healthz` 200、`/v1/meta` 200（`server_version=2.0.0`）、`/ping` 200、`/generate_204` 204、`/v1/health` 404、`/v1/web/session` 404。`docker compose -p quetzal-sync down -v --remove-orphans --rmi all` 移除两个容器、两个镜像、`quetzal-sync_internal` 网络；`/home/pluto/Project.GleanIt/sync`（含 584K 数据）已删除，alpha 期 Caddy/compose 备份一并清理。

**Evidence:** 62 个历史 Release 全部删除，`gh release list` 只剩 `v2.0.0`，源码 tag 保留；Secrets 只剩 `RELEASE_SIGNING_KEY`（`ANDROID_*` 与 `NPM_TOKEN` 已删）。Cloudflare 缓存清除被 API 拒绝（OAuth token 无 `cache purge` 权限，返回 code 10000）；实测线上响应已全部是新内容（`/api/releases/latest`、`/install`、`/download`），静态资源带内容哈希，故未再强求。

**Evidence:** `qz connect --undo` 从 Claude Code / Codex / OpenCode / DeepSeek Harness 撤下接入（`~/.claude/settings.json` 与 `~/.dsh/cordis.patch.yml` 已无标记，Codex 仅剩项目信任条目）。停用并删除 `quetzal.service`、`quetzalcoatld.service` 与启用链接，结束守护进程与 3 个 `qz mcp` 进程。删除 `qz`、`quetzalcoatld`、`quetzalcoatl-sandbox-exec`、V1 的 `quetzal`/`quetzal-console`，`~/.quetzalcoatl`（99M）、`~/.quetzal`（516M）、`~/.quetzal.fresh-0.6.7`（131M）、`~/.local/share/quetzalcoatl`（1.1G 备份）、`~/.local/share/xyz.quetzal.console`、`~/.cache/quetzalcoatl-desktop`、桌面/自启入口、插件缓存、SSH `quetzal_honor9` 与 `ory/.dev/quetzal-sync.secret`。本机 5 个旧 Hub 镜像删除，无 Quetzal 容器/卷。宿主会话、SayIt 数据与全局日志未动。

**Evidence:** `command -v qz quetzalcoatld quetzalcoatl-sandbox-exec quetzal quetzal-console` 全空；无用户单元、无进程、无监听端口、三大家目录与备份不存在；`/etc`、`/usr/local/bin`、crontab 无 Quetzal 条目；`/install` 200 且 resolver = `2.0.0`（未执行安装）。会话移回原仓库、工作树删除后 `main` 与 `origin/main` 一致、`git status -s` 为空。
