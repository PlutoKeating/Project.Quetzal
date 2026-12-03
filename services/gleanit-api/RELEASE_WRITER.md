# 官方发行写入合同 v1（本地候选，未部署）

仅在现有 `gleanit-api` 的 `/api/distribution/v1/writer/*` 接收写入。writer 只拿 `RELEASES` 和发行能力令牌，沿用 reader 的索引验证、同一内置 Ed25519 公钥、同 tag 清单解析和原生 R2 SHA-256 回读。CI 不需要 Cloudflare 账号令牌、S3 key、D1、业务桶、部署权、签名私钥或撤回权。禁止桶公开访问、生命周期清理、旁路写入及缓存 writer 响应。不要新建 Worker。

## 生产者接线

生产者 `02f6b9d5` 的 `publish-r2` 与 `publish-github` 都从 `needs.sign.outputs.artifact_id` 下载同一不可变 artifact，`digest-mismatch: error`。两个 job 各自只等待签名。上线前为 `gleanit-official-release` 配置受保护 tag 和人工审批：维护者按发行顺序一次放行一个 R2 job，从 begin 到 clean 完成后再放行下一个；跨 tag 不能依赖按 ref 分组的 workflow 并发控制排序。

`publish-r2` 的两个实际步骤：

```sh
python3 scripts/release_producer.py r2-plan dist --tag "$GITHUB_REF_NAME" \
  --commit "$GITHUB_SHA" --run-id "$GITHUB_RUN_ID" --artifact-id "$ARTIFACT_ID" > "$RUNNER_TEMP/gleanit-release.json"
python3 scripts/release_writer.py publish "$RUNNER_TEMP/gleanit-release.json" dist
```

仅向第二步提供 `GLEANIT_WRITER_ORIGIN=https://gleanit.plutokeating.beer` 和受保护 environment secret `GLEANIT_PUBLISH_TOKEN`（Worker secret `RELEASE_PUBLISH_TOKEN`）。CI runner 不跟重定向，不拉外部 URL，不解析源码重造清单。每个 token 独立随机 32 字节、无填充 base64url；未配置、格式不符或复用同一 token 均拒绝该能力。`GLEANIT_WITHDRAW_TOKEN`、`GLEANIT_GC_TOKEN` 分别对应 `RELEASE_WITHDRAW_TOKEN`、`RELEASE_GC_TOKEN`，仅限运维。不要将 secret 值填入 Wrangler vars 或仓库。

在同一窄前缀下：

| 方法 / 路径 | 能力 | 作用 |
|---|---|---|
| POST `begin/<tag>` | publish | body 是生产者原 plan；`X-Release-Sums` = 原始清单的 base64，`X-Release-Signature` = 原始单行 base64 签名文本。逐项校验同 tag、commit、13 件原名、摘要与两件元数据；建立不可变批次回执，写入两件签名元数据。 |
| PUT `file/<tag>/<name>` | publish | 仅收回执内 13 件之一；流式正文，`Content-Length` 等于 plan size；create-only PUT 传 R2 原生 SHA-256。复用字节须原生 SHA 与大小均相符。 |
| POST `commit/<tag>` | publish | 回读两件签名元数据，重验签名、15 件原生摘要及大小、待保留槽。仅用当前 ETag 整体切索引。返回新索引，或同一批次仍在槽内的确认。 |
| POST `clean/<tag>` | publish | 只清该在槽批次回执记载的退场 tag，读取最新索引和退场批次的不可变回执。提交成功、清理成功分别确认。 |
| POST `withdraw/<tag>` | withdraw | 先记永久禁发标记，再条件推进代数且清空匹配槽；也可封禁未完成批次。不改其他槽或 GitHub。409 时重试同一 tag；收到 200 后回读公开索引。 |
| POST `gc/<tag>` | gc | 无需另发新版。只处理回执准入代数已经过期且当前两槽均未引用的 tag；删前核对全部已存在的列名对象、writer 归属标记、原生 SHA 和大小。不遍历/删除未知键、回执、墓碑或业务数据。 |

全部端点要求 `Authorization: Bearer <对应 token>`。只在 200 后确认对应阶段；中断从原 run、同一 artifact 重试整条 runner 命令。只读和写入路径不以 GitHub、npm 或另一产品的私有实现作依赖。

## 初始化、轮转与失败恢复

仅为**全新、已确认空的发行专桶**由维护者一次性 create-only 写入 `channels.json`：

