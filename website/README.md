# website/

GleanIt 的静态官网与发布镜像。Pages 官网独立构建；现有发布 Worker 继续提供安装脚本、版本列表和资产镜像。

## 结构

- `app/`：React Router（`ssr: false` + 预渲染）页面。
  - `lib/pages.ts`：站点地图的唯一真源（路由表、预渲染清单、文档侧栏与文档总览都读它）；
    `lib/moved.json` 是已删除页面的去向，构建时写进 `_redirects`。
  - `routes/`：每页一个目录，`route.tsx` 是版面，`i18n.ts` 是文案（`zh` / `en`，结构必须一致）。
  - `components/`：页面骨架（`SiteShell`）、文档三栏（`DocShell`）、内容块（`Blocks`）。
  - `diagrams/`：全部 SVG 图。每张图有宽、窄两版，按容器宽度切换。
  - `i18n/hub.ts`：全站唯一一处提到官方 Hub 的句子。
  - `site.css`：版面胶水（见下面「视觉语言」）。
- `worker/`：Cloudflare Worker。`/dl/<tag>/<asset>` 在转发 GitHub 资产的同时计算 SHA-256，
  与发布 JSON 的 `digest` 不符就让流出错且不缓存；`/api/releases[/latest]` 镜像 GitHub 并按 npm 版本封顶；
  `/install` 来自构建时烘焙的 `../scripts/install.sh`。
- `scripts/gen-install-bundle.mjs`：把安装脚本嵌入 Worker（`worker/generated/`，已 gitignore）。
- `scripts/postbuild.mjs`：404、`/install` 静态兜底、`_headers`、`_redirects`、逐页 CSP、canonical、sitemap，
  以及对每个产物页面的骨架断言。
- `shared/releases.ts`：Worker 与下载页共用的版本比较、封顶与资产命名规则。

## 视觉语言

唯一的视觉语言是 `../packages/design-system`（「五彩斑斓的黑」）。官网不另存副本：

所有页面共用页首的亮点、下载、语言直链和日/月按钮。官网默认深色，按钮原地切换深浅色；中英文页面共享同源选择，旧 `morning` 存储在首次读取时迁移为 `light`。`vite.config.ts` 仅取共享浅色样式的调色变量，保留深色版式及光效结构，不影响其他应用。页脚的 About Us、Terms & Conditions、Privacy Policy 分别指向本语言的 `/about`、`/terms`、`/privacy` 页面。

- 样式：`app/root.tsx` 直接引入设计系统的 `styles.css`（tokens 与全部 `.qz-*` 组件）。
- 字体与光学脚本：构建时由 Vite 从设计系统目录取进产物，`postbuild` 逐字节比对。
- `app/site.css` 只放设计系统尚未提供的「怎么摆」：只用 `--qz-*` token、只定义 `.site-*` 类、
  不出现颜色字面量、不改写任何 `.qz-*` 组件。
- 图里的颜色一律引用 token；`diagrams.md` 规定而尚无 token 的两个值集中在 `app/diagrams/kit.tsx`。

页面骨架：`.qz-optical-horizon` 与 `.qz-grain` 是 `<body>` 最前面的两个子元素，内容包在 `.qz-page` 里；
文档页是阅读模式（地平线加 `is-reading`，三栏：`.qz-sidenav` / `.qz-prose` / `.qz-toc`）。

### 缺口（应回写进设计系统的东西）

`site.css` 里的每一类都对应设计系统的一个缺口，稳定后应搬回 `packages/design-system` 并从这里删掉：

- 文档三栏的外壳：栅格、侧栏与目录的吸顶、窄屏时侧栏收成菜单、上一页与下一页。
- 阅读模式的导航栏（阅读刻度的 token 已有，没有使用它们的组件类）。
- 图的宽窄两版切换，以及图与栅格连成一体时的无留白变体。
- 长文之外的行内代码样式（现在行内代码只在 `.qz-prose` 里有样式）。
- 图的两个颜色 token：画布边界线 `rgba(255,255,255,0.08)` 与偏离路径 `#737373`。
- Quetzalcoatl 自己的产品标记（现在的 favicon 是一个临时的字母形）。

## 本地

```bash
npm ci
npm run dev        # 预渲染站点的开发服务器
npm test           # Worker、页面不变量与源码不变量（vitest）
npm run build      # 输出到 build/client
npm run preview    # wrangler dev（本地 Worker + 静态资源）
npm run check      # typecheck + test + build
```

深浅色回归：在安装了 Playwright Chromium 的 QA 环境运行 `node scripts/theme-browser.cjs <站点来源> <证据目录>`（Playwright 不在生产构建依赖中）。它逐页比较两种宽度的元素边框盒、布局、字形样式与前后伪元素，保存整页截图和正文/代码样本，并验证偏好迁移及导航、焦点、草稿与滚动位置。

## 部署

### Git Pages 官网 `gleanit-site`

