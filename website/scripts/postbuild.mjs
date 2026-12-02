#!/usr/bin/env node
// 构建后处理：
//   1. 预渲染的 /404 与 /en/404 复制为 404.html 与 en/404.html（Workers 静态资源的 not_found_handling 取最近的一份）
//   2. 把 scripts/install.sh 再放一份到站点根（/install）；
//      Worker 的 run_worker_first 会先接管这个路径，静态副本只是边缘/直连兜底，内容同源同字节
//   3. _headers：全站安全响应头（CSP 的 script-src 在下面逐页用 <meta> 收紧到 sha256）
//   4. _redirects：已删除页面的旧地址 301 到新页面（清单在 app/lib/moved.json）
//   5. 每个 HTML 的 <head> 最前面插入按页计算的内联脚本 CSP（含每个内联脚本的 sha256），
//      并补 <link rel="canonical">；hreflang 由 app/root.tsx 在渲染时输出
//   6. 断言每页 CSP 覆盖了该页所有内联脚本（漏一个就会被浏览器拦掉，宁可构建失败）
//   7. 断言每页的骨架符合设计系统：<body> 最前面是光学地平线与胶片颗粒，内容包在 .qz-page 里，
//      至多一个白色主按钮；光学脚本与字体确实从 packages/design-system 进了产物
//   8. sitemap.xml / robots.txt
import { createHash } from "node:crypto";
import { copyFileSync, existsSync, readFileSync, readdirSync, statSync, writeFileSync } from "node:fs";
import { join, relative } from "node:path";
import { fileURLToPath } from "node:url";

const standalone = process.env.VITE_GLEANIT_PAGES === "1";
const client = fileURLToPath(new URL(standalone ? "../pages-build/client" : "../build/client", import.meta.url));
const officialOrigin = "https://quetzal.plutokeating.beer";
const origin = standalone ? officialOrigin : process.env.SITE_ORIGIN ?? officialOrigin;
const connectSrc = `connect-src 'self' ${standalone ? officialOrigin : "https://api.github.com https://registry.npmjs.org"}`;

// 两种语言各一份 404.html：Workers 静态资源对不存在的地址取「最近的」404.html，/en/ 下的取英文那一份。
for (const dir of ["", "en"]) {
  const notFound = join(client, dir, "404", "index.html");
  if (!existsSync(notFound)) throw new Error(`postbuild: missing prerendered 404 at ${notFound}`);
  copyFileSync(notFound, join(client, dir, "404.html"));
}

{
  const from = fileURLToPath(new URL("../../scripts/install.sh", import.meta.url));
  if (!existsSync(from)) throw new Error(`postbuild: missing ${from}`);
  copyFileSync(from, join(client, "install"));
}

const CF_CSP = [
  "default-src 'self'",
  "script-src 'self' 'unsafe-inline'",
  "style-src 'self' 'unsafe-inline'",
  "img-src 'self' data:",
  "font-src 'self'",
  connectSrc,
  "object-src 'none'",
  "frame-ancestors 'none'",
  "base-uri 'none'",
  "form-action 'self'",
].join("; ");

const securityHeaders = [
  `Content-Security-Policy: ${CF_CSP}`,
  "Strict-Transport-Security: max-age=31536000; includeSubDomains",
  "X-Content-Type-Options: nosniff",
  "Referrer-Policy: strict-origin-when-cross-origin",
  "Permissions-Policy: camera=(), microphone=(), geolocation=(), payment=(), usb=()",
];

writeFileSync(
  join(client, "_headers"),
  [
    "/*",
    ...securityHeaders.map((h) => `  ${h}`),
    "/install",
    "  Content-Type: text/plain; charset=utf-8",
    "  Cache-Control: public, max-age=300",
    "",
  ].join("\n"),
);

// 已删除页面的旧地址：301 到接替它的页面，中文与 /en 各一条。
const moved = JSON.parse(readFileSync(fileURLToPath(new URL("../app/lib/moved.json", import.meta.url)), "utf8"));
writeFileSync(
  join(client, "_redirects"),
  moved.flatMap(([from, to]) => [`${from} ${to} 301`, `/en${from} /en${to} 301`]).join("\n") + "\n",
);

const INLINE = /<script(?![^>]*\bsrc=)[^>]*>([\s\S]*?)<\/script>/g;
const sha = (s) => `'sha256-${createHash("sha256").update(s, "utf8").digest("base64")}'`;

const pages = [];
const walk = (dir) => {
  for (const name of readdirSync(dir)) {
    const path = join(dir, name);
    if (statSync(path).isDirectory()) walk(path);
    else if (name.endsWith(".html")) pages.push(path);
  }
};
walk(client);

const urlFor = (file) => {
  const rel = relative(client, file).replace(/\\/g, "/");
  const noIndex = rel.replace(/index\.html$/, "").replace(/\.html$/, "");
  return `${origin}/${noIndex}`.replace(/\/+$/, "") + (noIndex === "" ? "/" : "");
};

const isErrorPage = (file) => file.endsWith("404.html") || file.includes("/404/") || file.includes("__spa-fallback");

