import type { ReactNode } from "react";
import { Link, useLocation } from "react-router";
import { HTML_LANG, alternatePath, chrome, langFromPath, localized } from "~/i18n/core";
import { FOOTER_PAGES, isKnownPath, isReadingPath } from "~/lib/pages";

/** 固定在视口里的两层：光学地平线与胶片颗粒。必须是 <body> 最前面的两个子元素。 */
export function OpticalLayers({ reading }: { reading: boolean }) {
  return (
    <>
      <div className={reading ? "qz-optical-horizon is-reading qz-dusk" : "qz-optical-horizon qz-dusk"} aria-hidden="true" />
      <div className="qz-grain" aria-hidden="true" />
    </>
  );
}

function ThemeSwitch({ label }: { label: string }) {
  return (
    <label className="site-theme">
      <input type="checkbox" role="switch" aria-label={label} data-gleanit-morning="" ref={(el) => {
        if (el) el.checked = document.documentElement.dataset.theme === "morning";
      }} />
      <svg className="site-theme-sun" aria-hidden="true" width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round">
        <circle cx="12" cy="12" r="4" /><path d="M12 2v2m0 16v2M2 12h2m16 0h2M5 5l1.5 1.5m11 11L19 19M5 19l1.5-1.5m11-11L19 5" />
      </svg>
      <svg className="site-theme-moon" aria-hidden="true" width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.6" strokeLinejoin="round">
        <path d="M20.5 14.3A9 9 0 0 1 9.7 3.5a9 9 0 1 0 10.8 10.8Z" />
      </svg>
    </label>
  );
}

function SiteNav() {
  const { pathname, search, hash } = useLocation();
  const lang = langFromPath(pathname);
  const t = chrome[lang];
  const other = lang === "zh" ? "en" : "zh";
  const alternate = isKnownPath(pathname) ? alternatePath(pathname, other) + search + hash : localized(other, "/");
  const download = localized(lang, "/download");
  return (
    <header className="qz-nav site-header">
      <div className="site-frame site-header-row">
        <Link to={localized(lang, "/")} className="qz-brand" aria-label="GleanIt" dir="ltr">
          <svg className="site-brand-icon" aria-hidden="true" width="24" height="24" viewBox="0 0 32 32" fill="none" stroke="currentColor" strokeWidth="2.6">
            <circle cx="16" cy="15" r="8" /><path d="M18.5 19.5L24 25" strokeLinecap="round" />
          </svg>
          <span className="qz-wordmark">GleanIt</span>
        </Link>
        <nav className="qz-nav-links site-header-links" aria-label={t.nav.label}>
          <Link to={localized(lang, "/#highlights")}>{lang === "zh" ? "亮点" : "Highlights"}</Link>
          <Link to={download} aria-current={pathname === download ? "page" : undefined}>
            {t.nav.download}
          </Link>
          <Link to={alternate} hrefLang={HTML_LANG[other]} lang={HTML_LANG[other]}>{chrome[other].langShort}</Link>
          <ThemeSwitch label={lang === "zh" ? "晨光主题" : "Morning theme"} />
        </nav>
      </div>
    </header>
  );
}

function SiteFooter() {
  const { pathname } = useLocation();
  const lang = langFromPath(pathname);
  const t = chrome[lang];
  return (
    <footer className="site-footer">
      <nav className="site-frame site-footer-links" aria-label={t.footer.label} lang="en">
        {FOOTER_PAGES.map(({ path, label }) => <Link key={path} to={localized(lang, path)}>{label}</Link>)}
      </nav>
    </footer>
  );
}

/** 页面骨架：内容全部包在 .qz-page 里（透明、z-index 1），光学层从它后面透出来。 */
export function SiteShell({ children }: { children: ReactNode }) {
  const { pathname } = useLocation();
  const t = chrome[langFromPath(pathname)];
  return (
    <div className={isReadingPath(pathname) ? "qz-page site-reading" : "qz-page"}>
      <a className="qz-btn-outline site-skip" href="#main">
        {t.skip}
      </a>
      <SiteNav />
      <main id="main" className="site-main">
        {children}
      </main>
      <SiteFooter />
    </div>
  );
}
