import { GITHUB_URL, INSTALL_COMMAND } from "~/i18n/core";
import type { Messages } from "~/lib/content";

const DSH = "dsh plugin --profile web add @quetzalcoatl/dsh-bundle";
const BUILD = `git clone ${GITHUB_URL}\ncd Project.Quetzal\ncargo build -p quetzalcoatl-daemon --release`;

export const messages: Messages = {
  zh: {
    metaTitle: "安装",
    doc: {
      title: "安装",
      lead: "装好之后，守护进程已经在运行，托盘里有图标，宿主也接上了。",
      blocks: [
        { kind: "h2", id: "run", step: 1, text: "选一种装法" },
        {
          kind: "p",
          text: "从安装器、DeepSeek Harness 或源码开始都可以。它们装的是同一个完整 Quetzalcoatl，都会登记并启动守护进程。",
        },
        { kind: "cmd", label: "官方安装器：", head: "Terminal", text: INSTALL_COMMAND },
        {
          kind: "p",
          text: "Windows 在[下载页](/download)双击 `Setup.exe`，Linux 运行上面的命令。安装器都是先验证签名、核对内容，再安装。Windows 安装器暂未做 Authenticode 签名，SmartScreen 可能提示；运行前先按[发布签名与校验](/docs/reference/release-signing)核对。",
        },
        {
          kind: "p",
          text: "已经在用 DeepSeek Harness，也可以在 dsh 里装适配包。完整运行时会在后台验签、下载并登记：",
        },
        { kind: "cmd", label: "DeepSeek Harness（桌面版把 web 换成 desktop）：", head: "Terminal", text: DSH },
        { kind: "h2", id: "connect", step: 2, text: "守护进程与托盘都在了" },
        {
          kind: "p",
          text: "安装结束时，守护进程已经登记并启动，不需要再执行 `qz up`。它也会自动接进本机已有的 Claude Code、Codex、OpenCode 与 DeepSeek Harness。",
        },
        {
          kind: "p",
          text: "在桌面环境里，系统托盘会出现 Quetzalcoatl 的琥珀圆形图标。点击图标打开治理面；右键打开同一个菜单。",
        },
        {
          kind: "table",
          head: ["托盘里的动作", "做什么"],
          rows: [
            ["状态", "显示守护进程正在运行还是未运行"],
            ["打开治理面", "打开本机的治理面，只看和签"],
            ["启动 / 停止守护进程", "按当前状态执行对应动作"],
            ["退出托盘", "只关闭托盘图标，守护进程继续运行"],
          ],
        },
        { kind: "h2", id: "open", step: 3, text: "打开宿主，确认他在" },
        { kind: "p", text: "照常启动宿主。状态栏上有他的名字，就是接上了。想看得更细，运行诊断：" },
        { kind: "cmd", head: "Terminal", text: "qz doctor" },
        { kind: "h2", id: "platforms", text: "平台" },
        {
          kind: "table",
          head: ["平台", "现状"],
          rows: [
            ["Linux x64 · arm64", "完整运行时、后台服务与原生托盘"],
            ["Windows x64 · arm64", "完整运行时、登录自启与原生托盘；安装器未做 Authenticode 签名"],
            ["macOS", "目前只有源码构建，没有发布的完整运行时"],
          ],
        },
        { kind: "h2", id: "source", text: "从源码构建" },
        { kind: "p", text: "从源码构建需要 Rust 工具链。产物里包含命令行、守护进程与托盘。" },
        { kind: "cmd", head: "Terminal", text: BUILD },
        { kind: "h2", id: "what", text: "安装器做了什么" },
        { kind: "figure", id: "installer" },
        {
          kind: "p",
          text: "顺序固定：先验证签名，再核对内容，然后安装、登记并启动，最后接上宿主。前一步对不上，后一步不会发生。公钥与手工验签命令在[发布签名与校验](/docs/reference/release-signing)。",
        },
        { kind: "h2", id: "upgrade", text: "升级与卸载" },
        { kind: "p", text: "升级：再运行一次安装命令，或在 Windows 上双击新版本的 Setup.exe。升级保留你的海。" },
        { kind: "p", text: "卸载会移除程序、守护进程与托盘的自启，并撤下宿主接入；数据目录默认保留。" },
        { kind: "cmd", label: "卸载（数据保留）：", head: "Terminal", text: `${INSTALL_COMMAND} -s -- --uninstall` },
        { kind: "cmd", label: "连同数据一起移除：", head: "Terminal", text: `${INSTALL_COMMAND} -s -- --uninstall --purge` },
      ],
    },
  },
  en: {
    metaTitle: "Install",
    doc: {
      title: "Install",
      lead: "Once installed, the daemon is running, the tray icon is there, and your host is connected.",
      blocks: [
        { kind: "h2", id: "run", step: 1, text: "Choose a way to install" },
        {
          kind: "p",
          text: "Start with the installer, DeepSeek Harness, or source. They all install the same complete Quetzalcoatl and register and start the daemon.",
        },
        { kind: "cmd", label: "Official installer:", head: "Terminal", text: INSTALL_COMMAND },
        {
          kind: "p",
          text: "On Windows, double-click `Setup.exe` on the [download page](/download); on Linux, run the command above. Both verify the signature and the contents before installing. The Windows installer is not yet Authenticode-signed, so SmartScreen may warn; check it first as described on [Release signing](/docs/reference/release-signing).",
        },
        {
          kind: "p",
          text: "If you already use DeepSeek Harness, you can install the bundle inside dsh. The full runtime is verified, downloaded and registered in the background:",
        },
        { kind: "cmd", label: "DeepSeek Harness (use desktop instead of web for the desktop app):", head: "Terminal", text: DSH },
        { kind: "h2", id: "connect", step: 2, text: "The daemon and the tray are there" },
        {
          kind: "p",
          text: "When the install finishes, the daemon is registered and running; you never need `qz up`. It also connects to the Claude Code, Codex, OpenCode and DeepSeek Harness installations already on this machine.",
        },
        {
          kind: "p",
          text: "On the desktop, Quetzalcoatl's amber circular icon appears in the system tray. Click it to open the governance view; right-click for the same menu.",
        },
        {
          kind: "table",
          head: ["Tray action", "What it does"],
          rows: [
            ["Status", "shows whether the daemon is running"],
            ["Open governance", "opens the local governance view, for looking and signing"],
            ["Start / stop the daemon", "runs the action that matches the current state"],
            ["Quit tray", "closes only the tray icon; the daemon keeps running"],
          ],
        },
        { kind: "h2", id: "open", step: 3, text: "Open your host and confirm" },
        { kind: "p", text: "Start your host as usual. When the name is in the status bar, it is connected. For a closer look, run the diagnosis:" },
        { kind: "cmd", head: "Terminal", text: "qz doctor" },
        { kind: "h2", id: "platforms", text: "Platforms" },
        {
          kind: "table",
          head: ["Platform", "Today"],
          rows: [
            ["Linux x64 · arm64", "full runtime, background service and native tray"],
            ["Windows x64 · arm64", "full runtime, sign-in autostart and native tray; the installer is not Authenticode-signed"],
            ["macOS", "source build only for now; no full runtime has been published"],
          ],
        },
        { kind: "h2", id: "source", text: "Build from source" },
        { kind: "p", text: "Building from source needs the Rust toolchain. It produces the command line, the daemon and the tray." },
        { kind: "cmd", head: "Terminal", text: BUILD },
        { kind: "h2", id: "what", text: "What the installer does" },
        { kind: "figure", id: "installer" },
        {
          kind: "p",
          text: "The order is fixed: verify the signature, check the contents, install, register and start, then connect your hosts. If one step does not match, the next never happens. The public key and the commands to verify by hand are on [Release signing](/docs/reference/release-signing).",
        },
        { kind: "h2", id: "upgrade", text: "Upgrade and uninstall" },
        { kind: "p", text: "To upgrade, run the install command again or double-click the newer Setup.exe on Windows. Your sea is kept." },
        { kind: "p", text: "Uninstall removes the program, the daemon and tray autostart, and the connection to your hosts. The data directory is kept by default." },
        { kind: "cmd", label: "Uninstall (data kept):", head: "Terminal", text: `${INSTALL_COMMAND} -s -- --uninstall` },
        { kind: "cmd", label: "Remove the data as well:", head: "Terminal", text: `${INSTALL_COMMAND} -s -- --uninstall --purge` },
      ],
    },
  },
};
