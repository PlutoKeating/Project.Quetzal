# services/gleanit-api

GleanIt 的云端元数据 Worker。静态官网、文档与下载由 Cloudflare Pages 项目 `gleanit-web` 提供；
同域 `/api/*` 与 `/dl/*` 由本 Worker 的 Route 接管。二者使用自定义域 `gleanit.plutokeating.beer`。

## 边界

ADR-019 把 GleanIt 云端收缩为账号、设备登记、签名名册、租约与管理元数据：

- 只存 CausallyID `sub` 的 sha256（`sub_hash`）、设备 ID / 平台 / 公钥 / 显示名、删除墓碑与回执。
- 不存 conscience、长期记忆、关系、聊天、同步 payload 或加密 Packfile，也不把这些写进日志。
- 设备 API 拒绝任何未知字段；迁移脚本没有正文列，`test/no-payload.test.ts` 会检查表结构。

## 路由

| 方法 | 路径 | 行为 |
|---|---|---|
| GET | `/health` | 存活检查；不要求 D1 |
| POST | `/api/auth/events` | CausallyID RISC 账号删除事件（secevent+jwt、ES256、typ/iss/aud/subject）。校验失败 400 且零写入；墓碑与回执同批提交后 202；DB 缺失/写入失败 503 |
| GET | `/api/me` | 需 CausallyID 访问令牌；返回 `sha256(sub)` 派生 `account_id` 与 `status`，不返回原始 sub |
| POST | `/api/devices` | scope `gleanit.devices.write`；登记/更新设备（幂等），活跃设备上限 16 |
| GET | `/api/devices` | scope `gleanit.devices.read`；只列本账号活跃设备 |
| DELETE | `/api/devices/:id` | scope `gleanit.devices.write`；删除本账号设备，跨账号 404 |
| POST | `/api/devices/:id/revoke` | scope `gleanit.devices.write`；撤销本账号设备，跨账号 404 |
| GET | `/api/releases`, `/api/releases/latest`, `/dl/*` | 复用 `website/worker/release.ts` 的签名发布代理；不复制 SHA-256 校验或缓存 |

访问令牌先验 RS256 签名、issuer、受众与客户端；`deleted_subs` 有墓碑时返回 410。缺少 scope 时 403，令牌缺失/无效时 401。

Host allowlist 按 `host[:port]` 精确匹配：生产只接受 `ALLOWED_HOSTS` 中的 `gleanit.plutokeating.beer` 与过渡期的 `quetzal.plutokeating.beer`；`localhost` / `127.0.0.1` 仅在 `APP_ENV != production` 放行。CORS 只放行 `CORS_ORIGINS`。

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

R2 与 Durable Object 不在本 Worker 绑定；GleanIt 的 P2P payload 不经过云端。`GITHUB_TOKEN` 是可选的 Worker Secret，用于提高发布代理的 GitHub API 限额，不写进仓库。

## 本地

```bash
npm ci
npm test           # D1 用 node:sqlite 执行真实迁移；CausallyID 用本地假 issuer
npm run typecheck
npx wrangler deploy --dry-run   # 只验证打包，不发布
```

`npm run dev` 会把 `APP_ENV` 覆盖为 `development`，让 `localhost` / `127.0.0.1` 通过 Host allowlist；
生产配置固定 `APP_ENV=production`，只接受 `ALLOWED_HOSTS`。

迁移（生产执行需要维护者授权）：

```bash
npx wrangler d1 migrations apply gleanit --local
npx wrangler d1 migrations apply gleanit --remote
```

## 部署与切换

1. 先构建 `website/` 并部署 Pages：`cd website && npm run build && npm run deploy:pages`。
2. 在 Cloudflare 控制台给 `gleanit-web` 绑定 `gleanit.plutokeating.beer`，验证静态页、`/install`、`_headers`、`_redirects`。
3. 部署 `gleanit-api`，确认 Route 只接管 `/api/*` 与 `/dl/*`；静态路径仍落到 Pages。
4. 验证账号删除事件返回 202、设备登记与 `/api/me`、`/api/releases/latest` 与 `/dl/*`。
5. 切换完成前保留旧 Worker `quetzalcoatl`（它当前同时托管静态资源与发布代理）；旧域 `quetzal.plutokeating.beer` 只对网站路径做 301，API 与发布路径单独处理。移除旧 Worker 是整个切换的最后一步。

本仓库本次只准备配置与迁移，不部署、不创建 Pages 项目、不改 DNS。