```json
{"schemaVersion":1,"product":"gleanit","generation":1,"lastSequence":0,"stable":null,"preview":null}
```

索引缺失、损坏、缺序号水位均拒绝写入，不能用 CI 自动初始化；非空旧桶须先核对及迁移历史回执/禁发记录，不允许用空索引覆盖。`generation` 是每次成功变更的代数；`lastSequence` 只在新批次成功发布时加一，撤回不降低。首次仅填 preview，再发则旧 preview 进 stable，新版进 preview。若 preview 已撤且尚有 stable，保留该 stable；后缀和 run/artifact ID 不决定序号。

`writer/v1/receipts/<tag>` 钉住原始计划及准入代数。两个批次竞争同一代时只有一个能提交，另一个过期后不能自动换代重播，须维护者处置（新批次使用新 tag）。索引推进后，迟到的同 tag 提交只能确认仍在槽的相同回执，不能轮转或复活。`writer/v1/withdrawn/<tag>` 与回执永久保留。撤回期间 CAS 失败不算撤回完成；不允许手工回滚/删除索引或回执。有在途 PUT 时待传输停止再独立 GC；保留原件、人工确认归属后才处理冲突对象。

```sh
python3 scripts/release_writer.py withdraw v2.1.6    # 仅运维，先确认目标环境与 tag
python3 scripts/release_writer.py gc v2.1.6          # 不需 CI artifact/发布能力；不推进代数
```

## 集中验收（本阶段未执行）

1. 合入生产者、writer 与 reader 后，用锁定依赖、Node 24、Python ≥3.11、OpenSSL 和 Bash 在本地运行：

   ```sh
   python3 -B scripts/tests/release_producer_test.py -v
   (cd services/gleanit-api && npm ci && npm run typecheck && npm test -- test/release-writer.test.ts test/release-delegation.test.ts)
   ```

   合成用例在临时 producer/Worker 替换公钥，使用真实签名脚本、plan CLI、runner、workerd 和 R2。测试钥不通过 Worker 配置注入。涵盖三版及两普通 tag 的轮转、签名/commit 不符、缺件、跨权、并发提交、重试、撤回和 GC。

2. 真包：从公开 GitHub Release 取 `v2.1.5`、`v2.1.6` **全部原件**和原始签名，按真实 tag/commit/run/artifact ID 生成 A、B plan；不重新构建或签名，也不需要 GitHub token。先执行：

   ```sh
   bash scripts/tests/official_release_final.sh public "$WORK/public-releases"
   ```

   再用 `wrangler.releases.example.jsonc` 在独立本地持久化目录创建空测试桶、初始化上面的索引并设置临时独立能力，通过 `wrangler dev --local` 启动未替换公钥的 Worker。设 `GLEANIT_WRITER_ORIGIN=http://127.0.0.1:<本地端口>`、`GLEANIT_PUBLISH_TOKEN`，执行：

   ```sh
   python3 scripts/tests/release_writer_archives.py \
     "$WORK/public-releases/v2.1.5.json" "$WORK/public-releases/v2.1.5" \
     "$WORK/public-releases/v2.1.6.json" "$WORK/public-releases/v2.1.6"
   ```

   脚本拒绝非回环入口；它经真实 runner 导入，核对两槽顺序并逐件下载全部 30 个对象验证 SHA/字节数。随后按仓库 `docs/RELEASE.md` 从同一 Pages `/install` 做两架构安装。实包不可得、原始 artifact 身份不可核实、原生架构不可运行时记录阻塞，不以合成结果替代。

3. 生产切换前另行授权绑定独立桶与窄路由、配置 secrets 与受保护 job；核对最大实际单包能通过账号的 Worker HTTP body 上限，R2 create-only/ETag/原生校验与撤回缓存行为符合隔离环境实测。单请求超限必须停发，本协议未实现 multipart。未修改默认部署配置、生产桶或 Route。

## 控制面待办（均需维护者另行授权）

仓库内 `wrangler.production.jsonc` 已声明私有 `gleanit-releases` 的 `RELEASES` 绑定及正式域 `/api/*`、`/dl/*` Route；本地代码不补做线上配置。上线前按下列顺序操作：

