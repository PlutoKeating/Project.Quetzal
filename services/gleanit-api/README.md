# services/gleanit-api

GleanIt 的云端元数据与发行 Worker。静态官网、文档与 `/install` 属于 Git Pages `gleanit-site`。本发布分支从 `7633aaa1` 构建；正式配置为 `wrangler.production.jsonc`，`npm run deploy` 和构建 dry-run 均显式使用该文件。仅 HTTPS 正式域的 `/health`、`/api/*`、`/dl/*` 接入同一 Worker；绑定私有桶 `gleanit-releases`、D1 `gleanit` 和 SQLite `DeviceRegistry`。没有发行索引或凭据时不提供相应读写能力。下述阶段模板用于本地演练。

同一 Worker 的窄写路由、生产者命令、独立撤回/清理、初始化和最终验收见 [release writer v1](RELEASE_WRITER.md)。

## 两阶段部署边界

1. **仅发行**：默认 `wrangler.jsonc` 不声明 D1、DO 或迁移。设备开关缺省或不等于字符串 `1` 时，连账号删除回调在内的元数据路由均不注册。获准后仅绑定私有 `RELEASES`、三个独立发行 Secret 和下述窄发行 Route。发行 reader 只接收桶，writer 只接收该桶与三项发行能力，不传入整个 Worker 环境。
2. **启用设备**：另获批准后，在保留阶段一绑定和路由的同一部署配置上，加入 `wrangler.devices.example.jsonc` 的 D1、`DEVICE_REGISTRY`、DO migration 与 CausallyID 参数，应用 D1 0000–0003，再设置 `DEVICE_METADATA_ENABLED="1"` 并开放已验收的元数据路由。不要把仅设备的示例配置直接覆盖发行配置。发行 token 不代替设备 JWT/scope 或删除事件签名；产品开始持有设备数据后，回滚必须保留删除回路及 DO 命名空间。

## 边界与已完成切片

ADR-019 把 GleanIt 云端收缩为账号、设备登记、签名名册、租约与管理元数据。绑定元数据 DO 不代表完整 P2P 已验收。

- D1 保存 CausallyID `sub` 的 sha256（`sub_hash`）、账号/设备登记、根锚、删除墓碑、回执与撤销指纹。签名名册、租约及短效连接提示由账号 DO 单写。
- 不存 conscience、长期记忆、关系、聊天、同步 payload 或加密 Packfile，也不把这些写进日志。
- 删除事件先用一个 D1 batch 清设备、撤销指纹与公开根锚，写墓碑、`pending` 回执及 `deleted` 状态；再清该账号唯一 DO 的全部 agent 日志、设备索引、租约及发现状态；收到 204 后才写 `complete` 并返回 202。DO 不可用则保持封写、返回 503 等待事件重试。
- 重复事件幂等：保留首次 `deleted_at`；其他账号的设备与账号状态不受影响；重放会再次清掉
  墓碑后新增的设备元数据。
- 设备登记在单条条件 SQL 里检查墓碑、撤销账本、同 device_id 锁钥、重复活跃公钥与 16 台上限；
  墓碑存在时直接拒绝，不能并发重建元数据。
- 撤销在同一个 D1 batch 里写设备行 `revoked_at` 和独立撤销账本；之后删除设备登记行不会清除撤销。
  改 `device_id` 重登同一把公钥返回 409 `device_key_revoked`。
- 同一 `device_id` 的普通更新不能换公钥（409 `device_key_mismatch`）；同一把公钥只能更新平台/显示名/最后在线。
- 设备登记请求体按字节流限长 **16 KiB**（`MAX_DEVICE_BODY_BYTES`）；任何未知字段（payload/content/body/…）400。
- 设备 API 拒绝任何未知字段；迁移脚本没有正文列，`test/no-payload.test.ts` 会检查表结构。

## 路由

