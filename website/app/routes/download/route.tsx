import { useCallback, useEffect, useState } from "react";
import { Link } from "react-router";
import {
  GITHUB_RELEASES_API,
  findPlatformAsset,
  isInstallableRelease,
  assetsOf,
  isPrerelease,
  pickLatest,
  type PlatformId,
  type Release,
  type ReleaseAsset,
} from "@shared/releases";
import { Inline, Rail } from "~/components/Blocks";
import { CommandBar } from "~/components/CommandBar";
import { ArrowRight } from "~/components/icons";
import { INSTALL_COMMAND, SITE_ORIGIN, langFromPath, localized, useLang } from "~/i18n/core";
import { pageMeta } from "~/lib/meta";
import { type DownloadMessages, type Os, messages } from "./i18n";

export function meta({ location }: { location: { pathname: string } }) {
  const m = messages[langFromPath(location.pathname)];
  return pageMeta(`${m.metaTitle} · GleanIt`, m.metaDescription);
}

const PACKAGED: Record<Os, PlatformId[]> = {
  linux: ["linux-x64", "linux-arm64"],
  windows: ["windows-x64", "windows-arm64"],
};
const ARCH_LABEL: Partial<Record<PlatformId, string>> = {
  "linux-x64": "Linux x64",
  "linux-arm64": "Linux arm64",
  "windows-x64": "Windows x64",
  "windows-arm64": "Windows arm64",
};

/** 按钮跟随选中的文件类型：Setup.exe 是安装包，zip/tar.gz 才是压缩包。 */
export function assetActionLabel(asset: ReleaseAsset | undefined, m: DownloadMessages): string {
  return /\.exe$/i.test(String(asset?.name ?? "")) ? m.windows.installer : m.release.archive;
}

/** 一个下载按钮，标签由实际资产名决定；没有地址时什么都不画。 */
export function AssetDownload({ asset, m }: { asset: ReleaseAsset; m: DownloadMessages }) {
  const href = String(asset.browser_download_url ?? "");
  if (!href) return null;
  return (
    <a href={href} className="qz-btn-outline" rel="noreferrer noopener">
      {assetActionLabel(asset, m)}
    </a>
  );
}

/** Windows 的下载入口是 Velopack Setup.exe，而不是 zip。 */
function windowsSetup(release: Release | undefined, platform: PlatformId = "windows-x64"): ReleaseAsset | undefined {
  if (!release) return undefined;
  const version = String(release.tag_name ?? "").replace(/^v/, "");
  if (!version) return undefined;
  const wanted = `quetzalcoatl-${version}-${platform}-Setup.exe`;
  return assetsOf(release).find((asset) => String(asset.name ?? "") === wanted);
}

function formatBytes(size: unknown): string {
  const n = typeof size === "number" ? size : Number(size);
  if (!Number.isFinite(n) || n <= 0) return "";
  const units = ["B", "KiB", "MiB", "GiB"];
  let value = n;
  let unit = 0;
  while (value >= 1024 && unit < units.length - 1) {
    value /= 1024;
    unit += 1;
  }
  return `${value.toFixed(unit === 0 ? 0 : 1)} ${units[unit] ?? "B"}`;
}

export type LoadState = { status: "loading" } | { status: "error" } | { status: "ready"; releases: Release[] };

/** 加载中的版本区是 live region；请求结束（成功或失败）后把三个属性全部移除。 */
export function releaseRegionProps(loading: boolean): {
  role?: "status";
  "aria-live"?: "polite";
  "aria-busy"?: "true";
} {
  return loading ? { role: "status", "aria-live": "polite", "aria-busy": "true" } : {};
}

/** 先区分请求状态，再区分版本与资产；加载中绝不显示“这个架构没有安装包”。 */
export function releaseStatus(
  state: LoadState,
  latest: Release | undefined,
  asset: ReleaseAsset | undefined,
  m: DownloadMessages,
): string {
  if (state.status === "loading") return m.release.loading;
  if (state.status === "error") return m.release.failed;
  if (!latest) return m.release.none;
  if (!asset) return m.release.missing;
  const size = formatBytes(asset.size);
  return size ? `${m.release.size} ${size}` : m.release.signed;
}

/** Pages 只消费现有发布镜像；原 Worker 构建保留同源优先的历史回退。 */
export async function loadReleases(): Promise<Release[]> {
  const pages = import.meta.env.VITE_GLEANIT_PAGES === "1";
  try {
    const res = await fetch(`${pages ? SITE_ORIGIN : ""}/api/releases`, { headers: { Accept: "application/json" } });
    if (!res.ok) throw new Error(`Release API ${res.status}`);
    const data: unknown = await res.json();
    if (!Array.isArray(data)) throw new Error("Expected a release list");
    return data as Release[];
  } catch (error) {
    if (pages) throw error;
  }
  const res = await fetch(`${GITHUB_RELEASES_API}?per_page=30`, { headers: { Accept: "application/vnd.github+json" } });
  if (!res.ok) throw new Error(`GitHub API ${res.status}`);
  const data: unknown = await res.json();
  return Array.isArray(data) ? (data as Release[]) : [];
}