1. 在 Cloudflare R2 确认 `gleanit-releases` 是 GleanIt 独立发行桶且没有未知对象；在发布能力尚未配置、没有并发 writer 时，仅一次写入“初始化、轮转与失败恢复”中的 genesis `channels.json`，随后回读逐字节核对。已有对象或索引时停止，不覆盖、不重置代数。
2. 分别生成三个独立的 32 字节 base64url 能力（`python3 -c 'import secrets; print(secrets.token_urlsafe(32))'`，每次单独执行），在 `gleanit-api` Worker Secrets 中设置 `RELEASE_PUBLISH_TOKEN`、`RELEASE_WITHDRAW_TOKEN`、`RELEASE_GC_TOKEN`。三值不得相同，不写入 Wrangler vars、文件或命令历史。
3. 在 GitHub → Settings → Environments 新建 `gleanit-official-release`：Required reviewers 只选维护者；Deployment branches and tags 设为 Selected branches and tags，并仅允许 `v*` tag；关闭管理员绕过。该 environment 只设置 `GLEANIT_PUBLISH_TOKEN`，值与 Worker 的 `RELEASE_PUBLISH_TOKEN` 相同。撤回与 GC 能力不进入 GitHub Actions。
4. 先执行 `npm ci && npm run build:worker`；经维护者授权后才运行 `npm run deploy` 部署 `gleanit-api`。部署后从正式域确认 writer 未带令牌返回 401、空索引的 `/api/releases/latest` 返回 404、频道端点返回签名合同规定的 `none`，不用生产令牌做探测。
5. 未来新 tag 的 `publish-github` 可独立完成 GitHub 留档；`publish-r2` 必须等待 environment 人工批准，并按 tag 顺序一次放行一个。只重试原 run 的失败目标 job。撤回、GC 分别在运维终端注入对应能力后执行，互不复用。

## 2026-12-03 生产控制面启用证据

- 源码与远端：从 `main` 的 `1765287ed8c1484d0e5af273335545fbe4c327c8` 原子快进 `origin/main`、`origin/release/gleanit-worker-prod` 与 Pages 生产分支 `origin/feature/product-family`；没有创建或推送 tag。
- 上线前门禁：`gleanit-api` 69 个测试、TypeScript typecheck、Wrangler production dry-run 通过；官网 `build:pages` 生成 33 页并通过 5 个产物测试；发行适配器 8 个测试与 6 项文档门禁通过。
- GitHub environment：创建 `gleanit-official-release`，required reviewer 仅 `PlutoKeating`（用户 ID `62868186`），自审允许、管理员绕过关闭，部署策略仅一条 tag 规则 `v*`。Environment secret 只有 `GLEANIT_PUBLISH_TOKEN`。
- 能力轮换：重新生成三个互不相同的 32 字节 base64url 能力；Cloudflare Worker secret 分别为 `RELEASE_PUBLISH_TOKEN`、`RELEASE_WITHDRAW_TOKEN`、`RELEASE_GC_TOKEN`，GitHub environment 的 publish 能力与 Worker 同轮写入。过程未读取旧值，临时文件以 `0600` 创建并在写入后销毁；撤回与 GC 能力未进入 GitHub。
- Worker：生产版本 `f83b4659-d02e-4d46-a22f-d9d215bb8627`，tag `1765287e`，部署消息钉住完整提交。回滚点为能力轮换完成、代码仍为上一版的 `4ce1963a-125e-4caf-a87f-768f9188543f`。中间版本 `e9eed4ae-0756-4a6a-aec0-801a96526322` 的部署消息误记了完整提交，随即由正确版本替换；两次部署均未调用发行写接口或改 R2。
- Pages：生产部署 `c3556588-6212-4ca0-a170-3460ee3c1eae` 来自 `feature/product-family@1765287e`；前一生产回滚点为 `6d9fb6f3-faf4-46b0-b876-b646098ecb6e`（`4da4bfe`）。正式域 `/install` 与当前 `scripts/install.sh` 逐字节一致，SHA-256 为 `a5d7223b8be3c9f73f837d89e482cf4106744e9256a617d0dfc891d118dee02f`。
- 正式域回读：匿名 `POST /api/distribution/v1/writer/begin/v9.9.9` 返回 401；`/api/releases` 保持 generation 3，stable=`v2.1.5`（sequence 1、15 件），preview=`v2.1.6`（sequence 2、15 件）；两架构频道均保持对应 tag。未使用 publish 能力发批次，未执行 withdraw/GC，未调用 R2 put/delete，现有索引与对象不变。
- 证据边界：本次没有创建未来 tag，因此没有 `publish-github` 与 `publish-r2` 在新 tag run 中各自成功的运行证据；workflow 合同与本地真实原件演练不能替代这项线上证据。