| 方法 | 路径 | 行为 |
|---|---|---|
| GET | `/health` | 存活检查；不要求 D1 |
| POST | `/api/auth/events` | CausallyID RISC 账号删除事件（secevent+jwt、ES256、typ/iss/aud/subject）。校验失败 400 且零写入；D1 封写、DO 清空、回执 `complete` 后 202；不可用则 503 |
| GET / POST | `/api/agents/:agent/roster` | `gleanit.devices.read` / `.write`；读有序公开签名日志，或向当前头追加一条双签名记录 |
| POST | `/api/agents/:agent/lease` | `gleanit.devices.write`；当前 tip 下活跃设备签名申请或续租 |
| POST | `/api/agents/:agent/discovery` | `gleanit.devices.write`；当前名册成员登记签名候选地址、NAT 类型和 bootstrap relay 可达位，心跳续期 |
| POST | `/api/agents/:agent/rendezvous` | 同一 scope；需请求设备签名与双方有效登记，仅返回这一对设备的同轮打洞提示 |
| GET | `/api/me` | 需 CausallyID 访问令牌；返回 `sha256(sub)` 派生 `account_id` 与 `status`，不返回原始 sub |
| POST | `/api/devices` | scope `gleanit.devices.write`；登记/更新设备（幂等），活跃设备上限 16；请求体 16 KiB 上限；墓碑 410、撤销指纹 409、同 ID 换钥 409 |
| GET | `/api/devices` | scope `gleanit.devices.read`；只列本账号活跃设备 |
| DELETE | `/api/devices/:id` | scope `gleanit.devices.write`；删除本账号设备，跨账号 404 |
| POST | `/api/devices/:id/revoke` | scope `gleanit.devices.write`；撤销本账号设备，跨账号 404；保留公钥/显示名并写独立撤销指纹 |
| GET | `/api/releases`, `/api/releases/latest` | 当前渠道和整版资产清单；latest 优先 stable |
| GET | `/api/distribution/v1/channels/{stable,preview}/linux-{x64,arm64}` | 单行 `v1 <channel> <platform> <tag或none>\n`；只有明确空槽或签名清单缺该架构才是 none |
| GET/HEAD | `/api/distribution/v1/releases/<tag>/<file>`、`/dl/<tag>/<file>` | 同版原件，包括 `SHA256SUMS` 和 `.sig`；不跳转、不跨版 |

访问令牌先验 RS256 签名、issuer、受众与客户端；`deleted_subs` 有墓碑时返回 410。缺少 scope 时 403，
令牌缺失/无效时 401。公开的发布代理不要求登录，但同样受 Host allowlist 约束。

Host allowlist 按 `host[:port]` 精确匹配：生产只接受 `ALLOWED_HOSTS` 中的
`gleanit.plutokeating.beer`；`localhost` / `127.0.0.1`
**仅在 `APP_ENV` 显式为 `development` 时**放行，缺失/空串/staging 都按生产处理。CORS 只放行 `CORS_ORIGINS`。

`wrangler.jsonc` 显式关闭 `workers_dev` 与 `preview_urls`：除同域 Worker Route 外没有可直接访问的
workers.dev 或预览入口。测试会读取实际配置断言这两个值。

## 设备公钥格式与信任边界

- 核对 Rust 对端：`DeviceIdentity::ed25519_public_key()` 是 32 字节 Ed25519 公钥；Hub 用
  `device_ed25519_pubkey_hex` 传递。本 API 的 `public_key` 只接受 **64 位 hex**（大小写均可），
  统一规范化为小写；`ed25519:` 前缀、`0x`、长度错误与非 hex 一律 400。
- 撤销指纹就是规范化后的小写 64 hex，不引入新的哈希算法，避免与 Rust/Hub 对端产生协议分歧。
  如果以后要求 SHA-256/BLAKE3 指纹，那是需要双方确认的协议决策。
- **元数据不授予设备信任**：这里只登记公钥/设备 ID 供名册与撤销使用，不验证设备签名、
  不把登记当作授权；设备信任由用户设备之间同步的本地签名名册决定。
