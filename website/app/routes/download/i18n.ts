import type { Lang } from "~/i18n/core";
import type { RailCell } from "~/lib/content";

export type Os = "linux" | "windows";

export type DownloadMessages = {
  metaTitle: string;
  metaDescription: string;
  /** 标题里品牌名前后的文字；品牌名本身用光谱字标 */
  title: { before: string; after: string };
  lead: string;
  os: Record<Os, string>;
  /** 命令条或安装包下面的一行说明，按选中的系统区分。 */
  under: Record<Os, string[]>;
  windows: { note: string; installer: string };
  steps: { title: string; lead: string; cells: RailCell[] };
  release: {
    lead: string;
    loading: string;
    failed: string;
    none: string;
    retry: string;
    signed: string;
    prerelease: string;
    archive: string;
    size: string;
    missing: string;
  };
  close: { title: string; note: string; connect: string };
};

const zh: DownloadMessages = {
  metaTitle: "下载",
  metaDescription: "一行命令安装 GleanIt。安装器先验证签名、再核对内容，最后一步自动接进本机已有的宿主。",
  title: { before: "下载 ", after: "" },
  lead: "一行命令。安装器先验证签名，再核对内容，最后一步把它接进本机已有的宿主。",
  os: { linux: "Linux", windows: "Windows" },
  under: {
    linux: ["x64 与 arm64 自动识别", "先验签，后安装"],
    windows: ["选择与你系统一致的架构", "先验签，后安装"],
  },
  windows: {
    note: "Windows 安装包目前未做 Authenticode 代码签名，SmartScreen 可能提示；校验下载后再运行。",
    installer: "下载 Windows 安装包",
  },
  steps: {
    title: "安装器做的三件事",
    lead: "顺序固定，每一步通过后才继续。",
    cells: [
      { num: "01", title: "验证签名", text: "安装包的清单带签名，公钥写在安装器里，验签通过才安装。" },
      { num: "02", title: "核对内容", text: "下载到的每个文件，都和签过名的清单逐一核对。" },
      { num: "03", tone: "ice", title: "接上宿主", text: "安装的最后一步，自动把它接进本机已有的宿主。", accent: true },
    ],
  },
  release: {
    lead: "这里只列出带完整签名清单的发布。",
    loading: "正在读取版本信息",
    failed: "版本信息暂时读不到。上面的安装命令不受影响。",
    none: "目前还没有带完整签名清单的发布。",
    retry: "重试",
    signed: "已签名",
    prerelease: "预发布",
    archive: "下载压缩包",
    size: "大小",
    missing: "这个版本没有这个架构的安装包。",
  },
  close: { title: "装好之后，打开你的宿主。", note: "状态栏上出现他的名字，就是接上了。", connect: "接上宿主" },
};

const en: DownloadMessages = {
  metaTitle: "Download",
  metaDescription: "Install GleanIt with one command. The installer verifies the signature, checks the contents, and as its last step connects it to the hosts already on this machine.",
  title: { before: "Download ", after: "" },
  lead: "One command. The installer verifies the signature, checks the contents, and as its last step connects it to the hosts already on this machine.",
  os: { linux: "Linux", windows: "Windows" },
  under: {
    linux: ["x64 and arm64 detected for you", "verified before it installs"],
    windows: ["choose the build for your PC", "verified before it installs"],
  },
  windows: {
    note: "The Windows installer is not Authenticode-signed yet, so SmartScreen may warn; check the download before running it.",
    installer: "Download the Windows installer",
  },
  steps: {
    title: "Three things the installer does",
    lead: "The order is fixed; each step must pass before the next begins.",
    cells: [
      { num: "01", title: "Verify the signature", text: "The package manifest is signed and the public key is written into the installer; installation starts after verification passes." },
      { num: "02", title: "Check the contents", text: "Every downloaded file is checked against the signed manifest." },
      { num: "03", tone: "ice", title: "Connect the host", text: "As its last step, the installer connects it to the hosts already on this machine.", accent: true },
    ],
  },
  release: {
    lead: "Only releases with a complete signed manifest are listed here.",
    loading: "Reading release information",
    failed: "Release information is unavailable right now. The install command above is unaffected.",
    none: "There is no release with a complete signed manifest yet.",
    retry: "Retry",
    signed: "signed",
    prerelease: "pre-release",
    archive: "Download the archive",
    size: "Size",
    missing: "This release has no package for this architecture.",
  },
  close: { title: "Once it is installed, open your host.", note: "When the name appears in the status bar, it is connected.", connect: "Connect a host" },
};

export const messages: Record<Lang, DownloadMessages> = { zh, en };