`gleanit.plutokeating.beer` 由 `gleanit-site` 提供静态页面。Cloudflare Pages 连接 GitHub `PlutoKeating/Project.GleanIt` 的 `feature/product-family` 分支；根目录 `website`，构建命令 `npm run build:pages`，输出目录 `pages-build/client`（相对于根目录）。推送其生产分支会触发发布；本地验收只运行：

```bash
npm ci
npm run build:pages
```

从干净 checkout 的 `website/` 执行。构建检查输出目录的文件类型与路径；发现 `_worker.js`、`.env` 或 `.map` 等非站点文件会报错。产物测试读取安装脚本、响应头、跳转规则与中英文下载页；缺少产物就失败。构建不申请绑定、不上传，也不改变旧站的 `build/client/`。

本地检查 Pages 响应头与跨域下载时，从仓库外的空目录运行 `npx wrangler@4.170.0 pages dev /绝对路径/website/pages-build/client`。`npm run preview` 预览的是旧 Worker，不用于这项验收。

本候选的下载页、安装命令与 canonical 均使用 `gleanit.plutokeating.beer`。页面只读该域的 `/api/releases`，默认 stable，可选 preview；目标架构明确缺包时先显示补位原因和实际版本。失败显示重试，不访问其他发行源。正式域的 `/install` 由 Pages 提供：`postbuild.mjs` 从 `../scripts/install.sh` 直接复制到 `pages-build/client/install`，无需提交生成文件。旧 Worker 的烘焙副本不参与正式域请求。上线前须完成[发行联合验收](../docs/RELEASE.md#发行联合验收)；本地构建不表示已切换线上服务。

### 旧 Worker 构建

`npm run build` 仍生成 `build/client/`。以下说明仅适用于旧 Worker 的历史路由；新官网和 `gleanit-api` 不调用该镜像。`wrangler.jsonc` 保留旧 Worker 的入口与绑定。

**下载返回 `502 release metadata unavailable` 时**：先看发布 Worker 的 `release tag lookup` 日志。日志只记录 HTTP 状态、网络错误或无效 JSON；本机能读 GitHub tag、官网列表返回 200，都不能说明 Worker 能读该 tag。`X-Upstream: stale` 是供页面展示的七天副本，不能验证安装包。

- 每次下载先查询固定仓库的 GitHub tag。临时断网或返回 5xx 时，只追加一次公开 GitHub 发布列表请求（最近 30 条）。若已有五分钟内的列表和对应的 GitHub ETag，使用条件请求；只有 GitHub 返回匹配的 304 才可复用该列表。当次无法确认、明确限流或要求稍后重试时，保持关闭。至多 1 MiB 的文件整体验证后可按摘要缓存；更大的包每次从 GitHub 流式核对，不写字节缓存。
- 若日志显示 401 / 权限类 403，由发布负责人核对目标 Worker 的 GitHub 授权；限流时遵守 GitHub 的重试窗口。不要把令牌、完整请求头或上游响应写入日志。安装器可回退到 GitHub 直连，仍须验证签名和 SHA-256。
- tag 返回 404/410、转为草稿、缺少同版本平台包或签名清单文件时，当前节点拒绝下载，并记录五分钟的列表回退禁用期。实时 tag 查询成功可提前恢复；节点间不共享撤回记录。内部的七天字节缓存不能独自授权下载。紧急撤回时按[发版回滚说明](../docs/RELEASE.md)处理；更新前客户端已缓存或保存的旧文件无法追回。
- 发布验收须对 `/dl/<tag>/<asset>` 做完整 GET，将收到的字节与公开 GitHub tag 的 `assets[].digest` 比对，再按[签名验证步骤](../docs/RELEASE.md#5-验证签名任何人不依赖-github-账号)验证清单和包。仅 HEAD、状态码或 `X-Digest` 均不够。

需要 Cloudflare 凭据（`wrangler login` 或 `CLOUDFLARE_API_TOKEN`，不要写进仓库）。

可选 Secret：

```bash
npx wrangler secret put GITHUB_TOKEN   # 提高 GitHub API 限额；不设也能工作
```

`sitemap.xml` 与 canonical 使用 `SITE_ORIGIN`（默认 `https://gleanit.plutokeating.beer`）：

```bash
SITE_ORIGIN=https://example.com npm run build
```

## 不变量

- `wrangler.jsonc` 的 `run_worker_first` 必须列出 Worker 接管的每个路径（`/dl/*`、`/api/*`、`/install`）。
  新增类似路径时同时改这里与 `scripts/postbuild.mjs` 的静态兜底。
- 站点不加载任何第三方脚本、字体或 CDN；CSP 由 Worker 响应头与每页 `<meta>` 两层组成，
  每页内联脚本的 sha256 在 `postbuild` 里注入并断言，漏一个就让构建失败。
- `/api/releases/latest` 只从同时带 `SHA256SUMS` 与 `SHA256SUMS.sig` 的发布里挑，
  避免安装器默认装到一个没有签名条目的版本。
- 文案只写本次发版确实有的功能；`app/site.test.tsx` 逐页检查（不出现已删除的功能、每页至多一个白色主按钮、
  两种语言结构一致、站内链接都指向存在的页面）。
