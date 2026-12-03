// 页面不变量：把每个页面 × 每种语言渲染成静态 HTML，逐页检查骨架、设计系统硬规则与文案事实。
// 构建产物上的同类断言在 scripts/postbuild.mjs（那里看到的是真正的 <body>）。
import { existsSync, readFileSync, readdirSync } from "node:fs";
import { fileURLToPath } from "node:url";
import type { ComponentType } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { MemoryRouter } from "react-router";
import { describe, expect, it } from "vitest";
import { CommandBar } from "./components/CommandBar";
import { OpticalLayers, SiteShell } from "./components/SiteShell";
import { GITHUB_RELEASES_API, NPM_PACKAGE } from "@shared/releases";
import { INSTALL_COMMAND, LANGS, SITE_ORIGIN, type Lang, localized } from "./i18n/core";
import { officialHubNote } from "./i18n/hub";
import type { Block, Messages } from "./lib/content";
import { DOC_NAV, MOVED, NOT_FOUND_PATHS, PAGE_PATHS, isReadingPath, prerenderPaths } from "./lib/pages";
import Connect from "./routes/docs/connect/route";
import { messages as connectMessages } from "./routes/docs/connect/i18n";
import Devices from "./routes/docs/devices/route";
import { messages as devicesMessages } from "./routes/docs/devices/i18n";
import Export from "./routes/docs/export/route";
import { messages as exportMessages } from "./routes/docs/export/i18n";
import Governance from "./routes/docs/governance/route";
import { messages as governanceMessages } from "./routes/docs/governance/i18n";
import InHost from "./routes/docs/in-host/route";
import { messages as inHostMessages } from "./routes/docs/in-host/i18n";
import DocsIndex, { meta as docsMeta } from "./routes/docs/index/route";
import { messages as indexMessages } from "./routes/docs/index/i18n";
import Install from "./routes/docs/install/route";
import { messages as installMessages } from "./routes/docs/install/i18n";
import SelfHostHub from "./routes/docs/self-host-hub/route";
import { messages as hubMessages } from "./routes/docs/self-host-hub/i18n";
import Trust from "./routes/docs/trust/route";
import { messages as trustMessages } from "./routes/docs/trust/i18n";
import Download, { AssetDownload, assetActionLabel, meta as downloadMeta, releaseRegionProps, releaseStatus } from "./routes/download/route";
import { messages as downloadMessages } from "./routes/download/i18n";
import Home, { meta as homeMeta } from "./routes/home/route";
import NotFound, { meta as notFoundMeta } from "./routes/not-found";
import Info, { meta as infoMeta } from "./routes/info/route";

const DOC_PAGES: Record<string, { Page: ComponentType; messages: Messages }> = {
  "/docs": { Page: DocsIndex, messages: indexMessages },
  "/docs/start/install": { Page: Install, messages: installMessages },
  "/docs/start/connect": { Page: Connect, messages: connectMessages },
  "/docs/guide/in-host": { Page: InHost, messages: inHostMessages },
  "/docs/guide/governance": { Page: Governance, messages: governanceMessages },
  "/docs/guide/devices": { Page: Devices, messages: devicesMessages },
  "/docs/guide/export": { Page: Export, messages: exportMessages },
  "/docs/guide/trust": { Page: Trust, messages: trustMessages },
  "/docs/advanced/self-host-hub": { Page: SelfHostHub, messages: hubMessages },
};

const TOP: Record<string, ComponentType> = { "/": Home, "/download": Download, "/about": Info, "/privacy": Info, "/terms": Info };

type Rendered = { path: string; bare: string; lang: Lang; html: string; text: string; kind: "landing" | "info" | "doc" | "missing" };

function render(path: string, Page: ComponentType): string {
  return renderToStaticMarkup(
    <MemoryRouter initialEntries={[path]}>
      <OpticalLayers reading={isReadingPath(path)} />
      <SiteShell>
        <Page />
      </SiteShell>
    </MemoryRouter>,
  );
}

