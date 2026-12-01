import { GITHUB_URL, INSTALL_COMMAND } from "~/i18n/core";
import type { Messages } from "~/lib/content";

const BUILD = `git clone ${GITHUB_URL}\ncd Project.Quetzal\ncargo build -p quetzalcoatl-daemon --release`;

export const messages: Messages = {
  zh: {
    metaTitle: "安装",
    doc: {
      title: "安装",
      lead: "选一种装法。装好之后，它已经接在你的宿主上。",
      blocks: [
        { kind: "h2", id: "run", step: 1, text: "选一种装法" },
        { kind: "p", text: "四种入口，按你的情况选一种。它们装出来的是同一个他。" },
        {
          kind: "table",
          head: ["你的情况", "怎么装"],
          rows: [
            ["Linux x64 或 arm64", "运行下面的一行命令。安装器装上完整运行时，登记后台服务，并接上本机的宿主。"],
            ["Windows x64 或 arm64", "在[下载页](/download)取得 `quetzalcoatl-<版本>-windows-<架构>-Setup.exe`，双击安装。不需要管理员权限，装在你的用户目录下。"],
            ["已经在用 DeepSeek Harness", "只装适配包，然后照常启动 dsh。见下文「只装适配包」。"],
            ["macOS", "目前只有源码构建，见下文「从源码构建」。"],
          ],
        },
        { kind: "cmd", label: "Linux（x64 或 arm64）：", head: "Terminal", text: INSTALL_COMMAND },
        {
          kind: "p",
          text: "安装器会识别你的系统，下载带签名的安装包，验证通过后才安装。Windows 的安装器由 Velopack 生成，还没有做 Authenticode 代码签名，所以 SmartScreen 可能提示。运行前先按[发布签名与校验](/docs/reference/release-signing)核对它的校验值。",
        },
        { kind: "h2", id: "connect", step: 2, text: "它自己接上宿主" },
        {
          kind: "p",
          text: "Linux 与 Windows 的安装器在最后一步都会把它接进本机已有的宿主：Claude Code、Codex、OpenCode 与 DeepSeek Harness。Windows 安装器还会登记一个登录时启动守护进程的计划任务，并在安装结束后立即拉起它。之后想重接或撤销，见[接上宿主](/docs/start/connect)。",
        },
        { kind: "h2", id: "open", step: 3, text: "打开宿主，确认他在" },
        { kind: "p", text: "照常启动宿主。状态栏上有他的名字，就是接上了。想看得更细，运行诊断：" },
        { kind: "cmd", head: "Terminal", text: "qz doctor" },
        { kind: "h2", id: "dsh-only", text: "只装适配包（DeepSeek Harness 用户）" },
        {
          kind: "p",
          text: "已经在 dsh 里的话，可以只装适配包，不运行安装器。桌面版用 `desktop` 代替 `web`：",
        },
        { kind: "cmd", head: "Terminal", text: "dsh plugin --profile web add @quetzalcoatl/dsh-bundle" },
        {
          kind: "p",
          text: "下一次启动 dsh 时，适配包会在后台拉取与它同版本的完整运行时：下载发布清单，用内置公钥验签，逐个核对文件的 SHA-256，解包，然后登记。这段时间 dsh 照常工作，状态里写着「未安装运行时」，不会卡住。",
        },
        {
          kind: "p",
          text: "Windows 登记完成后，守护进程随登录启动。Linux 上需要自己启动一次：",
        },
        { kind: "cmd", head: "Terminal", text: "qz up" },
        {
          kind: "p",
          text: "拉取失败（比如断网）时，原因写在 `QUETZALCOATL_HOME` 下的 `install/bootstrap.json` 里。网络恢复后重启 dsh，就会再试一次。`QUETZALCOATL_HOME` 在 Linux 上默认是 `~/.quetzalcoatl`，在 Windows 上是 `%LOCALAPPDATA%\\Quetzalcoatl`。",
        },
        { kind: "h2", id: "platforms", text: "平台" },
        {
          kind: "table",
          head: ["平台", "现状"],
          rows: [
            ["Linux x64 · arm64", "一行命令安装；装完整运行时，登记后台服务"],
            ["Windows x64 · arm64", "Setup.exe 安装器，每用户，无需管理员；未启用 Authenticode，SmartScreen 可能提示"],
            ["DeepSeek Harness 适配包", "Linux 与 Windows 的 dsh 用户；完整运行时首启时拉取。macOS 还没有发布的完整运行时"],
            ["macOS", "目前只有源码构建"],
          ],
        },
        { kind: "h2", id: "source", text: "从源码构建" },
        { kind: "p", text: "macOS 目前只提供源码。从源码构建命令行需要 Rust 工具链。" },
        { kind: "cmd", head: "Terminal", text: BUILD },
        { kind: "p", text: "构建产出命令行与后台服务。把它们放进你的可执行路径，然后接上宿主：" },
        { kind: "cmd", head: "Terminal", text: "qz connect" },
        { kind: "h2", id: "what", text: "安装器做了什么" },
        { kind: "figure", id: "installer" },
        {
          kind: "p",
          text: "顺序固定：先验证签名，再核对内容，然后才安装。前一步对不上，后一步不会发生。这张图描述的是 Linux 的一行命令安装器；Windows 安装器请先按[发布签名与校验](/docs/reference/release-signing)核对安装包本身。公钥与自己动手验签的命令都在那一页。",
        },
        { kind: "h2", id: "upgrade", text: "升级与卸载" },
        { kind: "p", text: "Linux：再运行一次安装命令。" },
        { kind: "p", text: "Windows：下载新版本的 Setup.exe 双击运行，即可覆盖安装。数据目录 `%LOCALAPPDATA%\\Quetzalcoatl` 与程序目录分开放，安装器不改它。" },
        { kind: "p", text: "Windows 卸载：在「设置 → 应用」里卸载 Quetzalcoatl。它会删除程序、登录自启和对宿主的接入，数据目录保留。" },
        { kind: "cmd", label: "Linux 卸载。你的数据默认保留：", head: "Terminal", text: `${INSTALL_COMMAND} -s -- --uninstall` },
        { kind: "cmd", label: "Linux 连同数据一起移除：", head: "Terminal", text: `${INSTALL_COMMAND} -s -- --uninstall --purge` },
      ],
    },
  },
  en: {
    metaTitle: "Install",
    doc: {
      title: "Install",
      lead: "Choose one way to install. When it finishes, it is already connected to your host.",
      blocks: [
        { kind: "h2", id: "run", step: 1, text: "Choose a way to install" },
        { kind: "p", text: "There are four entry points; pick the one that fits. They all produce the same agent." },
        {
          kind: "table",
          head: ["Your case", "How to install"],
          rows: [
            ["Linux x64 or arm64", "Run the one-line command below. The installer puts the full runtime in place, registers the background service, and connects the hosts on this machine."],
            ["Windows x64 or arm64", "Get `quetzalcoatl-<version>-windows-<arch>-Setup.exe` from the [download page](/download) and run it. No administrator rights needed; it installs under your user directory."],
            ["Already using DeepSeek Harness", "Install only the bundle, then start dsh as usual. See \"Only the bundle\" below."],
            ["macOS", "Source build only for now; see \"Build from source\" below."],
          ],
        },
        { kind: "cmd", label: "Linux (x64 or arm64):", head: "Terminal", text: INSTALL_COMMAND },
        {
          kind: "p",
          text: "The installer detects your system, downloads the signed package, and installs only after verification passes. The Windows installer is generated by Velopack and is not yet Authenticode-signed, so SmartScreen may warn. Before running it, check its checksum as described on [Release signing](/docs/reference/release-signing).",
        },
        { kind: "h2", id: "connect", step: 2, text: "It connects to your host by itself" },
        {
          kind: "p",
          text: "The Linux and Windows installers both connect it, as their last step, to the hosts already on this machine: Claude Code, Codex, OpenCode and DeepSeek Harness. The Windows installer also registers a logon task that starts the daemon at sign-in, and starts it right after the install. To reconnect or undo later, see [Connect a host](/docs/start/connect).",
        },
        { kind: "h2", id: "open", step: 3, text: "Open your host and confirm" },
        { kind: "p", text: "Start your host as usual. When the name is in the status bar, it is connected. For a closer look, run the diagnosis:" },
        { kind: "cmd", head: "Terminal", text: "qz doctor" },
        { kind: "h2", id: "dsh-only", text: "Only the bundle (DeepSeek Harness users)" },
        {
          kind: "p",
          text: "If you already use dsh, you can install only the bundle and skip the installer. Use `desktop` in place of `web` for the desktop app:",
        },
        { kind: "cmd", head: "Terminal", text: "dsh plugin --profile web add @quetzalcoatl/dsh-bundle" },
        {
          kind: "p",
          text: "The next time dsh starts, the bundle fetches the full runtime of the same version in the background: it downloads the release manifest, verifies it with the built-in public key, checks each file's SHA-256, unpacks it, and registers it. Meanwhile dsh keeps working; the state reads \"runtime not installed yet\", and nothing blocks.",
        },
        { kind: "p", text: "On Windows the daemon starts at sign-in once registration finishes. On Linux, start it once yourself:" },
        { kind: "cmd", head: "Terminal", text: "qz up" },
        {
          kind: "p",
          text: "If the fetch fails (for example, you are offline), the reason is written to `install/bootstrap.json` under `QUETZALCOATL_HOME`. Restart dsh once the network is back and it tries again. `QUETZALCOATL_HOME` defaults to `~/.quetzalcoatl` on Linux and to `%LOCALAPPDATA%\\Quetzalcoatl` on Windows.",
        },
        { kind: "h2", id: "platforms", text: "Platforms" },
        {
          kind: "table",
          head: ["Platform", "Today"],
          rows: [
            ["Linux x64 · arm64", "one-line install; installs the full runtime and registers the background service"],
            ["Windows x64 · arm64", "Setup.exe installer, per user, no administrator rights; not Authenticode-signed, so SmartScreen may warn"],
            ["DeepSeek Harness bundle", "for dsh users on Linux and Windows; the full runtime is fetched on first start. No macOS runtime has been published yet"],
            ["macOS", "source build only, for now"],
          ],
        },
        { kind: "h2", id: "source", text: "Build from source" },
        { kind: "p", text: "macOS is source-only for now. Building the command line needs the Rust toolchain." },
        { kind: "cmd", head: "Terminal", text: BUILD },
        { kind: "p", text: "The build produces the command line and the background service. Put them on your path, then connect a host:" },
        { kind: "cmd", head: "Terminal", text: "qz connect" },
        { kind: "h2", id: "what", text: "What the installer does" },
        { kind: "figure", id: "installer" },
        {
          kind: "p",
          text: "The order is fixed: verify the signature, check the contents, and only then install. If one step does not match, the next never happens. This figure describes the Linux one-line installer; for the Windows installer, check the package itself as described on [Release signing](/docs/reference/release-signing). The public key and the commands to verify by hand are on that page.",
        },
        { kind: "h2", id: "upgrade", text: "Upgrade and uninstall" },
        { kind: "p", text: "Linux: run the install command again." },
        { kind: "p", text: "Windows: run the newer Setup.exe to install over the old one. The data directory `%LOCALAPPDATA%\\Quetzalcoatl` is kept apart from the program directory, and the installer does not touch it." },
        { kind: "p", text: "Windows uninstall: remove Quetzalcoatl under Settings → Apps. It removes the program, the sign-in task and the connection to your hosts; the data directory is kept." },
        { kind: "cmd", label: "Linux uninstall. Your data is kept by default:", head: "Terminal", text: `${INSTALL_COMMAND} -s -- --uninstall` },
        { kind: "cmd", label: "Linux, removing the data as well:", head: "Terminal", text: `${INSTALL_COMMAND} -s -- --uninstall --purge` },
      ],
    },
  },
};
