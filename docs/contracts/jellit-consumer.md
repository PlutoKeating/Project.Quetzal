# JellIt 行为源：本机观察账本

[合同夹具](jellit.behavior.v1.json) 逐字取自 JellIt edge `eefbf4c1` 的 `docs/contracts/jellit.behavior.v1.json`。事件及分页以该版本的 `backend/src/do/behavior.ts`、`backend/src/store/user-store.ts` 为准。删除回执以 `backend/src/routes/behavior.ts` 为准。

## 接入边界

启动本机 daemon 后，用 `qz jellit connect --agent-id <UUID>` 显式建立连接（可选 `--history`）。保存输出的连接 ID。以后使用 `qz jellit <pull|status|reauthorize|disconnect|check-deletion> --agent-id <UUID> --connection-id <UUID>`。`pull` 是手动消费触发；没有后台轮询。`status` 显示本地状态和最后落盘游标，不探测远端在线状态。`disconnect` 立即丢弃内存中的授权，标记连接永久在本机撤销，保留已消费证据；不会修改远端授权或 JellIt 数据。重新连接使用新的 ID。

连接与重新授权用两次独立的 Luwu 授权码 + S256 PKCE，共用精确回调 `xyz.causally.gleanit://auth`。第一次用 `gleanit-runtime` 请求 `openid`；daemon 向固定 issuer 的 `/userinfo` 核身，将 `sha256(sub)` 与本机离线确认的账号比对。信任来源是当前 Agent 与本机签名根在 `fabric/registry-trust.sqlite3` 中的唯一账号；缺失、歧义或不匹配均停止，不根据登录结果自动建立信任。第二次授权及换码均使用 `gleanit-jellit-reader`，显式 `prompt=consent`，权限只有 `jellit.behavior.read`。行为令牌须属于同一 `sub` 及专用 client，最终由 JellIt edge 验签。手动拉取也要求本机信任仍匹配，不读取云端 registry token，不要求打开元数据 feature flag。

CLI 给出浏览器地址，完整回调仅通过隐藏输入粘贴，不传命令行参数；需要能取得原生回调 URL 的浏览器或系统。没有安装系统级 URI handler。每次回调单独校验 state。授权码与 verifier 只经本机 master IPC 传给 daemon；所有者令牌仅用于 issuer 核身，行为令牌只驻 daemon 内存，重启或失效后需重新授权。既不索取 refresh token，也不读取 Hub PIN 会话作为 Luwu 身份。

**生产启用仍阻断。** Luwu `0a4b0ac` 的 `deploy/gcp/clients.delegation-candidate.json` 只提供未上线的 reader 登记候选；JellIt edge 也须按路由接受专用客户端。`invalid_scope`、缺 scope、JWT 不匹配、edge 拒绝或回调不可用均不建立新连接。不要换用 items 权限、借用 JellIt 客户端或向用户索要访问令牌。

`Bind` 只导入当前状态；另选 `BindWithRetainedHistory` 才读取保留窗口内的历史。两者从访问令牌核对 `sub`、`scp`/`scope`，拒绝其他业务权限，只在固定 JellIt HTTPS edge 用同一个 bearer 成功取得快照后建立绑定。业务 GET 限 `/v1/behavior/snapshot` 与 `/v1/behavior/events`；不跟随跳转，不调用 `/now`、事项、Jennifer、投递或反馈 API。

`Pull` 以快照的 `generation=head_cursor` 为本轮边界。每页核对 `after`、顺序、`next_after` 和 `has_more`；按 `event_id` 去重。本轮快照、可归属的观察和游标一次原子替换到 `QUETZALCOATL_HOME/jellit/<agent_id>/<connection_id>.json`。观察数量不代表独立证据数量。数据不进入索引、P2P、良知、Proposal 或 `SELF_CORE`。

`nudge.created` 是计划；`nudge.delivered/opened/delivery_failed` 归渠道回执（nudge ID 是 `aggregate_id`）；`user_behavior` 的 `decision.recorded(now, done)` 才标为用户报告完成。外部回执、模型解释、草稿各保留自己的 authority。自由文本、窗口理由、聊天和私有记忆不落盘。引用连接前未知决定的反馈因无法按事项擦除而不导入；无来源、无决定引用的账号反馈只属于此连接。