export default function Download() {
  const lang = useLang();
  const m = messages[lang];
  const [state, setState] = useState<LoadState>({ status: "loading" });
  const [os, setOs] = useState<Os>("linux");
  const link = (path: string) => localized(lang, path);

  const load = useCallback(() => {
    setState({ status: "loading" });
    loadReleases()
      .then((releases) => setState({ status: "ready", releases }))
      .catch(() => setState({ status: "error" }));
  }, []);

  useEffect(() => load(), [load]);

  const installable = state.status === "ready" ? state.releases.filter(isInstallableRelease) : [];
  const latest = pickLatest(installable) ?? installable[0];
  const version = latest ? String(latest.tag_name ?? "").replace(/^v/, "") : "";
  const published = latest ? String(latest.published_at ?? "").slice(0, 10) : "";
  const packaged = PACKAGED[os];
  const command = INSTALL_COMMAND;
  const loading = state.status === "loading";
  const under = m.under[os];

  const releaseMeta = latest
    ? [m.release.signed, isPrerelease(latest) ? m.release.prerelease : "", published].filter(Boolean).join(" · ")
    : loading
      ? m.release.loading
      : "";

  return (
    <>
      {/* 访客此刻想要的只有一样：适合这台机器的那一行命令。版本与安装包就在它下面。 */}
      <section className="qz-hero" data-qz-lit>
        <div className="qz-container qz-hero-inner">
          <h1 className="qz-display">
            {m.title.before}
            <span className="qz-wordmark" dir="ltr">
              GleanIt
            </span>
            {m.title.after}
          </h1>
          <p className="qz-lead">{m.lead}</p>

          <div className="qz-action-stack">
            <div className="qz-action-row">
              {(["linux", "windows"] as const).map((choice) => (
                <button
                  key={choice}
                  type="button"
                  className="qz-btn-outline"
                  aria-pressed={choice === os}
                  onClick={() => setOs(choice)}
                >
                  {m.os[choice]}
                </button>
              ))}
            </div>
            {os === "linux" ? (
              <div className="qz-action-row">
                <CommandBar command={command} />
              </div>
            ) : (
              <div className="qz-action-stack">
                <div className="qz-action-row">
                  {(() => {
                    const setup = windowsSetup(latest);
                    return setup ? (
                      <AssetDownload asset={setup} m={m} />
                    ) : (
                      <span className="qz-meta">{releaseStatus(state, latest, undefined, m)}</span>
                    );
                  })()}
                </div>
                <p className="qz-meta">{m.windows.note}</p>
              </div>
            )}
            <p className="qz-meta-line">
              {under.flatMap((item, i) => [
                i > 0 ? (
                  <span key={`dot-${item}`} aria-hidden="true">
                    ·
                  </span>
                ) : null,
                <span key={item}>{item}</span>,
              ])}
            </p>
          </div>

          <div className="qz-hero-stage site-panel" {...releaseRegionProps(loading)}>
            <div className="qz-rail-head">
              <span className="qz-caret" dir="ltr" aria-hidden="true">
                &gt;
              </span>
              <span dir="ltr" className="site-nowrap">
                {version ? `v${version}` : m.os[os]}
              </span>
              {releaseMeta ? <span className="qz-meta">{releaseMeta}</span> : null}
            </div>
            <div className="qz-rail is-2">
              {packaged.map((platform) => {
                const asset = latest
                  ? platform.startsWith("windows")
                    ? windowsSetup(latest, platform) ?? findPlatformAsset(latest, platform)
                    : findPlatformAsset(latest, platform)
                  : undefined;
                const url = asset ? String(asset.browser_download_url ?? "") : "";
                return (
                  <div key={platform} className="qz-cell">
                    <h3 dir="ltr">{ARCH_LABEL[platform] ?? platform}</h3>
                    <p>{releaseStatus(state, latest, asset, m)}</p>
                    {asset && url ? (
                      <div className="site-cell-action">
                        <AssetDownload asset={asset} m={m} />
                      </div>
                    ) : null}
                  </div>
                );
              })}
            </div>
            {state.status === "error" ? (
              <button type="button" className="qz-btn-outline site-gap" onClick={load}>
                {m.release.retry}
              </button>
            ) : null}
            <p className="qz-meta site-gap">{m.release.lead}</p>
          </div>
        </div>
      </section>

      {/* 凭什么敢用一行命令装：安装器按固定顺序做的三件事。 */}
      <section className="qz-section" data-qz-lit>
        <div className="qz-container">
          <div className="qz-section-head">
            <h2 className="qz-title">{m.steps.title}</h2>
            <p>{m.steps.lead}</p>
          </div>
          <Rail cols={3} cells={m.steps.cells} lang={lang} />
        </div>
      </section>

      <section className="qz-close" data-qz-lit>
        <div className="qz-container qz-close-inner">
          <h2 className="qz-monument">{m.close.title}</h2>
          <p className="qz-close-note">
            <Inline text={m.close.note} lang={lang} />
          </p>
          <div className="qz-action-stack">
            <div className="qz-action-row">
              <Link to={link("/docs/start/connect")} className="qz-btn-outline">
                <span>{m.close.connect}</span>
                <ArrowRight />
              </Link>
            </div>
          </div>
        </div>
      </section>
    </>
  );
}