- X-Wing 公钥与完整 `DevicePublicRecord` 不在本切片；见「尚未实现」。

### 首次锚定与离线检查点 v1

用户在原设备保存或通过独立信道确认 `(sha256(sub), agent UUID, 32-byte Ed25519 root)`。在本地测试配置中，将该公开三元组一次性 `INSERT` 到 `registry_anchors(sub_hash,agent_id,root_key)`；主键冲突必须停止，不作 upsert。生产录入流程另验。目前没有可由登录令牌调用的首次信任、重置或换根端点，未配置锚返回 403。不得从云端返回值填充本机信任库。若根/恢复材料全失，只能新建独立 Agent；账号找回不恢复旧根。

`POST roster` 体为 `{height,parent,signature,change}`，严格限制字段与 4 KiB 大小。`change` 完整保留 Rust `SignedMembershipChange` 的 JSON：公钥/根签名为字节数组；X-Wing 只含 BLAKE3 摘要，绝不上传密钥包。内签名仍是既有 BLAKE3 derive-key 域和规范 JSON。外签名由**同一根私钥**签署 UTF-8 `gleanit/roster/v1:<sub_hash>:<agent>:<height>:<parent>:<change.root_signature_hex>`；不含换行，hex 和连字符 UUID 小写，整数为十进制。创世 height=1，parent=64 个 `0`。tip 为外签名字节的 SHA-256 小写 hex。每次变更高度加一；普通加入沿用 epoch，撤销必须加一，不能撤销最后一台，不重用设备 ID 或 Ed25519 钥匙。

`GET roster?after=N` 每次最多 64 条，含当前见证头、`witness_epoch` 和 `freshness: global_latest_unknown`。从创世重放到目标高度，用 Rust [`verify_prefix`](../../crates/quetzalcoatl-crypto/src/roster.rs) 和本机已固定的根及最近 `(height,tip)` 检查，成功再原子替换本地检查点。分页不锁头；收齐后仍须核对目标高度与 tip。有效前缀仅证明「已见到这里」，离线或两条未相遇的分支不能证明全球最新。跨语言[公开向量](../../spec/vectors/roster_v1.json)只含合成公开字段。

租约体为 `{device_id,tip,expected_witness,expires_at,signature}`。活跃设备签署 UTF-8 `gleanit/lease/v1:<sub_hash>:<agent>:<device_id>:<tip>:<expected_witness>:<expires_at>`（相同编码规则，毫秒 Unix 时间）。每次成功连同续租都推进围栏值；旧值重放、过时头、未核验者、过期或超出 30 秒的请求均不授权。旧租约有效期未结束前不把它让给其他设备。成功响应是当前 DO 的 `witness_local_only`，不证明全球最新，也不授予数据面访问权。

### Daemon 元数据客户端（待集中验收）

1. 在设备上独立确认 `sub_hash`、Agent UUID、根公钥和最近可信检查点。在显式设置 `QUETZALCOATL_HOME` 后，使用 `quetzalcoatl-registry-pin --confirm-out-of-band SUB_SHA256 AGENT_UUID ROOT_HEX HEIGHT TIP_HEX` 将公开材料首次插入本地 `fabric/registry-trust.sqlite3`。全新 Agent 的起点是 `0` 和 64 个 `0`；已有设备使用已保存或带外确认的检查点。不要用服务器刚给出的根或快照来重建丢失的信任材料。此命令不联网、不读私钥、不覆盖旧行。保护本地数据库及备份：它防网络回放，无法检测整台主机连同数据库一起回滚。
2. 向 `fabric/registry.token` 提供本产品具备 `gleanit.devices.read`、`gleanit.devices.write` 的访问令牌（Unix 0600），设置 `QUETZALCOATL_REGISTRY_SUB_HASH` 与 `QUETZALCOATL_LEASE_WITNESS=registry`，启动 daemon。令牌只读入本机客户端，向固定的 GleanIt HTTPS origin 发送，无重定向；令牌更新后重启。启动时另核对本机主权根，未配置锚、无令牌、设备不匹配或不可用均无见证租约。
3. 每次取得/续租都拉取有界分页（每页最多 64 条、此版每个快照最多 4096 条），按保留的检查点重放双签名链，核对本设备 Ed25519 与 X-Wing 公钥摘要。事务比较并更新本地最高检查点后才签署请求；看到本机被撤销时也保留该检查点。无有效回执不显示持有者；过期按墙钟及本机单调时钟检查，不提前释放或经 Hub 移交。`qz nodes --json` 与 `qz status --json` 中 `registry_witness_local_only` 只说明持有见证租约，不说明传输已启用。无确认时为 `registry_unverified`。
4. 未选择模式或值未知时不启动网络见证。仅 `QUETZALCOATL_LEASE_WITNESS=legacy-hub` 允许使用原 Hub 配置与会话；隔离旧环境，不与 registry 同时启用。Registry 客户端使用独立心跳，仅发送 GET 名册与 POST 设备签名证明，绝不调用旧数据同步心跳。此接线不以元数据回执打开 Packfile、Outbox 重放或 DirectIp 数据路径。

