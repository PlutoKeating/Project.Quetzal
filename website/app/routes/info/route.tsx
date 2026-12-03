import { useLocation } from "react-router";
import { Inline, Rail } from "~/components/Blocks";
import { langFromPath } from "~/i18n/core";
import { pageMeta } from "~/lib/meta";
import { messages } from "./i18n";

function content(pathname: string) {
  const path = pathname.replace(/^\/en\//, "/").replace(/\/$/, "");
  if (path !== "/about" && path !== "/terms" && path !== "/privacy") throw new Error(`Unknown information page: ${path}`);
  return messages[path][langFromPath(pathname)];
}

export function meta({ location }: { location: { pathname: string } }) {
  const m = content(location.pathname);
  return pageMeta(`${m.title} · GleanIt`, m.lead);
}

export default function InfoPage() {
  const { pathname } = useLocation();
  const lang = langFromPath(pathname);
  const m = content(pathname);
  return <article className="qz-section">
    <div className="qz-container">
      <div className="qz-section-head"><h1 className="qz-title">{m.title}</h1><p>{m.lead}</p></div>
      <Rail cols={2} cells={m.sections} lang={lang} />
      <div className="qz-prose site-gap"><p><Inline text={m.further} lang={lang} /></p></div>
    </div>
  </article>;
}
