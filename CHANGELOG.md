# Changelog

本文件是 `Quetzalcoatl` 的发布正文来源：`.github/workflows/release.yml` 在发版时按
`## <version>` 抽取对应小节，作为 GitHub Release 的 notes。新增版本时在文件顶部追加小节，
标题格式固定为 `## <version>`（可带日期）。

## 2.0.0

Quetzalcoatl 2.0.0 正式版：把你的 Agent 的人格、价值、关系与记忆做成一份带权威等级、签名、可迁移的数据，住进你已经在用的宿主。

### 交付范围

- **Linux x64/arm64 CLI**：`qz`、`quetzalcoatld`、`quetzalcoatl-sandbox-exec`，官方一行安装、验签、回滚与卸载。
- **Linux x64 桌面治理面**：GTK4/libadwaita 九页治理面；**Web 治理面**由守护进程同源托管。
- **四个宿主**：Claude Code、Codex、OpenCode、DeepSeek Harness；钩子、MCP、插件与状态栏按宿主能力接入，失败一律放行。
- **良知与记忆**：签名 HLC 事件脊柱、SQLite WAL 物化视图、E2EE Packfile；记住、纠正、别再提、忘掉、查出处、无痕。
- **多设备**：配对、密文同步、吊销、应急码恢复、口令导出/空目录导入；官方 Hub 只存密文与配额。
- **外部输入**：SayIt 自动流入、笔记/规则/对话导出/角色卡导入、只读笔记目录监听。
- **自主与交付**：后台反思、只读探索、下次见面先说一句；`qz delegate` 在独立 worktree 完成并经断网只读洁净室验收，`qz approve` 拍板合入。
- **安全边界**：ROOT/OPERATOR 签名锁死；SELF_CORE 多证据冷却升格；沙箱与零凭据代理；抹除销毁条目钥匙。

### 明确不包含

- iOS / Android、手机治理面与推送；群聊 IM 产品化与团队岗位托管。
- 语音与 AEC/VAD；本机语义向量与端侧推理运行时。
- 领域包的紧急告警、引用强制、答案拦截等完整运行期执行。
- Windows / macOS 安装包；两端只保留源码与最小治理外壳。
- 全受众屏幕阅读器实机认证、第三方安全审计、SBOM 与可复现构建。

### 已知限制

- 召回以词法/全文匹配为主，完全换一种说法可能无法自动带入。
- Codex 首次使用需在宿主内信任钩子；OpenCode 与 DeepSeek Harness 不提供可核对的回合记录，宿主内“忘掉”会要求去治理面执行。
- DeepSeek Harness 真实模型端到端、线上 SayIt 个人令牌、双物理设备控制权迁移需部署者用自己的账号与设备验收。
- 官方 Hub 当前未开启地址发现（QAD），跨网设备经 Hub 中继。

### 升级与迁移

- 从 2.0.0 预发布升级：重新运行官方安装命令；`qz up` 会交给已安装的用户服务。
- 从 V1 迁移：`qz import-v1 --soul-dir ... --db ...` 单向、幂等、只读源数据。
- 导出与恢复：`qz export` / `qz import`；抹除的条目不会回来。