游标过旧时用最新快照与 `oldest_cursor - 1` 对账；edge 本身在历史已截断后也可能拒绝 `after=0`。仍在范围内的事项不会仅因事件过期失去已保存的观察。事项墓碑或全量快照缺项同时清理相应观察。

## 删除与重新授权

授权来源的删除凭证是已绑定 `sub` 的 SHA-256 小写十六进制。客户端对固定 edge `GET /v1/behavior/deletion/{sub_hash}` 不带 bearer，不输出路径。`401/403` 或 `410 account deleted` 先持久化 `NeedsReauth`，另查回执；重新授权不能换 `sub`。`check-deletion` 在失去授权或本机断开后也可显式调用。仅当绑定事务读取快照前后都查到 404，之后同一凭证返回有效 `complete` 且 `deleted_at` 严格晚于绑定快照生成时间，才销毁此连接账本。两种删除 kind 遵循同一规则。404、查询失败、未识别版本、`scheduled` 不擦除。缺基线的旧账本、绑定时已有 complete、时间相等或倒退时，complete 不足以归属：保留数据并落盘 `receipt_indeterminate`，暂停消费。

生产者何时需要 connection generation：同一 `sub` 在数据清理后重新授权、再次清理，或连接建立与清理同时发生时，需要生产者为每次连接／删除提供可验证的代次。该 edge 版本按 `sub_hash` 唯一存回执，`INSERT OR IGNORE` 可重复返回同一 complete；消费者不靠本机时钟或新连接 ID 猜测代次。没有因果证据就保留、标记并暂停。当前实现不做介质级安全擦除或已导出文件回收。

## 集中验收（待执行）

先在隔离环境确认两段授权和换码的 client 一一对应、state/verifier 各异，reader 只请求读权限且没有刷新令牌。对照本机无 pin、错误签名根、多个账号、owner 与 reader 不同 sub、普通登录 client 带相同 scope 以及 reader 夹带身份或写权限：均不得新增或更新账本。已绑定后移走 pin，再拉取应拒绝且游标不变。用 reader 尝试写 feedback、投递、事项均应被 edge 拒绝；日志只记结果，不记录完整回调、授权码或令牌。

1. 比较两仓合同文件字节。在登记完成的隔离环境，用已认证所有者 A 给 Agent X 绑定 read-only grant；换 Agent、换 sub、只给 items scope、提供含写权限的令牌均不得导入。使用含旧决定的事项验证默认只导快照，显式历史选项才有旧事件。
2. 生产端写一次送达、打开、用户决定、反馈和带私有文字的窗口；重投相同事件 ID。消费端核对 aggregate ID、authority 和完成位；账本和良知不得出现私有文字，重复拉取不能增加条数。
3. 两页之间断网、换重大 schema、注入本机写入失败，比较磁盘文件与旧游标；恢复后只出现一份。截断保留窗并制造分页时 `410 cursor too old`；新快照缺项的关联证据清除，未删除事项的旧证据保留。
4. 撤销 bearer、模拟 `401/403` 和 `410 account deleted`；检查只有对应状态变化。删除查证覆盖 404、429、503、scheduled、旧 complete、新 complete，并检查请求不带 Authorization。两个账号及两个 Agent 分别放置标记，完成回执只清本绑定。另测 `user_data_delete` 后的再次绑定、重复清理限制。
5. 用本机真实 CLI 逐一操作 connect → pull → status → daemon 重启 → reauthorize → disconnect。重启无凭据，断开后同一 ID 不再读取；证据保留，`check-deletion` 仍可查证。比较导出包、日志及运行目录，均不得含原始令牌。Web RPC、错误 master IPC 凭据和错误 Agent 不能操作连接。
6. 身份登录成功但行为 scope 未登记、用户拒绝、回调 state 被换、只读客户端未被 edge 接受：不得创建绑定。绑定时已有旧 complete、同毫秒 complete、旧版无基线账本收到 complete：均保留数据，状态显示无法判定；对照绑定前后均为 404 且之后时间更晚的新 complete 才擦除。
