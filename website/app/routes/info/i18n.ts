import { GITHUB_URL, type Lang } from "~/i18n/core";
import type { RailCell } from "~/lib/content";
import type { FOOTER_PAGES } from "~/lib/pages";

type Info = { title: string; lead: string; sections: RailCell[]; further: string };
export const messages: Record<(typeof FOOTER_PAGES)[number]["path"], Record<Lang, Info>> = {
  "/about": {
    zh: { title: "关于我们", lead: "GleanIt 是 eWave 系列中管理人格与记忆的开源项目。", sections: [
      { title: "在熟悉的宿主里使用", text: "你仍在原来的工具里对话。GleanIt 把获准使用的记忆交给宿主，供它在回应时参考。", href: "/docs/guide/in-host" },
      { title: "自己检查和签署", text: "在仪表盘上查看记忆、了解变化，并为自己的边界签名。", href: "/docs/guide/governance" },
    ], further: `[查看项目源代码](${GITHUB_URL})` },
    en: { title: "About Us", lead: "GleanIt is the open-source project in the eWave family that manages agent identity and memory.", sections: [
      { title: "Keep using your host", text: "Have conversations in the tools you already use. GleanIt supplies the memories your host is allowed to consult when it responds.", href: "/docs/guide/in-host" },
      { title: "Review and sign", text: "Use the dashboard to inspect memories, see what changed and sign your own boundaries.", href: "/docs/guide/governance" },
    ], further: `[Browse the project source](${GITHUB_URL})` },
  },
  "/terms": {
    zh: { title: "使用条款", lead: "使用、修改与分发代码时，请按组件查看对应的许可。", sections: [
      { title: "客户端与官网", text: "核心、客户端、安装脚本和本站文档采用 Apache-2.0。再分发时应随附许可并保留适用的声明。" },
      { title: "Hub 服务端", text: "Hub 采用 AGPL-3.0-only。若修改并通过网络提供服务，应按许可向远程用户提供相应源代码。" },
    ], further: `完整条件及免责声明见 [Apache-2.0](${GITHUB_URL}/blob/feature/product-family/LICENSE-APACHE) 和 [AGPL-3.0-only](${GITHUB_URL}/blob/feature/product-family/LICENSE-AGPL)。` },
    en: { title: "Terms & Conditions", lead: "The terms for using, modifying and sharing GleanIt depend on the component.", sections: [
      { title: "Clients and website", text: "Apache-2.0 covers the core, clients, installer and site documentation. When redistributing them, include the license and retain applicable notices." },
      { title: "Hub server", text: "The Hub is licensed under AGPL-3.0-only. If you modify it and offer it over a network, offer remote users the corresponding source as the license requires." },
    ], further: `For the full conditions and warranty disclaimers, read [Apache-2.0](${GITHUB_URL}/blob/feature/product-family/LICENSE-APACHE) and [AGPL-3.0-only](${GITHUB_URL}/blob/feature/product-family/LICENSE-AGPL).` },
  },
  "/privacy": {
    zh: { title: "隐私政策", lead: "浏览官网无需提供你的 Agent 记忆或登录账号。", sections: [
      { title: "浏览官网时", text: "站点托管服务接收提供页面所需的网络请求，包括 IP 地址和请求路径。主题偏好保存在此浏览器中，可通过清除本站数据来移除。" },
      { title: "使用 GleanIt 时", text: "人格与记忆保存在你的设备上。启用多设备功能时，协调服务处理账号和设备元数据；设备之间传输的记忆经过端到端加密。", href: "/docs/guide/trust" },
    ], further: "参阅[带走与恢复](/docs/guide/export)，了解如何导出自己的数据。" },
    en: { title: "Privacy Policy", lead: "You can browse this site without signing in or supplying any agent memories.", sections: [
      { title: "When you visit", text: "The hosting service receives network requests needed to serve pages, including your IP address and the requested path. Your theme choice stays in this browser. Clear site data to remove it." },
      { title: "When you use GleanIt", text: "Identity and memories live on your devices. When you use multiple devices, the coordination service handles account and device metadata. Memories exchanged between devices are end-to-end encrypted.", href: "/docs/guide/trust" },
    ], further: "See [Export and restore](/docs/guide/export) to learn how to take a copy of your data." },
  },
};