/** 去掉标签与注释，只留访客读到的字（含 aria-label 之外的全部文本）。 */
function textOf(html: string): string {
  return html
    .replace(/<!--[\s\S]*?-->/g, "")
    .replace(/<[^>]+>/g, " ")
    .replace(/&gt;/g, ">")
    .replace(/&lt;/g, "<")
    .replace(/&amp;/g, "&")
    .replace(/&quot;/g, '"')
    .replace(/&#x27;/g, "'");
}

const pages: Rendered[] = [];
for (const lang of LANGS) {
  for (const [bare, Page] of Object.entries(TOP)) {
    const path = localized(lang, bare);
    const html = render(path, Page);
    pages.push({ path, bare, lang, html, text: textOf(html), kind: Page === Info ? "info" : "landing" });
  }
  for (const [bare, { Page }] of Object.entries(DOC_PAGES)) {
    const path = localized(lang, bare);
    const html = render(path, Page);
    pages.push({ path, bare, lang, html, text: textOf(html), kind: "doc" });
  }
}
for (const path of NOT_FOUND_PATHS) {
  const html = render(path, NotFound);
  pages.push({ path, bare: "/404", lang: path.startsWith("/en/") ? "en" : "zh", html, text: textOf(html), kind: "missing" });
}

const count = (html: string, needle: string | RegExp): number =>
  typeof needle === "string" ? html.split(needle).length - 1 : (html.match(needle) ?? []).length;

const here = (rel: string): string => fileURLToPath(new URL(rel, import.meta.url));
const designCss = [
  ...readdirSync(here("../../packages/design-system/tokens")).map((f) => readFileSync(here(`../../packages/design-system/tokens/${f}`), "utf8")),
  readFileSync(here("../../packages/design-system/components/components.css"), "utf8"),
].join("\n");
const siteCss = readFileSync(here("./site.css"), "utf8");

describe("site map", () => {
  it("renders every page of the site map in every language", () => {
    expect(Object.keys({ ...TOP, ...DOC_PAGES }).sort()).toEqual([...PAGE_PATHS].sort());
    expect(pages.length).toBe(PAGE_PATHS.length * LANGS.length + NOT_FOUND_PATHS.length);
  });

  it("prerenders each page in both languages plus a 404 for each language", () => {
    const paths = prerenderPaths();
    for (const path of NOT_FOUND_PATHS) expect(paths).toContain(path);
    for (const path of PAGE_PATHS) {
      expect(paths).toContain(path);
      expect(paths).toContain(localized("en", path));
    }
    expect(paths.length).toBe(PAGE_PATHS.length * 2 + NOT_FOUND_PATHS.length);
  });

  it("has a route module and a bilingual copy file for every doc, and nothing left over", () => {
    const dirs = readdirSync(here("./routes/docs")).sort();
    expect(dirs).toEqual(DOC_NAV.map((d) => d.dir).sort());
    for (const dir of dirs) {
      expect(existsSync(here(`./routes/docs/${dir}/route.tsx`)), dir).toBe(true);
      expect(existsSync(here(`./routes/docs/${dir}/i18n.ts`)), dir).toBe(true);
    }
  });

  it("no longer has the pages that described removed features, and redirects each to a live page", () => {
    const live = new Set(PAGE_PATHS);
    for (const [from, to] of MOVED) {
      expect(live.has(from), from).toBe(false);
      expect(live.has(to), to).toBe(true);
    }
    for (const gone of ["linux", "macos", "windows", "multi-body", "other-machines", "custom-adapter", "spine-backup"]) {
      expect(DOC_NAV.some((d) => d.path.endsWith(`/${gone}`)), gone).toBe(false);
    }
  });

  it("links only to pages that exist", () => {
    const known = new Set(prerenderPaths());
    for (const page of pages) {
      for (const match of page.html.matchAll(/href="(\/[^"#]*)(#[^"]*)?"/g)) {
        const href = match[1] ?? "";
        if (href.startsWith("/dl/") || href === "/favicon.svg") continue;
        expect(known.has(href), `${page.path} links to ${href}`).toBe(true);
      }
    }
  });

  it("keeps links inside the visitor's language", () => {
    for (const page of pages.filter((p) => p.lang === "en")) {
      const main = page.html.slice(page.html.indexOf("<main"), page.html.indexOf("</main>"));
      for (const match of main.matchAll(/href="(\/[^"]*)"/g)) {
        const href = match[1] ?? "";
        expect(href === "/en" || href.startsWith("/en/"), `${page.path} links to ${href}`).toBe(true);
      }
    }
  });
});

describe("page shell", () => {
  it("exposes one labelled light-theme button on every localized page", () => {
    for (const page of pages) {
      const header = page.html.split("</header>")[0] ?? "";
      expect(header).toContain(`type="button" class="site-theme" aria-label="${page.lang === "en" ? "Light theme" : "浅色主题"}" aria-pressed="false"`);
      expect(count(header, 'class="site-theme-glyph"')).toBe(1);
      expect(header).toContain(`href="${localized(page.lang, "/#highlights")}"`);
      const footer = page.html.split("<footer")[1] ?? "";
      expect([...footer.matchAll(/<a [^>]*href="([^"]+)"[^>]*>([^<]+)<\/a>/g)].map(m => [m[1], m[2]])).toEqual([
        [localized(page.lang, "/about"), "About Us"], [localized(page.lang, "/terms"), "Terms &amp; Conditions"], [localized(page.lang, "/privacy"), "Privacy Policy"],
      ]);
    }
  });
  it("puts the optical horizon and the grain first, and wraps the content in .qz-page", () => {
    for (const page of pages) {
      expect(page.html, page.path).toMatch(/^<div class="qz-optical-horizon[^"]*" aria-hidden="true"><\/div><div class="qz-grain" aria-hidden="true"><\/div><div class="qz-page/);
      expect(count(page.html, 'class="qz-optical-horizon'), page.path).toBe(1);
      expect(page.html.endsWith("</footer></div>"), page.path).toBe(true);
    }
  });

  it("links directly to the translated page, or the other home on unknown addresses", () => {
    for (const page of pages) {
      const header = page.html.split("</header>")[0] ?? "";
      const other = page.lang === "en" ? "zh" : "en";
      expect(header).not.toContain("<details");
      expect(count(header, /<a /g)).toBe(5); // skip, brand, highlights, download, language
      expect(header.match(/<a [^>]*hrefLang=[^>]*>/i)?.[0]).toContain(`href="${localized(other, page.kind === "missing" ? "/" : page.bare)}"`);
    }
  });

  it("uses reading mode on documentation pages and only there", () => {
    for (const page of pages) {
      const reading = page.html.startsWith('<div class="qz-optical-horizon is-reading qz-dusk"');
      expect(reading, page.path).toBe(page.kind === "doc");
      expect(page.html.includes("site-reading"), page.path).toBe(page.kind === "doc");
    }
  });

  it("gives documentation the three panes: side navigation, prose, table of contents", () => {
    for (const page of pages.filter((p) => p.kind === "doc")) {
      expect(count(page.html, 'class="qz-sidenav '), page.path).toBe(1);
      expect(count(page.html, 'class="qz-toc '), page.path).toBe(1);
      expect(page.html, page.path).toContain('class="qz-prose"');
      const side = page.html.slice(page.html.indexOf("qz-sidenav "), page.html.indexOf("</aside>"));
      expect(count(side, 'aria-current="page"'), page.path).toBe(1);
      expect(count(side, "<a "), page.path).toBe(DOC_NAV.length);
    }
  });

  it("has exactly one h1 per page", () => {
    for (const page of pages) expect(count(page.html, "<h1"), page.path).toBe(1);
  });

  it("marks the brand with the spectrum wordmark in the nav bar, at most twice per page", () => {
    for (const page of pages) {
      expect(page.html, page.path).toMatch(/class="qz-brand"[^>]*><svg class="site-brand-icon"[^>]*width="24" height="24".*?<\/svg><span class="qz-wordmark">GleanIt<\/span>/);
      expect(count(page.html, "qz-wordmark"), page.path).toBeLessThanOrEqual(2);
    }
  });

  it("labels the favicon with the public name", () => {
    const favicon = readFileSync(here("../public/favicon.svg"), "utf8");
    expect(favicon).toContain('aria-label="GleanIt"');
    expect(favicon).not.toMatch(/Quetzalcoatl/);
  });

  it("writes a GleanIt title and og:title on every page family", () => {
    const families = [
      homeMeta({ location: { pathname: "/" } }),
      homeMeta({ location: { pathname: "/en" } }),
      downloadMeta({ location: { pathname: "/download" } }),
      downloadMeta({ location: { pathname: "/en/download" } }),
      docsMeta({ location: { pathname: "/docs" } }),
      docsMeta({ location: { pathname: "/en/docs" } }),
      ...pages.filter(p => p.kind === "info").map(p => infoMeta({ location: { pathname: p.path } })),
      notFoundMeta({ location: { pathname: "/404" } }),
      notFoundMeta({ location: { pathname: "/en/404" } }),
    ];
    for (const tags of families) {
      const title = tags.flatMap((tag) => ("title" in tag ? [tag.title] : []))[0] ?? "";
      const og = tags.flatMap((tag) => ("property" in tag && tag.property === "og:title" ? [tag.content] : []))[0] ?? "";
      expect(title, title).toContain("GleanIt");
      expect(title, title).not.toContain("Quetzalcoatl");
      if (og) expect(og, title).toBe(title);
    }
    expect(readFileSync(here("./root.tsx"), "utf8")).toContain('<meta property="og:site_name" content="GleanIt" />');
  });

  it("keeps the names that installed clients and the release pipeline depend on", () => {
    // 品牌换成 GleanIt，但光学脚本全局名、安装入口、发布 API 与 npm 包名都是兼容契约。
    expect(INSTALL_COMMAND).toBe("curl -fsSL https://gleanit.plutokeating.beer/install | bash");
    expect(SITE_ORIGIN).toBe("https://gleanit.plutokeating.beer");
    expect(GITHUB_RELEASES_API).toBe("https://api.github.com/repos/PlutoKeating/Project.Quetzal/releases");
    expect(NPM_PACKAGE).toBe("@plutokeating/quetzalcoatl");
    expect(readFileSync(here("./root.tsx"), "utf8")).toContain("QuetzalcoatlOptics");
  });
});