let touched = 0;
for (const file of pages) {
  let html = readFileSync(file, "utf8");
  const hashes = new Set();
  for (const match of html.matchAll(INLINE)) hashes.add(sha(match[1] ?? ""));
  const csp = [
    "default-src 'self'",
    `script-src 'self' ${[...hashes].join(" ")}`.trim(),
    "style-src 'self' 'unsafe-inline'",
    "img-src 'self' data:",
    "font-src 'self'",
    connectSrc,
    "object-src 'none'",
    "base-uri 'none'",
    "form-action 'self'",
  ].join("; ");
  const meta = `<meta http-equiv="Content-Security-Policy" content="${csp}">`;
  html = html.replace(/<head>/i, `<head>${meta}`);
  if (!isErrorPage(file)) {
    html = html.replace(/<\/head>/i, `<link rel="canonical" href="${urlFor(file)}"></head>`);
  }
  // Anti-regression: the CSP must cover every inline script on this page (no missing hash).
  for (const match of html.matchAll(INLINE)) {
    if (!csp.includes(sha(match[1] ?? ""))) throw new Error(`postbuild: inline script on ${file} is outside the CSP`);
  }
  // 设计系统的页面骨架：两层光学层是 <body> 最前面的两个子元素，内容包在 .qz-page 里。
  if (!file.includes("__spa-fallback")) {
    if (!/<body[^>]*><div class="qz-optical-horizon(?: is-reading)? qz-dusk" aria-hidden="true"><\/div><div class="qz-grain" aria-hidden="true"><\/div><div class="qz-page/.test(html)) {
      throw new Error(`postbuild: ${file} does not start with the optical horizon, the grain and .qz-page`);
    }
    if ((html.match(/class="qz-btn-white/g) ?? []).length > 1) throw new Error(`postbuild: ${file} has more than one white primary button`);
    if (!/<script src="\/assets\/optics-[\w-]+\.js" defer=""><\/script>/.test(html)) throw new Error(`postbuild: ${file} does not load the optics script`);
    if (/qz chat/.test(html)) throw new Error(`postbuild: ${file} mentions qz chat`);
    const title = html.match(/<title>([^<]*)<\/title>/i)?.[1] ?? "";
    if (!title.includes("GleanIt") || title.includes("Quetzalcoatl")) throw new Error(`postbuild: ${file} has the wrong <title> (${title})`);
    const siteName = html.match(/<meta property="og:site_name" content="([^"]*)"/i)?.[1];
    if (siteName !== "GleanIt") throw new Error(`postbuild: ${file} has the wrong og:site_name (${siteName})`);
  }
  writeFileSync(file, html);
  touched += 1;
}

// 光学脚本与字体必须原样来自设计系统：逐字节比对，防止官网里悄悄长出第二份。
const system = fileURLToPath(new URL("../../packages/design-system", import.meta.url));
const assets = readdirSync(join(client, "assets"));
const optics = assets.find((name) => /^optics-[\w-]+\.js$/.test(name));
if (!optics || !readFileSync(join(client, "assets", optics)).equals(readFileSync(join(system, "scripts", "optics.js")))) {
  throw new Error("postbuild: the optics script in the build is not the design system's scripts/optics.js");
}
const favicon = readFileSync(join(client, "favicon.svg"), "utf8");
if (!favicon.includes('aria-label="GleanIt"') || favicon.includes("Quetzalcoatl")) {
  throw new Error("postbuild: favicon.svg does not carry the public GleanIt name");
}
for (const font of readdirSync(join(system, "fonts")).filter((name) => name.endsWith(".woff2"))) {
  const stem = font.replace(/\.woff2$/, "");
  const built = assets.find((name) => name.startsWith(`${stem}-`) && name.endsWith(".woff2"));
  if (!built || !readFileSync(join(client, "assets", built)).equals(readFileSync(join(system, "fonts", font)))) {
    throw new Error(`postbuild: font ${font} in the build is not the design system's copy`);
  }
}
for (const license of ["LICENSE-jetbrains-mono.txt", "LICENSE-sora.txt"]) {
  copyFileSync(join(system, "fonts", license), join(client, "assets", license));
}

const urls = pages
  .filter((f) => !isErrorPage(f))
  .map(urlFor)
  .sort();
const sitemap = [
  '<?xml version="1.0" encoding="UTF-8"?>',
  '<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">',
  ...urls.map((u) => `  <url><loc>${u}</loc></url>`),
  "</urlset>",
  "",
].join("\n");
writeFileSync(join(client, "sitemap.xml"), sitemap);
writeFileSync(join(client, "robots.txt"), `User-agent: *\nAllow: /\nSitemap: ${origin}/sitemap.xml\n`);

// 两个站点都需要安装脚本、响应头和重定向规则。
for (const name of ["install", "_headers", "_redirects"]) {
  if (!existsSync(join(client, name))) throw new Error(`postbuild: missing ${name} in the Pages output`);
}

console.log(`postbuild: ${touched} pages got a per-page CSP and passed the shell check, ${urls.length} URLs in sitemap.xml, ${moved.length * 2} redirects`);

// Pages 会把 _worker.js 当作可执行入口；只接受预渲染页面和本站实际使用的静态资源。
if (standalone) {
  const allowed = /^(?:_headers|_redirects|favicon\.svg|install|robots\.txt|sitemap\.xml|__spa-fallback\.html|(?:en\/)?404\.html|(?:[a-z0-9-]+\/)*index\.html|assets\/LICENSE-(?:jetbrains-mono|sora)\.txt|assets\/(?:entry\.client|[\w-]+)-[\w-]+\.(?:css|js|woff2))$/;
  for (const entry of readdirSync(client, { recursive: true, withFileTypes: true })) {
    const path = relative(client, join(entry.parentPath, entry.name));
    if (entry.isDirectory() && /^(?:assets|en|docs|download|404)(?:\/[a-z0-9-]+)*$/.test(path)) continue;
    if (!entry.isFile() || !allowed.test(path)) throw new Error(`Unexpected Pages artifact: ${path}`);
  }
  console.log(`Pages static upload directory: ${client}`);
}