### ADR-020 发现控制面（本地候选）

两个 POST 复用名册的 4 KiB 请求上限、sub/agent 根锚、删除墓碑与 DO 串行门。只接受表中协议对象；不接受扩展字段、URL、主机名、正文或客户端指定的 relay 服务。`relay` 只表示本机配置的引导服务可达，不允许通过它发送数据。

签名输入为下列数组的紧凑 JSON（UTF-8，无换行）；签名用名册中的 Ed25519 钥匙，结果为小写 hex。`sub_hash` 取认证令牌，`agent` 取路径，均不由请求体指定。其余数组元素按同名字段构成请求体，另附 `signature`：

- 登记：`["gleanit/presence/v1",sub_hash,agent,device_id,tip,issued_at,nonce,candidates,nat,relay]`。`issued_at` 为 Unix 毫秒，最多超前 2 秒，有效期 60 秒；`nonce` 为随机 UUID v4。候选最多 8 个不重复的 UDP `IPv4:port` / `[IPv6]:port`，端口 1–65535，排除回环、未指定、多播、IPv4 映射与带作用域的 IPv6 地址。`nat` 取 `unknown/open/cone/symmetric`，`relay` 为布尔值。原请求重试返回同一 `{nonce,expires_at}`，不延长有效期；时间倒退或同一时刻不同声明拒绝。
- 协调：`["gleanit/meet/v1",sub_hash,agent,device_id,peer,tip,slot,nonce]`。`nonce` 必须匹配自己的最新登记，`slot=floor(Unix毫秒/10000)`。同一账号、Agent、当前 tip 下的两个活跃成员均须登记至打洞时刻之后。返回 `slot`、`punch_at=(slot+1)*10000`、该设备对本轮随机 `handshake_nonce` 与按设备 ID 排序的两份 `members` 签名声明。重试/对向查询共用一次轮次；任一方重新登记后本轮失效，等下一轮。过期或名册变化返回 409，撤销或签名不符返回 403。
- 保存与清除：唯一写者是同一账号的 DeviceRegistry；每个设备仅保留最新声明，每对设备只保留当前轮次与两份签名引用。DO alarm 按过期索引分批清理；请求独立检查有效期，不依赖 alarm 准时。账号删除清空同一 DO 和 alarm。D1 不增表、不保存候选；发现不使用 R2。
- Rust 接入：[`DiscoveryClient`](../../crates/quetzalcoatl-fabric/src/registry_witness/discovery.rs) 借用固定 HTTPS 源、禁重定向的 registry 客户端。[daemon 的协调循环](../../crates/quetzalcoatl-fabric/src/rendezvous.rs) 使用已重放并固定检查点的名册，在地址变化及周期 tick 调 `heartbeat`，对尚未直连的成员调 `rendezvous`。地址不变时半个 TTL 续期，丢失回执原样重试。`PunchHint` 只启动本轮拨号；每个 peer 保持 `DirectWait`，失败按 1 到 60 秒退避。切换条件及未验收项见[直连接入交接](../../crates/quetzalcoatl-fabric/tests/directip-acceptance.md)。元数据 API 不接受用户 payload。