describe("design system hard rules", () => {
  it("has one white primary button where a page has a primary action, and never two", () => {
    for (const page of pages) {
      // 落地页与 404 各有一个主操作；文档是阅读面，复制用框内的小按钮，没有白色主按钮。
      expect(count(page.html, "qz-btn-white"), page.path).toBe(page.kind === "doc" || page.kind === "info" ? 0 : 1);
    }
  });

  it("uses only classes that the design system or the site layout defines", () => {
    const old = new Set(["wrap", "btn", "hero", "card", "cards", "grid", "nav", "section", "prose", "brand", "skip", "steps", "eyebrow", "callout", "codeblock", "badge", "site-head", "site-foot", "not-found"]);
    for (const page of pages) {
      for (const match of page.html.matchAll(/class="([^"]*)"/g)) {
        for (const name of (match[1] ?? "").split(/\s+/).filter(Boolean)) {
          expect(old.has(name), `${page.path}: old class .${name}`).toBe(false);
          if (name.startsWith("site-")) expect(siteCss.includes(`.${name}`), `${page.path}: .${name} is not in site.css`).toBe(true);
          else expect(new RegExp(`\\.${name}(?![\\w-])`).test(designCss), `${page.path}: .${name} is not in the design system`).toBe(true);
        }
      }
    }
  });

  it("never restyles inline and never uses bold", () => {
    for (const page of pages) {
      expect(page.html, page.path).not.toMatch(/\sstyle="/);
      expect(page.html, page.path).not.toMatch(/<(strong|b)[\s>]/);
      expect(page.html, page.path).not.toMatch(/font-weight="(600|700|800|900|bold)"/);
    }
  });

  it("draws every diagram as an inline SVG with a text alternative, and uses no screenshots", () => {
    for (const page of pages) {
      expect(page.html, page.path).not.toContain("<img");
      for (const match of page.html.matchAll(/<svg[^>]*class="qz-diagram"[^>]*>/g)) {
        expect(match[0], page.path).toContain('role="img"');
        expect(match[0], page.path).toMatch(/aria-label="[^"]{20,}"/);
      }
    }
    const home = pages.find((p) => p.path === "/");
    expect(count(home?.html ?? "", 'class="qz-diagram"')).toBeGreaterThanOrEqual(4);
  });

  it("staggers the notes on the dense timeline so they cannot overprint", () => {
    const docs = pages.find((p) => p.path === "/docs")?.html ?? "";
    const wide = docs.slice(docs.indexOf('class="site-figure-wide"'), docs.indexOf('class="site-figure-compact"'));
    const noteYs = [...wide.matchAll(/<text[^>]*\by="(\d+)"[^>]*\bfont-size="12\.5"[^>]*>/g)]
      .map((m) => Number(m[1]))
      .filter((y) => y > 100);
    expect(noteYs).toHaveLength(5);
    expect(new Set(noteYs).size).toBe(2);
  });

  it("shows a figure or a hairline rail on every page instead of stacking text", () => {
    for (const page of pages.filter((p) => p.kind !== "missing")) {
      const structure = count(page.html, 'class="qz-diagram"') + count(page.html, /class="qz-rail[ "]/g) + count(page.html, "<table");
      expect(structure, page.path).toBeGreaterThanOrEqual(1);
    }
  });

  it("writes without exclamation marks or emoji", () => {
    for (const page of pages) {
      expect(page.text, page.path).not.toMatch(/[!！]/);
      expect(page.text, page.path).not.toMatch(/\p{Extended_Pictographic}/u);
    }
  });
});

