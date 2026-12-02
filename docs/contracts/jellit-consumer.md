# JellIt 行为源：本机观察账本

[合同夹具](jellit.behavior.v1.json) 逐字取自 JellIt edge `eefbf4c1` 的 `docs/contracts/jellit.behavior.v1.json`。事件及分页以该版本的 `backend/src/do/behavior.ts`、`backend/src/store/user-store.ts` 为准。删除回执以 `backend/src/routes/behavior.ts` 为准。

## 接入边界

`DaemonHandle::jellit_behavior` 是仅供受信任本机代码调用的串行入口。生产连接页、CausallyID 客户端与只读 scope 登记、同一 issuer 的所有者会话验证和授权码交换尚未接通。没有 IPC、后台轮询、refresh token 或默认登录。**不能用前端自报的 `owner_sub` 调用此入口。** 所有者须明确选中当前 daemon 的 Agent、连接 ID 和用途；访问令牌仅在本次操作中借用。

`Bind` 只导入当前状态；另选 `BindWithRetainedHistory` 才读取保留窗口内的历史。两者从访问令牌核对 `sub`、`scp`/`scope`，拒绝其他业务权限，只在固定 JellIt HTTPS edge 用同一个 bearer 成功取得快照后建立绑定。业务 GET 限 `/v1/behavior/snapshot` 与 `/v1/behavior/events`；不跟随跳转，不调用 `/now`、事项、Jennifer、投递或反馈 API。

`Pull` 以快照的 `generation=head_cursor` 为本轮边界。每页核对 `after`、顺序、`next_after` 和 `has_more`；按 `event_id` 去重。本轮快照、可归属的观察和游标一次原子替换到 `QUETZALCOATL_HOME/jellit/<agent_id>/<connection_id>.json`。观察数量不代表独立证据数量。数据不进入索引、P2P、良知、Proposal 或 `SELF_CORE`。

`nudge.created` 是计划；`nudge.delivered/opened/delivery_failed` 归渠道回执（nudge ID 是 `aggregate_id`）；`user_behavior` 的 `decision.recorded(now, done)` 才标为用户报告完成。外部回执、模型解释、草稿各保留自己的 authority。自由文本、窗口理由、聊天和私有记忆不落盘。引用连接前未知决定的反馈因无法按事项擦除而不导入；无来源、无决定引用的账号反馈只属于此连接。

游标过旧时用最新快照与 `oldest_cursor - 1` 对账；edge 本身在历史已截断后也可能拒绝 `after=0`。仍在范围内的事项不会仅因事件过期失去已保存的观察。事项墓碑或全量快照缺项同时清理相应观察。

## 删除与重新授权

授权来源的删除凭证是已绑定 `sub` 的 SHA-256 小写十六进制。客户端对固定 edge `GET /v1/behavior/deletion/{sub_hash}` 不带 bearer，不输出路径。`401/403` 或 `410 account deleted` 先持久化 `NeedsReauth`，另查无正文回执；此后须显式 `Reauthorize` 才恢复业务读取。`CheckDeletion` 不需要有效访问令牌。404、失败、未识别版本、`scheduled` 均不触发擦除；仅相符 capability 的有效 `complete` 回执可删除这个连接的整份账本。恢复授权不能换 `sub`。仅当 `user_data_delete` 不早于本次绑定才清理，避免历史回执误删新绑定。

已知生产者限制：该 edge 版本按 `sub_hash` 唯一存储删除回执，`putDeletionReceipt` 使用 `INSERT OR IGNORE`。数据清理后重新绑定，再次清理时可能无法辨别新的删除代次；需要生产者提供可区分的回执。不能声称覆盖这类重复清理，也不能据此猜测删除。当前实现不做介质级安全擦除或已导出文件回收。

## 集中验收（待执行）

1. 比较两仓合同文件字节。在登记完成的隔离环境，用已认证所有者 A 给 Agent X 绑定 read-only grant；换 Agent、换 sub、只给 items scope、提供含写权限的令牌均不得导入。使用含旧决定的事项验证默认只导快照，显式历史选项才有旧事件。
2. 生产端写一次送达、打开、用户决定、反馈和带私有文字的窗口；重投相同事件 ID。消费端核对 aggregate ID、authority 和完成位；账本和良知不得出现私有文字，重复拉取不能增加条数。
3. 两页之间断网、换重大 schema、注入本机写入失败，比较磁盘文件与旧游标；恢复后只出现一份。截断保留窗并制造分页时 `410 cursor too old`；新快照缺项的关联证据清除，未删除事项的旧证据保留。
4. 撤销 bearer、模拟 `401/403` 和 `410 account deleted`；检查只有对应状态变化。删除查证覆盖 404、429、503、scheduled、旧 complete、新 complete，并检查请求不带 Authorization。两个账号及两个 Agent 分别放置标记，完成回执只清本绑定。另测 `user_data_delete` 后的再次绑定、重复清理限制。
