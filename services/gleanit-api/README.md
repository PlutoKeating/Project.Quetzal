# services/gleanit-api

GleanIt 的云端元数据 Worker。静态官网、文档与下载由 Cloudflare Pages 项目 `gleanit-web` 提供；
同域 `/api/*` 与 `/dl/*` 由本 Worker 的 Route 接管。二者使用自定义域 `gleanit.plutokeating.beer`。

## 边界与已完成切片

ADR-019 把 GleanIt 云端收缩为账号、设备登记、签名名册、租约与管理元数据。本 Worker 当前只实现
**账号 / 设备登记 / 删除墓碑与回执 / 发布代理**；签名名册、租约、DO 发现与信令尚未实现（见文末）。

- 只存 CausallyID `sub` 的 sha256（`sub_hash`）、设备 ID / 平台 / 公钥 / 显示名、删除墓碑与回执。
- 不存 conscience、长期记忆、关系、聊天、同步 payload 或加密 Packfile，也不把这些写进日志。
- 删除事件在**一个 D1 事务**里清掉该 sub 的全部设备行（公钥、显示名、平台）、写最小墓碑、
  把回执推进到 `complete`、把账号状态置为 `deleted`；事务提交成功后才返回 202。
- 重复事件幂等：保留首次 `deleted_at`；其他账号的设备与账号状态不受影响；重放会再次清掉
  墓碑后新增的设备元数据。
- 设备登记在单条 SQL 里检查墓碑、撤销状态与 16 台上限；墓碑存在时直接拒绝，不能并发重建元数据。
- 撤销只置 `revoked_at`，保留设备公钥/显示名；重登记已撤销设备返回 409 `device_revoked`，不能靠重登记复活。
- 设备登记请求体按字节流限长 **16 KiB**（`MAX_DEVICE_BODY_BYTES`）；任何未知字段（payload/content/body/…）400。
- 设备 API 拒绝任何未知字段；迁移脚本没有正文列，`test/no-payload.test.ts` 会检查表结构。

## 路由

| 方法 | 路径 | 行为 |
|---|---|---|
| GET | `/health` | 存活检查；不要求 D1 |
| POST | `/api/auth/events` | CausallyID RISC 账号删除事件（secevent+jwt、ES256、typ/iss/aud/subject）。校验失败 400 且零写入；同事务清设备、写墓碑、回执 `complete` 后 202；缺表/写入失败 503 |
| GET | `/api/me` | 需 CausallyID 访问令牌；返回 `sha256(sub)` 派生 `account_id` 与 `status`，不返回原始 sub |
| POST | `/api/devices` | scope `gleanit.devices.write`；登记/更新设备（幂等），活跃设备上限 16；请求体 16 KiB 上限；墓碑 410、已撤销 409 |
| GET | `/api/devices` | scope `gleanit.devices.read`；只列本账号活跃设备 |
| DELETE | `/api/devices/:id` | scope `gleanit.devices.write`；删除本账号设备，跨账号 404 |
| POST | `/api/devices/:id/revoke` | scope `gleanit.devices.write`；撤销本账号设备，跨账号 404；保留公钥/显示名 |
| GET | `/api/releases`, `/api/releases/latest`, `/dl/*` | 复用 `website/worker/release.ts` 的签名发布代理；不复制 SHA-256 校验或缓存 |

访问令牌先验 RS256 签名、issuer、受众与客户端；`deleted_subs` 有墓碑时返回 410。缺少 scope 时 403，
令牌缺失/无效时 401。公开的发布代理不要求登录，但同样受 Host allowlist 约束。

Host allowlist 按 `host[:port]` 精确匹配：生产只接受 `ALLOWED_HOSTS` 中的
`gleanit.plutokeating.beer` 与过渡期的 `quetzal.plutokeating.beer`；`localhost` / `127.0.0.1`
**仅在 `APP_ENV` 显式为 `development` 时**放行，缺失/空串/staging 都按生产处理。CORS 只放行 `CORS_ORIGINS`。

`wrangler.jsonc` 显式关闭 `workers_dev` 与 `preview_urls`：除同域 Worker Route 外没有可直接访问的
workers.dev 或预览入口。测试会读取实际配置断言这两个值。

## 绑定与资源

| 名称 | 值 |
|---|---|
| Worker | `gleanit-api` |
| D1 | `gleanit`，id `681b6ae5-7874-4091-a39b-141efc817202`，binding `DB` |
| Pages 项目 | `gleanit-web` |
| 自定义域 | `gleanit.plutokeating.beer` |
| CausallyID issuer | `https://id.causally.xyz` |
| 客户端 ID | `gleanit-runtime`, `gleanit-web` |
| 迁移 | `migrations/0000_meta.sql` |

R2 与 Durable Object 不在本 Worker 绑定；GleanIt 的 P2P payload 不经过云端。`GITHUB_TOKEN` 是可选的
Worker Secret，用于提高发布代理的 GitHub API 限额，不写进仓库。

## 尚未实现（完整 Task 4 未通过）

以下计划要求**尚未实现**，由后续切片处理，不能把当前 D1 切片当作完整 Task 4：

- Durable Object `DeviceRegistry` 与每用户元数据 DO。
- 签名设备名册的生成、轮换、吊销广播与设备间同步。
- 租约签发、续租、过期与租约元数据 API。
- P2P 发现/信令：候选端点、NAT 类型、心跳、打洞协同。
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

## 测试说明

- `test/auth-events.test.ts` 与 `test/devices.test.ts` 使用与 CausallyID 形状相同的合成令牌：
  访问令牌 RS256（含 `aud` 有效/错误、`client_id` 错误用例），删除事件 ES256（含 `aud`、`typ`、
  issuer、签名公钥错误用例）。**未对生产 luwu 签发的真实 token/aud 形式做在线验证**；
  上线前用真实生产令牌走一次 discovery/JWKS 验证。
- `test/workerd-deletion.test.ts` 用 Miniflare 起真实 workerd、执行 `0000_meta.sql`，验证删除事务、
  重复事件、其他账号隔离与墓碑后的登记护栏。Miniflare 以 loopback Host 进入 Worker，所以该测试
  显式使用 `APP_ENV=development`；Host allowlist 由 `test/host-cors.test.ts` 覆盖。
- 发布代理的 SHA-256 校验与撤销密钥保留规则未降低；本切片没有修改 `website/`。

## 部署与切换

1. 先构建 `website/` 并部署 Pages：`cd website && npm run build && npm run deploy:pages`。
2. 在 Cloudflare 控制台给 `gleanit-web` 绑定 `gleanit.plutokeating.beer`，验证静态页、`/install`、`_headers`、`_redirects`。
3. 部署 `gleanit-api`，确认 Route 只接管 `/api/*` 与 `/dl/*`；静态路径仍落到 Pages。
4. 验证账号删除事件返回 202、设备登记与 `/api/me`、`/api/releases/latest` 与 `/dl/*`。
5. 切换完成前保留旧 Worker `quetzalcoatl`（它当前同时托管静态资源与发布代理）；旧域 `quetzal.plutokeating.beer` 只对网站路径做 301，API 与发布路径单独处理。移除旧 Worker 是整个切换的最后一步。

本仓库本次只准备配置与迁移，不部署、不创建 Pages 项目、不改 DNS。