describe("copy matches the product", () => {
  const banned: [string, RegExp][] = [
    ["qz chat", /qz chat/i],
    ["a web console", /控制台|\bconsole\b/i],
    ["an API key prompt", /API\s?Key/i],
    ["the three densities", /三档|陪伴|工作台|检视|\bCompanion\b|\bWorkbench\b|\bInspector\b|densit/i],
    ["mobile clients", /\biOS\b|\bAndroid\b|\biPhone\b|\biPad\b/i],
    ["a built-in model proxy", /模型代理|model proxy|内置模型/i],
    ["the old product name", /Quetzal(?!coatl)\b(?!\.)/],
    ["the internal runtime name in public prose", /Quetzalcoatl/],
    ["the old tagline", /主权 Agent 操作系统|sovereign agent OS/i],
  ];

  it("never mentions features that no longer exist", () => {
    for (const page of pages) {
      const prose = page.text.replace(/Project\.Quetzal/g, "");
      for (const [what, pattern] of banned) expect(pattern.test(prose), `${page.path} mentions ${what}`).toBe(false);
    }
  });

  it("only mentions voice and phone apps to say they are not there", () => {
    for (const page of pages) {
      if (page.bare === "/") continue;
      expect(page.text, page.path).not.toMatch(/语音|\bvoice\b|手机 App|phone app/i);
    }
  });

  it("states the positioning on the home page", () => {
    const zh = pages.find((p) => p.path === "/")?.text ?? "";
    for (const phrase of ["人格、价值、关系与记忆", "带权威等级并签名", "跟着你的设备走", "经独立审查才写回", "手边只有四层"]) expect(zh).toContain(phrase);
    const en = pages.find((p) => p.path === "/en")?.text ?? "";
    for (const phrase of ["ranked by authority", "signed", "independent review", "Four places within reach"]) expect(en).toContain(phrase);
  });

  it("labels the download by the selected asset type, not the platform", () => {
    const setup = { name: "quetzalcoatl-1.2.3-windows-x64-Setup.exe", browser_download_url: "https://example.test/setup" };
    const zip = { name: "quetzalcoatl-1.2.3-windows-x64.zip", browser_download_url: "https://example.test/zip" };
    const tar = { name: "quetzalcoatl-1.2.3-linux-x64.tar.gz", browser_download_url: "https://example.test/tar" };
    for (const lang of LANGS) {
      const m = downloadMessages[lang];
      expect(assetActionLabel(setup, m), lang).toBe(m.windows.installer);
      expect(assetActionLabel(zip, m), lang).toBe(m.release.archive);
      expect(assetActionLabel(tar, m), lang).toBe(m.release.archive);
      const setupHtml = renderToStaticMarkup(<AssetDownload asset={setup} m={m} />);
      expect(setupHtml, lang).toContain('href="https://example.test/setup"');
      expect(setupHtml, lang).toContain(m.windows.installer);
      const zipHtml = renderToStaticMarkup(<AssetDownload asset={zip} m={m} />);
      expect(zipHtml, lang).toContain('href="https://example.test/zip"');
      expect(zipHtml, lang).toContain(m.release.archive);
    }
  });

  it("shows loading, not unsupported, while release information is in flight", () => {
    const m = downloadMessages.zh;
    expect(releaseStatus({ status: "loading" }, undefined, undefined, m)).toBe(m.release.loading);
    expect(releaseStatus({ status: "error" }, undefined, undefined, m)).toBe(m.release.failed);
    expect(releaseStatus({ status: "ready", releases: [] }, undefined, undefined, m)).toBe(m.release.none);
    const release = { tag_name: "v1.2.3", assets: [] };
    expect(releaseStatus({ status: "ready", releases: [release] }, release, undefined, m)).toBe(m.release.missing);
    const asset = { name: "quetzalcoatl-1.2.3-linux-x64.tar.gz", size: 1024 };
    expect(releaseStatus({ status: "ready", releases: [release] }, release, asset, m)).toContain("1.0 KiB");
  });

  it("puts the install command in one command bar on the home and download pages", () => {
    for (const path of ["/", "/en", "/download", "/en/download"]) {
      const html = pages.find((p) => p.path === path)?.html ?? "";
      expect(count(html, 'class="qz-command-bar"'), path).toBe(1);
      expect(html.replace(/<wbr\s*\/?>/g, ""), path).toContain("curl -fsSL https://gleanit.plutokeating.beer/install | bash");
    }
  });

  it("offers line breaks only at safe URL boundaries in the command bar", () => {
    const html = renderToStaticMarkup(
      <MemoryRouter>
        <CommandBar command={INSTALL_COMMAND} />
      </MemoryRouter>,
    );
    expect(html).toMatch(/https:\/\/<wbr\s*\/?>gleanit\.plutokeating\.beer<wbr\s*\/?>\/install \| bash/);
    expect(html).not.toContain("plutokeating.b<wbr");
    const mobile = designCss.slice(designCss.indexOf("@media (max-width: 720px)"));
    expect(mobile).toMatch(/\.qz-command-bar code \{[^}]*white-space: pre-wrap/);
    expect(mobile).toMatch(/\.qz-command-bar code \{[^}]*overflow-wrap: normal/);
  });

  it("announces the loading release region and clears the ARIA state after it resolves", () => {
    for (const path of ["/download", "/en/download"]) {
      const html = pages.find((p) => p.path === path)?.html ?? "";
      expect(html, path).toContain('role="status"');
      expect(html, path).toContain('aria-live="polite"');
      expect(html, path).toContain('aria-busy="true"');
    }
    expect(releaseRegionProps(true)).toEqual({ role: "status", "aria-live": "polite", "aria-busy": "true" });
    expect(releaseRegionProps(false)).toEqual({});
  });

  it("keeps engineering diagnostics and migration details off the public site", () => {
    const all = pages.map((p) => p.text).join("\n");
    for (const cmd of ["qz connect", "qz export", "qz import", "qz bring", "qz login", "qz pair", "qz recovery-code", "qz recover"]) {
      expect(all, cmd).toContain(cmd);
    }
    for (const forbidden of ["qz doctor", "SHA256SUMS", "check-sum", "import-v1", "发布签名与校验", "Release signing"]) {
      expect(all, forbidden).not.toContain(forbidden);
    }
  });

  it("says the official Hub sentence in one place in the source, shown on the two Hub pages only", () => {
    for (const lang of LANGS) {
      for (const page of pages.filter((p) => p.lang === lang && p.kind !== "missing")) {
        const expected = page.bare === "/docs/guide/devices" || page.bare === "/docs/advanced/self-host-hub" ? 1 : 0;
        expect(count(page.text, officialHubNote[lang]), page.path).toBe(expected);
        if (expected === 0) expect(page.text, page.path).not.toMatch(/官方 Hub|official Hub/i);
      }
    }
  });

});

