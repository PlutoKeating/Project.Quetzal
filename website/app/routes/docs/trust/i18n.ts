import type { Messages } from "~/lib/content";

export const messages: Messages = {
  zh: {
    metaTitle: "安全与信任",
    doc: {
      title: "安全与信任",
      lead: "数据在哪里，抹除意味着什么，出故障时会怎样。",
      blocks: [
        {
          kind: "rail",
          cols: 3,
          cells: [
            { num: "01", title: "数据在你的设备上", text: "多设备同步传输的是端到端加密的密文，Hub 读不到内容。" },
            { num: "02", title: "抹除就是删除", text: "抹除会删除正文与读取钥匙，这条内容从海里消失。" },
            { num: "03", title: "宿主照常工作", text: "Quetzalcoatl 不可用时，你的宿主仍可正常使用。" },
          ],
        },
      ],
    },
  },
  en: {
    metaTitle: "Security and trust",
    doc: {
      title: "Security and trust",
      lead: "Where your data is, what erasure means, and what happens when something is unavailable.",
      blocks: [
        {
          kind: "rail",
          cols: 3,
          cells: [
            { num: "01", title: "Data stays on your devices", text: "Devices sync end-to-end encrypted ciphertext; the Hub cannot read the content." },
            { num: "02", title: "Erasure deletes", text: "Erasure removes the content and its key; that item disappears from the sea." },
            { num: "03", title: "Your host keeps working", text: "Your host remains usable when Quetzalcoatl is unavailable." },
          ],
        },
      ],
    },
  },
};
