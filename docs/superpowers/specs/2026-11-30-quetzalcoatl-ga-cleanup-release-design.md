# Quetzalcoatl 2.0.0 GA：精准清理、发布与裸机重装设计

> 状态：所有者 2026-11-30 直接授权执行，不再逐项询问权限。
> 目标：清理确认废弃的代码/接口/产物，完成 2.0.0 正式发布与生产部署，移除 V1，彻底清空本机旧安装和数据，最后让所有者以普通用户身份手动执行官方一行安装。

## 1. 意图与成功标准

把当前 alpha.13 主线收敛为事实一致的 2.0.0 GA：

1. 官网默认安装解析到 `2.0.0`，不再出现 alpha.9/alpha.13 排序错误。
2. 确认废弃、冻结或未接入生产的代码、IPC、CLI、CI 残留和公开文案从源码与默认发布面移除。
3. GitHub 只保留新的 2.0.0 Release 与签名资产；旧 Release 资产全部删除。
4. 官网与官方 Hub 都上线 2.0.0；V1 同步服务、coturn、路由与数据彻底移除。
5. 本机不再存在 Quetzal/qz 程序、服务、家目录、备份、缓存、桌面入口、宿主接入或旧凭据；不代替所有者安装。
6. 所有变更合并到 `main` 并推送远程，工作区与工作树最终干净。

## 2. GA 产品边界

**本次 GA 范围**：Linux x64/arm64 CLI、Linux x64 GTK4 治理面、Web 治理面、Linux x64/arm64 Hub、Claude Code / Codex / OpenCode / DeepSeek Harness 接入、官方 Hub 多设备、SayIt 自动流入、笔记/对话/角色卡导入、后台反思与只读探索、洁净室委派验收、导出/恢复。

**明确不宣称交付**：iOS/Android、手机治理/推送、S10 群 IM 产品化、团队岗位托管、语音、本机语义向量、领域包完整运行时、Windows/macOS 安装包、全受众无障碍认证、第三方安全审计、SBOM/可复现构建。

macOS 与 Windows 仅保留源码与最小治理外壳，不作为 GA 安装平台；删除公开但无资产的 PowerShell 一行安装入口和不支持平台的下载宣称。

## 3. 精准清理边界

### 删除

- 冻结语音的 daemon 配置、IPC、实现、测试、ONNX 资产与生产环境注入。
- 仅测试可达的 `ExploreTick` 旧 IPC；有效安全断言迁移到当前 `ExploreNow`/kernel/sandbox 测试。
- `GroupSend.consecutive_agent_hops` 废弃客户端字段；保留 Hub 权威跳数与内部 floor control。
- 被 `sayit connect/pull` 取代的 `SayItIngest`、`qz sayit ingest` 与旧快照链。
- 五个占位能力包及整个仅服务它们的 `quetzalcoatl-capabilities` crate。
- 未接入生产的 `quetzalcoatl-bridge` 与 `spine-bridge` 声明包。
- `if: false` mobile CI job、已删除移动端/UniFFI/WASM 的 `.gitignore` 残留。
- 过期架构、迁移、无障碍、发布、Linux README、桌面描述、官网图示/安装文案中的虚假能力。

### 保留

- `qz import-v1`、V1 合成夹具、`v1-legacy` 与 `v1-final`：历史迁移唯一入口。
- 旧快照/密钥/事件/schema 升级分支：服务现有安装升级。
- 群组、通道、Webhook、领域包协议与 CLI 底座：属于“海”，不是死代码。
- `thread.voice_reply` 等领域 schema ID：删除会造成旧 pack/事件不兼容。
- 语义向量/ORT 实验：从语音 crate 拆到独立的 `quetzalcoatl-semantic`，不随语音删除。

## 4. 发布与生产策略

1. 预发布版本比较实现 SemVer 规则，覆盖 `alpha.9 < alpha.10 < alpha.13 < alpha.14`，正式版高于同核心预发布。
2. 工作区版本升到 `2.0.0`，重写 `CHANGELOG.md` 的 2.0.0 小节，确保 Release 正文只宣称真实交付。
3. 全门禁通过后合并并推送 `main`，打 `v2.0.0` tag，发布签名 Release。
4. 部署 Cloudflare Worker；确认 `/api/releases/latest == v2.0.0`，安装器解析到 `2.0.0`，签名与 SHA256 可验证。
5. 用签名 Hub 二进制构建生产镜像，保留 V2 数据卷与 `hub.env`，升级官方 Hub 到 2.0.0。
6. V2 健康与元信息验证后，移除生产 Caddy 的 V1 回退路由、V1/coturn 容器、Compose 项目、镜像、卷与 `/home/pluto/Project.Quetzal/sync` 数据/源码目录。
7. 删除除 `v2.0.0` 外的全部 GitHub Release 与资产；保留源码标签和 V1 迁移 refs。清理 Cloudflare 旧 `/dl/*` 与 `/api/releases*` 缓存。

## 5. 本机裸机策略

新版线上验证完成后执行，不备份：

1. 停止 `quetzalcoatld.service` 与 `quetzal.service`，结束 4 个残留 `qz` 进程。
2. 用现有 `qz connect --undo` 撤销四宿主接入；失败时按标记手工移除，保留宿主自身设置与会话。
3. 删除用户服务、启用链接、V1 自启/桌面入口/图标/偏好、五个旧二进制、安装备份与缓存。
4. 删除 `.quetzalcoatl`、`.quetzal`、`.quetzal.fresh-0.6.7`，确保 SQLite 主库/WAL/SHM 一并消失。
5. 删除旧 SSH 钥匙对与测试临时目录；删除并吊销其他项目中的 `quetzal-sync.secret`。
6. 不删除源代码仓库、宿主对话/会话历史、SayIt 自身缓存或全局日志。
7. 最终验证：`command -v` 无 qz、无服务/进程、无家目录/备份、无宿主接入标记、无旧凭据；官方安装端点返回 2.0.0。

## 6. 验收与回滚

- Rust/Go/Web/Linux/macOS/Windows 源码门禁按真实结果记录；Windows 不把 Appx/PRI 环境缺口伪装成 App 构建成功。
- GA 前尝试 dsh 真实模型、SayIt 线上令牌、双物理设备验收；若外部凭据或设备只有所有者能提供，则明确阻塞，不伪造通过。
- V2 Hub 升级前记录当前镜像与数据卷；失败时切回 2.0.0-alpha.13 镜像。该旧 Release 资产在 GA 稳定验证前暂不删除。
- V1 移除前确认 V2 `/healthz`、`/v1/meta`、`/relay` 与认证路径正常；V1 数据删除按所有者明确授权执行，不留备份。
- 本机 purge 无回滚备份；因此必须排在发布、生产 V2 与必要真实验收之后。