## 绑定与资源

| 名称 | 值 |
|---|---|
| Worker | `gleanit-api` |
| D1 | `gleanit`，id `681b6ae5-7874-4091-a39b-141efc817202`，binding `DB` |
| 静态 Pages 项目 | `gleanit-site`（[Git 构建设置](../../website/README.md#git-pages-官网-gleanit-site)） |
| 自定义域 | `gleanit.plutokeating.beer` |
| CausallyID issuer | `https://id.causally.xyz` |
| 客户端 ID | `gleanit-runtime`, `gleanit-web` |
| 迁移 | `0000_meta.sql` 至 `0003_registry_anchors.sql`；DO migration `registry-v1` |

`DEVICE_REGISTRY` 是每账号一个 SQLite-backed DO，只存公开签名日志、成员公钥索引、租约和短效发现元数据；不存用户 payload。

发行读取仅依赖私有 R2 `RELEASES`。`channels.json` 含 `schemaVersion:1`、`product:"gleanit"`、正整数 `generation` 和两个必填字段 `stable`、`preview`；空槽显式为 `null`。非空槽为 `{version,sequence,manifestSha256}`：version 含 `v`，sequence 为正整数，两槽并存时 stable 序号较小；manifestSha256 为原始 `SHA256SUMS` 的小写十六进制 SHA-256。渠道由槽位决定，与版本后缀无关。

`files/<version>/` 下是 `scripts/gen-sums.sh` 的原始签名清单、base64 签名及所有签名产物。每次上传必须指定 R2 的 SHA-256 校验值（非 custom metadata）。读取先核对槽中清单摘要、内置 Ed25519 公钥、签名 commit 行的 tag、每个文件的名称和 R2 校验和，再发送整版列表或指定对象。读取失败/不一致为 503；未授权 tag 或未列文件为 404；所有响应禁止共享缓存，每次重新鉴权，包括 Range 和条件请求。不读取用户桶或账号库，不需要 GitHub 或 npm。

## 尚未实现（完整 Task 4 未通过）

以下计划要求**尚未实现**，由后续切片处理：

- 真机根锚录入与恢复演练、设备间同步、吊销广播与数据路径门控。
- 新元数据客户端与 DirectIp/Outbox 消费者联合执行围栏，以及生产单写者切换演练；双写不可启用。
- 真机地址变化、双端时钟偏差、严格 NAT 下的重新打洞与 DirectIp 传输联合验证。
- X-Wing 公钥与完整 `DevicePublicRecord`；当前只登记 Ed25519 公钥。
- 设备公钥轮换/重配对：普通更新不能换钥；需要显式的撤销 + 新登记流程，本切片未提供。
- 管理 API、账号数据导出、删除 capability 查询端点。
- Hub pack 排空/关闭（另走审批）。
- 生产 CausallyID 真实令牌形状的在线验证（见「测试说明」）。

## 本地

```bash
npm ci
npm test           # node:sqlite 单测 + 一条真实 workerd/Miniflare D1 删除/隔离测试
npm run typecheck
npx wrangler deploy --dry-run   # 只验证打包，不发布
```

`npm run dev` 会把 `APP_ENV` 覆盖为 `development`，让 `localhost` / `127.0.0.1` 通过 Host allowlist；
生产配置固定 `APP_ENV=production`，只接受 `ALLOWED_HOSTS`。

迁移（生产执行需要维护者授权；测试不操作远端 D1）：

```bash
npm run db:migrate:local
npm run dev:devices
```

`0001_revoked_device_keys.sql` 是 additive：新增撤销账本，补录历史 revoked 设备，清掉已删除账号的
设备与指纹，并把合法 hex 公钥统一成小写。开放设备/账号路由前必须先应用迁移；旧 schema 下删除/撤销会
返回 503，不会假成功。开放名册前需完成 0001–0003、配置 DO 与根锚，并验证新版删除回路；迁移后不要让旧 Worker 继续处理
撤销/删除，旧代码不写撤销账本，切换窗口内可能产生无账本的删除。

`0002_revoked_key_aliases.sql` 修正已经跑过旧 0001 的本地/生产状态：同一账号同一规范化公钥的账本
取最早撤销时间（例如设备行 100/200，账本取 100）；同账号同钥的活跃别名写入该时间，不再占用 16 台
活跃配额。它只更新 `revoked_at`，不删除其他设备元数据；所有条件都带 `sub_hash`，另一账号即使使用
同一把公钥也不受影响。重复执行幂等。

## 测试说明

- `test/auth-events.test.ts` 与 `test/devices.test.ts` 使用与 CausallyID 形状相同的合成令牌：
  访问令牌 RS256（含 `aud` 有效/错误、`client_id` 错误用例），删除事件 ES256（含 `aud`、`typ`、
  issuer、签名公钥错误用例）。**未对生产 luwu 签发的真实 token/aud 形式做在线验证**；
  上线前用真实生产令牌走一次 discovery/JWKS 验证。
- `test/workerd-deletion.test.ts` 用 Miniflare 起真实 workerd、按顺序执行全部 additive 迁移，验证删除事务、
  重复事件、其他账号隔离、撤销账本独立于登记行、同 ID 锁钥，以及“回执写入失败时设备/墓碑/回执全部回滚、
  重试后成功”。Miniflare 以 loopback Host 进入 Worker，所以该测试显式使用 `APP_ENV=development`；
  Host allowlist 由 `test/host-cors.test.ts` 覆盖。
- `test/migration.test.ts` 验证 0001 对旧数据的补录与补清，以及 0002 对旧 0001 状态的纠正：
  同账号同钥的活跃别名与两条撤销记录（100/200）合并为最早 100、别名失效并释放 16 台名额、
  另一账号同钥不受影响、其他设备元数据不删除；从空库执行全套迁移也通过。
- `test/workerd-deletion.test.ts` 还验证真实 workerd D1 上的 0002 修正（最早 100、活跃别名失效、
  另一账号同钥不动），以及批次失败时两个账号的指纹都保留、重试只清目标账号的指纹与设备。
- `test/release-delegation.test.ts` 从 API 入口验证发布列表、摘要不符时拒绝下载、Host allowlist 与缓存行为。

## Workers Builds 与发布镜像验收

维护者授权后，在 Cloudflare **Workers Builds** 为 Worker `gleanit-api` 连接 GitHub `PlutoKeating/Project.Quetzal`，选择含已验收提交的远程分支。本地候选分支未推送时不能作为构建源。不要连接旧 Worker `quetzalcoatl`，也不要更改 Pages 的 Git 设置。

| 构建设置 | 值 |
|---|---|
| Root directory | `services/gleanit-api` |
| Node | 24（含 `node:sqlite`） |
| Build command | `npm ci && npm run build:worker`（使用本目录 `package-lock.json`，执行测试、类型检查与 Wrangler dry-run） |
| Deploy command | `npm run deploy`（本目录 `wrangler.production.jsonc` 的目标为 `gleanit-api`） |

保留整个仓库 checkout：测试默认读取本次集成的 `scripts/install.sh`。Worker 单独构建不依赖官网；[发行联合验收](../../docs/RELEASE.md#发行联合验收)将 `GLEANIT_INSTALLER` 指向同一提交的 Pages 产物，从实际分发文件进入测试。

正式发布使用上文的联合配置，仅正式域可访问。独立的发行与设备阶段示例不能替代生产配置。

**账号与设备另验**：发布镜像不读 D1，不需执行数据迁移。开放任何元数据 API 前另验 schema、真实令牌、根锚、名册、租约、撤销、发现与删除。不要因镜像可下载而开放这些端点。
