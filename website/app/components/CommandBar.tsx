import { CopyButton } from "./CopyButton";

/**
 * 只在 URL 的 scheme 后与 path 前给浏览器换行机会；主机名本身不被拆开。
 * 复制按钮仍拿原始 `command`，`<wbr>` 不产生字符。
 */
function BreakableCommand({ text }: { text: string }) {
  const scheme = text.indexOf("://");
  const path = scheme === -1 ? -1 : text.indexOf("/", scheme + 3);
  if (scheme === -1 || path === -1) return <>{text}</>;
  return (
    <>
      {text.slice(0, scheme + 3)}
      <wbr />
      {text.slice(scheme + 3, path)}
      <wbr />
      {text.slice(path)}
    </>
  );
}

/** 命令条：一行等宽命令 + 右侧的白色主按钮。一页只放一个。 */
export function CommandBar({ command }: { command: string }) {
  return (
    <div className="qz-command-bar" dir="ltr">
      <code>
        <BreakableCommand text={command} />
      </code>
      <CopyButton text={command} variant="qz-btn-white" />
    </div>
  );
}
