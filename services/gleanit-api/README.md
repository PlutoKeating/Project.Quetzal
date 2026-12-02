# services/gleanit-api

GleanIt 的云端元数据与发行读取 Worker。静态官网、文档与 `/install` 属于 Git Pages `gleanit-site`。本候选提供官方域的 R2 读取合同；未绑定生产桶或 Route。

同一 Worker 的窄写路由、生产者命令、独立撤回/清理、初始化和最终验收见 [release writer v1](RELEASE_WRITER.md)。

## 边界与已完成切片

ADR-019 把 GleanIt 云端收缩为账号、设备登记、签名名册、租约与管理元数据。本 Worker 当前只实现
**账号 / 设备登记 / 删除墓碑与回执 / 发布代理**；签名名册、租约、DO 发现与信令尚未实现（见文末）。

- 只存 CausallyID `sub` 的 sha256（`sub_hash`）、设备 ID / 平台 / 公钥 / 显示名、删除墓碑、回执与撤销指纹。
- 不存 conscience、长期记忆、关系、聊天、同步 payload 或加密 Packfile，也不把这些写进日志。
- 删除事件在**一个 D1 事务**里清掉该 sub 的全部设备行（公钥、显示名、平台）与撤销指纹、写最小墓碑、
  把回执推进到 `complete`、把账号状态置为 `deleted`；事务提交成功后才返回 202。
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
| POST | `/api/auth/events` | CausallyID RISC 账号删除事件（secevent+jwt、ES256、typ/iss/aud/subject）。校验失败 400 且零写入；同事务清设备、写墓碑、回执 `complete` 后 202；缺表/写入失败 503 |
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
`gleanit.plutokeating.beer` 与过渡期的 `quetzal.plutokeating.beer`；`localhost` / `127.0.0.1`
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

## 绑定与资源

| 名称 | 值 |
|---|---|
| Worker | `gleanit-api` |
| D1 | `gleanit`，id `681b6ae5-7874-4091-a39b-141efc817202`，binding `DB` |
| 静态 Pages 项目 | `gleanit-site`（[Git 构建设置](../../website/README.md#git-pages-官网-gleanit-site)） |
| 自定义域 | `gleanit.plutokeating.beer` |
| CausallyID issuer | `https://id.causally.xyz` |
| 客户端 ID | `gleanit-runtime`, `gleanit-web` |
| 迁移 | `0000_meta.sql` + `0001_revoked_device_keys.sql` + `0002_revoked_key_aliases.sql`（additive） |

发行读取仅依赖私有 R2 `RELEASES`。`channels.json` 含 `schemaVersion:1`、`product:"gleanit"`、正整数 `generation` 和两个必填字段 `stable`、`preview`；空槽显式为 `null`。非空槽为 `{version,sequence,manifestSha256}`：version 含 `v`，sequence 为正整数，两槽并存时 stable 序号较小；manifestSha256 为原始 `SHA256SUMS` 的小写十六进制 SHA-256。渠道由槽位决定，与版本后缀无关。

`files/<version>/` 下是 `scripts/gen-sums.sh` 的原始签名清单、base64 签名及所有签名产物。每次上传必须指定 R2 的 SHA-256 校验值（非 custom metadata）。读取先核对槽中清单摘要、内置 Ed25519 公钥、签名 commit 行的 tag、每个文件的名称和 R2 校验和，再发送整版列表或指定对象。读取失败/不一致为 503；未授权 tag 或未列文件为 404；所有响应禁止共享缓存，每次重新鉴权，包括 Range 和条件请求。不读取用户桶或账号库，不需要 GitHub 或 npm。

## 尚未实现（完整 Task 4 未通过）

以下计划要求**尚未实现**，由后续切片处理，不能把当前 D1 切片当作完整 Task 4：

- Durable Object `DeviceRegistry` 与每用户元数据 DO。
- 签名设备名册的生成、轮换、吊销广播与设备间同步。
- 租约签发、续租、过期与租约元数据 API。
- P2P 发现/信令：候选端点、NAT 类型、心跳、打洞协同。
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
npx wrangler d1 migrations apply gleanit --local
npx wrangler d1 migrations apply gleanit --remote
```

`0001_revoked_device_keys.sql` 是 additive：新增撤销账本，补录历史 revoked 设备，清掉已删除账号的
设备与指纹，并把合法 hex 公钥统一成小写。开放设备/账号路由前必须先应用迁移；旧 schema 下删除/撤销会
返回 503，不会假成功。部署顺序是先应用 0001/0002、再切 `gleanit-api`；迁移后不要让旧 Worker 继续处理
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
| Deploy command | `npm run deploy`（只在获准发布时启用；本目录 `wrangler.jsonc` 的目标为 `gleanit-api`） |

保留整个仓库 checkout：测试默认读取本次集成的 `scripts/install.sh`。Worker 单独构建不依赖官网；[发行联合验收](../../docs/RELEASE.md#发行联合验收)将 `GLEANIT_INSTALLER` 指向同一提交的 Pages 产物，从实际分发文件进入测试。

**仅发行路由**：生产切换须另获授权。先完成整版上传与验签，绑定独立发行桶，清理旧缓存，才在 `gleanit.plutokeating.beer` 绑定 `/api/distribution/v1/*`、`/api/releases`、`/api/releases/latest`、`/dl/*` 并验收。不要绑定 `/api/*`。官网与安装器候选应一起切换；不要发布基线中的旧脚本。

**账号与设备另验**：发布镜像不读 D1，不需执行数据迁移。开放任何元数据 API 前另验 schema、真实令牌、撤销与删除；签名设备名册、租约和发现仍未实现。不要因镜像可下载而开放这些端点。