describe("both languages stay in step", () => {
  const shape = (block: Block): string => {
    switch (block.kind) {
      case "rail":
        return `rail:${block.cols}:${block.cells.length}:${block.cells.map((c) => `${c.href ?? ""}|${c.line?.kind ?? ""}`).join(",")}`;
      case "table":
        return `table:${block.head.length}x${block.rows.length}`;
      case "ul":
      case "ol":
        return `${block.kind}:${block.items.length}`;
      case "h2":
        return `h2:${block.id}:${block.step ?? ""}`;
      case "figure":
        return `figure:${block.id}`;
      default:
        return block.kind;
    }
  };

  it("gives every documentation page the same structure in Chinese and English", () => {
    for (const [path, { messages }] of Object.entries(DOC_PAGES)) {
      expect(messages.zh.doc.blocks.map(shape), path).toEqual(messages.en.doc.blocks.map(shape));
    }
  });

  it("keeps commands identical across languages", () => {
    const commands = (m: Messages, lang: Lang) => m[lang].doc.blocks.flatMap((b) => (b.kind === "cmd" && !b.text.includes("#") && !b.text.includes("<") ? [b.text] : []));
    for (const [path, { messages }] of Object.entries(DOC_PAGES)) expect(commands(messages, "zh"), path).toEqual(commands(messages, "en"));
  });

  it("keeps inline code out of hairline cells, where the design system does not style it", () => {
    for (const { messages } of Object.values(DOC_PAGES)) {
      for (const lang of LANGS) {
        for (const block of messages[lang].doc.blocks) {
          if (block.kind === "rail") for (const cell of block.cells) expect(cell.text).not.toContain("`");
        }
      }
    }
  });
});
